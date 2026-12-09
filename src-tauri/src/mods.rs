use crate::resources::mod_file;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Cursor, Read},
    path::Path,
};
use zip::{ZipArchive, result::ZipError};

const MAX_METADATA_BYTES: u64 = 1024 * 1024;
const MAX_ICON_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ICON_DIMENSION: u32 = 1024;
const PREFERRED_ICON_SIZE: u32 = 128;
const LOADER_METADATA: [(&str, &str); 4] = [
    ("fabric.mod.json", "Fabric"),
    ("quilt.mod.json", "Quilt"),
    ("META-INF/mods.toml", "Forge"),
    ("META-INF/neoforge.mods.toml", "NeoForge"),
];

#[derive(Serialize)]
pub struct ModCompatibility {
    loaders: Vec<LoaderCompatibility>,
    incomplete: bool,
    mods: Vec<ModDeclaration>,
}

#[derive(Default, Serialize)]
struct ModDeclaration {
    id: String,
    loader: &'static str,
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    authors: Vec<String>,
    contributors: Vec<String>,
    licenses: Vec<String>,
    environment: Option<String>,
    links: ModLinks,
    dependencies: Vec<ModDependency>,
}

#[derive(Default, Serialize)]
struct ModLinks {
    homepage: Option<String>,
    sources: Option<String>,
    issues: Option<String>,
}

#[derive(Serialize)]
struct ModDependency {
    kind: &'static str,
    target: String,
    versions: Vec<String>,
    side: Option<String>,
}

#[derive(Serialize)]
struct LoaderCompatibility {
    loader: &'static str,
    minecraft: Vec<String>,
}

