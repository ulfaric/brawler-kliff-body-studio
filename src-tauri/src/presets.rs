//! JSON preset storage, import/export, and sanitization (100% compatible with `v1.json`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::pabc::{clamp_scale, sanitize_bone_scales, SkeletonData};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetData {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub character_scale: f64,
    pub head_scale: f64,
    #[serde(default)]
    pub bone_scales: BTreeMap<String, [f64; 3]>,
    #[serde(default)]
    pub saved_at: Option<String>,
}

pub fn sanitize_preset_name(raw: &str) -> Result<String, String> {
    let filtered: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '(' | ')' | '-'))
        .collect();
    let collapsed = filtered.split_whitespace().collect::<Vec<_>>().join(" ");
    let truncated = collapsed
        .chars()
        .take(64)
        .collect::<String>()
        .trim_end()
        .to_string();
    if truncated.is_empty() || truncated == "." || truncated == ".." {
        return Err("Invalid preset name.".into());
    }
    Ok(truncated)
}

fn load_skeleton_and_base(cache_dir: &Path) -> Result<(SkeletonData, Vec<u8>), String> {
    let skel_str = fs::read_to_string(cache_dir.join("skeleton.json"))
        .map_err(|e| format!("Failed to read skeleton.json: {e}"))?;
    let skel: SkeletonData = serde_json::from_str(&skel_str)
        .map_err(|e| format!("Failed to parse skeleton.json: {e}"))?;
    let base = fs::read(cache_dir.join("phm_00_nude_01_0003_base_myurdin.pabc"))
        .map_err(|e| format!("Failed to read base pabc: {e}"))?;
    Ok((skel, base))
}

pub fn list_presets(presets_dir: &Path, cache_dir: &Path) -> Result<Vec<PresetData>, String> {
    fs::create_dir_all(presets_dir).map_err(|e| format!("Failed to create presets dir: {e}"))?;
    let maybe_ctx = load_skeleton_and_base(cache_dir).ok();

    let mut files: Vec<_> = fs::read_dir(presets_dir)
        .map_err(|e| format!("Failed to read presets dir: {e}"))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    files.sort();

    let mut out = Vec::new();
    for path in files {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut data) = serde_json::from_str::<PresetData>(&raw) else {
            continue;
        };
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("preset")
            .to_string();
        data.id = Some(stem.clone());
        if data.name.trim().is_empty() {
            data.name = stem;
        }
        if let Some((skel, base)) = &maybe_ctx {
            data.bone_scales = sanitize_bone_scales(skel, base, &data.bone_scales);
        }
        out.push(data);
    }
    Ok(out)
}

