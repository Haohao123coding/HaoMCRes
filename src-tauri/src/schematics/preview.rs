use super::{Dimensions, entities, extension, parse_tags, read_nbt, schematic_file};
use crate::{
    client_jar,
    map_biomes::BlockState,
    map_textures::{
        BlockTextures, FluidKind, SchematicTextures, TILE_PIXELS, TextureTile, half_cell,
    },
};
use fastnbt::{ByteArray, LongArray};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::Path,
};

pub(super) const MAX_CELLS: usize = 16 * 1024 * 1024;
const MAX_FACES: usize = 200_000;
const MAX_TEXTURES: usize = 2048;
const FALLBACK_BLOCK: u32 = 1;

mod entity_models;
mod fluids;
use fluids::FluidState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchematicPreview {
    dimensions: [usize; 3],
    // Signed axis, plane, rectangle in the other two axes, and texture index.
    faces: Vec<[i32; 7]>,
    // Same layout, but measured in half-block units and sampled with cropped tiles.
    half_faces: Vec<[i32; 7]>,
    model_faces: Vec<ModelFace>,
    entities: Vec<entities::Entity>,
    entity_faces: Vec<ModelFace>,
    skipped_entities: usize,
    has_missing_textures: bool,
    textures: TextureAtlas,
    texture_source: Option<TextureSource>,
}

#[derive(Clone, Copy, Serialize)]
struct ModelFace {
    origin: [f32; 3],
    u: [f32; 3],
    v: [f32; 3],
    material: u32,
    light: f32,
    // Extra height of the fourth corner beyond the two edge vectors.
    #[serde(skip_serializing_if = "Option::is_none")]
    bend: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    uv: Option<FluidUv>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum FluidUv {
    Repeat,
    FlowSurface,
    FlowSide,
}

#[derive(Serialize)]
struct TextureSource {
    version: String,
    fallback: bool,
}

#[derive(Serialize)]
struct TextureAtlas {
    pixels: Vec<u32>,
    // 0 opaque, 1 cutout, 2 translucent, 3 fully transparent.
    modes: Vec<u8>,
    #[serde(skip)]
    indices: HashMap<TextureTile, u32>,
    #[serde(skip)]
    quarters: HashMap<(u32, usize, usize), u32>,
    #[serde(skip)]
    missing_quarters: [Option<u32>; 2],
}

impl TextureAtlas {
    fn new() -> Self {
        let missing = std::array::from_fn(|index| {
            if (index % 16 < 8) == (index / 16 < 8) {
                0x000000ff
            } else {
                0xf800f8ff
            }
        });
        Self {
            pixels: missing.to_vec(),
            modes: vec![0],
            indices: HashMap::from([(missing, 0)]),
            quarters: HashMap::new(),
            missing_quarters: [None; 2],
        }
    }

    fn register(&mut self, tile: TextureTile) -> u32 {
        if let Some(&id) = self.indices.get(&tile) {
            return id;
        }
        if self.modes.len() == MAX_TEXTURES {
            return 0;
        }
        let mode = if tile.iter().all(|pixel| pixel & 255 == 255) {
            0
        } else if tile.iter().all(|pixel| pixel & 255 == 0) {
            3
        } else if tile.iter().any(|pixel| (1..255).contains(&(pixel & 255))) {
            2
        } else {
            1
        };
        let id = self.append(tile, mode);
        self.indices.insert(tile, id);
        id
    }

    fn append(&mut self, tile: TextureTile, mode: u8) -> u32 {
        let id = self.modes.len() as u32;
        self.pixels.extend(tile);
        self.modes.push(mode);
        id
    }

    fn is_missing(&self, material: u32) -> bool {
        material == 0 || self.missing_quarters.contains(&Some(material))
    }

