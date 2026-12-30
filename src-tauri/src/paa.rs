//! Byte-exact decoder, encoder, and FK pose sampler for Crimson Desert `PAR ` v0x01000302 `.paa` files.
//! Supports both full-precision clips and compact `_lod.paa` clips (flag bit 0x400).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::pab::{bone_hash, PabSkeleton};

pub const PAR_MAGIC: &[u8; 4] = b"PAR ";
pub const PAA_VERSION: u32 = 0x0100_0302;
pub const PAA_SENTINEL: [u8; 8] = [2, 3, 4, 5, 6, 7, 8, 9];

pub const PAA_FLAG_START_END_TRS: u32 = 0x0000_0001;
pub const PAA_FLAG_PELVIS_HEIGHT: u32 = 0x0000_0002;
pub const PAA_FLAG_SKEL_PATH: u32 = 0x0000_0040;
pub const PAA_FLAG_EXT_HEADER: u32 = 0x0000_0100;
pub const PAA_FLAG_LOD: u32 = 0x0000_0400;
pub const PAA_FLAG_TAG_STRING: u32 = 0x8000_0000;

pub const FPS_DEFAULT: f32 = 30.0;
pub const PHM_SKEL_PATH: &str = "character/model/1_pc/1_phm/phm_01.pab";

#[inline]
pub fn f16_to_f32(h: u16) -> f32 {
    let s = ((h & 0x8000) >> 15) as u32;
    let e = ((h & 0x7C00) >> 10) as i32;
    let f = (h & 0x03FF) as f32;
    let sign = if s != 0 { -1.0f32 } else { 1.0f32 };
    if e == 0 {
        sign * (2.0f32).powi(-14) * (f / 1024.0)
    } else if e == 31 {
        if f != 0.0 {
            f32::NAN
        } else {
            sign * f32::INFINITY
        }
    } else {
        sign * (2.0f32).powi(e - 15) * (1.0 + f / 1024.0)
    }
}

#[inline]
pub fn f32_to_f16(val: f32) -> u16 {
    let x = val.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let mut exp = (((x >> 23) & 0xFF) as i32) - 127 + 15;
    let mut mant = x & 0x007F_FFFF;
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        mant = (mant | 0x0080_0000) >> (1 - exp);
        return sign | (((mant + 0x1000) >> 13) as u16);
    }
    if exp >= 31 {
        if ((x >> 23) & 0xFF) == 0xFF && mant != 0 {
            return sign | 0x7E00;
        }
        return sign | 0x7C00;
    }
    let rounded = (mant + 0x1000) >> 13;
    if rounded == 0x400 {
        exp += 1;
        if exp >= 31 {
            return sign | 0x7C00;
        }
        return sign | ((exp as u16) << 10);
    }
    sign | ((exp as u16) << 10) | (rounded as u16)
}

#[inline]
fn read_u16(buf: &[u8], off: usize) -> Result<u16, String> {
    if off + 2 > buf.len() {
        return Err(format!(".paa read_u16 out of bounds at {off}"));
    }
    Ok(u16::from_le_bytes([buf[off], buf[off + 1]]))
}

#[inline]
fn read_u32(buf: &[u8], off: usize) -> Result<u32, String> {
    if off + 4 > buf.len() {
        return Err(format!(".paa read_u32 out of bounds at {off}"));
    }
    Ok(u32::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
    ]))
}

