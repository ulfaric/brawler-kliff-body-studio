//! Single-head Kliff-only mod builder (DMM folder and/or standalone `.zip`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::pabc::{build_custom_pabc, clamp_scale, SkeletonData};

const CUSTOM_PREFABDATA_XML: &str = "\
<NudePrefabData>
\t<SkeletonName FileName=\"1_pc/1_phm/PHM_01.pab\"/>
\t<SkeletonVariationName FileName=\"1_pc/1_phm/nude/PHM_00_Nude_01_0003.pabc\"/>
\t<RagdollName FileName=\"1_pc/1_phm/Macduff.hkt\"/>
\t<AnimationConstraintName FileName=\"1_pc/1_phm/PHM_01.papr\"/>
</NudePrefabData>
";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateModRequest {
    pub mod_prefix: String,
    /// Single head variant ONLY: "myurdin" | "kliff"
    pub variant: String,
    pub character_scale: f64,
    pub head_scale: f64,
    #[serde(default)]
    pub bone_scales: BTreeMap<String, [f64; 3]>,
    #[serde(default = "default_true")]
    pub minimal_clothing: bool,
    #[serde(default = "default_true")]
    pub append_variant_suffix: bool,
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
pub struct GenerateModResult {
    pub mod_name: String,
    pub variant: String,
    pub nude_prefab: String,
    pub character_scale: f64,
    pub head_scale: f64,
    pub modified_bones: usize,
    pub file_count: usize,
    pub dmm_folder: Option<String>,
    pub zip_path: Option<String>,
}

struct VariantSpec {
    key: &'static str,
    label: &'static str,
    head: &'static str,
    eyebrow: &'static str,
    eyelash: &'static str,
    base_pabc_file: &'static str,
}

fn variant_spec(key: &str) -> Result<VariantSpec, String> {
    match key {
        "myurdin" => Ok(VariantSpec {
            key: "myurdin",
            label: "Myurdin Head",
            head: "phm_00_head_00_0418",
            eyebrow: "phm_00_eyebrow_00_0003",
            eyelash: "phm_00_eyelash_00_0001",
            base_pabc_file: "phm_00_nude_01_0003_base_myurdin.pabc",
        }),
        "kliff" => Ok(VariantSpec {
            key: "kliff",
            label: "Kliff Head",
            head: "phm_00_head_00_0001_macduff",
            eyebrow: "phm_00_eyebrow_00_0002",
            eyelash: "phm_00_eyelash_00_0001_kliff",
            base_pabc_file: "phm_00_nude_01_0003_base_kliff.pabc",
        }),
        other => Err(format!("Unsupported head variant: {other}")),
    }
}

pub fn sanitize_mod_name(raw: &str) -> Result<String, String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || collapsed.len() > 80 {
        return Err("Mod Name Prefix must be 1 to 80 characters.".into());
    }
    if collapsed == "." || collapsed == ".." {
        return Err("Invalid Mod Name Prefix.".into());
    }
    let ok = collapsed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'_' | b'(' | b')' | b'-'));
    if !ok {
        return Err(
            "Mod Name Prefix must contain only letters, numbers, spaces, hyphens, underscores, or parentheses."
                .into(),
        );
    }
    Ok(collapsed)
}

