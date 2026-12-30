use crate::{
    java_random::JavaRandom,
    map_dimensions::region_path,
    map_textures::{ColorSample, MapTextures},
    saves::{level_path, read_world_seed},
};
use fastnbt::LongArray;
use flate2::read::{GzDecoder, ZlibDecoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

const CHUNK_SIDE: usize = 16;
const COLUMN_COUNT: usize = CHUNK_SIDE * CHUNK_SIDE;
const SECTOR_SIZE: u64 = 4096;
const MAX_CHUNK_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapChunkSurface {
    slime_chunk: Option<bool>,
    biomes: Vec<Option<String>>,
    colors: Vec<Option<u32>>,
    surface_heights: Vec<Option<i32>>,
    north_height_deltas: Vec<i8>,
    northwest_height_deltas: Vec<i8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    water: Option<Vec<Option<WaterOverlay>>>,
}

#[derive(Debug, PartialEq, Serialize)]
struct WaterOverlay {
    color: u32,
    depth: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    plant: Option<PlantOverlay>,
}

#[derive(Debug, PartialEq, Serialize)]
struct PlantOverlay {
    color: u32,
    depth: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SurfaceColumn<'a> {
    y: i32,
    block: Option<&'a BlockState>,
    water: Option<WaterColumn>,
    aquatic_plant: Option<(&'a BlockState, i32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct WaterColumn {
    surface_y: i32,
    depth: u16,
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(rename = "yPos")]
    bottom_section: i32,
    #[serde(rename = "Status", alias = "status")]
    status: Option<String>,
    #[serde(rename = "Heightmaps", alias = "heightmaps", default)]
    heightmaps: HashMap<String, LongArray>,
    sections: Vec<Section>,
}

#[derive(Deserialize)]
struct Section {
    #[serde(rename = "Y")]
    y: i8,
    block_states: Option<Palette<BlockState>>,
    biomes: Option<Palette<String>>,
}

#[derive(Deserialize)]
struct Palette<T> {
    palette: Vec<T>,
    data: Option<LongArray>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(untagged)]
pub enum BlockState {
    Identifier(String),
    WithProperties {
        // Mixed NBT lists wrap plain IDs in a compound with an empty key.
        #[serde(rename = "Name", alias = "id", alias = "")]
        name: String,
        #[serde(rename = "Properties", alias = "properties", default)]
        properties: BTreeMap<String, String>,
    },
}

impl BlockState {
    pub fn name(&self) -> &str {
        match self {
            Self::Identifier(name) | Self::WithProperties { name, .. } => name,
        }
    }

    pub fn property(&self, key: &str) -> Option<&str> {
        match self {
            Self::Identifier(_) => None,
            Self::WithProperties { properties, .. } => properties.get(key).map(String::as_str),
        }
    }

    fn is_water(&self) -> bool {
        self.is_aquatic_plant()
            || matches!(self.name(), "minecraft:water" | "minecraft:bubble_column")
    }

    pub(crate) fn is_aquatic_plant(&self) -> bool {
        matches!(
            self.name(),
            "minecraft:kelp"
                | "minecraft:kelp_plant"
                | "minecraft:seagrass"
                | "minecraft:tall_seagrass"
        )
    }
}

impl<T> Palette<T> {
    fn get(&self, index: usize, min_bits: u32) -> Option<&T> {
        if self.palette.len() == 1 {
            return self.palette.first();
        }
        let bits = bits_for(self.palette.len().checked_sub(1)?).max(min_bits);
        let data = self.data.as_ref()?;
        self.palette.get(packed_value(data, bits, index)?)
    }
}

fn bits_for(maximum: usize) -> u32 {
    usize::BITS - maximum.leading_zeros()
}

fn packed_value(data: &[i64], bits: u32, index: usize) -> Option<usize> {
    let entries_per_word = 64 / bits as usize;
    let word = *data.get(index / entries_per_word)? as u64;
    let shift = index % entries_per_word * bits as usize;
    Some(((word >> shift) & ((1u64 << bits) - 1)) as usize)
}

impl Chunk {
    fn section(&self, y: i32) -> Option<&Section> {
        self.sections
            .iter()
            .find(|section| i32::from(section.y) == y)
    }

    fn is_generated(&self) -> bool {
        self.status
            .as_deref()
            .is_none_or(|status| matches!(status, "full" | "minecraft:full"))
    }

    fn surface_columns(
        &self,
        positions: impl ExactSizeIterator<Item = (usize, usize)>,
    ) -> Vec<Option<SurfaceColumn<'_>>> {
        let Some(top_section) = self
            .sections
            .iter()
            .filter(|section| section.block_states.is_some() || section.biomes.is_some())
            .map(|section| i32::from(section.y))
            .max()
        else {
            return vec![None; positions.len()];
        };
        // Section Y is a signed byte in this format.
        if !(-128..=top_section).contains(&self.bottom_section) {
            return vec![None; positions.len()];
        }
        let bottom = self.bottom_section * 16;
        let top = top_section * 16 + 15;
        let bits = bits_for((top + 1 - bottom) as usize);
        let entries_per_word = 64 / bits as usize;
        let heightmap = self
            .heightmaps
            .get("WORLD_SURFACE")
            .or_else(|| self.heightmaps.get("minecraft:world_surface"))
            .filter(|data| data.len() == COLUMN_COUNT.div_ceil(entries_per_word));

        positions
            .map(|(x, z)| {
                let column = z * CHUNK_SIDE + x;
                let saved_surface = heightmap
                    .and_then(|data| packed_value(data, bits, column))
                    .filter(|height| *height <= (top + 1 - bottom) as usize)
                    .map(|height| bottom + height as i32 - 1);
                let start = saved_surface.unwrap_or(top);
                let mut water: Option<WaterColumn> = None;
                let mut aquatic_plant = None;
                'column: for section_y in (self.bottom_section..=start.div_euclid(16)).rev() {
                    let Some(states) = self
                        .section(section_y)
                        .and_then(|section| section.block_states.as_ref())
                    else {
                        if water.is_some() {
                            break;
                        }
                        continue;
                    };
                    let section_bottom = section_y * 16;
                    for y in (section_bottom..=start.min(section_bottom + 15)).rev() {
                        let index = (y - section_bottom) as usize * COLUMN_COUNT + column;
                        let Some(block) = states.get(index, 4) else {
                            if water.is_some() {
                                break 'column;
                            }
                            continue;
                        };
                        if block.is_water() {
                            if block.is_aquatic_plant() {
                                aquatic_plant.get_or_insert((block, y));
                            }
                            water
                                .get_or_insert(WaterColumn {
                                    surface_y: y,
                                    depth: 0,
                                })
                                .depth += 1;
                            continue;
                        }
                        if matches!(
                            block.name(),
                            "minecraft:air"
                                | "minecraft:cave_air"
                                | "minecraft:void_air"
                                | "minecraft:short_grass"
                                | "minecraft:tall_grass"
                                | "minecraft:torch"
                                | "minecraft:wall_torch"
                                | "minecraft:glass"
                                | "minecraft:glass_pane"
                                | "minecraft:light"
                                | "minecraft:barrier"
                                | "minecraft:structure_void"
                        ) {
                            if water.is_some() {
                                break 'column;
                            }
                            continue;
                        }
                        return Some(SurfaceColumn {
                            y,
                            block: Some(block),
                            water,
                            aquatic_plant,
                        });
                    }
                }
                // Fully generated air columns can still have saved biome samples.
                Some(SurfaceColumn {
                    y: water.map_or_else(
                        || saved_surface.unwrap_or(bottom).max(bottom),
                        |water| water.surface_y,
                    ),
                    block: None,
                    water,
                    aquatic_plant,
                })
            })
            .collect()
    }

    fn biome_at_sample(&self, [x, y, z]: [i32; 3]) -> Option<&str> {
        let sections = self
            .sections
            .iter()
            .filter(|section| section.biomes.is_some())
            .map(|section| i32::from(section.y));
        let lowest = sections.clone().min()? * 4;
        let highest = sections.max()? * 4 + 3;
        let y = y.clamp(lowest, highest);
        let section = self.section(y.div_euclid(4))?;
        let index = ((y.rem_euclid(4) * 4 + z.rem_euclid(4)) * 4 + x.rem_euclid(4)) as usize;
        section.biomes.as_ref()?.get(index, 1).map(String::as_str)
    }
}

