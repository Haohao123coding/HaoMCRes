use crate::{
    nbt::tag_range,
    resources::{SCHEMATIC_EDIT_LOCK, schematic_file},
};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, Metadata as FileMetadata},
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    time::UNIX_EPOCH,
};

mod entities;
mod preview;
pub(crate) mod replace;
pub use preview::{SchematicPreview, read_schematic_preview};

const MAX_NBT_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchematicDetails {
    size_bytes: u64,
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
    total_blocks: Option<i64>,
    entity_count: usize,
    region_count: Option<i32>,
    data_version: Option<i32>,
    format_version: Option<i32>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Tags {
    #[serde(default, alias = "entities")]
    entities: entities::EntityList,
    #[serde(default)]
    regions: std::collections::BTreeMap<String, entities::EntityRegion>,
    metadata: Option<Metadata>,
    #[serde(rename = "author")]
    root_author: Option<String>,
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
    total_blocks: Option<i64>,
    region_count: Option<i32>,
}

#[derive(Clone, Copy, Default, Deserialize)]
struct Dimensions {
    x: i32,
    y: i32,
    z: i32,
}

impl Dimensions {
    fn axes(self) -> [i64; 3] {
        [self.x, self.y, self.z].map(i64::from)
    }

    fn region_start(self, size: Self) -> [i64; 3] {
        let position = self.axes();
        let size = size.axes();
        std::array::from_fn(|axis| position[axis] + (size[axis] + 1).min(0))
    }
}

#[derive(Deserialize)]
struct SpongeFile {
    #[serde(rename = "Schematic")]
    schematic: Option<Tags>,
}

fn read_nbt(path: &Path) -> io::Result<(Vec<u8>, bool)> {
    let mut file = BufReader::new(File::open(path)?);
    let compressed = file.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    let reader: Box<dyn Read> = if compressed {
        Box::new(GzDecoder::new(file))
    } else {
        Box::new(file)
    };
    let mut bytes = Vec::new();
    reader.take(MAX_NBT_BYTES + 1).read_to_end(&mut bytes)?;
    check_nbt_size(bytes.len())?;
    Ok((bytes, compressed))
}

fn check_nbt_size(size: usize) -> io::Result<()> {
    if size as u64 > MAX_NBT_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "投影数据过大。"));
    }
    Ok(())
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn parse_tags(bytes: &[u8], extension: &str) -> io::Result<(Tags, bool)> {
    let invalid_nbt = |error| io::Error::new(io::ErrorKind::InvalidData, error);
    if extension == "schem"
        && let Some(tags) = fastnbt::from_bytes::<SpongeFile>(bytes)
            .map_err(invalid_nbt)?
            .schematic
    {
        return Ok((tags, true));
    }
    fastnbt::from_bytes(bytes)
        .map(|tags| (tags, false))
        .map_err(invalid_nbt)
}

fn read_metadata(path: &Path) -> io::Result<SchematicMetadata> {
    let extension = extension(path);
    if !matches!(
        extension.as_str(),
        "litematic" | "schem" | "schematic" | "nbt"
    ) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "此投影格式不支持编辑作者。",
        ));
    }
    let (bytes, _) = read_nbt(path)?;
    let (tags, _) = parse_tags(&bytes, &extension)?;
    Ok(metadata_from_tags(tags))
}

fn metadata_from_tags(tags: Tags) -> SchematicMetadata {
    let entity_count = entities::count(&tags);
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
    SchematicMetadata {
        name: metadata.name,
        author: metadata.author.or(tags.root_author),
        description: metadata.description,
        dimensions,
        total_blocks: metadata.total_blocks,
        entity_count,
        region_count: metadata.region_count,
        data_version: tags.minecraft_data_version.or(tags.data_version),
        format_version: tags.version,
    }
}

pub fn read_schematic_details(
    instance_path: &Path,
    relative_path: &Path,
) -> io::Result<SchematicDetails> {
    let (path, file) = schematic_file(instance_path, relative_path)?;
    Ok(schematic_details(&file, read_metadata(&path).ok()))
}

fn schematic_details(file: &FileMetadata, metadata: Option<SchematicMetadata>) -> SchematicDetails {
    let modified_at = file
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|elapsed| elapsed.as_millis().try_into().ok());
    SchematicDetails {
        size_bytes: file.len(),
        modified_at,
        metadata,
    }
}