fn format_scale(val: f64) -> String {
    let s = format!("{val:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

fn build_app_xml(v: &VariantSpec, char_scale: f64, head_scale: f64, minimal: bool) -> String {
    let inner_line = if minimal {
        ""
    } else {
        "\n\t\t<Prefab Name=\"cd_phm_00_ub_inner_0003\"/>"
    };
    format!(
        "<Appearance>
\t<Customization CustomizationFile=\"cd_pc/cd_phm_macduff_customization\" MeshParamFile=\"meshparam_example_kliff.xml\" DecorationParamFile=\"decorationparam_player.xml\"/>
\t<Nude>
\t\t<Prefab Name=\"phm_00_nude_01_0003_macduff\" CharacterScale=\"{cs}\"/>
\t</Nude>
\t<Head>
\t\t<Prefab Name=\"{head}\" HeadScale=\"{hs}\"/>
\t</Head>
\t<Hair>
\t\t<Prefab Name=\"phm_00_hair_00_0022_player\"/>
\t\t<Prefab Name=\"phm_00_beard_00_0005_06_player\"/>
\t\t<Prefab Name=\"{eyebrow}\"/>
\t\t<Prefab Name=\"{eyelash}\"/>
\t</Hair>
\t<Armor>
\t\t<Prefab Name=\"cd_phm_00_cloak_flight_0001\"/>
\t\t<Prefab Name=\"cd_t0256_hyperspaceplug_0001\"/>
\t\t<Prefab Name=\"cd_phm_00_bag_0000_z\"/>
\t\t<Prefab Name=\"cd_phm_00_bag_belt_0000\"/>{inner_line}
\t\t<Prefab Name=\"cd_phm_00_ub_00_0054\" Preview=\"true\"/>
\t\t<Prefab Name=\"cd_phm_00_cloak_00_0054_s\" Preview=\"true\"/>
\t\t<Prefab Name=\"cd_phm_00_hand_0054\" Preview=\"true\"/>
\t\t<Prefab Name=\"cd_phm_00_foot_0054\" Preview=\"true\"/>
\t</Armor>
</Appearance>",
        cs = format_scale(char_scale),
        hs = format_scale(head_scale),
        head = v.head,
        eyebrow = v.eyebrow,
        eyelash = v.eyelash,
    )
}

fn build_readme(
    mod_name: &str,
    v: &VariantSpec,
    char_scale: f64,
    head_scale: f64,
    minimal: bool,
    modified_count: usize,
) -> String {
    let tweak_desc = if modified_count > 0 {
        format!("{modified_count} muscle-volume tweak(s) applied; all structural skeleton/limb/joint/finger/head bones and lengths remain 100% vanilla.")
    } else {
        "0 muscle slider tweaks (vanilla Brawler body proportions, fixed human head scale [1, 1, 1] and variant-matched facial bones).".into()
    };
    format!(
        "=========================================================
{mod_name}
Generated by Brawler Kliff Body Studio
=========================================================

OVERVIEW
--------
Kliff-ONLY muscular body mod using dedicated unused slot phm_00_nude_01_0003_macduff
+ native 1_phm phm_00_nude_01_0003.pabc (82,344 B, ver=0x01000134, 420 bones)
+ patched meshparam_example_kliff.xml (Index 0 Body & Index 1 Head emptied only).
{tweak_desc}

ZERO NPCs ARE AFFECTED.

SETTINGS
--------
- Head: {label} ({head})
- CharacterScale (overall height): {cs}
- HeadScale: {hs}
- Muscle-volume tweaks vs vanilla POM_00_Nude_01_0002.pabc: {modified_count}
- Structural skeleton / joints / bone lengths: 100% vanilla locked
- Face-to-head seam fix: Bip01 Head kept at [1, 1, 1], 208 facial bones matched to {label}, invParentScale propagated
- Unequipped clothing: {clothing}
- Ears: Normal round human ears (phm_00_nude_00_0001.pac)
- Muscular normal map: ModelProperty Index=\"1\" (phm_00_nude_01_0001_n.dds)
- Barber Shop: Full compatibility (all 192 DecorationParam + MeshParam Index 2..6 options intact)
- Wings: Working flight wing (cd_phm_00_cloak_flight_0001)

INSTALLATION (DMM)
------------------
1. Refresh DMM and enable ONLY ONE Kliff appearance mod at a time.
2. Click Mount / Apply and launch Crimson Desert.

REMOVAL
-------
Disable or unmount \"{mod_name}\" in DMM and delete its folder.
Original game files are never modified.
",
        label = v.label,
        head = v.head,
        cs = format_scale(char_scale),
        hs = format_scale(head_scale),
        clothing = if minimal {
            "Minimal (built-in underwear only)"
        } else {
            "Standard (includes cd_phm_00_ub_inner_0003)"
        }
    )
}

pub fn generate_single_mod(
    cache_dir: &Path,
    default_exports_dir: &Path,
    dmm_mods_dir: Option<&Path>,
    req: &GenerateModRequest,
) -> Result<GenerateModResult, String> {
    if !req.install_to_dmm && !req.export_zip {
        return Err(
            "Enable at least one output option (Install to DMM and/or Export .zip).".into(),
        );
    }
    let prefix = sanitize_mod_name(&req.mod_prefix)?;
    let spec = variant_spec(&req.variant)?;
    let char_scale = clamp_scale(req.character_scale, 1.02571);
    let head_scale = clamp_scale(req.head_scale, 0.92);
    let mod_name = if req.append_variant_suffix {
        format!("{prefix} - {}", spec.label)
    } else {
        prefix
    };

    let skel_str = fs::read_to_string(cache_dir.join("skeleton.json"))
        .map_err(|e| format!("Failed to read cached skeleton.json: {e}"))?;
    let skeleton: SkeletonData = serde_json::from_str(&skel_str)
        .map_err(|e| format!("Failed to parse cached skeleton.json: {e}"))?;
    let base_pabc = fs::read(cache_dir.join(spec.base_pabc_file)).map_err(|e| {
        format!(
            "Failed to read cached base .pabc {}: {e}",
            spec.base_pabc_file
        )
    })?;
    let mp1_prefab = fs::read(cache_dir.join("phm_00_nude_01_0003_macduff_mp1.prefab"))
        .map_err(|e| format!("Failed to read cached mp1 prefab: {e}"))?;
    let patched_meshparam = fs::read(cache_dir.join("meshparam_example_kliff.xml"))
        .map_err(|e| format!("Failed to read cached meshparam_example_kliff.xml: {e}"))?;

    let (pabc_buf, modified_count, _) = build_custom_pabc(&skeleton, &base_pabc, &req.bone_scales)?;
    let app_xml = build_app_xml(&spec, char_scale, head_scale, req.minimal_clothing);
    let desc = if modified_count > 0 {
        format!(
            "Custom Kliff-ONLY muscular body mod ({}, CharacterScale={}, HeadScale={}, {} muscle-volume tweak(s); structural skeleton 100% vanilla) using native 1_phm slot phm_00_nude_01_0003_macduff with patched meshparam_example_kliff.xml and zero face-to-head gap.",
            spec.label,
            format_scale(char_scale),
            format_scale(head_scale),
            modified_count
        )
    } else {
        format!(
            "Kliff-ONLY Brawler body mod ({}, CharacterScale={}, HeadScale={}, 0 muscle tweaks) using native 1_phm slot phm_00_nude_01_0003_macduff with human [1,1,1] head scale, patched meshparam_example_kliff.xml, full Barber Shop compatibility, and zero face-to-head gap.",
            spec.label,
            format_scale(char_scale),
            format_scale(head_scale)
        )
    };
    let modinfo = serde_json::to_string_pretty(&serde_json::json!({
        "name": mod_name,
        "version": "1.2",
        "description": desc
    }))
    .map_err(|e| format!("Failed to serialize modinfo.json: {e}"))?;
    let readme = build_readme(
        &mod_name,
        &spec,
        char_scale,
        head_scale,
        req.minimal_clothing,
        modified_count,
    );

    let mut files: Vec<(String, Vec<u8>)> = vec![
        (
            "character/appearance/1_pc/1_phm/cd_phm_macduff/cd_phm_macduff_00000.app_xml".into(),
            app_xml.into_bytes(),
        ),
        (
            "character/descriptors/customizationmeta/meshparam_example_kliff.xml".into(),
            patched_meshparam,
        ),
        (
            "character/bin__/prefab/1_pc/01_phm/nude/phm_00_nude_01_0003_macduff.prefab".into(),
            mp1_prefab,
        ),
        (
            "character/prefab/1_pc/01_phm/nude/phm_00_nude_01_0003_macduff.prefabdata_xml".into(),
            CUSTOM_PREFABDATA_XML.as_bytes().to_vec(),
        ),
        (
            "character/binary/skeletonvariation/1_pc/1_phm/nude/phm_00_nude_01_0003.pabc".into(),
            pabc_buf,
        ),
    ];

    files.push(("modinfo.json".into(), modinfo.into_bytes()));
    files.push(("README.txt".into(), readme.into_bytes()));

    let mut dmm_folder_out = None;
    if req.install_to_dmm {
        let mods_root = dmm_mods_dir.ok_or_else(|| {
            "DMM mods folder is not configured. Pick your DMM mods folder in Settings or Export tab.".to_string()
        })?;
        let target = mods_root.join(&mod_name);
        if target.exists() {
            fs::remove_dir_all(&target).map_err(|e| {
                format!(
                    "Failed to clean existing mod folder {}: {e}",
                    target.display()
                )
            })?;
        }
        for (rel, data) in &files {
            let fp = target.join(rel);
            if let Some(parent) = fp.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create dir {}: {e}", parent.display()))?;
            }
            fs::write(&fp, data).map_err(|e| format!("Failed to write {}: {e}", fp.display()))?;
        }
        dmm_folder_out = Some(target.to_string_lossy().into_owned());
    }

    let mut zip_path_out = None;
    if req.export_zip {
        let zip_path: PathBuf = match &req.zip_output_path {
            Some(custom) if !custom.trim().is_empty() => PathBuf::from(custom.trim()),
            _ => {
                fs::create_dir_all(default_exports_dir)
                    .map_err(|e| format!("Failed to create exports dir: {e}"))?;
                let zip_name = format!("{}.zip", mod_name.replace(" - ", "_").replace(' ', "_"));
                default_exports_dir.join(zip_name)
            }
        };
        if let Some(parent) = zip_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create zip parent dir: {e}"))?;
        }
        let f = File::create(&zip_path)
            .map_err(|e| format!("Failed to create zip {}: {e}", zip_path.display()))?;
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (rel, data) in &files {
            let entry_name = format!("{mod_name}/{rel}");
            zip.start_file(entry_name, opts)
                .map_err(|e| format!("Zip start_file error: {e}"))?;
            zip.write_all(data)
                .map_err(|e| format!("Zip write error: {e}"))?;
        }
        zip.finish().map_err(|e| format!("Zip finish error: {e}"))?;
        zip_path_out = Some(zip_path.to_string_lossy().into_owned());
    }

    Ok(GenerateModResult {
        mod_name,
        variant: spec.key.to_string(),
        nude_prefab: "phm_00_nude_01_0003_macduff".into(),
        character_scale: char_scale,
        head_scale,
        modified_bones: modified_count,
        file_count: files.len(),
        dmm_folder: dmm_folder_out,
        zip_path: zip_path_out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_single_mod_rejects_muskan_without_game_cache() {
        let dir = std::env::temp_dir().join(format!(
            "bk_studio_modgen_muskan_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let err = generate_single_mod(
            &dir,
            &dir,
            None,
            &GenerateModRequest {
                mod_prefix: "Brawler Kliff Custom".into(),
                variant: "muskan".into(),
                character_scale: 1.0,
                head_scale: 1.0,
                bone_scales: BTreeMap::new(),
                minimal_clothing: true,
                append_variant_suffix: true,
                install_to_dmm: false,
                export_zip: true,
                zip_output_path: None,
            },
        )
        .expect_err("expected muskan variant to be rejected");
        let _ = fs::remove_dir_all(&dir);
        assert!(
            err.contains("Unsupported head variant: muskan"),
            "unexpected error: {err}"
        );
    }
}
