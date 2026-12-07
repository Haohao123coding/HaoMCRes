use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use crate::saves::level_path;

const VANILLA: [(&str, &str); 3] = [
    ("minecraft:overworld", ""),
    ("minecraft:the_nether", "DIM-1"),
    ("minecraft:the_end", "DIM1"),
];

fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && !matches!(name, "." | "..")
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_.-".contains(&byte)
        })
}

fn legacy_dimension(name: &str) -> bool {
    name.strip_prefix("DIM")
        .and_then(|number| number.parse::<i32>().ok())
        .is_some()
}

fn directories(path: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut directories = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && let Ok(name) = entry.file_name().into_string()
        {
            directories.push((name, entry.path()));
        }
    }
    Ok(directories)
}

pub fn list_map_dimensions(instance: &Path, save_folder: &str) -> io::Result<Vec<String>> {
    let level = level_path(instance, save_folder)?;
    let world = level.parent().unwrap();
    let mut custom = Vec::new();
    for (name, path) in directories(world)? {
        if legacy_dimension(&name)
            && !VANILLA.iter().any(|(_, legacy)| *legacy == name)
            && path.join("region").is_dir()
        {
            custom.push(name);
        }
    }
    for (namespace, path) in directories(&world.join("dimensions"))? {
        if !valid_component(&namespace) {
            continue;
        }
        let mut pending = vec![(String::new(), path)];
        while let Some((prefix, path)) = pending.pop() {
            for (name, child) in directories(&path)? {
                if !valid_component(&name) {
                    continue;
                }
                let key = format!("{prefix}{name}");
                if child.join("region").is_dir() {
                    let id = format!("{namespace}:{key}");
                    if !VANILLA.iter().any(|(vanilla, _)| *vanilla == id) {
                        custom.push(id);
                    }
                }
                pending.push((format!("{key}/"), child));
            }
        }
    }
    custom.sort_unstable();
    Ok(VANILLA
        .into_iter()
        .map(|(id, _)| id.to_owned())
        .chain(custom)
        .collect())
}

pub fn region_path(world: &Path, dimension: &str) -> io::Result<PathBuf> {
    if legacy_dimension(dimension) {
        return Ok(world.join(dimension).join("region"));
    }
    let Some((namespace, path)) = dimension.split_once(':') else {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "invalid dimension ID",
        ));
    };
    if !valid_component(namespace) || !path.split('/').all(valid_component) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "invalid dimension ID",
        ));
    }
    let modern = world
        .join("dimensions")
        .join(namespace)
        .join(path)
        .join("region");
    if let Some((_, legacy)) = VANILLA.iter().find(|(id, _)| *id == dimension) {
        match modern.metadata() {
            Ok(metadata) if metadata.is_dir() => return Ok(modern),
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        return Ok(world.join(legacy).join("region"));
    }
    Ok(modern)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_and_resolves_legacy_and_namespaced_dimensions() {
        let game = tempfile::tempdir().unwrap();
        let world = game.path().join("saves/Example");
        for relative in [
            "region",
            "DIM-1/region",
            "dimensions/minecraft/the_end/region",
            "dimensions/example/moons/blue/region",
            "DIM42/region",
            "dimensions/example/without_chunks",
        ] {
            fs::create_dir_all(world.join(relative)).unwrap();
        }
        assert_eq!(
            list_map_dimensions(game.path(), "Example").unwrap(),
            [
                "minecraft:overworld",
                "minecraft:the_nether",
                "minecraft:the_end",
                "DIM42",
                "example:moons/blue"
            ]
        );
        for (id, relative) in [
            ("minecraft:overworld", "region"),
            ("minecraft:the_nether", "DIM-1/region"),
            ("minecraft:the_end", "dimensions/minecraft/the_end/region"),
            ("example:moons/blue", "dimensions/example/moons/blue/region"),
        ] {
            assert_eq!(region_path(&world, id).unwrap(), world.join(relative));
        }
        assert!(region_path(&world, "example:../region").is_err());
    }
}
