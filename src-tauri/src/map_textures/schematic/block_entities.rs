use super::{
    Arc, BTreeMap, BlockState, Direction, ElementRotation, Model, RotatedModel, SIDES,
    TextureArchive,
};
use crate::map_textures::{Element, Face, RotationAngles};
use Direction::{Down, East, North, South, Up, West};

pub(super) fn model(archive: &mut TextureArchive, block: &BlockState) -> Option<RotatedModel> {
    let (namespace, name) = crate::map_textures::resource_id(block.name());
    if namespace != "minecraft" {
        return None;
    }
    let facing = block.property("facing");
    let y = match facing {
        Some("west") => 1,
        Some("north") | None => 2,
        Some("east") => 3,
        _ => 0,
    };
    match name.strip_prefix("waxed_").unwrap_or(name) {
        "chest" => chest(archive, block, "normal", y),
        "trapped_chest" => chest(archive, block, "trapped", y),
        "ender_chest" => chest(archive, block, "ender", y),
        "copper_chest" => chest(archive, block, "copper", y),
        "exposed_copper_chest" => chest(archive, block, "copper_exposed", y),
        "weathered_copper_chest" => chest(archive, block, "copper_weathered", y),
        "oxidized_copper_chest" => chest(archive, block, "copper_oxidized", y),
        "shulker_box" => shulker(archive, "shulker", facing),
        _ => {
            if let Some(color) = name.strip_suffix("_shulker_box") {
                shulker(archive, &format!("shulker_{color}"), facing)
            } else {
                sign(archive, block, name, y)
            }
        }
    }
}

fn model_from(elements: Vec<Element>, x: usize, y: usize) -> RotatedModel {
    RotatedModel {
        model: Arc::new(Model {
            elements: elements.into(),
            ..Model::default()
        }),
        x,
        y,
        uvlock: false,
    }
}

fn chest(
    archive: &mut TextureArchive,
    block: &BlockState,
    material: &str,
    y: usize,
) -> Option<RotatedModel> {
    let (x, width, lock_x, lock_width, seam, suffix) = match (material, block.property("type")) {
        ("ender", _) => (1.0, 14.0, 7.0, 2.0, None, ""),
        (_, Some("left")) => (0.0, 15.0, 0.0, 1.0, Some(West), "_left"),
        (_, Some("right")) => (1.0, 15.0, 15.0, 1.0, Some(East), "_right"),
        _ => (1.0, 14.0, 7.0, 2.0, None, ""),
    };
    let texture = format!("minecraft:entity/chest/{material}{suffix}");
    archive.texture(&texture)?;
    let mut base = atlas_box(
        &texture,
        [x, 0.0, 1.0],
        [width, 10.0, 14.0],
        [0.0, 19.0],
        true,
    );
    let mut lid = atlas_box(
        &texture,
        [x, 9.0, 1.0],
        [width, 5.0, 14.0],
        [0.0, 0.0],
        true,
    );
    // In the closed pose the lid covers the top row of the base.
    base.to[1] = 9.0;
    base.faces.remove(&Up);
    for face in base
        .faces
        .iter_mut()
        .filter_map(|(direction, face)| (*direction != Down).then_some(face))
    {
        let uv = face.uv.as_mut().unwrap();
        uv[1] -= 0.25;
    }
    lid.faces.remove(&Down);
    let mut lock = atlas_box(
        &texture,
        [lock_x, 7.0, 15.0],
        [lock_width, 4.0, 1.0],
        [0.0, 0.0],
        true,
    );
    lock.faces.remove(&North);
    let mut elements = vec![base, lid, lock];
    if let Some(seam) = seam {
        for element in &mut elements {
            element.faces.remove(&seam);
        }
    }
    Some(model_from(elements, 0, y))
}

fn shulker(
    archive: &mut TextureArchive,
    material: &str,
    facing: Option<&str>,
) -> Option<RotatedModel> {
    let texture = format!("minecraft:entity/shulker/{material}");
    archive.texture(&texture)?;
    let mut base = atlas_box(&texture, [0.0; 3], [16.0, 8.0, 16.0], [0.0, 28.0], false);
    // The lid has cutouts that reveal the base. Inset the base to avoid coplanar faces.
    for axis in [0, 2] {
        base.from[axis] += 0.01;
        base.to[axis] -= 0.01;
    }
    let mut lid = atlas_box(
        &texture,
        [0.0, 4.0, 0.0],
        [16.0, 12.0, 16.0],
        [0.0, 0.0],
        false,
    );
    lid.faces.remove(&Down);
    let (x, y) = match facing {
        Some("down") => (2, 0),
        Some("north") => (1, 0),
        Some("east") => (1, 1),
        Some("south") => (1, 2),
        Some("west") => (1, 3),
        _ => (0, 0),
    };
    Some(model_from(vec![base, lid], x, y))
}

