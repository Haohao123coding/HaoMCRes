use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Component, Path},
};

const MAX_LEVEL_DATA_SIZE: u64 = 16 * 1024 * 1024;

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

pub fn list_saves(instance_path: &Path) -> io::Result<Vec<String>> {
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

        match fs::metadata(world.join("level.dat")) {
            Ok(metadata) if metadata.is_file() => {
                saves.push(entry.file_name().to_string_lossy().into_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    saves.sort_unstable();
    Ok(saves)
}

pub fn read_save_details(instance_path: &Path, save_folder: &str) -> io::Result<SaveDetails> {
    let mut components = Path::new(save_folder).components();
    if !matches!(components.next(), Some(Component::Normal(name)) if name == save_folder)
        || components.next().is_some()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid save folder",
        ));
    }

    let level_file = fs::File::open(
        instance_path
            .join("saves")
            .join(save_folder)
            .join("level.dat"),
    )?;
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

    let LevelFile { data } = fastnbt::from_bytes(&level_bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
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
