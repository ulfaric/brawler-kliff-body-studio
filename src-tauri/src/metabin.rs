//! Parser & duration patcher for Crimson Desert `.paa_metabin` (`AnimationMetaData`) files.
//! Clones donor finisher metadata templates so engine metadata framing stays 100% valid.

pub const METABIN_MAGIC: &[u8] = b"AnimationMetaData";

/// Validates that a donor `.paa_metabin` buffer carries the `AnimationMetaData` marker.
pub fn validate_metabin(buf: &[u8]) -> Result<(), String> {
    if buf.len() < 48 {
        return Err(format!("Invalid .paa_metabin: too short ({} B)", buf.len()));
    }
    let has_marker = buf.windows(METABIN_MAGIC.len()).any(|w| w == METABIN_MAGIC);
    if !has_marker {
        return Err("Invalid .paa_metabin: missing AnimationMetaData marker.".into());
    }
    Ok(())
}

/// Patches a cloned donor `.paa_metabin` to reflect a new clip duration (`duration_sec`).
/// Updates the trailing `f32` duration field at EOF and clamps any in-body float timestamps
/// that matched the exact old duration downward to `duration_sec` without disturbing framing.
pub fn patch_metabin_duration(donor: &[u8], new_duration_sec: f32) -> Result<Vec<u8>, String> {
    validate_metabin(donor)?;
    if !new_duration_sec.is_finite() || new_duration_sec <= 0.0 {
        return Err(format!("Invalid metabin duration: {new_duration_sec}"));
    }
    let mut out = donor.to_vec();
    let len = out.len();
    let old_dur = f32::from_le_bytes([out[len - 4], out[len - 3], out[len - 2], out[len - 1]]);
    let new_bytes = new_duration_sec.to_le_bytes();
    out[len - 4..len].copy_from_slice(&new_bytes);

    // If the donor had a sane trailing duration (0.1..30.0s), update exact bit-matches in the
    // metadata body (skipping the first 0x50 header bytes) that encoded the clip end time.
    if old_dur.is_finite()
        && (0.1..=30.0).contains(&old_dur)
        && (old_dur - new_duration_sec).abs() > 1e-4
    {
        let old_bits = old_dur.to_bits();
        let mut i = 0x50usize;
        while i + 4 <= len - 4 {
            let v = u32::from_le_bytes([out[i], out[i + 1], out[i + 2], out[i + 3]]);
            if v == old_bits {
                out[i..i + 4].copy_from_slice(&new_bytes);
                i += 4;
            } else {
                i += 1;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_metabin_validate_and_patch_duration() {
        let mut buf = vec![0u8; 0x90];
        buf[0x18..0x18 + METABIN_MAGIC.len()].copy_from_slice(METABIN_MAGIC);
        let old_dur = 1.5f32;
        buf[0x60..0x64].copy_from_slice(&old_dur.to_le_bytes());
        buf[0x8c..0x90].copy_from_slice(&old_dur.to_le_bytes());

        let patched = patch_metabin_duration(&buf, 2.0).unwrap();
        assert_eq!(patched.len(), buf.len());
        let p_mid = f32::from_le_bytes(patched[0x60..0x64].try_into().unwrap());
        let p_end = f32::from_le_bytes(patched[0x8c..0x90].try_into().unwrap());
        assert!((p_mid - 2.0).abs() < 1e-6);
        assert!((p_end - 2.0).abs() < 1e-6);
    }

    #[test]
    fn test_metabin_rejects_invalid_buffer() {
        assert!(patch_metabin_duration(b"tiny", 1.0).is_err());
        assert!(patch_metabin_duration(&[0u8; 64], 1.0).is_err());
    }
}
