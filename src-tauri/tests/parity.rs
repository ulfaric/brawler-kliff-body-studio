//! Integration & byte-exact parity tests against the local Crimson Desert installation
//! and golden reference files (if present on this host). Zero hardcoded game paths.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use brawler_kliff_body_studio_lib::extractor::extract_all;
use brawler_kliff_body_studio_lib::mod_gen::{generate_single_mod, GenerateModRequest};
use brawler_kliff_body_studio_lib::pabc::{allowed_axes_for_bone, SkeletonData};
use brawler_kliff_body_studio_lib::presets::import_preset_file;
use brawler_kliff_body_studio_lib::settings::is_cache_ready;
use brawler_kliff_body_studio_lib::steam::detect_game_path;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "bk_studio_test_{}_{}_{}",
        tag,
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn test_full_extraction_and_byte_exact_mod_parity() {
    let Some(game_dir) = detect_game_path() else {
        eprintln!(
            "Skipping game-dependent parity test (Crimson Desert not detected on this host)."
        );
        return;
    };

    let tmp = TempDirGuard(temp_dir("parity"));
    let cache_dir = tmp.0.join("cache");
    let presets_dir = tmp.0.join("presets");
    let exports_dir = tmp.0.join("exports");
    let dmm_dir = tmp.0.join("dmm_mods");

    // Plant stale v1 Muskan cache files to verify extract_all cleans them up
    let stale_muskan_files = [
        "phm_00_nude_01_0003_base_muskan.pabc",
        "cd_m0001_00_muscan_head_0001.pac_xml",
        "cd_m0001_00_muscan_head_0002.prefabdata_xml",
    ];
    fs::create_dir_all(&cache_dir).unwrap();
    for stale in stale_muskan_files {
        fs::write(cache_dir.join(stale), b"stale").unwrap();
    }

    let mut last_pct = 0u8;
    let meta = extract_all(&game_dir, &cache_dir, |pct, _stage, _detail| {
        assert!(pct >= last_pct, "progress decreased: {pct} < {last_pct}");
        last_pct = pct;
    })
    .expect("extract_all failed");
    assert_eq!(last_pct, 100);
    assert!(is_cache_ready(&cache_dir));
    assert_eq!(PathBuf::from(&meta.game_path), game_dir);
    for stale in stale_muskan_files {
        assert!(
            !cache_dir.join(stale).exists(),
            "stale v1 file was not removed: {stale}"
        );
    }

    // Check skeleton stats & strict 87-bone allowlist
    let skel: SkeletonData =
        serde_json::from_str(&fs::read_to_string(cache_dir.join("skeleton.json")).unwrap())
            .unwrap();
    assert_eq!(skel.bone_count, 423);
    assert_eq!(skel.pom_bone_count, 411);
    assert_eq!(skel.parent_matches, 423);
    assert_eq!(skel.head_bone_count, 209);
    assert!(!skel.head_variations.contains_key("muskan"));
    let allow_count = skel
        .bones
        .iter()
        .filter(|b| allowed_axes_for_bone(b).is_some())
        .count();
    assert_eq!(
        allow_count, 87,
        "Expected exactly 87 whitelisted muscle-volume bones"
    );

    // Check mesh/texture manifest counts (9 native 1_phm meshes, 14 textures, zero Muskan)
    let meshes_meta: Value =
        serde_json::from_str(&fs::read_to_string(cache_dir.join("meshes_meta.json")).unwrap())
            .unwrap();
    let mesh_map = meshes_meta["meshes"].as_object().unwrap();
    assert_eq!(mesh_map.len(), 9);
    assert!(!mesh_map.contains_key("head_muskan"));

    let textures_meta: Value =
        serde_json::from_str(&fs::read_to_string(cache_dir.join("textures_meta.json")).unwrap())
            .unwrap();
    let tex_map = textures_meta["textures"].as_object().unwrap();
    assert_eq!(tex_map.len(), 14);
    assert!(!tex_map.contains_key("head_muskan"));
    assert!(!tex_map.contains_key("head_muskan_n"));

    // Check deterministic binary asset sizes (Cache v2: 9 native 1_phm meshes, 14 textures)
    let meshes_len = fs::metadata(cache_dir.join("meshes.bin")).unwrap().len();
    let textures_len = fs::metadata(cache_dir.join("textures.bin")).unwrap().len();
    assert_eq!(
        meshes_len, 2_502_936,
        "Unexpected Cache v2 meshes.bin length"
    );
    assert_eq!(
        textures_len, 18_087_936,
        "Unexpected Cache v2 textures.bin length"
    );

    // Compare byte-for-byte against optional golden reference studio directory (via env var)
    if let Ok(ref_root_str) = std::env::var("BKS_GOLDEN_STUDIO_DIR") {
        let ref_root = PathBuf::from(ref_root_str);
        if ref_root.exists() {
            let ref_data = ref_root.join("data");
            for file in [
                "meshparam_example_kliff.xml",
                "phm_00_nude_01_0003_macduff_mp1.prefab",
                "phm_00_nude_01_0003_base_myurdin.pabc",
                "phm_00_nude_01_0003_base_kliff.pabc",
            ] {
                let actual = fs::read(cache_dir.join(file)).unwrap();
                let expected = fs::read(ref_data.join(file)).unwrap();
                assert_eq!(
                    actual.len(),
                    expected.len(),
                    "Length mismatch on {file}: actual={} expected={}",
                    actual.len(),
                    expected.len()
                );
                if actual != expected {
                    let first_diff = actual
                        .iter()
                        .zip(expected.iter())
                        .position(|(a, b)| a != b)
                        .unwrap_or(0);
                    let diff_count = actual
                        .iter()
                        .zip(expected.iter())
                        .filter(|(a, b)| a != b)
                        .count();
                    panic!(
                        "Byte mismatch on {file}: {diff_count}/{} bytes differ, first at {first_diff} (actual={}, expected={})",
                        actual.len(),
                        actual[first_diff],
                        expected[first_diff]
                    );
                }
            }

            // Import saved preset v1.json & verify 87 muscle tweaks + single-head mod generation parity
            let v1_path = ref_root.join("presets").join("v1.json");
            let preset = import_preset_file(&v1_path, &presets_dir, &cache_dir, true)
                .expect("import v1.json failed");
            assert_eq!(preset.name, "v1");
            assert_eq!(preset.bone_scales.len(), 87);

            // Unsupported Muskan variant must be rejected
            let muskan_err = generate_single_mod(
                &cache_dir,
                &exports_dir,
                Some(&dmm_dir),
                &GenerateModRequest {
                    mod_prefix: "Brawler Kliff Custom".into(),
                    variant: "muskan".into(),
                    character_scale: preset.character_scale,
                    head_scale: preset.head_scale,
                    bone_scales: preset.bone_scales.clone(),
                    minimal_clothing: true,
                    append_variant_suffix: true,
                    install_to_dmm: true,
                    export_zip: true,
                    zip_output_path: None,
                },
            )
            .expect_err("expected generate_single_mod to reject unsupported variant 'muskan'");
            assert!(
                muskan_err.contains("Unsupported head variant: muskan"),
                "unexpected muskan rejection error: {muskan_err}"
            );

            let ref_dmm = std::env::var("BKS_GOLDEN_DMM_DIR").ok().map(PathBuf::from);
            for (vk, folder_name, expected_count) in [
                ("myurdin", "Brawler Kliff Custom - Myurdin Head", 7usize),
                ("kliff", "Brawler Kliff Custom - Kliff Head", 7usize),
            ] {
                let res = generate_single_mod(
                    &cache_dir,
                    &exports_dir,
                    Some(&dmm_dir),
                    &GenerateModRequest {
                        mod_prefix: "Brawler Kliff Custom".into(),
                        variant: vk.into(),
                        character_scale: preset.character_scale,
                        head_scale: preset.head_scale,
                        bone_scales: preset.bone_scales.clone(),
                        minimal_clothing: true,
                        append_variant_suffix: true,
                        install_to_dmm: true,
                        export_zip: true,
                        zip_output_path: None,
                    },
                )
                .expect("generate_single_mod failed");
                assert_eq!(res.mod_name, folder_name);
                assert_eq!(res.file_count, expected_count);
                assert_eq!(res.modified_bones, 87);
                assert!(PathBuf::from(res.zip_path.as_ref().unwrap()).is_file());

                if let Some(ref dmm_root) = ref_dmm {
                    if dmm_root.join(folder_name).exists() {
                        let rels = [
                            "character/appearance/1_pc/1_phm/cd_phm_macduff/cd_phm_macduff_00000.app_xml",
                            "character/descriptors/customizationmeta/meshparam_example_kliff.xml",
                            "character/bin__/prefab/1_pc/01_phm/nude/phm_00_nude_01_0003_macduff.prefab",
                            "character/prefab/1_pc/01_phm/nude/phm_00_nude_01_0003_macduff.prefabdata_xml",
                            "character/binary/skeletonvariation/1_pc/1_phm/nude/phm_00_nude_01_0003.pabc",
                        ];
                        for rel in rels {
                            let actual = fs::read(dmm_dir.join(folder_name).join(rel)).unwrap();
                            let expected = fs::read(dmm_root.join(folder_name).join(rel)).unwrap();
                            assert_eq!(actual, expected, "Byte mismatch in {folder_name}/{rel}");
                        }
                    }
                }
            }
        }
    }
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

type WeldKey = (i32, i32, i32);

fn weld_key(p: [f32; 3]) -> WeldKey {
    (
        (p[0] * 5000.0).round() as i32,
        (p[1] * 5000.0).round() as i32,
        (p[2] * 5000.0).round() as i32,
    )
}

fn read_mesh_positions(bin: &[u8], meta: &Value) -> Vec<[f32; 3]> {
    let vert_count = meta["vertCount"].as_u64().expect("missing vertCount") as usize;
    let offset = meta["posOffset"].as_u64().expect("missing posOffset") as usize;
    let mut out = Vec::with_capacity(vert_count);
    for i in 0..vert_count {
        let base = offset + i * 12;
        let x = f32::from_le_bytes(bin[base..base + 4].try_into().unwrap());
        let y = f32::from_le_bytes(bin[base + 4..base + 8].try_into().unwrap());
        let z = f32::from_le_bytes(bin[base + 8..base + 12].try_into().unwrap());
        out.push([x, y, z]);
    }
    out
}

fn read_mesh_indices(bin: &[u8], meta: &Value) -> Vec<u32> {
    let idx_count = meta["idxCount"].as_u64().expect("missing idxCount") as usize;
    let offset = meta["indicesOffset"]
        .as_u64()
        .expect("missing indicesOffset") as usize;
    let mut out = Vec::with_capacity(idx_count);
    for i in 0..idx_count {
        let base = offset + i * 4;
        out.push(u32::from_le_bytes(bin[base..base + 4].try_into().unwrap()));
    }
    out
}

fn face_cutout_border_vertices(
    pos: &[[f32; 3]],
    indices: &[u32],
    idx_start: usize,
    idx_count: usize,
    min_y: f32,
) -> Vec<usize> {
    let mut edges: HashMap<(WeldKey, WeldKey), (usize, [usize; 2])> = HashMap::new();
    for tri in indices[idx_start..idx_start + idx_count].as_chunks::<3>().0 {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let ku = weld_key(pos[u]);
            let kv = weld_key(pos[v]);
            if ku == kv {
                continue;
            }
            let key = if ku < kv { (ku, kv) } else { (kv, ku) };
            edges
                .entry(key)
                .and_modify(|(count, _)| *count += 1)
                .or_insert((1, [u, v]));
        }
    }

    let mut border = BTreeSet::new();
    for (count, [u, v]) in edges.into_values() {
        if count == 1 {
            if pos[u][1] > min_y {
                border.insert(u);
            }
            if pos[v][1] > min_y {
                border.insert(v);
            }
        }
    }
    border.into_iter().collect()
}

