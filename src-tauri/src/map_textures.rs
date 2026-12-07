use crate::map_biomes::BlockState;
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

const MAX_ASSET_SIZE: u64 = 16 * 1024 * 1024;
const MAX_REFERENCE_DEPTH: usize = 32;
const FULL_TEXTURE: [f64; 4] = [0.0, 0.0, 16.0, 16.0];

#[derive(Default)]
pub struct MapTextures(Mutex<Option<TextureArchive>>);

impl MapTextures {
    pub fn colors<'a>(
        &self,
        path: Option<&Path>,
        blocks: impl Iterator<Item = Option<&'a BlockState>>,
    ) -> Vec<Option<u32>> {
        let Some(path) = path else {
            return blocks.map(|_| None).collect();
        };
        let Ok(mut archive) = self.0.lock() else {
            return blocks.map(|_| None).collect();
        };
        if archive.as_ref().is_none_or(|archive| archive.path != path) {
            *archive = TextureArchive::open(path);
        }
        let Some(archive) = archive.as_mut() else {
            return blocks.map(|_| None).collect();
        };
        blocks.map(|block| archive.color(block?)).collect()
    }
}

struct TextureArchive {
    path: PathBuf,
    jar: ZipArchive<File>,
    states: HashMap<String, Option<Arc<StateDefinition>>>,
    models: HashMap<String, Option<Arc<Model>>>,
    textures: HashMap<String, Option<Texture>>,
    colors: HashMap<BlockState, Option<u32>>,
}

impl TextureArchive {
    fn open(path: &Path) -> Option<Self> {
        Some(Self {
            path: path.to_path_buf(),
            jar: ZipArchive::new(File::open(path).ok()?).ok()?,
            states: HashMap::new(),
            models: HashMap::new(),
            textures: HashMap::new(),
            colors: HashMap::new(),
        })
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

    fn sample(&mut self, id: &str, uv: [f64; 4]) -> Option<u32> {
        if !self.textures.contains_key(id) {
            let texture = self.read_texture(id);
            self.textures.insert(id.to_owned(), texture);
        }
        self.textures.get(id)?.as_ref()?.mean_color(uv)
    }

    fn color(&mut self, block: &BlockState) -> Option<u32> {
        if let Some(color) = self.colors.get(block) {
            return *color;
        }
        let color = self.color_from_model(block);
        self.colors.insert(block.clone(), color);
        color
    }

    fn color_from_model(&mut self, block: &BlockState) -> Option<u32> {
        let (namespace, path) = resource_id(block.name());
        let direct = format!("{namespace}:block/{path}");
        let definition = self.state_definition(block.name());
        let mut applications = definition
            .as_deref()
            .map_or_else(Vec::new, |definition| definition.models(block));
        let fallback = ModelApplication {
            model: direct.clone(),
            x: 0,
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
                particles.push(texture.to_owned());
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
                        ));
                    }
                }
            }
        }
        faces.sort_by(|left, right| right.0.total_cmp(&left.0));
        faces
            .into_iter()
            .find_map(|(_, texture, uv)| self.sample(&texture, uv))
            .or_else(|| {
                particles
                    .into_iter()
                    .find_map(|texture| self.sample(&texture, FULL_TEXTURE))
            })
            .or_else(|| self.sample(&direct, FULL_TEXTURE))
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
        ("axis", "y") | ("facing", "north") | ("face", "wall")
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
    textures: HashMap<String, String>,
    elements: Option<Vec<Element>>,
}

#[derive(Clone, Default)]
struct Model {
    textures: HashMap<String, String>,
    elements: Arc<[Element]>,
}

impl Model {
    fn texture<'a>(&'a self, mut reference: &'a str) -> Option<&'a str> {
        for _ in 0..MAX_REFERENCE_DEPTH {
            match reference.strip_prefix('#') {
                Some(key) => reference = self.textures.get(key)?,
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
    faces: BTreeMap<Direction, Face>,
}

#[derive(Deserialize)]
struct ElementRotation {
    axis: String,
    angle: f64,
}

#[derive(Deserialize)]
struct Face {
    texture: String,
    uv: Option<[f64; 4]>,
}

impl Element {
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
        let (y, z) = self.rotation.as_ref().map_or((y, z), |rotation| {
            let (sin, cos) = rotation.angle.to_radians().sin_cos();
            match rotation.axis.as_str() {
                "x" => (y * cos - z * sin, y * sin + z * cos),
                "y" => (y, z * cos - x * sin),
                "z" => (x * sin + y * cos, z),
                _ => (y, z),
            }
        });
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
        assert_eq!(
            reader.color(&BlockState::Identifier("minecraft:log".into())),
            Some(0xff0000)
        );
        assert_eq!(
            reader.color(&BlockState::WithProperties {
                name: "minecraft:log".into(),
                properties: BTreeMap::from([("axis".into(), "x".into())]),
            }),
            Some(0x00ff00)
        );
        assert_eq!(
            reader.color(&BlockState::Identifier("minecraft:fluid".into())),
            Some(0x0000ff)
        );
        assert_eq!(
            reader.color(&BlockState::Identifier("minecraft:missing".into())),
            None
        );
    }
}