fn sign(
    archive: &mut TextureArchive,
    block: &BlockState,
    name: &str,
    facing_turns: usize,
) -> Option<RotatedModel> {
    let (wood, hanging, wall) = [
        ("_wall_hanging_sign", true, true),
        ("_hanging_sign", true, false),
        ("_wall_sign", false, true),
        ("_sign", false, false),
    ]
    .into_iter()
    .find_map(|(suffix, hanging, wall)| Some((name.strip_suffix(suffix)?, hanging, wall)))?;
    let planks = format!("minecraft:block/{wood}_planks");
    archive.texture(&planks)?;
    let mut elements = if hanging {
        vec![element(&planks, [1.0, 0.0, 7.0], [15.0, 10.0, 9.0])]
    } else if wall {
        vec![element(
            &planks,
            [0.0, 4.3333, 0.3333],
            [16.0, 12.3333, 1.6667],
        )]
    } else {
        vec![
            element(&planks, [0.0, 9.3333, 7.3333], [16.0, 17.3333, 8.6667]),
            element(&planks, [7.3333, 0.0, 7.3333], [8.6667, 9.3333, 8.6667]),
        ]
    };
    if hanging {
        if wall {
            elements.push(element(&planks, [0.0, 14.0, 6.0], [16.0, 16.0, 10.0]));
        }
        let chain = if archive.texture("minecraft:block/iron_chain").is_some() {
            "minecraft:block/iron_chain"
        } else if archive.texture("minecraft:block/chain").is_some() {
            "minecraft:block/chain"
        } else {
            &planks
        };
        let end = if wall { 14.0 } else { 16.0 };
        for x in [3.0, 13.0] {
            elements.push(element(chain, [x - 0.5, 10.0, 7.5], [x + 0.5, end, 8.5]));
        }
    }
    if wall {
        return Some(model_from(elements, 0, facing_turns));
    }
    let rotation = block
        .property("rotation")
        .and_then(|value| value.parse::<u8>().ok())
        .unwrap_or(0)
        % 16;
    if rotation != 0 {
        for element in &mut elements {
            element.rotation = Some(ElementRotation {
                origin: Some([8.0; 3]),
                rescale: false,
                rotation: RotationAngles::Euler {
                    x: 0.0,
                    y: -22.5 * f64::from(rotation),
                    z: 0.0,
                },
            });
        }
    }
    Some(model_from(elements, 0, 0))
}

fn element(texture: &str, from: [f64; 3], to: [f64; 3]) -> Element {
    Element {
        from,
        to,
        rotation: None,
        shade: None,
        shade_direction_override: None,
        faces: BTreeMap::from_iter(SIDES.map(|direction| {
            (
                direction,
                Face {
                    texture: texture.into(),
                    uv: None,
                    cullface: None,
                    rotation: 0,
                    tint_index: None,
                },
            )
        })),
    }
}

fn atlas_box(
    texture: &str,
    from: [f64; 3],
    size: [f64; 3],
    [u, v]: [f64; 2],
    chest: bool,
) -> Element {
    let mut element = element(
        texture,
        from,
        std::array::from_fn(|axis| from[axis] + size[axis]),
    );
    let [width, height, depth] = size;
    let a = u + depth;
    let b = a + width;
    let c = b + depth;
    let row = v + depth;
    let end = row + height;
    // Entity cuboids use a 64×64 atlas. Block-model UVs use a 16×16 coordinate space.
    for (direction, [left, top, right, bottom]) in [
        (West, [u, row, a, end]),
        (North, [a, row, b, end]),
        (East, [b, row, c, end]),
        (South, [c, row, c + width, end]),
        (
            Up,
            [
                if chest { b } else { a },
                v,
                if chest { b + width } else { b },
                row,
            ],
        ),
        (
            Down,
            [
                if chest { a } else { b },
                v,
                if chest { b } else { b + width },
                row,
            ],
        ),
    ] {
        // The chest entity's side UVs run opposite to the block face coordinates.
        let uv = if chest {
            match direction {
                Up => [left, bottom, right, top],
                Down => [left, top, right, bottom],
                _ => [right, bottom, left, top],
            }
        } else {
            [left, top, right, bottom]
        };
        element.faces.get_mut(&direction).unwrap().uv = Some(uv.map(|value| value / 4.0));
    }
    element
}
