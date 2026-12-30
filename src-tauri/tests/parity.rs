//! Integration & byte-exact parity tests against the local Crimson Desert installation
//! and golden reference files (if present on this host). Zero hardcoded game paths.

use std::fs;
use std::path::PathBuf;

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
        eprintln!("Skipping game-dependent parity test (Crimson Desert not detected on this host).");
        return;
    };

    let tmp = temp_dir("parity");
    let cache_dir = tmp.join("cache");
    let presets_dir = tmp.join("presets");
    let exports_dir = tmp.join("exports");
    let dmm_dir = tmp.join("dmm_mods");

    let mut last_pct = 0u8;
    let meta = extract_all(&game_dir, &cache_dir, |pct, _stage, _detail| {
        assert!(pct >= last_pct, "progress decreased: {pct} < {last_pct}");
        last_pct = pct;
    })
    .expect("extract_all failed");
    assert_eq!(last_pct, 100);
    assert!(is_cache_ready(&cache_dir));
    assert_eq!(PathBuf::from(&meta.game_path), game_dir);

    // Check skeleton stats & strict 87-bone allowlist
    let skel: SkeletonData =
        serde_json::from_str(&fs::read_to_string(cache_dir.join("skeleton.json")).unwrap()).unwrap();
    assert_eq!(skel.bone_count, 423);
    assert_eq!(skel.pom_bone_count, 411);
    assert_eq!(skel.parent_matches, 423);
    assert_eq!(skel.head_bone_count, 209);
    let allow_count = skel.bones.iter().filter(|b| allowed_axes_for_bone(b).is_some()).count();
    assert_eq!(allow_count, 87, "Expected exactly 87 whitelisted muscle-volume bones");

    // Check binary asset sizes
    assert_eq!(fs::metadata(cache_dir.join("meshes.bin")).unwrap().len(), 2_682_512);
    assert_eq!(fs::metadata(cache_dir.join("textures.bin")).unwrap().len(), 21_233_664);

    // Compare byte-for-byte against optional golden reference studio directory (via env var)
    if let Ok(ref_root_str) = std::env::var("BKS_GOLDEN_STUDIO_DIR") {
        let ref_root = PathBuf::from(ref_root_str);
        if ref_root.exists() {
            let ref_data = ref_root.join("data");
            for file in [
                "meshes.bin",
                "textures.bin",
                "meshparam_example_kliff.xml",
                "phm_00_nude_01_0003_macduff_mp1.prefab",
                "phm_00_nude_01_0003_base_myurdin.pabc",
                "phm_00_nude_01_0003_base_kliff.pabc",
                "phm_00_nude_01_0003_base_muskan.pabc",
                "cd_m0001_00_muscan_head_0001.pac_xml",
                "cd_m0001_00_muscan_head_0002.prefabdata_xml",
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
                    let first_diff = actual.iter().zip(expected.iter()).position(|(a, b)| a != b).unwrap_or(0);
                    let diff_count = actual.iter().zip(expected.iter()).filter(|(a, b)| a != b).count();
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

            let ref_dmm = std::env::var("BKS_GOLDEN_DMM_DIR").ok().map(PathBuf::from);
            for (vk, folder_name, expected_count) in [
                ("myurdin", "Brawler Kliff Custom - Myurdin Head", 7usize),
                ("kliff", "Brawler Kliff Custom - Kliff Head", 7usize),
                ("muskan", "Brawler Kliff Custom - Muskan Head", 9usize),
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
                        let mut rels = vec![
                            "character/appearance/1_pc/1_phm/cd_phm_macduff/cd_phm_macduff_00000.app_xml",
                            "character/descriptors/customizationmeta/meshparam_example_kliff.xml",
                            "character/bin__/prefab/1_pc/01_phm/nude/phm_00_nude_01_0003_macduff.prefab",
                            "character/prefab/1_pc/01_phm/nude/phm_00_nude_01_0003_macduff.prefabdata_xml",
                            "character/binary/skeletonvariation/1_pc/1_phm/nude/phm_00_nude_01_0003.pabc",
                        ];
                        if vk == "muskan" {
                            rels.push("character/prefab/2_mon/cd_m0001_00_twofeet/cd_m0001_00_muscan/cd_m0001_00_muscan_head_0002.prefabdata_xml");
                            rels.push("character/modelproperty/2_mon/cd_m0001_00_twofeet/cd_m0001_00_muscan/cd_m0001_00_muscan_head_0001.pac_xml");
                        }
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

    let _ = fs::remove_dir_all(&tmp);
}
