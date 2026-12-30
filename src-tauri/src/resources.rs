use crate::packs::RESOURCE_PACK_DIRECTORY;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

const DISABLED_SUFFIX: &str = ".disabled";
const BACKUP_DIRECTORY: &str = "backups";
const CRASH_REPORT_DIRECTORY: &str = "crash-reports";
const LATEST_LOG_PATH: &str = "logs/latest.log";
const GAME_OPTIONS_PATH: &str = "options.txt";
static GAME_OPTIONS_EDIT_LOCK: Mutex<()> = Mutex::new(());
const LOG_PAGE_BYTES: usize = 128 * 1024;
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
            && !folder.join(LATEST_LOG_PATH).is_file()
            && !folder.join(GAME_OPTIONS_PATH).is_file()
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

#[derive(Serialize)]
pub struct GameOption {
    key: String,
    value: String,
}

pub fn read_game_options(instance_path: &Path) -> io::Result<Option<Vec<GameOption>>> {
    let text = match fs::read_to_string(instance_path.join(GAME_OPTIONS_PATH)) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    Ok(Some(parse_game_options(&text)))
}

fn parse_game_options(text: &str) -> Vec<GameOption> {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(key, _)| !key.is_empty())
        .map(|(key, value)| GameOption {
            key: key.to_owned(),
            value: value.to_owned(),
        })
        .collect()
}

fn valid_fullscreen_resolution(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let Some((width, rest)) = value.split_once('x') else {
        return false;
    };
    let Some((height, rest)) = rest.split_once('@') else {
        return false;
    };
    let Some((refresh_rate, bits)) = rest.split_once(':') else {
        return false;
    };
    [width, height, refresh_rate, bits].into_iter().all(|part| {
        !part.is_empty()
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse::<i32>().is_ok_and(|number| number > 0)
    })
}

fn valid_game_option_change(key: &str, expected: &str, value: &str) -> bool {
    let decimal_range = match key {
        "fov" => Some(-1.0..=1.0),
        "music"
        | "sound"
        | "gamma"
        | "mouseSensitivity"
        | "screenEffectScale"
        | "fovEffectScale"
        | "darknessEffectScale"
        | "damageTiltStrength"
        | "glintSpeed"
        | "glintStrength"
        | "chatOpacity"
        | "textBackgroundOpacity"
        | "chatScale"
        | "chatWidth"
        | "chatHeightFocused"
        | "chatHeightUnfocused"
        | "chatLineSpacing"
        | "panoramaScrollSpeed" => Some(0.0..=1.0),
        "chatDelay" => Some(0.0..=6.0),
        "notificationDisplayTime" => Some(0.0..=10.0),
        "entityDistanceScaling" => Some(0.5..=5.0),
        "chunkSectionFadeInTime" => Some(0.0..=2.0),
        "mouseWheelSensitivity" => Some(0.01..=10.0),
        key if key.starts_with("soundCategory_") => Some(0.0..=1.0),
        _ => None,
    };
    if let Some(range) = decimal_range {
        return [expected, value]
            .into_iter()
            .all(|raw| raw.parse::<f64>().is_ok_and(|n| range.contains(&n)));
    }
    let integer_range = match key {
        "renderDistance" => Some(2..=32),
        "simulationDistance" => Some(5..=32),
        "cloudRange" => Some(2..=128),
        "maxFps" => Some(10..=260),
        "weatherRadius" => Some(3..=10),
        "biomeBlendRadius" => Some(0..=7),
        "menuBackgroundBlurriness" | "sprintWindow" => Some(0..=10),
        "debugGuiScale" => Some(-1..=i32::MAX),
        "guiScale" | "overrideWidth" | "overrideHeight" => Some(0..=i32::MAX),
        _ => None,
    };
    if let Some(range) = integer_range {
        return value
            .parse::<i32>()
            .is_ok_and(|n| range.contains(&n) && n.to_string() == value);
    }
    if key == "fullscreenResolution" {
        return valid_fullscreen_resolution(value);
    }
    let enum_values: Option<&[&str]> = match key {
        "textureFiltering"
        | "attackIndicator"
        | "particles"
        | "graphicsMode"
        | "prioritizeChunkUpdates"
        | "fpsLimit" => Some(&["0", "1", "2"]),
        "maxAnisotropyBit" => Some(&["1", "2", "3"]),
        "mipmapLevels" => Some(&["0", "1", "2", "3", "4"]),
        "ao" if !matches!(expected, "true" | "false") => Some(&["0", "1", "2"]),
        "narrator" | "viewDistance" => Some(&["0", "1", "2", "3"]),
        "chatVisibility" => Some(&["0", "1", "2"]),
        "sharePresence" => Some(&["all", "limited", "none"]),
        "mainHand" => Some(&["left", "right"]),
        "musicFrequency" => Some(&["DEFAULT", "FREQUENT", "CONSTANT"]),
        "preferredGraphicsBackend" => Some(&["default", "opengl", "vulkan"]),
        "inactivityFpsLimit" => Some(&["afk", "minimized"]),
        "renderClouds" => Some(&["false", "fast", "true"]),
        "graphicsPreset" => Some(&["fast", "fancy", "fabulous", "custom"]),
        _ => None,
    };
    let valid_values = enum_values.unwrap_or(&["true", "false"]);
    let (old_choice, new_choice) = if enum_values.is_some()
        && let Some(choice) = expected
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
    {
        (
            Some(choice),
            value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"')),
        )
    } else {
        (Some(expected), Some(value))
    };
    old_choice.is_some_and(|choice| valid_values.contains(&choice))
        && new_choice.is_some_and(|choice| valid_values.contains(&choice))
}

