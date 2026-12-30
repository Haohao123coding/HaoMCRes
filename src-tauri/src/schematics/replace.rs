use super::{
    SCHEMATIC_EDIT_LOCK, SchematicPreview, check_nbt_size, extension, parse_tags, prepare_file,
    preview, read_nbt, schematic_file,
};
use crate::{
    client_jar,
    resources::{ResourceFile, schematic_name},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::Path,
    sync::LazyLock,
};

mod formats;

type Properties = BTreeMap<String, String>;
type Schema = (BTreeMap<String, Vec<String>>, Properties);
type Release = (i32, String, BTreeMap<String, Option<usize>>);

#[derive(Deserialize)]
struct Definitions {
    schemas: Vec<Schema>,
    versions: Vec<Release>,
}

// State domains and defaults from misode/mcmeta release reports. See scripts/update-blocks.mjs.
static DEFINITIONS: LazyLock<Definitions> = LazyLock::new(|| {
    serde_json::from_str(include_str!("blocks.json")).expect("invalid block definitions")
});

#[derive(Serialize)]
struct Registry {
    version: &'static str,
    fallback: bool,
    blocks: BTreeMap<String, usize>,
    schemas: &'static [Schema],
}

impl Registry {
    fn new(version: Option<i32>) -> Self {
        let mut blocks = BTreeMap::new();
        let mut selected = None;
        for (id, name, changes) in &DEFINITIONS.versions {
            if version.is_some_and(|v| v > 0 && v < *id) && selected.is_some() {
                break;
            }
            for (block, index) in changes {
                let key = format!("minecraft:{block}");
                if let Some(index) = index {
                    blocks.insert(key, *index);
                } else {
                    blocks.remove(&key);
                }
            }
            selected = Some((*id, name.as_str()));
        }
        let (id, name) = selected.unwrap();
        Self {
            blocks,
            schemas: &DEFINITIONS.schemas,
            version: name,
            fallback: Some(id) != version,
        }
    }

