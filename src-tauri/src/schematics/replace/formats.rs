use super::{Edit, State, identifier};
use crate::schematics::preview::{
    invalid, packed_indices, palette_bits, read_palette_index, volume,
};
use fastnbt::{ByteArray, LongArray, SerOpts, Value};
use std::{collections::HashMap, io};

#[cfg(test)]
mod tests;

type Compound = HashMap<String, Value>;

fn object(value: &Value) -> io::Result<&Compound> {
    if let Value::Compound(v) = value {
        Ok(v)
    } else {
        Err(invalid())
    }
}
fn object_mut(value: &mut Value) -> io::Result<&mut Compound> {
    if let Value::Compound(v) = value {
        Ok(v)
    } else {
        Err(invalid())
    }
}
fn field<'a>(c: &'a Compound, name: &str) -> io::Result<&'a Value> {
    c.get(name).ok_or_else(invalid)
}
fn field_mut<'a>(c: &'a mut Compound, name: &str) -> io::Result<&'a mut Value> {
    c.get_mut(name).ok_or_else(invalid)
}
fn integer(value: &Value) -> io::Result<i32> {
    match value {
        Value::Int(v) => Ok(*v),
        Value::Short(v) => Ok(i32::from(*v)),
        _ => Err(invalid()),
    }
}
fn string(value: &Value) -> io::Result<&str> {
    if let Value::String(s) = value {
        Ok(s)
    } else {
        Err(invalid())
    }
}
fn xyz(c: &Compound) -> io::Result<[i32; 3]> {
    Ok([
        integer(field(c, "x")?)?,
        integer(field(c, "y")?)?,
        integer(field(c, "z")?)?,
    ])
}

fn vector(value: &Value) -> io::Result<[i32; 3]> {
    match value {
        Value::IntArray(p) if p.len() == 3 => Ok([p[0], p[1], p[2]]),
        Value::List(p) if p.len() == 3 => Ok([integer(&p[0])?, integer(&p[1])?, integer(&p[2])?]),
        _ => Err(invalid()),
    }
}

fn palette_states(tag: &Value) -> io::Result<Vec<State>> {
    let Value::List(list) = tag else {
        return Err(invalid());
    };
    list.iter()
        .map(|entry| {
            if let Value::String(id) = entry {
                return Ok(State {
                    name: identifier(id)?,
                    properties: Default::default(),
                });
            }
            let c = object(entry)?;
            let id = c
                .get("Name")
                .or_else(|| c.get("id"))
                .or_else(|| c.get(""))
                .ok_or_else(invalid)?;
            let mut state = State {
                name: identifier(string(id)?)?,
                properties: Default::default(),
            };
            if let Some(props) = c.get("Properties").or_else(|| c.get("properties")) {
                for (k, v) in object(props)? {
                    state.properties.insert(k.clone(), string(v)?.to_owned());
                }
            }
            if c.keys()
                .any(|k| !matches!(k.as_str(), "Name" | "id" | "" | "Properties" | "properties"))
            {
                return Err(io::Error::other("方块状态含有无法保留的扩展数据。"));
            }
            Ok(state)
        })
        .collect()
}

fn write_palette(tag: &mut Value, states: Vec<State>) -> io::Result<()> {
    let Value::List(list) = tag else {
        return Err(invalid());
    };
    let modern = list.iter().any(|v| {
        matches!(v, Value::String(_))
            || matches!(v, Value::Compound(c) if c.contains_key("id") || c.contains_key(""))
    });
    let plain = modern && states.iter().all(|s| s.properties.is_empty());
    *list = states
        .into_iter()
        .map(|state| {
            let id = Value::String(state.name);
            if plain {
                return id;
            }
            let (name, props) = if modern {
                (
                    if state.properties.is_empty() {
                        ""
                    } else {
                        "id"
                    },
                    "properties",
                )
            } else {
                ("Name", "Properties")
            };
            let mut c = Compound::from([(name.into(), id)]);
            if !state.properties.is_empty() {
                c.insert(
                    props.into(),
                    Value::Compound(
                        state
                            .properties
                            .into_iter()
                            .map(|(k, v)| (k, Value::String(v)))
                            .collect(),
                    ),
                );
            }
            Value::Compound(c)
        })
        .collect();
    Ok(())
}

