use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    env,
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
};
use zip::ZipArchive;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientResources {
    client_jar_path: Option<PathBuf>,
    biome_names: HashMap<String, String>,
}

pub fn read_resources(
    instance: &Path,
    version: Option<&str>,
    data_version: Option<i32>,
) -> ClientResources {
    let client_jar_path = find(instance, version, data_version);
    let biome_names = client_jar_path
        .as_deref()
        .map(|jar| biome_names(instance, jar, version))
        .unwrap_or_default();
    ClientResources {
        client_jar_path,
        biome_names,
    }
}

#[derive(Default, Deserialize)]
struct JarVersion {
    id: Option<String>,
    name: Option<String>,
    world_version: Option<i32>,
    stable: Option<bool>,
}

const BLOCK_TEXTURE: &str = "assets/minecraft/textures/block/stone.png";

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

fn client_archive(path: &Path) -> Option<ZipArchive<File>> {
    let jar = ZipArchive::new(File::open(path).ok()?).ok()?;
    jar.index_for_name("net/minecraft/client/main/Main.class")?;
    if jar.index_for_name(BLOCK_TEXTURE).is_none()
        && jar
            .index_for_name("assets/minecraft/textures/blocks/stone.png")
            .is_none()
    {
        return None;
    }
    Some(jar)
}

