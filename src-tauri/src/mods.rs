use crate::resources::mod_file;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read},
    path::Path,
};
use zip::{ZipArchive, result::ZipError};

const MAX_METADATA_BYTES: u64 = 1024 * 1024;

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
    let (path, _, _) = mod_file(instance_path, name)?;
    let mut archive = ZipArchive::new(File::open(path)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let mut loaders: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut incomplete = false;

    for (entry, loader) in [
        ("fabric.mod.json", "Fabric"),
        ("quilt.mod.json", "Quilt"),
        ("META-INF/mods.toml", "Forge"),
        ("META-INF/neoforge.mods.toml", "NeoForge"),
    ] {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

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