// The Java Edition Wiki's Quality & Performance defaults, in fast/fancy/fabulous order.
const GRAPHICS_PRESET_SETTINGS: &[(&str, [&str; 3])] = &[
    ("biomeBlendRadius", ["1", "2", "2"]),
    ("renderDistance", ["8", "16", "32"]),
    ("prioritizeChunkUpdates", ["0", "1", "1"]),
    ("simulationDistance", ["6", "12", "12"]),
    ("ao", ["false", "true", "true"]),
    ("renderClouds", ["fast", "true", "true"]),
    ("particles", ["1", "0", "0"]),
    ("mipmapLevels", ["2", "4", "4"]),
    ("entityShadows", ["false", "true", "true"]),
    ("entityDistanceScaling", ["0.75", "1.0", "1.25"]),
    ("menuBackgroundBlurriness", ["2", "5", "5"]),
    ("cloudRange", ["32", "64", "128"]),
    ("cutoutLeaves", ["false", "true", "true"]),
    ("improvedTransparency", ["false", "false", "true"]),
    ("textureFiltering", ["0", "1", "2"]),
    ("maxAnisotropyBit", ["1", "1", "2"]),
    ("weatherRadius", ["5", "10", "10"]),
];

fn with_existing_quotes(current: &str, value: &str) -> String {
    if current.starts_with('"') && current.ends_with('"') {
        format!("\"{value}\"")
    } else {
        value.to_owned()
    }
}

