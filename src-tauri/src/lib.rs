mod client_jar;
mod java_random;
mod map_biomes;
mod map_dimensions;
mod map_textures;
mod map_tints;
mod mods;
mod nbt;
mod packs;
mod resources;
mod saves;
mod schematics;
mod seed_map;

#[tauri::command]
async fn list_version_instances(
    game_folder: String,
) -> Result<Vec<resources::VersionInstance>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resources::list_version_instances(std::path::Path::new(&game_folder))
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn list_saves(instance_path: String) -> Result<Vec<saves::SaveSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        saves::list_saves(std::path::Path::new(&instance_path))
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_game_options(
    instance_path: String,
) -> Result<Option<Vec<resources::GameOption>>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resources::read_game_options(std::path::Path::new(&instance_path))
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn set_game_option(
    instance_path: String,
    key: String,
    expected: String,
    value: String,
) -> Result<Vec<resources::GameOption>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resources::set_game_option(
            std::path::Path::new(&instance_path),
            &key,
            &expected,
            &value,
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn list_resource_files(
    instance_path: String,
    kind: resources::ResourceKind,
) -> Result<Vec<resources::ResourceFile>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resources::list_resource_files(std::path::Path::new(&instance_path), kind)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_game_log_page(
    instance_path: String,
    relative_path: String,
    offset: u64,
) -> Result<resources::GameLogPage, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resources::read_game_log_page(
            std::path::Path::new(&instance_path),
            std::path::Path::new(&relative_path),
            offset,
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn list_resource_packs(instance_path: String) -> Result<Vec<packs::ResourcePack>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        packs::list_resource_packs(std::path::Path::new(&instance_path))
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_resource_pack_details(
    instance_path: String,
    name: String,
) -> Result<packs::ResourcePackDetails, String> {
    tauri::async_runtime::spawn_blocking(move || {
        packs::read_resource_pack_details(std::path::Path::new(&instance_path), &name)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_mod_compatibility(
    instance_path: String,
    name: String,
) -> Result<mods::ModCompatibility, String> {
    tauri::async_runtime::spawn_blocking(move || {
        mods::read_mod_compatibility(std::path::Path::new(&instance_path), &name)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_mod_icon(
    instance_path: String,
    name: String,
) -> Result<tauri::ipc::Response, String> {
    let icon = tauri::async_runtime::spawn_blocking(move || {
        mods::read_mod_icon(std::path::Path::new(&instance_path), &name)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())?;
    Ok(tauri::ipc::Response::new(icon.unwrap_or_default()))
}

#[tauri::command]
async fn set_mod_disabled(
    instance_path: String,
    name: String,
    disabled: bool,
) -> Result<resources::ResourceFile, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resources::set_mod_disabled(std::path::Path::new(&instance_path), &name, disabled)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_schematic_details(
    instance_path: String,
    relative_path: String,
) -> Result<schematics::SchematicDetails, String> {
    tauri::async_runtime::spawn_blocking(move || {
        schematics::read_schematic_details(
            std::path::Path::new(&instance_path),
            std::path::Path::new(&relative_path),
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_schematic_preview(
    instance_path: String,
    relative_path: String,
) -> Result<schematics::SchematicPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        schematics::read_schematic_preview(
            std::path::Path::new(&instance_path),
            std::path::Path::new(&relative_path),
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn schematic_block_catalog(
    instance_path: String,
    relative_path: String,
) -> Result<schematics::replace::Catalog, String> {
    tauri::async_runtime::spawn_blocking(move || {
        schematics::replace::catalog(
            std::path::Path::new(&instance_path),
            std::path::Path::new(&relative_path),
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn replace_schematic_blocks(
    instance_path: String,
    relative_path: String,
    revision: String,
    rule: schematics::replace::Rule,
    operation: schematics::replace::Action,
) -> Result<schematics::replace::ResultInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        schematics::replace::replace(
            std::path::Path::new(&instance_path),
            std::path::Path::new(&relative_path),
            &revision,
            rule,
            operation,
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn set_schematic_author(
    instance_path: String,
    relative_path: String,
    author: String,
) -> Result<schematics::SchematicDetails, String> {
    tauri::async_runtime::spawn_blocking(move || {
        schematics::set_schematic_author(
            std::path::Path::new(&instance_path),
            std::path::Path::new(&relative_path),
            &author,
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn rename_schematic(
    instance_path: String,
    relative_path: String,
    name: String,
) -> Result<resources::ResourceFile, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resources::rename_schematic(std::path::Path::new(&instance_path), &relative_path, &name)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_save_details(
    instance_path: String,
    save_folder: String,
) -> Result<saves::SaveDetails, String> {
    tauri::async_runtime::spawn_blocking(move || {
        saves::read_save_details(std::path::Path::new(&instance_path), &save_folder)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_save_client_resources(
    instance_path: String,
    version: Option<String>,
    data_version: Option<i32>,
) -> Result<client_jar::ClientResources, String> {
    tauri::async_runtime::spawn_blocking(move || {
        client_jar::read_resources(
            std::path::Path::new(&instance_path),
            version.as_deref(),
            data_version,
        )
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn predict_biomes(
    seed: String,
    version: String,
    dimension: String,
    y: Option<i32>,
    scale: i32,
    tiles: Vec<[i32; 2]>,
) -> Result<seed_map::Prediction, String> {
    tauri::async_runtime::spawn_blocking(move || {
        seed_map::predict(&seed, &version, &dimension, y, scale, &tiles)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn seed_map_version(instance_path: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        client_jar::instance_version(std::path::Path::new(&instance_path))
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn list_map_dimensions(
    instance_path: String,
    save_folder: String,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        map_dimensions::list_map_dimensions(std::path::Path::new(&instance_path), &save_folder)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn read_map_surfaces(
    instance_path: String,
    save_folder: String,
    dimension: String,
    chunks: Vec<[i32; 2]>,
    sample_step: usize,
    biome_y: Option<i32>,
    client_jar_path: Option<String>,
    textures: tauri::State<'_, std::sync::Arc<map_textures::MapTextures>>,
) -> Result<Vec<Result<Option<map_biomes::MapChunkSurface>, String>>, String> {
    let textures = std::sync::Arc::clone(textures.inner());
    tauri::async_runtime::spawn_blocking(move || {
        map_biomes::read_map_surfaces(
            std::path::Path::new(&instance_path),
            &save_folder,
            &dimension,
            &chunks,
            sample_step,
            biome_y,
            client_jar_path.as_deref().map(std::path::Path::new),
            &textures,
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn edit_save(
    instance_path: String,
    save_folder: String,
    edit: saves::SaveEdit,
) -> Result<saves::SaveDetails, String> {
    tauri::async_runtime::spawn_blocking(move || {
        saves::edit_save(std::path::Path::new(&instance_path), &save_folder, edit)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(std::sync::Arc::new(map_textures::MapTextures::default()))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            list_version_instances,
            list_saves,
            read_game_options,
            set_game_option,
            list_resource_files,
            read_game_log_page,
            list_resource_packs,
            read_resource_pack_details,
            set_mod_disabled,
            read_mod_compatibility,
            read_mod_icon,
            rename_schematic,
            set_schematic_author,
            read_schematic_details,
            read_schematic_preview,
            schematic_block_catalog,
            replace_schematic_blocks,
            read_save_details,
            read_save_client_resources,
            predict_biomes,
            seed_map_version,
            list_map_dimensions,
            read_map_surfaces,
            edit_save
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