fn sponge_state(text: &str) -> io::Result<State> {
    let (name, props) = match text.split_once('[') {
        Some((name, tail)) => (name, tail.strip_suffix(']').ok_or_else(invalid)?),
        None => (text, ""),
    };
    let mut state = State {
        name: identifier(name)?,
        properties: Default::default(),
    };
    if !props.is_empty() {
        for pair in props.split(',') {
            let (k, v) = pair.split_once('=').ok_or_else(invalid)?;
            if state.properties.insert(k.into(), v.into()).is_some() {
                return Err(invalid());
            }
        }
    }
    Ok(state)
}

fn state_text(state: State) -> String {
    if state.properties.is_empty() {
        return state.name;
    }
    let props = state
        .properties
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{}[{props}]", state.name)
}

// Block entities use local coordinates, including in negative-size Litematica regions.
fn clean_entries(
    c: &mut Compound,
    size: [usize; 3],
    changed: &[bool],
    edit: &mut Edit,
) -> io::Result<()> {
    let same_block = edit.rule.is_some_and(|r| r.source == r.target);
    for key in [
        "TileEntities",
        "BlockEntities",
        "PendingBlockTicks",
        "PendingFluidTicks",
    ] {
        let ticks = key.ends_with("Ticks");
        if !ticks && same_block {
            continue;
        }
        let Some(entries) = c.get_mut(key) else {
            continue;
        };
        let Value::List(list) = entries else {
            return Err(invalid());
        };
        for entry in std::mem::take(list) {
            let data = object(&entry)?;
            let pos = match data.get("Pos").or_else(|| data.get("pos")) {
                Some(p) => vector(p)?,
                None => xyz(data)?,
            };
            let [x, y, z] = pos.map(|v| v as usize);
            if x >= size[0] || y >= size[1] || z >= size[2] {
                return Err(invalid());
            }
            if !changed[(y * size[2] + z) * size[0] + x] {
                list.push(entry);
            } else if ticks {
                edit.info.removed_ticks += 1;
            } else {
                edit.info.removed_entities += 1;
            }
        }
    }
    Ok(())
}

fn pack(cells: &[u32], len: usize) -> io::Result<LongArray> {
    let bits = palette_bits(len)?;
    let mut words = vec![0i64; (cells.len() * bits).div_ceil(64)];
    for (i, &id) in cells.iter().enumerate() {
        let word = i * bits / 64;
        let shift = i * bits % 64;
        words[word] |= i64::from(id) << shift;
        if shift + bits > 64 {
            words[word + 1] |= i64::from(id) >> (64 - shift);
        }
    }
    Ok(LongArray::new(words))
}

fn litematic(root: &mut Compound, edit: &mut Edit) -> io::Result<()> {
    let regions = object_mut(field_mut(root, "Regions")?)?;
    if regions.is_empty() {
        return Err(invalid());
    }
    for value in regions.values_mut() {
        let region = object_mut(value)?;
        xyz(object(field(region, "Position")?)?)?;
        let size = xyz(object(field(region, "Size")?)?)?.map(|v| v.unsigned_abs() as usize);
        let count = volume(size)?;
        let states = palette_states(field(region, "BlockStatePalette")?)?;
        let Value::LongArray(words) = field(region, "BlockStates")? else {
            return Err(invalid());
        };
        let mut cells: Vec<_> = packed_indices(words, count, states.len())?
            .map(|id| id as u32)
            .collect();
        if let Some((palette, changed)) = edit.remap(states, &mut cells, true)? {
            region.insert(
                "BlockStates".into(),
                Value::LongArray(pack(&cells, palette.len())?),
            );
            write_palette(field_mut(region, "BlockStatePalette")?, palette)?;
            clean_entries(region, size, &changed, edit)?;
        }
    }
    Ok(())
}

