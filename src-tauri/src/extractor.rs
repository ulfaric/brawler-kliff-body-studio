//! Full runtime asset extraction & template patching pipeline from the user's own
//! Crimson Desert installation (`0009/0.pamt` + `*.paz`). Zero bundled copyrighted assets.

use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use crate::dds::decode_dds;
use crate::metabin::validate_metabin;
use crate::paac::parse_fist_upper;
use crate::pab::parse_pab;
use crate::pabc::build_skeleton_and_base_pabcs;
use crate::pac::{extract_and_pack_meshes, push_aligned, MESH_DEFS};
use crate::pamt::PamtArchive;
use crate::settings::{CacheMeta, CACHE_VERSION};
use crate::steam::validate_game_dir;

pub const FIST_UPPER_PAAC_PATH: &str = "actionchart/bin__/upperaction/1_pc/1_phm/fist_upper.paac";
pub const DONOR_METABINS: &[(&str, &str)] = &[
    (
        "donor_metabin_punch.bin",
        "actionchart/bin__/animmeta/1_pc/1_phm/cd_phm_basic_01_01_grab_mount_stand_poundatt_handlr_002.paa_metabin",
    ),
    (
        "donor_metabin_victim.bin",
        "actionchart/bin__/animmeta/1_pc/1_phm/cd_phm_basic_00_00_abn_dam_cd_phm_basic_01_01_grab_mount_stand_poundatt_handlr_002.paa_metabin",
    ),
    (
        "donor_metabin_kick.bin",
        "actionchart/bin__/animmeta/1_pc/1_phm/cd_phm_basic_01_01_att_lk_phm_headlock_kneekick_02.paa_metabin",
    ),
    (
        "donor_metabin_stomp.bin",
        "actionchart/bin__/animmeta/1_pc/1_phm/cd_phm_basic_01_01_link_phm_jumpstepatt_elbowpress_00.paa_metabin",
    ),
    (
        "donor_metabin_grab.bin",
        "actionchart/bin__/animmeta/1_pc/1_phm/cd_phm_basic_01_01_att_nor_lk_move_mountto_threat_att_00.paa_metabin",
    ),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureMeta {
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub four_cc: String,
    pub mip: u32,
    pub offset: usize,
    pub byte_length: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TexturesMetaFile {
    pub total_bytes: usize,
    pub flip_v: bool,
    pub eye_apex_uv: [f64; 2],
    pub eye_apex_lum_direct: f64,
    pub eye_apex_lum_flip: f64,
    pub textures: BTreeMap<String, TextureMeta>,
}

const DDS_DEFS: &[(&str, &str, u32)] = &[
    ("nude_scalp", "phm_00_head_00_0001_01", 1),
    ("nude_scalp_n", "phm_00_head_01_0001_01_n", 1),
    ("nude_hand", "phm_00_nude_00_0001_hand", 1),
    ("nude_hand_n", "phm_00_nude_01_0001_hand_n", 1),
    ("nude_body", "phm_00_nude_00_0001", 1),
    ("nude_body_n", "phm_00_nude_01_0001_n", 1),
    ("head_myurdin", "phm_00_head_base_middle_0018", 1),
    ("head_myurdin_n", "phm_00_head_base_middle_0018_n", 1),
    ("head_kliff", "phm_00_head_0001_macduff", 1),
    ("head_kliff_n", "phm_00_head_0001_macduff_n", 1),
    ("eye", "phm_00_eye_ball_0001", 0),
    ("tooth", "phm_00_tooth_0001", 1),
    ("eyebrow", "phw_00_eyebrow_0001", 1),
    ("underwear_n", "phm_00_uw_00_0001_n", 0),
];

/// Patches `meshparam_example_kliff.xml` by emptying only `<ParamDesc Index="0" UIKey="Body">`
/// and `<ParamDesc Index="1" UIKey="Head">` while leaving `Index="2..6"` untouched.
pub fn patch_meshparam_example_kliff(raw_xml: &str) -> Result<String, String> {
    let re_ms = Regex::new(r"<MeshSet\b").unwrap();
    let re_idx0 =
        Regex::new(r#"(?s)(<ParamDesc\s+Index="0"\s+UIKey="Body"[^>]*>).*?(</ParamDesc>)"#)
            .unwrap();
    let re_idx1 =
        Regex::new(r#"(?s)(<ParamDesc\s+Index="1"\s+UIKey="Head"[^>]*>).*?(</ParamDesc>)"#)
            .unwrap();

    let orig_count = re_ms.find_iter(raw_xml).count();
    let step1 = re_idx0.replace(raw_xml, "$1\r\n\t$2");
    let patched = re_idx1.replace(&step1, "$1\r\n\t$2").into_owned();
    let patched_count = re_ms.find_iter(&patched).count();

    let chk0 = re_idx0.find(&patched).map(|m| m.as_str()).unwrap_or("");
    let chk1 = re_idx1.find(&patched).map(|m| m.as_str()).unwrap_or("");
    if chk0.is_empty() || chk1.is_empty() || re_ms.is_match(chk0) || re_ms.is_match(chk1) {
        return Err("Failed to empty ParamDesc Index=0/1 in meshparam_example_kliff.xml".into());
    }
    if patched_count + 4 != orig_count {
        return Err(format!(
            "Expected {} MeshSets after removing Body/Head (2+2), got {patched_count} (orig={orig_count})",
            orig_count.saturating_sub(4)
        ));
    }
    Ok(patched)
}

fn validate_eye_texture(dec: &crate::dds::DecodedDds) -> Result<(), String> {
    let expected_len = (dec.width as usize)
        .checked_mul(dec.height as usize)
        .and_then(|n| n.checked_mul(4))
        .unwrap_or(0);
    if dec.format != "RGBA8" || expected_len == 0 || dec.data.len() != expected_len {
        return Err("Eye texture must be RGBA8".into());
    }
    Ok(())
}

/// Builds `phm_00_nude_01_0003_macduff_mp1.prefab` (2,098 B, `_modelPropertyIndex = 1`).
fn build_mp1_prefab(pf0102: &[u8], pf0103mac: &[u8]) -> Result<Vec<u8>, String> {
    if pf0102.len() != 2098 || pf0103mac.len() != 2097 {
        return Err(format!(
            "Unexpected prefab lengths: pf0102={}, pf0103mac={}",
            pf0102.len(),
            pf0103mac.len()
        ));
    }
    let mut mp1 = pf0102.to_vec();
    mp1[6..14].copy_from_slice(&pf0103mac[6..14]);
    mp1[1758..1761].copy_from_slice(&pf0103mac[1758..1761]);
    mp1[1922..1925].copy_from_slice(&pf0103mac[1921..1924]);
    Ok(mp1)
}

pub fn extract_all<F>(
    raw_game_dir: &Path,
    cache_dir: &Path,
    mut on_progress: F,
) -> Result<CacheMeta, String>
where
    F: FnMut(u8, &str, &str),
{
    let game_dir = validate_game_dir(raw_game_dir)?;
    fs::create_dir_all(cache_dir).map_err(|e| {
        format!(
            "Failed to create cache directory {}: {e}",
            cache_dir.display()
        )
    })?;

    on_progress(
        5,
        "Indexing archive",
        "Parsing Crimson Desert 0009/0.pamt...",
    );
    let archive = PamtArchive::open(&game_dir)?;

    on_progress(
        15,
        "Reading skeleton & templates",
        &format!(
            "Indexed {} archive entries; loading .pab/.pabc/.prefab/.xml...",
            archive.entry_count()
        ),
    );
    let (pab_buf, _) = archive.read("phm_01", ".pab")?;
    let (base_pabc, _) = archive.read("phm_00_nude_00_0001", ".pabc")?;
    let (pom_pabc, _) = archive.read("pom_00_nude_01_0002", ".pabc")?;
    let (p03_vanilla_pabc, _) = archive.read("phm_00_nude_01_0003", ".pabc")?;
    let (head_myu_pabc, _) = archive.read("phm_00_head_00_0418", ".pabc")?;
    let (head_kli_pabc, _) = archive.read("phm_macduff_head_0001", ".pabc")?;
    let (pf0102, _) = archive.read("phm_00_nude_01_0002", ".prefab")?;
    let (pf0103mac, _) = archive.read("phm_00_nude_01_0003_macduff", ".prefab")?;
    let (raw_meshparam, _) = archive.read("meshparam_example_kliff", ".xml")?;

    on_progress(
        30,
        "Patching templates",
        "Building prefab and Barber-preserving XML templates...",
    );
    let mp1_prefab = build_mp1_prefab(&pf0102, &pf0103mac)?;
    let patched_meshparam = patch_meshparam_example_kliff(
        std::str::from_utf8(&raw_meshparam)
            .map_err(|e| format!("Invalid UTF-8 in meshparam_example_kliff.xml: {e}"))?,
    )?;

    // Invalidate any prior cache_meta.json immediately before the first cache
    // write so pre-write failures preserve a valid cache, while mid-write
    // failures never leave a mixed/corrupt cache marked ready.
    match fs::remove_file(cache_dir.join("cache_meta.json")) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "Failed to invalidate existing cache_meta.json: {e}"
            ));
        }
    }

    fs::write(
        cache_dir.join("phm_00_nude_01_0003_macduff_mp1.prefab"),
        &mp1_prefab,
    )
    .map_err(|e| format!("Write prefab failed: {e}"))?;
    fs::write(
        cache_dir.join("meshparam_example_kliff.xml"),
        patched_meshparam.as_bytes(),
    )
    .map_err(|e| format!("Write meshparam failed: {e}"))?;

    // Remove stale v1 Muskan cache files when re-extracting
    for stale in [
        "phm_00_nude_01_0003_base_muskan.pabc",
        "cd_m0001_00_muscan_head_0001.pac_xml",
        "cd_m0001_00_muscan_head_0002.prefabdata_xml",
    ] {
        let _ = fs::remove_file(cache_dir.join(stale));
    }

    on_progress(
        45,
        "Building 423-bone rig",
        "Resolving parent hierarchy and 2 native 1_phm templates...",
    );
    let skel_bundle = build_skeleton_and_base_pabcs(
        &pab_buf,
        &base_pabc,
        &pom_pabc,
        &p03_vanilla_pabc,
        &head_myu_pabc,
        &head_kli_pabc,
    )?;
    fs::write(
        cache_dir.join("phm_00_nude_01_0003_base_myurdin.pabc"),
        &skel_bundle.base_pabc_myurdin,
    )
    .map_err(|e| format!("Write myurdin base pabc failed: {e}"))?;
    fs::write(
        cache_dir.join("phm_00_nude_01_0003_base_kliff.pabc"),
        &skel_bundle.base_pabc_kliff,
    )
    .map_err(|e| format!("Write kliff base pabc failed: {e}"))?;
    let skel_json = serde_json::to_string(&skel_bundle.skeleton)
        .map_err(|e| format!("Serialize skeleton.json failed: {e}"))?;
    fs::write(cache_dir.join("skeleton.json"), skel_json.as_bytes())
        .map_err(|e| format!("Write skeleton.json failed: {e}"))?;

    let pab_skel = parse_pab(&pab_buf)?;
    let pab_json = serde_json::to_string(&pab_skel)
        .map_err(|e| format!("Serialize phm_01_pab.json failed: {e}"))?;
    fs::write(cache_dir.join("phm_01_pab.json"), pab_json.as_bytes())
        .map_err(|e| format!("Write phm_01_pab.json failed: {e}"))?;

    on_progress(
        52,
        "Extracting action templates",
        "Reading fist_upper.paac and donor metabins from 0010 (read-only)...",
    );
    let archive10 = PamtArchive::open_archive(&game_dir, "0010")?;
    let fist_paac = archive10.read_path(FIST_UPPER_PAAC_PATH)?;
    parse_fist_upper(&fist_paac)?;
    fs::write(cache_dir.join("fist_upper.paac"), &fist_paac)
        .map_err(|e| format!("Write fist_upper.paac failed: {e}"))?;
    for &(out_name, archive_path) in DONOR_METABINS {
        let data = archive10.read_path(archive_path)?;
        validate_metabin(&data)?;
        fs::write(cache_dir.join(out_name), &data)
            .map_err(|e| format!("Write {out_name} failed: {e}"))?;
    }

    on_progress(
        58,
        "Extracting 3D meshes",
        "Reading 9 native 1_phm character, head, eye, tooth & eyebrow .pac meshes...",
    );
    let mut pac_buffers: HashMap<&str, Vec<u8>> = HashMap::new();
    for &(_, pac_name, _) in MESH_DEFS {
        let (b, _) = archive.read(pac_name, ".pac")?;
        pac_buffers.insert(pac_name, b);
    }
    let packed_meshes = extract_and_pack_meshes(&pac_buffers, &skel_bundle.hash_to_bone_idx)?;
    fs::write(cache_dir.join("meshes.bin"), &packed_meshes.bin)
        .map_err(|e| format!("Write meshes.bin failed: {e}"))?;
    let meshes_meta_json = serde_json::to_string_pretty(&packed_meshes.meta)
        .map_err(|e| format!("Serialize meshes_meta.json failed: {e}"))?;
    fs::write(
        cache_dir.join("meshes_meta.json"),
        meshes_meta_json.as_bytes(),
    )
    .map_err(|e| format!("Write meshes_meta.json failed: {e}"))?;

    let mut tex_bin = Vec::with_capacity(22_000_000);
    let mut tex_meta_map = BTreeMap::new();
    let mut eye_data: Option<(u32, u32, Vec<u8>)> = None;

    for (i, &(key, file_no_ext, mip)) in DDS_DEFS.iter().enumerate() {
        let pct = 66 + ((i as u32 * 30) / DDS_DEFS.len() as u32) as u8;
        on_progress(
            pct,
            "Decoding textures",
            &format!(
                "Decoding {file_no_ext}.dds ({}/{})...",
                i + 1,
                DDS_DEFS.len()
            ),
        );
        let (raw, expected_decomp) = archive.read(file_no_ext, ".dds")?;
        let dec = decode_dds(&raw, mip, &format!("{file_no_ext}.dds"), expected_decomp)?;
        if key == "eye" {
            validate_eye_texture(&dec)?;
        }
        let offset = push_aligned(&mut tex_bin, &dec.data);
        tex_meta_map.insert(
            key.to_string(),
            TextureMeta {
                file: format!("{file_no_ext}.dds"),
                width: dec.width,
                height: dec.height,
                format: dec.format.to_string(),
                four_cc: dec.four_cc,
                mip,
                offset,
                byte_length: dec.data.len(),
            },
        );
        if key == "eye" {
            eye_data = Some((dec.width, dec.height, dec.data));
        }
    }

    // Verify UV V orientation on eye_left vs phm_00_eye_ball_0001.dds
    let (ew, eh, edata) = eye_data.ok_or_else(|| "Missing decoded eye texture".to_string())?;
    let mut min_z = f32::INFINITY;
    let mut apex_idx = 0usize;
    let eye_verts = packed_meshes.eye_left_pos.len() / 3;
    if eye_verts == 0 {
        return Err("Eye mesh is empty".into());
    }
    for i in 0..eye_verts {
        let z = packed_meshes.eye_left_pos[i * 3 + 2];
        if z < min_z {
            min_z = z;
            apex_idx = i;
        }
    }
    let au = packed_meshes.eye_left_uv[apex_idx * 2];
    let av = packed_meshes.eye_left_uv[apex_idx * 2 + 1];
    let sample_lum = |u: f32, v: f32| -> f64 {
        let uu = ((u % 1.0) + 1.0) % 1.0;
        let vv = ((v % 1.0) + 1.0) % 1.0;
        let px = ((uu * ew as f32).floor() as usize).min(ew as usize - 1);
        let py = ((vv * eh as f32).floor() as usize).min(eh as usize - 1);
        let off = (py * ew as usize + px) * 4;
        0.299 * edata[off] as f64 + 0.587 * edata[off + 1] as f64 + 0.114 * edata[off + 2] as f64
    };
    let lum_direct = sample_lum(au, av);
    let lum_flip = sample_lum(au, 1.0 - av);
    let flip_v = lum_flip < lum_direct;
    let round4 = |x: f64| (x * 10_000.0).round() / 10_000.0;
    let round2 = |x: f64| (x * 100.0).round() / 100.0;

    let textures_meta = TexturesMetaFile {
        total_bytes: tex_bin.len(),
        flip_v,
        eye_apex_uv: [round4(au as f64), round4(av as f64)],
        eye_apex_lum_direct: round2(lum_direct),
        eye_apex_lum_flip: round2(lum_flip),
        textures: tex_meta_map,
    };

    fs::write(cache_dir.join("textures.bin"), &tex_bin)
        .map_err(|e| format!("Write textures.bin failed: {e}"))?;
    let tex_meta_json = serde_json::to_string_pretty(&textures_meta)
        .map_err(|e| format!("Serialize textures_meta.json failed: {e}"))?;
    fs::write(
        cache_dir.join("textures_meta.json"),
        tex_meta_json.as_bytes(),
    )
    .map_err(|e| format!("Write textures_meta.json failed: {e}"))?;

    // Write cache_meta.json LAST so partial/interrupted extractions are never marked ready
    let meta = CacheMeta {
        cache_version: CACHE_VERSION,
        game_path: game_dir.to_string_lossy().into_owned(),
        extracted_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    let meta_json = serde_json::to_string_pretty(&meta)
        .map_err(|e| format!("Serialize cache_meta.json failed: {e}"))?;
    fs::write(cache_dir.join("cache_meta.json"), meta_json.as_bytes())
        .map_err(|e| format!("Write cache_meta.json failed: {e}"))?;

    on_progress(100, "Ready", "Game assets extracted and cached.");
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::validate_eye_texture;
    use crate::dds::DecodedDds;

    fn mk(width: u32, height: u32, format: &'static str, len: usize) -> DecodedDds {
        DecodedDds {
            width,
            height,
            format,
            four_cc: if format == "RGBA8" {
                "DXT1".into()
            } else {
                "BC5U".into()
            },
            data: vec![0u8; len],
        }
    }

    #[test]
    fn test_validate_eye_texture_checks_format_and_size() {
        assert!(validate_eye_texture(&mk(4, 4, "RGBA8", 64)).is_ok());

        let rg8 = validate_eye_texture(&mk(4, 4, "RG8", 32)).unwrap_err();
        assert!(rg8.contains("Eye texture must be RGBA8"));

        let zero = validate_eye_texture(&mk(0, 4, "RGBA8", 0)).unwrap_err();
        assert!(zero.contains("Eye texture must be RGBA8"));

        let trunc = validate_eye_texture(&mk(4, 4, "RGBA8", 60)).unwrap_err();
        assert!(trunc.contains("Eye texture must be RGBA8"));
    }
}
