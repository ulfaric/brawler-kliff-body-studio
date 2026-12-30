//! Parser for Crimson Desert `.pab` skeleton files (e.g. `character/model/1_pc/1_phm/phm_01.pab`).
//! Used for `.paa` FK pose sampling and WebGL2 2-character finisher playback.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::crypto::hashlittle;

pub const BONE_HASH_SEED: u32 = 0x000C_5EDE;
pub const PAB_RECORD_PAYLOAD_SIZE: usize = 300;
pub const PAB_VERSION_EXPECTED: u32 = 0x0100_0501;

#[inline]
pub fn bone_hash(name: &str) -> u32 {
    hashlittle(name.as_bytes(), BONE_HASH_SEED)
}

/// Legacy Biped twist-bone aliases seen in older `1_phm` finisher `.paa` clips.
pub fn legacy_bone_alias(hash: u32) -> Option<&'static str> {
    if hash == bone_hash("Bip01 LUpArmTwist") {
        Some("Bip01 L UpArmTwist")
    } else if hash == bone_hash("Bip01 RUpArmTwist") {
        Some("Bip01 R UpArmTwist")
    } else if hash == bone_hash("Bip01 LUpArmTwist1") {
        Some("Bip01 L UpArmTwist1")
    } else if hash == bone_hash("Bip01 RUpArmTwist1") {
        Some("Bip01 R UpArmTwist1")
    } else if hash == bone_hash("Bip01 L ForeTwist") {
        Some("Bip01 L ForeTwist1")
    } else if hash == bone_hash("Bip01 R ForeTwist") {
        Some("Bip01 R ForeTwist1")
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PabBone {
    pub idx: usize,
    pub hash: u32,
    pub name: String,
    pub parent_idx: i32,
    pub bind_matrix: [f32; 16],
    pub inv_bind_matrix: [f32; 16],
    pub local_matrix: [f32; 16],
    pub inv_local_matrix: [f32; 16],
    pub local_scale: [f32; 3],
    pub local_rot: [f32; 4],
    pub local_pos: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PabSkeleton {
    pub version: u32,
    pub bone_count: usize,
    pub bones: Vec<PabBone>,
    #[serde(skip)]
    hash_to_idx: HashMap<u32, usize>,
    #[serde(skip)]
    name_to_idx: HashMap<String, usize>,
}

#[inline]
fn read_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn read_i32(buf: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn read_f32(buf: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_mat4(buf: &[u8], off: usize) -> [f32; 16] {
    let mut m = [0.0f32; 16];
    for (i, slot) in m.iter_mut().enumerate() {
        *slot = read_f32(buf, off + i * 4);
    }
    m
}

impl PabSkeleton {
    pub fn rebuild_indices(&mut self) {
        self.bone_count = self.bones.len();
        self.hash_to_idx = HashMap::with_capacity(self.bones.len());
        self.name_to_idx = HashMap::with_capacity(self.bones.len());
        for b in &self.bones {
            self.hash_to_idx.insert(b.hash, b.idx);
            self.name_to_idx.insert(b.name.clone(), b.idx);
        }
    }

    pub fn resolve_bone_idx(&self, hash: u32) -> Option<usize> {
        if let Some(&idx) = self.hash_to_idx.get(&hash) {
            return Some(idx);
        }
        if let Some(alias) = legacy_bone_alias(hash) {
            return self.name_to_idx.get(alias).copied();
        }
        None
    }

    pub fn idx_by_name(&self, name: &str) -> Option<usize> {
        self.name_to_idx.get(name).copied()
    }
}

pub fn parse_pab(buf: &[u8]) -> Result<PabSkeleton, String> {
    if buf.len() < 24 || &buf[0..4] != b"PAR " {
        return Err("Invalid .pab file (missing PAR magic).".into());
    }
    let version = read_u32(buf, 4);
    let mut bones = Vec::with_capacity(448);

    let mut off = 22usize;
    while off + 5 <= buf.len() {
        let h = read_u32(buf, off);
        let name_len = buf[off + 4] as usize;
        if name_len == 0
            || name_len > 96
            || off + 5 + name_len + PAB_RECORD_PAYLOAD_SIZE > buf.len()
        {
            break;
        }
        let Ok(name_str) = std::str::from_utf8(&buf[off + 5..off + 5 + name_len]) else {
            break;
        };
        if bone_hash(name_str) != h {
            break;
        }
        let p = off + 5 + name_len;
        let idx = bones.len();
        bones.push(PabBone {
            idx,
            hash: h,
            name: name_str.to_string(),
            parent_idx: read_i32(buf, p),
            bind_matrix: read_mat4(buf, p + 4),
            inv_bind_matrix: read_mat4(buf, p + 68),
            local_matrix: read_mat4(buf, p + 132),
            inv_local_matrix: read_mat4(buf, p + 196),
            local_scale: [
                read_f32(buf, p + 260),
                read_f32(buf, p + 264),
                read_f32(buf, p + 268),
            ],
            local_rot: [
                read_f32(buf, p + 272),
                read_f32(buf, p + 276),
                read_f32(buf, p + 280),
                read_f32(buf, p + 284),
            ],
            local_pos: [
                read_f32(buf, p + 288),
                read_f32(buf, p + 292),
                read_f32(buf, p + 296),
            ],
        });
        off = p + PAB_RECORD_PAYLOAD_SIZE;
    }

    if bones.is_empty() {
        return Err("Parsed 0 bones from .pab file.".into());
    }

    let mut skel = PabSkeleton {
        version,
        bone_count: bones.len(),
        bones,
        hash_to_idx: HashMap::new(),
        name_to_idx: HashMap::new(),
    };
    skel.rebuild_indices();
    Ok(skel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_pab_rejects_bad_magic() {
        let err = parse_pab(b"NOPE01234567890123456789").unwrap_err();
        assert!(err.contains("PAR magic"));
    }

    #[test]
    fn test_bone_hash_and_legacy_alias() {
        let mut skel = PabSkeleton {
            version: PAB_VERSION_EXPECTED,
            bone_count: 1,
            bones: vec![PabBone {
                idx: 0,
                hash: bone_hash("Bip01 L UpArmTwist"),
                name: "Bip01 L UpArmTwist".into(),
                parent_idx: -1,
                bind_matrix: [0.0; 16],
                inv_bind_matrix: [0.0; 16],
                local_matrix: [0.0; 16],
                inv_local_matrix: [0.0; 16],
                local_scale: [1.0, 1.0, 1.0],
                local_rot: [0.0, 0.0, 0.0, 1.0],
                local_pos: [0.0, 0.0, 0.0],
            }],
            hash_to_idx: HashMap::new(),
            name_to_idx: HashMap::new(),
        };
        skel.rebuild_indices();
        assert_eq!(
            skel.resolve_bone_idx(bone_hash("Bip01 LUpArmTwist")),
            Some(0)
        );
        assert_eq!(skel.resolve_bone_idx(bone_hash("Unknown_Bone")), None);
    }
}