fn sponge(root: &mut Compound, edit: &mut Edit) -> io::Result<()> {
    let size = [
        integer(field(root, "Width")?)?,
        integer(field(root, "Height")?)?,
        integer(field(root, "Length")?)?,
    ]
    .map(|v| v as u16 as usize);
    let count = volume(size)?;
    let (blocks, data_key) = if let Some(blocks) = root.get_mut("Blocks") {
        (object_mut(blocks)?, "Data")
    } else {
        (root, "BlockData")
    };
    let mut ids = HashMap::new();
    let mut states = Vec::new();
    for (text, id) in object(field(blocks, "Palette")?)? {
        let id = u32::try_from(integer(id)?).map_err(|_| invalid())?;
        if ids.insert(id, states.len() as u32).is_some() {
            return Err(invalid());
        }
        states.push(sponge_state(text)?);
    }
    let Value::ByteArray(bytes) = field(blocks, data_key)? else {
        return Err(invalid());
    };
    let mut bytes = bytes.iter().map(|b| *b as u8);
    let mut cells = Vec::with_capacity(count);
    for _ in 0..count {
        cells.push(
            *ids.get(&read_palette_index(&mut bytes)?)
                .ok_or_else(invalid)?,
        );
    }
    if bytes.next().is_some() {
        return Err(invalid());
    }
    if let Some((palette, changed)) = edit.remap(states, &mut cells, false)? {
        let mut data = Vec::with_capacity(count);
        for mut id in cells {
            while id >= 128 {
                data.push((id as u8 | 128) as i8);
                id >>= 7;
            }
            data.push(id as i8);
        }
        if let Some(max) = blocks.get_mut("PaletteMax") {
            *max = Value::Int(palette.len() as i32);
        }
        let entries = palette
            .into_iter()
            .enumerate()
            .map(|(i, s)| (state_text(s), Value::Int(i as i32)))
            .collect();
        blocks.insert("Palette".into(), Value::Compound(entries));
        blocks.insert(data_key.into(), Value::ByteArray(ByteArray::new(data)));
        clean_entries(blocks, size, &changed, edit)?;
    }
    Ok(())
}

fn structure(root: &mut Compound, edit: &mut Edit) -> io::Result<()> {
    // Alternative palettes share indices. Changing one can silently alter a different variant.
    if root.contains_key("palettes") {
        return Err(io::Error::other("暂不支持含备选调色板的原版结构。"));
    }
    let size = vector(field(root, "size")?)?.map(|v| v as usize);
    volume(size)?;
    let states = palette_states(field(root, "palette")?)?;
    let Value::List(entries) = field_mut(root, "blocks")? else {
        return Err(invalid());
    };
    let mut cells = entries
        .iter()
        .map(|e| {
            let block = object(e)?;
            let pos = vector(field(block, "pos")?)?;
            if pos
                .into_iter()
                .zip(size)
                .any(|(v, limit)| v as usize >= limit)
            {
                return Err(invalid());
            }
            Ok(integer(field(block, "state")?)? as u32)
        })
        .collect::<io::Result<Vec<_>>>()?;
    if let Some((palette, changed)) = edit.remap(states, &mut cells, false)? {
        for ((entry, id), changed) in entries.iter_mut().zip(cells).zip(changed) {
            let block = object_mut(entry)?;
            block.insert("state".into(), Value::Int(id as i32));
            if changed
                && edit.rule.is_some_and(|r| r.source != r.target)
                && block.remove("nbt").is_some()
            {
                edit.info.removed_entities += 1;
            }
        }
        write_palette(field_mut(root, "palette")?, palette)?;
    }
    Ok(())
}

pub(super) fn process(bytes: &[u8], ext: &str, edit: &mut Edit) -> io::Result<Vec<u8>> {
    let mut root: Compound = fastnbt::from_bytes(bytes).map_err(|_| invalid())?;
    let data = if ext == "schem" && root.contains_key("Schematic") {
        object_mut(field_mut(&mut root, "Schematic")?)?
    } else {
        &mut root
    };
    match ext {
        "litematic" => litematic(data, edit)?,
        "schem" => sponge(data, edit)?,
        "nbt" => structure(data, edit)?,
        _ => return Err(io::Error::other("此格式不支持方块替换。")),
    }
    if edit.info.changed == 0 {
        return Ok(Vec::new());
    }
    if let Some(Value::Compound(meta)) = data.get_mut("Metadata") {
        if ext == "litematic" || meta.contains_key("TotalBlocks") {
            let count = match meta.get("TotalBlocks") {
                Some(Value::Long(_)) => Value::Long(edit.solid as i64),
                _ => Value::Int(edit.solid as i32),
            };
            meta.insert("TotalBlocks".into(), count);
        }
        if let Some(Value::Long(time)) = meta.get_mut("TimeModified") {
            *time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64;
        }
        meta.remove("PreviewImageData");
    }
    let len = u16::from_be_bytes([bytes[1], bytes[2]]) as usize;
    let name = cesu8::from_java_cesu8(&bytes[3..3 + len]).map_err(|_| invalid())?;
    fastnbt::to_bytes_with_opts(&root, SerOpts::new().root_name(name)).map_err(io::Error::other)
}
