use crate::packs::RESOURCE_PACK_DIRECTORY;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

const DISABLED_SUFFIX: &str = ".disabled";
const BACKUP_DIRECTORY: &str = "backups";
const CRASH_REPORT_DIRECTORY: &str = "crash-reports";
const SCHEMATIC_DIRECTORIES: &[&str] = &["schematics", "blueprints"];
pub(crate) static SCHEMATIC_EDIT_LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
pub struct VersionInstance {
    name: String,
    folder: PathBuf,
}

pub fn list_version_instances(game_folder: &Path) -> io::Result<Vec<VersionInstance>> {
    let entries = match fs::read_dir(game_folder.join("versions")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    let mut instances = Vec::new();
    for entry in entries {
        let entry = entry?;
        let folder = entry.path();
        if ![
            "saves",
            "mods",
            "schematics",
            RESOURCE_PACK_DIRECTORY,
            BACKUP_DIRECTORY,
            CRASH_REPORT_DIRECTORY,
        ]
        .iter()
        .any(|directory| folder.join(directory).is_dir())
        {
            continue;
        }
        if let Ok(name) = entry.file_name().into_string() {
            instances.push(VersionInstance { name, folder });
        }
    }
    instances.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    Ok(instances)
}

fn schematic_extension(name: &str) -> Option<&str> {
    let (_, extension) = name.rsplit_once('.')?;
    match extension.to_ascii_lowercase().as_str() {
        "litematic" | "schem" | "schematic" | "nbt" | "blueprint" => Some(extension),
        _ => None,
    }
}

fn rename_file(source: &Path, target: &Path, target_name: &str) -> io::Result<()> {
    renamest::rename_exclusive(source, target).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("已存在同名文件：{target_name}"),
            )
        } else {
            error
        }
    })
}

pub(crate) fn schematic_file(
    instance_path: &Path,
    relative: &Path,
) -> io::Result<(PathBuf, fs::Metadata)> {
    let mut components = relative.components();
    let invalid_path = || io::Error::new(io::ErrorKind::InvalidInput, "无效的投影文件路径。");
    let Some(Component::Normal(root)) = components.next() else {
        return Err(invalid_path());
    };
    if !root
        .to_str()
        .is_some_and(|name| SCHEMATIC_DIRECTORIES.contains(&name))
        || !components
            .clone()
            .all(|part| matches!(part, Component::Normal(_)))
        || components.next().is_none()
    {
        return Err(invalid_path());
    }
    let source_name = relative
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(invalid_path)?;
    schematic_extension(source_name).ok_or_else(invalid_path)?;
    let root = fs::canonicalize(instance_path.join(root))?;
    let directory =
        fs::canonicalize(instance_path.join(relative.parent().ok_or_else(invalid_path)?))?;
    if !directory.starts_with(&root) {
        return Err(invalid_path());
    }
    let source = directory.join(source_name);
    let metadata = fs::symlink_metadata(&source)?;
    if !metadata.is_file() {
        return Err(invalid_path());
    }
    Ok((source, metadata))
}

pub fn rename_schematic(
    instance_path: &Path,
    relative_path: &str,
    name: &str,
) -> io::Result<ResourceFile> {
    let name = name.trim();
    if name.is_empty()
        || matches!(name, "." | "..")
        || name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | ':'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "请输入有效的投影名称。",
        ));
    }

    let relative = Path::new(relative_path);
    let _guard = SCHEMATIC_EDIT_LOCK
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let (source, metadata) = schematic_file(instance_path, relative)?;
    let source_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "无效的投影文件名。"))?;
    let extension = schematic_extension(source_name)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "无效的投影扩展名。"))?;
    let target_name = format!("{name}.{extension}");
    if target_name != source_name {
        rename_file(&source, &source.with_file_name(&target_name), &target_name)?;
    }

    Ok(ResourceFile {
        relative_path: relative
            .with_file_name(&target_name)
            .to_string_lossy()
            .into_owned(),
        name: target_name,
        size_bytes: metadata.len(),
        disabled: false,
    })
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceKind {
    Mods,
    Schematics,
    Backups,
    #[serde(rename = "crash-reports")]
    CrashReports,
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

pub(crate) fn mod_file(
    instance_path: &Path,
    name: &str,
) -> io::Result<(PathBuf, fs::Metadata, bool)> {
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
    let source = instance_path.join("mods").join(name);
    let metadata = fs::symlink_metadata(&source)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "模组路径不是普通文件。",
        ));
    }

    Ok((source, metadata, was_disabled))
}

