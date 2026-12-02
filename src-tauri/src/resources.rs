use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceKind {
    Mods,
    Blueprints,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceFile {
    name: String,
    relative_path: String,
    size_bytes: u64,
}

pub fn list_resource_files(
    instance_path: &Path,
    kind: ResourceKind,
) -> io::Result<Vec<ResourceFile>> {
    let directories: &[&str] = match kind {
        ResourceKind::Mods => &["mods"],
        ResourceKind::Blueprints => &["schematics", "blueprints"],
    };
    let mut pending: Vec<_> = directories
        .iter()
        .map(|directory| instance_path.join(directory))
        .collect();
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let path = entry.path();
            if file_type.is_dir() && matches!(kind, ResourceKind::Blueprints) {
                pending.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            let lower_name = name.to_ascii_lowercase();
            let matches = match kind {
                ResourceKind::Mods => {
                    lower_name.ends_with(".jar") || lower_name.ends_with(".jar.disabled")
                }
                ResourceKind::Blueprints => {
                    [".litematic", ".schem", ".schematic", ".nbt", ".blueprint"]
                        .iter()
                        .any(|extension| lower_name.ends_with(extension))
                }
            };
            if matches {
                files.push(ResourceFile {
                    name,
                    relative_path: path
                        .strip_prefix(instance_path)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .into_owned(),
                    size_bytes: entry.metadata()?.len(),
                });
            }
        }
    }
    files.sort_unstable_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then_with(|| left.relative_path.cmp(&right.relative_path))
    });
    Ok(files)
}
