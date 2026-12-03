use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Component, Path},
};

const DISABLED_SUFFIX: &str = ".disabled";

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
    disabled: bool,
}

fn mod_is_disabled(name: &str) -> Option<bool> {
    let lower_name = name.to_ascii_lowercase();
    if lower_name.ends_with(".jar.disabled") {
        Some(true)
    } else if lower_name.ends_with(".jar") {
        Some(false)
    } else {
        None
    }
}

pub fn set_mod_disabled(
    instance_path: &Path,
    name: &str,
    disabled: bool,
) -> io::Result<ResourceFile> {
    if !matches!(Path::new(name).components().next(), Some(Component::Normal(part)) if part == name)
        || (cfg!(windows) && name.contains(':'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "无效的模组文件名。",
        ));
    }
    let was_disabled = mod_is_disabled(name)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "无效的模组文件后缀。"))?;
    let directory = instance_path.join("mods");
    let source = directory.join(name);
    let metadata = fs::symlink_metadata(&source)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "模组路径不是普通文件。",
        ));
    }

    let target_name = match (was_disabled, disabled) {
        (false, true) => format!("{name}{DISABLED_SUFFIX}"),
        (true, false) => name[..name.len() - DISABLED_SUFFIX.len()].to_owned(),
        _ => name.to_owned(),
    };
    let relative_path = Path::new("mods")
        .join(&target_name)
        .to_string_lossy()
        .into_owned();
    if was_disabled != disabled {
        renamest::rename_exclusive(&source, directory.join(&target_name)).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("已存在同名文件：{target_name}"),
                )
            } else {
                error
            }
        })?;
    }

    Ok(ResourceFile {
        name: target_name,
        relative_path,
        size_bytes: metadata.len(),
        disabled,
    })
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
            let mod_state = mod_is_disabled(&name);
            let lower_name = name.to_ascii_lowercase();
            let matches = match kind {
                ResourceKind::Mods => mod_state.is_some(),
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
                    disabled: matches!(kind, ResourceKind::Mods) && mod_state == Some(true),
                });
            }
        }
    }
    files.sort_unstable_by(|left, right| {
        left.disabled
            .cmp(&right.disabled)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.relative_path.cmp(&right.relative_path))
    });
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_mods_preserves_contents_and_refuses_conflicts() {
        let instance = tempfile::tempdir().unwrap();
        let mods = instance.path().join("mods");
        fs::create_dir(&mods).unwrap();
        fs::write(mods.join("A.JAR"), b"mod A").unwrap();
        fs::write(mods.join("B.jar"), b"mod B").unwrap();

        let disabled = set_mod_disabled(instance.path(), "A.JAR", true).unwrap();
        assert_eq!(disabled.name, "A.JAR.disabled");
        assert!(disabled.disabled);
        let files = list_resource_files(instance.path(), ResourceKind::Mods).unwrap();
        assert_eq!(
            files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>(),
            ["B.jar", "A.JAR.disabled"]
        );

        fs::write(mods.join("A.JAR"), b"different file").unwrap();
        let error = set_mod_disabled(instance.path(), "A.JAR.disabled", false)
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(mods.join("A.JAR")).unwrap(), b"different file");
        assert_eq!(fs::read(mods.join("A.JAR.disabled")).unwrap(), b"mod A");

        fs::remove_file(mods.join("A.JAR")).unwrap();
        let enabled = set_mod_disabled(instance.path(), "A.JAR.disabled", false).unwrap();
        assert!(!enabled.disabled);
        assert_eq!(fs::read(mods.join("A.JAR")).unwrap(), b"mod A");
        assert!(!mods.join("A.JAR.disabled").exists());
        assert!(set_mod_disabled(instance.path(), "../A.JAR", true).is_err());
    }
}