#[derive(Deserialize)]
struct TomlMetadata {
    license: Option<String>,
    #[serde(rename = "issueTrackerURL")]
    issue_tracker_url: Option<String>,
    #[serde(default)]
    mods: Vec<TomlMod>,
    #[serde(default)]
    dependencies: BTreeMap<String, Vec<TomlDependency>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TomlDependency {
    mod_id: String,
    version_range: Option<String>,
    mandatory: Option<bool>,
    #[serde(rename = "type")]
    kind: Option<String>,
    side: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TomlMod {
    mod_id: Option<String>,
    display_name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    authors: Option<String>,
    #[serde(rename = "displayURL")]
    display_url: Option<String>,
}

#[derive(Deserialize)]
struct TomlModLogos {
    mods: Vec<TomlModLogo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TomlModLogo {
    logo_file: Option<String>,
}

fn open_mod_archive(instance_path: &Path, name: &str) -> io::Result<ZipArchive<File>> {
    let (path, _, _) = mod_file(instance_path, name)?;
    ZipArchive::new(File::open(path)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn entry_text(archive: &mut ZipArchive<File>, entry: &str) -> io::Result<Option<String>> {
    let member = match archive.by_name(entry) {
        Ok(member) => member,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
    };
    let mut text = String::new();
    member
        .take(MAX_METADATA_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_METADATA_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "mod metadata is too large",
        ));
    }
    Ok(Some(text))
}

fn version_constraints(value: &Value) -> Vec<String> {
    match value {
        Value::String(version) if !version.trim().is_empty() => vec![version.clone()],
        Value::Array(versions) => versions.iter().flat_map(version_constraints).collect(),
        Value::Object(_) => vec![value.to_string()],
        _ => Vec::new(),
    }
}

fn quilt_versions(dependency: &Value) -> Vec<String> {
    if let Some(group) = dependency.as_array() {
        return group.iter().flat_map(quilt_versions).collect();
    }
    if matches!(
        dependency["id"].as_str(),
        Some("minecraft" | "com.mojang:minecraft")
    ) {
        return version_constraints(
            dependency
                .get("versions")
                .or_else(|| dependency.get("version"))
                .unwrap_or(&Value::Null),
        );
    }
    Vec::new()
}

fn json_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
}

fn json_labels(value: &Value, key: &str) -> Vec<String> {
    let label = |value: &Value| json_text(value).or_else(|| json_text(&value[key]));
    match value {
        Value::Array(items) => items.iter().filter_map(label).collect(),
        _ => label(value).into_iter().collect(),
    }
}

fn json_dependencies(document: &Value, quilt: bool) -> Vec<ModDependency> {
    let mut dependencies = Vec::new();
    if quilt {
        for kind in ["depends", "breaks"] {
            for entry in document[kind].as_array().into_iter().flatten() {
                let simple_id = entry.as_str().or_else(|| entry["id"].as_str());
                let (target, versions) = match simple_id {
                    Some(id) if entry.get("unless").is_none() => (
                        id.to_owned(),
                        version_constraints(
                            entry
                                .get("versions")
                                .or_else(|| entry.get("version"))
                                .unwrap_or(&Value::Null),
                        ),
                    ),
                    _ => (entry.to_string(), Vec::new()),
                };
                dependencies.push(ModDependency {
                    kind,
                    target,
                    versions,
                    side: None,
                });
            }
        }
    } else {
        for kind in ["depends", "recommends", "suggests", "conflicts", "breaks"] {
            for (id, versions) in document[kind].as_object().into_iter().flatten() {
                dependencies.push(ModDependency {
                    kind,
                    target: id.clone(),
                    versions: version_constraints(versions),
                    side: None,
                });
            }
        }
    }
    dependencies
}

fn json_declaration(document: &Value, loader: &'static str) -> Option<ModDeclaration> {
    let quilt = loader == "Quilt";
    let (info, metadata, environment) = if quilt {
        let info = &document["quilt_loader"];
        (
            info,
            &info["metadata"],
            &document["minecraft"]["environment"],
        )
    } else {
        (document, document, &document["environment"])
    };
    let contact = &metadata["contact"];
    let contributors = if quilt {
        metadata["contributors"]
            .as_object()
            .into_iter()
            .flat_map(|people| people.keys().cloned())
            .collect()
    } else {
        json_labels(&metadata["contributors"], "name")
    };
    Some(ModDeclaration {
        id: json_text(&info["id"])?,
        loader,
        name: json_text(&metadata["name"]),
        version: json_text(&info["version"]),
        description: json_text(&metadata["description"]),
        authors: json_labels(&metadata["authors"], "name"),
        contributors,
        licenses: json_labels(&metadata["license"], "id"),
        environment: json_text(environment),
        links: ModLinks {
            homepage: json_text(&contact["homepage"]),
            sources: json_text(&contact["sources"]),
            issues: json_text(&contact["issues"]),
        },
        dependencies: json_dependencies(info, quilt),
    })
}

fn jar_version(archive: &mut ZipArchive<File>) -> Option<String> {
    let manifest = entry_text(archive, "META-INF/MANIFEST.MF").ok()??;
    let mut lines = manifest.lines().take_while(|line| !line.is_empty());
    let (_, value) = lines.find_map(|line| {
        let (key, value) = line.split_once(": ")?;
        key.eq_ignore_ascii_case("Implementation-Version")
            .then_some((key, value))
    })?;
    let mut version = value.to_owned();
    for line in lines.map_while(|line| line.strip_prefix(' ')) {
        version.push_str(line);
    }
    Some(version)
}

fn toml_declarations(
    document: TomlMetadata,
    loader: &'static str,
    archive: &mut ZipArchive<File>,
) -> Vec<ModDeclaration> {
    let version = document
        .mods
        .iter()
        .any(|info| info.version.as_deref() == Some("${file.jarVersion}"))
        .then(|| jar_version(archive))
        .flatten();
    document
        .mods
        .into_iter()
        .filter_map(|info| {
            let id = info.mod_id?;
            let dependencies = document
                .dependencies
                .get(&id)
                .into_iter()
                .flatten()
                .map(|dependency| {
                    let kind = match dependency.kind.as_deref() {
                        Some("incompatible") => "breaks",
                        Some("discouraged") => "conflicts",
                        Some("optional") => "optional",
                        _ if dependency.mandatory == Some(false) => "optional",
                        _ => "depends",
                    };
                    ModDependency {
                        kind,
                        target: dependency.mod_id.clone(),
                        versions: dependency.version_range.iter().cloned().collect(),
                        side: dependency.side.clone(),
                    }
                })
                .collect();
            Some(ModDeclaration {
                id,
                loader,
                name: info.display_name,
                version: match info.version.as_deref() {
                    Some("${file.jarVersion}") => version.clone(),
                    _ => info.version,
                },
                description: info.description,
                authors: info.authors.into_iter().collect(),
                licenses: document.license.iter().cloned().collect(),
                links: ModLinks {
                    homepage: info.display_url,
                    issues: document.issue_tracker_url.clone(),
                    sources: None,
                },
                dependencies,
                ..Default::default()
            })
        })
        .collect()
}

pub fn read_mod_compatibility(instance_path: &Path, name: &str) -> io::Result<ModCompatibility> {
    let mut archive = open_mod_archive(instance_path, name)?;
    let mut loaders: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut incomplete = false;
    let mut mods = Vec::new();

    for (entry, loader) in LOADER_METADATA {
        let text = match entry_text(&mut archive, entry) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(_) => {
                incomplete = true;
                continue;
            }
        };
        if matches!(loader, "Fabric" | "Quilt") {
            let Ok(document) = serde_json::from_str::<Value>(&text) else {
                incomplete = true;
                continue;
            };
            if !document.is_object() || (loader == "Quilt" && !document["quilt_loader"].is_object())
            {
                incomplete = true;
                continue;
            }
            let versions = if loader == "Fabric" {
                version_constraints(&document["depends"]["minecraft"])
            } else {
                quilt_versions(&document["quilt_loader"]["depends"])
            };
            loaders.entry(loader).or_default().extend(versions);
            mods.extend(json_declaration(&document, loader));
            continue;
        }

        let Ok(document) = toml::from_str::<TomlMetadata>(&text) else {
            incomplete = true;
            continue;
        };
        let dependencies: Vec<_> = document.dependencies.values().flatten().collect();
        let versions: Vec<_> = dependencies
            .iter()
            .filter(|dependency| dependency.mod_id == "minecraft")
            .filter_map(|dependency| dependency.version_range.as_ref())
            .filter(|range| !range.trim().is_empty())
            .cloned()
            .collect();
        // Older NeoForge releases also used META-INF/mods.toml.
        let legacy_neoforge = loader == "Forge"
            && dependencies
                .iter()
                .any(|dependency| dependency.mod_id == "neoforge");
        let has_forge = dependencies
            .iter()
            .any(|dependency| dependency.mod_id == "forge");
        mods.extend(toml_declarations(
            document,
            if legacy_neoforge && !has_forge {
                "NeoForge"
            } else {
                loader
            },
            &mut archive,
        ));
        if legacy_neoforge {
            loaders
                .entry("NeoForge")
                .or_default()
                .extend(versions.iter().cloned());
            if !has_forge {
                continue;
            }
        }
        loaders.entry(loader).or_default().extend(versions);
    }

    let loaders = loaders
        .into_iter()
        .map(|(loader, mut minecraft)| {
            minecraft.sort_unstable();
            minecraft.dedup();
            LoaderCompatibility { loader, minecraft }
        })
        .collect();
    Ok(ModCompatibility {
        loaders,
        incomplete,
        mods,
    })
}

fn json_icon_paths(icon: &Value) -> Vec<&str> {
    if let Some(path) = icon.as_str() {
        return vec![path];
    }
    let Some(icons) = icon.as_object() else {
        return Vec::new();
    };
    let mut icons: Vec<_> = icons
        .iter()
        .filter_map(|(size, path)| Some((size.parse::<u32>().ok()?, path.as_str()?)))
        .collect();
    icons.sort_by_key(|(size, _)| {
        (
            *size < PREFERRED_ICON_SIZE,
            size.abs_diff(PREFERRED_ICON_SIZE),
        )
    });
    icons.into_iter().map(|(_, path)| path).collect()
}

fn read_png_icon(archive: &mut ZipArchive<File>, path: &str) -> Option<Vec<u8>> {
    let entry = archive.by_name(path).ok()?;
    if !entry.is_file() || entry.size() > MAX_ICON_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    entry
        .take(MAX_ICON_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_ICON_BYTES {
        return None;
    }

    let mut decoder = png::Decoder::new(Cursor::new(bytes.as_slice()));
    let header = decoder.read_header_info().ok()?;
    if header.width > MAX_ICON_DIMENSION || header.height > MAX_ICON_DIMENSION {
        return None;
    }
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    reader.next_frame(&mut pixels).ok()?;
    Some(bytes)
}

pub fn read_mod_icon(instance_path: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    let mut archive = open_mod_archive(instance_path, name)?;
    for (entry, loader) in LOADER_METADATA {
        let Ok(Some(text)) = entry_text(&mut archive, entry) else {
            continue;
        };
        let icon = if matches!(loader, "Fabric" | "Quilt") {
            let Ok(document) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let icon = if loader == "Fabric" {
                &document["icon"]
            } else {
                &document["quilt_loader"]["metadata"]["icon"]
            };
            json_icon_paths(icon)
                .into_iter()
                .find_map(|path| read_png_icon(&mut archive, path))
        } else {
            let Ok(document) = toml::from_str::<TomlModLogos>(&text) else {
                continue;
            };
            document
                .mods
                .iter()
                .filter_map(|mod_info| mod_info.logo_file.as_deref())
                .find_map(|path| read_png_icon(&mut archive, path))
        };
        if icon.is_some() {
            return Ok(icon);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    #[test]
    fn reads_declared_png_icons_from_enabled_and_disabled_mods() {
        fn png_icon(color: [u8; 3]) -> Vec<u8> {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&color)
                .unwrap();
            bytes
        }

        let instance = tempfile::tempdir().unwrap();
        let directory = instance.path().join("mods");
        fs::create_dir(&directory).unwrap();
        let icon = png_icon([255, 0, 0]);
        let small_icon = png_icon([0, 0, 255]);
        for (name, metadata_path, metadata) in [
            (
                "fabric.jar",
                "fabric.mod.json",
                r#"{"icon":{"16":"small.png","128":"broken.png","256":"assets/icon.png"}}"#,
            ),
            (
                "quilt.jar.disabled",
                "quilt.mod.json",
                r#"{"quilt_loader":{"metadata":{"icon":"assets/icon.png"}}}"#,
            ),
            (
                "forge.jar",
                "META-INF/mods.toml",
                "[[mods]]\nlogoFile='missing.png'\n[[mods]]\nlogoFile='assets/icon.png'",
            ),
            (
                "neoforge.jar",
                "META-INF/neoforge.mods.toml",
                "[[mods]]\nlogoFile='assets/icon.png'",
            ),
            ("no-icon.jar", "fabric.mod.json", r#"{"icon":"broken.png"}"#),
        ] {
            let mut jar = zip::ZipWriter::new(File::create(directory.join(name)).unwrap());
            for (path, data) in [
                (metadata_path, metadata.as_bytes()),
                ("assets/icon.png", icon.as_slice()),
                ("small.png", small_icon.as_slice()),
                ("broken.png", b"not a PNG"),
            ] {
                jar.start_file(path, zip::write::SimpleFileOptions::default())
                    .unwrap();
                jar.write_all(data).unwrap();
            }
            jar.finish().unwrap();
            let actual = read_mod_icon(instance.path(), name).unwrap();
            assert_eq!(
                actual.as_deref(),
                (name != "no-icon.jar").then_some(icon.as_slice()),
                "{name}"
            );
        }
    }

    #[test]
    fn reads_loader_metadata_from_disabled_jar() {
        let instance = tempfile::tempdir().unwrap();
        let directory = instance.path().join("mods");
        fs::create_dir(&directory).unwrap();
        let mut jar =
            zip::ZipWriter::new(File::create(directory.join("mixed.jar.disabled")).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (path, text) in [
            (
                "fabric.mod.json",
                r#"{"id":"fabric-test","name":"Fabric Test","version":"1.2.3","authors":["Alice",{"name":"Bob"}],"environment":"client","contact":{"homepage":"https://example.com"},"depends":{"minecraft":[">=1.21.1","26.1"]},"recommends":{"sodium":"*"},"breaks":{"obsolete":"<2"}}"#,
            ),
            (
                "quilt.mod.json",
                r#"{"quilt_loader":{"id":"quilt-test","version":"2","metadata":{"contributors":{"Carol":"Author"},"license":[{"id":"MIT"}]},"depends":[[{"id":"minecraft","versions":{"all":[">=1.21","<1.22"]}}]]},"minecraft":{"environment":"dedicated_server"}}"#,
            ),
            (
                "META-INF/mods.toml",
                "license='MIT'\n[[mods]]\nmodId='test'\nversion='${file.jarVersion}'\n[[mods]]\nmodId='other'\n[[dependencies.test]]\nmodId='minecraft'\nversionRange='[1.20.1,1.21)'\n[[dependencies.other]]\nmodId='jei'\nmandatory=false\nside='CLIENT'",
            ),
            (
                "META-INF/neoforge.mods.toml",
                "[[mods]]\nmodId='neo-test'\n[[dependencies.neo-test]]\nmodId='minecraft'\nversionRange='[1.21.1]'\n[[dependencies.neo-test]]\nmodId='obsolete'\ntype='incompatible'",
            ),
            (
                "META-INF/MANIFEST.MF",
                "Manifest-Version: 1.0\r\nImplementation-Version: 1.2.\r\n 3\r\n\r\n",
            ),
        ] {
            jar.start_file(path, options).unwrap();
            jar.write_all(text.as_bytes()).unwrap();
        }
        jar.finish().unwrap();
        let info = read_mod_compatibility(instance.path(), "mixed.jar.disabled").unwrap();
        assert!(!info.incomplete);
        assert_eq!(info.mods.len(), 5);
        let [fabric, quilt, forge, other, neo] = info.mods.as_slice() else {
            unreachable!()
        };
        assert_eq!(fabric.name.as_deref(), Some("Fabric Test"));
        assert_eq!(fabric.authors, ["Alice", "Bob"]);
        assert_eq!(
            fabric.links.homepage.as_deref(),
            Some("https://example.com")
        );
        assert!(
            fabric
                .dependencies
                .iter()
                .any(|dep| dep.kind == "recommends" && dep.target == "sodium")
        );
        assert_eq!(quilt.contributors, ["Carol"]);
        assert_eq!(quilt.licenses, ["MIT"]);
        assert_eq!(quilt.environment.as_deref(), Some("dedicated_server"));
        assert!(quilt.dependencies[0].target.starts_with('['));
        assert_eq!(forge.version.as_deref(), Some("1.2.3"));
        assert_eq!(forge.licenses, ["MIT"]);
        assert_eq!(other.dependencies[0].kind, "optional");
        assert_eq!(other.dependencies[0].side.as_deref(), Some("CLIENT"));
        assert_eq!(neo.dependencies[1].kind, "breaks");
        let declarations: BTreeMap<_, _> = info
            .loaders
            .into_iter()
            .map(|loader| (loader.loader, loader.minecraft))
            .collect();
        assert_eq!(declarations["Fabric"], ["26.1", ">=1.21.1"]);
        assert_eq!(declarations["Forge"], ["[1.20.1,1.21)"]);
        assert_eq!(declarations["NeoForge"], ["[1.21.1]"]);
        assert_eq!(declarations["Quilt"], [r#"{"all":[">=1.21","<1.22"]}"#]);
        assert!(read_mod_compatibility(instance.path(), "../mixed.jar.disabled").is_err());
    }
}