fn read_chunk(region: &Path, chunk_x: i32, chunk_z: i32) -> io::Result<Option<Chunk>> {
    let region_x = chunk_x.div_euclid(32);
    let region_z = chunk_z.div_euclid(32);
    let mut file = match File::open(region.join(format!("r.{region_x}.{region_z}.mca"))) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let index = chunk_x.rem_euclid(32) + chunk_z.rem_euclid(32) * 32;
    file.seek(SeekFrom::Start(index as u64 * 4))?;
    let mut location = [0; 4];
    file.read_exact(&mut location)?;
    if location == [0; 4] {
        return Ok(None);
    }
    let sector = u32::from_be_bytes(location) >> 8;
    let sector_count = u64::from(location[3]);
    if sector < 2 || sector_count == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid chunk location",
        ));
    }

    file.seek(SeekFrom::Start(u64::from(sector) * SECTOR_SIZE))?;
    let mut header = [0; 5];
    file.read_exact(&mut header)?;
    let [a, b, c, d, compression] = header;
    let length = u64::from(u32::from_be_bytes([a, b, c, d]));
    if length == 0 || length + 4 > sector_count * SECTOR_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid chunk length",
        ));
    }
    let compressed: Box<dyn Read> = if compression & 0x80 != 0 {
        if length != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid external chunk length",
            ));
        }
        let external = File::open(region.join(format!("c.{chunk_x}.{chunk_z}.mcc")))?;
        if external.metadata()?.len() > MAX_CHUNK_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "external chunk is too large",
            ));
        }
        Box::new(external)
    } else {
        Box::new(file.take(length - 1))
    };
    let decompressed: Box<dyn Read> = match compression & 0x7f {
        1 => Box::new(GzDecoder::new(compressed)),
        2 => Box::new(ZlibDecoder::new(compressed)),
        3 => compressed,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported chunk compression",
            ));
        }
    };
    let mut bytes = Vec::new();
    decompressed
        .take(MAX_CHUNK_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CHUNK_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "decompressed chunk is too large",
        ));
    }
    fastnbt::from_bytes(&bytes)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