fn match_version(path: &Path, name: Option<&str>, data_version: Option<i32>) -> Option<bool> {
    let mut jar = client_archive(path)?;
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

fn game_roots(instance: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<_> = instance
        .ancestors()
        .take(5)
        .map(Path::to_path_buf)
        .collect();
    if let Some(app_data) = env::var_os("APPDATA").map(PathBuf::from) {
        roots.push(app_data.join(".minecraft"));
        roots.push(app_data.join("PrismLauncher"));
    }
    roots
}

fn client_candidates(instance: &Path) -> Vec<PathBuf> {
    let mut candidates: Vec<_> = jar_paths(instance).collect();
    for root in game_roots(instance) {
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

    candidates
}

pub fn find(instance: &Path, name: Option<&str>, data_version: Option<i32>) -> Option<PathBuf> {
    if name.is_none() && data_version.is_none() {
        return None;
    }
    let mut candidates = client_candidates(instance);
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

pub struct SchematicClient {
    pub path: PathBuf,
    pub version: String,
    pub fallback: bool,
}

pub fn schematic_clients(
    instance: &Path,
    data_version: Option<i32>,
) -> impl Iterator<Item = SchematicClient> {
    rank_schematic_clients(client_candidates(instance), data_version)
}

fn rank_schematic_clients(
    mut paths: Vec<PathBuf>,
    data_version: Option<i32>,
) -> impl Iterator<Item = SchematicClient> {
    let expected = data_version.filter(|version| *version > 0);
    paths.sort_unstable();
    paths.dedup();
    let mut ranked: Vec<_> = paths
        .into_iter()
        .filter_map(|path| {
            let mut jar = client_archive(&path)?;
            jar.index_for_name(BLOCK_TEXTURE)?;
            let metadata: JarVersion = match jar.by_name("version.json") {
                Ok(file) if file.size() <= 64 * 1024 => serde_json::from_reader(file).ok()?,
                Err(zip::result::ZipError::FileNotFound) => JarVersion::default(),
                _ => return None,
            };
            let filename = path.file_stem().and_then(|name| name.to_str());
            let label = metadata.name.as_deref().or(metadata.id.as_deref());
            let actual = metadata.world_version.filter(|version| *version > 0);
            let release = label.or(filename).and_then(release_number);
            let stable = metadata.stable.unwrap_or(release.is_some());
            let (priority, distance) = match (expected, actual) {
                (Some(wanted), Some(installed)) => (
                    u8::from(installed < wanted),
                    i64::from(installed.abs_diff(wanted)),
                ),
                (Some(_), None) if stable && release.is_some() => (2, 0),
                (None, installed) if stable => (0, -i64::from(installed.unwrap_or(0))),
                _ => return None,
            };
            let version = label
                .map(str::to_owned)
                .or_else(|| actual.map(|v| format!("DataVersion {v}")))
                .or_else(|| filename.map(str::to_owned))?;
            let fallback = expected.is_none() || expected != actual;
            Some((
                (priority, distance, Reverse(release)),
                SchematicClient {
                    path,
                    version,
                    fallback,
                },
            ))
        })
        .collect();
    ranked.sort_by(|(left, _), (right, _)| left.cmp(right));
    ranked.into_iter().map(|(_, client)| client)
}

fn release_number(version: &str) -> Option<Vec<u32>> {
    if !version.contains('.') {
        return None;
    }
    version.split('.').map(|part| part.parse().ok()).collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LauncherVersion {
    inherits_from: Option<String>,
    id: Option<String>,
    asset_index: Option<AssetIndexRef>,
    assets: Option<String>,
}

pub fn instance_version(instance: &Path) -> Option<String> {
    let name = instance.file_name()?.to_str()?;
    if let Some(mut jar) = client_archive(&instance.join(format!("{name}.jar")))
        && let Ok(file) = jar.by_name("version.json")
        && let Some(metadata) = read_json::<JarVersion>(file)
        && let Some(version) = metadata.id.or(metadata.name)
    {
        return Some(version);
    }
    let launcher = File::open(instance.join(format!("{name}.json")))
        .ok()
        .and_then(read_json::<LauncherVersion>);
    launcher
        .and_then(|v| v.inherits_from.or(v.id))
        .or_else(|| Some(name.to_owned()))
}

#[derive(Deserialize)]
struct AssetIndexRef {
    id: String,
}

#[derive(Deserialize)]
struct AssetIndex {
    objects: HashMap<String, AssetObject>,
}

#[derive(Deserialize)]
struct AssetObject {
    hash: String,
}

fn safe_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(part)) if part == name) && parts.next().is_none()
}

fn read_json<T: serde::de::DeserializeOwned>(file: impl Read) -> Option<T> {
    serde_json::from_reader(file.take(8 * 1024 * 1024)).ok()
}

fn language_from_assets(
    instance: &Path,
    jar: &Path,
    version: Option<&str>,
) -> Option<HashMap<String, String>> {
    let mut roots = game_roots(instance);
    roots.extend(jar.ancestors().skip(1).take(5).map(Path::to_path_buf));
    let mut seen = HashSet::new();
    roots.retain(|root| seen.insert(root.clone()));

    let mut manifests = vec![jar.with_extension("json")];
    if let Some(version) = version.filter(|version| safe_name(version)) {
        for root in &roots {
            manifests.push(
                root.join("versions")
                    .join(version)
                    .join(format!("{version}.json")),
            );
            manifests.push(
                root.join("meta/net.minecraft")
                    .join(format!("{version}.json")),
            );
        }
    }
    for manifest in manifests {
        let Some(manifest) = File::open(manifest)
            .ok()
            .and_then(read_json::<LauncherVersion>)
        else {
            continue;
        };
        let Some(id) = manifest
            .asset_index
            .map(|index| index.id)
            .or(manifest.assets)
            .filter(|id| safe_name(id))
        else {
            continue;
        };
        for root in &roots {
            let assets = root.join("assets");
            let Some(index) = File::open(assets.join("indexes").join(format!("{id}.json")))
                .ok()
                .and_then(read_json::<AssetIndex>)
            else {
                continue;
            };
            let Some(object) = index.objects.get("minecraft/lang/zh_cn.json") else {
                continue;
            };
            let hash = &object.hash;
            if hash.len() != 40 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                continue;
            }
            if let Some(language) = File::open(assets.join("objects").join(&hash[..2]).join(hash))
                .ok()
                .and_then(read_json)
            {
                return Some(language);
            }
        }
    }
    None
}

pub fn biome_names(
    instance: &Path,
    client_jar: &Path,
    version: Option<&str>,
) -> HashMap<String, String> {
    language_entries(instance, client_jar, version, "biome.")
}

