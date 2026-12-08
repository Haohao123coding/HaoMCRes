use super::{
    BlockState, Direction, FULL_TEXTURE, Model, ModelApplication, Texture, TextureArchive, Tint,
    multiply_rgb,
};
use std::{collections::BTreeMap, path::Path, sync::Arc};

const TILE_SIZE: usize = 16;
pub(crate) const TILE_PIXELS: usize = TILE_SIZE * TILE_SIZE;
pub(crate) type TextureTile = [u32; TILE_PIXELS];

pub(crate) struct SchematicTextures(TextureArchive);

pub(crate) struct HalfBlockTextures {
    pub mask: u8,
    pub tiles: BTreeMap<(usize, usize), TextureTile>,
}

pub(crate) fn half_cell([x, y, z]: [usize; 3]) -> usize {
    x + 2 * y + 4 * z
}

struct RotatedModel {
    model: Arc<Model>,
    x: usize,
    y: usize,
    uvlock: bool,
}

impl SchematicTextures {
    pub(crate) fn open(path: &Path) -> Option<Self> {
        TextureArchive::open(path).map(Self)
    }

    pub(crate) fn block_faces(&mut self, block: &BlockState) -> [Option<TextureTile>; 6] {
        let archive = &mut self.0;
        if matches!(block.name(), "minecraft:water" | "minecraft:bubble_column") {
            let tint = archive.biome_tint("minecraft:plains", Tint::Water, 0, 0);
            let tile = archive
                .texture("minecraft:block/water_still")
                .map(|texture| {
                    std::array::from_fn(|index| sample(texture, tile_uv(index), tint, 0.72))
                });
            return [tile; 6];
        }

        let mut faces = [None; 6];
        for RotatedModel {
            model,
            x: turns_x,
            y: turns_y,
            uvlock,
        } in block_models(archive, block)
        {
            for element in model.elements.iter() {
                if element.from != [0.0; 3]
                    || element.to != [16.0; 3]
                    || element
                        .rotation
                        .as_ref()
                        .is_some_and(|rotation| rotation.angle != 0.0)
                {
                    continue;
                }
                for (&direction, face) in &element.faces {
                    let Some(texture_id) = model.texture(&face.texture) else {
                        continue;
                    };
                    let tint = Tint::for_face(block.name(), face.tint_index)
                        .map_or(0xffffff, |tint| {
                            archive.biome_tint("minecraft:plains", tint, 0, 0)
                        });
                    let Some(texture) = archive.texture(texture_id) else {
                        continue;
                    };
                    let [x, y, z] = rotate(direction_vector(direction), turns_x, turns_y);
                    let axis = if x != 0.0 {
                        0
                    } else if y != 0.0 {
                        1
                    } else {
                        2
                    };
                    let positive = [x, y, z][axis] > 0.0;
                    let side = 2 * axis + usize::from(positive);
                    let world_direction = SIDES[side];
                    let [left, top, right, bottom] = face.uv.unwrap_or(FULL_TEXTURE);
                    if ![left, top, right, bottom].into_iter().all(f64::is_finite) {
                        continue;
                    }

                    let tile = faces[side].get_or_insert([0; TILE_PIXELS]);
                    for (index, pixel) in tile.iter_mut().enumerate() {
                        let [u, v] = tile_uv(index);
                        let mut point = [0.0; 3];
                        point[axis] = if positive { 0.5 } else { -0.5 };
                        point[(axis + 1) % 3] = u - 0.5;
                        point[(axis + 2) % 3] = v - 0.5;
                        let uv = if uvlock {
                            face_uv(point, world_direction)
                        } else {
                            face_uv(unrotate(point, turns_x, turns_y), direction)
                        };
                        let [u, v] = rotate_uv(uv, (face.rotation / 90).rem_euclid(4) as usize);
                        let uv = [
                            (left + u * (right - left)) / 16.0,
                            (top + v * (bottom - top)) / 16.0,
                        ];
                        *pixel = over(sample(texture, uv, tint, 1.0), *pixel);
                    }
                }
            }
        }
        faces
    }