#[derive(Clone, Copy)]
struct MapSeeds {
    world: i64,
    biome: i64,
}

fn map_seeds(world: &Path, level: &Path) -> Option<MapSeeds> {
    let seed = read_world_seed(world, level)?;
    let hash = Sha256::digest(seed.to_le_bytes());
    Some(MapSeeds {
        world: seed,
        biome: i64::from_le_bytes(hash[..8].try_into().ok()?),
    })
}

fn is_slime_chunk(world_seed: i64, x: i32, z: i32) -> bool {
    // Java overflows each int product before widening. Only z² uses a long multiplier.
    let seed = world_seed
        .wrapping_add(i64::from(x.wrapping_mul(x).wrapping_mul(4_987_142)))
        .wrapping_add(i64::from(x.wrapping_mul(5_947_611)))
        .wrapping_add(i64::from(z.wrapping_mul(z)) * 4_392_871)
        .wrapping_add(i64::from(z.wrapping_mul(389_711)));
    JavaRandom::new(seed ^ 987_234_911).next_int(10) == 0
}

fn next_seed(seed: i64, salt: i64) -> i64 {
    seed.wrapping_mul(
        seed.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407),
    )
    .wrapping_add(salt)
}

// Select one of the eight saved samples using Java Edition's biome zoom seed.
fn closest_sample(position: [i32; 3], seed: i64) -> [i32; 3] {
    let shifted = position.map(|coordinate| coordinate - 2);
    let base = shifted.map(|coordinate| coordinate.div_euclid(4));
    let fraction = shifted.map(|coordinate| f64::from(coordinate.rem_euclid(4)) / 4.0);
    let mut closest = base;
    let mut nearest = f64::INFINITY;
    for corner in 0..8 {
        let step = [(corner >> 2) & 1, (corner >> 1) & 1, corner & 1];
        let sample = std::array::from_fn(|axis| base[axis] + step[axis]);
        let mut state = sample
            .into_iter()
            .cycle()
            .take(6)
            .fold(seed, |state, coordinate| {
                next_seed(state, i64::from(coordinate))
            });
        let offsets: [f64; 3] = std::array::from_fn(|axis| {
            let jitter = (((state >> 24).rem_euclid(1024) as f64) / 1024.0 - 0.5) * 0.9;
            state = next_seed(state, seed);
            fraction[axis] - f64::from(step[axis]) + jitter
        });
        let distance = offsets[2] * offsets[2] + offsets[1] * offsets[1] + offsets[0] * offsets[0];
        if distance < nearest {
            nearest = distance;
            closest = sample;
        }
    }
    closest
}

fn sample_biome<'a>(
    chunks: &'a mut HashMap<(i32, i32), Option<Chunk>>,
    region: &Path,
    origin: ((i32, i32), &'a Chunk),
    sample: [i32; 3],
) -> Option<&'a str> {
    let chunk_x = sample[0].div_euclid(4);
    let chunk_z = sample[2].div_euclid(4);
    if (chunk_x, chunk_z) == origin.0 {
        return origin.1.biome_at_sample(sample);
    }
    chunks
        .entry((chunk_x, chunk_z))
        .or_insert_with(|| read_chunk(region, chunk_x, chunk_z).ok().flatten())
        .as_ref()?
        .biome_at_sample(sample)
}

fn sample_position(sample: usize, step: usize) -> (usize, usize) {
    let side = CHUNK_SIDE / step;
    (
        sample % side * step + step / 2,
        sample / side * step + step / 2,
    )
}

fn terrain_height(surface: Option<SurfaceColumn<'_>>) -> Option<i32> {
    let surface = surface?;
    surface.block.map(|_| surface.y)
}

fn height_delta(current: Option<i32>, neighbor: Option<i32>) -> i8 {
    current.zip(neighbor).map_or(0, |(current, neighbor)| {
        (current - neighbor).clamp(-128, 127) as i8
    })
}

