use super::{
    BlockState, Direction, ElementRotation, FULL_TEXTURE, Model, ModelApplication, Texture,
    TextureArchive, Tint, multiply_rgb,
};
use std::{collections::BTreeMap, path::Path, sync::Arc};

mod block_entities;

const TILE_SIZE: usize = 16;
pub(crate) const TILE_PIXELS: usize = TILE_SIZE * TILE_SIZE;
pub(crate) type TextureTile = [u32; TILE_PIXELS];

pub(crate) struct SchematicTextures(TextureArchive);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FluidKind {
    Water,
    Lava,
}

impl FluidKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Water => "water",
            Self::Lava => "lava",
        }
    }
}

pub(crate) enum BlockTextures {
    Cube(Box<[Option<TextureTile>; 6]>),
    Model(Vec<ModelQuad>),
}

pub(crate) struct ModelQuad {
    pub origin: [f32; 3],
    pub u: [f32; 3],
    pub v: [f32; 3],
    // A negative value reverses the winding while preserving UV orientation.
    pub light: f32,
    pub cull_side: Option<usize>,
    pub tile: Option<TextureTile>,
}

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

    pub(crate) fn entity_tile(
        &mut self,
        path: &str,
        [x, y, width, height]: [f64; 4],
    ) -> Option<TextureTile> {
        let texture = self.0.texture(path)?;
        let tile = std::array::from_fn(|i| {
            let [u, v] = tile_uv(i);
            sample(texture, [x + width * u, y + height * v], 0xffffff, 1.)
        });
        tile.iter().any(|pixel| pixel & 255 != 0).then_some(tile)
    }

    pub(crate) fn fluid_tile(&mut self, kind: FluidKind, variant: &str) -> Option<TextureTile> {
        let archive = &mut self.0;
        let (tint, alpha) = match kind {
            FluidKind::Water => (
                archive.biome_tint("minecraft:plains", Tint::Water, 0, 0),
                0.82,
            ),
            FluidKind::Lava => (0xffffff, 1.0),
        };
        let id = format!("minecraft:block/{}_{variant}", kind.name());
        archive.texture(&id).map(|texture| {
            std::array::from_fn(|index| sample(texture, tile_uv(index), tint, alpha))
        })
    }

    pub(crate) fn block(&mut self, block: &BlockState) -> BlockTextures {
        let archive = &mut self.0;
        let models = block_models(archive, block);
        let quads = if models.iter().any(|model| {
            model
                .model
                .elements
                .iter()
                .any(|element| !element.is_full_cube())
        }) {
            model_quads(archive, block, &models)
        } else {
            Vec::new()
        };
        if quads.iter().any(|quad| quad.tile.is_some()) {
            return BlockTextures::Model(quads);
        }
        if let Some(model) = block_entities::model(archive, block) {
            return BlockTextures::Model(model_quads(archive, block, &[model]));
        }
        if !quads.is_empty() {
            return BlockTextures::Model(quads);
        }
        BlockTextures::Cube(Box::new(self.cube_faces(block, models)))
    }

    fn cube_faces(
        &mut self,
        block: &BlockState,
        models: Vec<RotatedModel>,
    ) -> [Option<TextureTile>; 6] {
        let archive = &mut self.0;
        let mut faces = [None; 6];
        for RotatedModel {
            model,
            x: turns_x,
            y: turns_y,
            uvlock,
        } in models
        {
            for element in model.elements.iter() {
                if !element.is_full_cube() {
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
                    let side = side_index(rotate(direction_vector(direction), turns_x, turns_y));
                    let axis = side / 2;
                    let positive = side % 2 != 0;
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
                        *pixel = over(
                            sample_face(
                                texture,
                                uv,
                                [left, top, right, bottom],
                                face.rotation,
                                tint,
                            ),
                            *pixel,
                        );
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
                if element.is_rotated() {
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
                    let side = side_index(rotate(direction_vector(direction), turns_x, turns_y));
                    let axis = side / 2;
                    let positive = side % 2 != 0;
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
                                *pixel = over(
                                    sample_face(
                                        texture,
                                        uv,
                                        [left, top, right, bottom],
                                        face.rotation,
                                        tint,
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

fn model_quads(
    archive: &mut TextureArchive,
    block: &BlockState,
    models: &[RotatedModel],
) -> Vec<ModelQuad> {
    let mut quads = Vec::new();
    for application in models {
        let RotatedModel {
            model,
            x,
            y,
            uvlock,
        } = application;
        let rotate_block = |point| rotate(point, *x, *y);
        for element in model.elements.iter() {
            if element
                .from
                .iter()
                .chain(&element.to)
                .any(|value| !(-16.0..=32.0).contains(value))
            {
                continue;
            }
            let from = element.from.map(|v| v / 16.0 - 0.5);
            let to = element.to.map(|v| v / 16.0 - 0.5);
            let rotate_element = element.rotation.as_ref().map(element_transform);
            let transform = |point| {
                rotate_block(
                    rotate_element
                        .as_ref()
                        .map_or(point, |rotate| rotate(point)),
                )
            };
            for (&direction, face) in &element.faces {
                let normal = direction_vector(direction);
                let side = side_index(normal);
                let axis = side / 2;
                let positive = side % 2 != 0;
                let u = (axis + 1) % 3;
                let v = (axis + 2) % 3;
                if to[u] <= from[u] || to[v] <= from[v] {
                    continue;
                }
                let mut origin = from;
                origin[axis] = if positive { to[axis] } else { from[axis] };
                let mut along_u = origin;
                along_u[u] = to[u];
                let mut along_v = origin;
                along_v[v] = to[v];
                let corners = [origin, along_u, along_v];
                let points = corners.map(transform);
                if points
                    .iter()
                    .flatten()
                    .any(|value| !(f32::MIN as f64..=f32::MAX as f64).contains(value))
                {
                    continue;
                }

                let original_uv = element.default_uv(direction);
                let uv = face.uv.unwrap_or(original_uv);
                let tile = model.texture(&face.texture).and_then(|id| {
                    // Preview redstone wire at signal strength zero, regardless of its saved power.
                    let tint = match (block.name(), face.tint_index) {
                        ("minecraft:redstone_wire" | "redstone_wire", Some(0)) => 0x4c0000,
                        _ => Tint::for_face(block.name(), face.tint_index)
                            .map_or(0xffffff, |tint| {
                                archive.biome_tint("minecraft:plains", tint, 0, 0)
                            }),
                    };
                    let texture = archive.texture(id)?;
                    let (corners, direction, [left, top, right, bottom]) = if *uvlock {
                        let direction = SIDES[side_index(rotate_block(normal))];
                        let [a, b] = face_uv(rotate_block(from), direction);
                        let [c, d] = face_uv(rotate_block(to), direction);
                        (
                            corners.map(rotate_block),
                            direction,
                            [a.min(c), b.min(d), a.max(c), b.max(d)],
                        )
                    } else {
                        (corners, direction, original_uv.map(|v| v / 16.0))
                    };
                    let [start, end_u, end_v] = corners.map(|point| {
                        let [s, t] = face_uv(point, direction);
                        [(s - left) / (right - left), (t - top) / (bottom - top)]
                    });
                    Some(std::array::from_fn(|index| {
                        let [s, t] = tile_uv(index);
                        let coordinates = std::array::from_fn(|i| {
                            start[i] + s * (end_u[i] - start[i]) + t * (end_v[i] - start[i])
                        });
                        sample_face(texture, coordinates, uv, face.rotation, tint)
                    }))
                });
                let [origin, end_u, end_v] = points;
                let light = if element.shade == Some(false) {
                    1.0
                } else if let Some(direction) = element.shade_direction_override {
                    face_light(rotate_block(direction_vector(direction)))
                } else {
                    let normal = element
                        .rotation
                        .as_ref()
                        .map_or(normal, |rotation| rotation.rotate_vector(normal));
                    face_light(rotate_block(normal))
                };
                quads.push(ModelQuad {
                    origin: origin.map(|v| (v + 0.5) as f32),
                    u: std::array::from_fn(|axis| (end_u[axis] - origin[axis]) as f32),
                    v: std::array::from_fn(|axis| (end_v[axis] - origin[axis]) as f32),
                    light: if positive { light } else { -light },
                    cull_side: face
                        .cullface
                        .map(|direction| side_index(rotate_block(direction_vector(direction)))),
                    tile,
                });
            }
        }
    }
    quads
}

fn element_transform(rotation: &ElementRotation) -> impl Fn([f64; 3]) -> [f64; 3] {
    let origin = rotation.origin.unwrap_or([8.0; 3]).map(|v| v / 16.0 - 0.5);
    let basis: [[f64; 3]; 3] = std::array::from_fn(|axis| {
        let mut direction = [0.0; 3];
        direction[axis] = 1.0;
        let direction = rotation.rotate_vector(direction);
        if rotation.rescale {
            let scale = direction.into_iter().map(f64::abs).fold(0.0, f64::max);
            return direction.map(|component| component / scale);
        }
        direction
    });
    move |point| {
        let offset: [f64; 3] = std::array::from_fn(|axis| point[axis] - origin[axis]);
        std::array::from_fn(|axis| {
            origin[axis]
                + offset[0] * basis[0][axis]
                + offset[1] * basis[1][axis]
                + offset[2] * basis[2][axis]
        })
    }
}

fn face_light([x, y, z]: [f64; 3]) -> f32 {
    let vertical = if y >= 0.0 { 1.0 } else { 0.5 };
    ((x * x * 0.6 + y * y * vertical + z * z * 0.8) / (x * x + y * y + z * z)) as f32
}

fn side_index(normal: [f64; 3]) -> usize {
    let axis = normal
        .iter()
        .position(|&coordinate| coordinate != 0.0)
        .unwrap_or(0);
    2 * axis + usize::from(normal[axis] > 0.0)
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

fn sample_face(
    texture: &Texture,
    uv: [f64; 2],
    [left, top, right, bottom]: [f64; 4],
    rotation: i32,
    tint: u32,
) -> u32 {
    let [u, v] = rotate_uv(uv, (rotation / 90).rem_euclid(4) as usize);
    sample(
        texture,
        [
            (left + u * (right - left)) / 16.0,
            (top + v * (bottom - top)) / 16.0,
        ],
        tint,
        1.0,
    )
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
