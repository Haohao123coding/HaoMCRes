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
}

#[derive(Serialize)]
struct LoaderCompatibility {
    loader: &'static str,
    minecraft: Vec<String>,
}

#[derive(Deserialize)]
struct TomlMetadata {
    #[serde(default)]
    dependencies: BTreeMap<String, Vec<TomlDependency>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TomlDependency {
    mod_id: String,
    version_range: Option<String>,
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

pub fn read_mod_compatibility(instance_path: &Path, name: &str) -> io::Result<ModCompatibility> {
    let mut archive = open_mod_archive(instance_path, name)?;
    let mut loaders: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut incomplete = false;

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
        if loader == "Forge"
            && dependencies
                .iter()
                .any(|dependency| dependency.mod_id == "neoforge")
        {
            loaders
                .entry("NeoForge")
                .or_default()
                .extend(versions.iter().cloned());
            if !dependencies
                .iter()
                .any(|dependency| dependency.mod_id == "forge")
            {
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
                r#"{"depends":{"minecraft":[">=1.21.1","26.1"]}}"#,
            ),
            (
                "quilt.mod.json",
                r#"{"quilt_loader":{"depends":[[{"id":"minecraft","versions":{"all":[">=1.21","<1.22"]}}]]}}"#,
            ),
            (
                "META-INF/mods.toml",
                "[[dependencies.test]]\nmodId='minecraft'\nversionRange='[1.20.1,1.21)'",
            ),
            (
                "META-INF/neoforge.mods.toml",
                "[[dependencies.test]]\nmodId='minecraft'\nversionRange='[1.21.1]'",
            ),
        ] {
            jar.start_file(path, options).unwrap();
            jar.write_all(text.as_bytes()).unwrap();
        }
        jar.finish().unwrap();
        let info = read_mod_compatibility(instance.path(), "mixed.jar.disabled").unwrap();
        assert!(!info.incomplete);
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
