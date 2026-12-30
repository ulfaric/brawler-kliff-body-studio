//! 423-bone skeleton builder, exact `trueParent` resolver, 2 native `1_phm` base `.pabc` templates,
//! strict 87-bone symmetric muscle-volume allowlist, and SSC custom `.pabc` generator.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use crate::crypto::hashlittle;

pub const NATIVE_PABC_LEN: usize = 82_344;
pub const NATIVE_PABC_VER: u32 = 0x0100_0134;
pub const NATIVE_PABC_COUNT: u32 = 420;
pub const RECORD_SIZE: usize = 196;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoneEntry {
    pub idx: usize,
    pub pom_idx: i32,
    pub p03_idx: i32,
    pub hash: u32,
    pub name: String,
    pub parent: i32,
    pub true_parent: i32,
    pub is_head_bone: bool,
    pub inv_bind_m1: [f64; 16],
    pub brawler_m1: [f64; 16],
    pub brawler_m2: [f64; 16],
    pub brawler_scale: [f64; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkeletonData {
    pub bone_count: usize,
    pub pom_bone_count: usize,
    pub head_bone_idx: usize,
    pub parent_matches: usize,
    pub head_bone_count: usize,
    pub bones: Vec<BoneEntry>,
    pub head_variations: BTreeMap<String, BTreeMap<String, [f64; 16]>>,
}

pub struct BuiltSkeletonBundle {
    pub skeleton: SkeletonData,
    pub hash_to_bone_idx: HashMap<u32, usize>,
    pub base_pabc_myurdin: Vec<u8>,
    pub base_pabc_kliff: Vec<u8>,
}

#[inline]
fn round_n(v: f64, decimals: f64) -> f64 {
    let f = 10f64.powf(decimals);
    let r = (v * f).round() / f;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

#[inline]
fn read_f32(buf: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn write_f32(buf: &mut [u8], off: usize, val: f32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

#[inline]
fn read_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn get_mat(buf: &[u8], off: usize) -> [f64; 16] {
    let mut m = [0.0f64; 16];
    for (k, slot) in m.iter_mut().enumerate() {
        *slot = read_f32(buf, off + k * 4) as f64;
    }
    m
}

fn mul4(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut c = [0.0f64; 16];
    for r in 0..4 {
        for col in 0..4 {
            c[r * 4 + col] = a[r * 4] * b[col]
                + a[r * 4 + 1] * b[4 + col]
                + a[r * 4 + 2] * b[8 + col]
                + a[r * 4 + 3] * b[12 + col];
        }
    }
    c
}

fn inv_affine_row4(m: &[f64; 16]) -> [f64; 16] {
    let (a00, a01, a02) = (m[0], m[1], m[2]);
    let (a10, a11, a12) = (m[4], m[5], m[6]);
    let (a20, a21, a22) = (m[8], m[9], m[10]);
    let det = a00 * (a11 * a22 - a12 * a21) - a01 * (a10 * a22 - a12 * a20)
        + a02 * (a10 * a21 - a11 * a20);
    let id = 1.0 / det;
    let i00 = (a11 * a22 - a12 * a21) * id;
    let i01 = (a02 * a21 - a01 * a22) * id;
    let i02 = (a01 * a12 - a02 * a11) * id;
    let i10 = (a12 * a20 - a10 * a22) * id;
    let i11 = (a00 * a22 - a02 * a20) * id;
    let i12 = (a02 * a10 - a00 * a12) * id;
    let i20 = (a10 * a21 - a11 * a20) * id;
    let i21 = (a01 * a20 - a00 * a21) * id;
    let i22 = (a00 * a11 - a01 * a10) * id;
    let (tx, ty, tz) = (m[12], m[13], m[14]);
    [
        i00,
        i01,
        i02,
        0.0,
        i10,
        i11,
        i12,
        0.0,
        i20,
        i21,
        i22,
        0.0,
        -(tx * i00 + ty * i10 + tz * i20),
        -(tx * i01 + ty * i11 + tz * i21),
        -(tx * i02 + ty * i12 + tz * i22),
        1.0,
    ]
}

struct PabcRec<'a> {
    idx: usize,
    m1: [f64; 16],
    m2: [f64; 16],
    sc: [f64; 3],
    inv_p: [f64; 3],
    raw: &'a [u8],
}

fn parse_pabc_map<'a>(buf: &'a [u8]) -> Result<(usize, HashMap<u32, PabcRec<'a>>), String> {
    if buf.len() < 20 {
        return Err("PABC buffer too short".into());
    }
    let cnt = read_u32(buf, 16) as usize;
    if 20 + cnt * RECORD_SIZE > buf.len() {
        return Err(format!(
            "PABC record table truncated: cnt={cnt}, len={}",
            buf.len()
        ));
    }
    let mut map = HashMap::with_capacity(cnt);
    for i in 0..cnt {
        let b = 20 + i * RECORD_SIZE;
        let h = read_u32(buf, b);
        map.insert(
            h,
            PabcRec {
                idx: i,
                m1: get_mat(buf, b + 4),
                m2: get_mat(buf, b + 68),
                sc: [
                    read_f32(buf, b + 172) as f64,
                    read_f32(buf, b + 176) as f64,
                    read_f32(buf, b + 180) as f64,
                ],
                inv_p: [
                    read_f32(buf, b + 184) as f64,
                    read_f32(buf, b + 188) as f64,
                    read_f32(buf, b + 192) as f64,
                ],
                raw: &buf[b..b + RECORD_SIZE],
            },
        );
    }
    Ok((cnt, map))
}

fn extract_bone_names(pab_buf: &[u8]) -> HashMap<u32, String> {
    let prefix_re = Regex::new(r"^(Bip01|B_|T |T_|Sub_|Weapon|IK_|Root|Pelvis)").unwrap();
    let mut map = HashMap::new();
    if pab_buf.len() > 53 {
        for i in 5..pab_buf.len() - 48 {
            let len = pab_buf[i - 1] as usize;
            if (2..=45).contains(&len) && i + len <= pab_buf.len() {
                let slice = &pab_buf[i..i + len];
                let ok = slice.iter().all(|&ch| {
                    (65..=90).contains(&ch)
                        || (97..=122).contains(&ch)
                        || (48..=57).contains(&ch)
                        || ch == 32
                        || ch == 95
                        || ch == 45
                });
                if ok {
                    let s = std::str::from_utf8(slice).unwrap_or("");
                    let h = read_u32(pab_buf, i - 5);
                    if hashlittle(s.to_ascii_lowercase().as_bytes(), 0) == h
                        || hashlittle(s.as_bytes(), 0) == h
                        || prefix_re.is_match(s)
                    {
                        map.insert(h, s.to_string());
                    }
                }
            }
        }
    }
    map.entry(0xFD4E_307B)
        .or_insert_with(|| "Bip01 L ForearmTwist_Sub".to_string());
    map.entry(0xDC00_BF3F)
        .or_insert_with(|| "Bip01 R ForearmTwist_Sub".to_string());
    map
}

pub fn build_skeleton_and_base_pabcs(
    pab_buf: &[u8],
    base_pabc: &[u8],
    pom_pabc: &[u8],
    p03_vanilla_pabc: &[u8],
    head_myurdin_pabc: &[u8],
    head_kliff_pabc: &[u8],
) -> Result<BuiltSkeletonBundle, String> {
    if pom_pabc.len() != 161_140 {
        return Err(format!(
            "Unexpected pom_00_nude_01_0002.pabc len: {}",
            pom_pabc.len()
        ));
    }
    if p03_vanilla_pabc.len() < 20 {
        return Err(format!(
            "Unexpected vanilla phm_00_nude_01_0003.pabc: len={} (expected {NATIVE_PABC_LEN})",
            p03_vanilla_pabc.len()
        ));
    }
    if p03_vanilla_pabc.len() != NATIVE_PABC_LEN
        || read_u32(p03_vanilla_pabc, 4) != NATIVE_PABC_VER
        || read_u32(p03_vanilla_pabc, 16) != NATIVE_PABC_COUNT
    {
        return Err(format!(
            "Unexpected vanilla phm_00_nude_01_0003.pabc: len={}, ver=0x{:x}, cnt={}",
            p03_vanilla_pabc.len(),
            read_u32(p03_vanilla_pabc, 4),
            read_u32(p03_vanilla_pabc, 16)
        ));
    }

    let hash_to_name = extract_bone_names(pab_buf);
    let (base_count, base_raw_map) = parse_pabc_map(base_pabc)?;
    if base_count != 423 {
        return Err(format!(
            "Expected 423 bones in PHM_00_Nude_00_0001.pabc, got {base_count}"
        ));
    }
    let (pom_count, pom_map) = parse_pabc_map(pom_pabc)?;
    let (_, p03_map) = parse_pabc_map(p03_vanilla_pabc)?;
    let (_, head_myurdin_map) = parse_pabc_map(head_myurdin_pabc)?;
    let (_, head_kliff_map) = parse_pabc_map(head_kliff_pabc)?;

    let mut base_m1u = Vec::with_capacity(base_count);
    let mut base_m2 = Vec::with_capacity(base_count);
    let mut base_m1_all = Vec::with_capacity(base_count);
    let mut hash_to_bone_idx = HashMap::with_capacity(base_count);
    let mut bones = Vec::with_capacity(base_count);
    let mut head_bone_idx: Option<usize> = None;

    for i in 0..base_count {
        let b = 20 + i * RECORD_SIZE;
        let h = read_u32(base_pabc, b);
        let name = hash_to_name
            .get(&h)
            .cloned()
            .unwrap_or_else(|| format!("0x{h:x}"));
        let base_m1 = get_mat(base_pabc, b + 4);
        let b_m2 = get_mat(base_pabc, b + 68);
        let bsx = read_f32(base_pabc, b + 172) as f64;
        let bsy = read_f32(base_pabc, b + 176) as f64;
        let bsz = read_f32(base_pabc, b + 180) as f64;

        let mut u = base_m1;
        for c in 0..3 {
            u[c] /= bsx;
            u[4 + c] /= bsy;
            u[8 + c] /= bsz;
        }
        base_m1u.push(u);
        base_m2.push(b_m2);
        base_m1_all.push(base_m1);

        let pom_rec = pom_map.get(&h);
        let p03_rec = p03_map.get(&h);
        let pom_idx = pom_rec.map(|r| r.idx as i32).unwrap_or(-1);
        let p03_idx = p03_rec.map(|r| r.idx as i32).unwrap_or(-1);
        let brawler_m1 = pom_rec.map(|r| r.m1).unwrap_or(base_m1);
        let brawler_m2 = pom_rec.map(|r| r.m2).unwrap_or(b_m2);
        let brawler_scale = pom_rec.map(|r| r.sc).unwrap_or([1.0, 1.0, 1.0]);
        let inv_bind = inv_affine_row4(&base_m1);

        hash_to_bone_idx.insert(h, i);
        if h == 0xA23A_288E || name == "Bip01 Head" {
            head_bone_idx = Some(i);
        }

        bones.push(BoneEntry {
            idx: i,
            pom_idx,
            p03_idx,
            hash: h,
            name,
            parent: -1,
            true_parent: -1,
            is_head_bone: false,
            inv_bind_m1: inv_bind.map(|v| round_n(v, 7.0)),
            brawler_m1: brawler_m1.map(|v| round_n(v, 7.0)),
            brawler_m2: brawler_m2.map(|v| round_n(v, 7.0)),
            brawler_scale: brawler_scale.map(|v| round_n(v, 6.0)),
        });
    }

    // Topological parents (p < i) with structural-bone tie-breaking
    let non_structural_re =
        Regex::new(r"(?i)(_Sub|_Dummy|Muscle|Twist|Chest|Hip|Gluteus)").unwrap();
    let mut parent_candidates: Vec<Vec<(usize, f64, bool)>> = vec![Vec::new(); base_count];
    let mut parent_matches = 0usize;

    for i in 0..base_count {
        let mut root_err = 0.0f64;
        for k in 0..16 {
            root_err = root_err.max((base_m2[i][k] - base_m1u[i][k]).abs());
        }
        if root_err < 1e-4 {
            bones[i].parent = -1;
            parent_matches += 1;
            continue;
        }
        let mut cands = Vec::new();
        let mut best_p: i32 = -1;
        let mut best_err = 1e9f64;
        for p in 0..i {
            let prod = mul4(&base_m2[i], &base_m1u[p]);
            let mut err = 0.0f64;
            for k in 0..16 {
                err = err.max((prod[k] - base_m1u[i][k]).abs());
            }
            if err < best_err {
                best_err = err;
                best_p = p as i32;
            }
            if err < 1e-3 {
                cands.push((p, err, !non_structural_re.is_match(&bones[p].name)));
            }
        }
        if !cands.is_empty() {
            cands.sort_by(|a, b| {
                b.2.cmp(&a.2).then_with(|| {
                    if (a.1 - b.1).abs() > 1e-6 {
                        a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)
                    } else {
                        a.0.cmp(&b.0)
                    }
                })
            });
            bones[i].parent = cands[0].0 as i32;
            parent_candidates[i] = cands;
            parent_matches += 1;
        } else {
            return Err(format!(
                "Parent match failed for bone #{i} ({}): bestP={best_p}, bestErr={best_err}",
                bones[i].name
            ));
        }
    }

    if parent_matches != base_count {
        return Err(format!(
            "Expected {base_count}/{base_count} topological parent matches, got {parent_matches}"
        ));
    }
    let head_idx = head_bone_idx.ok_or_else(|| "Bip01 Head bone not found!".to_string())?;

    // Resolve exact engine `trueParent` via stored `invParentScale` (+184..+192) in pom & phm_01_0003
    let mut tp_checked = 0usize;
    let mut tp_matched = 0usize;
    for i in 0..base_count {
        if bones[i].parent < 0 {
            bones[i].true_parent = -1;
            continue;
        }
        let cands = &parent_candidates[i];
        let mut chosen = bones[i].parent;
        if let Some(pom_rec) = pom_map.get(&bones[i].hash) {
            tp_checked += 1;
            let p03_rec = p03_map.get(&bones[i].hash);
            let mut best_p = chosen;
            let mut best_err = 1e9f64;
            for &(p, _, _) in cands {
                let p_hash = bones[p].hash;
                let p_sc_pom = pom_map
                    .get(&p_hash)
                    .map(|r| r.sc)
                    .unwrap_or([1.0, 1.0, 1.0]);
                let mut e = (pom_rec.inv_p[0] - 1.0 / p_sc_pom[0])
                    .abs()
                    .max((pom_rec.inv_p[1] - 1.0 / p_sc_pom[1]).abs())
                    .max((pom_rec.inv_p[2] - 1.0 / p_sc_pom[2]).abs());
                if let Some(r03) = p03_rec {
                    let p_sc_03 = p03_map
                        .get(&p_hash)
                        .map(|r| r.sc)
                        .unwrap_or([1.0, 1.0, 1.0]);
                    e = e
                        .max((r03.inv_p[0] - 1.0 / p_sc_03[0]).abs())
                        .max((r03.inv_p[1] - 1.0 / p_sc_03[1]).abs())
                        .max((r03.inv_p[2] - 1.0 / p_sc_03[2]).abs());
                }
                if e < best_err - 1e-6 {
                    best_err = e;
                    best_p = p as i32;
                }
            }
            chosen = best_p;
            if best_err < 1e-3 {
                tp_matched += 1;
            } else {
                return Err(format!(
                    "invParentScale parent mismatch for {}: err={best_err}",
                    bones[i].name
                ));
            }
        }
        bones[i].true_parent = chosen;
    }
    if tp_matched != tp_checked {
        return Err(format!(
            "Expected {tp_checked}/{tp_checked} invParentScale matches, got {tp_matched}"
        ));
    }

    // Mark Bip01 Head + 208 topological descendants (209 total); keep human [1,1,1] scale in preview
    bones[head_idx].is_head_bone = true;
    for i in 0..base_count {
        let p = bones[i].parent;
        if p >= 0 && bones[p as usize].is_head_bone {
            bones[i].is_head_bone = true;
        }
    }
    let mut head_bone_count = 0usize;
    for i in 0..base_count {
        if bones[i].is_head_bone {
            head_bone_count += 1;
            let b0 = &base_raw_map[&bones[i].hash];
            bones[i].brawler_m1 = b0.m1.map(|v| round_n(v, 7.0));
            bones[i].brawler_m2 = b0.m2.map(|v| round_n(v, 7.0));
            bones[i].brawler_scale = b0.sc.map(|v| round_n(v, 6.0));
        }
    }

    let ear_re = Regex::new(r"(?i)^B_Ear").unwrap();
    let build_variant_base = |head_map: &HashMap<u32, PabcRec>| -> Result<Vec<u8>, String> {
        let mut out = p03_vanilla_pabc.to_vec();
        for j in 0..NATIVE_PABC_COUNT as usize {
            let off = 20 + j * RECORD_SIZE;
            let h = read_u32(&out, off);
            let bi = *hash_to_bone_idx
                .get(&h)
                .ok_or_else(|| format!("Unknown bone hash in phm_00_nude_01_0003.pabc: 0x{h:x}"))?;
            let bone = &bones[bi];
            if !bone.is_head_bone {
                if let Some(pom_rec) = pom_map.get(&h) {
                    out[off..off + RECORD_SIZE].copy_from_slice(pom_rec.raw);
                }
            } else if bi == head_idx {
                // Keep vanilla phm_00_nude_01_0003 Bip01 Head record (sc=[1,1,1], invP=[1,1,1])
            } else if ear_re.is_match(&bone.name) {
                out[off..off + RECORD_SIZE].copy_from_slice(base_raw_map[&h].raw);
            } else if let Some(h_rec) = head_map.get(&h) {
                out[off..off + RECORD_SIZE].copy_from_slice(h_rec.raw);
            } else {
                out[off..off + RECORD_SIZE].copy_from_slice(base_raw_map[&h].raw);
            }
        }

        // Topological pass over head descendants: recompute M1 = M2 * M1_unscaled[trueParent] & invParentScale
        let mut m1u_out = vec![[0.0f64; 16]; base_count];
        let mut sc_out = vec![[1.0f64; 3]; base_count];
        for i in 0..base_count {
            let bone = &bones[i];
            if bone.p03_idx < 0 {
                m1u_out[i] = base_m1u[i];
                sc_out[i] = [1.0, 1.0, 1.0];
                continue;
            }
            let off = 20 + bone.p03_idx as usize * RECORD_SIZE;
            let sx = read_f32(&out, off + 172) as f64;
            let sy = read_f32(&out, off + 176) as f64;
            let sz = read_f32(&out, off + 180) as f64;
            sc_out[i] = [sx, sy, sz];

            if !bone.is_head_bone || i == head_idx {
                let mut m1 = get_mat(&out, off + 4);
                for c in 0..3 {
                    m1[c] /= sx;
                    m1[4 + c] /= sy;
                    m1[8 + c] /= sz;
                }
                m1u_out[i] = m1;
            } else {
                let tp = bone.true_parent as usize;
                let m2 = get_mat(&out, off + 68);
                let m1u = mul4(&m2, &m1u_out[tp]);
                m1u_out[i] = m1u;

                let mut m1_scaled = m1u;
                for c in 0..3 {
                    m1_scaled[c] *= sx;
                    m1_scaled[4 + c] *= sy;
                    m1_scaled[8 + c] *= sz;
                }
                for (k, &val) in m1_scaled.iter().enumerate() {
                    write_f32(&mut out, off + 4 + k * 4, val as f32);
                }
                let p_sc = sc_out[tp];
                write_f32(&mut out, off + 184, (1.0 / p_sc[0]) as f32);
                write_f32(&mut out, off + 188, (1.0 / p_sc[1]) as f32);
                write_f32(&mut out, off + 192, (1.0 / p_sc[2]) as f32);
            }
        }
        Ok(out)
    };

    let base_pabc_myurdin = build_variant_base(&head_myurdin_map)?;
    let base_pabc_kliff = build_variant_base(&head_kliff_map)?;

    let build_head_var = |h_map: &HashMap<u32, PabcRec>| -> BTreeMap<String, [f64; 16]> {
        let mut m = BTreeMap::new();
        for i in 0..base_count {
            if !bones[i].is_head_bone || i == head_idx {
                continue;
            }
            let mat = h_map
                .get(&bones[i].hash)
                .map(|r| r.m1)
                .unwrap_or(base_m1_all[i]);
            m.insert(i.to_string(), mat.map(|v| round_n(v, 7.0)));
        }
        m
    };

    let mut head_variations = BTreeMap::new();
    head_variations.insert("myurdin".to_string(), build_head_var(&head_myurdin_map));
    head_variations.insert("kliff".to_string(), build_head_var(&head_kliff_map));

    Ok(BuiltSkeletonBundle {
        skeleton: SkeletonData {
            bone_count: base_count,
            pom_bone_count: pom_count,
            head_bone_idx: head_idx,
            parent_matches,
            head_bone_count,
            bones,
            head_variations,
        },
        hash_to_bone_idx,
        base_pabc_myurdin,
        base_pabc_kliff,
    })
}

// ---- Strict 87-Bone Symmetric Muscle-Volume Allowlist ----

fn compiled_rules() -> &'static Vec<(Regex, &'static [usize])> {
    static RULES: OnceLock<Vec<(Regex, &'static [usize])>> = OnceLock::new();
    RULES.get_or_init(|| {
        vec![
            (Regex::new(r"(?i)^Bip01 [LR] Chest$").unwrap(), &[0, 1, 2]),
            (Regex::new(r"(?i)^Bip01 Spine2_Sub$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 Spine1_Sub$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 (Spine_Sub|Spine_Front)$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 [LR] Clavicle_Up$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 (Neck_Sub|Neck_Twist)$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 [LR] (UpArmTwist|ClavicleTwist|ClavicleTwist_Dummy)$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 [LR] (Clavicle_Front|Clavicle_Back|ClavicleTwist_Back)$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 [LR] (UpperFMuscle|UpperFMuscle_Dummy|UpperFMuscle_sub|UpperFMuscle_sub_Dummy|UpArmTwist1|UpArmTwist2|UpArmTwist_Bottom|UpArmTwist_Bottom_Dummy)$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 [LR] (UpperBMuscle|UpperBMuscle_Dummy)$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 [LR] (Forearm_sub|ForearmTwist_Side|ForearmTwist_Sub|ForeTwist1|ForeTwist2|HandTwist)$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 (Pelvis_Sub|[LR] Pelvis_Sub|[LR] Hip)$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 [LR] (Thigh_Front|Thigh_Front_Dummy|Thigh_Side|Thigh_Side_Dummy|Thigh_In|Thigh_In_Dummy|ThighTwist)$").unwrap(), &[1, 2]),
            (Regex::new(r"(?i)^Bip01 [LR] (Calf_Sub|Calf_Back_L|Calf_Back_R|Calf_Back_L_Dummy|Calf_Back_R_Dummy|Knee_Sub|Knee_Sub_Dummy)$").unwrap(), &[1, 2]),
        ]
    })
}

pub fn allowed_axes_for_bone(bone: &BoneEntry) -> Option<&'static [usize]> {
    if bone.p03_idx < 0 || bone.pom_idx < 0 || bone.is_head_bone {
        return None;
    }
    for (re, axes) in compiled_rules() {
        if re.is_match(&bone.name) {
            return Some(*axes);
        }
    }
    None
}

pub fn get_mirror_bone_name(name: &str) -> Option<String> {
    if let Some(rest) = name.strip_prefix("Bip01 L ") {
        let mut r = format!("Bip01 R {rest}");
        if r.contains("Calf_Back_L") {
            r = r.replacen("Calf_Back_L", "Calf_Back_R", 1);
        } else if r.contains("Calf_Back_R") {
            r = r.replacen("Calf_Back_R", "Calf_Back_L", 1);
        }
        Some(r)
    } else {
        None
    }
}

#[inline]
pub fn clamp_scale(val: f64, fallback: f64) -> f64 {
    if !val.is_finite() {
        return fallback;
    }
    val.clamp(0.1, 4.0)
}

fn get_vanilla_scale(base_pabc: &[u8], bone: &BoneEntry) -> [f64; 3] {
    if bone.p03_idx < 0 {
        return [1.0, 1.0, 1.0];
    }
    let off = 20 + bone.p03_idx as usize * RECORD_SIZE;
    [
        read_f32(base_pabc, off + 172) as f64,
        read_f32(base_pabc, off + 176) as f64,
        read_f32(base_pabc, off + 180) as f64,
    ]
}

/// Filters `raw_bone_scales` against the strict 87-bone symmetric muscle-volume allowlist
/// and enforces exact `L -> R` multiplier symmetry.
pub fn sanitize_bone_scales(
    skeleton: &SkeletonData,
    base_pabc: &[u8],
    raw: &BTreeMap<String, [f64; 3]>,
) -> BTreeMap<String, [f64; 3]> {
    let by_name: HashMap<&str, &BoneEntry> = skeleton
        .bones
        .iter()
        .map(|b| (b.name.as_str(), b))
        .collect();
    let mut clean: BTreeMap<String, [f64; 3]> = BTreeMap::new();

    for (key, val) in raw {
        let Some(&bone) = by_name.get(key.as_str()) else {
            continue;
        };
        let Some(allowed) = allowed_axes_for_bone(bone) else {
            continue;
        };
        let v0 = get_vanilla_scale(base_pabc, bone);
        let mut out = v0;
        let mut changed = false;
        for &ax in allowed {
            let clamped = round_n(clamp_scale(val[ax], v0[ax]), 6.0);
            out[ax] = clamped;
            if (out[ax] - v0[ax]).abs() > 1e-5 {
                changed = true;
            }
        }
        if changed {
            clean.insert(
                bone.name.clone(),
                [
                    round_n(out[0], 6.0),
                    round_n(out[1], 6.0),
                    round_n(out[2], 6.0),
                ],
            );
        }
    }

    // Enforce strict L -> R multiplier symmetry across every paired muscle bone
    for l_bone in &skeleton.bones {
        let Some(allowed) = allowed_axes_for_bone(l_bone) else {
            continue;
        };
        let Some(r_name) = get_mirror_bone_name(&l_bone.name) else {
            continue;
        };
        let Some(&r_bone) = by_name.get(r_name.as_str()) else {
            continue;
        };
        if allowed_axes_for_bone(r_bone).is_none() {
            continue;
        }
        let l_entry = clean.get(&l_bone.name).copied();
        let r_entry = clean.get(&r_name).copied();
        if l_entry.is_none() && r_entry.is_none() {
            continue;
        }
        let v0_l = get_vanilla_scale(base_pabc, l_bone);
        let v0_r = get_vanilla_scale(base_pabc, r_bone);
        let src_l = l_entry.unwrap_or(v0_l);
        let mut out_r = v0_r;
        let mut r_changed = false;
        for &ax in allowed {
            let denom = if v0_l[ax] == 0.0 { 1.0 } else { v0_l[ax] };
            let mult = src_l[ax] / denom;
            out_r[ax] = round_n(clamp_scale(v0_r[ax] * mult, v0_r[ax]), 6.0);
            if (out_r[ax] - v0_r[ax]).abs() > 1e-5 {
                r_changed = true;
            }
        }
        if r_changed {
            clean.insert(r_name, out_r);
        } else {
            clean.remove(&r_name);
        }
    }

    clean
}

pub type CustomPabcResult = (Vec<u8>, usize, BTreeMap<String, [f64; 3]>);

/// Builds a native `1_phm` single-table `.pabc` (`82,344` B, `ver=0x01000134`, `420` bones)
/// using SSC 3x3 basis scaling (leaving translation `+52..+60` bit-identical) and
/// propagating `invParentScale` (`+184..+192`) onto all children of modified muscle bones.
pub fn build_custom_pabc(
    skeleton: &SkeletonData,
    base_buf: &[u8],
    raw_bone_scales: &BTreeMap<String, [f64; 3]>,
) -> Result<CustomPabcResult, String> {
    if base_buf.len() != NATIVE_PABC_LEN
        || read_u32(base_buf, 4) != NATIVE_PABC_VER
        || read_u32(base_buf, 16) != NATIVE_PABC_COUNT
    {
        return Err("Invalid native 1_phm base .pabc template".into());
    }

    let clean_overrides = sanitize_bone_scales(skeleton, base_buf, raw_bone_scales);
    let mut out = base_buf.to_vec();
    let mut modified_count = 0usize;

    // Pass 1: scale M1 rows 0, 1, 2 and (+172,+176,+180) ONLY
    for bone in &skeleton.bones {
        if let Some(ov) = clean_overrides.get(&bone.name) {
            if bone.p03_idx < 0 {
                continue;
            }
            let p_base = 20 + bone.p03_idx as usize * RECORD_SIZE;
            let sx0 = read_f32(base_buf, p_base + 172) as f64;
            let sy0 = read_f32(base_buf, p_base + 176) as f64;
            let sz0 = read_f32(base_buf, p_base + 180) as f64;
            let (sx, sy, sz) = (ov[0], ov[1], ov[2]);
            let (rx, ry, rz) = (sx / sx0, sy / sy0, sz / sz0);

            for c in 0..3 {
                write_f32(
                    &mut out,
                    p_base + 4 + c * 4,
                    (read_f32(base_buf, p_base + 4 + c * 4) as f64 * rx) as f32,
                );
                write_f32(
                    &mut out,
                    p_base + 20 + c * 4,
                    (read_f32(base_buf, p_base + 20 + c * 4) as f64 * ry) as f32,
                );
                write_f32(
                    &mut out,
                    p_base + 36 + c * 4,
                    (read_f32(base_buf, p_base + 36 + c * 4) as f64 * rz) as f32,
                );
            }
            write_f32(&mut out, p_base + 172, sx as f32);
            write_f32(&mut out, p_base + 176, sy as f32);
            write_f32(&mut out, p_base + 180, sz as f32);
            modified_count += 1;
        }
    }

    // Pass 2: update invParentScale (+184,+188,+192) on every child whose trueParent changed
    for bone in &skeleton.bones {
        if bone.p03_idx < 0 || bone.true_parent < 0 {
            continue;
        }
        let parent_bone = &skeleton.bones[bone.true_parent as usize];
        if parent_bone.p03_idx < 0 || !clean_overrides.contains_key(&parent_bone.name) {
            continue;
        }
        let p_base = 20 + parent_bone.p03_idx as usize * RECORD_SIZE;
        let c_base = 20 + bone.p03_idx as usize * RECORD_SIZE;
        let psx = read_f32(&out, p_base + 172);
        let psy = read_f32(&out, p_base + 176);
        let psz = read_f32(&out, p_base + 180);
        write_f32(&mut out, c_base + 184, 1.0 / psx);
        write_f32(&mut out, c_base + 188, 1.0 / psy);
        write_f32(&mut out, c_base + 192, 1.0 / psz);
    }

    Ok((out, modified_count, clean_overrides))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mirror_bone_name_and_allowlist() {
        assert_eq!(
            get_mirror_bone_name("Bip01 L Thigh_Side"),
            Some("Bip01 R Thigh_Side".into())
        );
        assert_eq!(
            get_mirror_bone_name("Bip01 L Calf_Back_L"),
            Some("Bip01 R Calf_Back_R".into())
        );
        assert_eq!(
            get_mirror_bone_name("Bip01 L Calf_Back_R_Dummy"),
            Some("Bip01 R Calf_Back_L_Dummy".into())
        );
        assert_eq!(get_mirror_bone_name("Bip01 Spine2_Sub"), None);

        let structural = BoneEntry {
            idx: 0,
            pom_idx: 0,
            p03_idx: 0,
            hash: 0,
            name: "Bip01 L UpperArm".into(),
            parent: -1,
            true_parent: -1,
            is_head_bone: false,
            inv_bind_m1: [0.0; 16],
            brawler_m1: [0.0; 16],
            brawler_m2: [0.0; 16],
            brawler_scale: [1.0; 3],
        };
        assert!(allowed_axes_for_bone(&structural).is_none());

        let chest = BoneEntry {
            name: "Bip01 L Chest".into(),
            ..structural.clone()
        };
        assert_eq!(allowed_axes_for_bone(&chest), Some(&[0, 1, 2][..]));

        let lat = BoneEntry {
            name: "Bip01 Spine2_Sub".into(),
            ..structural.clone()
        };
        assert_eq!(allowed_axes_for_bone(&lat), Some(&[1, 2][..]));

        let head_bone = BoneEntry {
            name: "Bip01 L Chest".into(),
            is_head_bone: true,
            ..structural
        };
        assert!(allowed_axes_for_bone(&head_bone).is_none());
    }

    #[test]
    fn test_build_skeleton_rejects_short_p03_pabc_without_panicking() {
        let pom = vec![0u8; 161_140];
        let err = build_skeleton_and_base_pabcs(&[], &[], &pom, &[], &[], &[])
            .err()
            .expect("expected short p03 error");
        assert!(
            err.contains("Unexpected vanilla phm_00_nude_01_0003.pabc"),
            "unexpected error: {err}"
        );
    }
}
