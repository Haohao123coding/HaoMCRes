use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub enum Tint {
    Grass,
    Foliage,
    DryFoliage,
    Water,
    Fixed(u32),
}

impl Tint {
    pub fn for_face(block: &str, index: Option<i32>) -> Option<Self> {
        if matches!(block, "minecraft:water" | "minecraft:bubble_column") {
            return Some(Self::Water);
        }
        match (block.strip_prefix("minecraft:")?, index?) {
            (
                "grass_block" | "short_grass" | "grass" | "tall_grass" | "fern" | "large_fern"
                | "potted_fern" | "bush" | "sugar_cane",
                0,
            )
            | ("pink_petals" | "wildflowers", 1) => Some(Self::Grass),
            (
                "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves"
                | "mangrove_leaves" | "vine",
                0,
            ) => Some(Self::Foliage),
            ("leaf_litter", 0) => Some(Self::DryFoliage),
            ("water_cauldron", 0) => Some(Self::Water),
            ("spruce_leaves", 0) => Some(Self::Fixed(0x619961)),
            ("birch_leaves", 0) => Some(Self::Fixed(0x80a755)),
            ("lily_pad", 0) => Some(Self::Fixed(0x208030)),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
pub struct BiomeDefinition {
    pub temperature: f32,
    pub downfall: f32,
    #[serde(default)]
    pub effects: Effects,
}

impl Default for BiomeDefinition {
    fn default() -> Self {
        Self {
            temperature: 0.8,
            downfall: 0.4,
            effects: Effects::default(),
        }
    }
}

#[derive(Default, Deserialize)]
pub struct Effects {
    pub grass_color: Option<BiomeColor>,
    pub foliage_color: Option<BiomeColor>,
    pub dry_foliage_color: Option<BiomeColor>,
    pub water_color: Option<BiomeColor>,
    #[serde(default)]
    pub grass_color_modifier: GrassModifier,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum BiomeColor {
    Numeric(u32),
    Hex(String),
}

impl BiomeColor {
    pub fn rgb(&self) -> Option<u32> {
        match self {
            Self::Numeric(value) => Some(*value & 0xffffff),
            Self::Hex(value) => {
                let digits = value.strip_prefix('#')?;
                (digits.len() == 6)
                    .then(|| u32::from_str_radix(digits, 16).ok())
                    .flatten()
            }
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrassModifier {
    DarkForest,
    Swamp,
    #[default]
    #[serde(other)]
    None,
}

impl GrassModifier {
    pub fn apply(self, color: u32, x: i32, z: i32, modern_noise: bool) -> u32 {
        match self {
            Self::DarkForest => ((color & 0xfefefe) + 0x28340a) >> 1,
            Self::Swamp => swamp_grass_color(x, z, modern_noise),
            Self::None => color,
        }
    }
}

pub fn multiply_rgb(base: u32, tint: u32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |color, shift| {
        let channel = ((base >> shift) & 0xff) * ((tint >> shift) & 0xff) / 255;
        color | (channel << shift)
    })
}

const JAVA_MULTIPLIER: u64 = 0x5deece66d;
const JAVA_MASK: u64 = (1 << 48) - 1;

fn random_bits(state: &mut u64, bits: u32) -> u32 {
    *state = (state.wrapping_mul(JAVA_MULTIPLIER).wrapping_add(11)) & JAVA_MASK;
    (*state >> (48 - bits)) as u32
}

fn permutation(state: &mut u64) -> [u8; 256] {
    // The game draws three doubles for offsets even when sampling without offsets.
    for _ in 0..6 {
        random_bits(state, 26);
    }
    let mut values = std::array::from_fn(|i| i as u8);
    for index in 0..256 {
        let span = (256 - index) as u32;
        let offset = if span.is_power_of_two() {
            (u64::from(span) * u64::from(random_bits(state, 31)) >> 31) as u32
        } else {
            loop {
                let bits = random_bits(state, 31);
                let value = bits % span;
                if bits - value + span - 1 <= i32::MAX as u32 {
                    break value;
                }
            }
        };
        values.swap(index, index + offset as usize);
    }
    values
}

static MODERN_SWAMP: LazyLock<[[u8; 256]; 3]> = LazyLock::new(|| {
    let mut state = 3456 ^ JAVA_MULTIPLIER;
    std::array::from_fn(|_| permutation(&mut state))
});
static LEGACY_SWAMP: LazyLock<[u8; 256]> =
    LazyLock::new(|| permutation(&mut (2345 ^ JAVA_MULTIPLIER)));

fn swamp_grass_color(x: i32, z: i32, modern: bool) -> u32 {
    let (x, z) = (f64::from(x) * 0.0225, f64::from(z) * 0.0225);
    let noise = if modern {
        let layers = [(1.0, 1.0 / 7.0), (0.5, 2.0 / 7.0), (0.25, 4.0 / 7.0)];
        MODERN_SWAMP
            .iter()
            .zip(layers)
            .map(|(table, (frequency, amplitude))| {
                simplex(table, x * frequency, z * frequency) as f32 * amplitude
            })
            .sum::<f32>() as f64
    } else {
        simplex(&LEGACY_SWAMP, x, z)
    };
    if noise < -0.1 { 0x4c763c } else { 0x6a7039 }
}

fn simplex(table: &[u8; 256], x: f64, z: f64) -> f64 {
    const SKEW: f64 = 0.3660254037844386;
    const UNSKEW: f64 = 0.21132486540518713;
    const GRADIENTS: [(f64, f64); 12] = [
        (1.0, 1.0),
        (-1.0, 1.0),
        (1.0, -1.0),
        (-1.0, -1.0),
        (1.0, 0.0),
        (-1.0, 0.0),
        (1.0, 0.0),
        (-1.0, 0.0),
        (0.0, 1.0),
        (0.0, -1.0),
        (0.0, 1.0),
        (0.0, -1.0),
    ];
    let skew = (x + z) * SKEW;
    let (i, j) = ((x + skew).floor() as i32, (z + skew).floor() as i32);
    let unskew = f64::from(i + j) * UNSKEW;
    let (x0, z0) = (x - (f64::from(i) - unskew), z - (f64::from(j) - unskew));
    let (di, dj) = if x0 > z0 { (1, 0) } else { (0, 1) };
    let permute = |index: i32| i32::from(table[(index & 255) as usize]);
    let corner = |i, j, x: f64, z: f64| {
        let (gx, gz) = GRADIENTS[(permute(i + permute(j)) % 12) as usize];
        (0.5 - x * x - z * z).max(0.0).powi(4) * (gx * x + gz * z)
    };
    70.0 * (corner(i, j, x0, z0)
        + corner(
            i + di,
            j + dj,
            x0 - f64::from(di) + UNSKEW,
            z0 - f64::from(dj) + UNSKEW,
        )
        + corner(
            i + 1,
            j + 1,
            x0 - 1.0 + 2.0 * UNSKEW,
            z0 - 1.0 + 2.0 * UNSKEW,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swamp_colors_match_the_26_3_client() {
        for ((x, z), color) in [
            ((0, 0), 0x6a7039),
            ((20, 10), 0x6a7039),
            ((100, 40), 0x4c763c),
            ((-33, 81), 0x4c763c),
            ((225, -398), 0x6a7039),
            ((-111, -179), 0x4c763c),
            ((2048, 3200), 0x4c763c),
        ] {
            assert_eq!(swamp_grass_color(x, z, true), color, "{x}, {z}");
        }
    }
}
