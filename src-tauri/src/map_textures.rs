use crate::{
    map_biomes::BlockState,
    map_tints::{BiomeColor, BiomeDefinition, GrassModifier, Tint, multiply_rgb},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{BufReader, Cursor, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use zip::ZipArchive;

mod schematic;
pub(crate) use schematic::{
    BlockTextures, FluidKind, SchematicTextures, TILE_PIXELS, TextureTile, half_cell,
};

const MAX_ASSET_SIZE: u64 = 16 * 1024 * 1024;
const MAX_REFERENCE_DEPTH: usize = 32;
const FULL_TEXTURE: [f64; 4] = [0.0, 0.0, 16.0, 16.0];
const SWAMP_NOISE_DATA_VERSION: i32 = 5023; // Java Edition 26.3

#[derive(Default)]
pub struct MapTextures(Mutex<Option<TextureArchive>>);

#[derive(Clone, Copy)]
pub struct ColorSample<'a> {
    pub block: Option<&'a BlockState>,
    pub position: [i32; 3],
    pub water_y: Option<i32>,
    pub aquatic_plant: Option<(&'a BlockState, i32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterColors {
    pub tint: u32,
    pub plant: Option<u32>,
}

impl MapTextures {
    pub fn colors<'a>(
        &self,
        path: Option<&Path>,
        samples: impl ExactSizeIterator<Item = Option<ColorSample<'a>>>,
        mut biome_at: impl FnMut([i32; 3]) -> Option<Arc<str>>,
    ) -> (Vec<Option<u32>>, Vec<Option<WaterColors>>) {
        let empty = || (vec![None; samples.len()], vec![None; samples.len()]);
        let Some(path) = path else {
            return empty();
        };
        let Ok(mut archive) = self.0.lock() else {
            return empty();
        };
        if archive.as_ref().is_none_or(|archive| archive.path != path) {
            *archive = TextureArchive::open(path);
        }
        let Some(archive) = archive.as_mut() else {
            return empty();
        };
        samples
            .map(|sample| {
                let Some(sample) = sample else {
                    return (None, None);
                };
                let base = sample
                    .block
                    .and_then(|block| archive.block_color(block, sample.position, &mut biome_at));
                let [x, _, z] = sample.position;
                let water = sample.water_y.map(|y| WaterColors {
                    tint: archive.blended_tint(Tint::Water, [x, y, z], &mut biome_at),
                    plant: sample.aquatic_plant.and_then(|(block, y)| {
                        archive.block_color(block, [x, y, z], &mut biome_at)
                    }),
                });
                (base, water)
            })
            .unzip()
    }
}

struct TextureArchive {
    path: PathBuf,
    jar: ZipArchive<File>,
    states: HashMap<String, Option<Arc<StateDefinition>>>,
    models: HashMap<String, Option<Arc<Model>>>,
    textures: HashMap<String, Option<Texture>>,
    materials: HashMap<BlockState, Option<Material>>,
    biome_palettes: HashMap<Arc<str>, BiomePalette>,
    modern_swamp_noise: bool,
}

#[derive(Clone, Copy)]
struct Material {
    color: u32,
    tint: Option<Tint>,
}

#[derive(Clone, Copy)]
struct BiomePalette {
    grass: u32,
    foliage: u32,
    dry_foliage: u32,
    water: u32,
    grass_modifier: GrassModifier,
}

#[derive(Deserialize)]
struct JarVersion {
    world_version: i32,
}

impl TextureArchive {
    fn open(path: &Path) -> Option<Self> {
        let mut archive = Self {
            path: path.to_path_buf(),
            jar: ZipArchive::new(File::open(path).ok()?).ok()?,
            states: HashMap::new(),
            models: HashMap::new(),
            textures: HashMap::new(),
            materials: HashMap::new(),
            biome_palettes: HashMap::new(),
            modern_swamp_noise: false,
        };
        archive.modern_swamp_noise = archive
            .json::<JarVersion>("version.json")
            .is_some_and(|version| version.world_version >= SWAMP_NOISE_DATA_VERSION);
        Some(archive)
    }

    fn json<T: DeserializeOwned>(&mut self, path: &str) -> Option<T> {
        let file = self.jar.by_name(path).ok()?;
        if file.size() > MAX_ASSET_SIZE {
            return None;
        }
        serde_json::from_reader(BufReader::new(file)).ok()
    }

    fn state_definition(&mut self, id: &str) -> Option<Arc<StateDefinition>> {
        if let Some(definition) = self.states.get(id) {
            return definition.clone();
        }
        let definition = self
            .json(&asset_path(id, "blockstates", ".json"))
            .map(Arc::new);
        self.states.insert(id.to_owned(), definition.clone());
        definition
    }

    fn model(&mut self, id: &str, depth: usize) -> Option<Arc<Model>> {
        if depth == MAX_REFERENCE_DEPTH {
            return None;
        }
        if let Some(model) = self.models.get(id) {
            return model.clone();
        }
        let model = self
            .json::<ModelFile>(&asset_path(id, "models", ".json"))
            .map(|file| {
                let mut model = file
                    .parent
                    .as_deref()
                    .and_then(|parent| self.model(parent, depth + 1))
                    .map_or_else(Model::default, |parent| (*parent).clone());
                model.textures.extend(file.textures);
                if let Some(elements) = file.elements {
                    model.elements = elements.into();
                }
                Arc::new(model)
            });
        self.models.insert(id.to_owned(), model.clone());
        model
    }

    fn read_texture(&mut self, id: &str) -> Option<Texture> {
        let path = asset_path(id, "textures", ".png");
        let animation = self
            .json::<TextureMetadata>(&format!("{path}.mcmeta"))
            .and_then(|metadata| metadata.animation);
        let file = self.jar.by_name(&path).ok()?;
        if file.size() > MAX_ASSET_SIZE {
            return None;
        }
        Texture::read(file, animation)
    }

    fn texture(&mut self, id: &str) -> Option<&Texture> {
        if !self.textures.contains_key(id) {
            let texture = self.read_texture(id);
            self.textures.insert(id.to_owned(), texture);
        }
        self.textures.get(id)?.as_ref()
    }

    fn palette(&mut self, biome: &str) -> BiomePalette {
        if let Some(palette) = self.biome_palettes.get(biome) {
            return *palette;
        }
        let (namespace, path) = resource_id(biome);
        let definition: BiomeDefinition = self
            .json(&format!("data/{namespace}/worldgen/biome/{path}.json"))
            .unwrap_or_default();
        let temperature = f64::from(definition.temperature.clamp(0.0, 1.0));
        let humidity = f64::from(definition.downfall.clamp(0.0, 1.0)) * temperature;
        let x = ((1.0 - temperature) * 255.0) as usize;
        let y = ((1.0 - humidity) * 255.0) as usize;
        let mut lookup = |id: &str, override_color: Option<BiomeColor>, fallback| {
            override_color
                .and_then(|color| color.rgb())
                .or_else(|| self.texture(id)?.pixel_rgb(x, y))
                .unwrap_or(fallback)
        };
        let palette = BiomePalette {
            grass: lookup(
                "minecraft:colormap/grass",
                definition.effects.grass_color,
                0x91bd59,
            ),
            foliage: lookup(
                "minecraft:colormap/foliage",
                definition.effects.foliage_color,
                0x48b518,
            ),
            dry_foliage: lookup(
                "minecraft:colormap/dry_foliage",
                definition.effects.dry_foliage_color,
                0x5c3c32,
            ),
            water: definition
                .effects
                .water_color
                .and_then(|color| color.rgb())
                .unwrap_or(0x3f76e4),
            grass_modifier: definition.effects.grass_color_modifier,
        };
        self.biome_palettes.insert(biome.into(), palette);
        palette
    }

    fn biome_tint(&mut self, biome: &str, tint: Tint, x: i32, z: i32) -> u32 {
        let palette = self.palette(biome);
        match tint {
            Tint::Grass => {
                palette
                    .grass_modifier
                    .apply(palette.grass, x, z, self.modern_swamp_noise)
            }
            Tint::Foliage => palette.foliage,
            Tint::DryFoliage => palette.dry_foliage,
            Tint::Water => palette.water,
            Tint::Fixed(color) => color,
        }
    }

    fn blended_tint(
        &mut self,
        tint: Tint,
        [x, y, z]: [i32; 3],
        biome_at: &mut impl FnMut([i32; 3]) -> Option<Arc<str>>,
    ) -> u32 {
        let mut channels = [0; 3];
        let mut samples = 0;
        for dz in -1..=1 {
            for dx in -1..=1 {
                if let Some(biome) = biome_at([x + dx, y, z + dz]) {
                    let color = self.biome_tint(&biome, tint, x + dx, z + dz);
                    for (channel, shift) in channels.iter_mut().zip([16, 8, 0]) {
                        *channel += (color >> shift) & 0xff;
                    }
                    samples += 1;
                }
            }
        }
        if samples == 0 {
            self.biome_tint("minecraft:plains", tint, x, z)
        } else {
            (channels[0] / samples) << 16 | (channels[1] / samples) << 8 | (channels[2] / samples)
        }
    }

    fn block_color(
        &mut self,
        block: &BlockState,
        position: [i32; 3],
        biome_at: &mut impl FnMut([i32; 3]) -> Option<Arc<str>>,
    ) -> Option<u32> {
        let material = self.material(block)?;
        Some(match material.tint {
            Some(Tint::Fixed(tint)) => multiply_rgb(material.color, tint),
            Some(tint) => multiply_rgb(material.color, self.blended_tint(tint, position, biome_at)),
            None => material.color,
        })
    }

    fn material(&mut self, block: &BlockState) -> Option<Material> {
        if let Some(material) = self.materials.get(block) {
            return *material;
        }
        let material = self.material_from_model(block).or_else(|| {
            block.is_aquatic_plant().then_some(Material {
                color: 0x4a672c,
                tint: None,
            })
        });
        self.materials.insert(block.clone(), material);
        material
    }

    fn material_from_model(&mut self, block: &BlockState) -> Option<Material> {
        let (namespace, path) = resource_id(block.name());
        let direct = format!("{namespace}:block/{path}");
        let definition = self.state_definition(block.name());
        let mut applications = definition
            .as_deref()
            .map_or_else(Vec::new, |definition| definition.models(block));
        let fallback = ModelApplication {
            model: direct.clone(),
            x: 0,
            y: 0,
            uvlock: false,
        };
        if applications.is_empty() {
            applications.push(&fallback);
        }

        let mut faces = Vec::new();
        let mut particles = Vec::new();
        for application in applications {
            let Some(model) = self.model(&application.model, 0) else {
                continue;
            };
            if let Some(texture) = model.texture("#particle") {
                let tint_index = model
                    .elements
                    .iter()
                    .flat_map(|element| element.faces.values())
                    .find_map(|face| {
                        (model.texture(&face.texture) == Some(texture))
                            .then_some(face.tint_index)
                            .flatten()
                    });
                particles.push((texture.to_owned(), tint_index));
            }
            let angle = -f64::from(application.x).to_radians();
            for element in model.elements.iter() {
                for (&direction, face) in &element.faces {
                    let projected = element.projected_area(direction, angle);
                    if projected > 1e-6
                        && let Some(texture) = model.texture(&face.texture)
                    {
                        faces.push((
                            projected,
                            texture.to_owned(),
                            face.uv.unwrap_or_else(|| element.default_uv(direction)),
                            face.tint_index,
                        ));
                    }
                }
            }
        }
        faces.sort_by(|left, right| right.0.total_cmp(&left.0));
        let mut sample = |texture: &str, uv, index| {
            let color = self.texture(texture)?.mean_color(uv)?;
            Some(Material {
                color,
                tint: Tint::for_face(block.name(), index),
            })
        };
        faces
            .into_iter()
            .find_map(|(_, texture, uv, index)| sample(&texture, uv, index))
            .or_else(|| {
                particles
                    .into_iter()
                    .find_map(|(texture, index)| sample(&texture, FULL_TEXTURE, index))
            })
            .or_else(|| sample(&direct, FULL_TEXTURE, None))
    }
}

fn resource_id(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

fn asset_path(id: &str, directory: &str, extension: &str) -> String {
    let (namespace, path) = resource_id(id);
    format!("assets/{namespace}/{directory}/{path}{extension}")
}

#[derive(Deserialize)]
struct StateDefinition {
    #[serde(default)]
    variants: BTreeMap<String, Applications>,
    #[serde(default)]
    multipart: Vec<Part>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Applications {
    One(ModelApplication),
    Many(Vec<ModelApplication>),
}

impl Applications {
    fn first(&self) -> Option<&ModelApplication> {
        match self {
            Self::One(model) => Some(model),
            Self::Many(models) => models.first(),
        }
    }
}

#[derive(Deserialize)]
struct ModelApplication {
    model: String,
    #[serde(default)]
    x: i32,
    #[serde(default)]
    y: i32,
    #[serde(default)]
    uvlock: bool,
}

#[derive(Deserialize)]
struct Part {
    when: Option<Value>,
    apply: Applications,
}

impl StateDefinition {
    fn models(&self, block: &BlockState) -> Vec<&ModelApplication> {
        let variant = self
            .variants
            .iter()
            .filter_map(|(selector, application)| {
                Some((variant_score(selector, block)?, application.first()?))
            })
            .max_by_key(|(score, _)| *score)
            .map(|(_, model)| model);
        variant
            .into_iter()
            .chain(self.multipart.iter().filter_map(|part| {
                part.when
                    .as_ref()
                    .is_none_or(|condition| condition_matches(condition, block))
                    .then(|| part.apply.first())
                    .flatten()
            }))
            .collect()
    }
}

fn variant_score(selector: &str, block: &BlockState) -> Option<(usize, usize)> {
    let mut explicit = 0;
    let mut defaults = 0;
    for selector in selector.split(',').filter(|selector| !selector.is_empty()) {
        let (key, choices) = selector.split_once('=')?;
        if let Some(value) = block.property(key) {
            if !matches_value(choices, value) {
                return None;
            }
            explicit += 1;
        } else if choices.split('|').any(|value| default_value(key, value)) {
            defaults += 1;
        }
    }
    Some((explicit, defaults))
}

// Some saves encode a block's default state as just its ID.
fn default_value(key: &str, value: &str) -> bool {
    matches!(
        value,
        "false" | "0" | "none" | "single" | "bottom" | "lower" | "straight"
    ) || matches!(
        (key, value),
        ("axis", "y") | ("facing", "north") | ("face", "wall") | ("segment_amount", "1")
    )
}

fn matches_value(choices: &str, value: &str) -> bool {
    if let Some(excluded) = choices.strip_prefix('!') {
        return !excluded.split('|').any(|choice| choice == value);
    }
    choices.split('|').any(|choice| choice == value)
}

fn condition_matches(condition: &Value, block: &BlockState) -> bool {
    condition.as_object().is_some_and(|condition| {
        condition.iter().all(|(key, value)| match key.as_str() {
            "OR" => value
                .as_array()
                .is_some_and(|items| items.iter().any(|item| condition_matches(item, block))),
            "AND" => value
                .as_array()
                .is_some_and(|items| items.iter().all(|item| condition_matches(item, block))),
            _ => value.as_str().is_some_and(|choices| {
                block.property(key).map_or_else(
                    || choices.split('|').any(|choice| default_value(key, choice)),
                    |value| matches_value(choices, value),
                )
            }),
        })
    })
}

#[derive(Deserialize)]
struct ModelFile {
    parent: Option<String>,
    #[serde(default)]
    textures: HashMap<String, ModelTexture>,
    elements: Option<Vec<Element>>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum ModelTexture {
    Reference(String),
    Material { sprite: String },
}

#[derive(Clone, Default)]
struct Model {
    textures: HashMap<String, ModelTexture>,
    elements: Arc<[Element]>,
}

impl Model {
    fn texture<'a>(&'a self, mut reference: &'a str) -> Option<&'a str> {
        for _ in 0..MAX_REFERENCE_DEPTH {
            match reference.strip_prefix('#') {
                Some(key) => {
                    reference = match self.textures.get(key)? {
                        ModelTexture::Reference(id) | ModelTexture::Material { sprite: id } => id,
                    }
                }
                None => return Some(reference),
            }
        }
        None
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Up,
    Down,
    North,
    South,
    West,
    East,
}

#[derive(Deserialize)]
struct Element {
    from: [f64; 3],
    to: [f64; 3],
    rotation: Option<ElementRotation>,
    shade: Option<bool>,
    shade_direction_override: Option<Direction>,
    faces: BTreeMap<Direction, Face>,
}

#[derive(Deserialize)]
struct ElementRotation {
    origin: Option<[f64; 3]>,
    #[serde(default)]
    rescale: bool,
    #[serde(flatten)]
    rotation: RotationAngles,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RotationAngles {
    Single {
        axis: String,
        angle: f64,
    },
    Euler {
        #[serde(default)]
        x: f64,
        #[serde(default)]
        y: f64,
        #[serde(default)]
        z: f64,
    },
}

impl ElementRotation {
    fn angles(&self) -> [f64; 3] {
        match &self.rotation {
            RotationAngles::Single { axis, angle } => match axis.as_str() {
                "x" => [*angle, 0.0, 0.0],
                "y" => [0.0, *angle, 0.0],
                "z" => [0.0, 0.0, *angle],
                _ => [0.0; 3],
            },
            RotationAngles::Euler { x, y, z } => [*x, *y, *z],
        }
    }

    fn rotate_vector(&self, mut point: [f64; 3]) -> [f64; 3] {
        for (axis, angle) in self
            .angles()
            .into_iter()
            .enumerate()
            .filter(|&(_, angle)| angle != 0.0)
        {
            let (sin, cos) = angle.to_radians().sin_cos();
            let u = (axis + 1) % 3;
            let v = (axis + 2) % 3;
            let (a, b) = (point[u], point[v]);
            point[u] = a * cos - b * sin;
            point[v] = a * sin + b * cos;
        }
        point
    }
}

#[derive(Deserialize)]
struct Face {
    texture: String,
    uv: Option<[f64; 4]>,
    cullface: Option<Direction>,
    #[serde(default)]
    rotation: i32,
    #[serde(rename = "tintindex")]
    tint_index: Option<i32>,
}

impl Element {
    fn is_rotated(&self) -> bool {
        self.rotation
            .as_ref()
            .is_some_and(|rotation| rotation.angles() != [0.0; 3])
    }

    fn is_full_cube(&self) -> bool {
        self.from == [0.0; 3] && self.to == [16.0; 3] && !self.is_rotated()
    }

    fn projected_area(&self, direction: Direction, model_angle: f64) -> f64 {
        let [dx, dy, dz] = std::array::from_fn(|axis| (self.to[axis] - self.from[axis]).abs());
        let (x, y, z, area) = match direction {
            Direction::Up => (0.0, 1.0, 0.0, dx * dz),
            Direction::Down => (0.0, -1.0, 0.0, dx * dz),
            Direction::North => (0.0, 0.0, -1.0, dx * dy),
            Direction::South => (0.0, 0.0, 1.0, dx * dy),
            Direction::West => (-1.0, 0.0, 0.0, dy * dz),
            Direction::East => (1.0, 0.0, 0.0, dy * dz),
        };
        let normal = [x, y, z];
        let [_, y, z] = self
            .rotation
            .as_ref()
            .map_or(normal, |rotation| rotation.rotate_vector(normal));
        let (sin, cos) = model_angle.sin_cos();
        area * (y * cos - z * sin).max(0.0)
    }

    fn default_uv(&self, direction: Direction) -> [f64; 4] {
        let [x, y, z] = self.from;
        let [right, top, back] = self.to;
        match direction {
            Direction::Up => [x, z, right, back],
            Direction::Down => [x, 16.0 - back, right, 16.0 - z],
            Direction::North => [16.0 - right, 16.0 - top, 16.0 - x, 16.0 - y],
            Direction::South => [x, 16.0 - top, right, 16.0 - y],
            Direction::West => [z, 16.0 - top, back, 16.0 - y],
            Direction::East => [16.0 - back, 16.0 - top, 16.0 - z, 16.0 - y],
        }
    }
}

#[derive(Deserialize)]
struct TextureMetadata {
    animation: Option<Animation>,
}

#[derive(Deserialize)]
struct Animation {
    width: Option<usize>,
    height: Option<usize>,
    frames: Option<Vec<Value>>,
}

struct Texture {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 4]>,
}

impl Texture {
    fn pixel_rgb(&self, x: usize, y: usize) -> Option<u32> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let [r, g, b, _] = self.pixels[y * self.width + x];
        Some(u32::from_be_bytes([0, r, g, b]))
    }

    fn read(file: impl Read, animation: Option<Animation>) -> Option<Self> {
        let mut encoded = Vec::new();
        file.take(MAX_ASSET_SIZE + 1)
            .read_to_end(&mut encoded)
            .ok()?;
        if encoded.len() as u64 > MAX_ASSET_SIZE {
            return None;
        }
        let mut decoder = png::Decoder::new(Cursor::new(encoded));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let size = reader
            .output_buffer_size()
            .filter(|size| *size as u64 <= MAX_ASSET_SIZE)?;
        let mut bytes = vec![0; size];
        let frame = reader.next_frame(&mut bytes).ok()?;
        let (image_width, image_height) = (frame.width as usize, frame.height as usize);
        let (width, height, first_frame) =
            animation
                .as_ref()
                .map_or((image_width, image_height, 0), |animation| {
                    let default_side = image_width.min(image_height);
                    let width = animation.width.unwrap_or(if animation.height.is_some() {
                        image_width
                    } else {
                        default_side
                    });
                    let height = animation.height.unwrap_or(if animation.width.is_some() {
                        image_height
                    } else {
                        default_side
                    });
                    let first_frame = animation
                        .frames
                        .as_ref()
                        .and_then(|frames| frames.first())
                        .and_then(|frame| frame.as_u64().or_else(|| frame.get("index")?.as_u64()))
                        .and_then(|index| usize::try_from(index).ok())
                        .unwrap_or(0);
                    (width, height, first_frame)
                });
        if width == 0 || height == 0 || image_width % width != 0 || image_height % height != 0 {
            return None;
        }
        let columns = image_width / width;
        if first_frame >= columns * (image_height / height) {
            return None;
        }
        let start_x = first_frame % columns * width;
        let start_y = first_frame / columns * height;
        let mut pixels = Vec::with_capacity(width * height);
        let channels = frame.color_type.samples();
        for y in start_y..start_y + height {
            let row = y * frame.line_size;
            for x in start_x..start_x + width {
                let index = row + x * channels;
                let rgba = match &bytes.get(index..index + channels)? {
                    [r, g, b, a] => [*r, *g, *b, *a],
                    [r, g, b] => [*r, *g, *b, 255],
                    [gray, a] => [*gray, *gray, *gray, *a],
                    [gray] => [*gray, *gray, *gray, 255],
                    _ => return None,
                };
                pixels.push(rgba);
            }
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    fn mean_color(&self, [u0, v0, u1, v1]: [f64; 4]) -> Option<u32> {
        let edges = |a: f64, b: f64, extent: usize| {
            let scale = extent as f64 / 16.0;
            let start = (a.min(b).clamp(0.0, 16.0) * scale).floor() as usize;
            let end = (a.max(b).clamp(0.0, 16.0) * scale).ceil() as usize;
            start..end.min(extent)
        };
        let xs = edges(u0, u1, self.width);
        let ys = edges(v0, v1, self.height);
        let (mut red, mut green, mut blue, mut samples) = (0u64, 0u64, 0u64, 0u64);
        for y in ys {
            for x in xs.clone() {
                let [r, g, b, alpha] = self.pixels[y * self.width + x];
                if alpha > 10 {
                    red += u64::from(r);
                    green += u64::from(g);
                    blue += u64::from(b);
                    samples += 1;
                }
            }
        }
        if samples == 0 {
            return None;
        }
        Some(
            ((red / samples) as u32) << 16
                | ((green / samples) as u32) << 8
                | (blue / samples) as u32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn png_pixels(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(pixels)
                .unwrap();
        }
        bytes
    }

    #[test]
    fn samples_inherited_faces_for_the_saved_block_rotation() {
        let game = tempfile::tempdir().unwrap();
        let path = game.path().join("client.jar");
        let mut jar = zip::ZipWriter::new(File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, json) in [
            (
                "blockstates/log.json",
                r#"{"variants":{"axis=x":{"model":"block/log","x":90},"axis=y":{"model":"block/log"}}}"#,
            ),
            (
                "models/block/log.json",
                r##"{"parent":"block/column","textures":{"top":"block/top","side":"block/side"}}"##,
            ),
            (
                "models/block/column.json",
                r##"{"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{"up":{"texture":"#top","uv":[0,0,8,16]},"south":{"texture":"#side"}}}]}"##,
            ),
            (
                "blockstates/fluid.json",
                r#"{"variants":{"":{"model":"block/fluid"}}}"#,
            ),
            (
                "models/block/fluid.json",
                r#"{"textures":{"particle":"block/fluid"}}"#,
            ),
            (
                "textures/block/fluid.png.mcmeta",
                r#"{"animation":{"frames":[1,0]}}"#,
            ),
        ] {
            jar.start_file(format!("assets/minecraft/{name}"), options)
                .unwrap();
            jar.write_all(json.as_bytes()).unwrap();
        }
        for (id, png) in [
            (
                "top",
                png_pixels(
                    2,
                    2,
                    &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 0, 0, 255, 0, 255],
                ),
            ),
            ("side", png_pixels(1, 1, &[0, 255, 0, 255])),
            ("fluid", png_pixels(1, 2, &[0, 255, 0, 255, 0, 0, 255, 255])),
        ] {
            jar.start_file(format!("assets/minecraft/textures/block/{id}.png"), options)
                .unwrap();
            jar.write_all(&png).unwrap();
        }
        jar.finish().unwrap();

        let mut reader = TextureArchive::open(&path).unwrap();
        let mut color = |block: &BlockState| reader.material(block).map(|material| material.color);
        assert_eq!(
            color(&BlockState::Identifier("minecraft:log".into())),
            Some(0xff0000)
        );
        assert_eq!(
            color(&BlockState::WithProperties {
                name: "minecraft:log".into(),
                properties: BTreeMap::from([("axis".into(), "x".into())]),
            }),
            Some(0x00ff00)
        );
        assert_eq!(
            color(&BlockState::Identifier("minecraft:fluid".into())),
            Some(0x0000ff)
        );
        assert_eq!(
            color(&BlockState::Identifier("minecraft:missing".into())),
            None
        );
    }

    #[test]
    fn selects_leaf_litter_models_with_omitted_or_explicit_properties() {
        let definition: StateDefinition = serde_json::from_str(
            r#"{"multipart":[
                {"when":{"facing":"north","segment_amount":"1"},"apply":{"model":"block/leaf_litter_1"}},
                {"when":{"facing":"east","segment_amount":"3"},"apply":{"model":"block/leaf_litter_3","y":90}}
            ]}"#,
        )
        .unwrap();
        let default = BlockState::Identifier("minecraft:leaf_litter".into());
        let explicit = BlockState::WithProperties {
            name: "minecraft:leaf_litter".into(),
            properties: BTreeMap::from([
                ("facing".into(), "east".into()),
                ("segment_amount".into(), "3".into()),
            ]),
        };
        for (state, model) in [
            (default, "block/leaf_litter_1"),
            (explicit, "block/leaf_litter_3"),
        ] {
            let models = definition.models(&state);
            assert_eq!(models.len(), 1);
            assert_eq!(models[0].model, model);
        }
    }

    #[test]
    fn applies_tint_only_to_tagged_faces_and_blends_their_biome_colors() {
        let game = tempfile::tempdir().unwrap();
        let path = game.path().join("client.jar");
        let mut jar = zip::ZipWriter::new(File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (path, content) in [
            (
                "assets/minecraft/models/block/grass_block.json",
                r#"{"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{"up":{"texture":"block/white","tintindex":0}}}]}"#,
            ),
            (
                "assets/minecraft/models/block/stone.json",
                r#"{"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{"up":{"texture":"block/white"}}}]}"#,
            ),
            (
                "data/minecraft/worldgen/biome/plains.json",
                r##"{"temperature":0.8,"downfall":0.4,"effects":{"grass_color":"#88cc44","water_color":"#204060"}}"##,
            ),
            (
                "data/minecraft/worldgen/biome/badlands.json",
                r##"{"temperature":2.0,"downfall":0.0,"effects":{"grass_color":9465920,"water_color":"#8080c0"}}"##,
            ),
        ] {
            jar.start_file(path, options).unwrap();
            jar.write_all(content.as_bytes()).unwrap();
        }
        jar.start_file("assets/minecraft/textures/block/white.png", options)
            .unwrap();
        jar.write_all(&png_pixels(1, 1, &[255, 255, 255, 255]))
            .unwrap();
        jar.start_file("assets/minecraft/textures/block/seagrass.png", options)
            .unwrap();
        jar.write_all(&png_pixels(1, 1, &[55, 125, 45, 255]))
            .unwrap();
        jar.finish().unwrap();

        let grass = BlockState::Identifier("minecraft:grass_block".into());
        let stone = BlockState::Identifier("minecraft:stone".into());
        let seagrass = BlockState::Identifier("minecraft:seagrass".into());
        let kelp = BlockState::Identifier("minecraft:kelp".into());
        let (colors, water_colors) = MapTextures::default().colors(
            Some(&path),
            [
                (Some(&grass), [-2, 64, 0], None, None),
                (Some(&grass), [-1, 64, 0], None, None),
                (Some(&grass), [1, 64, 0], None, None),
                (Some(&stone), [1, 64, 0], None, None),
                (Some(&grass), [-2, 63, 0], Some(65), Some((&seagrass, 64))),
                (None, [-1, 63, 0], Some(64), Some((&kelp, 63))),
            ]
            .into_iter()
            .map(|(block, position, water_y, aquatic_plant)| {
                Some(ColorSample {
                    block,
                    position,
                    water_y,
                    aquatic_plant,
                })
            }),
            |[x, y, _]| {
                Some(if x < 0 && y != 65 {
                    "minecraft:plains".into()
                } else {
                    "minecraft:badlands".into()
                })
            },
        );
        assert_eq!(
            colors,
            [
                Some(0x88cc44),
                Some(0x8aad42),
                Some(0x907040),
                Some(0xffffff),
                Some(0x88cc44),
                None,
            ]
        );
        assert_eq!(
            water_colors,
            [
                None,
                None,
                None,
                None,
                Some(WaterColors {
                    tint: 0x8080c0,
                    plant: Some(0x377d2d)
                }),
                Some(WaterColors {
                    tint: 0x405580,
                    plant: Some(0x4a672c)
                }),
            ]
        );
    }
}
