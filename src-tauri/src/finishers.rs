//! Built-in paired unarmed finishers catalog, curve loaders, and standalone DMM/ZIP exporter.
//!
//! Zero copyrighted assets are bundled in the repository or executable: only our 100% original
//! authored bone-local keyframe curves under `src-tauri/assets/finishers/*.json`.
//! All game templates (`phm_01_pab.json`, `fist_upper.paac`, donor `.paa_metabin`) are read
//! from the user's own local extraction cache. Vanilla game files on disk are NEVER modified.

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::metabin::patch_metabin_duration;
use crate::mod_gen::sanitize_mod_name;
use crate::paa::{encode_custom_clip_pair, AuthoredRoleClip};
use crate::paac::{inject_additive_finishers, AdditiveFinisherSpec};
use crate::pab::PabSkeleton;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinisherClipFile {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub impact_frame: u16,
    pub attacker: AuthoredRoleClip,
    pub victim: AuthoredRoleClip,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinisherSummary {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub donor_label: String,
    pub duration_sec: f32,
    pub frame_count: u16,
    pub fps: f32,
    pub impact_frame: u16,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinisherClipData {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub impact_frame: u16,
    pub attacker: AuthoredRoleClip,
    pub victim: AuthoredRoleClip,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFinishersRequest {
    pub mod_name: String,
    pub enabled_ids: Vec<String>,
    #[serde(default)]
    pub install_to_dmm: bool,
    #[serde(default = "default_true")]
    pub export_zip: bool,
    pub zip_output_path: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFinishersResult {
    pub mod_name: String,
    pub enabled_count: usize,
    pub file_count: usize,
    pub dmm_folder: Option<String>,
    pub zip_path: Option<String>,
}

struct BuiltinFinisherDef {
    id: &'static str,
    donor_label: &'static str,
    donor_metabin_file: &'static str,
    custom_state_hash: u32,
    donor_state_idx: usize,
    donor_branch_idxs: &'static [usize],
    parent_hooks: &'static [(usize, usize)],
    json_src: &'static str,
}

// Strictly ascending custom state hashes > last vanilla state hash (0xfffca0da)
// so Section 3 stays sorted for binary search with ZERO shifted vanilla indices.
const BUILTIN_FINISHERS: &[BuiltinFinisherDef] = &[
    BuiltinFinisherDef {
        id: "groin_punch",
        donor_label: "Mount Pound (Clinch)",
        donor_metabin_file: "donor_metabin_punch.bin",
        custom_state_hash: 0xfffd_0001,
        donor_state_idx: 647,
        donor_branch_idxs: &[1842],
        parent_hooks: &[(37, 1842)],
        json_src: include_str!("../assets/finishers/groin_punch.json"),
    },
    BuiltinFinisherDef {
        id: "groin_kick",
        donor_label: "Headlock Knee Kick",
        donor_metabin_file: "donor_metabin_kick.bin",
        custom_state_hash: 0xfffd_0002,
        donor_state_idx: 818,
        donor_branch_idxs: &[176, 178],
        parent_hooks: &[(42, 178), (269, 178), (679, 176), (690, 178)],
        json_src: include_str!("../assets/finishers/groin_kick.json"),
    },
    BuiltinFinisherDef {
        id: "groin_stomp",
        donor_label: "Ground Body Press",
        donor_metabin_file: "donor_metabin_stomp.bin",
        custom_state_hash: 0xfffd_0003,
        donor_state_idx: 283,
        donor_branch_idxs: &[1782],
        parent_hooks: &[(598, 1782)],
        json_src: include_str!("../assets/finishers/groin_stomp.json"),
    },
    BuiltinFinisherDef {
        id: "groin_grab",
        donor_label: "Mount Threat Grapple",
        donor_metabin_file: "donor_metabin_grab.bin",
        custom_state_hash: 0xfffd_0004,
        donor_state_idx: 617,
        donor_branch_idxs: &[1850, 1855],
        parent_hooks: &[(103, 1855), (617, 1850)],
        json_src: include_str!("../assets/finishers/groin_grab.json"),
    },
    BuiltinFinisherDef {
        id: "knee_strike",
        donor_label: "Knee Kick (Right)",
        donor_metabin_file: "donor_metabin_kick.bin",
        custom_state_hash: 0xfffd_0005,
        donor_state_idx: 297,
        donor_branch_idxs: &[205],
        parent_hooks: &[(512, 205)],
        json_src: include_str!("../assets/finishers/knee_strike.json"),
    },
    BuiltinFinisherDef {
        id: "back_kick",
        donor_label: "Back Kick",
        donor_metabin_file: "donor_metabin_kick.bin",
        custom_state_hash: 0xfffd_0006,
        donor_state_idx: 154,
        donor_branch_idxs: &[218],
        parent_hooks: &[(251, 218)],
        json_src: include_str!("../assets/finishers/back_kick.json"),
    },
    BuiltinFinisherDef {
        id: "elbow_ground",
        donor_label: "Jump-Step Elbow Press",
        donor_metabin_file: "donor_metabin_stomp.bin",
        custom_state_hash: 0xfffd_0007,
        donor_state_idx: 715,
        donor_branch_idxs: &[1781],
        parent_hooks: &[(598, 1781)],
        json_src: include_str!("../assets/finishers/elbow_ground.json"),
    },
    BuiltinFinisherDef {
        id: "elbow_standing",
        donor_label: "Standing Clinch Strike",
        donor_metabin_file: "donor_metabin_punch.bin",
        custom_state_hash: 0xfffd_0008,
        donor_state_idx: 581,
        donor_branch_idxs: &[1839, 1840],
        parent_hooks: &[(619, 1839), (647, 1840)],
        json_src: include_str!("../assets/finishers/elbow_standing.json"),
    },
];

fn load_clip_file(def: &BuiltinFinisherDef) -> Result<FinisherClipFile, String> {
    serde_json::from_str(def.json_src)
        .map_err(|e| format!("Failed to parse built-in finisher '{}': {e}", def.id))
}

pub fn list_finishers() -> Result<Vec<FinisherSummary>, String> {
    let mut out = Vec::with_capacity(BUILTIN_FINISHERS.len());
    for def in BUILTIN_FINISHERS {
        let clip = load_clip_file(def)?;
        out.push(FinisherSummary {
            id: clip.id,
            name: clip.name,
            category: clip.category,
            description: clip.description,
            donor_label: def.donor_label.into(),
            duration_sec: clip.attacker.duration,
            frame_count: clip.attacker.frame_count,
            fps: clip.attacker.fps,
            impact_frame: clip.impact_frame,
        });
    }
    Ok(out)
}

pub fn get_finisher_clip(id: &str) -> Result<FinisherClipData, String> {
    let def = BUILTIN_FINISHERS
        .iter()
        .find(|d| d.id == id)
        .ok_or_else(|| format!("Unknown finisher id: {id}"))?;
    let clip = load_clip_file(def)?;
    Ok(FinisherClipData {
        id: clip.id,
        name: clip.name,
        category: clip.category,
        description: clip.description,
        impact_frame: clip.impact_frame,
        attacker: clip.attacker,
        victim: clip.victim,
    })
}

pub fn export_finishers_mod(
    cache_dir: &Path,
    exports_dir: &Path,
    dmm_dir: Option<&Path>,
    req: &ExportFinishersRequest,
) -> Result<ExportFinishersResult, String> {
    let mod_name = sanitize_mod_name(&req.mod_name)?;
    if req.enabled_ids.is_empty() {
        return Err("Select at least one unarmed finisher to export.".into());
    }
    if !req.install_to_dmm && !req.export_zip {
        return Err("Choose at least one export destination (DMM folder or .zip).".into());
    }
    if req.install_to_dmm && dmm_dir.is_none() {
        return Err("DMM mods folder is not configured. Pick it in Settings first.".into());
    }

    // Load cached templates (read-only)
    let mut pab: PabSkeleton = serde_json::from_str(
        &fs::read_to_string(cache_dir.join("phm_01_pab.json"))
            .map_err(|e| format!("Failed to read cached phm_01_pab.json: {e}"))?,
    )
    .map_err(|e| format!("Failed to parse cached phm_01_pab.json: {e}"))?;
    pab.rebuild_indices();

    let vanilla_paac = fs::read(cache_dir.join("fist_upper.paac"))
        .map_err(|e| format!("Failed to read cached fist_upper.paac: {e}"))?;
    let victim_donor_meta = fs::read(cache_dir.join("donor_metabin_victim.bin"))
        .map_err(|e| format!("Failed to read cached donor_metabin_victim.bin: {e}"))?;

    // Collect enabled definitions in canonical ascending state-hash order!
    let mut selected_defs: Vec<&BuiltinFinisherDef> = Vec::new();
    for def in BUILTIN_FINISHERS {
        if req.enabled_ids.iter().any(|id| id == def.id) {
            selected_defs.push(def);
        }
    }
    if selected_defs.is_empty() {
        return Err("No valid finishers matched enabledIds.".into());
    }

    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut specs: Vec<AdditiveFinisherSpec> = Vec::new();
    let mut enabled_names: Vec<String> = Vec::new();

    for def in &selected_defs {
        let clip = load_clip_file(def)?;
        enabled_names.push(clip.name.clone());

        let atk_base = format!("bks_finisher_{}", def.id);
        let vic_base = format!("abn_dam_bks_finisher_{}", def.id);

        let (atk_paa, atk_lod) = encode_custom_clip_pair(&clip.attacker, &pab)?;
        let (vic_paa, vic_lod) = encode_custom_clip_pair(&clip.victim, &pab)?;

        let atk_donor_meta = fs::read(cache_dir.join(def.donor_metabin_file))
            .map_err(|e| format!("Failed to read cached {}: {e}", def.donor_metabin_file))?;
        let atk_meta = patch_metabin_duration(&atk_donor_meta, clip.attacker.duration)?;
        let vic_meta = patch_metabin_duration(&victim_donor_meta, clip.victim.duration)?;

        files.push((
            format!("character/motion/1_pc/1_phm/{atk_base}.paa"),
            atk_paa,
        ));
        files.push((
            format!("character/motion/motion_lod__/1_pc/1_phm/{atk_base}_lod.paa"),
            atk_lod,
        ));
        files.push((
            format!("actionchart/bin__/animmeta/1_pc/1_phm/{atk_base}.paa_metabin"),
            atk_meta,
        ));

        files.push((
            format!("character/motion/1_pc/1_phm/{vic_base}.paa"),
            vic_paa,
        ));
        files.push((
            format!("character/motion/motion_lod__/1_pc/1_phm/{vic_base}_lod.paa"),
            vic_lod,
        ));
        files.push((
            format!("actionchart/bin__/animmeta/1_pc/1_phm/{vic_base}.paa_metabin"),
            vic_meta,
        ));

        specs.push(AdditiveFinisherSpec {
            id: def.id.into(),
            custom_state_hash: def.custom_state_hash,
            custom_paa_rel: format!("1_pc/1_phm/{atk_base}.paa"),
            donor_state_idx: def.donor_state_idx,
            donor_branch_idxs: def.donor_branch_idxs.to_vec(),
            parent_hooks: def.parent_hooks.to_vec(),
        });
    }

    // Build additive overlay fist_upper.paac (zero vanilla finishers removed/replaced!)
    let overlaid_paac = inject_additive_finishers(&vanilla_paac, &specs)?;
    files.push((
        "actionchart/bin__/upperaction/1_pc/1_phm/fist_upper.paac".into(),
        overlaid_paac,
    ));

    let mod_info = serde_json::json!({
        "name": mod_name,
        "type": "additive-unarmed-finishers",
        "additive": true,
        "replacesVanillaFinishers": false,
        "enabledFinishers": selected_defs.iter().map(|d| d.id).collect::<Vec<_>>(),
        "enabledNames": enabled_names,
    });
    files.push((
        "mod_info.json".into(),
        serde_json::to_vec_pretty(&mod_info)
            .map_err(|e| format!("Failed to serialize mod_info.json: {e}"))?,
    ));

    let file_count = files.len();
    let mut dmm_folder_out: Option<String> = None;
    let mut zip_path_out: Option<String> = None;

    if req.install_to_dmm {
        let base = dmm_dir.expect("checked above");
        let dest = base.join(&mod_name);
        if dest.exists() {
            fs::remove_dir_all(&dest)
                .map_err(|e| format!("Failed to clear old mod folder {}: {e}", dest.display()))?;
        }
        for (rel, data) in &files {
            let full = dest.join(rel);
            if let Some(parent) = full.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create folder {}: {e}", parent.display()))?;
            }
            fs::write(&full, data)
                .map_err(|e| format!("Failed to write {}: {e}", full.display()))?;
        }
        dmm_folder_out = Some(dest.to_string_lossy().into_owned());
    }

    if req.export_zip {
        let target: PathBuf = match &req.zip_output_path {
            Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
            _ => {
                fs::create_dir_all(exports_dir)
                    .map_err(|e| format!("Failed to create exports dir: {e}"))?;
                let stamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
                let slug = mod_name.replace(' ', "_");
                exports_dir.join(format!("{slug}_{stamp}.zip"))
            }
        };
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!("Failed to create zip parent dir {}: {e}", parent.display())
            })?;
        }
        let zf = File::create(&target)
            .map_err(|e| format!("Failed to create zip {}: {e}", target.display()))?;
        let mut zw = ZipWriter::new(zf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (rel, data) in &files {
            zw.start_file(format!("{mod_name}/{rel}"), opts)
                .map_err(|e| format!("Failed to add zip entry {rel}: {e}"))?;
            zw.write_all(data)
                .map_err(|e| format!("Failed to write zip entry {rel}: {e}"))?;
        }
        zw.finish()
            .map_err(|e| format!("Failed to finalize zip {}: {e}", target.display()))?;
        zip_path_out = Some(target.to_string_lossy().into_owned());
    }

    Ok(ExportFinishersResult {
        mod_name,
        enabled_count: selected_defs.len(),
        file_count,
        dmm_folder: dmm_folder_out,
        zip_path: zip_path_out,
    })
}