    fn quarter(&mut self, material: u32, u: usize, v: usize) -> u32 {
        if material == 0 {
            let color = u ^ v;
            if let Some(id) = self.missing_quarters[color] {
                return id;
            }
            if self.modes.len() == MAX_TEXTURES {
                return 0;
            }
            // Keep these IDs distinct from ordinary solid black and magenta textures.
            let id = self.append([self.pixels[v * 8 * 16 + u * 8]; TILE_PIXELS], 0);
            self.missing_quarters[color] = Some(id);
            return id;
        }
        let key = (material, u, v);
        if let Some(&texture) = self.quarters.get(&key) {
            return texture;
        }
        let offset = material as usize * TILE_PIXELS;
        let tile = std::array::from_fn(|index| {
            let x = u * 8 + (index % 16) / 2;
            let y = v * 8 + (index / 16) / 2;
            self.pixels[offset + y * 16 + x]
        });
        let texture = self.register(tile);
        self.quarters.insert(key, texture);
        texture
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Litematic {
    regions: BTreeMap<String, Region>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Region {
    position: Dimensions,
    size: Dimensions,
    block_state_palette: Vec<BlockState>,
    block_states: LongArray,
}

#[derive(Deserialize)]
struct Structure {
    size: [i32; 3],
    palette: Option<Vec<BlockState>>,
    palettes: Option<Vec<Vec<BlockState>>>,
    blocks: Vec<StructureBlock>,
}

#[derive(Deserialize)]
struct StructureBlock {
    pos: [i32; 3],
    state: usize,
}

#[derive(Deserialize)]
struct SpongeRoot {
    #[serde(rename = "Schematic")]
    schematic: Option<Sponge>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Sponge {
    width: i16,
    height: i16,
    length: i16,
    blocks: Option<SpongeBlocks>,
    palette: Option<HashMap<String, u32>>,
    block_data: Option<ByteArray>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SpongeBlocks {
    palette: HashMap<String, u32>,
    data: ByteArray,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Legacy {
    width: i16,
    height: i16,
    length: i16,
    blocks: ByteArray,
    add_blocks: Option<ByteArray>,
    data: Option<ByteArray>,
}

struct BlockGrid {
    size: [usize; 3],
    cells: Vec<u32>,
    palette: Vec<BlockState>,
    state_ids: HashMap<BlockState, u32>,
}

impl BlockGrid {
    fn new(size: [usize; 3]) -> io::Result<Self> {
        Ok(Self {
            size,
            cells: vec![0; volume(size)?],
            palette: Vec::new(),
            state_ids: HashMap::new(),
        })
    }

    fn index(&self, [x, y, z]: [usize; 3]) -> usize {
        (y * self.size[2] + z) * self.size[0] + x
    }

    fn cell(&self, [x, y, z]: [isize; 3]) -> u32 {
        let pos = [x as usize, y as usize, z as usize];
        if pos
            .into_iter()
            .zip(self.size)
            .all(|(coordinate, limit)| coordinate < limit)
        {
            self.cells[self.index(pos)]
        } else {
            0
        }
    }

    fn insert(&mut self, pos: [usize; 3], state: u32) {
        let index = self.index(pos);
        self.cells[index] = state;
    }

    fn register(&mut self, state: BlockState) -> u32 {
        if !is_solid(state.name()) {
            return 0;
        }
        *self.state_ids.entry(state).or_insert_with_key(|state| {
            self.palette.push(state.clone());
            self.palette.len() as u32 + 1
        })
    }
}

pub fn read_schematic_preview(
    instance_path: &Path,
    relative_path: &Path,
) -> io::Result<SchematicPreview> {
    let (path, _) = schematic_file(instance_path, relative_path)?;
    let (bytes, _) = read_nbt(&path)?;
    let extension = extension(&path);
    preview_bytes(instance_path, &bytes, &extension)
}

pub(super) fn preview_bytes(
    instance_path: &Path,
    bytes: &[u8],
    extension: &str,
) -> io::Result<SchematicPreview> {
    let grid = decode(bytes, extension)?;
    let (tags, _) = parse_tags(bytes, extension).unwrap_or_default();
    let version = tags.minecraft_data_version.or(tags.data_version);
    let count = entities::count(&tags);
    let mut entities = entities::collect(tags);
    let source = client_jar::schematic_clients(instance_path, version).find_map(|client| {
        let assets = SchematicTextures::open(&client.path)?;
        if !entities.is_empty() {
            let names = client_jar::language_entries(
                instance_path,
                &client.path,
                Some(&client.version),
                "entity.",
            );
            for entity in &mut entities {
                let key = format!("entity.{}", entity.id.replace([':', '/'], "."));
                entity.name = names.get(&key).cloned();
            }
        }
        Some((
            assets,
            TextureSource {
                version: client.version,
                fallback: client.fallback,
            },
        ))
    });
    let mut preview = mesh_with_entities(&grid, source, entities)?;
    preview.skipped_entities = count - preview.entities.len();
    Ok(preview)
}

fn decode(bytes: &[u8], extension: &str) -> io::Result<BlockGrid> {
    match extension {
        "litematic" => decode_litematic(parse(bytes)?),
        "nbt" => decode_structure(parse(bytes)?),
        "schem" => {
            let root: SpongeRoot = parse(bytes)?;
            decode_sponge(match root.schematic {
                Some(schematic) => schematic,
                None => parse(bytes)?,
            })
        }
        "schematic" => decode_legacy(parse(bytes)?),
        _ => Err(invalid()),
    }
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
    fastnbt::from_bytes(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub(super) fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "投影的方块数据无效。")
}

pub(super) fn volume(size: [usize; 3]) -> io::Result<usize> {
    if size.contains(&0) {
        return Err(invalid());
    }
    size.into_iter()
        .try_fold(1usize, usize::checked_mul)
        .filter(|count| *count <= MAX_CELLS)
        .ok_or_else(|| io::Error::other("投影尺寸过大，无法预览。"))
}

pub(super) fn is_solid(state: &str) -> bool {
    let name = state.split('[').next().unwrap_or_default();
    !matches!(
        name.strip_prefix("minecraft:").unwrap_or(name),
        "air" | "cave_air" | "void_air"
    )
}

fn parse_state(state: String) -> BlockState {
    let Some((name, properties)) = state.split_once('[') else {
        return BlockState::Identifier(state);
    };
    let properties = properties
        .trim_end_matches(']')
        .split(',')
        .filter_map(|property| property.split_once('='))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    BlockState::WithProperties {
        name: name.to_owned(),
        properties,
    }
}

fn decode_structure(structure: Structure) -> io::Result<BlockGrid> {
    let mut grid = BlockGrid::new(structure.size.map(|value| value as usize))?;
    let palette = structure
        .palette
        .or_else(|| structure.palettes?.into_iter().next())
        .ok_or_else(invalid)?;
    let palette: Vec<_> = palette
        .into_iter()
        .map(|state| grid.register(state))
        .collect();
    for block in structure.blocks {
        let pos = block.pos.map(|value| value as usize);
        if pos.into_iter().zip(grid.size).any(|(p, size)| p >= size) {
            return Err(invalid());
        }
        let state = *palette.get(block.state).ok_or_else(invalid)?;
        grid.insert(pos, state);
    }
    Ok(grid)
}

fn decode_sponge(sponge: Sponge) -> io::Result<BlockGrid> {
    let size = [sponge.width, sponge.height, sponge.length].map(|value| value as u16 as usize);
    let mut grid = BlockGrid::new(size)?;
    let SpongeBlocks { palette, data } = match sponge.blocks {
        Some(blocks) => blocks,
        None => SpongeBlocks {
            palette: sponge.palette.ok_or_else(invalid)?,
            data: sponge.block_data.ok_or_else(invalid)?,
        },
    };
    let states: HashMap<_, _> = palette
        .into_iter()
        .map(|(name, index)| (index, grid.register(parse_state(name))))
        .collect();
    let mut bytes = data.iter().map(|&value| value as u8);
    for cell in &mut grid.cells {
        *cell = *states
            .get(&read_palette_index(&mut bytes)?)
            .ok_or_else(invalid)?;
    }
    if bytes.next().is_some() {
        return Err(invalid());
    }
    Ok(grid)
}

pub(super) fn read_palette_index(bytes: &mut impl Iterator<Item = u8>) -> io::Result<u32> {
    let mut index = 0;
    for shift in (0..=28).step_by(7) {
        let byte = bytes.next().ok_or_else(invalid)?;
        if shift == 28 && byte > 0x0f {
            return Err(invalid());
        }
        index |= u32::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Ok(index);
        }
    }
    Err(invalid())
}

fn decode_legacy(legacy: Legacy) -> io::Result<BlockGrid> {
    let size = [legacy.width, legacy.height, legacy.length].map(|value| value as u16 as usize);
    let mut grid = BlockGrid::new(size)?;
    if legacy.blocks.len() != grid.cells.len() {
        return Err(invalid());
    }
    let mut fluids = [[0; 16]; 2];
    for index in 0..grid.cells.len() {
        let high = legacy
            .add_blocks
            .as_ref()
            .and_then(|bytes| bytes.get(index / 2))
            .copied()
            .unwrap_or(0) as u8;
        let low = legacy.blocks[index] as u8;
        let high = (high >> ((index % 2) * 4)) & 0x0f;
        grid.cells[index] = match (high, low) {
            (0, 0) => 0,
            (0, 8..=11) => {
                let kind = if low <= 9 {
                    FluidKind::Water
                } else {
                    FluidKind::Lava
                };
                let level = legacy
                    .data
                    .as_ref()
                    .and_then(|data| data.get(index))
                    .copied()
                    .unwrap_or(0) as usize
                    & 15;
                let id = &mut fluids[kind as usize][level];
                if *id == 0 {
                    *id = grid.register(parse_state(format!(
                        "minecraft:{}[level={level}]",
                        kind.name()
                    )));
                }
                *id
            }
            _ => FALLBACK_BLOCK,
        };
    }
    Ok(grid)
}

pub(super) fn palette_bits(len: usize) -> io::Result<usize> {
    let max_index = len.checked_sub(1).ok_or_else(invalid)?;
    Ok((usize::BITS - max_index.leading_zeros()).max(2) as usize)
}

pub(super) fn packed_indices(
    words: &[i64],
    count: usize,
    len: usize,
) -> io::Result<impl Iterator<Item = usize> + '_> {
    let bits = palette_bits(len)?;
    if words.len() != (count * bits).div_ceil(64) {
        return Err(invalid());
    }
    let mask = (1u64 << bits) - 1;
    Ok((0..count).map(move |index| {
        let start_bit = index * bits;
        let word = start_bit / 64;
        let shift = start_bit % 64;
        let mut entry = words[word] as u64 >> shift;
        if shift + bits > 64 {
            entry |= (words[word + 1] as u64) << (64 - shift);
        }
        (entry & mask) as usize
    }))
}

fn decode_litematic(litematic: Litematic) -> io::Result<BlockGrid> {
    let mut min = [i64::MAX; 3];
    let mut max = [i64::MIN; 3];
    let mut regions = Vec::new();
    let mut cells = 0;
    for region in litematic.regions.into_values() {
        let start = region.position.region_start(region.size);
        let size = region
            .size
            .axes()
            .map(|value| value.unsigned_abs() as usize);
        let count = volume(size)?;
        cells += count;
        if cells > MAX_CELLS {
            return Err(io::Error::other("投影区域过大，无法预览。"));
        }
        for axis in 0..3 {
            min[axis] = min[axis].min(start[axis]);
            max[axis] = max[axis].max(start[axis] + size[axis] as i64);
        }
        regions.push((region, start, size, count));
    }
    if regions.is_empty() {
        return Err(invalid());
    }
    let mut grid = BlockGrid::new(std::array::from_fn(|axis| (max[axis] - min[axis]) as usize))?;
    for (region, start, [width, _, length], count) in regions {
        let [x, y, z] = std::array::from_fn(|axis| (start[axis] - min[axis]) as usize);
        let palette: Vec<_> = region
            .block_state_palette
            .into_iter()
            .map(|state| grid.register(state))
            .collect();
        for (index, entry) in
            packed_indices(&region.block_states, count, palette.len())?.enumerate()
        {
            let state = *palette.get(entry).ok_or_else(invalid)?;
            if state != 0 {
                grid.insert(
                    [
                        x + index % width,
                        y + index / (width * length),
                        z + index / width % length,
                    ],
                    state,
                );
            }
        }
    }
    Ok(grid)
}

#[derive(Clone, Default)]
struct Appearance {
    faces: [u32; 6],
    join: bool,
    half: Option<Box<HalfAppearance>>,
    model: Option<Box<[ModelAppearance]>>,
    fluid: Option<FluidState>,
}

impl Appearance {
    fn has_block_geometry(&self) -> bool {
        self.model.is_some() || self.half.is_some() || self.faces != [0; 6]
    }

    fn is_cube(&self) -> bool {
        self.model.is_none()
            && self.half.is_none()
            && (self.fluid.is_none() || self.has_block_geometry())
    }

    fn occludes_face(&self, side: usize, textures: &TextureAtlas) -> bool {
        self.is_cube() && textures.modes[self.faces[side] as usize] == 0
    }
}

#[derive(Clone, Copy)]
struct ModelAppearance {
    face: ModelFace,
    cull_side: Option<usize>,
}

#[derive(Clone)]
struct HalfAppearance {
    mask: u8,
    faces: [[u32; 6]; 8],
}

fn half_mask(state: &BlockState) -> Option<u8> {
    let name = state.name();
    let slab = name.ends_with("_slab");
    if (!slab && !name.ends_with("_stairs")) || (slab && state.property("type") == Some("double")) {
        return None;
    }
    let top = state.property(if slab { "type" } else { "half" }) == Some("top");
    let facing = state.property("facing").unwrap_or("north");
    let shape = state.property("shape").unwrap_or("straight");
    let mut mask = 0;
    for x in 0..2 {
        for y in 0..2 {
            for z in 0..2 {
                let (far, left) = match facing {
                    "east" => (x == 1, z == 0),
                    "south" => (z == 1, x == 1),
                    "west" => (x == 0, z == 1),
                    _ => (z == 0, x == 0),
                };
                let step = match shape {
                    "inner_left" => far || left,
                    "inner_right" => far || !left,
                    "outer_left" => far && left,
                    "outer_right" => far && !left,
                    _ => far,
                };
                if y == usize::from(top) || (!slab && step) {
                    mask |= 1 << half_cell([x, y, z]);
                }
            }
        }
    }
    Some(mask)
}

fn mesh_with_entities(
    grid: &BlockGrid,
    source: Option<(SchematicTextures, TextureSource)>,
    entities: Vec<entities::Entity>,
) -> io::Result<SchematicPreview> {
    let mut preview = SchematicPreview {
        dimensions: grid.size,
        faces: Vec::new(),
        half_faces: Vec::new(),
        model_faces: Vec::new(),
        entities,
        entity_faces: Vec::new(),
        skipped_entities: 0,
        has_missing_textures: false,
        textures: TextureAtlas::new(),
        texture_source: None,
    };
    let mut assets = source.map(|(assets, texture_source)| {
        preview.texture_source = Some(texture_source);
        assets
    });
    if grid.cells.iter().all(|&cell| cell == 0) {
        entity_models::emit(&mut preview, assets.as_mut());
        return Ok(preview);
    }

    let mut appearances = vec![Appearance::default(); grid.palette.len() + 2];
    let mut used = vec![false; appearances.len()];
    for &cell in &grid.cells {
        used[cell as usize] = true;
    }
    for (index, state) in grid.palette.iter().enumerate() {
        let id = index + 2;
        if !used[id] {
            continue;
        }
        let appearance = &mut appearances[id];
        appearance.fluid = FluidState::from_block(state);
        if appearance.fluid.is_some() {
            continue;
        }
        if let Some(mask) = half_mask(state) {
            let mut half = HalfAppearance {
                mask,
                faces: [[0; 6]; 8],
            };
            if let Some(model) = assets.as_mut().and_then(|assets| assets.half_block(state)) {
                half.mask = model.mask;
                for ((cell, side), tile) in model.tiles {
                    half.faces[cell][side] = preview.textures.register(tile);
                }
            }
            appearance.half = Some(Box::new(half));
        } else if let Some(assets) = assets.as_mut() {
            match assets.block(state) {
                BlockTextures::Cube(tiles) => {
                    appearance.faces =
                        tiles.map(|tile| tile.map_or(0, |tile| preview.textures.register(tile)));
                    if let Some(name) = state.name().strip_prefix("minecraft:") {
                        appearance.join = matches!(name, "glass" | "tinted_glass")
                            || name.ends_with("_stained_glass");
                    }
                }
                BlockTextures::Model(quads) => {
                    appearance.model = Some(
                        quads
                            .into_iter()
                            .filter_map(|quad| {
                                let material =
                                    quad.tile.map_or(0, |tile| preview.textures.register(tile));
                                (preview.textures.modes[material as usize] != 3).then_some(
                                    ModelAppearance {
                                        face: ModelFace {
                                            origin: quad.origin,
                                            u: quad.u,
                                            v: quad.v,
                                            material,
                                            light: quad.light,
                                            bend: None,
                                            uv: None,
                                        },
                                        cull_side: quad.cull_side,
                                    },
                                )
                            })
                            .collect(),
                    );
                }
            }
        }

        // Water and its host share a cell. Keep the host geometry, even for
        // cutout cubes such as leaves, and emit water in the fluid pass.
        if state.property("waterlogged") == Some("true") || state.is_aquatic_plant() {
            appearance.fluid = Some(FluidState::WATER_SOURCE);
            // An opaque missing-texture cube would completely hide the water.
            if !appearance.has_block_geometry() {
                preview.has_missing_textures = true;
            }
        }
    }

    let cube_or_half = |id: u32| {
        let appearance = &appearances[id as usize];
        if appearance.half.is_some() || appearance.is_cube() {
            id
        } else {
            0
        }
    };
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        let width = grid.size[u];
        let height = grid.size[v];
        let mut positive = vec![0; width * height];
        let mut negative = vec![0; width * height];
        for slice in 0..=grid.size[axis] {
            for index in 0..positive.len() {
                let mut pos = [0; 3];
                pos[u] = index % width;
                pos[v] = index / width;
                pos[axis] = slice;
                let after = if slice < grid.size[axis] {
                    cube_or_half(grid.cells[grid.index(pos)])
                } else {
                    0
                };
                pos[axis] = slice.saturating_sub(1);
                let before = if slice > 0 {
                    cube_or_half(grid.cells[grid.index(pos)])
                } else {
                    0
                };
                let front = &appearances[before as usize];
                let back = &appearances[after as usize];
                if front.half.is_some() || back.half.is_some() {
                    emit_half_boundary(
                        &mut preview,
                        axis,
                        [slice * 2, pos[u] * 2, pos[v] * 2],
                        [(before, front), (after, back)],
                        false,
                    )?;
                    continue;
                }
                if before == after && (before == 0 || front.join) {
                    continue;
                }
                let front_texture = front.faces[axis * 2 + 1];
                let back_texture = back.faces[axis * 2];
                let front_mode = if before == 0 {
                    3
                } else {
                    preview.textures.modes[front_texture as usize]
                };
                let back_mode = if after == 0 {
                    3
                } else {
                    preview.textures.modes[back_texture as usize]
                };
                if front_mode != 3 && back_mode != 0 {
                    positive[index] = front_texture + 1;
                }
                if back_mode != 3 && front_mode != 0 {
                    negative[index] = back_texture + 1;
                }
            }
            let normal = axis as i32 + 1;
            let remaining = MAX_FACES - preview.half_faces.len();
            merge_faces(
                &mut positive,
                width,
                normal,
                slice,
                &mut preview.faces,
                remaining,
            )?;
            merge_faces(
                &mut negative,
                width,
                -normal,
                slice,
                &mut preview.faces,
                remaining,
            )?;
        }
    }
    if appearances
        .iter()
        .any(|appearance| appearance.half.is_some() || appearance.model.is_some())
    {
        let [width, _, length] = grid.size;
        for (index, &id) in grid.cells.iter().enumerate() {
            let appearance = &appearances[id as usize];
            if appearance.half.is_none() && appearance.model.is_none() {
                continue;
            }
            let pos = [
                index % width,
                index / (width * length),
                index / width % length,
            ];
            if let Some(quads) = &appearance.model {
                for &ModelAppearance {
                    mut face,
                    cull_side,
                } in quads.iter()
                {
                    if cull_side.is_some_and(|side| {
                        model_face_hidden(grid, &appearances, &preview.textures, pos, side)
                    }) {
                        continue;
                    }
                    if preview.faces.len() + preview.half_faces.len() + preview.model_faces.len()
                        == MAX_FACES
                    {
                        return Err(too_many_faces());
                    }
                    for (coordinate, offset) in face.origin.iter_mut().zip(pos) {
                        *coordinate += offset as f32;
                    }
                    preview.model_faces.push(face);
                }
                continue;
            }
            for axis in 0..3 {
                emit_half_boundary(
                    &mut preview,
                    axis,
                    [
                        pos[axis] * 2 + 1,
                        pos[(axis + 1) % 3] * 2,
                        pos[(axis + 2) % 3] * 2,
                    ],
                    [(id, appearance); 2],
                    true,
                )?;
            }
        }
    }
    fluids::emit(grid, &appearances, assets.as_mut(), &mut preview)?;
    preview.has_missing_textures |= preview
        .faces
        .iter()
        .chain(&preview.half_faces)
        .map(|face| face[6] as u32)
        .chain(preview.model_faces.iter().map(|face| face.material))
        .any(|material| preview.textures.is_missing(material));
    entity_models::emit(&mut preview, assets.as_mut());
    Ok(preview)
}

fn model_face_hidden(
    grid: &BlockGrid,
    appearances: &[Appearance],
    textures: &TextureAtlas,
    mut neighbor: [usize; 3],
    side: usize,
) -> bool {
    let axis = side / 2;
    let offset = if side % 2 == 0 { -1 } else { 1 };
    let Some(coordinate) = neighbor[axis]
        .checked_add_signed(offset)
        .filter(|&coordinate| coordinate < grid.size[axis])
    else {
        return false;
    };
    neighbor[axis] = coordinate;
    let id = grid.cells[grid.index(neighbor)];
    if id == 0 {
        return false;
    }
    appearances[id as usize].occludes_face(side ^ 1, textures)
}

fn emit_half_boundary(
    preview: &mut SchematicPreview,
    axis: usize,
    [plane, start_u, start_v]: [usize; 3],
    blocks: [(u32, &Appearance); 2],
    internal: bool,
) -> io::Result<()> {
    for u in 0..2 {
        for v in 0..2 {
            let materials = std::array::from_fn::<_, 2, _>(|index| {
                let (id, appearance) = blocks[index];
                if id == 0 {
                    return None;
                }
                let positive = index == 0;
                let side = axis * 2 + usize::from(positive);
                let Some(half) = &appearance.half else {
                    return Some(preview.textures.quarter(appearance.faces[side], u, v));
                };
                let mut pos = [0; 3];
                pos[axis] = usize::from(positive != internal);
                pos[(axis + 1) % 3] = u;
                pos[(axis + 2) % 3] = v;
                let cell = half_cell(pos);
                (half.mask & (1 << cell) != 0).then(|| {
                    let material = half.faces[cell][side];
                    if material == 0 {
                        preview.textures.quarter(material, u, v)
                    } else {
                        material
                    }
                })
            });
            if internal && materials.iter().all(Option::is_some) {
                continue;
            }
            let modes = materials
                .map(|material| material.map_or(3, |id| preview.textures.modes[id as usize]));
            for (index, material) in materials.into_iter().enumerate() {
                let Some(material) = material else { continue };
                if modes[index] == 3 || modes[1 - index] == 0 {
                    continue;
                }
                if preview.faces.len() + preview.half_faces.len() + preview.model_faces.len()
                    == MAX_FACES
                {
                    return Err(too_many_faces());
                }
                let normal = (axis as i32 + 1) * if index == 0 { 1 } else { -1 };
                preview.half_faces.push([
                    normal,
                    plane as i32,
                    (start_u + u) as i32,
                    (start_v + v) as i32,
                    1,
                    1,
                    material as i32,
                ]);
            }
        }
    }
    Ok(())
}

fn too_many_faces() -> io::Error {
    io::Error::other("投影中的方块分布过于复杂，无法预览。")
}

fn merge_faces(
    plane: &mut [u32],
    width: usize,
    normal: i32,
    slice: usize,
    faces: &mut Vec<[i32; 7]>,
    limit: usize,
) -> io::Result<()> {
    for index in 0..plane.len() {
        let material = plane[index];
        if material == 0 {
            continue;
        }
        let x = index % width;
        let y = index / width;
        let span = plane[index..index + width - x]
            .iter()
            .take_while(|&&cell| cell == material)
            .count();
        let mut end = index + width;
        while end + span <= plane.len()
            && plane[end..end + span].iter().all(|&cell| cell == material)
        {
            end += width;
        }
        for row in (index..end).step_by(width) {
            plane[row..row + span].fill(0);
        }
        if faces.len() == limit {
            return Err(too_many_faces());
        }
        faces.push([
            normal,
            slice as i32,
            x as i32,
            y as i32,
            span as i32,
            ((end - index) / width) as i32,
            (material - 1) as i32,
        ]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastnbt::Value::{self, *};
    use std::{fs, io::Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn mesh(
        grid: &BlockGrid,
        source: Option<(SchematicTextures, TextureSource)>,
    ) -> io::Result<SchematicPreview> {
        mesh_with_entities(grid, source, Vec::new())
    }

    fn compound(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
        Compound(
            entries
                .into_iter()
                .map(|(key, value)| (key.into(), value))
                .collect(),
        )
    }

    fn palette() -> Value {
        List(
            [
                "minecraft:air",
                "minecraft:cave_air",
                "minecraft:void_air",
                "minecraft:stone",
                "example:air",
            ]
            .into_iter()
            .map(|name| compound([("Name", String(name.into()))]))
            .collect(),
        )
    }

    fn fixture(tags: Value, format: &str) -> BlockGrid {
        decode(&fastnbt::to_bytes(&tags).unwrap(), format).unwrap()
    }

    fn occupied(grid: &BlockGrid) -> Vec<bool> {
        grid.cells.iter().map(|&cell| cell != 0).collect()
    }

    #[test]
    fn missing_textures_are_reported_only_when_used_by_preview_faces() {
        let mut grid = BlockGrid::new([1, 1, 1]).unwrap();
        assert!(!mesh(&grid, None).unwrap().has_missing_textures);
        let slab = grid.register(parse_state("minecraft:oak_slab[type=bottom]".into()));
        grid.insert([0, 0, 0], slab);
        let preview = mesh(&grid, None).unwrap();
        assert!(preview.has_missing_textures);
        assert!(preview.half_faces.iter().all(|face| face[6] != 0));
        let mut atlas = TextureAtlas::new();
        let black = atlas.register([0x000000ff; TILE_PIXELS]);
        assert_ne!(atlas.quarter(0, 0, 0), black);
        assert!(!atlas.is_missing(black));
    }

    #[test]
    fn missing_waterlogged_models_do_not_hide_water_behind_placeholder_cubes() {
        let mut grid = BlockGrid::new([1, 1, 1]).unwrap();
        for state in [
            "minecraft:oak_fence[waterlogged=true]",
            "minecraft:seagrass",
        ] {
            let id = grid.register(parse_state(state.into()));
            grid.insert([0, 0, 0], id);
            let preview = mesh(&grid, None).unwrap();
            assert!(preview.has_missing_textures);
            assert!(preview.faces.is_empty());
            assert_eq!(preview.model_faces.len(), 6);
            assert!(
                preview
                    .model_faces
                    .iter()
                    .all(|f| preview.textures.modes[f.material as usize] == 2)
            );
        }
    }

    #[test]
    fn mixed_water_levels_share_corners_and_hide_internal_faces() {
        let mut grid = BlockGrid::new([3, 2, 1]).unwrap();
        for (pos, level) in [
            ([0, 0, 0], 0),
            ([1, 0, 0], 3),
            ([2, 0, 0], 7),
            ([0, 1, 0], 8),
        ] {
            let id = grid.register(parse_state(format!("minecraft:water[level={level}]")));
            grid.insert(pos, id);
        }
        let preview = mesh(&grid, None).unwrap();
        assert!(preview.faces.is_empty());
        let surface = |x| {
            preview
                .model_faces
                .iter()
                .find(|face| face.origin[0] == x && matches!(face.uv, Some(FluidUv::FlowSurface)))
                .unwrap()
        };
        let middle = surface(1.0);
        let low = surface(2.0);
        assert_eq!(middle.origin[1], 1.0);
        assert!((middle.origin[1] + middle.u[1] - low.origin[1]).abs() < 1e-6);
        assert!(low.u[1] < 0.0);
        assert_eq!(preview.textures.modes[middle.material as usize], 2);
        assert!(!preview.model_faces.iter().any(|face| {
            matches!(face.uv, Some(FluidUv::FlowSide))
                && face.origin[1] == 0.0
                && face.u[2] == 1.0
                && (1.0..=2.0).contains(&face.origin[0])
        }));
    }

    #[test]
    fn a_bounded_pool_merges_sources_and_bubble_columns_into_one_surface() {
        let mut grid = BlockGrid::new([6, 2, 5]).unwrap();
        let source = grid.register(parse_state("minecraft:water[level=0]".into()));
        let bubble = grid.register(parse_state("minecraft:bubble_column[drag=true]".into()));
        for x in 0..6 {
            for z in 0..5 {
                grid.insert([x, 0, z], FALLBACK_BLOCK);
                let id = if x == 0 || x == 5 || z == 0 || z == 4 {
                    FALLBACK_BLOCK
                } else if (x + z) % 2 == 0 {
                    source
                } else {
                    bubble
                };
                grid.insert([x, 1, z], id);
            }
        }
        let preview = mesh(&grid, None).unwrap();
        assert_eq!(preview.model_faces.len(), 1);
        let surface = preview.model_faces[0];
        assert_eq!(surface.origin, [1.0, 1.0 + 8.0 / 9.0, 1.0]);
        assert_eq!(surface.u, [4.0, 0.0, 0.0]);
        assert_eq!(surface.v, [0.0, 0.0, 3.0]);
    }

    #[test]
    fn legacy_fluid_ids_keep_their_levels_and_fallback_colors() {
        let grid = fixture(
            compound([
                ("Width", Short(4)),
                ("Height", Short(1)),
                ("Length", Short(1)),
                (
                    "Blocks",
                    ByteArray(fastnbt::ByteArray::new(vec![8, 9, 10, 11])),
                ),
                ("Data", ByteArray(fastnbt::ByteArray::new(vec![3, 0, 5, 0]))),
            ]),
            "schematic",
        );
        for (index, (name, level)) in [("water", "3"), ("water", "0"), ("lava", "5"), ("lava", "0")]
            .into_iter()
            .enumerate()
        {
            let state = &grid.palette[grid.cells[index] as usize - 2];
            assert_eq!(state.name(), format!("minecraft:{name}"));
            assert_eq!(state.property("level"), Some(level));
        }
        let preview = mesh(&grid, None).unwrap();
        assert_eq!(preview.textures.modes, [0, 2, 0]);
        assert_eq!(preview.textures.pixels[TILE_PIXELS], 0x3f76e5a0);
        assert_eq!(preview.textures.pixels[2 * TILE_PIXELS], 0xff7419ff);
    }

    #[test]
    fn slabs_and_stairs_keep_their_state_geometry_without_textures() {
        let one_block = |state: &str| {
            let mut grid = BlockGrid::new([1, 1, 1]).unwrap();
            let id = grid.register(parse_state(state.into()));
            grid.insert([0, 0, 0], id);
            mesh(&grid, None).unwrap()
        };
        let bottom = one_block("minecraft:oak_slab[type=bottom]");
        assert!(bottom.faces.is_empty());
        assert!(bottom.half_faces.iter().any(|face| face[..2] == [2, 1]));
        assert!(!bottom.half_faces.iter().any(|face| face[..2] == [2, 2]));
        let top = one_block("minecraft:oak_slab[type=top]");
        assert!(top.half_faces.iter().any(|face| face[..2] == [-2, 1]));
        assert!(!top.half_faces.iter().any(|face| face[..2] == [-2, 0]));
        let double = one_block("minecraft:oak_slab[type=double]");
        assert_eq!(double.faces.len(), 6);
        assert!(double.half_faces.is_empty());

        for (shape, expected_step) in [
            ("straight", [false, true, false, true]),
            ("inner_left", [true, true, false, true]),
            ("inner_right", [false, true, true, true]),
            ("outer_left", [false, true, false, false]),
            ("outer_right", [false, false, false, true]),
        ] {
            let preview = one_block(&format!(
                "minecraft:oak_stairs[facing=east,half=bottom,shape={shape}]"
            ));
            for (index, high) in expected_step.into_iter().enumerate() {
                let x = index as i32 % 2;
                let z = index as i32 / 2;
                assert!(
                    preview
                        .half_faces
                        .iter()
                        .any(|face| face[..4] == [2, if high { 2 } else { 1 }, z, x])
                );
            }
        }
        let upside_down = one_block("minecraft:oak_stairs[facing=north,half=top,shape=straight]");
        assert!(
            upside_down
                .half_faces
                .iter()
                .any(|face| face[..4] == [-2, 0, 0, 0])
        );
        assert!(
            upside_down
                .half_faces
                .iter()
                .any(|face| face[..4] == [-2, 1, 1, 0])
        );
    }

    #[test]
    fn waterlogged_half_blocks_preserve_geometry_and_only_fill_empty_parts() {
        let render = |state: &str| {
            let mut grid = BlockGrid::new([1, 1, 1]).unwrap();
            let id = grid.register(parse_state(state.into()));
            grid.insert([0, 0, 0], id);
            mesh(&grid, None).unwrap()
        };
        for state in [
            "oak_slab[type=bottom,waterlogged=true]",
            "oak_slab[type=top,waterlogged=true]",
            "oak_stairs[facing=west,half=bottom,shape=straight,waterlogged=true]",
            "oak_stairs[facing=east,half=top,shape=inner_left,waterlogged=true]",
            "oak_stairs[facing=south,half=bottom,shape=outer_right,waterlogged=true]",
        ] {
            let dry = render(&state.replace("true", "false"));
            let wet = render(state);
            assert_eq!(wet.half_faces, dry.half_faces);
            assert!(!wet.half_faces.is_empty() && dry.model_faces.is_empty());
            assert!(!wet.model_faces.is_empty());
            let mask = half_mask(&parse_state(state.into())).unwrap();
            let mut horizontal_area = 0.0;
            for face in &wet.model_faces {
                assert_eq!(wet.textures.modes[face.material as usize], 2);
                horizontal_area += face.u[0] * face.v[2];
                for u in [0.25, 0.75] {
                    for v in [0.25, 0.75] {
                        let cell = std::array::from_fn(|axis| {
                            let p = face.origin[axis] + u * face.u[axis] + v * face.v[axis];
                            usize::from(p >= 0.5)
                        });
                        assert_eq!(mask & (1 << half_cell(cell)), 0, "{state}");
                    }
                }
            }
            assert_eq!(horizontal_area, (!mask).count_ones() as f32 / 4.0);
        }
    }

    #[test]
    fn waterlogged_slab_shares_water_surface_and_hides_internal_faces() {
        let mut grid = BlockGrid::new([2, 2, 1]).unwrap();
        let slab = grid.register(parse_state(
            "minecraft:oak_slab[type=bottom,waterlogged=true]".into(),
        ));
        let water = grid.register(parse_state("minecraft:water[level=0]".into()));
        grid.insert([0, 0, 0], slab);
        grid.insert([1, 0, 0], water);
        let preview = mesh(&grid, None).unwrap();
        let top = |x: f32| {
            preview
                .model_faces
                .iter()
                .find(|f| f.origin[0] == x && matches!(f.uv, Some(FluidUv::FlowSurface)))
                .unwrap()
        };
        let left = top(0.0);
        let right = top(1.0);
        assert!((left.origin[1] + left.u[1] - right.origin[1]).abs() < 1e-6);
        assert!(left.origin[1] > 0.5);
        assert!(
            !preview
                .model_faces
                .iter()
                .any(|f| f.origin[0] == 1.0 && f.u[2] == 1.0)
        );

        grid.insert([0, 1, 0], water);
        let stacked = mesh(&grid, None).unwrap();
        assert!(
            !stacked
                .model_faces
                .iter()
                .any(|f| f.origin[0] == 0.0 && f.origin[1] <= 1.0 && f.v[2] > 0.0)
        );
        assert!(
            stacked
                .model_faces
                .iter()
                .any(|f| f.origin == [0.0, 0.5, 0.0] && f.v[1] == 0.5)
        );
    }

    #[test]
    fn a_slab_only_hides_the_covered_half_of_an_adjacent_cube() {
        let mut grid = BlockGrid::new([2, 1, 1]).unwrap();
        let slab = grid.register(parse_state("minecraft:oak_slab[type=bottom]".into()));
        grid.insert([0, 0, 0], slab);
        grid.insert([1, 0, 0], FALLBACK_BLOCK);
        let preview = mesh(&grid, None).unwrap();
        assert!(
            !preview
                .faces
                .iter()
                .any(|face| face[0].abs() == 1 && face[1] == 1)
        );
        let touching: Vec<_> = preview
            .half_faces
            .iter()
            .filter(|face| face[0].abs() == 1 && face[1] == 2)
            .copied()
            .collect();
        assert_eq!(touching.len(), 2);
        assert_eq!(touching[0][..6], [-1, 2, 1, 0, 1, 1]);
        assert_eq!(touching[1][..6], [-1, 2, 1, 1, 1, 1]);
        for (face, color) in touching.iter().zip([0xf800f8ff, 0x000000ff]) {
            let start = face[6] as usize * TILE_PIXELS;
            assert!(
                preview.textures.pixels[start..start + TILE_PIXELS]
                    .iter()
                    .all(|&pixel| pixel == color)
            );
        }
    }

    fn png(palette: impl Fn(usize) -> [u8; 4]) -> Vec<u8> {
        let pixels: Vec<_> = (0..TILE_PIXELS).flat_map(palette).collect();
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 16, 16);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
        bytes
    }

    #[test]
    fn entities_use_primary_region_corner_and_the_same_preview_origin_as_blocks() {
        let data = fastnbt::nbt!({
            "MinecraftDataVersion":4903,"Version":7,
            "Regions":{
                "a":{"Size":{"x":-5,"y":4,"z":5},"Position":{"x":7,"y":-1,"z":1},
                    "BlockStatePalette":[{"Name":"minecraft:air"}],"BlockStates":[L;0,0,0,0],
                    "Entities":[
                        {"id":"minecraft:minecart","Pos":[-3.25,0.0,2.0],"Rotation":[90.0f32,0.0f32],
                         "Passengers":[{"id":"minecraft:villager","Pos":[1500.0,64.0,3000.0]}]},
                        {"id":"minecraft:armor_stand","Pos":[-1.5,0.0,0.5]},
                        {"id":"minecraft:hopper_minecart","Pos":[-0.5,0.0,3.5]},
                        {"id":"minecraft:creeper","Pos":[-2.5,0.0,4.5]}
                    ]},
                "b":{"Size":{"x":3,"y":4,"z":5},"Position":{"x":8,"y":-1,"z":1},
                    "BlockStatePalette":[{"Name":"minecraft:air"}],"BlockStates":[L;0,0],
                    "Entities":[
                        {"id":"minecraft:item_frame","Pos":[0.5,1.5,4.0],"Facing":3i8,"Item":{"id":"minecraft:diamond"}},
                        {"id":"example:robot","Pos":[1.0,1.0,1.5],"CustomName":{"text":"运输员"}},
                        {"id":"minecraft:chest_minecart","Pos":[2.25,0.0,2.5]}
                    ]}
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let bytes = fastnbt::to_bytes(&data).unwrap();
        let tags = parse_tags(&bytes, "litematic").unwrap().0;
        assert_eq!(super::super::metadata_from_tags(tags).entity_count, 8);
        let mesh = preview_bytes(dir.path(), &bytes, "litematic").unwrap();
        assert!(mesh.faces.is_empty() && !mesh.entity_faces.is_empty());
        assert_eq!(mesh.entities.len(), 8);
        let cart = &mesh.entities[0];
        assert_eq!(cart.position, [0.75, 0., 2.]);
        assert_eq!(cart.yaw, 90.);
        assert!(cart.modeled);
        assert!(mesh.entities[1].passenger);
        assert_eq!(mesh.entities[1].position, cart.position);
        assert_eq!(mesh.entities[5].region.as_deref(), Some("b"));
        assert_eq!(mesh.entities[5].item.as_deref(), Some("minecraft:diamond"));
        assert_eq!(mesh.entities[6].position, [6., 1., 1.5]);
        assert_eq!(mesh.entities[6].custom_name.as_deref(), Some("运输员"));
        assert!(!mesh.entities[6].modeled);
        assert!(mesh.entity_faces.iter().all(|f| f.material != 0));
    }

    #[test]
    fn reads_entity_wrappers_and_ignores_block_entities_and_bad_positions() {
        use fastnbt::nbt;
        let dir = tempfile::tempdir().unwrap();
        for (ext, data) in [
            (
                "schem",
                nbt!({"Schematic":{
                    "Width":1i16,"Height":2i16,"Length":1i16,"Offset":[I;10,30,40],
                    "Blocks":{"Palette":{"minecraft:air":0},"Data":[B;0,0],"BlockEntities":[{"Id":"minecraft:chest","Pos":[I;0,0,0]}]},
                    "Entities":[{"Id":"minecraft:armor_stand","Pos":[0.5,0.0,0.5],"Data":{"Rotation":[45.0f32,0.0f32]}}]
                }}),
            ),
            (
                "schem",
                nbt!({"Width":1i16,"Height":2i16,"Length":1i16,
                    "Palette":{"minecraft:air":0},"BlockData":[B;0,0],
                    "Entities":[{"Id":"minecraft:armor_stand","Pos":[0.5,0.0,0.5],"Rotation":[45.0f32,0.0f32]}]
                }),
            ),
            (
                "nbt",
                nbt!({"size":[1,2,1],"palette":["minecraft:air"],"blocks":[],
                    "entities":[{"pos":[0.5,0.0,0.5],"nbt":{"id":"armor_stand","Pos":[20.,33.,20.],"Rotation":[45.0f32,0.0f32]}}]
                }),
            ),
            (
                "schematic",
                nbt!({"Width":1i16,"Height":2i16,"Length":1i16,"Blocks":[B;0,0],
                    "TileEntities":[{"id":"Furnace"}],
                    "Entities":[{"id":"minecraft:armor_stand","Pos":[0.5,0.0,0.5],"Rotation":[45.0f32,0.0f32]},
                        {"id":"example:bad","Pos":[0.,1.]},{"Pos":[1.,2.,3.]}]
                }),
            ),
        ] {
            let mesh = preview_bytes(dir.path(), &fastnbt::to_bytes(&data).unwrap(), ext).unwrap();
            assert_eq!(mesh.entities.len(), 1);
            assert_eq!(
                mesh.skipped_entities,
                if ext == "schematic" { 2 } else { 0 }
            );
            let entity = &mesh.entities[0];
            assert_eq!(entity.position, [0.5, 0., 0.5]);
            assert_eq!(entity.id, "minecraft:armor_stand");
            assert_eq!(entity.yaw, 45.);
            assert!(entity.modeled);
        }
    }

    #[test]
    fn uses_local_names_skins_and_item_textures_in_mixed_previews() {
        let instance = tempfile::tempdir().unwrap();
        let mut jar = ZipWriter::new(fs::File::create(instance.path().join("client.jar")).unwrap());
        let mut write = |name: &str, bytes: &[u8]| {
            jar.start_file(name, SimpleFileOptions::default()).unwrap();
            jar.write_all(bytes).unwrap();
        };
        write("net/minecraft/client/main/Main.class", b"");
        write("version.json", br#"{"world_version":4903}"#);
        write(
            "assets/minecraft/lang/zh_cn.json",
            r#"{"entity.minecraft.creeper":"苦力怕","entity.minecraft.item_frame":"物品展示框"}"#
                .as_bytes(),
        );
        write(
            "assets/minecraft/textures/block/stone.png",
            &png(|_| [136, 136, 136, 255]),
        );
        write(
            "assets/minecraft/textures/entity/creeper/creeper.png",
            &png(|_| [0, 201, 0, 255]),
        );
        write(
            "assets/minecraft/textures/item/diamond.png",
            &png(|_| [20, 221, 242, 255]),
        );
        write(
            "assets/minecraft/blockstates/stone.json",
            br#"{"variants":{"":{"model":"block/stone"}}}"#,
        );
        write("assets/minecraft/models/block/stone.json", br#"{"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{
            "up":{"texture":"block/stone"},"down":{"texture":"block/stone"},"west":{"texture":"block/stone"},
            "east":{"texture":"block/stone"},"south":{"texture":"block/stone"},"north":{"texture":"block/stone"}}}]}"#);
        jar.finish().unwrap();
        let tags = fastnbt::nbt!({
            "DataVersion":4903, "size":[4,4,3], "palette":["minecraft:stone"],
            "blocks":[{"state":0,"pos":[1,0,1]}, {"state":0,"pos":[2,0,1]}, {"state":0,"pos":[3,0,1]}],
            "entities":[
                {"pos":[1.5,1.0,1.5],"nbt":{"id":"minecraft:creeper"}},
                {"pos":[3.5,0.5,2.03],"nbt":{"id":"minecraft:item_frame","Item":{"id":"minecraft:diamond"}}},
                {"pos":[2.5,0.5,1.5],"nbt":{"id":"minecraft:armor_stand"}}
            ]
        });
        let mesh =
            preview_bytes(instance.path(), &fastnbt::to_bytes(&tags).unwrap(), "nbt").unwrap();
        assert_eq!(mesh.entities[0].name.as_deref(), Some("苦力怕"));
        assert!(!mesh.faces.is_empty());
        for color in [0x00c900ff, 0x14ddf2ff] {
            assert!(
                mesh.entity_faces.iter().any(|face| mesh.textures.pixels
                    [face.material as usize * TILE_PIXELS]
                    == color)
            );
        }
    }

    #[test]
    fn renders_block_entities_without_client_block_geometry() {
        let root = tempfile::tempdir().unwrap();
        let client = root.path().join("client.jar");
        let mut jar = ZipWriter::new(fs::File::create(&client).unwrap());
        for path in [
            "entity/chest/normal_left",
            "entity/chest/normal_right",
            "entity/shulker/shulker_red",
            "block/oak_planks",
        ] {
            jar.start_file(
                format!("assets/minecraft/textures/{path}.png"),
                SimpleFileOptions::default(),
            )
            .unwrap();
            jar.write_all(&png(|index| [100 + (index % 16) as u8, 111, 58, 255]))
                .unwrap();
        }
        jar.finish().unwrap();
        let mut grid = BlockGrid::new([4, 1, 1]).unwrap();
        for (x, state) in [
            "minecraft:chest[facing=south,type=right]",
            "minecraft:chest[facing=south,type=left]",
            "minecraft:red_shulker_box[facing=east]",
            "minecraft:oak_sign[rotation=2]",
        ]
        .into_iter()
        .enumerate()
        {
            let id = grid.register(parse_state(state.into()));
            grid.insert([x, 0, 0], id);
        }
        let preview = mesh(
            &grid,
            Some((
                SchematicTextures::open(&client).unwrap(),
                TextureSource {
                    version: "fixture".into(),
                    fallback: false,
                },
            )),
        )
        .unwrap();
        assert!(preview.faces.is_empty());
        assert!(preview.model_faces.iter().all(|face| face.material != 0));
        let front = |x| {
            let face = preview
                .model_faces
                .iter()
                .find(|face| {
                    face.origin == [x, 9.0 / 16.0, 15.0 / 16.0] && face.u[0] == 15.0 / 16.0
                })
                .unwrap();
            let start = face.material as usize * TILE_PIXELS;
            (preview.textures.pixels[start..start + 16])
                .iter()
                .map(|pixel| pixel.to_be_bytes()[0])
                .collect::<Vec<_>>()
        };
        let right = front(1.0 / 16.0);
        let left = front(1.0);
        assert_eq!((right[15], left[0]), (110, 114));
        assert!(
            !preview
                .model_faces
                .iter()
                .any(|face| face.origin[0] == 1.0 && face.u[0] == 0.0 && face.v[0] == 0.0)
        );
        assert!(
            preview
                .model_faces
                .iter()
                .any(|face| face.origin[0] == 2.25 && face.u[0] == 0.0 && face.v[0] > 0.0)
        );
        assert!(
            preview
                .model_faces
                .iter()
                .any(|face| face.origin[0] >= 3.0 && face.origin[1] > 1.0)
        );
    }

    #[test]
    fn multipart_blocks_and_sloped_planes_use_their_client_models() {
        let root = tempfile::tempdir().unwrap();
        let client = root.path().join("client.jar");
        let mut jar = ZipWriter::new(fs::File::create(&client).unwrap());
        let mut write = |name: &str, bytes: &[u8]| {
            jar.start_file(
                format!("assets/minecraft/{name}"),
                SimpleFileOptions::default(),
            )
            .unwrap();
            jar.write_all(bytes).unwrap();
        };
        write(
            "blockstates/oak_fence.json",
            br#"{"multipart":[
            {"apply":{"model":"block/post"}},
            {"when":{"east":"true"},"apply":{"model":"block/arm","y":90,"uvlock":true}}
        ]}"#,
        );
        write(
            "models/block/post.json",
            br#"{"elements":[
            {"from":[6,0,6],"to":[10,16,10],"faces":{"up":{"texture":"block/wood"}}}
        ]}"#,
        );
        write(
            "models/block/arm.json",
            br##"{"textures":{"wood":{"sprite":"block/wood","force_translucent":true}},"elements":[
            {"from":[6,4,0],"to":[10,12,6],"faces":{
                "up":{"texture":"#wood"},
                "north":{"texture":"#wood","cullface":"north"}
            }}
        ]}"##,
        );
        write(
            "blockstates/rail.json",
            br#"{"variants":{"shape=ascending_east":{"model":"block/slope","y":90}}}"#,
        );
        write("models/block/slope.json", br#"{"elements":[
            {"from":[0,9,0],"to":[16,9,16],"rotation":{"origin":[8,9,8],"axis":"x","angle":45,"rescale":true},
              "faces":{"up":{"texture":"block/rail","uv":[4,8,12,16]}}}
        ]}"#);
        write(
            "textures/block/wood.png",
            &png(|index| [(index % 16) as u8, (index / 16) as u8, 50, 255]),
        );
        write(
            "textures/block/rail.png",
            &png(|index| {
                let x = (index % 16) as u8;
                [x, (index / 16) as u8, 0, if x == 4 { 0 } else { 255 }]
            }),
        );
        jar.finish().unwrap();