fn neighbor_heights(
    neighbors: &mut HashMap<(i32, i32), Option<Chunk>>,
    region: &Path,
    [chunk_x, chunk_z]: [i32; 2],
    positions: impl ExactSizeIterator<Item = (usize, usize)>,
) -> Vec<Option<i32>> {
    let neighbor = neighbors
        .entry((chunk_x, chunk_z))
        .or_insert_with(|| read_chunk(region, chunk_x, chunk_z).ok().flatten());
    match neighbor.as_ref().filter(|chunk| chunk.is_generated()) {
        Some(chunk) => chunk
            .surface_columns(positions)
            .into_iter()
            .map(terrain_height)
            .collect(),
        None => vec![None; positions.len()],
    }
}

pub fn read_map_surfaces(
    instance: &Path,
    save_folder: &str,
    dimension: &str,
    chunks: &[[i32; 2]],
    sample_step: usize,
    biome_y: Option<i32>,
    client_jar: Option<&Path>,
    textures: &MapTextures,
) -> io::Result<Vec<Result<Option<MapChunkSurface>, String>>> {
    // Each section has 16 blocks and its saved Y index is a signed byte.
    if chunks.len() > 64
        || !matches!(sample_step, 1 | 2)
        || biome_y.is_some_and(|y| !(-2048..=2047).contains(&y))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid map batch",
        ));
    }
    let level = level_path(instance, save_folder)?;
    let world = level.parent().unwrap();
    let region = region_path(world, dimension)?;
    let seeds = map_seeds(world, &level);
    Ok(chunks
        .iter()
        .map(|&[x, z]| {
            read_map_surface(
                &region,
                [x, z],
                seeds,
                sample_step,
                biome_y,
                client_jar,
                textures,
            )
            .map_err(|error| error.to_string())
        })
        .collect())
}

