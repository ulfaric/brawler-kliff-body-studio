//! `.pac` LOD 0 mesh extraction into aligned `meshes.bin` + `meshes_meta.json`.

use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

use crate::crypto::lz4_block_decompress;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmeshMeta {
    pub name: String,
    pub vert_start: usize,
    pub vert_count: usize,
    pub idx_start: usize,
    pub idx_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshMeta {
    pub pac: String,
    pub vert_count: usize,
    pub idx_count: usize,
    pub pos_offset: usize,
    pub uv_offset: usize,
    pub bones_offset: usize,
    pub weights_offset: usize,
    pub indices_offset: usize,
    pub submeshes: Vec<SubmeshMeta>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshesMetaFile {
    pub total_bytes: usize,
    pub flipped_winding: bool,
    pub meshes: BTreeMap<String, MeshMeta>,
}

struct PacSubHeader {
    name1: String,
    min: [f32; 3],
    ext: [f32; 3],
    v0: usize,
    i0: usize,
}

struct ExtractedMesh {
    pac: String,
    pos: Vec<f32>,
    uv: Vec<f32>,
    bones: Vec<i16>,
    weights: Vec<f32>,
    indices: Vec<u32>,
    submeshes: Vec<SubmeshMeta>,
}

#[inline]
fn read_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn read_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn decode_half(u: u16) -> f32 {
    let s = ((u & 0x8000) >> 15) as i32;
    let e = ((u & 0x7C00) >> 10) as i32;
    let f = (u & 0x03FF) as f32;
    let sign = if s != 0 { -1.0f32 } else { 1.0f32 };
    if e == 0 {
        sign * 2f32.powi(-14) * (f / 1024.0)
    } else if e == 31 {
        if f != 0.0 {
            0.0
        } else {
            sign * 65504.0
        }
    } else {
        sign * 2f32.powi(e - 15) * (1.0 + f / 1024.0)
    }
}

#[inline]
fn checked_u8(buf: &[u8], off: usize) -> Result<u8, String> {
    buf.get(off)
        .copied()
        .ok_or_else(|| format!("PAC header truncated reading u8 at offset {off}"))
}

#[inline]
fn checked_u16(buf: &[u8], off: usize) -> Result<u16, String> {
    let slice = buf
        .get(off..off + 2)
        .ok_or_else(|| format!("PAC header truncated reading u16 at offset {off}"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

#[inline]
fn checked_skip(buf: &[u8], off: usize, len: usize) -> Result<usize, String> {
    let next = off
        .checked_add(len)
        .ok_or_else(|| "PAC header offset overflow".to_string())?;
    if next > buf.len() {
        return Err(format!(
            "PAC header truncated: need {next} bytes, got {}",
            buf.len()
        ));
    }
    Ok(next)
}

fn read_pac_header_and_bones(buf: &[u8]) -> Result<(usize, Vec<PacSubHeader>, Vec<u32>), String> {
    if buf.len() < 100 {
        return Err("PAC buffer too short".into());
    }
    let lod_count = buf[84] as usize;
    if lod_count == 0 {
        return Err("PAC header has 0 LOD entries".into());
    }
    let lod0_offset = read_u32(buf, 85) as usize;
    if lod0_offset > buf.len() {
        return Err(format!(
            "PAC lod0_offset out of bounds: {lod0_offset} > {}",
            buf.len()
        ));
    }
    let lod_table_bytes = lod_count
        .checked_mul(8)
        .ok_or_else(|| "PAC lod table size overflow".to_string())?;
    let mut p = checked_skip(buf, 85, lod_table_bytes)?;
    let sub_count = checked_u16(buf, p)? as usize;
    p = checked_skip(buf, p, 2)?;
    let mut subs = Vec::with_capacity(sub_count.min(buf.len().saturating_sub(p) / 40 + 1));
    for _ in 0..sub_count {
        let l1 = checked_u8(buf, p)? as usize;
        p = checked_skip(buf, p, 1)?;
        let name_end = checked_skip(buf, p, l1)?;
        let name1 = String::from_utf8_lossy(&buf[p..name_end]).into_owned();
        p = name_end;
        let l2 = checked_u8(buf, p)? as usize;
        p = checked_skip(buf, p, 1)?;
        p = checked_skip(buf, p, l2)?;
        p = checked_skip(buf, p, 3)?;
        let mut fl = [0.0f32; 8];
        for slot in &mut fl {
            let slice = buf
                .get(p..p + 4)
                .ok_or_else(|| format!("PAC header truncated reading f32 at offset {p}"))?;
            *slot = f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
            p = checked_skip(buf, p, 4)?;
        }
        let sub_lods = checked_u8(buf, p)? as usize;
        if sub_lods == 0 {
            return Err("PAC submesh has 0 LOD entries".into());
        }
        p = checked_skip(buf, p, 1 + 4)?; // 4-byte lodRemap
        let v_bytes = sub_lods
            .checked_mul(2)
            .ok_or_else(|| "PAC submesh vertex count table overflow".to_string())?;
        let _ = checked_skip(buf, p, v_bytes)?;
        let v0 = read_u16(buf, p) as usize;
        p += v_bytes;
        let i_bytes = sub_lods
            .checked_mul(4)
            .ok_or_else(|| "PAC submesh index count table overflow".to_string())?;
        let _ = checked_skip(buf, p, i_bytes)?;
        let i0 = read_u32(buf, p) as usize;
        p += i_bytes;
        subs.push(PacSubHeader {
            name1,
            min: [fl[2], fl[3], fl[4]],
            ext: [fl[5], fl[6], fl[7]],
            v0,
            i0,
        });
    }
    let bone_count = checked_u16(buf, p)? as usize;
    p = checked_skip(buf, p, 2)?;
    let bone_bytes = bone_count
        .checked_mul(4)
        .ok_or_else(|| "PAC bone hash table overflow".to_string())?;
    let _ = checked_skip(buf, p, bone_bytes)?;
    let mut bone_hashes = Vec::with_capacity(bone_count);
    for _ in 0..bone_count {
        bone_hashes.push(read_u32(buf, p));
        p += 4;
    }
    Ok((lod0_offset, subs, bone_hashes))
}

fn compute_signed_volume_sum(pos: &[f32], indices: &[u32], cx: f64, cy: f64, cz: f64) -> f64 {
    let mut sum = 0.0f64;
    for t in indices.as_chunks::<3>().0 {
        let a = t[0] as usize * 3;
        let b = t[1] as usize * 3;
        let c = t[2] as usize * 3;
        let (ax, ay, az) = (pos[a] as f64, pos[a + 1] as f64, pos[a + 2] as f64);
        let (ux, uy, uz) = (
            pos[b] as f64 - ax,
            pos[b + 1] as f64 - ay,
            pos[b + 2] as f64 - az,
        );
        let (vx, vy, vz) = (
            pos[c] as f64 - ax,
            pos[c + 1] as f64 - ay,
            pos[c + 2] as f64 - az,
        );
        let nx = uy * vz - uz * vy;
        let ny = uz * vx - ux * vz;
        let nz = ux * vy - uy * vx;
        sum += (ax - cx) * nx + (ay - cy) * ny + (az - cz) * nz;
    }
    sum
}

pub fn push_aligned(out: &mut Vec<u8>, bytes: &[u8]) -> usize {
    let start = out.len();
    out.extend_from_slice(bytes);
    let pad = (4 - (out.len() % 4)) % 4;
    if pad > 0 {
        out.resize(out.len() + pad, 0);
    }
    start
}

fn slice_bytes<T>(v: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

pub const MESH_DEFS: &[(&str, &str, bool)] = &[
    ("body", "phm_00_nude_00_0001", false),
    ("underwear", "phm_00_uw_00_0001", false),
    ("head_myurdin", "phm_00_head_00_0418", true),
    ("head_kliff", "phm_00_head_00_0001_macduff", true),
    ("eye_left", "phm_00_eyeleft_00_0001", false),
    ("eye_right", "phm_00_eyeright_00_0001", false),
    ("tooth", "phm_00_tooth_00_0001", false),
    ("eyebrow_myurdin", "phm_00_eyebrow_00_0003", false),
    ("eyebrow_kliff", "phm_00_eyebrow_00_0002", false),
];

pub struct PackedMeshes {
    pub bin: Vec<u8>,
    pub meta: MeshesMetaFile,
    pub eye_left_pos: Vec<f32>,
    pub eye_left_uv: Vec<f32>,
}

pub fn extract_and_pack_meshes(
    pac_buffers: &HashMap<&str, Vec<u8>>,
    hash_to_bone_idx: &HashMap<u32, usize>,
) -> Result<PackedMeshes, String> {
    let mut extracted: HashMap<&str, ExtractedMesh> = HashMap::new();
    let eye_cover_re = regex::Regex::new(r"(?i)eye_?cover").unwrap();

    for &(key, pac_name, skip_eye_cover) in MESH_DEFS {
        let buf = pac_buffers
            .get(pac_name)
            .ok_or_else(|| format!("Missing PAC buffer: {pac_name}"))?;
        let (lod0_offset, subs, bone_hashes) = read_pac_header_and_bones(buf)?;
        let global_palette: Vec<i32> = bone_hashes
            .iter()
            .map(|h| hash_to_bone_idx.get(h).map(|&i| i as i32).unwrap_or(-1))
            .collect();

        let total_verts = subs
            .iter()
            .try_fold(0usize, |acc, s| acc.checked_add(s.v0))
            .ok_or_else(|| format!("PAC vertex count overflow in {pac_name}"))?;
        let total_idx = subs
            .iter()
            .try_fold(0usize, |acc, s| acc.checked_add(s.i0))
            .ok_or_else(|| format!("PAC index count overflow in {pac_name}"))?;
        let vert_bytes = total_verts
            .checked_mul(40)
            .ok_or_else(|| format!("PAC vertex buffer size overflow in {pac_name}"))?;
        let idx_bytes = total_idx
            .checked_mul(2)
            .ok_or_else(|| format!("PAC index buffer size overflow in {pac_name}"))?;
        let lod0_need = vert_bytes
            .checked_add(idx_bytes)
            .ok_or_else(|| format!("PAC LOD0 buffer size overflow in {pac_name}"))?;
        let lod0_end = lod0_offset
            .checked_add(lod0_need)
            .ok_or_else(|| format!("PAC LOD0 offset overflow in {pac_name}"))?;

        let decomp_holder: Vec<u8>;
        let (lod_buf, mut v_cursor, mut i_cursor): (&[u8], usize, usize) = if lod0_end > buf.len() {
            decomp_holder = lz4_block_decompress(&buf[lod0_offset..], lod0_need)?;
            (&decomp_holder, 0, vert_bytes)
        } else {
            (buf.as_slice(), lod0_offset, lod0_offset + vert_bytes)
        };

        let mut pos_arr = Vec::new();
        let mut uv_arr = Vec::new();
        let mut bone_arr = Vec::new();
        let mut weight_arr = Vec::new();
        let mut idx_arr = Vec::new();
        let mut sub_meta = Vec::new();
        let mut out_vert_offset = 0usize;
        let mut unmapped_verts = 0usize;

        for s in &subs {
            let skip = skip_eye_cover && eye_cover_re.is_match(&s.name1);
            if !skip {
                let start_v = out_vert_offset;
                let start_i = idx_arr.len();
                for i in 0..s.v0 {
                    let vb = v_cursor + i * 40;
                    let x = (s.min[0] as f64
                        + (read_u16(lod_buf, vb) as f64 / 32767.0) * s.ext[0] as f64)
                        as f32;
                    let y = (s.min[1] as f64
                        + (read_u16(lod_buf, vb + 2) as f64 / 32767.0) * s.ext[1] as f64)
                        as f32;
                    let z = (s.min[2] as f64
                        + (read_u16(lod_buf, vb + 4) as f64 / 32767.0) * s.ext[2] as f64)
                        as f32;
                    pos_arr.extend_from_slice(&[x, y, z]);

                    let u = decode_half(read_u16(lod_buf, vb + 8));
                    let v = decode_half(read_u16(lod_buf, vb + 10));
                    uv_arr.extend_from_slice(&[u, v]);

                    let u0 = read_u32(lod_buf, vb + 20);
                    let u1 = read_u32(lod_buf, vb + 24);
                    let pal_idx = [
                        (u0 & 0x3FF) as usize,
                        ((u0 >> 10) & 0x3FF) as usize,
                        ((u0 >> 20) & 0x3FF) as usize,
                        (u1 & 0x3FF) as usize,
                        ((u1 >> 10) & 0x3FF) as usize,
                        ((u1 >> 20) & 0x3FF) as usize,
                    ];

                    let mut raw_w = [0u8; 6];
                    let mut w_sum = 0u32;
                    for k in 0..6 {
                        raw_w[k] = lod_buf[vb + 28 + k];
                        w_sum += raw_w[k] as u32;
                    }
                    let mut has_unmapped = false;
                    for k in 0..6 {
                        let g_idx = if raw_w[k] > 0 && pal_idx[k] < global_palette.len() {
                            global_palette[pal_idx[k]]
                        } else {
                            -1
                        };
                        if raw_w[k] > 0 && g_idx < 0 {
                            has_unmapped = true;
                        }
                        bone_arr.push(g_idx as i16);
                        let wf = if w_sum > 0 {
                            (raw_w[k] as f64 / w_sum as f64) as f32
                        } else if k == 0 {
                            1.0
                        } else {
                            0.0
                        };
                        weight_arr.push(wf);
                    }
                    if has_unmapped {
                        unmapped_verts += 1;
                    }
                }
                for k in 0..s.i0 {
                    let li = read_u16(lod_buf, i_cursor + k * 2) as usize;
                    if li >= s.v0 {
                        return Err(format!(
                            "Index out of bounds in {pac_name}/{}: {li} >= {}",
                            s.name1, s.v0
                        ));
                    }
                    idx_arr.push((start_v + li) as u32);
                }
                out_vert_offset += s.v0;
                sub_meta.push(SubmeshMeta {
                    name: s.name1.clone(),
                    vert_start: start_v,
                    vert_count: s.v0,
                    idx_start: start_i,
                    idx_count: s.i0,
                });
            }
            v_cursor += s.v0 * 40;
            i_cursor += s.i0 * 2;
        }

        if unmapped_verts > 0 {
            return Err(format!(
                "Mesh {key} has {unmapped_verts} unmapped vertices!"
            ));
        }

        extracted.insert(
            key,
            ExtractedMesh {
                pac: pac_name.to_string(),
                pos: pos_arr,
                uv: uv_arr,
                bones: bone_arr,
                weights: weight_arr,
                indices: idx_arr,
                submeshes: sub_meta,
            },
        );
    }

    // Check outward winding on body torso submesh
    let should_flip = {
        let body = &extracted["body"];
        let torso = body
            .submeshes
            .last()
            .ok_or_else(|| "Body mesh has no submeshes".to_string())?;
        let sum = compute_signed_volume_sum(
            &body.pos,
            &body.indices[torso.idx_start..torso.idx_start + torso.idx_count],
            0.0,
            0.9,
            0.0,
        );
        sum < 0.0
    };
    if should_flip {
        for m in extracted.values_mut() {
            for t in m.indices.as_chunks_mut::<3>().0 {
                t.swap(1, 2);
            }
        }
    }

    let eye_left_pos = extracted["eye_left"].pos.clone();
    let eye_left_uv = extracted["eye_left"].uv.clone();

    let mut bin = Vec::with_capacity(2_800_000);
    let mut meta_map = BTreeMap::new();
    for &(key, _, _) in MESH_DEFS {
        let m = &extracted[key];
        let vert_count = m.pos.len() / 3;
        let idx_count = m.indices.len();
        let pos_offset = push_aligned(&mut bin, slice_bytes(&m.pos));
        let uv_offset = push_aligned(&mut bin, slice_bytes(&m.uv));
        let bones_offset = push_aligned(&mut bin, slice_bytes(&m.bones));
        let weights_offset = push_aligned(&mut bin, slice_bytes(&m.weights));
        let indices_offset = push_aligned(&mut bin, slice_bytes(&m.indices));
        meta_map.insert(
            key.to_string(),
            MeshMeta {
                pac: m.pac.clone(),
                vert_count,
                idx_count,
                pos_offset,
                uv_offset,
                bones_offset,
                weights_offset,
                indices_offset,
                submeshes: m.submeshes.clone(),
            },
        );
    }

    let total_bytes = bin.len();
    Ok(PackedMeshes {
        bin,
        meta: MeshesMetaFile {
            total_bytes,
            flipped_winding: should_flip,
            meshes: meta_map,
        },
        eye_left_pos,
        eye_left_uv,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_and_pack_meshes_rejects_truncated_pac_header() {
        let hashes = HashMap::new();

        // Case 1: lod_count OOB in header
        let mut bad_lod = vec![0u8; 100];
        bad_lod[84] = 2;
        let mut pacs = HashMap::new();
        pacs.insert("phm_00_nude_00_0001", bad_lod);
        let err1 = extract_and_pack_meshes(&pacs, &hashes)
            .err()
            .expect("expected lod_count OOB error");
        assert!(err1.contains("truncated"), "unexpected error: {err1}");

        // Case 2: lod0_offset past end of buffer
        let mut bad_off = vec![0u8; 100];
        bad_off[84] = 1;
        bad_off[85..89].copy_from_slice(&500u32.to_le_bytes());
        let mut pacs2 = HashMap::new();
        pacs2.insert("phm_00_nude_00_0001", bad_off);
        let err2 = extract_and_pack_meshes(&pacs2, &hashes)
            .err()
            .expect("expected lod0_offset OOB error");
        assert!(
            err2.contains("lod0_offset out of bounds"),
            "unexpected error: {err2}"
        );

        // Case 3: valid 0-submesh body mesh returns Err instead of panicking on submeshes.last().unwrap()
        let mut empty_sub = vec![0u8; 100];
        empty_sub[84] = 1;
        empty_sub[85..89].copy_from_slice(&97u32.to_le_bytes());
        let mut pacs3 = HashMap::new();
        for &(_, pac_name, _) in MESH_DEFS {
            pacs3.insert(pac_name, empty_sub.clone());
        }
        let err = extract_and_pack_meshes(&pacs3, &hashes)
            .err()
            .expect("expected 0-submesh body error");
        assert!(err.contains("no submeshes"), "unexpected error: {err}");

        // Case 4 (R2-05): lod_count == 0
        let mut zero_lod = vec![0u8; 100];
        zero_lod[84] = 0;
        let mut pacs4 = HashMap::new();
        pacs4.insert("phm_00_nude_00_0001", zero_lod);
        let err4 = extract_and_pack_meshes(&pacs4, &hashes)
            .err()
            .expect("expected 0 LOD error");
        assert!(err4.contains("0 LOD"), "unexpected error: {err4}");
    }
}