        let mut grid = BlockGrid::new([3, 1, 1]).unwrap();
        let fence = grid.register(parse_state("minecraft:oak_fence[east=true]".into()));
        let rail = grid.register(parse_state("minecraft:rail[shape=ascending_east]".into()));
        grid.insert([0, 0, 0], fence);
        grid.insert([2, 0, 0], rail);
        let render = |grid: &BlockGrid| {
            mesh(
                grid,
                Some((
                    SchematicTextures::open(&client).unwrap(),
                    TextureSource {
                        version: "fixture".into(),
                        fallback: false,
                    },
                )),
            )
            .unwrap()
        };
        let connected = render(&grid);
        assert_eq!(connected.model_faces.len(), 4);
        assert!(connected.faces.is_empty());
        let arm = connected
            .model_faces
            .iter()
            .find(|face| face.origin[1] == 0.75)
            .unwrap();
        assert_eq!(arm.origin, [1.0, 0.75, 0.375]);
        assert_eq!(arm.u, [-0.375, 0.0, 0.0]);
        let arm_tile = arm.material as usize * TILE_PIXELS;
        assert_eq!(
            connected.textures.pixels[arm_tile].to_be_bytes(),
            [9, 0, 50, 255]
        );

        grid.insert([1, 0, 0], FALLBACK_BLOCK);
        let touching = render(&grid);
        assert_eq!(touching.model_faces.len(), 3);
        assert!(touching.faces.iter().any(|face| face[..2] == [-1, 1]));
        let slope = touching.model_faces.last().unwrap();
        assert_eq!(slope.origin, [3.0, 1.0625, 0.0]);
        assert_eq!(slope.u, [-1.0, -1.0, 0.0]);
        assert_eq!(slope.v, [0.0, 0.0, 1.0]);
        let material = slope.material as usize;
        let tile = &touching.textures.pixels[material * TILE_PIXELS..][..TILE_PIXELS];
        assert_eq!(touching.textures.modes[material], 1);
        assert_eq!(tile[0].to_be_bytes(), [4, 8, 0, 0]);
        assert_eq!(tile[255].to_be_bytes(), [11, 15, 0, 255]);