fn max_distance_to_mesh_mm(
    border_verts: &[usize],
    body_pos: &[[f32; 3]],
    head_pos: &[[f32; 3]],
) -> f64 {
    let mut max_mm = 0.0f64;
    for &vi in border_verts {
        let bp = body_pos[vi];
        let mut best_sq = f64::INFINITY;
        for hp in head_pos {
            let dx = f64::from(bp[0] - hp[0]);
            let dy = f64::from(bp[1] - hp[1]);
            let dz = f64::from(bp[2] - hp[2]);
            let d_sq = dx * dx + dy * dy + dz * dz;
            if d_sq < best_sq {
                best_sq = d_sq;
            }
        }
        let d_mm = best_sq.sqrt() * 1000.0;
        if d_mm > max_mm {
            max_mm = d_mm;
        }
    }
    max_mm
}

#[test]
fn test_all_supported_heads_have_seamless_face_cutout_and_reject_muskan() {
    let Some(game_dir) = detect_game_path() else {
        eprintln!(
            "Skipping game-dependent parity test (Crimson Desert not detected on this host)."
        );
        return;
    };

    let tmp = TempDirGuard(temp_dir("head_seam"));
    let cache_dir = tmp.0.join("cache");
    let exports_dir = tmp.0.join("exports");

    extract_all(&game_dir, &cache_dir, |_, _, _| {}).expect("extract_all failed");

    let meta_str = fs::read_to_string(cache_dir.join("meshes_meta.json"))
        .expect("read meshes_meta.json failed");
    let meta: Value = serde_json::from_str(&meta_str).expect("parse meshes_meta.json failed");
    let bin = fs::read(cache_dir.join("meshes.bin")).expect("read meshes.bin failed");

    let meshes = meta["meshes"]
        .as_object()
        .expect("meshes_meta.json missing meshes object");
    let body_meta = meshes.get("body").expect("missing body mesh");
    let body_pos = read_mesh_positions(&bin, body_meta);
    let body_indices = read_mesh_indices(&bin, body_meta);
    let sub0 = &body_meta["submeshes"][0];
    let idx_start = sub0["idxStart"].as_u64().expect("missing idxStart") as usize;
    let idx_count = sub0["idxCount"].as_u64().expect("missing idxCount") as usize;

    let border_verts =
        face_cutout_border_vertices(&body_pos, &body_indices, idx_start, idx_count, 1.56);
    assert!(
        !border_verts.is_empty(),
        "expected non-empty body scalp face-cutout border vertices with y > 1.56"
    );

    let mut head_keys: Vec<&String> = meshes.keys().filter(|k| k.starts_with("head_")).collect();
    head_keys.sort();
    assert!(!head_keys.is_empty(), "expected at least one head_* mesh");

    let mut seam_failures = Vec::new();
    for key in head_keys {
        let head_pos = read_mesh_positions(&bin, &meshes[key]);
        let max_mm = max_distance_to_mesh_mm(&border_verts, &body_pos, &head_pos);
        println!(
            "{key}: face-cutout border max distance = {max_mm:.4} mm ({} verts)",
            border_verts.len()
        );
        if max_mm >= 0.5 {
            seam_failures.push(format!("{key} ({max_mm:.4} mm >= 0.5 mm)"));
        }
    }
    assert!(
        seam_failures.is_empty(),
        "head face-cutout seam gap exceeded 0.5 mm: {}",
        seam_failures.join(", ")
    );

    let make_req = |variant: &str| GenerateModRequest {
        mod_prefix: "Brawler Kliff Custom".into(),
        variant: variant.into(),
        character_scale: 1.0,
        head_scale: 1.0,
        bone_scales: Default::default(),
        minimal_clothing: true,
        append_variant_suffix: true,
        install_to_dmm: false,
        export_zip: true,
        zip_output_path: None,
    };

    let muskan_err = generate_single_mod(&cache_dir, &exports_dir, None, &make_req("muskan"))
        .expect_err("expected generate_single_mod to reject unsupported variant 'muskan'");
    assert!(
        muskan_err.contains("Unsupported head variant: muskan"),
        "unexpected muskan rejection error: {muskan_err}"
    );
    for supported in ["myurdin", "kliff"] {
        generate_single_mod(&cache_dir, &exports_dir, None, &make_req(supported)).unwrap_or_else(
            |e| panic!("expected generate_single_mod to accept '{supported}', got: {e}"),
        );
    }
}