pub fn set_schematic_author(
    instance_path: &Path,
    relative_path: &Path,
    author: &str,
) -> io::Result<SchematicDetails> {
    let author = author.trim();
    if author.chars().any(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "请输入有效的作者名称。",
        ));
    }
    let encoded = cesu8::to_java_cesu8(author);
    let length = u16::try_from(encoded.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "作者名称太长。"))?;
    let _guard = SCHEMATIC_EDIT_LOCK
        .lock()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let (path, file) = schematic_file(instance_path, relative_path)?;
    let extension = extension(&path);
    if !matches!(
        extension.as_str(),
        "litematic" | "schem" | "schematic" | "nbt"
    ) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "此投影格式不支持编辑作者。",
        ));
    }
    let (original, compressed) = read_nbt(&path)?;
    let (tags, wrapped) = parse_tags(&original, &extension)?;
    let parents: &[&str] = if wrapped { &["Schematic"] } else { &[] };
    let mut updated = original.clone();
    let mut replacement = Vec::new();
    let range = if tags.metadata.is_some() {
        let mut metadata_parents = parents.to_vec();
        metadata_parents.push("Metadata");
        tag_range(&updated, &metadata_parents, "Author")?
    } else {
        replacement.extend_from_slice(b"\x0a\x00\x08Metadata");
        tag_range(&updated, parents, "Metadata")?
    };
    replacement.extend_from_slice(b"\x08\x00\x06Author");
    replacement.extend(length.to_be_bytes());
    replacement.extend_from_slice(&encoded);
    if tags.metadata.is_none() {
        replacement.push(0);
    }
    updated.splice(range, replacement);

    // Vanilla structure files can also store the author at the root.
    if extension == "nbt" || tags.root_author.is_some() {
        let range = tag_range(&updated, parents, "author")?;
        let mut replacement = b"\x08\x00\x06author".to_vec();
        replacement.extend(length.to_be_bytes());
        replacement.extend_from_slice(&encoded);
        updated.splice(range, replacement);
    }
    if updated == original {
        return Ok(schematic_details(&file, Some(metadata_from_tags(tags))));
    }

    check_nbt_size(updated.len())?;
    let (updated_tags, _) = parse_tags(&updated, &extension)?;
    let temporary = prepare_file(&path, &file, &updated, compressed)?;
    let details = schematic_details(
        &temporary.as_file().metadata()?,
        Some(metadata_from_tags(updated_tags)),
    );
    if read_nbt(&path)? != (original, compressed) {
        return Err(io::Error::other(
            "投影文件在保存期间发生了变化，请重新打开后再试。",
        ));
    }
    temporary.persist(&path).map_err(|error| error.error)?;
    Ok(details)
}

fn prepare_file(
    path: &Path,
    file: &FileMetadata,
    updated: &[u8],
    compressed: bool,
) -> io::Result<tempfile::NamedTempFile> {
    let mut temporary = tempfile::NamedTempFile::new_in(path.with_file_name(""))?;
    if compressed {
        let mut writer = GzEncoder::new(temporary.as_file_mut(), Compression::default());
        writer.write_all(updated)?;
        writer.finish()?;
    } else {
        temporary.write_all(updated)?;
    }
    temporary.as_file().set_permissions(file.permissions())?;
    temporary.as_file().sync_all()?;
    Ok(temporary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastnbt::{Value, Value::*};
    use std::{collections::HashMap, fs};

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

    #[test]
    fn edits_schematic_authors_and_preserves_other_tags_and_compression() {
        let instance = tempfile::tempdir().unwrap();
        fs::create_dir(instance.path().join("schematics")).unwrap();
        let root = b"\x0a\x00\x04Root";
        let blocks = b"\x07\x00\x06Blocks\x00\x00\x00\x02\x01\x02";
        let metadata =
            b"\x0a\x00\x08Metadata\x08\x00\x04Name\x00\x04Keep\x08\x00\x06Author\x00\x03Old\x00";
        let wrapper = b"\x0a\x00\x09Schematic";
        let fixtures: [(&str, &[&[u8]], bool); 5] = [
            ("Tower.litematic", &[root, blocks, metadata, b"\x00"], true),
            ("Flat.schem", &[root, blocks, b"\x00"], false),
            ("Wrapped.schem", &[root, wrapper, blocks, b"\x00\x00"], true),
            (
                "Legacy.schematic",
                &[root, blocks, metadata, b"\x00"],
                false,
            ),
            (
                "Vanilla.nbt",
                &[root, blocks, b"\x08\x00\x06author\x00\x03Old\x00"],
                true,
            ),
        ];
        for (name, pieces, compressed) in fixtures {
            let relative_path = Path::new("schematics").join(name);
            let path = instance.path().join(&relative_path);
            let original = pieces.concat();
            if compressed {
                let mut writer =
                    GzEncoder::new(File::create(&path).unwrap(), Compression::default());
                writer.write_all(&original).unwrap();
                writer.finish().unwrap();
            } else {
                fs::write(&path, &original).unwrap();
            }
            let details =
                set_schematic_author(instance.path(), &relative_path, " 新作者 🧱 ").unwrap();
            assert_eq!(details.size_bytes, fs::metadata(&path).unwrap().len());
            let reloaded = read_schematic_details(instance.path(), &relative_path)
                .unwrap()
                .metadata
                .unwrap();
            assert_eq!(reloaded.author.as_deref(), Some("新作者 🧱"));
            let (updated, updated_compression) = read_nbt(&path).unwrap();
            assert_eq!(updated_compression, compressed);
            assert!(updated.starts_with(root));
            assert!(updated.windows(blocks.len()).any(|bytes| bytes == blocks));
            if pieces.contains(&metadata.as_slice()) {
                assert_eq!(reloaded.name.as_deref(), Some("Keep"));
            }
            if name == "Vanilla.nbt" {
                let (tags, _) = parse_tags(&updated, "nbt").unwrap();
                assert_eq!(tags.root_author.as_deref(), Some("新作者 🧱"));
            }
        }
        let relative_path = Path::new("schematics/Tower.litematic");
        let details = set_schematic_author(instance.path(), relative_path, "").unwrap();
        assert_eq!(details.metadata.unwrap().author.as_deref(), Some(""));
    }
}
