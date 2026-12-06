use serde::Deserialize;
use std::{
    collections::HashSet,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};
use zip::ZipArchive;

#[derive(Deserialize)]
struct JarVersion {
    id: Option<String>,
    name: Option<String>,
    world_version: Option<i32>,
}

fn jar_paths(directory: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(directory)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
        })
}

fn match_version(path: &Path, name: Option<&str>, data_version: Option<i32>) -> Option<bool> {
    let mut jar = ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    jar.index_for_name("net/minecraft/client/main/Main.class")?;
    if jar
        .index_for_name("assets/minecraft/textures/block/stone.png")
        .is_none()
        && jar
            .index_for_name("assets/minecraft/textures/blocks/stone.png")
            .is_none()
    {
        return None;
    }

    let version: JarVersion = match jar.by_name("version.json") {
        Ok(file) if file.size() <= 64 * 1024 => {
            serde_json::from_reader(file.take(64 * 1024)).ok()?
        }
        Err(zip::result::ZipError::FileNotFound) if data_version.is_none() => {
            return (name.is_some() && path.file_stem().and_then(|stem| stem.to_str()) == name)
                .then_some(true);
        }
        _ => return None,
    };

    let name_matches =
        name.is_some() && (version.id.as_deref() == name || version.name.as_deref() == name);
    match data_version {
        Some(expected) => (version.world_version == Some(expected)).then_some(name_matches),
        None => name_matches.then_some(true),
    }
}

pub fn find(instance: &Path, name: Option<&str>, data_version: Option<i32>) -> Option<PathBuf> {
    if name.is_none() && data_version.is_none() {
        return None;
    }

    let mut roots: Vec<_> = instance
        .ancestors()
        .take(5)
        .map(Path::to_path_buf)
        .collect();
    if let Some(app_data) = env::var_os("APPDATA").map(PathBuf::from) {
        roots.push(app_data.join(".minecraft"));
        roots.push(app_data.join("PrismLauncher"));
    }

    let mut candidates: Vec<_> = jar_paths(instance).collect();
    for root in roots {
        for versions in [
            root.join("versions"),
            root.join("libraries/com/mojang/minecraft"),
        ] {
            candidates.extend(jar_paths(&versions));
            for entry in fs::read_dir(versions)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
            {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    candidates.extend(jar_paths(&entry.path()));
                }
            }
        }
    }

    candidates.sort_by_cached_key(|path| {
        let exact_filename =
            name.is_some() && path.file_stem().and_then(|stem| stem.to_str()) == name;
        !exact_filename
    });
    let mut seen = HashSet::new();
    let mut data_match = None;
    for path in candidates {
        if !seen.insert(path.clone()) {
            continue;
        }
        match match_version(&path, name, data_version) {
            Some(true) => return Some(path),
            Some(false) if data_match.is_none() => data_match = Some(path),
            _ => {}
        }
    }
    data_match
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn finds_renamed_client_by_data_version_and_rejects_wrong_or_server_jars() {
        let root = tempfile::tempdir().unwrap();
        let instance = root.path().join("versions/instance");
        let versions = root.path().join("versions/vanilla");
        fs::create_dir_all(&instance).unwrap();
        fs::create_dir_all(&versions).unwrap();
        let matching = versions.join("renamed.jar");
        for (path, version, is_client) in [
            (instance.join("test-version.jar"), 990_001, true),
            (versions.join("server.jar"), 990_002, false),
            (matching.clone(), 990_002, true),
        ] {
            let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("version.json", options).unwrap();
            write!(
                zip,
                r#"{{"name":"test-version","world_version":{version}}}"#
            )
            .unwrap();
            if is_client {
                zip.start_file("net/minecraft/client/main/Main.class", options)
                    .unwrap();
                zip.start_file("assets/minecraft/textures/block/stone.png", options)
                    .unwrap();
            }
            zip.finish().unwrap();
        }
        assert_eq!(
            find(&instance, Some("test-version"), Some(990_002)),
            Some(matching.clone())
        );
        assert_eq!(find(&instance, None, Some(990_002)), Some(matching));
        assert_eq!(find(&instance, Some("test-version"), Some(990_003)), None);
    }
}
