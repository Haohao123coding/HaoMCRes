use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

pub(crate) const RESOURCE_PACK_DIRECTORY: &str = "resourcepacks";
const PACK_METADATA_FILE: &str = "pack.mcmeta";
const MAX_PACK_METADATA_SIZE: u64 = 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourcePack {
    name: String,
    relative_path: PathBuf,
    size_bytes: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourcePackDetails {
    name: Option<String>,
    description: Option<String>,
    pack_format: Option<i64>,
    supported_formats: Option<String>,
    min_format: Option<String>,
    max_format: Option<String>,
}

fn has_pack_metadata(path: &Path) -> bool {
    fs::symlink_metadata(path.join(PACK_METADATA_FILE)).is_ok_and(|metadata| metadata.is_file())
}

fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
}

pub fn list_resource_packs(instance_path: &Path) -> io::Result<Vec<ResourcePack>> {
    let directory = Path::new(RESOURCE_PACK_DIRECTORY);
    let entries = match fs::read_dir(instance_path.join(directory)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    let mut packs = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let file_type = entry.file_type()?;
        let path = entry.path();
        let size_bytes = if file_type.is_file() && is_zip(&path) {
            Some(entry.metadata()?.len())
        } else if file_type.is_dir() && has_pack_metadata(&path) {
            None
        } else {
            continue;
        };
        packs.push(ResourcePack {
            relative_path: directory.join(&name),
            name,
            size_bytes,
        });
    }
    packs.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    Ok(packs)
}

pub fn read_resource_pack_details(
    instance_path: &Path,
    name: &str,
) -> io::Result<ResourcePackDetails> {
    if !matches!(Path::new(name).components().next(), Some(Component::Normal(part)) if part == name)
        || (cfg!(windows) && name.contains(':'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid resource pack name",
        ));
    }

    let path = instance_path.join(RESOURCE_PACK_DIRECTORY).join(name);
    let file_type = fs::symlink_metadata(&path)?.file_type();
    let metadata = if file_type.is_dir() && has_pack_metadata(&path) {
        fs::File::open(path.join(PACK_METADATA_FILE))
            .ok()
            .and_then(read_pack_metadata)
    } else if file_type.is_file() && is_zip(&path) {
        read_zip_pack_metadata(&path)
    } else {
        None
    }
    .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "failed to read pack.mcmeta"))?;

    let pack = metadata
        .get("pack")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "missing pack section in pack.mcmeta",
            )
        })?;
    Ok(ResourcePackDetails {
        name: pack_name(&metadata),
        description: pack.get("description").and_then(pack_text),
        pack_format: pack.get("pack_format").and_then(Value::as_i64),
        supported_formats: pack.get("supported_formats").and_then(format_range),
        min_format: pack.get("min_format").and_then(format_version),
        max_format: pack.get("max_format").and_then(format_version),
    })
}

fn format_range(value: &Value) -> Option<String> {
    let (min, max) = match value {
        Value::Array(bounds) => {
            let [min, max] = bounds.as_slice() else {
                return None;
            };
            (min.as_i64()?, max.as_i64()?)
        }
        Value::Object(bounds) => (
            bounds.get("min_inclusive")?.as_i64()?,
            bounds.get("max_inclusive")?.as_i64()?,
        ),
        _ => return Some(value.as_i64()?.to_string()),
    };
    Some(format!("{min}–{max}"))
}

fn format_version(value: &Value) -> Option<String> {
    match value.as_array().map(Vec::as_slice) {
        Some([major, minor]) => Some(format!("{}.{}", major.as_i64()?, minor.as_i64()?)),
        Some([major]) => Some(major.as_i64()?.to_string()),
        _ => Some(value.as_i64()?.to_string()),
    }
}

pub(crate) fn read_zip_pack_metadata(path: &Path) -> Option<Value> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    read_pack_metadata(archive.by_name(PACK_METADATA_FILE).ok()?)
}

pub(crate) fn read_pack_metadata(source: impl Read) -> Option<Value> {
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

pub(crate) fn pack_name(metadata: &Value) -> Option<String> {
    metadata
        .get("pack")
        .and_then(|pack| pack.get("name"))
        .and_then(pack_text)
        .or_else(|| metadata.get("name").and_then(pack_text))
}

pub(crate) fn pack_text(value: &Value) -> Option<String> {
    fn append(value: &Value, text: &mut String) {
        match value {
            Value::String(value) => text.push_str(value),
            Value::Array(parts) => {
                for part in parts {
                    append(part, text);
                }
            }
            Value::Object(object) => {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn lists_and_reads_directory_and_zip_resource_packs() {
        let instance = tempfile::tempdir().unwrap();
        assert!(list_resource_packs(instance.path()).unwrap().is_empty());

        let directory = instance.path().join(RESOURCE_PACK_DIRECTORY);
        fs::create_dir_all(directory.join("Folder Pack")).unwrap();
        fs::create_dir(directory.join("Unrelated Folder")).unwrap();
        fs::write(directory.join("notes.txt"), b"").unwrap();
        fs::write(directory.join("Broken.zip"), b"not a zip").unwrap();
        fs::write(
            directory.join("Folder Pack").join(PACK_METADATA_FILE),
            r#"{"pack":{"name":"Folder title","description":{"text":"First","extra":[" line"]},"min_format":[69,1],"max_format":[75]}}"#,
        )
        .unwrap();

        let file = fs::File::create(directory.join("Archive.ZIP")).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file(PACK_METADATA_FILE, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(
            br#"{"pack":{"description":"Legacy pack","pack_format":16,"supported_formats":{"min_inclusive":16,"max_inclusive":17}}}"#,
        )
        .unwrap();
        zip.finish().unwrap();

        let packs = list_resource_packs(instance.path()).unwrap();
        assert_eq!(
            packs
                .iter()
                .map(|pack| pack.name.as_str())
                .collect::<Vec<_>>(),
            ["Archive.ZIP", "Broken.zip", "Folder Pack"],
        );
        assert!(packs[0].size_bytes.is_some());
        assert!(packs[2].size_bytes.is_none());
        assert_eq!(
            packs[2].relative_path,
            Path::new(RESOURCE_PACK_DIRECTORY).join("Folder Pack")
        );

        let archive = read_resource_pack_details(instance.path(), "Archive.ZIP").unwrap();
        assert_eq!(archive.description.as_deref(), Some("Legacy pack"));
        assert_eq!(archive.pack_format, Some(16));
        assert_eq!(archive.supported_formats.as_deref(), Some("16–17"));
        let folder = read_resource_pack_details(instance.path(), "Folder Pack").unwrap();
        assert_eq!(folder.name.as_deref(), Some("Folder title"));
        assert_eq!(folder.description.as_deref(), Some("First line"));
        assert_eq!(folder.pack_format, None);
        assert_eq!(folder.min_format.as_deref(), Some("69.1"));
        assert_eq!(folder.max_format.as_deref(), Some("75"));
        assert!(read_resource_pack_details(instance.path(), "Broken.zip").is_err());
        assert!(read_resource_pack_details(instance.path(), "../Archive.ZIP").is_err());
    }
}