pub fn set_mod_disabled(
    instance_path: &Path,
    name: &str,
    disabled: bool,
) -> io::Result<ResourceFile> {
    let (source, metadata, was_disabled) = mod_file(instance_path, name)?;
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
        rename_file(&source, &source.with_file_name(&target_name), &target_name)?;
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
        ResourceKind::Schematics => SCHEMATIC_DIRECTORIES,
        ResourceKind::Backups => &[BACKUP_DIRECTORY],
        ResourceKind::CrashReports => &[CRASH_REPORT_DIRECTORY],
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
            if file_type.is_dir() && matches!(kind, ResourceKind::Schematics) {
                pending.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            let mod_state = mod_is_disabled(&name);
            let matches = match kind {
                ResourceKind::Mods => mod_state.is_some(),
                ResourceKind::Schematics => schematic_extension(&name).is_some(),
                ResourceKind::Backups | ResourceKind::CrashReports => true,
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
    fn discovers_only_versions_with_supported_resource_directories() {
        let game = tempfile::tempdir().unwrap();
        assert!(list_version_instances(game.path()).unwrap().is_empty());

        for directory in [
            "存档实例/saves",
            "backups-only/backups",
            "crash-reports-only/crash-reports",
            "mods-only/mods",
            "resourcepacks-only/resourcepacks",
            "schematics-only/schematics",
            "vanilla",
            "blueprints-only/blueprints",
            "nested/inner/saves",
            "files-only",
        ] {
            fs::create_dir_all(game.path().join("versions").join(directory)).unwrap();
        }
        fs::write(game.path().join("versions/files-only/mods"), b"").unwrap();
        fs::write(game.path().join("versions/vanilla/vanilla.json"), b"{}").unwrap();

        let instances = list_version_instances(game.path()).unwrap();
        assert_eq!(
            instances
                .iter()
                .map(|instance| instance.name.as_str())
                .collect::<Vec<_>>(),
            [
                "backups-only",
                "crash-reports-only",
                "mods-only",
                "resourcepacks-only",
                "schematics-only",
                "存档实例",
            ]
        );
        assert_eq!(instances[5].folder, game.path().join("versions/存档实例"));
    }

    #[test]
    fn lists_backup_and_crash_report_file_sizes() {
        let instance = tempfile::tempdir().unwrap();
        for (directory, name, contents) in [
            ("backups", "世界备份.zip", "backup contents"),
            ("crash-reports", "crash-2026-12-22-client.txt", "crash report"),
        ] {
            let kind = serde_json::from_value(serde_json::json!(directory)).unwrap();
            assert!(list_resource_files(instance.path(), kind).unwrap().is_empty());

            let root = instance.path().join(directory);
            fs::create_dir_all(root.join("subdirectory")).unwrap();
            fs::write(root.join("subdirectory/ignored.txt"), "").unwrap();
            fs::write(root.join(name), contents).unwrap();

            let files = list_resource_files(instance.path(), kind).unwrap();
            assert_eq!(files.len(), 1);
            assert_eq!(files[0].name, name);
            assert_eq!(files[0].size_bytes, contents.len() as u64);
        }
    }

    #[test]
    fn renaming_schematic_keeps_directory_extension_and_contents() {
        let instance = tempfile::tempdir().unwrap();
        let relative = Path::new("schematics").join("castle").join("Tower.NBT");
        let source = instance.path().join(&relative);
        let directory = source.parent().unwrap();
        fs::create_dir_all(directory).unwrap();
        fs::write(&source, b"tower").unwrap();
        fs::write(directory.join("Other.NBT"), b"other").unwrap();
        let path = relative.to_str().unwrap();

        assert!(rename_schematic(instance.path(), path, "../Outside").is_err());
        assert!(rename_schematic(instance.path(), "mods/Tower.NBT", "New").is_err());
        assert_eq!(
            rename_schematic(instance.path(), path, "Other")
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        let result = rename_schematic(instance.path(), path, " New Tower ").unwrap();
        assert_eq!(result.name, "New Tower.NBT");
        assert_eq!(
            result.relative_path,
            relative.with_file_name("New Tower.NBT").to_str().unwrap()
        );
        assert_eq!(fs::read(directory.join("New Tower.NBT")).unwrap(), b"tower");
        assert_eq!(fs::read(directory.join("Other.NBT")).unwrap(), b"other");
        assert!(!source.exists());
    }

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
