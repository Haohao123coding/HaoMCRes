use super::{
    Appearance, BlockGrid, BlockState, FluidKind, FluidUv, MAX_FACES, ModelFace, SchematicPreview,
    SchematicTextures, TILE_PIXELS, merge_faces, too_many_faces,
};
use std::io;

const SOURCE_HEIGHT: f32 = 8.0 / 9.0;
const EPSILON: f32 = 0.0001;
const NEIGHBORS: [[isize; 3]; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];

#[derive(Clone, Copy)]
pub(super) struct FluidState {
    kind: FluidKind,
    level: u8,
}

impl FluidState {
    pub(super) fn from_block(block: &BlockState) -> Option<Self> {
        let kind = match block
            .name()
            .strip_prefix("minecraft:")
            .unwrap_or(block.name())
        {
            "water" | "flowing_water" | "bubble_column" => FluidKind::Water,
            "lava" | "flowing_lava" => FluidKind::Lava,
            _ => return None,
        };
        let level = block
            .property("level")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0)
            .min(15);
        Some(Self { kind, level })
    }

    fn height(self) -> f32 {
        f32::from(8 - if self.level < 8 { self.level } else { 0 }) / 9.0
    }
}

#[derive(Clone, Copy, Default)]
struct Materials {
    still: u32,
    flow: u32,
    glass: Option<u32>,
}

pub(super) fn emit(
    grid: &BlockGrid,
    appearances: &[Appearance],
    mut assets: Option<&mut SchematicTextures>,
    preview: &mut SchematicPreview,
) -> io::Result<()> {
    let mut used = [false; 2];
    for fluid in appearances.iter().filter_map(|appearance| appearance.fluid) {
        used[fluid.kind as usize] = true;
    }
    if !used.into_iter().any(|used| used) {
        return Ok(());
    }

    let materials = [FluidKind::Water, FluidKind::Lava].map(|kind| {
        if !used[kind as usize] {
            return Materials::default();
        }
        let fallback = match kind {
            FluidKind::Water => 0x3f76e5a0,
            FluidKind::Lava => 0xff7419ff,
        };
        let mut tile = |variant| {
            assets
                .as_deref_mut()
                .and_then(|assets| assets.fluid_tile(kind, variant))
        };
        let still = tile("still").unwrap_or([fallback; TILE_PIXELS]);
        let flow = tile("flow").unwrap_or(still);
        Materials {
            still: preview.textures.register(still),
            flow: preview.textures.register(flow),
            glass: if kind == FluidKind::Water {
                tile("overlay").map(|tile| preview.textures.register(tile))
            } else {
                None
            },
        }
    });

    let [width, _, length] = grid.size;
    let mut tops = vec![0; width * length];
    let mut bottoms = vec![0; width * length];
    let mut merged = Vec::new();
    for (y, layer) in grid.cells.chunks_exact(width * length).enumerate() {
        for (index, &id) in layer.iter().enumerate() {
            let Some(fluid) = appearances[id as usize].fluid else {
                continue;
            };
            let pos = [
                (index % width) as isize,
                y as isize,
                (index / width) as isize,
            ];
            let material = materials[fluid.kind as usize];
            let neighbors =
                NEIGHBORS.map(|offset| grid.cell(std::array::from_fn(|i| pos[i] + offset[i])));
            let visible = neighbors.map(|id| !same_fluid(appearances, id, fluid.kind));
            let open = std::array::from_fn::<_, 6, _>(|side| {
                let id = neighbors[side];
                visible[side]
                    && (id == 0
                        || !appearances[id as usize].occludes_face(side ^ 1, &preview.textures))
            });
            if open[2] {
                bottoms[index] = material.still + 1;
            }
            if [0, 1, 3, 4, 5].into_iter().all(|side| !open[side]) {
                continue;
            }

            let heights = if visible[3] {
                [[0, 0], [1, 0], [0, 1], [1, 1]].map(|[dx, dz]| {
                    corner_height(
                        grid,
                        appearances,
                        [pos[0] + dx, pos[1], pos[2] + dz],
                        fluid.kind,
                    )
                })
            } else {
                [1.0; 4]
            };
            let [nw, ne, sw, se] = heights;
            let [x, y, z] = pos.map(|value| value as f32);
            let lava = fluid.kind == FluidKind::Lava;
            if open[3] {
                if fluid.level == 0
                    && heights
                        .iter()
                        .all(|&height| (height - SOURCE_HEIGHT).abs() < EPSILON)
                {
                    tops[index] = material.still + 1;
                } else {
                    let flowing = fluid.level != 0
                        || heights.iter().any(|&height| (height - nw).abs() >= EPSILON);
                    push(
                        preview,
                        ModelFace {
                            origin: [x, y + nw, z],
                            u: [1.0, ne - nw, 0.0],
                            v: [0.0, sw - nw, 1.0],
                            bend: Some(se - ne - sw + nw),
                            material: if flowing {
                                material.flow
                            } else {
                                material.still
                            },
                            light: -1.0,
                            uv: flowing.then_some(FluidUv::FlowSurface),
                        },
                    )?;
                }
            }

            for (side, origin, span, light, a, b) in [
                (0, [x, y, z], [0.0, 0.0, 1.0], 0.6, nw, sw),
                (1, [x + 1.0, y, z], [0.0, 0.0, 1.0], -0.6, ne, se),
                (4, [x, y, z], [1.0, 0.0, 0.0], -0.8, nw, ne),
                (5, [x, y, z + 1.0], [1.0, 0.0, 0.0], 0.8, sw, se),
            ] {
                if open[side] {
                    let glass = appearances[neighbors[side] as usize].join;
                    push(
                        preview,
                        ModelFace {
                            origin,
                            u: span,
                            v: [0.0, a, 0.0],
                            bend: Some(b - a),
                            material: if glass {
                                material.glass.unwrap_or(material.flow)
                            } else {
                                material.flow
                            },
                            light: if lava { f32::signum(light) } else { light },
                            uv: Some(FluidUv::FlowSide),
                        },
                    )?;
                }
            }
        }

        for (flat, top) in [(&mut tops, true), (&mut bottoms, false)] {
            let remaining = MAX_FACES
                - preview.faces.len()
                - preview.half_faces.len()
                - preview.model_faces.len();
            merge_faces(flat, width, 2, y, &mut merged, remaining)?;
            for [_, plane, x, z, width, depth, material] in merged.drain(..) {
                let material = material as u32;
                let light = if top {
                    -1.0
                } else if material == materials[FluidKind::Lava as usize].still {
                    1.0
                } else {
                    0.5
                };
                push(
                    preview,
                    ModelFace {
                        origin: [
                            x as f32,
                            plane as f32 + if top { SOURCE_HEIGHT } else { 0.0 },
                            z as f32,
                        ],
                        u: [width as f32, 0.0, 0.0],
                        v: [0.0, 0.0, depth as f32],
                        bend: None,
                        material,
                        light,
                        uv: Some(FluidUv::Repeat),
                    },
                )?;
            }
        }
    }
    Ok(())
}

