use super::{Dimensions, Tags};
use fastnbt::Value;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{SeqAccess, Visitor},
};
use std::{collections::HashMap, fmt};

const MAX_ENTITIES: usize = 16_384;
type Fields = HashMap<String, Value>;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct EntityRegion {
    #[serde(default)]
    position: Dimensions,
    #[serde(default)]
    size: Dimensions,
    #[serde(default)]
    entities: EntityList,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entity {
    pub id: String,
    pub name: Option<String>,
    pub custom_name: Option<String>,
    pub item: Option<String>,
    pub region: Option<String>,
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub passenger: bool,
    pub modeled: bool,
    #[serde(skip)]
    pub baby: bool,
}

#[derive(Default)]
pub(super) struct EntityList {
    count: usize,
    entries: Vec<Entity>,
}

// Read one compound at a time. Inventories, UUIDs and other unrelated NBT
// are not retained or sent to the webview.
impl<'de> Deserialize<'de> for EntityList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ListVisitor;
        impl<'de> Visitor<'de> for ListVisitor {
            type Value = EntityList;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of schematic entities")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<EntityList, A::Error> {
                let mut list = EntityList::default();
                while let Some(entry) = seq.next_element::<Value>()? {
                    list.push(&entry, None, 0);
                }
                Ok(list)
            }
        }
        deserializer.deserialize_seq(ListVisitor)
    }
}

fn number(value: &Value) -> Option<f64> {
    let n = match value {
        Value::Double(n) => *n,
        Value::Float(n) => f64::from(*n),
        Value::Int(n) => f64::from(*n),
        Value::Short(n) => f64::from(*n),
        Value::Byte(n) => f64::from(*n),
        _ => return None,
    };
    n.is_finite().then_some(n)
}

fn vector<const N: usize>(value: &Value) -> Option<[f64; N]> {
    let mut result = [0.; N];
    match value {
        Value::List(list) if list.len() == N => {
            for (v, tag) in result.iter_mut().zip(list) {
                *v = number(tag)?;
            }
        }
        Value::IntArray(a) if a.len() == N => {
            for (v, &n) in result.iter_mut().zip(a.iter()) {
                *v = f64::from(n);
            }
        }
        _ => return None,
    }
    Some(result)
}

fn get<'a>(fields: &'a Fields, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| fields.get(*k))
}

fn compound(value: &Value) -> Option<&Fields> {
    if let Value::Compound(c) = value {
        Some(c)
    } else {
        None
    }
}

fn identifier(fields: &Fields) -> Option<String> {
    let Value::String(id) = get(fields, &["id", "Id", "Name"])? else {
        return None;
    };
    let id = id.trim();
    if id.is_empty() || id.len() > 512 {
        return None;
    }
    Some(if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    })
}

fn custom_name(value: &Value) -> Option<String> {
    let text = match value {
        Value::Compound(c) => return custom_name(c.get("text")?),
        Value::String(text) => text,
        _ => return None,
    };
    let decoded = serde_json::from_str::<serde_json::Value>(text).ok();
    let name = decoded
        .as_ref()
        .and_then(|v| v.get("text").unwrap_or(v).as_str())
        .unwrap_or(text);
    Some(name.chars().take(128).collect())
}

impl EntityList {
    fn push(&mut self, value: &Value, vehicle: Option<[f64; 3]>, depth: usize) {
        let Some(entry) = compound(value) else { return };
        self.count += 1;
        // Vanilla structures wrap NBT under "nbt", Sponge v3 uses "Data".
        let data = get(entry, &["nbt", "Data", "EntityData"])
            .and_then(compound)
            .unwrap_or(entry);
        let id = identifier(entry).or_else(|| identifier(data));
        let position = vehicle.or_else(|| {
            get(entry, &["pos", "Pos", "blockPos"])
                .or_else(|| get(data, &["Pos", "pos"]))
                .and_then(vector::<3>)
                .or_else(|| {
                    Some([
                        number(entry.get("x")?)?,
                        number(entry.get("y")?)?,
                        number(entry.get("z")?)?,
                    ])
                })
        });
        if self.entries.len() < MAX_ENTITIES
            && let (Some(id), Some(position)) = (id, position)
            && position.iter().all(|v| v.abs() <= i32::MAX as f64)
        {
            let facing = get(data, &["Facing", "facing"])
                .and_then(number)
                .map(|v| v as i32);
            let [yaw, pitch] = get(data, &["Rotation", "rotation"])
                .and_then(vector::<2>)
                .unwrap_or(match facing {
                    Some(2) => [180., 0.],
                    Some(4) => [90., 0.],
                    Some(5) => [-90., 0.],
                    Some(0) => [0., 90.],
                    Some(1) => [0., -90.],
                    _ => [0., 0.],
                });
            self.entries.push(Entity {
                id,
                position,
                yaw: (yaw % 360.) as f32,
                pitch: pitch.clamp(-90., 90.) as f32,
                name: None,
                custom_name: get(data, &["CustomName", "custom_name"]).and_then(custom_name),
                item: get(data, &["Item", "item", "block_state", "BlockState"])
                    .and_then(compound)
                    .and_then(identifier),
                region: None,
                passenger: vehicle.is_some(),
                baby: get(data, &["Age", "age"])
                    .and_then(number)
                    .is_some_and(|n| n < 0.)
                    || get(data, &["IsBaby", "is_baby"]).and_then(number) == Some(1.),
                modeled: false,
            });
        }
        // Passenger positions in saved NBT can be absolute world coordinates.
        // Use the vehicle's location as their anchor inside the schematic.
        if depth < 16
            && let Some(Value::List(passengers)) = get(data, &["Passengers", "passengers"])
        {
            for passenger in passengers {
                self.push(passenger, position, depth + 1);
            }
        }
    }
}

pub(super) fn count(tags: &Tags) -> usize {
    tags.entities.count
        + tags
            .regions
            .values()
            .map(|r| r.entities.count)
            .sum::<usize>()
}

pub(super) fn collect(tags: Tags) -> Vec<Entity> {
    let mut result = tags.entities.entries;
    let mut min = [i64::MAX; 3];
    for region in tags.regions.values() {
        let start = region.position.region_start(region.size);
        for axis in 0..3 {
            min[axis] = min[axis].min(start[axis]);
        }
    }
    for (name, region) in tags.regions {
        // Entity coordinates are relative to the first corner, even when
        // the packed block array begins at the opposite (negative) corner.
        let origin = region.position.axes();
        for mut entity in region.entities.entries {
            if result.len() == MAX_ENTITIES {
                return result;
            }
            for axis in 0..3 {
                entity.position[axis] += (origin[axis] - min[axis]) as f64;
            }
            entity.region = Some(name.chars().take(128).collect());
            result.push(entity);
        }
    }
    result
}