    pub(crate) fn half_block(&mut self, block: &BlockState) -> Option<HalfBlockTextures> {
        let archive = &mut self.0;
        let mut result = HalfBlockTextures {
            mask: 0,
            tiles: BTreeMap::new(),
        };
        for RotatedModel {
            model,
            x: turns_x,
            y: turns_y,
            uvlock,
        } in block_models(archive, block)
        {
            for element in model.elements.iter() {
                if element
                    .rotation
                    .as_ref()
                    .is_some_and(|rotation| rotation.angle != 0.0)
                {
                    return None;
                }
                let from = rotate(element.from.map(|v| v / 16.0 - 0.5), turns_x, turns_y);
                let to = rotate(element.to.map(|v| v / 16.0 - 0.5), turns_x, turns_y);
                if from
                    .into_iter()
                    .chain(to)
                    .any(|value| ![-0.5, 0.0, 0.5].contains(&value))
                {
                    return None;
                }
                let min: [usize; 3] =
                    std::array::from_fn(|axis| (from[axis].min(to[axis]) * 2.0 + 1.0) as usize);
                let max: [usize; 3] =
                    std::array::from_fn(|axis| (from[axis].max(to[axis]) * 2.0 + 1.0) as usize);
                if (0..3).any(|axis| min[axis] == max[axis]) {
                    return None;
                }
                for x in min[0]..max[0] {
                    for y in min[1]..max[1] {
                        for z in min[2]..max[2] {
                            result.mask |= 1 << half_cell([x, y, z]);
                        }
                    }
                }
                for (&direction, face) in &element.faces {
                    let Some(id) = model.texture(&face.texture) else {
                        continue;
                    };
                    let tint = Tint::for_face(block.name(), face.tint_index)
                        .map_or(0xffffff, |tint| {
                            archive.biome_tint("minecraft:plains", tint, 0, 0)
                        });
                    let Some(texture) = archive.texture(id) else {
                        continue;
                    };
                    let normal = rotate(direction_vector(direction), turns_x, turns_y);
                    let axis = normal.iter().position(|&component| component != 0.0)?;
                    let positive = normal[axis] > 0.0;
                    let side = axis * 2 + usize::from(positive);
                    let u_axis = (axis + 1) % 3;
                    let v_axis = (axis + 2) % 3;
                    let plane = if positive { max[axis] } else { min[axis] };
                    let original = element.default_uv(direction);
                    let [left, top, right, bottom] = face.uv.unwrap_or(original);
                    if ![left, top, right, bottom].into_iter().all(f64::is_finite) {
                        continue;
                    }
                    let default_uv = if uvlock {
                        let [a, b] = face_uv(from, SIDES[side]);
                        let [c, d] = face_uv(to, SIDES[side]);
                        [a.min(c), b.min(d), a.max(c), b.max(d)].map(|value| value * 16.0)
                    } else {
                        original
                    };
                    for u in min[u_axis]..max[u_axis] {
                        for v in min[v_axis]..max[v_axis] {
                            let mut cell = [0; 3];
                            cell[axis] = plane - usize::from(positive);
                            cell[u_axis] = u;
                            cell[v_axis] = v;
                            let tile = result
                                .tiles
                                .entry((half_cell(cell), side))
                                .or_insert([0; TILE_PIXELS]);
                            for (index, pixel) in tile.iter_mut().enumerate() {
                                let [s, t] = tile_uv(index);
                                let mut point = [0.0; 3];
                                point[axis] = plane as f64 * 0.5 - 0.5;
                                point[u_axis] = (u as f64 + s) * 0.5 - 0.5;
                                point[v_axis] = (v as f64 + t) * 0.5 - 0.5;
                                let [s, t] = if uvlock {
                                    face_uv(point, SIDES[side])
                                } else {
                                    face_uv(unrotate(point, turns_x, turns_y), direction)
                                };
                                let [a, b, c, d] = default_uv;
                                let uv = [(s * 16.0 - a) / (c - a), (t * 16.0 - b) / (d - b)];
                                let [s, t] =
                                    rotate_uv(uv, (face.rotation / 90).rem_euclid(4) as usize);
                                *pixel = over(
                                    sample(
                                        texture,
                                        [
                                            (left + s * (right - left)) / 16.0,
                                            (top + t * (bottom - top)) / 16.0,
                                        ],
                                        tint,
                                        1.0,
                                    ),
                                    *pixel,
                                );
                            }
                        }
                    }
                }
            }
        }
        (result.mask != 0).then_some(result)
    }
}

