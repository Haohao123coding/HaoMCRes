use super::{Dimensions, extension, read_nbt, schematic_file};
use fastnbt::{ByteArray, LongArray};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::HashMap, io, path::Path};

const MAX_CELLS: usize = 16 * 1024 * 1024;
const MAX_FACES: usize = 200_000;

#[derive(Serialize)]
pub struct SchematicPreview {
    dimensions: [usize; 3],
    // Signed axis (±1, ±2, ±3), plane, and rectangle in the other two axes.
    faces: Vec<[i32; 6]>,
}

#[derive(Deserialize)]
struct BlockState {
    #[serde(rename = "Name")]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Litematic {
    regions: HashMap<String, Region>,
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
    occupied: Vec<bool>,
}

impl BlockGrid {
    fn new(size: [usize; 3]) -> io::Result<Self> {
        Ok(Self {
            size,
            occupied: vec![false; volume(size)?],
        })
    }

    fn index(&self, [x, y, z]: [usize; 3]) -> usize {
        (y * self.size[2] + z) * self.size[0] + x
    }

    fn insert(&mut self, pos: [usize; 3]) {
        let index = self.index(pos);
        self.occupied[index] = true;
    }
}

pub fn read_schematic_preview(
    instance_path: &Path,
    relative_path: &Path,
) -> io::Result<SchematicPreview> {
    let (path, _) = schematic_file(instance_path, relative_path)?;
    let (bytes, _) = read_nbt(&path)?;
    let grid = decode(&bytes, &extension(&path))?;
    mesh(&grid)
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

fn decode_structure(structure: Structure) -> io::Result<BlockGrid> {
    let mut grid = BlockGrid::new(structure.size.map(|value| value as usize))?;
    let palette = structure
        .palette
        .or_else(|| structure.palettes?.into_iter().next())
        .ok_or_else(invalid)?;
    for block in structure.blocks {
        let pos = block.pos.map(|value| value as usize);
        if pos.into_iter().zip(grid.size).any(|(p, size)| p >= size) {
            return Err(invalid());
        }
        if is_solid(&palette.get(block.state).ok_or_else(invalid)?.name) {
            grid.insert(pos);
        }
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
        .map(|(name, index)| (index, is_solid(&name)))
        .collect();
    let mut bytes = data.iter().map(|&value| value as u8);
    for solid in &mut grid.occupied {
        *solid = *states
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
    if legacy.blocks.len() != grid.occupied.len() {
        return Err(invalid());
    }
    for (index, cell) in grid.occupied.iter_mut().enumerate() {
        let high = legacy
            .add_blocks
            .as_ref()
            .and_then(|bytes| bytes.get(index / 2))
            .copied()
            .unwrap_or(0) as u8;
        *cell = legacy.blocks[index] != 0 || (high >> ((index % 2) * 4)) & 0x0f != 0;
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
            .iter()
            .map(|state| is_solid(&state.name))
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
            if *palette.get((entry & mask) as usize).ok_or_else(invalid)? {
                grid.insert([
                    x + index % width,
                    y + index / (width * length),
                    z + index / width % length,
                ]);
            }
        }
    }
    Ok(grid)
}

fn mesh(grid: &BlockGrid) -> io::Result<SchematicPreview> {
    let mut faces = Vec::new();
    if !grid.occupied.contains(&true) {
        return Ok(SchematicPreview {
            dimensions: grid.size,
            faces,
        });
    }
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        let width = grid.size[u];
        let height = grid.size[v];
        let mut plane = vec![0i8; width * height];
        for slice in 0..=grid.size[axis] {
            for (index, cell) in plane.iter_mut().enumerate() {
                let mut pos = [0; 3];
                pos[u] = index % width;
                pos[v] = index / width;
                pos[axis] = slice;
                let after = slice < grid.size[axis] && grid.occupied[grid.index(pos)];
                pos[axis] = slice.saturating_sub(1);
                let before = slice > 0 && grid.occupied[grid.index(pos)];
                *cell = i8::from(before) - i8::from(after);
            }
            merge_faces(&mut plane, width, axis, slice, &mut faces)?;
        }
    }
    Ok(SchematicPreview {
        dimensions: grid.size,
        faces,
    })
}

fn merge_faces(
    plane: &mut [i8],
    width: usize,
    axis: usize,
    slice: usize,
    faces: &mut Vec<[i32; 6]>,
) -> io::Result<()> {
    for index in 0..plane.len() {
        let normal = plane[index];
        if normal == 0 {
            continue;
        }
        let x = index % width;
        let y = index / width;
        let span = plane[index..index + width - x]
            .iter()
            .take_while(|&&cell| cell == normal)
            .count();
        let mut end = index + width;
        while end + span <= plane.len() && plane[end..end + span].iter().all(|&cell| cell == normal)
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
            (axis as i32 + 1) * i32::from(normal),
            slice as i32,
            x as i32,
            y as i32,
            span as i32,
            ((end - index) / width) as i32,
        ]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastnbt::Value::{self, *};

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
        assert_eq!(grid.occupied, [false, false, false, true, true]);
        assert_eq!(mesh(&grid).unwrap().faces.len(), 6);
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
            assert_eq!(grid.occupied, [false, true, false, false, true]);
            assert_eq!(mesh(&grid).unwrap().faces.len(), 12);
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
            grid.occupied
                .iter()
                .enumerate()
                .filter_map(|(index, &solid)| solid.then_some(index))
                .collect::<Vec<_>>(),
            [21]
        );
        assert_eq!(mesh(&grid).unwrap().faces.len(), 6);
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
        assert_eq!(grid.occupied, [false, true, true]);
        assert!(
            mesh(&BlockGrid::new([3, 1, 1]).unwrap())
                .unwrap()
                .faces
                .is_empty()
        );
    }
}
