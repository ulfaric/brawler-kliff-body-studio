//! Tauri v2 entry point & IPC commands for Brawler Kliff Body Studio.
//! Zero bundled copyrighted game assets; zero hardcoded host paths.

pub mod crypto;
pub mod dds;
pub mod extractor;
pub mod finishers;
pub mod metabin;
pub mod mod_gen;
pub mod paa;
pub mod paac;
pub mod pab;
pub mod pabc;
pub mod pac;
pub mod pamt;
pub mod presets;
pub mod settings;
pub mod steam;

use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager};

use finishers::{ExportFinishersRequest, ExportFinishersResult, FinisherClipData, FinisherSummary};
use mod_gen::{GenerateModRequest, GenerateModResult};
use presets::PresetData;
use settings::{AppSettings, CacheMeta};

struct AppPaths {
    root: PathBuf,
    settings_file: PathBuf,
    cache_dir: PathBuf,
    presets_dir: PathBuf,
    exports_dir: PathBuf,
}

fn app_paths(app: &AppHandle) -> Result<AppPaths, String> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Failed to resolve local app data directory: {e}"))?;
    let paths = AppPaths {
        settings_file: root.join("settings.json"),
        cache_dir: root.join("cache"),
        presets_dir: root.join("presets"),
        exports_dir: root.join("exports"),
        root,
    };
    fs::create_dir_all(&paths.root).map_err(|e| format!("Failed to create app data dir: {e}"))?;
    Ok(paths)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppStateDto {
    settings: AppSettings,
    detected_game_path: Option<String>,
    cache_ready: bool,
    cache_meta: Option<CacheMeta>,
    app_data_dir: String,
    cache_dir: String,
    presets_dir: String,
    exports_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExtractionProgress {
    percent: u8,
    stage: String,
    detail: String,
}

#[tauri::command]
fn get_app_state(app: AppHandle) -> Result<AppStateDto, String> {
    let paths = app_paths(&app)?;
    let mut cfg = settings::load_settings(&paths.settings_file);
    let detected = steam::detect_game_path().map(|p| p.to_string_lossy().into_owned());
    if cfg.game_path.is_none() {
        cfg.game_path = detected.clone();
    }
    let cache_ready = settings::is_cache_ready(&paths.cache_dir);
    let cache_meta = if cache_ready {
        settings::load_cache_meta(&paths.cache_dir)
    } else {
        None
    };
    Ok(AppStateDto {
        settings: cfg,
        detected_game_path: detected,
        cache_ready,
        cache_meta,
        app_data_dir: paths.root.to_string_lossy().into_owned(),
        cache_dir: paths.cache_dir.to_string_lossy().into_owned(),
        presets_dir: paths.presets_dir.to_string_lossy().into_owned(),
        exports_dir: paths.exports_dir.to_string_lossy().into_owned(),
    })
}

#[tauri::command]
fn detect_game_path_cmd() -> Option<String> {
    steam::detect_game_path().map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    game_path: Option<String>,
    dmm_mods_path: Option<String>,
) -> Result<AppSettings, String> {
    let paths = app_paths(&app)?;
    let normalized_game = match game_path {
        Some(ref s) if !s.trim().is_empty() => {
            let valid = steam::validate_game_dir(Path::new(s.trim()))?;
            Some(valid.to_string_lossy().into_owned())
        }
        _ => None,
    };
    let normalized_dmm = match dmm_mods_path {
        Some(ref s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    };
    let cfg = AppSettings {
        game_path: normalized_game,
        dmm_mods_path: normalized_dmm,
    };
    settings::save_settings(&paths.settings_file, &cfg)?;
    Ok(cfg)
}

#[tauri::command]
async fn extract_game_assets(app: AppHandle, game_path: String) -> Result<CacheMeta, String> {
    let paths = app_paths(&app)?;
    let cache_dir = paths.cache_dir.clone();
    let settings_file = paths.settings_file.clone();
    let app_clone = app.clone();

    let meta = tauri::async_runtime::spawn_blocking(move || {
        extractor::extract_all(
            Path::new(game_path.trim()),
            &cache_dir,
            |percent, stage, detail| {
                let _ = app_clone.emit(
                    "extraction-progress",
                    ExtractionProgress {
                        percent,
                        stage: stage.to_string(),
                        detail: detail.to_string(),
                    },
                );
            },
        )
    })
    .await
    .map_err(|e| format!("Extraction task panicked: {e}"))??;

    // Persist validated game path automatically upon successful extraction
    let mut cfg = settings::load_settings(&settings_file);
    cfg.game_path = Some(meta.game_path.clone());
    settings::save_settings(&settings_file, &cfg)?;

    Ok(meta)
}

#[tauri::command]
fn get_asset_json(app: AppHandle, name: String) -> Result<serde_json::Value, String> {
    let allowed = [
        "skeleton.json",
        "phm_01_pab.json",
        "meshes_meta.json",
        "textures_meta.json",
    ];
    if !allowed.contains(&name.as_str()) {
        return Err(format!("Unsupported asset JSON requested: {name}"));
    }
    let paths = app_paths(&app)?;
    let raw = fs::read_to_string(paths.cache_dir.join(&name))
        .map_err(|e| format!("Cached asset {name} missing or unreadable: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("Failed to parse cached {name}: {e}"))
}

#[tauri::command]
fn get_asset_binary(app: AppHandle, name: String) -> Result<Response, String> {
    let allowed = ["meshes.bin", "textures.bin"];
    if !allowed.contains(&name.as_str()) {
        return Err(format!("Unsupported binary asset requested: {name}"));
    }
    let paths = app_paths(&app)?;
    let bytes = fs::read(paths.cache_dir.join(&name))
        .map_err(|e| format!("Cached binary {name} missing or unreadable: {e}"))?;
    Ok(Response::new(bytes))
}

#[tauri::command]
fn list_presets_cmd(app: AppHandle) -> Result<Vec<PresetData>, String> {
    let paths = app_paths(&app)?;
    presets::list_presets(&paths.presets_dir, &paths.cache_dir)
}

#[tauri::command]
fn save_preset_cmd(
    app: AppHandle,
    name: String,
    character_scale: f64,
    head_scale: f64,
    bone_scales: BTreeMap<String, [f64; 3]>,
) -> Result<PresetData, String> {
    let paths = app_paths(&app)?;
    presets::save_preset(
        &paths.presets_dir,
        &paths.cache_dir,
        &name,
        character_scale,
        head_scale,
        &bone_scales,
    )
}

#[tauri::command]
fn delete_preset_cmd(app: AppHandle, id: String) -> Result<(), String> {
    let paths = app_paths(&app)?;
    presets::delete_preset(&paths.presets_dir, &id)
}

#[tauri::command]
fn import_preset_file_cmd(
    app: AppHandle,
    path: String,
    save_to_library: bool,
) -> Result<PresetData, String> {
    let paths = app_paths(&app)?;
    presets::import_preset_file(
        Path::new(&path),
        &paths.presets_dir,
        &paths.cache_dir,
        save_to_library,
    )
}

#[tauri::command]
fn export_preset_file_cmd(
    app: AppHandle,
    path: String,
    preset: PresetData,
) -> Result<String, String> {
    let paths = app_paths(&app)?;
    presets::export_preset_file(Path::new(&path), &paths.cache_dir, &preset)
}

#[tauri::command]
fn generate_mod_cmd(app: AppHandle, req: GenerateModRequest) -> Result<GenerateModResult, String> {
    let paths = app_paths(&app)?;
    if !settings::is_cache_ready(&paths.cache_dir) {
        return Err("Game assets are not extracted yet. Complete setup first.".into());
    }
    let cfg = settings::load_settings(&paths.settings_file);
    let dmm_dir = cfg
        .dmm_mods_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Path::new);
    mod_gen::generate_single_mod(&paths.cache_dir, &paths.exports_dir, dmm_dir, &req)
}

#[tauri::command]
fn list_finishers_cmd() -> Result<Vec<FinisherSummary>, String> {
    finishers::list_finishers()
}

#[tauri::command]
fn get_finisher_clip_cmd(id: String) -> Result<FinisherClipData, String> {
    finishers::get_finisher_clip(&id)
}

#[tauri::command]
fn export_finishers_mod_cmd(
    app: AppHandle,
    req: ExportFinishersRequest,
) -> Result<ExportFinishersResult, String> {
    let paths = app_paths(&app)?;
    if !settings::is_cache_ready(&paths.cache_dir) {
        return Err("Game assets are not extracted yet. Complete setup first.".into());
    }
    let cfg = settings::load_settings(&paths.settings_file);
    let dmm_dir = cfg
        .dmm_mods_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Path::new);
    finishers::export_finishers_mod(&paths.cache_dir, &paths.exports_dir, dmm_dir, &req)
}

fn normalize_folder_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        format!("{trimmed}\\")
    } else {
        trimmed.to_string()
    }
}