pub fn set_game_option(
    instance_path: &Path,
    key: &str,
    expected: &str,
    value: &str,
) -> io::Result<Vec<GameOption>> {
    if !valid_game_option_change(key, expected, value) {
        return Err(io::Error::other("选项值无效。"));
    }
    let _lock = GAME_OPTIONS_EDIT_LOCK
        .lock()
        .map_err(|_| io::Error::other("无法锁定选项文件。"))?;
    let path = instance_path.join(GAME_OPTIONS_PATH);
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file() {
        return Err(io::Error::other("options.txt 必须是普通文件。"));
    }
    let original = fs::read_to_string(&path)?;
    let conflict = || io::Error::other("选项已变化，请重新进入「选项」后再试。");
    let preset_index = match (key, value.trim_matches('"')) {
        ("graphicsPreset", "fast") => Some(0),
        ("graphicsPreset", "fancy") => Some(1),
        ("graphicsPreset", "fabulous") => Some(2),
        _ => None,
    };
    let mark_custom = expected != value
        && GRAPHICS_PRESET_SETTINGS
            .iter()
            .any(|(field, _)| *field == key);
    let mut found = false;
    let mut replacements = Vec::new();
    let mut seen_preset_fields = std::collections::HashSet::new();
    let mut offset = 0;
    for line in original.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let content = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);
        let entry = if start == 0 {
            content.strip_prefix('\u{feff}').unwrap_or(content)
        } else {
            content
        };
        let Some((entry_key, current)) = entry.split_once(':') else {
            continue;
        };
        let end = start + content.len();
        let value_range = end - current.len()..end;
        if entry_key == key {
            if found {
                return Err(io::Error::other(
                    "文件中存在同名选项，无法确定要修改哪一项。",
                ));
            }
            if current != expected {
                return Err(conflict());
            }
            found = true;
            if key == "fullscreenResolution" && value.is_empty() {
                let bom_length = content.len() - entry.len();
                replacements.push((start + bom_length..offset, String::new()));
            } else {
                replacements.push((value_range, value.to_owned()));
            }
        } else if let Some(index) = preset_index
            && let Some((_, defaults)) = GRAPHICS_PRESET_SETTINGS
                .iter()
                .find(|(field, _)| *field == entry_key)
        {
            let replacement = with_existing_quotes(current, defaults[index]);
            if !seen_preset_fields.insert(entry_key)
                || !valid_game_option_change(entry_key, current, &replacement)
            {
                return Err(io::Error::other(format!(
                    "无法应用画质预设，选项 {entry_key} 重复或格式不受支持。"
                )));
            }
            replacements.push((value_range, replacement));
        } else if entry_key == "graphicsPreset" && mark_custom {
            let replacement = with_existing_quotes(current, "custom");
            if !seen_preset_fields.insert(entry_key) {
                return Err(io::Error::other("文件中存在同名画质预设。"));
            }
            if valid_game_option_change(entry_key, current, &replacement) {
                replacements.push((value_range, replacement));
            }
        }
    }
    let mut updated = original.clone();
    if !found {
        if key != "fullscreenResolution" || !expected.is_empty() {
            return Err(conflict());
        }
        if !value.is_empty() {
            let newline = if original.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            if !original.trim_start_matches('\u{feff}').is_empty() && !original.ends_with('\n') {
                updated.push_str(newline);
            }
            updated.push_str(key);
            updated.push(':');
            updated.push_str(value);
            if original.ends_with('\n') {
                updated.push_str(newline);
            }
        }
    }
    for (range, replacement) in replacements.into_iter().rev() {
        updated.replace_range(range, &replacement);
    }
    if updated == original {
        return Ok(parse_game_options(&updated));
    }

    let mut temporary = tempfile::NamedTempFile::new_in(instance_path)?;
    temporary.write_all(updated.as_bytes())?;
    temporary
        .as_file()
        .set_permissions(metadata.permissions())?;
    temporary.as_file().sync_all()?;
    if fs::read_to_string(&path)? != original {
        return Err(conflict());
    }
    temporary.persist(&path).map_err(|error| error.error)?;
    Ok(parse_game_options(&updated))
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

pub(crate) fn schematic_name(name: &str) -> io::Result<&str> {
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

    Ok(name)
}