fn block_models(archive: &mut TextureArchive, block: &BlockState) -> Vec<RotatedModel> {
    let definition = archive.state_definition(block.name());
    let mut applications = definition
        .as_deref()
        .map_or_else(Vec::new, |states| states.models(block));
    let (namespace, path) = super::resource_id(block.name());
    let fallback = ModelApplication {
        model: format!("{namespace}:block/{path}"),
        x: 0,
        y: 0,
        uvlock: false,
    };
    if applications.is_empty() {
        applications.push(&fallback);
    }
    applications
        .into_iter()
        .filter_map(|app| {
            if app.x % 90 != 0 || app.y % 90 != 0 {
                return None;
            }
            Some(RotatedModel {
                model: archive.model(&app.model, 0)?,
                x: (app.x / 90).rem_euclid(4) as usize,
                y: (app.y / 90).rem_euclid(4) as usize,
                uvlock: app.uvlock,
            })
        })
        .collect()
}

const SIDES: [Direction; 6] = [
    Direction::West,
    Direction::East,
    Direction::Down,
    Direction::Up,
    Direction::North,
    Direction::South,
];

fn direction_vector(direction: Direction) -> [f64; 3] {
    match direction {
        Direction::West => [-1.0, 0.0, 0.0],
        Direction::East => [1.0, 0.0, 0.0],
        Direction::Down => [0.0, -1.0, 0.0],
        Direction::Up => [0.0, 1.0, 0.0],
        Direction::North => [0.0, 0.0, -1.0],
        Direction::South => [0.0, 0.0, 1.0],
    }
}

fn rotate(mut point: [f64; 3], x_turns: usize, y_turns: usize) -> [f64; 3] {
    for _ in 0..x_turns {
        let [x, y, z] = point;
        point = [x, z, -y];
    }
    for _ in 0..y_turns {
        let [x, y, z] = point;
        point = [-z, y, x];
    }
    point
}

fn unrotate(point: [f64; 3], x_turns: usize, y_turns: usize) -> [f64; 3] {
    rotate(rotate(point, 0, (4 - y_turns) % 4), (4 - x_turns) % 4, 0)
}

fn face_uv(point: [f64; 3], direction: Direction) -> [f64; 2] {
    let [x, y, z] = point.map(|coordinate| coordinate + 0.5);
    match direction {
        Direction::Up => [x, z],
        Direction::Down => [x, 1.0 - z],
        Direction::North => [1.0 - x, 1.0 - y],
        Direction::South => [x, 1.0 - y],
        Direction::West => [z, 1.0 - y],
        Direction::East => [1.0 - z, 1.0 - y],
    }
}

fn rotate_uv(mut uv: [f64; 2], turns: usize) -> [f64; 2] {
    for _ in 0..turns {
        uv = [uv[1], 1.0 - uv[0]];
    }
    uv
}

fn tile_uv(index: usize) -> [f64; 2] {
    [index % TILE_SIZE, index / TILE_SIZE].map(|pixel| (pixel as f64 + 0.5) / TILE_SIZE as f64)
}

fn sample(texture: &Texture, [u, v]: [f64; 2], tint: u32, alpha: f64) -> u32 {
    let x = ((u * texture.width as f64) as usize).min(texture.width - 1);
    let y = ((v * texture.height as f64) as usize).min(texture.height - 1);
    let [r, g, b, a] = texture.pixels[y * texture.width + x];
    (multiply_rgb(u32::from_be_bytes([0, r, g, b]), tint) << 8)
        | u32::from((f64::from(a) * alpha).round() as u8)
}

fn over(front: u32, back: u32) -> u32 {
    let [r, g, b, alpha] = front.to_be_bytes();
    if alpha == 255 || back & 255 == 0 {
        return front;
    }
    if alpha == 0 {
        return back;
    }
    let [br, bg, bb, ba] = back.to_be_bytes();
    let front_weight = u32::from(alpha) * 255;
    let back_weight = u32::from(ba) * (255 - u32::from(alpha));
    let total = front_weight + back_weight;
    let channel = |front, back| {
        ((u32::from(front) * front_weight + u32::from(back) * back_weight) / total) as u8
    };
    u32::from_be_bytes([
        channel(r, br),
        channel(g, bg),
        channel(b, bb),
        (total.div_ceil(255)) as u8,
    ])
}
