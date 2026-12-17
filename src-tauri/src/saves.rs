use crate::nbt::tag_range;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

const MAX_LEVEL_DATA_SIZE: u64 = 16 * 1024 * 1024;
const MAX_PACK_METADATA_SIZE: u64 = 1024 * 1024;
// 26.1 Snapshot 6 moved difficulty into the difficulty_settings compound.
const DIFFICULTY_SETTINGS_DATA_VERSION: i32 = 4774;
static SAVE_EDIT_LOCK: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
#[serde(tag = "field", content = "value", rename_all = "camelCase")]
pub enum SaveEdit {
    Name(String),
    GameMode(i32),
    Difficulty(Difficulty),
    Hardcore(bool),
    DifficultyLocked(bool),
    AllowCommands(bool),
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Peaceful = 0,
    Easy = 1,
    Normal = 2,
    Hard = 3,
}

impl Difficulty {
    fn name(self) -> &'static str {
        match self {
            Self::Peaceful => "peaceful",
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDetails {
    name: Option<String>,
    version: Option<String>,
    data_version: Option<i32>,
    game_mode: Option<i32>,
    difficulty: String,
    hardcore: bool,
    difficulty_locked: bool,
    allow_commands: bool,
    spawn: SpawnDetails,
    time_ticks: String,
    last_played: Option<i64>,
    was_modded: bool,
    resource_packs: Option<Vec<WorldPack>>,
    data_packs: Option<Vec<WorldPack>>,
}

#[derive(Serialize)]
struct WorldPack {
    path: String,
    name: Option<String>,
    description: Option<String>,
}

#[derive(Serialize)]
struct SpawnDetails {
    dimension: String,
    pos: [i32; 3],
    pitch: f32,
    yaw: f32,
}

#[derive(Deserialize)]
struct LevelFile {
    #[serde(rename = "Data")]
    data: LevelData,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LevelData {
    level_name: Option<String>,
    version: Option<LevelVersion>,
    data_version: Option<i32>,
    game_type: Option<i32>,
    difficulty: Option<i8>,
    difficulty_locked: Option<i8>,
    #[serde(rename = "difficulty_settings")]
    difficulty_settings: Option<DifficultySettings>,
    #[serde(rename = "hardcore")]
    hardcore: Option<i8>,
    #[serde(rename = "allowCommands")]
    allow_commands: Option<i8>,
    #[serde(rename = "spawn")]
    spawn: Option<SpawnData>,
    spawn_x: Option<i32>,
    spawn_y: Option<i32>,
    spawn_z: Option<i32>,
    spawn_angle: Option<f32>,
    time: Option<i64>,
    last_played: Option<i64>,
    was_modded: Option<i8>,
}

#[derive(Default, Deserialize)]
struct DifficultySettings {
    difficulty: Option<String>,
    hardcore: Option<i8>,
    locked: Option<i8>,
}

#[derive(Default, Deserialize)]
struct SpawnData {
    dimension: Option<String>,
    pos: Option<fastnbt::IntArray>,
    pitch: Option<f32>,
    yaw: Option<f32>,
}

#[derive(Deserialize)]
struct LevelVersion {
    #[serde(rename = "Name")]
    name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSummary {
    name: String,
    world_name: Option<String>,
}

pub fn list_saves(instance_path: &Path) -> io::Result<Vec<SaveSummary>> {
    let entries = match fs::read_dir(instance_path.join("saves")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    let mut saves = Vec::new();
    for entry in entries {
        let entry = entry?;
        let world = entry.path();
        if !world.is_dir() {
            continue;
        }

        let level = world.join("level.dat");
        match fs::metadata(&level) {
            Ok(metadata) if metadata.is_file() => {
                let world_name = read_level_bytes(&level)
                    .and_then(|bytes| parse_level(&bytes))
                    .ok()
                    .and_then(|file| file.data.level_name);
                saves.push(SaveSummary {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    world_name,
                });
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    saves.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    Ok(saves)
}

pub(crate) fn level_path(instance_path: &Path, save_folder: &str) -> io::Result<PathBuf> {
    let mut components = Path::new(save_folder).components();
    if !matches!(components.next(), Some(Component::Normal(name)) if name == save_folder)
        || components.next().is_some()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid save folder",
        ));
    }

    Ok(instance_path
        .join("saves")
        .join(save_folder)
        .join("level.dat"))
}

pub(crate) fn read_level_bytes(path: &Path) -> io::Result<Vec<u8>> {
    let level_file = fs::File::open(path)?;
    let mut level_bytes = Vec::new();
    GzDecoder::new(level_file)
        .take(MAX_LEVEL_DATA_SIZE + 1)
        .read_to_end(&mut level_bytes)?;
    if level_bytes.len() as u64 > MAX_LEVEL_DATA_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "level.dat is too large",
        ));
    }

    Ok(level_bytes)
}

fn parse_level(bytes: &[u8]) -> io::Result<LevelFile> {
    fastnbt::from_bytes(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub fn read_save_details(instance_path: &Path, save_folder: &str) -> io::Result<SaveDetails> {
    let path = level_path(instance_path, save_folder)?;
    let level_bytes = read_level_bytes(&path)?;
    let LevelFile { data } = parse_level(&level_bytes)?;
    Ok(save_details(data, &path))
}

fn read_zip_pack_metadata(path: &Path) -> Option<serde_json::Value> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    read_pack_metadata(archive.by_name("pack.mcmeta").ok()?)
}

fn read_pack_metadata(source: impl Read) -> Option<serde_json::Value> {
    let mut text = String::new();
    source
        .take(MAX_PACK_METADATA_SIZE + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > MAX_PACK_METADATA_SIZE {
        return None;
    }
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn pack_text(value: &serde_json::Value) -> Option<String> {
    fn append(value: &serde_json::Value, text: &mut String) {
        match value {
            serde_json::Value::String(value) => text.push_str(value),
            serde_json::Value::Array(parts) => {
                for part in parts {
                    append(part, text);
                }
            }
            serde_json::Value::Object(object) => {
                if let Some(content) = object
                    .get("text")
                    .or_else(|| object.get("fallback"))
                    .or_else(|| object.get("translate"))
                {
                    append(content, text);
                }
                if let Some(extra) = object.get("extra") {
                    append(extra, text);
                }
            }
            _ => {}
        }
    }

    let mut text = String::new();
    append(value, &mut text);
    (!text.trim().is_empty()).then_some(text)
}

fn world_pack(path: String, metadata: Option<serde_json::Value>) -> WorldPack {
    let pack = metadata.as_ref().and_then(|value| value.get("pack"));
    WorldPack {
        path,
        name: pack
            .and_then(|pack| pack.get("name"))
            .and_then(pack_text)
            .or_else(|| metadata.as_ref()?.get("name").and_then(pack_text)),
        description: pack
            .and_then(|pack| pack.get("description"))
            .and_then(pack_text),
    }
}

fn world_resource_packs(world: &Path) -> io::Result<Vec<WorldPack>> {
    let mut packs = Vec::new();
    for name in ["resourcepacks/resources.zip", "resources.zip"] {
        let path = world.join(name);
        match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => {
                packs.push(world_pack(name.to_owned(), read_zip_pack_metadata(&path)));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(packs)
}

fn world_data_packs(world: &Path) -> io::Result<Vec<WorldPack>> {
    let entries = match fs::read_dir(world.join("datapacks")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut packs = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let metadata_path = path.join("pack.mcmeta");
        let metadata = if path.extension().is_some_and(|ext| ext == "zip") && path.is_file() {
            read_zip_pack_metadata(&path)
        } else if path.is_dir() && metadata_path.is_file() {
            fs::File::open(metadata_path)
                .ok()
                .and_then(read_pack_metadata)
        } else {
            continue;
        };
        packs.push(world_pack(
            entry.file_name().to_string_lossy().into_owned(),
            metadata,
        ));
    }
    packs.sort_unstable_by(|left, right| left.path.cmp(&right.path));
    Ok(packs)
}

fn save_details(data: LevelData, level_path: &Path) -> SaveDetails {
    let settings = data.difficulty_settings.unwrap_or_default();
    let difficulty = settings.difficulty.unwrap_or_else(|| {
        match data.difficulty {
            Some(0) => "peaceful",
            Some(1) => "easy",
            Some(3) => "hard",
            _ => "normal",
        }
        .to_owned()
    });
    let spawn = data.spawn.unwrap_or_default();
    let world = level_path.with_file_name("");
    SaveDetails {
        name: data.level_name,
        version: data.version.and_then(|version| version.name),
        data_version: data.data_version,
        game_mode: data.game_type,
        difficulty,
        hardcore: settings.hardcore.or(data.hardcore).unwrap_or_default() != 0,
        difficulty_locked: settings
            .locked
            .or(data.difficulty_locked)
            .unwrap_or_default()
            != 0,
        allow_commands: data
            .allow_commands
            .map_or(data.game_type == Some(1), |enabled| enabled != 0),
        spawn: SpawnDetails {
            dimension: spawn
                .dimension
                .unwrap_or_else(|| "minecraft:overworld".to_owned()),
            pos: spawn
                .pos
                .and_then(|pos| pos.into_inner().try_into().ok())
                .unwrap_or([
                    data.spawn_x.unwrap_or_default(),
                    data.spawn_y.unwrap_or_default(),
                    data.spawn_z.unwrap_or_default(),
                ]),
            pitch: spawn.pitch.unwrap_or_default(),
            yaw: spawn.yaw.or(data.spawn_angle).unwrap_or_default(),
        },
        time_ticks: data.time.unwrap_or_default().to_string(),
        last_played: data.last_played,
        was_modded: data.was_modded.unwrap_or_default() != 0,
        resource_packs: world_resource_packs(&world).ok(),
        data_packs: world_data_packs(&world).ok(),
    }
}

fn append_string_payload(tag: &mut Vec<u8>, value: &str) -> io::Result<()> {
    let encoded = cesu8::to_java_cesu8(value);
    let length = u16::try_from(encoded.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "世界名称太长。"))?;
    tag.extend(length.to_be_bytes());
    tag.extend_from_slice(&encoded);
    Ok(())
}

fn named_tag(kind: u8, name: &str, payload: &[u8]) -> Vec<u8> {
    let mut tag = vec![kind];
    tag.extend((name.len() as u16).to_be_bytes());
    tag.extend_from_slice(name.as_bytes());
    tag.extend_from_slice(payload);
    tag
}

fn difficulty_edit(
    original: &[u8],
    data: &LevelData,
    legacy: (&str, Vec<u8>),
    modern: (&str, Vec<u8>),
) -> io::Result<(std::ops::Range<usize>, Vec<u8>)> {
    if data.difficulty_settings.is_some() {
        let range = tag_range(original, &["Data", "difficulty_settings"], modern.0)?;
        Ok((range, modern.1))
    } else if data.data_version >= Some(DIFFICULTY_SETTINGS_DATA_VERSION) {
        let range = tag_range(original, &["Data"], "difficulty_settings")?;
        let mut compound = named_tag(10, "difficulty_settings", &modern.1);
        compound.push(0);
        Ok((range, compound))
    } else {
        let range = tag_range(original, &["Data"], legacy.0)?;
        Ok((range, legacy.1))
    }
}

pub fn edit_save(
    instance_path: &Path,
    save_folder: &str,
    edit: SaveEdit,
) -> io::Result<SaveDetails> {
    let _guard = SAVE_EDIT_LOCK
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let path = level_path(instance_path, save_folder)?;
    let original = read_level_bytes(&path)?;
    let LevelFile { data } = parse_level(&original)?;
    let (range, replacement) = match edit {
        SaveEdit::Name(name) => {
            let name = name.trim();
            if name.is_empty() || name.chars().any(char::is_control) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "请输入有效的世界名称。",
                ));
            }
            let mut tag = b"\x08\x00\x09LevelName".to_vec();
            append_string_payload(&mut tag, name)?;
            (tag_range(&original, &["Data"], "LevelName")?, tag)
        }
        SaveEdit::GameMode(mode) => {
            if !(0..=3).contains(&mode) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "无效的默认游戏模式。",
                ));
            }
            let range = tag_range(&original, &["Data"], "GameType")?;
            (range, named_tag(3, "GameType", &mode.to_be_bytes()))
        }
        SaveEdit::Difficulty(difficulty) => {
            let mut tag = named_tag(8, "difficulty", &[]);
            append_string_payload(&mut tag, difficulty.name())?;
            difficulty_edit(
                &original,
                &data,
                (
                    "Difficulty",
                    named_tag(1, "Difficulty", &[difficulty as u8]),
                ),
                ("difficulty", tag),
            )?
        }
        SaveEdit::Hardcore(enabled) => {
            let tag = named_tag(1, "hardcore", &[u8::from(enabled)]);
            difficulty_edit(
                &original,
                &data,
                ("hardcore", tag.clone()),
                ("hardcore", tag),
            )?
        }
        SaveEdit::DifficultyLocked(enabled) => {
            let payload = [u8::from(enabled)];
            difficulty_edit(
                &original,
                &data,
                (
                    "DifficultyLocked",
                    named_tag(1, "DifficultyLocked", &payload),
                ),
                ("locked", named_tag(1, "locked", &payload)),
            )?
        }
        SaveEdit::AllowCommands(enabled) => {
            let mut tag = b"\x01\x00\x0dallowCommands".to_vec();
            tag.push(u8::from(enabled));
            (tag_range(&original, &["Data"], "allowCommands")?, tag)
        }
    };