pub(crate) fn language_entries(
    instance: &Path,
    client_jar: &Path,
    version: Option<&str>,
    prefix: &str,
) -> HashMap<String, String> {
    let mut archive = File::open(client_jar)
        .ok()
        .and_then(|file| ZipArchive::new(file).ok());
    let embedded = archive.as_mut().and_then(|archive| {
        read_json::<HashMap<String, String>>(
            archive.by_name("assets/minecraft/lang/zh_cn.json").ok()?,
        )
    });
    let jar_id = archive
        .as_mut()
        .and_then(|archive| read_json::<JarVersion>(archive.by_name("version.json").ok()?)?.id);
    embedded
        .or_else(|| language_from_assets(instance, client_jar, jar_id.as_deref().or(version)))
        .unwrap_or_default()
        .into_iter()
        .filter(|(key, _)| key.starts_with(prefix))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn ranks_schematic_texture_versions_without_an_instance_preference() {
        let root = tempfile::tempdir().unwrap();
        let client = |file: &str, metadata: Option<&str>, is_client: bool| {
            let path = root.path().join(file);
            let mut jar = zip::ZipWriter::new(File::create(&path).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            if let Some(metadata) = metadata {
                jar.start_file("version.json", options).unwrap();
                jar.write_all(metadata.as_bytes()).unwrap();
            }
            jar.start_file(BLOCK_TEXTURE, options).unwrap();
            if is_client {
                jar.start_file("net/minecraft/client/main/Main.class", options)
                    .unwrap();
            }
            jar.finish().unwrap();
            path
        };
        let older = client(
            "instance.jar",
            Some(r#"{"name":"1.21","world_version":100,"stable":true}"#),
            true,
        );
        let newer = client(
            "renamed.jar",
            Some(r#"{"name":"1.21.2","world_version":140,"stable":true}"#),
            true,
        );
        let latest = client(
            "latest.jar",
            Some(r#"{"name":"1.21.10","world_version":150,"stable":true}"#),
            true,
        );
        let snapshot = client(
            "snapshot.jar",
            Some(r#"{"name":"test-snapshot","world_version":160,"stable":false}"#),
            true,
        );
        let server = client(
            "server.jar",
            Some(r#"{"name":"server","world_version":101,"stable":true}"#),
            false,
        );
        let old_release = client("1.13.2.jar", None, true);
        let candidates = vec![
            older.clone(),
            server.clone(),
            snapshot.clone(),
            newer,
            latest,
            old_release.clone(),
        ];

        let rank = |expected| {
            rank_schematic_clients(candidates.clone(), expected)
                .map(|client| (client.version, client.fallback))
                .collect::<Vec<_>>()
        };
        assert_eq!(rank(Some(140))[0], ("1.21.2".into(), false));
        assert_eq!(rank(Some(101))[0], ("1.21.2".into(), true));
        assert_eq!(rank(Some(170))[0], ("test-snapshot".into(), true));
        assert_eq!(rank(None)[0], ("1.21.10".into(), true));
        assert_eq!(rank(None).last(), Some(&("1.13.2".into(), true)));
        assert!(
            rank_schematic_clients(vec![server], Some(101))
                .next()
                .is_none()
        );
        assert!(
            rank_schematic_clients(vec![snapshot], None)
                .next()
                .is_none()
        );
        assert_eq!(
            rank_schematic_clients(vec![older, old_release], Some(140))
                .next()
                .unwrap()
                .version,
            "1.21"
        );
    }

    #[test]
    fn detects_inherited_seed_map_version() {
        let root = tempfile::tempdir().unwrap();
        let instance = root.path().join("custom");
        fs::create_dir(&instance).unwrap();
        fs::write(
            instance.join("custom.json"),
            r#"{"id":"custom","inheritsFrom":"1.21.8"}"#,
        )
        .unwrap();
        assert_eq!(instance_version(&instance).as_deref(), Some("1.21.8"));
    }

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

    #[test]
    fn reads_chinese_biome_names_from_the_launcher_asset_index() {
        let game = tempfile::tempdir().unwrap();
        let version = game.path().join("versions/test");
        let assets = game.path().join("assets");
        let hash = "0123456789abcdef0123456789abcdef01234567";
        fs::create_dir_all(&version).unwrap();
        fs::create_dir_all(assets.join("indexes")).unwrap();
        fs::create_dir_all(assets.join("objects/01")).unwrap();
        let jar = version.join("test.jar");
        zip::ZipWriter::new(fs::File::create(&jar).unwrap())
            .finish()
            .unwrap();
        fs::write(
            version.join("test.json"),
            br#"{"assetIndex":{"id":"test-assets"}}"#,
        )
        .unwrap();
        fs::write(
            assets.join("indexes/test-assets.json"),
            format!(r#"{{"objects":{{"minecraft/lang/zh_cn.json":{{"hash":"{hash}"}}}}}}"#),
        )
        .unwrap();
        fs::write(
            assets.join("objects/01").join(hash),
            r#"{"biome.minecraft.plains":"平原","block.minecraft.stone":"石头"}"#,
        )
        .unwrap();

        assert_eq!(
            biome_names(game.path(), &jar, Some("test")),
            HashMap::from([("biome.minecraft.plains".to_owned(), "平原".to_owned())])
        );
    }
}
