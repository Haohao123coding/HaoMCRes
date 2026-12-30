use cubiomes_rs::{
    biomenoise::{SAMPLE_NO_DEPTH, sample_biome_noise},
    biomes::{dim, mc},
    generator::{Generator, alloc_cache, apply_seed, gen_biomes, setup_generator},
    range::Range,
    util::{biome2str, str2mc},
};
use serde::Serialize;
use std::collections::HashMap;

// Keep tile payloads constant as the number of blocks per sample increases.
const SIDE: i32 = 64;
const QUART: i32 = 4;

#[derive(Serialize)]
pub struct Prediction {
    palette: Vec<String>,
    tiles: Vec<Vec<u8>>,
}

fn world_seed(input: &str) -> Result<i64, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("请输入种子".into());
    }
    // Minecraft falls back to Java String.hashCode on UTF-16 code units.
    Ok(input.parse().unwrap_or_else(|_| {
        i64::from(input.encode_utf16().fold(0i32, |hash, unit| {
            hash.wrapping_mul(31).wrapping_add(i32::from(unit))
        }))
    }))
}

fn surface_biomes(generator: &Generator, range: Range, cache: &mut [i32]) {
    // A surface biome has climate depth zero. Keep the horizontal climate
    // noise, including its local shift, and sample the center of each cell.
    let stride = range.scale / QUART;
    let center = |p: i32| i64::from(p * stride + stride / 2);
    let mut leaf = 0;
    for z in 0..SIDE {
        for x in 0..SIDE {
            cache[(z * SIDE + x) as usize] = sample_biome_noise(
                &generator.bn,
                None,
                center(range.x + x),
                0,
                center(range.z + z),
                Some(&mut leaf),
                SAMPLE_NO_DEPTH,
            );
        }
    }
}

pub fn predict(
    seed: &str,
    version: &str,
    dimension: &str,
    y: Option<i32>,
    scale: i32,
    tiles: &[[i32; 2]],
) -> Result<Prediction, String> {
    let seed = world_seed(seed)?;
    let version = str2mc(version);
    if version < mc::MC_1_0 {
        return Err("不支持该游戏版本".into());
    }
    let dimension = match dimension {
        "minecraft:overworld" => dim::OVERWORLD,
        "minecraft:the_nether" => dim::NETHER,
        "minecraft:the_end" => dim::END,
        _ => return Err("仅支持原版维度".into()),
    };
    if !matches!(scale, 4 | 16 | 64 | 256) {
        return Err("不支持该预测比例".into());
    }
    let max_tile = 30_000_000 / (SIDE * scale);
    if y.is_some_and(|y| !(-2048..=2047).contains(&y))
        || tiles.len() > 4
        || tiles
            .iter()
            .flatten()
            .any(|p| !(-max_tile - 1..=max_tile).contains(p))
    {
        return Err("超出预测范围".into());
    }

    let mut generator = Generator::default();
    setup_generator(&mut generator, version, 0);
    apply_seed(&mut generator, dimension, seed as u64);
    let surface = y.is_none() && dimension == dim::OVERWORLD && version >= mc::MC_1_18;
    let mut range = Range::new(scale, 0, 0, SIDE, SIDE);
    range.y = y.unwrap_or(64).div_euclid(QUART);
    range.sy = 1;
    let mut cache = alloc_cache(&generator, range);
    let mut palette = Vec::new();
    let mut indices = HashMap::new();
    let mut result = Vec::with_capacity(tiles.len());
    for &[x, z] in tiles {
        range.x = x * SIDE;
        range.z = z * SIDE;
        if surface {
            surface_biomes(&generator, range, &mut cache);
        } else if gen_biomes(&generator, &mut cache, range) != 0 {
            return Err("无法生成生物群系".into());
        }
        let mut pixels = Vec::with_capacity((SIDE * SIDE) as usize);
        for &id in &cache[..(SIDE * SIDE) as usize] {
            let index = match indices.entry(id) {
                std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let name = biome2str(version, id).ok_or("未知生物群系")?;
                    let index = u8::try_from(palette.len()).map_err(|_| "生物群系过多")?;
                    palette.push(format!("minecraft:{name}"));
                    *entry.insert(index)
                }
            };
            pixels.push(index);
        }
        result.push(pixels);
    }
    Ok(Prediction {
        palette,
        tiles: result,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_and_text_seeds() {
        assert_eq!(world_seed(" 0 ").unwrap(), 0);
        assert_eq!(world_seed("-9223372036854775808").unwrap(), i64::MIN);
        assert_eq!(world_seed("9223372036854775807").unwrap(), i64::MAX);
        assert_eq!(world_seed("abc").unwrap(), 96354);
        assert_eq!(world_seed("😀").unwrap(), 1772899);
        assert!(world_seed("  ").is_err());
    }

    #[test]
    fn matches_reference_quart_samples() {
        // Cubiomes reference vectors, Java 1.21.11, quart (-448,16,-308).
        for (dimension, expected) in [
            ("overworld", "bamboo_jungle"),
            ("the_nether", "nether_wastes"),
            ("the_end", "small_end_islands"),
        ] {
            let map = predict(
                "12345",
                "1.21.11",
                &format!("minecraft:{dimension}"),
                Some(67),
                4,
                &[[0, 0], [-7, -5]],
            )
            .unwrap();
            assert_eq!(map.tiles[1].len(), 4096);
            assert_eq!(
                map.palette[map.tiles[1][12 * 64] as usize],
                format!("minecraft:{expected}")
            );
        }
    }

    #[test]
    fn negative_heights_share_the_same_quart_layer() {
        let sample = |y| {
            let map = predict(
                "12345",
                "1.21.11",
                "minecraft:overworld",
                Some(y),
                4,
                &[[-1, 0]],
            )
            .unwrap();
            // The column at block (-236, 0) crosses a biome boundary at Y=0.
            map.palette[map.tiles[0][5] as usize].clone()
        };
        assert_eq!(sample(-4), "minecraft:lush_caves");
        assert_eq!(sample(-1), "minecraft:lush_caves");
        assert_eq!(sample(0), "minecraft:ocean");
    }

    #[test]
    fn surface_omits_caves_and_scales_around_the_sample_center() {
        let sample = |scale, x| {
            let map = predict(
                "12345",
                "1.21.11",
                "minecraft:overworld",
                None,
                scale,
                &[[x, 0]],
            )
            .unwrap();
            map.tiles[0]
                .iter()
                .map(|&id| map.palette[id as usize].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(sample(4, -1)[5], "minecraft:ocean");
        let detail = sample(4, 0);
        for scale in [16, 64, 256] {
            let center = (scale / 8) as usize;
            assert_eq!(sample(scale, 0)[0], detail[center * 64 + center]);
        }
    }

    #[test]
    fn rejects_unsupported_requests() {
        assert!(predict("0", "unknown", "minecraft:overworld", None, 4, &[[0, 0]]).is_err());
        assert!(predict("0", "1.20", "mod:custom", Some(64), 4, &[[0, 0]]).is_err());
        assert!(predict("0", "1.20", "minecraft:overworld", None, 0, &[[0, 0]]).is_err());
        assert!(
            predict(
                "0",
                "1.20",
                "minecraft:overworld",
                Some(64),
                4,
                &[[i32::MIN, 0]]
            )
            .is_err()
        );
    }
}