pub fn rename_schematic(
    instance_path: &Path,
    relative_path: &str,
    name: &str,
) -> io::Result<ResourceFile> {
    let name = schematic_name(name)?;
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
    pub(crate) name: String,
    pub(crate) relative_path: String,
    pub(crate) size_bytes: u64,
    pub(crate) disabled: bool,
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
    if matches!(kind, ResourceKind::CrashReports) {
        match fs::symlink_metadata(instance_path.join(LATEST_LOG_PATH)) {
            Ok(metadata) if metadata.is_file() => files.push(ResourceFile {
                name: "latest.log".to_owned(),
                relative_path: LATEST_LOG_PATH.to_owned(),
                size_bytes: metadata.len(),
                disabled: false,
            }),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLogPage {
    text: String,
    next_offset: Option<u64>,
}

pub fn read_game_log_page(
    instance_path: &Path,
    relative_path: &Path,
    offset: u64,
) -> io::Result<GameLogPage> {
    let mut parts = relative_path.components();
    let is_crash_report = matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(Component::Normal(directory)), Some(Component::Normal(name)), None)
            if directory == CRASH_REPORT_DIRECTORY
                && !(cfg!(windows) && name.to_string_lossy().contains(':'))
    );
    if relative_path != Path::new(LATEST_LOG_PATH) && !is_crash_report {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "无效的日志文件路径。",
        ));
    }

    let path = instance_path.join(relative_path);
    if !fs::symlink_metadata(&path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "日志路径不是普通文件。",
        ));
    }

    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(LOG_PAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;

    let mut end = bytes.len().min(LOG_PAGE_BYTES);
    if end < bytes.len() {
        if let Some(newline) = bytes[..end].iter().rposition(|&byte| byte == b'\n') {
            end = newline + 1;
        } else {
            // Leave any character spanning the byte limit for the next page.
            while end > LOG_PAGE_BYTES - 3 && bytes[end] & 0b1100_0000 == 0b1000_0000 {
                end -= 1;
            }
        }
    }

    let mut text = String::with_capacity(end);
    for chunk in bytes[..end].utf8_chunks() {
        let valid = chunk.valid();
        let valid = if offset == 0 && text.is_empty() {
            valid.strip_prefix('\u{feff}').unwrap_or(valid)
        } else {
            valid
        };
        text.push_str(valid);
        if !chunk.invalid().is_empty() {
            text.push('?');
        }
    }
    if text.contains('\0') {
        text = text.replace('\0', "?");
    }
    let next_offset = (end < bytes.len()).then(|| offset + end as u64);
    Ok(GameLogPage { text, next_offset })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_only_versions_with_supported_resources() {
        let game = tempfile::tempdir().unwrap();
        assert!(list_version_instances(game.path()).unwrap().is_empty());

        for directory in [
            "存档实例/saves",
            "backups-only/backups",
            "crash-reports-only/crash-reports",
            "mods-only/mods",
            "options-only",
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
        fs::write(
            game.path().join("versions/options-only/options.txt"),
            b"fov:0.0",
        )
        .unwrap();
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
                "options-only",
                "resourcepacks-only",
                "schematics-only",
                "存档实例",
            ]
        );
        assert_eq!(instances[6].folder, game.path().join("versions/存档实例"));
    }

    #[test]
    fn reads_options_from_only_the_selected_instance() {
        let game = tempfile::tempdir().unwrap();
        let version = game.path().join("versions/isolated");
        fs::create_dir_all(&version).unwrap();
        fs::write(game.path().join("options.txt"), "lang:en_us\n").unwrap();
        assert!(read_game_options(&version).unwrap().is_none());

        fs::write(
            version.join("options.txt"),
            "\u{feff}fov:0.25\r\ninvalid line\r\nsoundDevice:\r\nresourcePacks:[\"file:资源.zip\"]",
        )
        .unwrap();
        let options = read_game_options(&version).unwrap().unwrap();
        assert_eq!(
            options
                .iter()
                .map(|option| (option.key.as_str(), option.value.as_str()))
                .collect::<Vec<_>>(),
            [
                ("fov", "0.25"),
                ("soundDevice", ""),
                ("resourcePacks", "[\"file:资源.zip\"]"),
            ]
        );
    }

    #[test]
    fn edits_one_boolean_option_and_preserves_other_bytes() {
        let instance = tempfile::tempdir().unwrap();
        let path = instance.path().join(GAME_OPTIONS_PATH);
        let original = "\u{feff}autoJump:false\r\nkey_key.forward:key.keyboard.w\nlang:zh_cn";
        fs::write(&path, original).unwrap();

        let options = set_game_option(instance.path(), "autoJump", "false", "true").unwrap();
        assert_eq!(options[0].value, "true");
        let updated = original.replace("autoJump:false", "autoJump:true");
        assert_eq!(fs::read_to_string(&path).unwrap(), updated);

        assert!(set_game_option(instance.path(), "autoJump", "false", "true").is_err());
        assert!(set_game_option(instance.path(), "lang", "false", "true").is_err());
        assert!(set_game_option(instance.path(), "missing", "false", "true").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), updated);

        let duplicate = format!("{updated}\nautoJump:true");
        fs::write(&path, &duplicate).unwrap();
        assert!(set_game_option(instance.path(), "autoJump", "true", "false").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), duplicate);
    }

    #[test]
    fn edits_quoted_option_without_changing_its_encoding() {
        let instance = tempfile::tempdir().unwrap();
        let path = instance.path().join(GAME_OPTIONS_PATH);
        let original = "renderClouds:\"true\"\r\nmainHand:\"right\"";
        fs::write(&path, original).unwrap();
        assert!(set_game_option(instance.path(), "renderClouds", "\"true\"", "fast").is_err());
        let options =
            set_game_option(instance.path(), "renderClouds", "\"true\"", "\"fast\"").unwrap();
        assert_eq!(options[0].value, "\"fast\"");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original.replace("true", "fast")
        );
    }

    #[test]
    fn edits_numeric_video_choices_and_preserves_smooth_lighting_format() {
        let instance = tempfile::tempdir().unwrap();
        let path = instance.path().join(GAME_OPTIONS_PATH);
        fs::write(&path, "textureFiltering:0\r\nmaxAnisotropyBit:2\r\nao:1").unwrap();
        assert!(set_game_option(instance.path(), "textureFiltering", "0", "3").is_err());
        set_game_option(instance.path(), "textureFiltering", "0", "2").unwrap();
        set_game_option(instance.path(), "maxAnisotropyBit", "2", "3").unwrap();
        assert!(set_game_option(instance.path(), "ao", "1", "true").is_err());
        set_game_option(instance.path(), "ao", "1", "2").unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "textureFiltering:2\r\nmaxAnisotropyBit:3\r\nao:2"
        );

        fs::write(&path, "ao:true").unwrap();
        assert!(set_game_option(instance.path(), "ao", "true", "2").is_err());
        set_game_option(instance.path(), "ao", "true", "false").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "ao:false");
    }

    #[test]
    fn saves_field_of_view_and_volume_within_their_numeric_ranges() {
        let instance = tempfile::tempdir().unwrap();
        let path = instance.path().join(GAME_OPTIONS_PATH);
        fs::write(&path, "fov:0.0\r\nsoundCategory_master:1.0\r\nmusic:0.5").unwrap();
        set_game_option(instance.path(), "fov", "0.0", "-1").unwrap();
        set_game_option(instance.path(), "soundCategory_master", "1.0", "0.73").unwrap();
        set_game_option(instance.path(), "music", "0.5", "0").unwrap();
        assert!(set_game_option(instance.path(), "fov", "-1", "1.1").is_err());
        assert!(set_game_option(instance.path(), "soundCategory_master", "0.73", "-0.1").is_err());
        assert!(set_game_option(instance.path(), "music", "0", "NaN").is_err());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "fov:-1\r\nsoundCategory_master:0.73\r\nmusic:0"
        );
    }

    #[test]
    fn edits_video_and_control_values_with_their_own_ranges() {
        let instance = tempfile::tempdir().unwrap();
        let path = instance.path().join(GAME_OPTIONS_PATH);
        fs::write(&path, "renderDistance:12\r\nsimulationDistance:8\r\ngamma:0.5\r\nmouseSensitivity:0.5\r\nmouseWheelSensitivity:1.0\r\nsprintWindow:7\r\ntoggleSprint:false\r\nkey_key.forward:key.keyboard.w").unwrap();
        for (key, old, new) in [
            ("renderDistance", "12", "24"),
            ("simulationDistance", "8", "5"),
            ("gamma", "0.5", "0.75"),
            ("mouseSensitivity", "0.5", "0.625"),
            ("mouseWheelSensitivity", "1.0", "0.01"),
            ("sprintWindow", "7", "0"),
            ("toggleSprint", "false", "true"),
        ] {
            set_game_option(instance.path(), key, old, new).unwrap();
        }
        assert!(set_game_option(instance.path(), "simulationDistance", "5", "4").is_err());
        assert!(set_game_option(instance.path(), "sprintWindow", "0", "1.5").is_err());
        assert!(set_game_option(instance.path(), "mouseSensitivity", "0.625", "1.1").is_err());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "renderDistance:24\r\nsimulationDistance:5\r\ngamma:0.75\r\nmouseSensitivity:0.625\r\nmouseWheelSensitivity:0.01\r\nsprintWindow:0\r\ntoggleSprint:true\r\nkey_key.forward:key.keyboard.w"
        );
    }

    #[test]
    fn saves_chat_and_accessibility_values_with_their_own_ranges() {
        let instance = tempfile::tempdir().unwrap();
        let path = instance.path().join(GAME_OPTIONS_PATH);
        let original = "chatWidth:1.0\r\nchatDelay:0.0\r\nnotificationDisplayTime:1.0\r\npanoramaScrollSpeed:1.0\r\nbackgroundForChatOnly:true";
        fs::write(&path, original).unwrap();

        for (key, expected, value) in [
            ("chatWidth", "1.0", "0.8"),
            ("chatDelay", "0.0", "6"),
            ("notificationDisplayTime", "1.0", "10"),
            ("panoramaScrollSpeed", "1.0", "0.35"),
            ("backgroundForChatOnly", "true", "false"),
        ] {
            set_game_option(instance.path(), key, expected, value).unwrap();
        }
        assert!(set_game_option(instance.path(), "chatWidth", "0.8", "1.01").is_err());
        assert!(set_game_option(instance.path(), "chatDelay", "6", "6.1").is_err());
        assert!(set_game_option(instance.path(), "notificationDisplayTime", "10", "10.1").is_err());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "chatWidth:0.8\r\nchatDelay:6\r\nnotificationDisplayTime:10\r\npanoramaScrollSpeed:0.35\r\nbackgroundForChatOnly:false"
        );
    }

    #[test]
    fn fullscreen_resolution_can_be_set_and_cleared_on_a_file_with_crlf() {
        let instance = tempfile::tempdir().unwrap();
        let path = instance.path().join(GAME_OPTIONS_PATH);
        let original = "\u{feff}fullscreen:true\r\nlang:zh_cn\r\n";
        fs::write(&path, original).unwrap();
        assert!(set_game_option(instance.path(), "fullscreenResolution", "", "1920x1080").is_err());
        let mode = "1920x1080@60:24";
        set_game_option(instance.path(), "fullscreenResolution", "", mode).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{original}fullscreenResolution:{mode}\r\n")
        );
        assert!(
            set_game_option(
                instance.path(),
                "fullscreenResolution",
                "",
                "1280x720@60:24"
            )
            .is_err()
        );
        set_game_option(instance.path(), "fullscreenResolution", mode, "").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn applies_graphics_presets_atomically_and_marks_manual_changes_custom() {
        let instance = tempfile::tempdir().unwrap();
        let path = instance.path().join(GAME_OPTIONS_PATH);
        let original = "\u{feff}graphicsPreset:\"custom\"\r\nrenderDistance:12\r\nrenderClouds:\"true\"\r\nmaxFps:120\r\nallowCursorChanges:true";
        fs::write(&path, original).unwrap();
        set_game_option(instance.path(), "graphicsPreset", "\"custom\"", "\"fast\"").unwrap();
        let fast = original
            .replace("\"custom\"", "\"fast\"")
            .replace("renderDistance:12", "renderDistance:8")
            .replace("renderClouds:\"true\"", "renderClouds:\"fast\"");
        assert_eq!(fs::read_to_string(&path).unwrap(), fast);
        set_game_option(instance.path(), "renderDistance", "8", "10").unwrap();
        let custom = fast
            .replace("graphicsPreset:\"fast\"", "graphicsPreset:\"custom\"")
            .replace("renderDistance:8", "renderDistance:10");
        assert_eq!(fs::read_to_string(&path).unwrap(), custom);

        let duplicate = format!("{custom}\r\nrenderDistance:16");
        fs::write(&path, &duplicate).unwrap();
        assert!(
            set_game_option(instance.path(), "graphicsPreset", "\"custom\"", "\"fancy\"").is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), duplicate);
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
    fn latest_log_is_available_with_or_without_crash_reports() {
        let game = tempfile::tempdir().unwrap();
        let instance = game.path().join("versions/logs-only");
        fs::create_dir_all(instance.join("logs")).unwrap();
        fs::write(instance.join(LATEST_LOG_PATH), b"log contents").unwrap();
        fs::write(instance.join("logs/older.log.gz"), b"older log").unwrap();

        assert_eq!(
            list_version_instances(game.path()).unwrap()[0].folder,
            instance
        );
        let files = list_resource_files(&instance, ResourceKind::CrashReports).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "latest.log");
        assert_eq!(files[0].relative_path, LATEST_LOG_PATH);
        assert_eq!(files[0].size_bytes, 12);

        fs::create_dir(instance.join(CRASH_REPORT_DIRECTORY)).unwrap();
        fs::write(instance.join("crash-reports/crash.txt"), b"report").unwrap();
        let files = list_resource_files(&instance, ResourceKind::CrashReports).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().any(|file| file.name == "crash.txt"));
        assert!(
            files
                .iter()
                .any(|file| file.relative_path == LATEST_LOG_PATH)
        );
    }

    #[test]
    fn reads_game_logs_in_pages_without_splitting_lines_or_characters() {
        let instance = tempfile::tempdir().unwrap();
        fs::create_dir(instance.path().join("logs")).unwrap();
        fs::create_dir(instance.path().join(CRASH_REPORT_DIRECTORY)).unwrap();

        let latest = Path::new(LATEST_LOG_PATH);
        let first_line = format!("\u{feff}{}\r\n", "a".repeat(LOG_PAGE_BYTES - 6));
        let second_line = "第二行\n";
        fs::write(
            instance.path().join(latest),
            format!("{first_line}{second_line}"),
        )
        .unwrap();
        let first = read_game_log_page(instance.path(), latest, 0).unwrap();
        assert_eq!(first.text, first_line.trim_start_matches('\u{feff}'));
        assert_eq!(first.next_offset, Some(first_line.len() as u64));
        let second =
            read_game_log_page(instance.path(), latest, first.next_offset.unwrap()).unwrap();
        assert_eq!(second.text, second_line);
        assert_eq!(second.next_offset, None);

        let crash = Path::new("crash-reports/report.txt");
        let prefix = format!("?{}", "x".repeat(LOG_PAGE_BYTES - 2));
        let mut bytes = format!("{prefix}中文").into_bytes();
        bytes[0] = 0xff;
        fs::write(instance.path().join(crash), bytes).unwrap();
        let first = read_game_log_page(instance.path(), crash, 0).unwrap();
        assert_eq!(first.text, prefix);
        assert_eq!(first.next_offset, Some(prefix.len() as u64));
        let second =
            read_game_log_page(instance.path(), crash, first.next_offset.unwrap()).unwrap();
        assert_eq!(second.text, "中文");
        assert_eq!(second.next_offset, None);
    }

    #[test]
    fn game_log_preview_replaces_invalid_bytes_and_rejects_paths_outside_game_logs() {
        let instance = tempfile::tempdir().unwrap();
        fs::create_dir(instance.path().join(CRASH_REPORT_DIRECTORY)).unwrap();
        let report = Path::new("crash-reports/report.txt");
        let mut bytes = b"invalid\xff and null\0, valid: ".to_vec();
        bytes.extend_from_slice("中文�".as_bytes());
        fs::write(instance.path().join(report), bytes).unwrap();
        let page = read_game_log_page(instance.path(), report, 0).unwrap();
        assert_eq!(page.text, "invalid? and null?, valid: 中文�");
        for path in [
            "logs/old.log",
            "crash-reports/../private.txt",
            "private.txt",
        ] {
            let error = read_game_log_page(instance.path(), Path::new(path), 0)
                .err()
                .unwrap();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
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
