use std::{fs, io, path::Path};

pub fn list_saves(instance_path: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(instance_path.join("saves")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    let mut saves = Vec::new();
    for entry in entries {
        let entry = entry?;
        let world = entry.path();
        if !world.is_dir() {
            continue;
        }

        match fs::metadata(world.join("level.dat")) {
            Ok(metadata) if metadata.is_file() => {
                saves.push(entry.file_name().to_string_lossy().into_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    saves.sort_unstable();
    Ok(saves)
}