    if original[range.clone()] == replacement {
        return Ok(save_details(data, &path));
    }
    let updated_size = original.len() - range.len() + replacement.len();
    if updated_size as u64 > MAX_LEVEL_DATA_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "level.dat is too large",
        ));
    }
    let mut updated = Vec::with_capacity(updated_size);
    updated.extend_from_slice(&original[..range.start]);
    updated.extend_from_slice(&replacement);
    updated.extend_from_slice(&original[range.end..]);
    let details = save_details(parse_level(&updated)?.data, &path);
    let mut temporary = tempfile::NamedTempFile::new_in(path.with_file_name(""))?;
    let mut writer = GzEncoder::new(temporary.as_file_mut(), Compression::default());
    writer.write_all(&updated)?;
    writer.finish()?;
    temporary
        .as_file()
        .set_permissions(fs::metadata(&path)?.permissions())?;
    temporary.as_file().sync_all()?;

    if read_level_bytes(&path)? != original {
        return Err(io::Error::other(
            "存档在保存期间发生了变化，请关闭世界后重试。",
        ));
    }
    temporary.persist(&path).map_err(|error| error.error)?;
    Ok(details)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_pack_files_and_folders_in_the_selected_world() {
        let instance = tempfile::tempdir().unwrap();
        let level = level_path(instance.path(), "World").unwrap();
        let world = level.parent().unwrap();
        fs::create_dir_all(world).unwrap();
        let mut writer = GzEncoder::new(fs::File::create(&level).unwrap(), Compression::default());
        writer
            .write_all(b"\x0a\x00\x00\x0a\x00\x04Data\x00\x00")
            .unwrap();
        writer.finish().unwrap();

        let empty = read_save_details(instance.path(), "World").unwrap();
        assert!(empty.resource_packs.unwrap().is_empty());
        assert!(empty.data_packs.unwrap().is_empty());

        fs::create_dir(world.join("resourcepacks")).unwrap();
        let write_pack = |path: &str, metadata: &str| {
            let mut archive = zip::ZipWriter::new(fs::File::create(world.join(path)).unwrap());
            archive
                .start_file("pack.mcmeta", zip::write::SimpleFileOptions::default())
                .unwrap();
            archive.write_all(metadata.as_bytes()).unwrap();
            archive.finish().unwrap();
        };
        write_pack(
            "resourcepacks/resources.zip",
            r#"{"pack":{"name":"My Pack","description":{"text":"A world pack","extra":[" with textures"]}}}"#,
        );
        write_pack(
            "resources.zip",
            r#"{"pack":{"description":"Legacy textures"}}"#,
        );
        fs::create_dir_all(world.join("datapacks/folder-pack")).unwrap();
        fs::write(
            world.join("datapacks/folder-pack/pack.mcmeta"),
            br#"{"pack":{"description":["First line\n",{"text":"Second line"}]}}"#,
        )
        .unwrap();
        write_pack(
            "datapacks/archive.zip",
            r#"{"pack":{"name":"Archive Pack","description":"Pack from a ZIP"}}"#,
        );
        fs::write(world.join("datapacks/broken.zip"), []).unwrap();
        fs::write(world.join("datapacks/readme.txt"), []).unwrap();
        fs::create_dir(world.join("datapacks/other-folder")).unwrap();

        let details = read_save_details(instance.path(), "World").unwrap();
        let packs = details.resource_packs.unwrap();
        assert_eq!(packs.len(), 2);
        assert_eq!(packs[0].path, "resourcepacks/resources.zip");
        assert_eq!(packs[0].name.as_deref(), Some("My Pack"));
        assert_eq!(
            packs[0].description.as_deref(),
            Some("A world pack with textures")
        );
        assert_eq!(packs[1].path, "resources.zip");
        assert_eq!(packs[1].name, None);
        assert_eq!(packs[1].description.as_deref(), Some("Legacy textures"));
        let packs = details.data_packs.unwrap();
        assert_eq!(packs.len(), 3);
        assert_eq!(packs[0].path, "archive.zip");
        assert_eq!(packs[0].name.as_deref(), Some("Archive Pack"));
        assert_eq!(packs[0].description.as_deref(), Some("Pack from a ZIP"));
        assert_eq!(packs[1].path, "broken.zip");
        assert_eq!(packs[1].name, None);
        assert_eq!(packs[1].description, None);
        assert_eq!(packs[2].path, "folder-pack");
        assert_eq!(packs[2].name, None);
        assert_eq!(
            packs[2].description.as_deref(),
            Some("First line\nSecond line")
        );
    }

    #[test]
    fn rename_preserves_nbt_and_supports_missing_name() {
        // Named root, Data compound, and an unrelated Mod tag.
        let prefix = b"\x0a\x00\x04Root\x0a\x00\x04Data\x03\x00\x03Mod\x00\x00\x00\x07";
        let original_name = b"\x08\x00\x09LevelName\x00\x03Old";
        for initial_name in [&original_name[..], &[]] {
            let instance = tempfile::tempdir().unwrap();
            let path = level_path(instance.path(), "World").unwrap();
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut writer =
                GzEncoder::new(fs::File::create(&path).unwrap(), Compression::default());
            writer
                .write_all(&[prefix.as_slice(), initial_name, b"\x00\x00"].concat())
                .unwrap();
            writer.finish().unwrap();

            assert!(edit_save(instance.path(), "World", SaveEdit::Name("  ".into())).is_err());
            assert!(edit_save(instance.path(), "../World", SaveEdit::Name("New".into())).is_err());
            assert_eq!(
                edit_save(instance.path(), "World", SaveEdit::Name(" Test 🧱 ".into()))
                    .unwrap()
                    .name
                    .as_deref(),
                Some("Test 🧱")
            );
            let updated = read_level_bytes(&path).unwrap();
            let range = tag_range(&updated, &["Data"], "LevelName").unwrap();
            assert_eq!(&updated[..range.start], prefix);
            assert_eq!(&updated[range.end..], b"\x00\x00");
            let summaries = list_saves(instance.path()).unwrap();
            assert_eq!(summaries[0].name, "World");
            assert_eq!(summaries[0].world_name.as_deref(), Some("Test 🧱"));
            assert_eq!(
                read_save_details(instance.path(), "World")
                    .unwrap()
                    .name
                    .as_deref(),
                Some("Test 🧱")
            );
        }
    }

    #[test]
    fn reads_was_modded_and_defaults_to_false() {
        let world = tempfile::tempdir().unwrap();
        let path = world.path().join("level.dat");
        for (tag, expected) in [
            (&b""[..], false),
            (&b"\x01\x00\x09WasModded\x00"[..], false),
            (&b"\x01\x00\x09WasModded\x01"[..], true),
        ] {
            let bytes = [&b"\x0a\x00\x00\x0a\x00\x04Data"[..], tag, b"\x00\x00"].concat();
            assert_eq!(
                save_details(parse_level(&bytes).unwrap().data, &path).was_modded,
                expected
            );
        }
    }

    #[test]
    fn edits_settings_in_legacy_and_modern_saves() {
        let start = b"\x0a\x00\x00\x0a\x00\x04Data\x03\x00\x08GameType\x00\x00\x00\x01";
        let end = b"\x0a\x00\x03Mod\x01\x00\x0dallowCommands\x01\x00\x00\x00";
        let legacy = b"\x01\x00\x0aDifficulty\x01";
        let modern = b"\x0a\x00\x13difficulty_settings\x01\x00\x06locked\x01\x08\x00\x0adifficulty\x00\x04easy\x00";
        let modern_missing = b"\x03\x00\x0bDataVersion\x00\x00\x13\x9f";
        for (initial, parents, tag, expected, locked) in [
            (
                legacy.as_slice(),
                &["Data"][..],
                "Difficulty",
                b"\x01\x00\x0aDifficulty\x03".as_slice(),
                false,
            ),
            (
                modern.as_slice(),
                &["Data", "difficulty_settings"][..],
                "difficulty",
                b"\x08\x00\x0adifficulty\x00\x04hard".as_slice(),
                true,
            ),
            (
                modern_missing.as_slice(),
                &["Data", "difficulty_settings"][..],
                "difficulty",
                b"\x08\x00\x0adifficulty\x00\x04hard".as_slice(),
                false,
            ),
        ] {
            let instance = tempfile::tempdir().unwrap();
            let path = level_path(instance.path(), "World").unwrap();
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut writer =
                GzEncoder::new(fs::File::create(&path).unwrap(), Compression::default());
            writer
                .write_all(&[start.as_slice(), initial, end].concat())
                .unwrap();
            writer.finish().unwrap();

            let edited = edit_save(
                instance.path(),
                "World",
                SaveEdit::Difficulty(Difficulty::Hard),
            )
            .unwrap();
            assert_eq!(edited.difficulty, "hard");
            assert_eq!(edited.difficulty_locked, locked);
            assert!(edited.allow_commands);
            let updated = read_level_bytes(&path).unwrap();
            assert_eq!(
                &updated[tag_range(&updated, parents, tag).unwrap()],
                expected
            );
            let mod_compound = &end[..end.len() - 2];
            assert!(
                updated
                    .windows(mod_compound.len())
                    .any(|bytes| bytes == mod_compound)
            );

            edit_save(instance.path(), "World", SaveEdit::AllowCommands(false)).unwrap();
            let details = read_save_details(instance.path(), "World").unwrap();
            assert_eq!(details.difficulty, "hard");
            assert!(!details.allow_commands);
            let after_commands = read_level_bytes(&path).unwrap();
            let commands = tag_range(&after_commands, &["Data"], "allowCommands").unwrap();
            assert_eq!(
                &after_commands[commands.clone()],
                b"\x01\x00\x0dallowCommands\x00"
            );
            assert_eq!(
                [
                    &after_commands[..commands.start],
                    &after_commands[commands.end..]
                ]
                .concat(),
                updated
            );

            assert!(edit_save(instance.path(), "World", SaveEdit::GameMode(4)).is_err());
            assert_eq!(read_level_bytes(&path).unwrap(), after_commands);
            edit_save(instance.path(), "World", SaveEdit::GameMode(2)).unwrap();
            edit_save(instance.path(), "World", SaveEdit::Hardcore(true)).unwrap();
            edit_save(
                instance.path(),
                "World",
                SaveEdit::DifficultyLocked(!locked),
            )
            .unwrap();
            let details = read_save_details(instance.path(), "World").unwrap();
            assert_eq!(details.game_mode, Some(2));
            assert!(details.hardcore);
            assert_eq!(details.difficulty_locked, !locked);
            assert_eq!(details.difficulty, "hard");
            assert!(!details.allow_commands);

            let after_settings = read_level_bytes(&path).unwrap();
            let game_type = tag_range(&after_settings, &["Data"], "GameType").unwrap();
            assert_eq!(
                &after_settings[game_type],
                b"\x03\x00\x08GameType\x00\x00\x00\x02"
            );
            let hardcore = tag_range(&after_settings, parents, "hardcore").unwrap();
            assert_eq!(&after_settings[hardcore], b"\x01\x00\x08hardcore\x01");
            let lock_name = if parents.len() == 1 {
                "DifficultyLocked"
            } else {
                "locked"
            };
            let lock = tag_range(&after_settings, parents, lock_name).unwrap();
            assert_eq!(
                &after_settings[lock],
                named_tag(1, lock_name, &[u8::from(!locked)])
            );
            assert!(
                after_settings
                    .windows(mod_compound.len())
                    .any(|bytes| bytes == mod_compound)
            );
            assert!(
                !edit_save(instance.path(), "World", SaveEdit::Hardcore(false))
                    .unwrap()
                    .hardcore
            );
        }
    }
}