#[tauri::command]
fn open_folder_cmd(path: String) -> Result<(), String> {
    let normalized = normalize_folder_path(&path);
    let p = Path::new(&normalized);
    if !p.exists() {
        fs::create_dir_all(p)
            .map_err(|e| format!("Failed to create folder {}: {e}", p.display()))?;
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(p)
            .spawn()
            .map_err(|e| format!("Failed to open Explorer: {e}"))?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_app_state,
            detect_game_path_cmd,
            save_settings,
            extract_game_assets,
            get_asset_json,
            get_asset_binary,
            list_presets_cmd,
            save_preset_cmd,
            delete_preset_cmd,
            import_preset_file_cmd,
            export_preset_file_cmd,
            generate_mod_cmd,
            list_finishers_cmd,
            get_finisher_clip_cmd,
            export_finishers_mod_cmd,
            open_folder_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Brawler Kliff Body Studio");
}

#[cfg(test)]
mod tests {
    use super::normalize_folder_path;

    #[test]
    fn test_normalize_folder_path_preserves_windows_drive_root() {
        assert_eq!(normalize_folder_path("C:"), "C:\\");
        assert_eq!(normalize_folder_path(" e: "), "e:\\");
        assert_eq!(normalize_folder_path("D:\\Mods"), "D:\\Mods");
        assert_eq!(normalize_folder_path("C:\\"), "C:\\");
    }
}
