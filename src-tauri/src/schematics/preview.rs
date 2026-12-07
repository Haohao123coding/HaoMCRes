use super::{Dimensions, extension, metadata_from_tags, parse_tags, read_nbt, schematic_file};
use crate::{
    client_jar,
    map_biomes::BlockState,
    map_textures::{SchematicTextures, TILE_PIXELS, TextureTile},
};
use fastnbt::{ByteArray, LongArray};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::Path,
};

const MAX_CELLS: usize = 16 * 1024 * 1024;
const MAX_FACES: usize = 200_000;
const MAX_TEXTURES: usize = 2048;
const FALLBACK_BLOCK: u32 = 1;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchematicPreview {
    dimensions: [usize; 3],
    // Signed axis, plane, rectangle in the other two axes, and texture index.
    faces: Vec<[i32; 7]>,
    textures: TextureAtlas,
    texture_source: Option<TextureSource>,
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
}

impl TextureAtlas {
    fn new() -> Self {
        let white = [0xffffffff; TILE_PIXELS];
        Self {
            pixels: white.to_vec(),
            modes: vec![0],
            indices: HashMap::from([(white, 0)]),
        }
    }

    fn register(&mut self, tile: TextureTile) -> u32 {
        if let Some(&id) = self.indices.get(&tile) {
            return id;
        }
        if self.modes.len() == MAX_TEXTURES {
            return 0;
        }
        let id = self.modes.len() as u32;
        let mode = if tile.iter().all(|pixel| pixel & 255 == 255) {
            0
        } else if tile.iter().all(|pixel| pixel & 255 == 0) {
            3
        } else if tile.iter().any(|pixel| (1..255).contains(&(pixel & 255))) {
            2
        } else {
            1
        };
        self.pixels.extend(tile);
        self.modes.push(mode);
        self.indices.insert(tile, id);
        id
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
    let grid = decode(&bytes, &extension)?;
    let version = parse_tags(&bytes, &extension)
        .ok()
        .and_then(|(tags, _)| metadata_from_tags(tags).data_version);
    let source = client_jar::schematic_clients(instance_path, version).find_map(|client| {
        let assets = SchematicTextures::open(&client.path)?;
        Some((
            assets,
            TextureSource {
                version: client.version,
                fallback: client.fallback,
            },
        ))
    });
    mesh(&grid, source)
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

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "投影的方块数据无效。")
}

fn volume(size: [usize; 3]) -> io::Result<usize> {
    if size.contains(&0) {
        return Err(invalid());
    }
    size.into_iter()
        .try_fold(1usize, usize::checked_mul)
        .filter(|count| *count <= MAX_CELLS)
        .ok_or_else(|| io::Error::other("投影尺寸过大，无法预览。"))
}

fn is_solid(state: &str) -> bool {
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

fn read_palette_index(bytes: &mut impl Iterator<Item = u8>) -> io::Result<u32> {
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
    for (index, cell) in grid.cells.iter_mut().enumerate() {
        let high = legacy
            .add_blocks
            .as_ref()
            .and_then(|bytes| bytes.get(index / 2))
            .copied()
            .unwrap_or(0) as u8;
        if legacy.blocks[index] != 0 || (high >> ((index % 2) * 4)) & 0x0f != 0 {
            *cell = FALLBACK_BLOCK;
        }
    }
    Ok(grid)
}

fn decode_litematic(litematic: Litematic) -> io::Result<BlockGrid> {
    let mut min = [i64::MAX; 3];
    let mut max = [i64::MIN; 3];
    let mut regions = Vec::new();
    let mut cells = 0;
    for region in litematic.regions.into_values() {
        let Dimensions { x, y, z } = region.position;
        let position = [x, y, z].map(i64::from);
        let Dimensions { x, y, z } = region.size;
        let signed_size = [x, y, z].map(i64::from);
        let size = signed_size.map(|value| value.unsigned_abs() as usize);
        let count = volume(size)?;
        cells += count;
        if cells > MAX_CELLS {
            return Err(io::Error::other("投影区域过大，无法预览。"));
        }
        let mut start = position;
        for (axis, length) in signed_size.into_iter().enumerate() {
            if length < 0 {
                start[axis] += length + 1;
            }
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
        let max_index = palette.len().checked_sub(1).ok_or_else(invalid)?;
        let bits = (usize::BITS - max_index.leading_zeros()).max(2) as usize;
        let mask = (1u64 << bits) - 1;
        let words = &region.block_states;
        if words.len() != (count * bits).div_ceil(64) {
            return Err(invalid());
        }
        for index in 0..count {
            let start_bit = index * bits;
            let word = start_bit / 64;
            let shift = start_bit % 64;
            let mut entry = words[word] as u64 >> shift;
            if shift + bits > 64 {
                entry |= (words[word + 1] as u64) << (64 - shift);
            }
            let state = *palette.get((entry & mask) as usize).ok_or_else(invalid)?;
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
}

fn mesh(
    grid: &BlockGrid,
    source: Option<(SchematicTextures, TextureSource)>,
) -> io::Result<SchematicPreview> {
    let mut preview = SchematicPreview {
        dimensions: grid.size,
        faces: Vec::new(),
        textures: TextureAtlas::new(),
        texture_source: None,
    };
    if grid.cells.iter().all(|&cell| cell == 0) {
        return Ok(preview);
    }

    let mut appearances = vec![Appearance::default(); grid.palette.len() + 2];
    if let Some((mut assets, texture_source)) = source {
        preview.texture_source = Some(texture_source);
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
            appearance.faces = assets
                .block_faces(state)
                .map(|tile| tile.map_or(0, |tile| preview.textures.register(tile)));
            if let Some(name) = state.name().strip_prefix("minecraft:") {
                appearance.join =
                    matches!(name, "glass" | "tinted_glass" | "water" | "bubble_column")
                        || name.ends_with("_stained_glass");
            }
        }
    }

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
                    grid.cells[grid.index(pos)]
                } else {
                    0
                };
                pos[axis] = slice.saturating_sub(1);
                let before = if slice > 0 {
                    grid.cells[grid.index(pos)]
                } else {
                    0
                };
                let front = &appearances[before as usize];
                let back = &appearances[after as usize];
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
            merge_faces(&mut positive, width, normal, slice, &mut preview.faces)?;
            merge_faces(&mut negative, width, -normal, slice, &mut preview.faces)?;
        }
    }
    Ok(preview)
}

fn merge_faces(
    plane: &mut [u32],
    width: usize,
    normal: i32,
    slice: usize,
    faces: &mut Vec<[i32; 7]>,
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
        if faces.len() == MAX_FACES {
            return Err(io::Error::other("投影中的方块分布过于复杂，无法预览。"));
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
