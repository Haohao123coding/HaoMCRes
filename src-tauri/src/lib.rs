mod mods;
mod resources;
mod saves;
mod schematics;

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
async fn rename_world(
    instance_path: String,
    save_folder: String,
    name: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        saves::rename_world(std::path::Path::new(&instance_path), &save_folder, &name)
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
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            list_saves,
            list_resource_files,
            set_mod_disabled,
            read_mod_compatibility,
            rename_schematic,
            read_schematic_details,
            read_save_details,
            rename_world
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