fn same_fluid(appearances: &[Appearance], id: u32, kind: FluidKind) -> bool {
    appearances[id as usize]
        .fluid
        .is_some_and(|fluid| fluid.kind == kind)
}

fn corner_height(
    grid: &BlockGrid,
    appearances: &[Appearance],
    [x, y, z]: [isize; 3],
    kind: FluidKind,
) -> f32 {
    // Both cells sharing an edge sample the same four columns in the same order.
    let mut sum = 0.0;
    let mut weight = 0.0;
    for (dx, dz) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
        let id = grid.cell([x + dx, y, z + dz]);
        let appearance = &appearances[id as usize];
        if let Some(fluid) = appearance.fluid.filter(|fluid| fluid.kind == kind) {
            if same_fluid(appearances, grid.cell([x + dx, y + 1, z + dz]), kind) {
                return 1.0;
            }
            let height = fluid.height();
            let contribution = if height >= 0.8 { 10.0 } else { 1.0 };
            sum += height * contribution;
            weight += contribution;
        } else if id == 0 || appearance.model.is_some() || appearance.half.is_some() {
            weight += 1.0;
        }
    }
    sum / weight
}

fn push(preview: &mut SchematicPreview, face: ModelFace) -> io::Result<()> {
    if preview.faces.len() + preview.half_faces.len() + preview.model_faces.len() == MAX_FACES {
        return Err(too_many_faces());
    }
    preview.model_faces.push(face);
    Ok(())
}
