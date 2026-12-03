use crate::resources::schematic_file;
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::Path,
    time::UNIX_EPOCH,
};

const MAX_NBT_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchematicDetails {
    modified_at: Option<u64>,
    metadata: Option<SchematicMetadata>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SchematicMetadata {
    name: Option<String>,
    author: Option<String>,
    description: Option<String>,
    dimensions: Option<[i32; 3]>,
    total_blocks: Option<i32>,
    region_count: Option<i32>,
    data_version: Option<i32>,
    format_version: Option<i32>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Tags {
    metadata: Option<Metadata>,
    version: Option<i32>,
    data_version: Option<i32>,
    minecraft_data_version: Option<i32>,
    #[serde(rename = "size")]
    size: Option<Vec<i32>>,
    width: Option<i16>,
    height: Option<i16>,
    length: Option<i16>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Metadata {
    name: Option<String>,
    author: Option<String>,
    description: Option<String>,
    enclosing_size: Option<Dimensions>,
    total_blocks: Option<i32>,
    region_count: Option<i32>,
}

#[derive(Deserialize)]
struct Dimensions {
    x: i32,
    y: i32,
    z: i32,
}

#[derive(Deserialize)]
struct SpongeFile {
    #[serde(rename = "Schematic")]
    schematic: Option<Tags>,
}

fn read_nbt<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let mut file = BufReader::new(File::open(path)?);
    let reader: Box<dyn Read> = if file.fill_buf()?.starts_with(&[0x1f, 0x8b]) {
        Box::new(GzDecoder::new(file))
    } else {
        Box::new(file)
    };
    fastnbt::from_reader(reader.take(MAX_NBT_BYTES))
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn read_metadata(path: &Path) -> io::Result<SchematicMetadata> {
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let tags: Tags = match extension.as_str() {
        "schem" => match read_nbt::<SpongeFile>(path)?.schematic {
            Some(tags) => tags,
            None => read_nbt(path)?,
        },
        "litematic" | "nbt" | "schematic" => read_nbt(path)?,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "unsupported schematic metadata",
            ));
        }
    };
    let metadata = tags.metadata.unwrap_or_default();
    let dimensions = metadata
        .enclosing_size
        .map(|size| [size.x, size.y, size.z])
        .or_else(|| tags.size.and_then(|size| size.try_into().ok()))
        .or_else(|| {
            Some([
                tags.width? as u16 as i32,
                tags.height? as u16 as i32,
                tags.length? as u16 as i32,
            ])
        })
        .filter(|size| size.iter().all(|&axis| axis > 0));
    Ok(SchematicMetadata {
        name: metadata.name,
        author: metadata.author,
        description: metadata.description,
        dimensions,
        total_blocks: metadata.total_blocks,
        region_count: metadata.region_count,
        data_version: tags.minecraft_data_version.or(tags.data_version),
        format_version: tags.version,
    })
}

pub fn read_schematic_details(
    instance_path: &Path,
    relative_path: &Path,
) -> io::Result<SchematicDetails> {
    let (path, file) = schematic_file(instance_path, relative_path)?;
    let modified_at = file
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|elapsed| elapsed.as_millis().try_into().ok());
    Ok(SchematicDetails {
        modified_at,
        metadata: read_metadata(&path).ok(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastnbt::{Value, Value::*};
    use flate2::{Compression, write::GzEncoder};
    use std::{collections::HashMap, fs, io::Write};

    #[test]
    fn reads_schematic_metadata_and_falls_back_to_file_information() {
        let instance = tempfile::tempdir().unwrap();
        fs::create_dir(instance.path().join("schematics")).unwrap();
        let read_fixture = |name: &str, tags: HashMap<&str, Value>, compressed| {
            let relative = Path::new("schematics").join(name);
            let path = instance.path().join(&relative);
            let bytes = fastnbt::to_bytes(&tags).unwrap();
            if compressed {
                let mut writer =
                    GzEncoder::new(File::create(&path).unwrap(), Compression::default());
                writer.write_all(&bytes).unwrap();
                writer.finish().unwrap();
            } else {
                fs::write(&path, bytes).unwrap();
            }
            read_schematic_details(instance.path(), &relative).unwrap()
        };
        let lite = read_fixture(
            "Castle.litematic",
            HashMap::from([
                ("MinecraftDataVersion", Int(4189)),
                (
                    "Metadata",
                    Compound(HashMap::from([
                        ("Author".into(), String("Builder".into())),
                        (
                            "EnclosingSize".into(),
                            Compound(HashMap::from([
                                ("x".into(), Int(21)),
                                ("y".into(), Int(15)),
                                ("z".into(), Int(28)),
                            ])),
                        ),
                        ("TotalBlocks".into(), Int(1700)),
                    ])),
                ),
            ]),
            true,
        )
        .metadata
        .unwrap();
        assert_eq!(lite.author.as_deref(), Some("Builder"));
        assert_eq!(lite.dimensions, Some([21, 15, 28]));
        assert_eq!(lite.total_blocks, Some(1700));
        assert_eq!(lite.data_version, Some(4189));
        let vanilla = read_fixture(
            "Bridge.nbt",
            HashMap::from([("size", List(vec![Int(4), Int(7), Int(11)]))]),
            false,
        )
        .metadata
        .unwrap();
        assert_eq!(vanilla.dimensions, Some([4, 7, 11]));
        let sponge = read_fixture(
            "House.schem",
            HashMap::from([(
                "Schematic",
                Compound(HashMap::from([
                    ("Width".into(), Short(13)),
                    ("Height".into(), Short(6)),
                    ("Length".into(), Short(9)),
                    ("Version".into(), Int(3)),
                ])),
            )]),
            true,
        )
        .metadata
        .unwrap();
        assert_eq!(sponge.dimensions, Some([13, 6, 9]));
        assert_eq!(sponge.format_version, Some(3));
        fs::write(instance.path().join("schematics/broken.nbt"), b"invalid").unwrap();
        let broken =
            read_schematic_details(instance.path(), Path::new("schematics/broken.nbt")).unwrap();
        assert!(broken.modified_at.is_some());
        assert!(broken.metadata.is_none());
    }
}
