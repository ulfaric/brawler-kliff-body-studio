//! Persistent user settings & cache metadata under local app-data directory.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const CACHE_VERSION: u32 = 3;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub game_path: Option<String>,
    pub dmm_mods_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheMeta {
    pub cache_version: u32,
    pub game_path: String,
    pub extracted_at: String,
}

const REQUIRED_CACHE_FILES: &[&str] = &[
    "cache_meta.json",
    "skeleton.json",
    "phm_01_pab.json",
    "fist_upper.paac",
    "donor_metabin_punch.bin",
    "donor_metabin_kick.bin",
    "donor_metabin_stomp.bin",
    "donor_metabin_grab.bin",
    "donor_metabin_victim.bin",
    "meshes.bin",
    "meshes_meta.json",
    "textures.bin",
    "textures_meta.json",
    "meshparam_example_kliff.xml",
    "phm_00_nude_01_0003_macduff_mp1.prefab",
    "phm_00_nude_01_0003_base_myurdin.pabc",
    "phm_00_nude_01_0003_base_kliff.pabc",
];

pub fn load_settings(settings_path: &Path) -> AppSettings {
    fs::read_to_string(settings_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings_path: &Path, settings: &AppSettings) -> Result<(), String> {
    if let Some(parent) = settings_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create settings dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize settings: {e}"))?;
    fs::write(settings_path, json).map_err(|e| format!("Failed to write settings: {e}"))
}

pub fn is_cache_ready(cache_dir: &Path) -> bool {
    for rel in REQUIRED_CACHE_FILES {
        if !cache_dir.join(rel).is_file() {
            return false;
        }
    }
    match fs::read_to_string(cache_dir.join("cache_meta.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<CacheMeta>(&s).ok())
    {
        Some(meta) => meta.cache_version == CACHE_VERSION,
        None => false,
    }
}

pub fn load_cache_meta(cache_dir: &Path) -> Option<CacheMeta> {
    fs::read_to_string(cache_dir.join("cache_meta.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}