#[inline]
fn read_f32(buf: &[u8], off: usize) -> Result<f32, String> {
    Ok(f32::from_bits(read_u32(buf, off)?))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaaTrs {
    pub scale: [f32; 3],
    pub rot: [f32; 4],
    pub pos: [f32; 3],
}

impl Default for PaaTrs {
    fn default() -> Self {
        Self {
            scale: [1.0, 1.0, 1.0],
            rot: [0.0, 0.0, 0.0, 1.0],
            pos: [0.0, 0.0, 0.0],
        }
    }
}

#[derive(Debug, Clone)]
pub struct Vec3Key {
    pub frame: u16,
    pub raw_f16: Option<[u16; 3]>,
    pub raw_i8: Option<[i8; 3]>,
    pub tag: Option<u16>,
    pub value: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct QuatKey {
    pub frame: u16,
    pub raw_f16: Option<[u16; 4]>,
    pub raw_i8: Option<[i8; 4]>,
    pub value: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct PaaTrack {
    pub hash: u32,
    pub is_sub_track: bool,
    pub compact: bool,
    pub scales: Vec<Vec3Key>,
    pub rots: Vec<QuatKey>,
    pub poss: Vec<Vec3Key>,
}

#[derive(Debug, Clone)]
pub struct PaaClip {
    pub version: u32,
    pub sentinel: [u8; 8],
    pub flags: u32,
    pub is_lod: bool,
    pub tag_bytes: Option<Vec<u8>>,
    pub ext_header: Option<[u8; 8]>,
    pub start_trs: Option<PaaTrs>,
    pub end_trs: Option<PaaTrs>,
    pub pelvis_height: Option<f32>,
    pub skel_path: Option<String>,
    pub duration: f32,
    pub ext_post_dur: Option<Vec<u8>>,
    pub post_count_pad: Option<u32>,
    pub payload_size_header: u32,
    pub tracks: Vec<PaaTrack>,
    pub sub_tracks: Vec<PaaTrack>,
}

/// Authored keyframe curve JSON format (100% original animation data, zero game assets).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthoredVec3Key {
    pub frame: u16,
    pub value: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthoredQuatKey {
    pub frame: u16,
    pub value: [f32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthoredTrack {
    pub bone: String,
    #[serde(default)]
    pub scales: Vec<AuthoredVec3Key>,
    #[serde(default)]
    pub rots: Vec<AuthoredQuatKey>,
    #[serde(default)]
    pub poss: Vec<AuthoredVec3Key>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthoredRoleClip {
    pub duration: f32,
    pub frame_count: u16,
    #[serde(default = "default_fps")]
    pub fps: f32,
    #[serde(default = "default_pelvis_height")]
    pub pelvis_height: f32,
    #[serde(default)]
    pub start_trs: PaaTrs,
    #[serde(default)]
    pub end_trs: PaaTrs,
    pub tracks: Vec<AuthoredTrack>,
}

fn default_fps() -> f32 {
    FPS_DEFAULT
}

fn default_pelvis_height() -> f32 {
    0.97225
}

fn read_trs(buf: &[u8], off: usize) -> Result<PaaTrs, String> {
    Ok(PaaTrs {
        scale: [
            read_f32(buf, off)?,
            read_f32(buf, off + 4)?,
            read_f32(buf, off + 8)?,
        ],
        rot: [
            read_f32(buf, off + 12)?,
            read_f32(buf, off + 16)?,
            read_f32(buf, off + 20)?,
            read_f32(buf, off + 24)?,
        ],
        pos: [
            read_f32(buf, off + 28)?,
            read_f32(buf, off + 32)?,
            read_f32(buf, off + 36)?,
        ],
    })
}

fn write_trs(out: &mut Vec<u8>, trs: &PaaTrs) {
    for v in trs.scale {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in trs.rot {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in trs.pos {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn read_full_track(
    buf: &[u8],
    mut off: usize,
    is_sub_track: bool,
) -> Result<(PaaTrack, usize), String> {
    let hash = read_u32(buf, off)?;
    off += 4;

    let n_scale = read_u16(buf, off)? as usize;
    off += 2;
    let mut scales = Vec::with_capacity(n_scale);
    for _ in 0..n_scale {
        let frame = read_u16(buf, off)?;
        let sx = read_u16(buf, off + 2)?;
        let sy = read_u16(buf, off + 4)?;
        let sz = read_u16(buf, off + 6)?;
        scales.push(Vec3Key {
            frame,
            raw_f16: Some([sx, sy, sz]),
            raw_i8: None,
            tag: None,
            value: [f16_to_f32(sx), f16_to_f32(sy), f16_to_f32(sz)],
        });
        off += 8;
    }

    let n_rot = read_u16(buf, off)? as usize;
    off += 2;
    let mut rots = Vec::with_capacity(n_rot);
    for _ in 0..n_rot {
        let frame = read_u16(buf, off)?;
        let rx = read_u16(buf, off + 2)?;
        let ry = read_u16(buf, off + 4)?;
        let rz = read_u16(buf, off + 6)?;
        let rw = read_u16(buf, off + 8)?;
        rots.push(QuatKey {
            frame,
            raw_f16: Some([rx, ry, rz, rw]),
            raw_i8: None,
            value: [
                f16_to_f32(rx),
                f16_to_f32(ry),
                f16_to_f32(rz),
                f16_to_f32(rw),
            ],
        });
        off += 10;
    }

    let n_pos = read_u16(buf, off)? as usize;
    off += 2;
    let mut poss = Vec::with_capacity(n_pos);
    if is_sub_track {
        for _ in 0..n_pos {
            let frame = read_u16(buf, off)?;
            let tag = read_u16(buf, off + 2)?;
            let px = read_f32(buf, off + 4)?;
            let py = read_f32(buf, off + 8)?;
            let pz = read_f32(buf, off + 12)?;
            poss.push(Vec3Key {
                frame,
                raw_f16: None,
                raw_i8: None,
                tag: Some(tag),
                value: [px, py, pz],
            });
            off += 16;
        }
    } else {
        for _ in 0..n_pos {
            let frame = read_u16(buf, off)?;
            let px = read_u16(buf, off + 2)?;
            let py = read_u16(buf, off + 4)?;
            let pz = read_u16(buf, off + 6)?;
            poss.push(Vec3Key {
                frame,
                raw_f16: Some([px, py, pz]),
                raw_i8: None,
                tag: None,
                value: [f16_to_f32(px), f16_to_f32(py), f16_to_f32(pz)],
            });
            off += 8;
        }
    }

    Ok((
        PaaTrack {
            hash,
            is_sub_track,
            compact: false,
            scales,
            rots,
            poss,
        },
        off,
    ))
}

fn read_compact_lod_track(buf: &[u8], mut off: usize) -> Result<(PaaTrack, usize), String> {
    let hash = read_u32(buf, off)?;
    off += 4;

    if off >= buf.len() {
        return Err(".paa LOD scale count out of bounds".into());
    }
    let n_scale = buf[off] as usize;
    off += 1;
    let mut scales = Vec::with_capacity(n_scale);
    for _ in 0..n_scale {
        if off + 4 > buf.len() {
            return Err(".paa LOD scale key out of bounds".into());
        }
        let frame = buf[off] as u16;
        let sx = buf[off + 1] as i8;
        let sy = buf[off + 2] as i8;
        let sz = buf[off + 3] as i8;
        scales.push(Vec3Key {
            frame,
            raw_f16: None,
            raw_i8: Some([sx, sy, sz]),
            tag: None,
            value: [sx as f32 / 64.0, sy as f32 / 64.0, sz as f32 / 64.0],
        });
        off += 4;
    }

    if off >= buf.len() {
        return Err(".paa LOD rot count out of bounds".into());
    }
    let n_rot = buf[off] as usize;
    off += 1;
    let mut rots = Vec::with_capacity(n_rot);
    for _ in 0..n_rot {
        if off + 5 > buf.len() {
            return Err(".paa LOD rot key out of bounds".into());
        }
        let frame = buf[off] as u16;
        let rx = buf[off + 1] as i8;
        let ry = buf[off + 2] as i8;
        let rz = buf[off + 3] as i8;
        let rw = buf[off + 4] as i8;
        rots.push(QuatKey {
            frame,
            raw_f16: None,
            raw_i8: Some([rx, ry, rz, rw]),
            value: [
                rx as f32 / 64.0,
                ry as f32 / 64.0,
                rz as f32 / 64.0,
                rw as f32 / 64.0,
            ],
        });
        off += 5;
    }

    if off >= buf.len() {
        return Err(".paa LOD pos count out of bounds".into());
    }
    let n_pos = buf[off] as usize;
    off += 1;
    let mut poss = Vec::with_capacity(n_pos);
    for _ in 0..n_pos {
        if off + 4 > buf.len() {
            return Err(".paa LOD pos key out of bounds".into());
        }
        let frame = buf[off] as u16;
        let px = buf[off + 1] as i8;
        let py = buf[off + 2] as i8;
        let pz = buf[off + 3] as i8;
        poss.push(Vec3Key {
            frame,
            raw_f16: None,
            raw_i8: Some([px, py, pz]),
            tag: None,
            value: [px as f32 / 64.0, py as f32 / 64.0, pz as f32 / 64.0],
        });
        off += 4;
    }

    Ok((
        PaaTrack {
            hash,
            is_sub_track: false,
            compact: true,
            scales,
            rots,
            poss,
        },
        off,
    ))
}

pub fn decode_paa(buf: &[u8]) -> Result<PaaClip, String> {
    if buf.len() < 24 || &buf[0..4] != PAR_MAGIC {
        return Err("Invalid .paa file (missing PAR magic).".into());
    }
    let version = read_u32(buf, 4)?;
    if version != PAA_VERSION {
        return Err(format!("Unsupported .paa version: 0x{version:08x}"));
    }
    let mut sentinel = [0u8; 8];
    sentinel.copy_from_slice(&buf[8..16]);
    let flags = read_u32(buf, 16)?;
    let is_lod = (flags & PAA_FLAG_LOD) != 0;
    let mut off = 20usize;

    let tag_bytes = if (flags & PAA_FLAG_TAG_STRING) != 0 {
        let tag_len = read_u16(buf, off)? as usize;
        off += 2;
        if off + tag_len > buf.len() {
            return Err(".paa tag string out of bounds".into());
        }
        let bytes = buf[off..off + tag_len].to_vec();
        off += tag_len;
        Some(bytes)
    } else {
        None
    };

    let ext_header = if is_lod && (flags & PAA_FLAG_EXT_HEADER) != 0 {
        if off + 8 > buf.len() {
            return Err(".paa ext_header out of bounds".into());
        }
        let mut h = [0u8; 8];
        h.copy_from_slice(&buf[off..off + 8]);
        off += 8;
        Some(h)
    } else {
        None
    };

    let (start_trs, end_trs) = if (flags & PAA_FLAG_START_END_TRS) != 0 {
        let s = read_trs(buf, off)?;
        let e = read_trs(buf, off + 40)?;
        off += 80;
        (Some(s), Some(e))
    } else {
        (None, None)
    };

    let pelvis_height = if (flags & PAA_FLAG_PELVIS_HEIGHT) != 0 {
        let h = read_f32(buf, off)?;
        off += 4;
        Some(h)
    } else {
        None
    };

    let skel_path = if (flags & PAA_FLAG_SKEL_PATH) != 0 {
        if off >= buf.len() {
            return Err(".paa skel_path len out of bounds".into());
        }
        let path_len = buf[off] as usize;
        off += 1;
        if off + path_len > buf.len() {
            return Err(".paa skel_path out of bounds".into());
        }
        let s = String::from_utf8_lossy(&buf[off..off + path_len]).into_owned();
        off += path_len;
        Some(s)
    } else {
        None
    };

    let duration = read_f32(buf, off)?;
    off += 4;

    let ext_post_dur = if is_lod {
        if off + 4 > buf.len() {
            return Err(".paa LOD ext_post_dur out of bounds".into());
        }
        let v = buf[off..off + 4].to_vec();
        off += 4;
        Some(v)
    } else if (flags & PAA_FLAG_EXT_HEADER) != 0 {
        if off + 6 > buf.len() {
            return Err(".paa ext_post_dur out of bounds".into());
        }
        let v = buf[off..off + 6].to_vec();
        off += 6;
        Some(v)
    } else {
        None
    };

    let track_count = read_u16(buf, off)? as usize;
    let sub_track_count = read_u16(buf, off + 2)? as usize;
    off += 4;

    let post_count_pad = if is_lod {
        let v = read_u32(buf, off)?;
        off += 4;
        Some(v)
    } else if (flags & PAA_FLAG_EXT_HEADER) != 0 {
        let v = read_u16(buf, off)? as u32;
        off += 2;
        Some(v)
    } else {
        None
    };

    let payload_size_header = read_u32(buf, off)?;
    off += 4;

    let mut tracks = Vec::with_capacity(track_count);
    for _ in 0..track_count {
        let (tr, next) = if is_lod {
            read_compact_lod_track(buf, off)?
        } else {
            read_full_track(buf, off, false)?
        };
        tracks.push(tr);
        off = next;
    }

    let mut sub_tracks = Vec::with_capacity(sub_track_count);
    for _ in 0..sub_track_count {
        let (tr, next) = read_full_track(buf, off, !is_lod)?;
        sub_tracks.push(tr);
        off = next;
    }

    if off != buf.len() {
        return Err(format!(
            "Trailing bytes in .paa: parsed {off}, total {} (flags=0x{flags:08x})",
            buf.len()
        ));
    }

    Ok(PaaClip {
        version,
        sentinel,
        flags,
        is_lod,
        tag_bytes,
        ext_header,
        start_trs,
        end_trs,
        pelvis_height,
        skel_path,
        duration,
        ext_post_dur,
        post_count_pad,
        payload_size_header,
        tracks,
        sub_tracks,
    })
}

fn full_track_size(t: &PaaTrack) -> usize {
    let pos_stride = if t.is_sub_track { 16 } else { 8 };
    10 + t.scales.len() * 8 + t.rots.len() * 10 + t.poss.len() * pos_stride
}

fn lod_track_size(t: &PaaTrack) -> usize {
    7 + t.scales.len() * 4 + t.rots.len() * 5 + t.poss.len() * 4
}

fn write_full_track(out: &mut Vec<u8>, t: &PaaTrack) {
    out.extend_from_slice(&t.hash.to_le_bytes());

    out.extend_from_slice(&(t.scales.len() as u16).to_le_bytes());
    for k in &t.scales {
        out.extend_from_slice(&k.frame.to_le_bytes());
        let raw = k.raw_f16.unwrap_or([
            f32_to_f16(k.value[0]),
            f32_to_f16(k.value[1]),
            f32_to_f16(k.value[2]),
        ]);
        for v in raw {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }

    out.extend_from_slice(&(t.rots.len() as u16).to_le_bytes());
    for k in &t.rots {
        out.extend_from_slice(&k.frame.to_le_bytes());
        let raw = k.raw_f16.unwrap_or([
            f32_to_f16(k.value[0]),
            f32_to_f16(k.value[1]),
            f32_to_f16(k.value[2]),
            f32_to_f16(k.value[3]),
        ]);
        for v in raw {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }

    out.extend_from_slice(&(t.poss.len() as u16).to_le_bytes());
    if t.is_sub_track {
        for k in &t.poss {
            out.extend_from_slice(&k.frame.to_le_bytes());
            out.extend_from_slice(&k.tag.unwrap_or(0).to_le_bytes());
            for v in k.value {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    } else {
        for k in &t.poss {
            out.extend_from_slice(&k.frame.to_le_bytes());
            let raw = k.raw_f16.unwrap_or([
                f32_to_f16(k.value[0]),
                f32_to_f16(k.value[1]),
                f32_to_f16(k.value[2]),
            ]);
            for v in raw {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
}

#[inline]
fn quant_i8(v: f32) -> i8 {
    (v * 64.0).round().clamp(-128.0, 127.0) as i8
}

fn write_compact_lod_track(out: &mut Vec<u8>, t: &PaaTrack) {
    out.extend_from_slice(&t.hash.to_le_bytes());

    out.push(t.scales.len().min(255) as u8);
    for k in t.scales.iter().take(255) {
        out.push(k.frame.min(255) as u8);
        let raw = k.raw_i8.unwrap_or([
            quant_i8(k.value[0]),
            quant_i8(k.value[1]),
            quant_i8(k.value[2]),
        ]);
        out.extend_from_slice(&[raw[0] as u8, raw[1] as u8, raw[2] as u8]);
    }

    out.push(t.rots.len().min(255) as u8);
    for k in t.rots.iter().take(255) {
        out.push(k.frame.min(255) as u8);
        let raw = k.raw_i8.unwrap_or([
            quant_i8(k.value[0]),
            quant_i8(k.value[1]),
            quant_i8(k.value[2]),
            quant_i8(k.value[3]),
        ]);
        out.extend_from_slice(&[raw[0] as u8, raw[1] as u8, raw[2] as u8, raw[3] as u8]);
    }

    out.push(t.poss.len().min(255) as u8);
    for k in t.poss.iter().take(255) {
        out.push(k.frame.min(255) as u8);
        let raw = k.raw_i8.unwrap_or([
            quant_i8(k.value[0]),
            quant_i8(k.value[1]),
            quant_i8(k.value[2]),
        ]);
        out.extend_from_slice(&[raw[0] as u8, raw[1] as u8, raw[2] as u8]);
    }
}

pub fn encode_paa(clip: &PaaClip) -> Vec<u8> {
    let flags = clip.flags;
    let is_lod = (flags & PAA_FLAG_LOD) != 0;

    let mut body_size = 0usize;
    for t in &clip.tracks {
        body_size += if is_lod {
            lod_track_size(t)
        } else {
            full_track_size(t)
        };
    }
    for t in &clip.sub_tracks {
        body_size += full_track_size(t);
    }

    let mut out = Vec::with_capacity(160 + body_size);
    out.extend_from_slice(PAR_MAGIC);
    out.extend_from_slice(&clip.version.to_le_bytes());
    out.extend_from_slice(&clip.sentinel);
    out.extend_from_slice(&flags.to_le_bytes());

    if (flags & PAA_FLAG_TAG_STRING) != 0 {
        let tb = clip.tag_bytes.as_deref().unwrap_or(&[]);
        out.extend_from_slice(&(tb.len() as u16).to_le_bytes());
        out.extend_from_slice(tb);
    }
    if is_lod && (flags & PAA_FLAG_EXT_HEADER) != 0 {
        let eh = clip.ext_header.unwrap_or([0u8; 8]);
        out.extend_from_slice(&eh);
    }
    if (flags & PAA_FLAG_START_END_TRS) != 0 {
        let def = PaaTrs::default();
        write_trs(&mut out, clip.start_trs.as_ref().unwrap_or(&def));
        write_trs(&mut out, clip.end_trs.as_ref().unwrap_or(&def));
    }
    if (flags & PAA_FLAG_PELVIS_HEIGHT) != 0 {
        out.extend_from_slice(&clip.pelvis_height.unwrap_or(0.0).to_le_bytes());
    }
    if (flags & PAA_FLAG_SKEL_PATH) != 0 {
        let pb = clip.skel_path.as_deref().unwrap_or("").as_bytes();
        out.push(pb.len() as u8);
        out.extend_from_slice(pb);
    }

    out.extend_from_slice(&clip.duration.to_le_bytes());

    if is_lod {
        let ep = clip.ext_post_dur.as_deref().unwrap_or(&[0, 0, 0, 0]);
        out.extend_from_slice(&ep[..4.min(ep.len())]);
        if ep.len() < 4 {
            out.resize(out.len() + (4 - ep.len()), 0);
        }
    } else if (flags & PAA_FLAG_EXT_HEADER) != 0 {
        let ep = clip.ext_post_dur.as_deref().unwrap_or(&[0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&ep[..6.min(ep.len())]);
        if ep.len() < 6 {
            out.resize(out.len() + (6 - ep.len()), 0);
        }
    }

    out.extend_from_slice(&(clip.tracks.len() as u16).to_le_bytes());
    out.extend_from_slice(&(clip.sub_tracks.len() as u16).to_le_bytes());

    if is_lod {
        out.extend_from_slice(&clip.post_count_pad.unwrap_or(0).to_le_bytes());
    } else if (flags & PAA_FLAG_EXT_HEADER) != 0 {
        out.extend_from_slice(&(clip.post_count_pad.unwrap_or(0) as u16).to_le_bytes());
    }

    let computed_payload = if is_lod {
        if clip.payload_size_header != 0 {
            clip.payload_size_header
        } else {
            body_size as u32
        }
    } else {
        (body_size - 10 * (clip.tracks.len() + clip.sub_tracks.len())) as u32
    };
    out.extend_from_slice(&computed_payload.to_le_bytes());

    for t in &clip.tracks {
        if is_lod {
            write_compact_lod_track(&mut out, t);
        } else {
            write_full_track(&mut out, t);
        }
    }
    for t in &clip.sub_tracks {
        write_full_track(&mut out, t);
    }

    out
}

/// Converts an original authored keyframe curve clip into BOTH full `.paa` and compact `*_lod.paa`
/// binaries matching Crimson Desert `1_phm` format (`PAR ` v`0x01000302`).
pub fn encode_custom_clip_pair(
    role: &AuthoredRoleClip,
    pab: &PabSkeleton,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    if !role.duration.is_finite() || role.duration <= 0.0 {
        return Err(format!("Invalid authored clip duration: {}", role.duration));
    }
    let mut full_tracks = Vec::with_capacity(role.tracks.len());
    let mut lod_tracks = Vec::with_capacity(role.tracks.len());

    for t in &role.tracks {
        let h = bone_hash(&t.bone);
        if pab.resolve_bone_idx(h).is_none() {
            return Err(format!(
                "Authored clip references unknown phm_01.pab bone: {}",
                t.bone
            ));
        }
        let scales: Vec<Vec3Key> = t
            .scales
            .iter()
            .map(|k| Vec3Key {
                frame: k.frame,
                raw_f16: None,
                raw_i8: None,
                tag: None,
                value: k.value,
            })
            .collect();
        let rots: Vec<QuatKey> = t
            .rots
            .iter()
            .map(|k| QuatKey {
                frame: k.frame,
                raw_f16: None,
                raw_i8: None,
                value: k.value,
            })
            .collect();
        let poss: Vec<Vec3Key> = t
            .poss
            .iter()
            .map(|k| Vec3Key {
                frame: k.frame,
                raw_f16: None,
                raw_i8: None,
                tag: None,
                value: k.value,
            })
            .collect();

        full_tracks.push(PaaTrack {
            hash: h,
            is_sub_track: false,
            compact: false,
            scales: scales.clone(),
            rots: rots.clone(),
            poss: poss.clone(),
        });

        // Compact LOD tracks use u8 counts & u8 frame indices (keep <= 255 keys per channel).
        let decimate_v = |keys: &[Vec3Key]| -> Vec<Vec3Key> {
            keys.iter()
                .filter(|k| k.frame <= 255)
                .take(255)
                .cloned()
                .collect()
        };
        let decimate_q = |keys: &[QuatKey]| -> Vec<QuatKey> {
            keys.iter()
                .filter(|k| k.frame <= 255)
                .take(255)
                .cloned()
                .collect()
        };
        lod_tracks.push(PaaTrack {
            hash: h,
            is_sub_track: false,
            compact: true,
            scales: decimate_v(&scales),
            rots: decimate_q(&rots),
            poss: decimate_v(&poss),
        });
    }

    let base_flags = PAA_FLAG_START_END_TRS | PAA_FLAG_PELVIS_HEIGHT | PAA_FLAG_SKEL_PATH;
    let full = PaaClip {
        version: PAA_VERSION,
        sentinel: PAA_SENTINEL,
        flags: base_flags,
        is_lod: false,
        tag_bytes: None,
        ext_header: None,
        start_trs: Some(role.start_trs.clone()),
        end_trs: Some(role.end_trs.clone()),
        pelvis_height: Some(role.pelvis_height),
        skel_path: Some(PHM_SKEL_PATH.into()),
        duration: role.duration,
        ext_post_dur: None,
        post_count_pad: None,
        payload_size_header: 0,
        tracks: full_tracks,
        sub_tracks: Vec::new(),
    };
    let lod = PaaClip {
        version: PAA_VERSION,
        sentinel: PAA_SENTINEL,
        flags: base_flags | PAA_FLAG_LOD,
        is_lod: true,
        tag_bytes: None,
        ext_header: None,
        start_trs: Some(role.start_trs.clone()),
        end_trs: Some(role.end_trs.clone()),
        pelvis_height: Some(role.pelvis_height),
        skel_path: Some(PHM_SKEL_PATH.into()),
        duration: role.duration,
        ext_post_dur: Some(vec![0, 0, 0, 0]),
        post_count_pad: Some(0),
        payload_size_header: 0,
        tracks: lod_tracks,
        sub_tracks: Vec::new(),
    };

    Ok((encode_paa(&full), encode_paa(&lod)))
}

// ---- Row-vector FK Pose Sampler (matches `pab` & WebGL2 frontend) ----

fn sample_vec3(keys: &[Vec3Key], frame: f32, fallback: [f32; 3]) -> [f32; 3] {
    if keys.is_empty() {
        return fallback;
    }
    if frame <= keys[0].frame as f32 {
        return keys[0].value;
    }
    let last = &keys[keys.len() - 1];
    if frame >= last.frame as f32 {
        return last.value;
    }
    for w in keys.windows(2) {
        let a = &w[0];
        let b = &w[1];
        if frame >= a.frame as f32 && frame <= b.frame as f32 {
            let span = (b.frame - a.frame) as f32;
            let t = if span > 0.0 {
                (frame - a.frame as f32) / span
            } else {
                0.0
            };
            return [
                a.value[0] + (b.value[0] - a.value[0]) * t,
                a.value[1] + (b.value[1] - a.value[1]) * t,
                a.value[2] + (b.value[2] - a.value[2]) * t,
            ];
        }
    }
    last.value
}

fn quat_norm(q: [f32; 4]) -> [f32; 4] {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len < 1e-8 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    }
}

fn quat_slerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let (mut bx, mut by, mut bz, mut bw) = (b[0], b[1], b[2], b[3]);
    let mut dot = a[0] * bx + a[1] * by + a[2] * bz + a[3] * bw;
    if dot < 0.0 {
        dot = -dot;
        bx = -bx;
        by = -by;
        bz = -bz;
        bw = -bw;
    }
    if dot > 0.9995 {
        return quat_norm([
            a[0] + (bx - a[0]) * t,
            a[1] + (by - a[1]) * t,
            a[2] + (bz - a[2]) * t,
            a[3] + (bw - a[3]) * t,
        ]);
    }
    let theta0 = dot.min(1.0).acos();
    let sin0 = theta0.sin();
    let w0 = ((1.0 - t) * theta0).sin() / sin0;
    let w1 = (t * theta0).sin() / sin0;
    [
        a[0] * w0 + bx * w1,
        a[1] * w0 + by * w1,
        a[2] * w0 + bz * w1,
        a[3] * w0 + bw * w1,
    ]
}

fn sample_quat(keys: &[QuatKey], frame: f32, fallback: [f32; 4]) -> [f32; 4] {
    if keys.is_empty() {
        return fallback;
    }
    if frame <= keys[0].frame as f32 {
        return quat_norm(keys[0].value);
    }
    let last = &keys[keys.len() - 1];
    if frame >= last.frame as f32 {
        return quat_norm(last.value);
    }
    for w in keys.windows(2) {
        let a = &w[0];
        let b = &w[1];
        if frame >= a.frame as f32 && frame <= b.frame as f32 {
            let span = (b.frame - a.frame) as f32;
            let t = if span > 0.0 {
                (frame - a.frame as f32) / span
            } else {
                0.0
            };
            return quat_slerp(quat_norm(a.value), quat_norm(b.value), t);
        }
    }
    quat_norm(last.value)
}

pub fn trs_to_mat4(scale: [f32; 3], rot: [f32; 4], pos: [f32; 3]) -> [f32; 16] {
    let [x, y, z, w] = rot;
    let [sx, sy, sz] = scale;
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    [
        (1.0 - 2.0 * (yy + zz)) * sx,
        2.0 * (xy + wz) * sx,
        2.0 * (xz - wy) * sx,
        0.0,
        2.0 * (xy - wz) * sy,
        (1.0 - 2.0 * (xx + zz)) * sy,
        2.0 * (yz + wx) * sy,
        0.0,
        2.0 * (xz + wy) * sz,
        2.0 * (yz - wx) * sz,
        (1.0 - 2.0 * (xx + yy)) * sz,
        0.0,
        pos[0],
        pos[1],
        pos[2],
        1.0,
    ]
}

pub fn mul_mat4(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for r in 0..4 {
        for c in 0..4 {
            out[r * 4 + c] = a[r * 4] * b[c]
                + a[r * 4 + 1] * b[4 + c]
                + a[r * 4 + 2] * b[8 + c]
                + a[r * 4 + 3] * b[12 + c];
        }
    }
    out
}

pub fn sample_pose(clip: &PaaClip, pab: &PabSkeleton, time_sec: f32) -> Vec<[f32; 16]> {
    let frame = time_sec.clamp(0.0, clip.duration) * FPS_DEFAULT;
    let mut by_idx: HashMap<usize, &PaaTrack> = HashMap::new();
    for t in &clip.tracks {
        if let Some(idx) = pab.resolve_bone_idx(t.hash) {
            by_idx.insert(idx, t);
        }
    }
    for t in &clip.sub_tracks {
        if let Some(idx) = pab.resolve_bone_idx(t.hash) {
            by_idx.insert(idx, t);
        }
    }

    let n = pab.bones.len();
    let mut world = vec![[0.0f32; 16]; n];
    let mut done = vec![false; n];

    fn eval(
        idx: usize,
        pab: &PabSkeleton,
        by_idx: &HashMap<usize, &PaaTrack>,
        frame: f32,
        world: &mut [[f32; 16]],
        done: &mut [bool],
    ) -> [f32; 16] {
        if done[idx] {
            return world[idx];
        }
        let b = &pab.bones[idx];
        let (ds, dr, dp) = if let Some(tr) = by_idx.get(&idx) {
            (
                sample_vec3(&tr.scales, frame, [1.0, 1.0, 1.0]),
                sample_quat(&tr.rots, frame, [0.0, 0.0, 0.0, 1.0]),
                sample_vec3(&tr.poss, frame, [0.0, 0.0, 0.0]),
            )
        } else {
            ([1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0])
        };
        let local_m = mul_mat4(&trs_to_mat4(ds, dr, dp), &b.local_matrix);
        let w = if b.parent_idx >= 0 && (b.parent_idx as usize) < pab.bones.len() {
            let pw = eval(b.parent_idx as usize, pab, by_idx, frame, world, done);
            mul_mat4(&local_m, &pw)
        } else {
            local_m
        };
        world[idx] = w;
        done[idx] = true;
        w
    }

    for i in 0..n {
        eval(i, pab, &by_idx, frame, &mut world, &mut done);
    }
    world
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_f16_roundtrip_common_values() {
        for v in [0.0f32, 1.0, -1.0, 0.5, 0.25, -0.125, 0.70703125, 3.5] {
            let h = f32_to_f16(v);
            let rt = f16_to_f32(h);
            assert!((rt - v).abs() < 1e-3, "v={v} -> h=0x{h:04x} -> rt={rt}");
        }
    }

    #[test]
    fn test_synthetic_full_and_lod_roundtrip() {
        let clip = PaaClip {
            version: PAA_VERSION,
            sentinel: PAA_SENTINEL,
            flags: PAA_FLAG_START_END_TRS | PAA_FLAG_PELVIS_HEIGHT | PAA_FLAG_SKEL_PATH,
            is_lod: false,
            tag_bytes: None,
            ext_header: None,
            start_trs: Some(PaaTrs::default()),
            end_trs: Some(PaaTrs::default()),
            pelvis_height: Some(0.97225),
            skel_path: Some(PHM_SKEL_PATH.into()),
            duration: 1.0,
            ext_post_dur: None,
            post_count_pad: None,
            payload_size_header: 0,
            tracks: vec![PaaTrack {
                hash: bone_hash("Bip01 Pelvis"),
                is_sub_track: false,
                compact: false,
                scales: vec![],
                rots: vec![QuatKey {
                    frame: 0,
                    raw_f16: None,
                    raw_i8: None,
                    value: [0.0, 0.0, 0.0, 1.0],
                }],
                poss: vec![Vec3Key {
                    frame: 0,
                    raw_f16: None,
                    raw_i8: None,
                    tag: None,
                    value: [0.0, 0.05, 0.0],
                }],
            }],
            sub_tracks: vec![],
        };
        let bytes = encode_paa(&clip);
        let decoded = decode_paa(&bytes).unwrap();
        let bytes2 = encode_paa(&decoded);
        assert_eq!(bytes, bytes2);
    }
}