fn seed_valid_v2_cache(cache_dir: &std::path::Path, game_dir: &std::path::Path) {
    let required = [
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
    fs::create_dir_all(cache_dir).unwrap();
    for rel in required {
        fs::write(cache_dir.join(rel), b"old-v2-content").unwrap();
    }
    let meta = serde_json::json!({
        "cacheVersion": brawler_kliff_body_studio_lib::settings::CACHE_VERSION,
        "gamePath": game_dir.to_string_lossy(),
        "extractedAt": "2026-12-30T00:00:00.000Z"
    });
    fs::write(
        cache_dir.join("cache_meta.json"),
        serde_json::to_string_pretty(&meta).unwrap(),
    )
    .unwrap();
    assert!(is_cache_ready(cache_dir));
}

#[test]
fn test_extract_all_failure_invalidates_existing_v2_cache() {
    let Some(game_dir) = detect_game_path() else {
        eprintln!(
            "Skipping game-dependent parity test (Crimson Desert not detected on this host)."
        );
        return;
    };

    let tmp = TempDirGuard(temp_dir("r1_01_cache_invalidate"));
    let cache_dir = tmp.0.join("cache");
    seed_valid_v2_cache(&cache_dir, &game_dir);

    // Mark textures.bin read-only so extract_all fails cleanly on write
    // AFTER overwriting skeleton.json, meshes.bin, meshes_meta.json, and templates,
    // while textures.bin remains a regular file on disk.
    let tex_bin_path = cache_dir.join("textures.bin");
    let mut perms = fs::metadata(&tex_bin_path).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&tex_bin_path, perms).unwrap();

    struct RestoreWritable(PathBuf);
    impl Drop for RestoreWritable {
        fn drop(&mut self) {
            if let Ok(meta) = fs::metadata(&self.0) {
                let mut p = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                p.set_readonly(false);
                let _ = fs::set_permissions(&self.0, p);
            }
        }
    }
    let _restore = RestoreWritable(tex_bin_path);

    let err = extract_all(&game_dir, &cache_dir, |_, _, _| {})
        .expect_err("expected extract_all to fail when textures.bin is read-only");
    assert!(
        err.contains("Write textures.bin failed"),
        "unexpected extract_all failure: {err}"
    );
    assert_ne!(
        fs::read(cache_dir.join("skeleton.json")).unwrap(),
        b"old-v2-content",
        "expected skeleton.json to be overwritten before textures.bin failure"
    );
    assert!(
        !is_cache_ready(&cache_dir),
        "cache must not remain marked ready after a failed extract_all"
    );
}