fn read_map_surface(
    region: &Path,
    [chunk_x, chunk_z]: [i32; 2],
    seeds: Option<MapSeeds>,
    sample_step: usize,
    biome_y: Option<i32>,
    client_jar: Option<&Path>,
    textures: &MapTextures,
) -> io::Result<Option<MapChunkSurface>> {
    if !(-1_875_001..=1_875_000).contains(&chunk_x) || !(-1_875_001..=1_875_000).contains(&chunk_z)
    {
        return Ok(None);
    }
    let Some(chunk) = read_chunk(region, chunk_x, chunk_z)? else {
        return Ok(None);
    };
    if !chunk.is_generated() {
        return Ok(None);
    }
    let sample_count = (CHUNK_SIDE / sample_step).pow(2);
    let positions = (0..sample_count).map(|sample| sample_position(sample, sample_step));
    let surface = chunk.surface_columns(positions.clone());
    let origin = ((chunk_x, chunk_z), &chunk);
    let mut neighbors = HashMap::new();
    let mut samples = HashMap::new();
    let mut biome_at = |position: [i32; 3]| -> Option<Arc<str>> {
        samples
            .entry(position)
            .or_insert_with(|| {
                let direct = position.map(|coordinate| coordinate.div_euclid(4));
                let nearest = seeds.map_or(direct, |seeds| closest_sample(position, seeds.biome));
                if let Some(biome) = sample_biome(&mut neighbors, region, origin, nearest) {
                    return Some(biome.into());
                }
                sample_biome(&mut neighbors, region, origin, direct).map(Arc::from)
            })
            .clone()
    };
    let columns = positions
        .clone()
        .zip(surface.iter().copied())
        .map(|((x, z), surface)| {
            let surface = surface?;
            let x = chunk_x * 16 + x as i32;
            let z = chunk_z * 16 + z as i32;
            Some(ColorSample {
                block: surface.block,
                position: [x, surface.y, z],
                water_y: surface.water.map(|water| water.surface_y),
                aquatic_plant: surface.aquatic_plant,
            })
        })
        .collect::<Vec<_>>();
    let biomes = if let Some(y) = biome_y {
        // Don't clamp an out-of-world slice to the closest saved biome layer.
        if chunk
            .section(y.div_euclid(16))
            .is_some_and(|section| section.biomes.is_some())
        {
            positions
                .clone()
                .map(|(x, z)| {
                    biome_at([chunk_x * 16 + x as i32, y, chunk_z * 16 + z as i32])
                        .map(|biome| biome.to_string())
                })
                .collect()
        } else {
            vec![None; sample_count]
        }
    } else {
        columns
            .iter()
            .map(|column| {
                let column = (*column)?;
                let [x, y, z] = column.position;
                biome_at([x, column.water_y.unwrap_or(y), z]).map(|biome| biome.to_string())
            })
            .collect()
    };
    let (colors, water_colors) = textures.colors(client_jar, columns.into_iter(), biome_at);
    let water = water_colors.iter().any(Option::is_some).then(|| {
        water_colors
            .into_iter()
            .zip(&surface)
            .map(|(colors, surface)| {
                let colors = colors?;
                let surface = (*surface)?;
                let water = surface.water?;
                Some(WaterOverlay {
                    color: colors.tint,
                    depth: water.depth,
                    plant: colors
                        .plant
                        .zip(surface.aquatic_plant)
                        .map(|(color, (_, y))| PlantOverlay {
                            color,
                            depth: (water.surface_y - y + 1) as u16,
                        }),
                })
            })
            .collect()
    });

    let heights: Vec<_> = surface.into_iter().map(terrain_height).collect();
    let (north_heights, northwest_heights) = if sample_step == 1 {
        let mut north = neighbor_heights(
            &mut neighbors,
            region,
            [chunk_x, chunk_z - 1],
            (0..CHUNK_SIDE).map(|x| (x, CHUNK_SIDE - 1)),
        );
        north.extend_from_slice(&heights[..sample_count - CHUNK_SIDE]);

        // At x=0, the northwest column is in the west chunk, or the northwest chunk at z=0.
        let mut west_edge = neighbor_heights(
            &mut neighbors,
            region,
            [chunk_x - 1, chunk_z - 1],
            std::iter::once((CHUNK_SIDE - 1, CHUNK_SIDE - 1)),
        );
        west_edge.extend(neighbor_heights(
            &mut neighbors,
            region,
            [chunk_x - 1, chunk_z],
            (0..CHUNK_SIDE - 1).map(|z| (CHUNK_SIDE - 1, z)),
        ));
        let mut northwest = Vec::with_capacity(sample_count);
        for (west, row) in west_edge.into_iter().zip(north.chunks_exact(CHUNK_SIDE)) {
            northwest.push(west);
            northwest.extend_from_slice(&row[..CHUNK_SIDE - 1]);
        }
        (north, northwest)
    } else {
        // The overview samples odd x/z coordinates, so both adjacent columns are local.
        let north = chunk.surface_columns(positions.clone().map(|(x, z)| (x, z - 1)));
        let northwest = chunk.surface_columns(positions.map(|(x, z)| (x - 1, z - 1)));
        (
            north.into_iter().map(terrain_height).collect(),
            northwest.into_iter().map(terrain_height).collect(),
        )
    };
    let deltas = |neighbors: Vec<_>| {
        heights
            .iter()
            .copied()
            .zip(neighbors)
            .map(|(current, neighbor)| height_delta(current, neighbor))
            .collect()
    };
    Ok(Some(MapChunkSurface {
        slime_chunk: seeds.map(|seeds| is_slime_chunk(seeds.world, chunk_x, chunk_z)),
        biomes,
        colors,
        north_height_deltas: deltas(north_heights),
        northwest_height_deltas: deltas(northwest_heights),
        surface_heights: heights,
        water,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastnbt::Value;
    use flate2::{
        Compression,
        write::{GzEncoder, ZlibEncoder},
    };
    use std::{fs, io::Write};

    fn compound<const N: usize>(fields: [(&str, Value); N]) -> Value {
        Value::Compound(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        )
    }

    #[test]
    fn slime_chunks_match_java_random_at_signed_and_distant_coordinates() {
        // Reference results from java.util.Random.nextInt(10) on chunk coordinates.
        for (seed, x, z, expected) in [
            (0, -2, 0, true),
            (0, -1, 0, false),
            (15, -1, 0, true),
            (123456789, -3, -2, true),
            (-813526070230352607, -1799992, 1789623, true),
            (-813526070230352607, -1799991, 1789623, false),
            (i64::MAX, 1, 2, true),
            (i64::MIN, 1, -3, true),
        ] {
            assert_eq!(is_slime_chunk(seed, x, z), expected, "{seed}: {x}, {z}");
        }
    }

    fn write_settings(path: &Path, value: Value) {
        let mut encoder = GzEncoder::new(File::create(path).unwrap(), Compression::default());
        encoder
            .write_all(&fastnbt::to_bytes(&value).unwrap())
            .unwrap();
        encoder.finish().unwrap();
    }

    #[test]
    fn reads_original_world_seed_from_new_and_old_saves() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("saves/Example");
        let world = path.as_path();
        fs::create_dir_all(world).unwrap();
        let displayed_seed = || {
            let details = crate::saves::read_save_details(dir.path(), "Example").unwrap();
            serde_json::to_value(details).unwrap()["seed"].clone()
        };
        let level = world.join("level.dat");
        assert!(map_seeds(world, &level).is_none());
        write_settings(
            &level,
            compound([("Data", compound([("RandomSeed", Value::Long(i64::MIN))]))]),
        );
        assert_eq!(map_seeds(world, &level).unwrap().world, i64::MIN);
        assert_eq!(displayed_seed(), "-9223372036854775808");
        let settings = compound([("seed", Value::Long(i64::MAX))]);
        write_settings(
            &level,
            compound([("Data", compound([("WorldGenSettings", settings)]))]),
        );
        assert_eq!(map_seeds(world, &level).unwrap().world, i64::MAX);
        assert_eq!(displayed_seed(), "9223372036854775807");
        let data = world.join("data/minecraft");
        fs::create_dir_all(&data).unwrap();
        write_settings(
            &data.join("world_gen_settings.dat"),
            compound([("data", compound([("seed", Value::Long(0))]))]),
        );
        assert_eq!(map_seeds(world, &level).unwrap().world, 0);
        assert_eq!(displayed_seed(), "0");
    }

    #[test]
    fn reads_mixed_block_state_palettes() {
        let nbt = compound([(
            "palette",
            Value::List(vec![
                compound([("", Value::String("minecraft:air".into()))]),
                compound([
                    ("id", Value::String("minecraft:oak_stairs".into())),
                    (
                        "properties",
                        compound([("facing", Value::String("east".into()))]),
                    ),
                ]),
            ]),
        )]);
        let bytes = fastnbt::to_bytes(&nbt).unwrap();
        let palette: Palette<BlockState> = fastnbt::from_bytes(&bytes).unwrap();
        assert_eq!(palette.palette[0].name(), "minecraft:air");
        assert_eq!(palette.palette[1].name(), "minecraft:oak_stairs");
    }

    #[test]
    fn air_columns_use_saved_biomes_at_the_bottom_of_the_world() {
        let chunk = Chunk {
            bottom_section: -4,
            status: Some("minecraft:full".into()),
            heightmaps: HashMap::from([(
                "WORLD_SURFACE".into(),
                LongArray::new(vec![0; COLUMN_COUNT.div_ceil(7)]),
            )]),
            sections: (-4..12)
                .map(|y| Section {
                    y,
                    block_states: Some(Palette {
                        palette: vec![BlockState::Identifier("minecraft:air".into())],
                        data: None,
                    }),
                    biomes: Some(Palette {
                        palette: vec!["minecraft:warm_ocean".into()],
                        data: None,
                    }),
                })
                .collect(),
        };
        assert_eq!(
            chunk.surface_columns((0..COLUMN_COUNT).map(|sample| sample_position(sample, 1))),
            [Some(SurfaceColumn {
                y: -64,
                block: None,
                water: None,
                aquatic_plant: None,
            }); COLUMN_COUNT]
        );
        assert_eq!(
            chunk.biome_at_sample([0, -16, 0]),
            Some("minecraft:warm_ocean")
        );
    }

    #[test]
    fn finds_the_floor_below_contiguous_water_and_aquatic_plants() {
        let section = |y, blocks: &[(usize, usize, i64)]| {
            let mut data = vec![0; 256];
            for &(x, y, state) in blocks {
                let index = y * COLUMN_COUNT + x;
                data[index / 16] |= state << ((index % 16) * 4);
            }
            Section {
                y,
                block_states: Some(Palette {
                    palette: [
                        "minecraft:air",
                        "minecraft:water",
                        "minecraft:sand",
                        "minecraft:kelp",
                        "minecraft:bubble_column",
                        "minecraft:seagrass",
                        "minecraft:kelp_plant",
                    ]
                    .map(|name| BlockState::Identifier(name.into()))
                    .into(),
                    data: Some(LongArray::new(data)),
                }),
                biomes: None,
            }
        };
        let chunk = Chunk {
            bottom_section: 0,
            status: None,
            heightmaps: HashMap::new(),
            sections: vec![
                section(
                    1,
                    &[
                        (0, 0, 1),
                        (1, 0, 1),
                        (2, 0, 2),
                        (3, 0, 1),
                        (4, 0, 1),
                        (5, 0, 1),
                    ],
                ),
                section(
                    0,
                    &[
                        (0, 15, 3),
                        (0, 14, 6),
                        (0, 13, 2),
                        (1, 14, 2),
                        (2, 15, 1),
                        (3, 15, 4),
                        (3, 14, 5),
                        (3, 13, 2),
                        (4, 15, 1),
                        (4, 14, 1),
                        (4, 13, 1),
                        (4, 12, 1),
                        (4, 11, 2),
                        (5, 15, 1),
                        (5, 14, 1),
                        (5, 13, 1),
                        (5, 12, 6),
                        (5, 11, 1),
                        (5, 10, 2),
                    ],
                ),
            ],
        };
        let columns = chunk.surface_columns((0..6).map(|x| (x, 0)));
        let depths: Vec<_> = columns.iter().map(|column| column.unwrap().water).collect();
        assert_eq!(
            depths,
            [
                Some(WaterColumn {
                    surface_y: 16,
                    depth: 3
                }),
                Some(WaterColumn {
                    surface_y: 16,
                    depth: 1
                }),
                None,
                Some(WaterColumn {
                    surface_y: 16,
                    depth: 3
                }),
                Some(WaterColumn {
                    surface_y: 16,
                    depth: 5
                }),
                Some(WaterColumn {
                    surface_y: 16,
                    depth: 6
                }),
            ]
        );
        assert_eq!(columns[0].unwrap().block.unwrap().name(), "minecraft:sand");
        let plant_at = |index: usize| {
            columns[index]
                .unwrap()
                .aquatic_plant
                .map(|(block, y)| (block.name(), y))
        };
        assert_eq!(plant_at(0), Some(("minecraft:kelp", 15)));
        assert_eq!(plant_at(1), None);
        assert_eq!(plant_at(3), Some(("minecraft:seagrass", 14)));
        assert_eq!(plant_at(5), Some(("minecraft:kelp_plant", 12)));
        assert_eq!(
            columns.into_iter().map(terrain_height).collect::<Vec<_>>(),
            [Some(13), None, Some(16), Some(13), Some(11), Some(10)]
        );
    }

    #[test]
    fn reads_surface_biomes_from_a_negative_chunk_and_hides_missing_data() {
        let game = tempfile::tempdir().unwrap();
        let region = game
            .path()
            .join("saves/Example/dimensions/minecraft/overworld/region");
        fs::create_dir_all(&region).unwrap();
        let names = ["minecraft:plains", "minecraft:river"];
        let section = |y, surface| {
            let states = if surface {
                let mut data = vec![0; 256];
                data[240] = 1;
                data[224] = 1 << 4;
                data[255] = 1 << 60;
                compound([
                    (
                        "palette",
                        Value::List(vec![
                            Value::String("minecraft:stone".into()),
                            Value::String("minecraft:grass_block".into()),
                        ]),
                    ),
                    ("data", Value::LongArray(LongArray::new(data))),
                ])
            } else {
                compound([(
                    "palette",
                    Value::List(vec![compound([(
                        "Name",
                        Value::String("minecraft:glass".into()),
                    )])]),
                )])
            };
            compound([
                ("Y", Value::Byte(y)),
                ("block_states", states),
                (
                    "biomes",
                    compound([
                        (
                            "palette",
                            Value::List(names.map(|name| Value::String(name.into())).into()),
                        ),
                        (
                            "data",
                            Value::LongArray(LongArray::new(vec![if surface {
                                0xaaaa_aaaa_aaaa_aaaau64 as i64
                            } else {
                                -1
                            }])),
                        ),
                    ]),
                ),
            ])
        };
        // First available block is above the glass section at Y=16 (32 relative to the bottom).
        let heights_per_word = (0..10).fold(0, |word, index| word | (32i64 << (6 * index)));
        let mut heights = vec![heights_per_word; COLUMN_COUNT.div_ceil(10)];
        for (x, z, height) in [
            (0, 0, 15),
            (1, 1, 15),
            (1, 2, 13),
            (5, 5, 0),
            (0, 15, 14),
            (1, 15, 10),
            (15, 0, 12),
            (15, 15, 11),
        ] {
            let column = z * CHUNK_SIDE + x;
            let shift = (column % 10) * 6;
            heights[column / 10] = (heights[column / 10] & !(63 << shift)) | (height << shift);
        }
        let heightmap = LongArray::new(heights);
        let chunk = compound([
            ("yPos", Value::Int(-1)),
            ("Status", Value::String("minecraft:full".into())),
            (
                "Heightmaps",
                compound([("WORLD_SURFACE", Value::LongArray(heightmap))]),
            ),
            (
                "sections",
                Value::List(vec![section(-1, true), section(0, false)]),
            ),
        ]);

        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(&fastnbt::to_bytes(&chunk).unwrap())
            .unwrap();
        let payload = encoder.finish().unwrap();
        let mut region_data = vec![0; 8192];
        region_data[124..128].copy_from_slice(&[0, 0, 2, 1]);
        region_data.extend_from_slice(&(payload.len() as u32 + 1).to_be_bytes());
        region_data.push(2);
        region_data.extend_from_slice(&payload);
        region_data.resize(12288, 0);
        let region_file = region.join("r.-1.0.mca");
        fs::write(&region_file, &region_data).unwrap();

        let textures = MapTextures::default();
        let map = read_map_surfaces(
            game.path(),
            "Example",
            "minecraft:overworld",
            &[[-1, 0]],
            1,
            None,
            None,
            &textures,
        )
        .unwrap()
        .pop()
        .unwrap()
        .unwrap()
        .unwrap();
        assert_eq!(map.slime_chunk, None);
        let biomes = map.biomes;
        assert_eq!(biomes.len(), COLUMN_COUNT);
        assert_eq!(biomes[0].as_deref(), Some(names[0]));
        assert_eq!(biomes[4].as_deref(), Some(names[1]));
        assert_eq!(biomes[8].as_deref(), Some(names[0]));
        assert!(map.colors.iter().all(Option::is_none));
        assert_eq!(map.surface_heights.len(), COLUMN_COUNT);
        assert_eq!(map.surface_heights[0], Some(-2));
        assert_eq!(map.surface_heights[2], Some(-1));
        assert_eq!(map.surface_heights[5 * CHUNK_SIDE + 5], None);
        assert_eq!(map.north_height_deltas[1], 0);
        assert_eq!(map.north_height_deltas[CHUNK_SIDE + 1], -1);
        assert_eq!(map.north_height_deltas[CHUNK_SIDE * 2 + 1], -2);
        assert_eq!(map.northwest_height_deltas[0], 0);
        assert_eq!(map.northwest_height_deltas[CHUNK_SIDE * 2 + 1], -3);

        // The upper section is glass with a river biome. The heightmap skips
        // the glass, while a fixed Y must sample it, even over air columns.
        for step in [1, 2] {
            let slice = |y| {
                read_map_surfaces(
                    game.path(),
                    "Example",
                    "minecraft:overworld",
                    &[[-1, 0]],
                    step,
                    Some(y),
                    None,
                    &textures,
                )
                .unwrap()
                .pop()
                .unwrap()
                .unwrap()
                .unwrap()
            };
            let below = slice(-1);
            let above = slice(0);
            assert_eq!(below.biomes[0].as_deref(), Some(names[0]));
            assert!(
                above
                    .biomes
                    .iter()
                    .all(|id| id.as_deref() == Some(names[1]))
            );
            assert_eq!(above.surface_heights, below.surface_heights);
            assert_eq!(above.north_height_deltas, below.north_height_deltas);
            assert!(slice(16).biomes.iter().all(Option::is_none));
        }

        // The north row reaches into another region at negative chunk coordinates.
        let mut north_region = region_data.clone();
        north_region[124..128].fill(0);
        north_region[4092..4096].copy_from_slice(&[0, 0, 2, 1]);
        fs::write(region.join("r.-1.-1.mca"), north_region).unwrap();
        let with_north = read_map_surface(&region, [-1, 0], None, 1, None, None, &textures)
            .unwrap()
            .unwrap();
        assert_eq!(with_north.north_height_deltas[1], 6);

        let overview = read_map_surfaces(
            game.path(),
            "Example",
            "minecraft:overworld",
            &[[-1, 0], [-2, 0]],
            2,
            None,
            None,
            &textures,
        )
        .unwrap();
        let tile = overview[0].as_ref().unwrap().as_ref().unwrap();
        assert_eq!(tile.colors.len(), 64);
        assert_eq!(tile.biomes[0].as_deref(), Some(names[0]));
        assert_eq!(tile.surface_heights.len(), 64);
        assert_eq!(tile.surface_heights[0], Some(-2));
        assert_eq!(tile.north_height_deltas.len(), 64);
        assert_eq!(tile.north_height_deltas[0], -1);
        assert_eq!(tile.north_height_deltas[8], 3);
        assert_eq!(tile.northwest_height_deltas.len(), 64);
        assert_eq!(tile.northwest_height_deltas[0], 0);
        assert!(overview[1].as_ref().unwrap().is_none());
        assert_eq!(
            read_map_surface(&region, [-2, 0], None, 1, None, None, &textures).unwrap(),
            None
        );
        assert_eq!(
            read_map_surface(&region, [0, 0], None, 1, None, None, &textures).unwrap(),
            None
        );

        // Add the west and northwest chunks, reusing the fixture at each location.
        region_data[120..124].copy_from_slice(&[0, 0, 2, 1]);
        fs::write(&region_file, &region_data).unwrap();
        let north_file = region.join("r.-1.-1.mca");
        let mut north_region = fs::read(&north_file).unwrap();
        north_region[4088..4092].copy_from_slice(&[0, 0, 2, 1]);
        fs::write(north_file, north_region).unwrap();
        let with_neighbors = read_map_surface(&region, [-1, 0], None, 1, None, None, &textures)
            .unwrap()
            .unwrap();
        assert_eq!(with_neighbors.northwest_height_deltas[0], 4);
        assert_eq!(with_neighbors.northwest_height_deltas[1], 2);
        assert_eq!(with_neighbors.northwest_height_deltas[CHUNK_SIDE], 4);

        write_settings(
            &game.path().join("saves/Example/level.dat"),
            compound([("Data", compound([("RandomSeed", Value::Long(15))]))]),
        );
        for step in [1, 2] {
            let tiles = read_map_surfaces(
                game.path(),
                "Example",
                "minecraft:overworld",
                &[[-1, 0], [-2, 0]],
                step,
                None,
                None,
                &textures,
            )
            .unwrap();
            let json = serde_json::to_value(&tiles).unwrap();
            assert_eq!(json[0]["Ok"]["slimeChunk"], true);
            assert_eq!(json[1]["Ok"]["slimeChunk"], false);
        }

        region_data.truncate(8192);
        fs::write(region_file, region_data).unwrap();
        assert_eq!(
            read_map_surface(&region, [-1, 0], None, 1, None, None, &textures)
                .unwrap_err()
                .kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
}