    fn schema(&self, name: &str) -> Option<&Schema> {
        self.blocks.get(name).map(|&index| &self.schemas[index])
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
struct State {
    name: String,
    properties: Properties,
}

fn token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

fn identifier(input: &str) -> io::Result<String> {
    let (namespace, path) = input.split_once(':').unwrap_or(("minecraft", input));
    if !token(namespace)
        || !path
            .split('/')
            .all(|s| token(s) && !matches!(s, "." | ".."))
        || input.len() > 65520
    {
        return Err(io::Error::other("方块 ID 格式无效。"));
    }
    Ok(format!("{namespace}:{path}"))
}

#[derive(Deserialize)]
pub struct Rule {
    source: String,
    filter: Properties,
    target: String,
    overrides: Properties,
    inherit: bool,
}

impl Rule {
    fn validate(&mut self, registry: &Registry) -> io::Result<()> {
        self.source = identifier(&self.source)?;
        self.target = identifier(&self.target)?;
        for (k, v) in self.filter.iter().chain(&self.overrides) {
            if !token(k) || !token(v) || k.len() > 1024 || v.len() > 1024 {
                return Err(io::Error::other("属性名称或值无效。"));
            }
        }
        if let Some((allowed, _)) = registry.schema(&self.target) {
            for (k, v) in &self.overrides {
                if !allowed.get(k).is_some_and(|values| values.contains(v)) {
                    return Err(io::Error::other(format!("目标方块不支持 {k}={v}。")));
                }
            }
        } else if self.target.starts_with("minecraft:") && !registry.fallback {
            return Err(io::Error::other("此版本没有该原版方块。请检查 ID。"));
        }
        Ok(())
    }

    fn apply(&self, state: &State, registry: &Registry) -> Option<State> {
        if self.source != state.name
            || !self
                .filter
                .iter()
                .all(|(k, v)| state.properties.get(k) == Some(v))
        {
            return None;
        }
        let mut properties = Properties::new();
        if let Some((allowed, defaults)) = registry.schema(&self.target) {
            properties.clone_from(defaults);
            if self.inherit {
                for (key, value) in &state.properties {
                    if self.source == self.target
                        || allowed
                            .get(key)
                            .is_some_and(|values| values.contains(value))
                    {
                        properties.insert(key.clone(), value.clone());
                    }
                }
            }
        } else if self.inherit && self.source == self.target {
            properties.clone_from(&state.properties);
        }
        properties.extend(self.overrides.clone());
        Some(State {
            name: self.target.clone(),
            properties,
        })
    }
}

#[derive(Serialize)]
pub struct Catalog {
    revision: String,
    registry: Registry,
    names: HashMap<String, String>,
    states: Vec<(State, usize)>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultInfo {
    matched: usize,
    changed: usize,
    removed_entities: usize,
    removed_ticks: usize,
    preview: Option<SchematicPreview>,
    preview_error: Option<String>,
    saved: Option<ResourceFile>,
}

struct Edit<'a> {
    registry: &'a Registry,
    rule: Option<&'a Rule>,
    inventory: BTreeMap<State, usize>,
    info: ResultInfo,
    cells: usize,
    solid: usize,
}

impl<'a> Edit<'a> {
    fn new(registry: &'a Registry, rule: Option<&'a Rule>) -> Self {
        Self {
            registry,
            rule,
            inventory: BTreeMap::new(),
            info: ResultInfo::default(),
            cells: 0,
            solid: 0,
        }
    }

    // Count by palette index, then apply the rule once per used state. Rebuild
    // indices because multiple old states may become one, including air.
    fn remap(
        &mut self,
        states: Vec<State>,
        cells: &mut [u32],
        air_first: bool,
    ) -> io::Result<Option<(Vec<State>, Vec<bool>)>> {
        self.cells += cells.len();
        if self.cells > preview::MAX_CELLS {
            return Err(io::Error::other("投影方块过多。"));
        }
        let mut counts = vec![0usize; states.len()];
        for &id in cells.iter() {
            *counts.get_mut(id as usize).ok_or_else(preview::invalid)? += 1;
        }
        let mut palette = Vec::new();
        let mut indices = HashMap::new();
        let mut register = |s: State| {
            *indices.entry(s).or_insert_with_key(|s| {
                palette.push(s.clone());
                (palette.len() - 1) as u32
            })
        };
        if air_first {
            register(State {
                name: "minecraft:air".into(),
                properties: Properties::new(),
            });
        }
        let mut mapping = vec![(0, false); states.len()];
        let before = self.info.changed;
        for (i, (mut state, count)) in states.into_iter().zip(counts).enumerate() {
            if count == 0 {
                continue;
            }
            let original = state.clone();
            if let Some((_, defaults)) = self.registry.schema(&state.name) {
                for (key, value) in defaults {
                    state
                        .properties
                        .entry(key.clone())
                        .or_insert_with(|| value.clone());
                }
            }
            let Some(rule) = self.rule else {
                *self.inventory.entry(state).or_default() += count;
                continue;
            };
            let mut changed = false;
            if let Some(new) = rule.apply(&state, self.registry) {
                self.info.matched += count;
                if new != state {
                    self.info.changed += count;
                    changed = true;
                    state = new;
                }
            }
            if !changed {
                state = original;
            }
            if preview::is_solid(&state.name) {
                self.solid += count;
            }
            mapping[i] = (register(state), changed);
        }
        if self.info.changed == before {
            return Ok(None);
        }
        let changed = cells
            .iter_mut()
            .map(|cell| {
                let (new, changed) = mapping[*cell as usize];
                *cell = new;
                changed
            })
            .collect();
        Ok(Some((palette, changed)))
    }
}

fn data_version(bytes: &[u8], ext: &str) -> io::Result<Option<i32>> {
    let (tags, _) = parse_tags(bytes, ext).map_err(|_| preview::invalid())?;
    Ok(tags.minecraft_data_version.or(tags.data_version))
}

fn revision(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn catalog(instance: &Path, relative: &Path) -> io::Result<Catalog> {
    let (path, _) = schematic_file(instance, relative)?;
    let (bytes, _) = read_nbt(&path)?;
    let ext = extension(&path);
    let version = data_version(&bytes, &ext)?;
    let registry = Registry::new(version);
    let mut edit = Edit::new(&registry, None);
    formats::process(&bytes, &ext, &mut edit)?;
    let states = edit.inventory.into_iter().collect();
    let names = client_jar::schematic_clients(instance, version)
        .next()
        .map(|client| {
            client_jar::language_entries(instance, &client.path, Some(&client.version), "block.")
        })
        .unwrap_or_default();
    Ok(Catalog {
        revision: revision(&bytes),
        registry,
        names,
        states,
    })
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Action {
    Preview,
    SaveAs { name: String },
    Overwrite,
}

pub fn replace(
    instance: &Path,
    relative: &Path,
    expected: &str,
    mut rule: Rule,
    action: Action,
) -> io::Result<ResultInfo> {
    let saving = !matches!(action, Action::Preview);
    let _guard = if saving {
        Some(
            SCHEMATIC_EDIT_LOCK
                .lock()
                .map_err(|e| io::Error::other(e.to_string()))?,
        )
    } else {
        None
    };
    let (path, file) = schematic_file(instance, relative)?;
    let (original, compressed) = read_nbt(&path)?;
    let stale = || io::Error::other("投影文件已变化，请重新加载方块列表。");
    if revision(&original) != expected {
        return Err(stale());
    }
    let ext = extension(&path);
    let registry = Registry::new(data_version(&original, &ext)?);
    rule.validate(&registry)?;
    let mut edit = Edit::new(&registry, Some(&rule));
    let updated = formats::process(&original, &ext, &mut edit)?;
    let mut info = edit.info;
    if info.changed == 0 {
        if saving {
            return Err(io::Error::other("没有需要替换的方块。"));
        }
        return Ok(info);
    }
    check_nbt_size(updated.len())?;
    parse_tags(&updated, &ext)?;
    if !saving {
        match preview::preview_bytes(instance, &updated, &ext) {
            Ok(mesh) => info.preview = Some(mesh),
            Err(e) => info.preview_error = Some(e.to_string()),
        }
        return Ok(info);
    }
    let mut target = relative.to_owned();
    if let Action::SaveAs { name } = &action {
        let stem = schematic_name(name)?;
        target.set_file_name(format!(
            "{stem}.{}",
            path.extension().unwrap().to_string_lossy()
        ));
    }
    let name = target.file_name().unwrap().to_string_lossy().into_owned();
    let temporary = prepare_file(&path, &file, &updated, compressed)?;
    let size_bytes = temporary.as_file().metadata()?.len();
    if read_nbt(&path)? != (original, compressed) {
        return Err(stale());
    }
    if matches!(action, Action::Overwrite) {
        temporary.persist(&path).map_err(|e| e.error)?;
    } else {
        temporary
            .persist_noclobber(path.with_file_name(&name))
            .map_err(|e| {
                if e.error.kind() == io::ErrorKind::AlreadyExists {
                    io::Error::other("已存在同名文件，请更换名称。")
                } else {
                    e.error
                }
            })?;
    }
    info.saved = Some(ResourceFile {
        name,
        relative_path: target.to_string_lossy().into_owned(),
        size_bytes,
        disabled: false,
    });
    Ok(info)
}