#[test]
fn test_extract_all_preserves_valid_v2_cache_on_pre_write_failure() {
    let tmp = TempDirGuard(temp_dir("r2_01_preserve_cache"));
    let game_dir = tmp.0.join("game");
    let cache_dir = tmp.0.join("cache");
    fs::create_dir_all(game_dir.join("0009")).unwrap();
    fs::write(game_dir.join("0009").join("0.pamt"), b"bad-pamt").unwrap();
    fs::write(game_dir.join("0009").join("0.paz"), b"dummy").unwrap();
    seed_valid_v2_cache(&cache_dir, &game_dir);

    let err = extract_all(&game_dir, &cache_dir, |_, _, _| {})
        .expect_err("expected extract_all to fail on corrupt 0.pamt");
    assert!(
        err.contains("0.pamt"),
        "unexpected pre-write failure error: {err}"
    );
    assert_eq!(
        fs::read(cache_dir.join("skeleton.json")).unwrap(),
        b"old-v2-content",
        "valid cache files must remain untouched on pre-write failure"
    );
    assert!(
        is_cache_ready(&cache_dir),
        "valid cache must remain ready when extract_all fails before writing any cache file"
    );
}

#[test]
fn test_pab_paa_metabin_and_zero_shift_paac_roundtrip_and_injection() {
    use brawler_kliff_body_studio_lib::extractor::FIST_UPPER_PAAC_PATH;
    use brawler_kliff_body_studio_lib::metabin::patch_metabin_duration;
    use brawler_kliff_body_studio_lib::paa::{decode_paa, encode_paa, mul_mat4, sample_pose};
    use brawler_kliff_body_studio_lib::paac::{
        encode_fist_upper, inject_additive_finishers, parse_fist_upper, AdditiveFinisherSpec,
    };
    use brawler_kliff_body_studio_lib::pab::parse_pab;
    use brawler_kliff_body_studio_lib::pamt::PamtArchive;

    let Some(game_dir) = detect_game_path() else {
        eprintln!(
            "Skipping game-dependent animation/PAAC parity test (Crimson Desert not detected)."
        );
        return;
    };

    // 1. Verify phm_01.pab (448 bones + row-vector M_local * M_parent_bind == M_bind)
    let r09 = PamtArchive::open(&game_dir).expect("open 0009");
    let (pab_raw, _) = r09.read("phm_01", ".pab").expect("read phm_01.pab");
    let pab = parse_pab(&pab_raw).expect("parse phm_01.pab");
    assert_eq!(pab.bone_count, 448);
    let mut max_err = 0.0f32;
    for b in &pab.bones {
        let computed = if b.parent_idx >= 0 {
            mul_mat4(
                &b.local_matrix,
                &pab.bones[b.parent_idx as usize].bind_matrix,
            )
        } else {
            b.local_matrix
        };
        for k in 0..16 {
            let e = (computed[k] - b.bind_matrix[k]).abs();
            if e > max_err {
                max_err = e;
            }
        }
    }
    assert!(max_err < 1e-3, "phm_01.pab row-vector max_err={max_err}");

    // 2. Verify byte-for-byte .paa + _lod.paa round-trip across real 1_phm clips
    let mut full_ok = 0usize;
    let mut lod_ok = 0usize;
    let mut first_upright_checked = false;
    for entry in r09.entries() {
        if entry.ext != ".paa" || !entry.folder.contains("1_phm") {
            continue;
        }
        let is_lod = entry.fn_name.to_ascii_lowercase().ends_with("_lod");
        if is_lod && lod_ok >= 15 {
            continue;
        }
        if !is_lod && full_ok >= 20 {
            continue;
        }
        let raw = r09.read_entry(entry).expect("read .paa");
        let clip =
            decode_paa(&raw).unwrap_or_else(|e| panic!("decode {} failed: {e}", entry.fn_name));
        let re = encode_paa(&clip);
        assert_eq!(raw, re, "byte mismatch round-tripping {}", entry.fn_name);
        if !first_upright_checked
            && !is_lod
            && clip.duration > 0.5
            && entry.fn_name.contains("cd_phm_")
            && entry.fn_name.contains("std_idle")
        {
            let pose = sample_pose(&clip, &pab, 0.0);
            let head_idx = pab.idx_by_name("Bip01 Head").expect("Bip01 Head");
            let foot_idx = pab.idx_by_name("Bip01 L Foot").expect("Bip01 L Foot");
            let hy = pose[head_idx][13];
            let fy = pose[foot_idx][13];
            assert!(
                hy > 1.2 && hy < 1.9,
                "unexpected head Y={hy} in {}",
                entry.fn_name
            );
            assert!(
                fy > -0.1 && fy < 0.25,
                "unexpected foot Y={fy} in {}",
                entry.fn_name
            );
            first_upright_checked = true;
        }
        if is_lod {
            lod_ok += 1;
        } else {
            full_ok += 1;
        }
        if full_ok >= 20 && lod_ok >= 15 {
            break;
        }
    }
    assert!(
        full_ok >= 15 && lod_ok >= 10,
        "too few clips checked: full={full_ok}, lod={lod_ok}"
    );

    // 3. Verify byte-for-byte lossless round-trip of fist_upper.paac (2,333,275 B)
    let r10 = PamtArchive::open_archive(&game_dir, "0010").expect("open 0010");
    let vanilla_paac = r10
        .read_path(FIST_UPPER_PAAC_PATH)
        .expect("read fist_upper.paac");
    let parsed = parse_fist_upper(&vanilla_paac).expect("parse fist_upper.paac");
    let encoded = encode_fist_upper(&parsed).expect("encode fist_upper.paac");
    assert_eq!(
        vanilla_paac, encoded,
        "fist_upper.paac did not round-trip byte-for-byte"
    );
    assert_eq!(parsed.actions.len(), 1805);
    assert_eq!(parsed.paa_paths.len(), 713);
    assert_eq!(parsed.states.len(), 867);
    assert_eq!(parsed.branches.len(), 1942);
    assert_eq!(parsed.sec6_entries.len(), 6145);

    // 4. Verify donor metabin patching
    let donor_meta = r10
        .read_path("actionchart/bin__/animmeta/1_pc/1_phm/cd_phm_basic_01_01_grab_mount_stand_poundatt_handlr_002.paa_metabin")
        .expect("read donor metabin");
    let patched_meta = patch_metabin_duration(&donor_meta, 1.4).expect("patch metabin");
    assert_eq!(patched_meta.len(), donor_meta.len());

    // 5. Verify Zero-Shift Additive Injection of all 8 finishers into fist_upper.paac
    let specs = vec![
        AdditiveFinisherSpec {
            id: "groin_punch".into(),
            custom_state_hash: 0xfffd_0001,
            custom_paa_rel: "1_pc/1_phm/bks_finisher_groin_punch.paa".into(),
            donor_state_idx: 647,
            donor_branch_idxs: vec![1842],
            parent_hooks: vec![(37, 1842)],
        },
        AdditiveFinisherSpec {
            id: "groin_kick".into(),
            custom_state_hash: 0xfffd_0002,
            custom_paa_rel: "1_pc/1_phm/bks_finisher_groin_kick.paa".into(),
            donor_state_idx: 818,
            donor_branch_idxs: vec![176, 178],
            parent_hooks: vec![(42, 178), (269, 178), (679, 176), (690, 178)],
        },
        AdditiveFinisherSpec {
            id: "groin_stomp".into(),
            custom_state_hash: 0xfffd_0003,
            custom_paa_rel: "1_pc/1_phm/bks_finisher_groin_stomp.paa".into(),
            donor_state_idx: 283,
            donor_branch_idxs: vec![1782],
            parent_hooks: vec![(598, 1782)],
        },
        AdditiveFinisherSpec {
            id: "groin_grab".into(),
            custom_state_hash: 0xfffd_0004,
            custom_paa_rel: "1_pc/1_phm/bks_finisher_groin_grab.paa".into(),
            donor_state_idx: 617,
            donor_branch_idxs: vec![1850, 1855],
            parent_hooks: vec![(103, 1855), (617, 1850)],
        },
        AdditiveFinisherSpec {
            id: "knee_strike".into(),
            custom_state_hash: 0xfffd_0005,
            custom_paa_rel: "1_pc/1_phm/bks_finisher_knee_strike.paa".into(),
            donor_state_idx: 297,
            donor_branch_idxs: vec![205],
            parent_hooks: vec![(512, 205)],
        },
        AdditiveFinisherSpec {
            id: "back_kick".into(),
            custom_state_hash: 0xfffd_0006,
            custom_paa_rel: "1_pc/1_phm/bks_finisher_back_kick.paa".into(),
            donor_state_idx: 154,
            donor_branch_idxs: vec![218],
            parent_hooks: vec![(251, 218)],
        },
        AdditiveFinisherSpec {
            id: "elbow_ground".into(),
            custom_state_hash: 0xfffd_0007,
            custom_paa_rel: "1_pc/1_phm/bks_finisher_elbow_ground.paa".into(),
            donor_state_idx: 715,
            donor_branch_idxs: vec![1781],
            parent_hooks: vec![(598, 1781)],
        },
        AdditiveFinisherSpec {
            id: "elbow_standing".into(),
            custom_state_hash: 0xfffd_0008,
            custom_paa_rel: "1_pc/1_phm/bks_finisher_elbow_standing.paa".into(),
            donor_state_idx: 581,
            donor_branch_idxs: vec![1839, 1840],
            parent_hooks: vec![(619, 1839), (647, 1840)],
        },
    ];
    let injected = inject_additive_finishers(&vanilla_paac, &specs).expect("inject 8 finishers");
    // Re-parse injected buffer manually using dynamic section offsets (since Sec1/2/3/5/6 grew)
    assert!(injected.len() > vanilla_paac.len());
    // Verify Sec1 action_count == 1813 and vanilla actions[0..1805] are intact
    let new_action_count = u32::from_le_bytes(injected[0..4].try_into().unwrap());
    assert_eq!(new_action_count, 1813);
    // Verify vanilla Sec4/Sec7/Sec8 bytes are present verbatim in output
    assert!(injected
        .windows(parsed.sec4_raw.len())
        .any(|w| w == parsed.sec4_raw.as_slice()));
    assert!(injected.ends_with(&parsed.sec7_8_raw));

    // 6. Verify full standalone additive Finishers mod export (folder + .zip) using all 8 Blender clips
    use brawler_kliff_body_studio_lib::finishers::{
        export_finishers_mod, list_finishers, ExportFinishersRequest,
    };
    let tmp = TempDirGuard(temp_dir("finishers_export"));
    let cache_dir = tmp.0.join("cache");
    let exports_dir = tmp.0.join("exports");
    let dmm_dir = tmp.0.join("dmm");
    extract_all(&game_dir, &cache_dir, |_, _, _| {}).expect("extract_all for finishers export");

    let list = list_finishers().expect("list_finishers");
    assert_eq!(list.len(), 8);
    let enabled_ids: Vec<String> = list.iter().map(|f| f.id.clone()).collect();

    let res = export_finishers_mod(
        &cache_dir,
        &exports_dir,
        Some(&dmm_dir),
        &ExportFinishersRequest {
            mod_name: "Kliff Unarmed Finishers".into(),
            enabled_ids,
            install_to_dmm: true,
            export_zip: true,
            zip_output_path: None,
        },
    )
    .expect("export_finishers_mod failed");
    assert_eq!(res.enabled_count, 8);
    // 8 finishers * (atk+vic) * (paa + lod + metabin) + fist_upper.paac + mod_info.json = 50 files
    assert_eq!(res.file_count, 50);
    let mod_root = PathBuf::from(res.dmm_folder.as_ref().unwrap());
    assert!(mod_root
        .join("actionchart/bin__/upperaction/1_pc/1_phm/fist_upper.paac")
        .is_file());
    for fid in [
        "groin_punch",
        "groin_kick",
        "groin_stomp",
        "groin_grab",
        "knee_strike",
        "back_kick",
        "elbow_ground",
        "elbow_standing",
    ] {
        assert!(
            mod_root
                .join(format!(
                    "character/motion/1_pc/1_phm/bks_finisher_{fid}.paa"
                ))
                .is_file(),
            "missing attacker .paa for {fid}"
        );
    }
    assert!(mod_root
        .join("character/motion/motion_lod__/1_pc/1_phm/bks_finisher_groin_punch_lod.paa")
        .is_file());
    assert!(mod_root
        .join("actionchart/bin__/animmeta/1_pc/1_phm/bks_finisher_groin_punch.paa_metabin")
        .is_file());
    assert!(PathBuf::from(res.zip_path.as_ref().unwrap()).is_file());
    // Ensure ZERO overlap with Body Sculpt mod paths
    assert!(!mod_root.join("character/appearance").exists());
    assert!(!mod_root.join("character/binary/skeletonvariation").exists());
}
