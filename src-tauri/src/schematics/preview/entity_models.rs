use super::{MAX_FACES, ModelFace, SchematicPreview, SchematicTextures, TILE_PIXELS, TextureAtlas};
use std::collections::HashMap;

// Local coordinates in sixteenths of a block, facing south at yaw zero.
struct Part {
    from: [i16; 3],
    size: [i16; 3],
    color: u32,
    skin: Option<(&'static str, [i16; 2], i16)>,
}

fn part(from: [i16; 3], size: [i16; 3], color: u32) -> Part {
    Part {
        from,
        size,
        color,
        skin: None,
    }
}

impl Part {
    fn skin(mut self, path: &'static str, uv: [i16; 2], height: i16) -> Self {
        self.skin = Some((path, uv, height));
        self
    }
}

fn model(id: &str) -> Vec<Part> {
    let Some(id) = id.strip_prefix("minecraft:") else {
        return Vec::new();
    };
    match id {
        "minecart"
        | "MinecartRideable"
        | "MinecartChest"
        | "MinecartHopper"
        | "chest_minecart"
        | "hopper_minecart"
        | "furnace_minecart"
        | "tnt_minecart"
        | "command_block_minecart"
        | "spawner_minecart" => {
            let mut parts = vec![
                part([-8, 0, -10], [16, 2, 20], 0x494b4c),
                part([-8, 2, -10], [16, 6, 2], 0xbabab9),
                part([-8, 2, 8], [16, 6, 2], 0xbabab9),
                part([-8, 2, -8], [2, 6, 16], 0x959697),
                part([6, 2, -8], [2, 6, 16], 0x959697),
            ];
            match id {
                "hopper_minecart" | "MinecartHopper" => parts.extend([
                    part([-5, 2, -5], [10, 7, 10], 0x363638),
                    part([-7, 9, -7], [14, 3, 14], 0x535356),
                    part([-6, 12, -6], [12, 1, 12], 0x28282b),
                ]),
                "chest_minecart" | "MinecartChest" => parts.extend([
                    part([-6, 3, -6], [12, 8, 12], 0xaf6c25),
                    part([-6, 11, -6], [12, 4, 12], 0xe19b43),
                    part([-1, 9, 6], [2, 4, 1], 0xd6d6d6),
                ]),
                "tnt_minecart" => parts.push(part([-6, 2, -6], [12, 12, 12], 0xe23d24)),
                "furnace_minecart" | "command_block_minecart" | "spawner_minecart" => {
                    parts.push(part([-6, 2, -6], [12, 12, 12], 0x69696b))
                }
                _ => {}
            }
            parts
        }
        "boat" | "Boat" | "chest_boat" | "bamboo_raft" | "bamboo_chest_raft" => boat(id),
        name if name.ends_with("_boat") => boat(id),
        "armor_stand" | "ArmorStand" => vec![
            part([-6, 0, -6], [12, 1, 12], 0x8d8985),
            part([-4, 1, -1], [2, 11, 2], 0xb9905a),
            part([2, 1, -1], [2, 11, 2], 0xb9905a),
            part([-4, 12, -1], [8, 2, 2], 0x9e7743),
            part([-4, 14, -1], [2, 8, 2], 0xb9905a),
            part([2, 14, -1], [2, 8, 2], 0xb9905a),
            part([-6, 22, -1], [12, 2, 2], 0x9e7743),
            part([-1, 24, -1], [2, 7, 2], 0xc09b61),
        ],
        "item_frame" | "glow_item_frame" | "ItemFrame" | "painting" | "Painting" => {
            let painting = matches!(id, "painting" | "Painting");
            let edge = if id == "glow_item_frame" {
                0xfdd779
            } else {
                0xb78744
            };
            let size = if painting { 16 } else { 12 };
            let half = size / 2;
            vec![
                part([-half, -half, -1], [size, size, 1], edge),
                part(
                    [1 - half, 1 - half, 0],
                    [size - 2, size - 2, 1],
                    if painting { 0x7d967c } else { 0x774832 },
                ),
            ]
        }
        "villager" | "Villager" | "wandering_trader" | "zombie_villager" => {
            let skin = "minecraft:entity/villager/villager";
            let coat = if id == "wandering_trader" {
                0x344f9a
            } else {
                0x7d513e
            };
            vec![
                part([-4, 22, -4], [8, 10, 8], 0xbb8668).skin(skin, [0, 0], 64),
                part([-1, 22, 4], [2, 4, 2], 0x995e46),
                part([-4, 7, -3], [8, 15, 6], coat),
                part([-6, 14, 2], [12, 4, 4], coat),
                part([-4, 0, -2], [4, 7, 4], 0x49302b),
                part([0, 0, -2], [4, 7, 4], 0x49302b),
            ]
        }
        "zombie" | "Zombie" | "husk" | "drowned" | "skeleton" | "Skeleton" | "wither_skeleton"
        | "stray" => {
            let bone = matches!(id, "skeleton" | "Skeleton" | "wither_skeleton" | "stray");
            let (skin, height, width) = if bone {
                ("minecraft:entity/skeleton/skeleton", 32, 2)
            } else {
                ("minecraft:entity/zombie/zombie", 64, 4)
            };
            let head = if bone { 0xd9d8ce } else { 0x6d9852 };
            let shirt = if bone { head } else { 0x319799 };
            let pants = if bone { head } else { 0x494789 };
            vec![
                part([-4, 24, -4], [8, 8, 8], head).skin(skin, [0, 0], height),
                part([-4, 12, -2], [8, 12, 4], shirt).skin(skin, [16, 16], height),
                part([-4 - width, 12, -2], [width, 12, width], head).skin(skin, [40, 16], height),
                part([4, 12, -2], [width, 12, width], head).skin(skin, [40, 16], height),
                part([-width, 0, -2], [width, 12, width], pants).skin(skin, [0, 16], height),
                part([0, 0, -2], [width, 12, width], pants).skin(skin, [0, 16], height),
            ]
        }
        "creeper" | "Creeper" => {
            let skin = "minecraft:entity/creeper/creeper";
            let mut parts = vec![
                part([-4, 18, -4], [8, 8, 8], 0x65ae45).skin(skin, [0, 0], 32),
                part([-4, 6, -2], [8, 12, 4], 0x599c3b).skin(skin, [16, 16], 32),
            ];
            for x in [-4, 0] {
                for z in [-6, 2] {
                    parts.push(part([x, 0, z], [4, 6, 4], 0x478837).skin(skin, [0, 16], 32));
                }
            }
            parts
        }
        "iron_golem" | "VillagerGolem" => vec![
            part([-4, 31, -6], [8, 10, 8], 0xddd7c6),
            part([-1, 31, 2], [2, 4, 3], 0xb9ac93),
            part([-9, 16, -5], [18, 15, 10], 0xd2cbbb),
            part([-13, 5, -2], [4, 25, 5], 0xbfb9a7),
            part([9, 5, -2], [4, 25, 5], 0xbfb9a7),
            part([-7, 0, -3], [6, 16, 6], 0xaaa695),
            part([1, 0, -3], [6, 16, 6], 0xaaa695),
        ],
        "pig" | "Pig" | "cow" | "Cow" | "sheep" | "Sheep" => {
            let color = match id {
                "pig" | "Pig" => 0xef9b9a,
                "cow" | "Cow" => 0x664638,
                _ => 0xebe9df,
            };
            let mut parts = vec![
                part([-5, 6, -8], [10, 8, 16], color),
                part([-4, 9, 6], [8, 8, 8], color),
            ];
            for x in [-5, 1] {
                for z in [-7, 3] {
                    parts.push(part([x, 0, z], [4, 6, 4], color));
                }
            }
            parts
        }
        _ => Vec::new(),
    }
}

fn boat(id: &str) -> Vec<Part> {
    let mut parts = vec![
        part([-9, 0, -14], [18, 2, 28], 0xaf813e),
        part([-9, 2, -14], [18, 6, 2], 0xd3a968),
        part([-9, 2, 12], [18, 6, 2], 0xd3a968),
        part([-9, 2, -12], [2, 6, 24], 0xbf9050),
        part([7, 2, -12], [2, 6, 24], 0xbf9050),
    ];
    if id.contains("chest") {
        parts.push(part([-6, 2, -11], [12, 12, 12], 0xb86c22));
    }
    parts
}

fn build(
    id: &str,
    item: Option<&str>,
    textures: &mut TextureAtlas,
    mut assets: Option<&mut SchematicTextures>,
) -> Vec<ModelFace> {
    let mut faces = Vec::new();
    for part in model(id) {
        let [x, y, z] = part.from;
        let [w, h, d] = part.size;
        // Each face starts at its top-left corner. Reverse the winding
        // because texture rows run downwards.
        let sides = [
            ([x, y + h, z + d], [w, 0, 0], [0, -h, 0], [d, d, w, h], 0.88),
            (
                [x + w, y + h, z],
                [-w, 0, 0],
                [0, -h, 0],
                [2 * d + w, d, w, h],
                0.88,
            ),
            ([x, y + h, z], [0, 0, d], [0, -h, 0], [0, d, d, h], 0.72),
            (
                [x + w, y + h, z + d],
                [0, 0, -d],
                [0, -h, 0],
                [d + w, d, d, h],
                0.72,
            ),
            ([x, y + h, z], [w, 0, 0], [0, 0, d], [d, 0, w, d], 1.0),
            ([x, y, z + d], [w, 0, 0], [0, 0, -d], [d + w, 0, w, d], 0.55),
        ];
        for (origin, u, v, [left, top, width, height], light) in sides {
            let tile = part
                .skin
                .and_then(|(path, [a, b], rows)| {
                    let uv = [
                        f64::from(a + left) / 64.,
                        f64::from(b + top) / f64::from(rows),
                        f64::from(width) / 64.,
                        f64::from(height) / f64::from(rows),
                    ];
                    assets.as_deref_mut()?.entity_tile(path, uv)
                })
                .unwrap_or([(part.color << 8) | 255; TILE_PIXELS]);
            let material = textures.register(tile);
            if material == 0 {
                return Vec::new();
            }
            let units = |p: [i16; 3]| p.map(|n| f32::from(n) / 16.);
            faces.push(ModelFace {
                origin: units(origin),
                u: units(u),
                v: units(v),
                material,
                light: -light,
                bend: None,
                uv: None,
            });
        }
    }
    let framed = matches!(
        id,
        "minecraft:item_frame" | "minecraft:glow_item_frame" | "minecraft:ItemFrame"
    );
    if (framed
        || matches!(
            id,
            "minecraft:item" | "minecraft:Item" | "minecraft:item_display"
        ))
        && let Some((namespace, name)) = item.and_then(|key| key.split_once(':'))
        && let Some(assets) = assets
        && let Some(tile) = ["item", "block"].into_iter().find_map(|folder| {
            assets.entity_tile(&format!("{namespace}:{folder}/{name}"), [0., 0., 1., 1.])
        })
    {
        let material = textures.register(tile);
        if material != 0 {
            let (side, top, z) = if framed {
                (0.59, 0.295, 0.065)
            } else {
                (0.5, 0.55, 0.)
            };
            for light in [-1., 1.] {
                faces.push(ModelFace {
                    origin: [-side / 2., top, z],
                    u: [side, 0., 0.],
                    v: [0., -side, 0.],
                    material,
                    light,
                    bend: None,
                    uv: None,
                });
            }
        }
    }
    faces
}

pub(super) fn emit(preview: &mut SchematicPreview, mut assets: Option<&mut SchematicTextures>) {
    let budget = MAX_FACES
        .saturating_sub(preview.faces.len() + preview.half_faces.len() + preview.model_faces.len());
    let mut cache = HashMap::new();
    for entity in &mut preview.entities {
        if entity
            .position
            .iter()
            .zip(preview.dimensions)
            .any(|(&v, n)| v < -2. || v > n as f64 + 2.)
        {
            continue;
        }
        let template = cache
            .entry((entity.id.as_str(), entity.item.as_deref()))
            .or_insert_with(|| {
                build(
                    &entity.id,
                    entity.item.as_deref(),
                    &mut preview.textures,
                    assets.as_deref_mut(),
                )
            });
        if template.is_empty() || preview.entity_faces.len() + template.len() > budget {
            continue;
        }
        let (sin, cos) = entity.yaw.to_radians().sin_cos();
        let pitch = if matches!(
            entity.id.as_str(),
            "minecraft:item_frame" | "minecraft:glow_item_frame" | "minecraft:painting"
        ) {
            entity.pitch.to_radians()
        } else {
            0.
        };
        let (s, c) = pitch.sin_cos();
        let scale = if entity.baby { 0.5 } else { 1. };
        let rotate = |[x, y, z]: [f32; 3]| {
            let (y, z) = (y * c - z * s, y * s + z * c);
            [x * cos - z * sin, y, x * sin + z * cos].map(|v| v * scale)
        };
        for &face in template.iter() {
            let mut origin = rotate(face.origin);
            for (v, offset) in origin.iter_mut().zip(entity.position) {
                *v += offset as f32;
            }
            if entity.passenger {
                origin[1] += 0.45;
            }
            preview.entity_faces.push(ModelFace {
                origin,
                u: rotate(face.u),
                v: rotate(face.v),
                ..face
            });
        }
        entity.modeled = true;
    }
}