        let wet_fence = grid.register(parse_state(
            "minecraft:oak_fence[east=true,waterlogged=true]".into(),
        ));
        grid.insert([0, 0, 0], wet_fence);
        grid.insert([1, 0, 0], 0);
        let wet = render(&grid);
        assert_eq!(wet.faces, connected.faces);
        assert_eq!(
            wet.model_faces
                .iter()
                .filter(|f| wet.textures.modes[f.material as usize] != 2)
                .count(),
            connected.model_faces.len()
        );
        assert!(
            wet.model_faces
                .iter()
                .any(|f| f.light == -1.0 && wet.textures.modes[f.material as usize] == 2)
        );
        assert!(!wet.has_missing_textures);
    }

    #[test]
    fn half_blocks_use_client_elements_rotations_and_cropped_uvs() {
        let root = tempfile::tempdir().unwrap();
        let client = root.path().join("client.jar");
        let mut jar = ZipWriter::new(fs::File::create(&client).unwrap());
        let mut write = |name: &str, bytes: &[u8]| {
            jar.start_file(name, SimpleFileOptions::default()).unwrap();
            jar.write_all(bytes).unwrap();
        };
        write("assets/minecraft/blockstates/oak_slab.json", br#"{"variants":{"type=bottom":{"model":"block/bottom"},"type=top":{"model":"block/top"}}}"#);
        write("assets/minecraft/blockstates/oak_stairs.json", br#"{"variants":{"facing=north,half=top,shape=outer_left":{"model":"block/outer","x":180,"y":270,"uvlock":true}}}"#);
        let element = |from, to| {
            serde_json::json!({
                "from": from, "to": to,
                "faces": {
                    "north":{"texture":"block/oak"},
                    "south":{"texture":"block/oak"},
                    "east":{"texture":"block/oak"},
                    "west":{"texture":"block/oak"},
                    "up":{"texture":"block/top"},
                    "down":{"texture":"block/top"},
                }
            })
        };
        let bottom = element([0, 0, 0], [16, 8, 16]);
        let top = element([0, 8, 0], [16, 16, 16]);
        let corner = element([8, 8, 8], [16, 16, 16]);
        for (name, elements) in [
            ("bottom", vec![bottom.clone()]),
            ("top", vec![top]),
            ("outer", vec![bottom, corner]),
        ] {
            let model = serde_json::json!({"elements": elements});
            write(
                &format!("assets/minecraft/models/block/{name}.json"),
                &serde_json::to_vec(&model).unwrap(),
            );
        }
        write(
            "assets/minecraft/textures/block/oak.png",
            &png(|index| [(index / 16) as u8, 0, 0, 255]),
        );
        write(
            "assets/minecraft/textures/block/top.png",
            &png(|_| [0, 255, 0, 255]),
        );
        jar.finish().unwrap();

        let render = |state: &str| {
            let mut grid = BlockGrid::new([1, 1, 1]).unwrap();
            let id = grid.register(parse_state(state.into()));
            grid.insert([0, 0, 0], id);
            mesh(
                &grid,
                Some((
                    SchematicTextures::open(&client).unwrap(),
                    TextureSource {
                        version: "fixture".into(),
                        fallback: false,
                    },
                )),
            )
            .unwrap()
        };
        let pixel_at = |preview: &SchematicPreview, face: [i32; 4], pixel: usize| {
            let material = preview
                .half_faces
                .iter()
                .find(|quad| quad[..4] == face)
                .unwrap()[6] as usize;
            preview.textures.pixels[material * TILE_PIXELS + pixel].to_be_bytes()
        };
        let bottom = render("minecraft:oak_slab[type=bottom]");
        assert_eq!(pixel_at(&bottom, [3, 2, 0, 0], 0), [15, 0, 0, 255]);
        assert_eq!(pixel_at(&bottom, [3, 2, 0, 0], 255), [8, 0, 0, 255]);
        assert_eq!(pixel_at(&bottom, [2, 1, 0, 0], 0), [0, 255, 0, 255]);
        let top = render("minecraft:oak_slab[type=top]");
        assert_eq!(pixel_at(&top, [3, 2, 0, 1], 0), [7, 0, 0, 255]);
        let stairs = render("minecraft:oak_stairs[facing=north,half=top,shape=outer_left]");
        assert_eq!(pixel_at(&stairs, [-2, 0, 0, 0], 0), [0, 255, 0, 255]);
        assert_eq!(pixel_at(&stairs, [-2, 1, 0, 1], 0), [0, 255, 0, 255]);
    }

    #[test]
    fn reads_rotated_multiface_textures_and_preserves_transparent_interfaces() {
        let instance = tempfile::tempdir().unwrap();
        let client = instance.path().join("client.jar");
        let mut jar = ZipWriter::new(fs::File::create(&client).unwrap());
        let mut write = |name: &str, bytes: &[u8]| {
            jar.start_file(name, SimpleFileOptions::default()).unwrap();
            jar.write_all(bytes).unwrap();
        };
        write("net/minecraft/client/main/Main.class", b"");
        write("version.json", br#"{"world_version":4189}"#);
        let element = |faces: serde_json::Value| serde_json::json!({"from":[0,0,0],"to":[16,16,16],"faces":faces});
        let faces = |default: &str, special: (&str, &str)| {
            let mut faces = serde_json::Map::new();
            for direction in ["down", "up", "north", "south", "east", "west"] {
                let texture = if direction == special.0 {
                    special.1
                } else {
                    default
                };
                faces.insert(direction.into(), serde_json::json!({"texture":texture}));
            }
            serde_json::Value::Object(faces)
        };
        let mut cube_faces = faces("#side", ("up", "#top"));
        cube_faces["down"] = serde_json::json!({"texture":"#top"});
        let cube = serde_json::json!({"elements":[element(cube_faces)]});
        write(
            "assets/minecraft/models/block/test_cube.json",
            &serde_json::to_vec(&cube).unwrap(),
        );
        write("assets/minecraft/blockstates/oak_log.json", br#"{"variants":{"axis=y":{"model":"block/oak_log"},"axis=x":{"model":"block/oak_log","x":90,"y":90}}}"#);
        write(
            "assets/minecraft/models/block/oak_log.json",
            br#"{"parent":"block/test_cube","textures":{"side":"block/bark","top":"block/end"}}"#,
        );
        write("assets/minecraft/blockstates/furnace.json", br#"{"variants":{"facing=east,lit=false":{"model":"block/furnace","y":90},"facing=east,lit=true":{"model":"block/lit","y":90}}}"#);
        let lit =
            serde_json::json!({"elements":[element(faces("block/stone", ("north", "block/lit")))]});
        write(
            "assets/minecraft/models/block/lit.json",
            &serde_json::to_vec(&lit).unwrap(),
        );
        write("assets/minecraft/models/block/glass.json", br#"{"parent":"block/test_cube","textures":{"side":"block/glass","top":"block/glass"}}"#);
        write("assets/minecraft/models/block/stone.json", br#"{"parent":"block/test_cube","textures":{"side":"block/stone","top":"block/stone"}}"#);
        write(
            "assets/minecraft/textures/block/bark.png",
            &png(|_| [12, 102, 22, 255]),
        );
        write(
            "assets/minecraft/textures/block/end.png",
            &png(|index| [180, (index / 16) as u8, (index % 16) as u8, 255]),
        );
        write(
            "assets/minecraft/textures/block/lit.png",
            &png(|_| [250, 113, 15, 255]),
        );
        write(
            "assets/minecraft/textures/block/stone.png",
            &png(|_| [60, 60, 60, 255]),
        );
        write(
            "assets/minecraft/textures/block/glass.png",
            &png(|index| [190, 200, 220, if index % 16 == 0 { 0 } else { 128 }]),
        );
        jar.finish().unwrap();

        let relative = Path::new("schematics/test.schem");
        fs::create_dir(instance.path().join("schematics")).unwrap();
        let tags = compound([
            ("DataVersion", Int(4189)),
            ("Width", Short(6)),
            ("Height", Short(1)),
            ("Length", Short(1)),
            (
                "Palette",
                compound([
                    ("minecraft:oak_log[axis=x]", Int(0)),
                    ("minecraft:furnace[facing=east,lit=true]", Int(1)),
                    ("minecraft:glass", Int(2)),
                    ("minecraft:stone", Int(3)),
                ]),
            ),
            (
                "BlockData",
                Value::ByteArray(fastnbt::ByteArray::new(vec![0, 0, 1, 2, 2, 3])),
            ),
        ]);
        fs::write(
            instance.path().join(relative),
            fastnbt::to_bytes(&tags).unwrap(),
        )
        .unwrap();
        let preview = read_schematic_preview(instance.path(), relative).unwrap();
        let source = preview.texture_source.as_ref().unwrap();
        assert!(!source.fallback);
        assert_eq!(source.version, "DataVersion 4189");
        let material_at = |normal, plane, u, v| {
            preview
                .faces
                .iter()
                .find(|face| face[..4] == [normal, plane, u, v])
                .map(|face| face[6] as usize)
        };
        let pixel =
            |material: usize, index| preview.textures.pixels[material * TILE_PIXELS + index];
        let end = material_at(-1, 0, 0, 0).unwrap();
        assert_eq!((pixel(end, 0) >> 24, pixel(end, 15) >> 24), (180, 180));
        assert_ne!(pixel(end, 0), pixel(end, 15));
        let top = preview
            .faces
            .iter()
            .find(|face| face[..6] == [2, 1, 0, 0, 1, 2])
            .unwrap();
        assert_eq!(
            pixel(top[6] as usize, 0),
            u32::from_be_bytes([12, 102, 22, 255])
        );
        let front = material_at(1, 3, 0, 0).unwrap();
        assert_eq!(pixel(front, 0), u32::from_be_bytes([250, 113, 15, 255]));
        assert!(material_at(1, 4, 0, 0).is_none());
        assert!(material_at(-1, 4, 0, 0).is_none());
        let glass = material_at(2, 1, 0, 3).unwrap();
        assert_eq!(preview.textures.modes[glass], 2);
        assert!((0..TILE_PIXELS).any(|index| pixel(glass, index) & 255 == 0));
        assert!((0..TILE_PIXELS).any(|index| pixel(glass, index) & 255 == 128));
        assert!(material_at(-1, 5, 0, 0).is_some()); // Opaque stone remains visible through the glass.
    }

    #[test]
    fn structure_ignores_all_three_air_states_and_keeps_modded_blocks() {
        let blocks = (0..5)
            .map(|index| {
                compound([
                    ("pos", List(vec![Int(index), Int(0), Int(0)])),
                    ("state", Int(index)),
                ])
            })
            .collect();
        let grid = fixture(
            compound([
                ("size", List(vec![Int(5), Int(1), Int(1)])),
                ("palettes", List(vec![palette()])),
                ("blocks", List(blocks)),
            ]),
            "nbt",
        );
        assert_eq!(occupied(&grid), [false, false, false, true, true]);
        assert_eq!(mesh(&grid, None).unwrap().faces.len(), 6);
    }

    #[test]
    fn sponge_reads_root_and_wrapped_palettes_with_varint_indices() {
        let palette = compound([
            ("minecraft:air", Int(0)),
            ("minecraft:cave_air", Int(1)),
            ("minecraft:void_air", Int(2)),
            ("minecraft:glass[waterlogged=false]", Int(131)),
        ]);
        let data = Value::ByteArray(fastnbt::ByteArray::new(vec![0, -125, 1, 2, 1, -125, 1]));
        let size = [
            ("Width", Short(5)),
            ("Height", Short(1)),
            ("Length", Short(1)),
        ];
        let v2 = compound(
            size.clone()
                .into_iter()
                .chain([("Palette", palette.clone()), ("BlockData", data.clone())]),
        );
        let v3 = compound([(
            "Schematic",
            compound(
                size.into_iter()
                    .chain([("Blocks", compound([("Palette", palette), ("Data", data)]))]),
            ),
        )]);
        for tags in [v2, v3] {
            let grid = fixture(tags, "schem");
            assert_eq!(occupied(&grid), [false, true, false, false, true]);
            assert_eq!(grid.palette[0].property("waterlogged"), Some("false"));
            assert_eq!(mesh(&grid, None).unwrap().faces.len(), 12);
        }
    }

    #[test]
    fn litematic_reads_cross_word_palette_indices_and_negative_region_sizes() {
        let region = compound([
            (
                "Position",
                compound([("x", Int(0)), ("y", Int(0)), ("z", Int(0))]),
            ),
            (
                "Size",
                compound([("x", Int(-25)), ("y", Int(1)), ("z", Int(1))]),
            ),
            ("BlockStatePalette", palette()),
            (
                "BlockStates",
                Value::LongArray(fastnbt::LongArray::new(vec![i64::MIN | 17, 1])),
            ),
        ]);
        let grid = fixture(
            compound([("Regions", compound([("region", region)]))]),
            "litematic",
        );
        assert_eq!(grid.size, [25, 1, 1]);
        assert_eq!(
            grid.cells
                .iter()
                .enumerate()
                .filter_map(|(index, &state)| (state != 0).then_some(index))
                .collect::<Vec<_>>(),
            [21]
        );
        assert_eq!(mesh(&grid, None).unwrap().faces.len(), 6);
    }

    #[test]
    fn legacy_treats_only_full_id_zero_as_air() {
        let grid = fixture(
            compound([
                ("Width", Short(3)),
                ("Height", Short(1)),
                ("Length", Short(1)),
                (
                    "Blocks",
                    Value::ByteArray(fastnbt::ByteArray::new(vec![0, 0, 1])),
                ),
                (
                    "AddBlocks",
                    Value::ByteArray(fastnbt::ByteArray::new(vec![0x10, 0])),
                ),
            ]),
            "schematic",
        );
        assert_eq!(occupied(&grid), [false, true, true]);
        assert!(
            mesh(&BlockGrid::new([3, 1, 1]).unwrap(), None)
                .unwrap()
                .faces
                .is_empty()
        );
    }
}
