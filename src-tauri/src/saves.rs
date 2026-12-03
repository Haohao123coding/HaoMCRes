use fastnbt::stream::{Parser, Value};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Cursor, Read, Write},
    ops::Range,
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

const MAX_LEVEL_DATA_SIZE: u64 = 16 * 1024 * 1024;
const LEVEL_NAME_TAG_HEADER: &[u8] = b"\x08\x00\x09LevelName";
static RENAME_LOCK: Mutex<()> = Mutex::new(());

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

fn level_path(instance_path: &Path, save_folder: &str) -> io::Result<PathBuf> {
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

fn read_level_bytes(path: &Path) -> io::Result<Vec<u8>> {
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
    let level_bytes = read_level_bytes(&level_path(instance_path, save_folder)?)?;
    let LevelFile { data } = parse_level(&level_bytes)?;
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
    Ok(SaveDetails {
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
    })
}

// Locate the original tag so rewriting its name preserves every other NBT byte.
fn level_name_range(bytes: &[u8]) -> io::Result<Range<usize>> {
    let mut parser = Parser::new(Cursor::new(bytes));
    let (mut depth, mut in_data) = (0, false);
    loop {
        let start = parser.get_ref().position() as usize;
        match parser
            .next()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?
        {
            Value::Compound(Some(name)) if depth == 1 && name == "Data" => {
                in_data = true;
                depth += 1;
            }
            Value::Compound(_) | Value::List(..) => depth += 1,
            Value::CompoundEnd if in_data && depth == 2 => return Ok(start..start),
            Value::CompoundEnd | Value::ListEnd => depth -= 1,
            Value::String(Some(name), _) if in_data && depth == 2 && name == "LevelName" => {
                return Ok(start..parser.get_ref().position() as usize);
            }
            _ => {}
        }
    }
}

pub fn rename_world(instance_path: &Path, save_folder: &str, name: &str) -> io::Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "请输入有效的世界名称。",
        ));
    }
    let encoded = cesu8::to_java_cesu8(name);
    let length = u16::try_from(encoded.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "世界名称太长。"))?;
    let _guard = RENAME_LOCK
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let path = level_path(instance_path, save_folder)?;
    let original = read_level_bytes(&path)?;
    let LevelFile { data } = parse_level(&original)?;
    if data.level_name.as_deref() == Some(name) {
        return Ok(name.to_owned());
    }

    let range = level_name_range(&original)?;
    let updated_size =
        original.len() - range.len() + LEVEL_NAME_TAG_HEADER.len() + 2 + encoded.len();
    if updated_size as u64 > MAX_LEVEL_DATA_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "level.dat is too large",
        ));
    }
    let mut temporary = tempfile::NamedTempFile::new_in(path.with_file_name(""))?;
    let mut writer = GzEncoder::new(temporary.as_file_mut(), Compression::default());
    writer.write_all(&original[..range.start])?;
    writer.write_all(LEVEL_NAME_TAG_HEADER)?;
    writer.write_all(&length.to_be_bytes())?;
    writer.write_all(&encoded)?;
    writer.write_all(&original[range.end..])?;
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
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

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

            assert!(rename_world(instance.path(), "World", "  ").is_err());
            assert!(rename_world(instance.path(), "../World", "New").is_err());
            assert_eq!(
                rename_world(instance.path(), "World", " Test 🧱 ").unwrap(),
                "Test 🧱"
            );
            let updated = read_level_bytes(&path).unwrap();
            let range = level_name_range(&updated).unwrap();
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
}