pub fn save_preset(
    presets_dir: &Path,
    cache_dir: &Path,
    name: &str,
    character_scale: f64,
    head_scale: f64,
    bone_scales: &BTreeMap<String, [f64; 3]>,
) -> Result<PresetData, String> {
    fs::create_dir_all(presets_dir).map_err(|e| format!("Failed to create presets dir: {e}"))?;
    let safe = sanitize_preset_name(name)?;
    let (skel, base) = load_skeleton_and_base(cache_dir)?;
    let clean_scales = sanitize_bone_scales(&skel, &base, bone_scales);

    let payload = PresetData {
        id: None,
        name: safe.clone(),
        character_scale: clamp_scale(character_scale, 1.02571),
        head_scale: clamp_scale(head_scale, 0.92),
        bone_scales: clean_scales,
        saved_at: Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed to serialize preset: {e}"))?;
    fs::write(presets_dir.join(format!("{safe}.json")), json)
        .map_err(|e| format!("Failed to write preset file: {e}"))?;

    Ok(PresetData {
        id: Some(safe),
        ..payload
    })
}

pub fn delete_preset(presets_dir: &Path, id: &str) -> Result<(), String> {
    let safe = sanitize_preset_name(id)?;
    if safe != id {
        return Err(format!("Invalid preset ID: {id}"));
    }
    let p = presets_dir.join(format!("{safe}.json"));
    if p.exists() {
        fs::remove_file(&p).map_err(|e| format!("Failed to delete preset: {e}"))?;
    }
    Ok(())
}

pub fn import_preset_file(
    file_path: &Path,
    presets_dir: &Path,
    cache_dir: &Path,
    save_to_library: bool,
) -> Result<PresetData, String> {
    let raw = fs::read_to_string(file_path)
        .map_err(|e| format!("Failed to read preset file {}: {e}", file_path.display()))?;
    let parsed: PresetData =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid preset JSON format: {e}"))?;
    let fallback_name = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported Preset");
    let use_name = if parsed.name.trim().is_empty() {
        fallback_name
    } else {
        parsed.name.trim()
    };

    if save_to_library {
        save_preset(
            presets_dir,
            cache_dir,
            use_name,
            parsed.character_scale,
            parsed.head_scale,
            &parsed.bone_scales,
        )
    } else {
        let (skel, base) = load_skeleton_and_base(cache_dir)?;
        let clean = sanitize_bone_scales(&skel, &base, &parsed.bone_scales);
        let safe_name = sanitize_preset_name(use_name)?;
        Ok(PresetData {
            id: Some(safe_name.clone()),
            name: safe_name,
            character_scale: clamp_scale(parsed.character_scale, 1.02571),
            head_scale: clamp_scale(parsed.head_scale, 0.92),
            bone_scales: clean,
            saved_at: parsed.saved_at,
        })
    }
}

pub fn export_preset_file(
    file_path: &Path,
    cache_dir: &Path,
    preset: &PresetData,
) -> Result<String, String> {
    let (skel, base) = load_skeleton_and_base(cache_dir)?;
    let safe_name = sanitize_preset_name(&preset.name)?;
    let clean = sanitize_bone_scales(&skel, &base, &preset.bone_scales);
    let payload = PresetData {
        id: None,
        name: safe_name,
        character_scale: clamp_scale(preset.character_scale, 1.02571),
        head_scale: clamp_scale(preset.head_scale, 0.92),
        bone_scales: clean,
        saved_at: Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed to serialize preset JSON: {e}"))?;
    if let Some(parent) = file_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create folder: {e}"))?;
    }
    fs::write(file_path, json).map_err(|e| format!("Failed to write preset file: {e}"))?;
    Ok(file_path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDirGuard(std::path::PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn test_delete_preset_rejects_non_canonical_id() {
        let dir = std::env::temp_dir().join(format!(
            "bk_studio_preset_del_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let _guard = TempDirGuard(dir.clone());

        fs::write(dir.join("Herov2.json"), b"{}").unwrap();
        fs::write(dir.join("Hero.v2.json"), b"{}").unwrap();

        let err = delete_preset(&dir, "Hero.v2").unwrap_err();
        assert!(err.contains("Invalid preset ID"), "unexpected error: {err}");
        assert!(dir.join("Herov2.json").is_file());
        assert!(dir.join("Hero.v2.json").is_file());

        delete_preset(&dir, "Herov2").unwrap();
        assert!(!dir.join("Herov2.json").exists());
        assert!(dir.join("Hero.v2.json").is_file());
    }

    #[test]
    fn test_sanitize_preset_name_trims_trailing_space_after_truncation() {
        let raw = format!("{} b", "a".repeat(63));
        let s1 = sanitize_preset_name(&raw).unwrap();
        let s2 = sanitize_preset_name(&s1).unwrap();
        assert_eq!(s1, "a".repeat(63));
        assert_eq!(s1, s2, "sanitize_preset_name must be idempotent");

        let dir = std::env::temp_dir().join(format!(
            "bk_studio_preset_trunc_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let _guard = TempDirGuard(dir.clone());
        let cache_dir = dir.join("cache");
        let presets_dir = dir.join("presets");
        fs::create_dir_all(&cache_dir).unwrap();
        let skel = SkeletonData {
            bone_count: 0,
            pom_bone_count: 0,
            head_bone_idx: 0,
            parent_matches: 0,
            head_bone_count: 0,
            bones: vec![],
            head_variations: BTreeMap::new(),
        };
        fs::write(
            cache_dir.join("skeleton.json"),
            serde_json::to_string(&skel).unwrap(),
        )
        .unwrap();
        fs::write(
            cache_dir.join("phm_00_nude_01_0003_base_myurdin.pabc"),
            vec![0u8; crate::pabc::NATIVE_PABC_LEN],
        )
        .unwrap();

        let saved =
            save_preset(&presets_dir, &cache_dir, &raw, 1.0, 1.0, &BTreeMap::new()).unwrap();
        let saved_id = saved.id.as_deref().unwrap();
        assert_eq!(saved_id, s1);
        assert!(presets_dir.join(format!("{saved_id}.json")).is_file());
        delete_preset(&presets_dir, saved_id).unwrap();
        assert!(!presets_dir.join(format!("{saved_id}.json")).exists());
    }
}
