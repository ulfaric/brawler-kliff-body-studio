//! Jenkins hashlittle, OpenSSL-compatible ChaCha20 (counter = seed, nonce = [seed; 3]),
//! and bounds-checked raw LZ4 block decompression.

/// Jenkins lookup3 `hashlittle` (exact match to extract_assets.js).
pub fn hashlittle(data: &[u8], initval: u32) -> u32 {
    let mut len = data.len();
    let mut a = 0xDEAD_BEEFu32
        .wrapping_add(len as u32)
        .wrapping_add(initval);
    let mut b = a;
    let mut c = a;
    let mut o = 0usize;

    while len > 12 {
        a = a.wrapping_add(u32::from_le_bytes([
            data[o],
            data[o + 1],
            data[o + 2],
            data[o + 3],
        ]));
        b = b.wrapping_add(u32::from_le_bytes([
            data[o + 4],
            data[o + 5],
            data[o + 6],
            data[o + 7],
        ]));
        c = c.wrapping_add(u32::from_le_bytes([
            data[o + 8],
            data[o + 9],
            data[o + 10],
            data[o + 11],
        ]));

        a = a.wrapping_sub(c);
        a ^= c.rotate_left(4);
        c = c.wrapping_add(b);
        b = b.wrapping_sub(a);
        b ^= a.rotate_left(6);
        a = a.wrapping_add(c);
        c = c.wrapping_sub(b);
        c ^= b.rotate_left(8);
        b = b.wrapping_add(a);
        a = a.wrapping_sub(c);
        a ^= c.rotate_left(16);
        c = c.wrapping_add(b);
        b = b.wrapping_sub(a);
        b ^= a.rotate_left(19);
        a = a.wrapping_add(c);
        c = c.wrapping_sub(b);
        c ^= b.rotate_left(4);
        b = b.wrapping_add(a);

        o += 12;
        len -= 12;
    }

    let mut tail = [0u8; 12];
    if len > 0 {
        tail[..len].copy_from_slice(&data[o..o + len]);
    } else {
        return c;
    }

    let w0 = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]);
    let w1 = u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]);
    let w2 = u32::from_le_bytes([tail[8], tail[9], tail[10], tail[11]]);

    if len >= 12 {
        c = c.wrapping_add(w2);
    } else if len >= 9 {
        c = c.wrapping_add(w2 & (u32::MAX >> (8 * (12 - len))));
    }
    if len >= 8 {
        b = b.wrapping_add(w1);
    } else if len >= 5 {
        b = b.wrapping_add(w1 & (u32::MAX >> (8 * (8 - len))));
    }
    if len >= 4 {
        a = a.wrapping_add(w0);
    } else {
        a = a.wrapping_add(w0 & (u32::MAX >> (8 * (4 - len))));
    }

    c ^= b;
    c = c.wrapping_sub(b.rotate_left(14));
    a ^= c;
    a = a.wrapping_sub(c.rotate_left(11));
    b ^= a;
    b = b.wrapping_sub(a.rotate_left(25));
    c ^= b;
    c = c.wrapping_sub(b.rotate_left(16));
    a ^= c;
    a = a.wrapping_sub(c.rotate_left(4));
    b ^= a;
    b = b.wrapping_sub(a.rotate_left(14));
    c ^= b;
    c = c.wrapping_sub(b.rotate_left(24));
    c
}

#[inline]
fn quarter_round(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    state[a] = state[a].wrapping_add(state[b]);
    state[d] ^= state[a];
    state[d] = state[d].rotate_left(16);

    state[c] = state[c].wrapping_add(state[d]);
    state[b] ^= state[c];
    state[b] = state[b].rotate_left(12);

    state[a] = state[a].wrapping_add(state[b]);
    state[d] ^= state[a];
    state[d] = state[d].rotate_left(8);

    state[c] = state[c].wrapping_add(state[d]);
    state[b] ^= state[c];
    state[b] = state[b].rotate_left(7);
}

fn chacha20_block(key: &[u32; 8], counter: u32, nonce: &[u32; 3], out: &mut [u8; 64]) {
    let init: [u32; 16] = [
        0x6170_7865,
        0x3320_646E,
        0x7962_2D32,
        0x6B20_6574,
        key[0],
        key[1],
        key[2],
        key[3],
        key[4],
        key[5],
        key[6],
        key[7],
        counter,
        nonce[0],
        nonce[1],
        nonce[2],
    ];
    let mut x = init;
    for _ in 0..10 {
        quarter_round(&mut x, 0, 4, 8, 12);
        quarter_round(&mut x, 1, 5, 9, 13);
        quarter_round(&mut x, 2, 6, 10, 14);
        quarter_round(&mut x, 3, 7, 11, 15);
        quarter_round(&mut x, 0, 5, 10, 15);
        quarter_round(&mut x, 1, 6, 11, 12);
        quarter_round(&mut x, 2, 7, 8, 13);
        quarter_round(&mut x, 3, 4, 9, 14);
    }
    for i in 0..16 {
        let word = x[i].wrapping_add(init[i]).to_le_bytes();
        out[i * 4..i * 4 + 4].copy_from_slice(&word);
    }
}

/// Decrypts an entry encrypted with OpenSSL/Node `chacha20` using the filename seed.
/// CRITICAL: OpenSSL's 16-byte IV layout is `[counter_u32_le | nonce_12B]`, so
/// `counter = seed` and `nonce = [seed, seed, seed]`.
pub fn decrypt_paz_entry(data: &[u8], basename: &str) -> Vec<u8> {
    let seed = hashlittle(basename.to_lowercase().as_bytes(), 0x000C_5EDE);
    let kb = seed ^ 0x6061_6263;
    const DELTAS: [u32; 8] = [
        0,
        0x0A0A_0A0A,
        0x0C0C_0C0C,
        0x0606_0606,
        0x0E0E_0E0E,
        0x0A0A_0A0A,
        0x0606_0606,
        0x0202_0202,
    ];
    let mut key = [0u32; 8];
    for i in 0..8 {
        key[i] = kb ^ DELTAS[i];
    }
    let nonce = [seed, seed, seed];
    let mut counter = seed;

    let mut out = vec![0u8; data.len()];
    let mut keystream = [0u8; 64];
    let mut pos = 0usize;
    while pos < data.len() {
        chacha20_block(&key, counter, &nonce, &mut keystream);
        counter = counter.wrapping_add(1);
        let chunk = (data.len() - pos).min(64);
        for i in 0..chunk {
            out[pos + i] = data[pos + i] ^ keystream[i];
        }
        pos += chunk;
    }
    out
}

pub(crate) fn try_alloc_zeroed(len: usize, ctx: &str) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(len)
        .map_err(|e| format!("{ctx} allocation failed ({len} bytes): {e}"))?;
    buf.resize(len, 0);
    Ok(buf)
}

/// Bounds-checked raw LZ4 block decompressor (handles overlapping match copies).
pub fn lz4_block_decompress(src: &[u8], dst_size: usize) -> Result<Vec<u8>, String> {
    let mut dst = try_alloc_zeroed(dst_size, "LZ4 output")?;
    let mut s = 0usize;
    let mut d = 0usize;

    while s < src.len() && d < dst_size {
        let token = src[s];
        s += 1;

        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            loop {
                if s >= src.len() {
                    return Err("LZ4 literal length overflow".into());
                }
                let b = src[s] as usize;
                s += 1;
                lit_len += b;
                if b != 255 {
                    break;
                }
            }
        }
        if s + lit_len > src.len() {
            return Err(format!(
                "LZ4 literal out of bounds: need {}..{}, src len {}",
                s,
                s + lit_len,
                src.len()
            ));
        }
        if d + lit_len > dst_size {
            return Err(format!(
                "LZ4 output literal overflow: {} > {}",
                d + lit_len,
                dst_size
            ));
        }
        dst[d..d + lit_len].copy_from_slice(&src[s..s + lit_len]);
        s += lit_len;
        d += lit_len;

        if s >= src.len() || d >= dst_size {
            break;
        }
        if s + 2 > src.len() {
            return Err("LZ4 truncated match offset".into());
        }
        let offset = u16::from_le_bytes([src[s], src[s + 1]]) as usize;
        s += 2;
        if offset == 0 || offset > d {
            return Err(format!(
                "LZ4 invalid match offset {} at dst pos {}",
                offset, d
            ));
        }

        let mut match_len = ((token & 0x0F) as usize) + 4;
        if match_len == 19 {
            loop {
                if s >= src.len() {
                    return Err("LZ4 match length overflow".into());
                }
                let b = src[s] as usize;
                s += 1;
                match_len += b;
                if b != 255 {
                    break;
                }
            }
        }
        if d + match_len > dst_size {
            match_len = dst_size - d;
        }
        for m in (d - offset..).take(match_len) {
            dst[d] = dst[m];
            d += 1;
        }
    }

    if d != dst_size {
        return Err(format!(
            "LZ4 block truncated: decoded {d} of {dst_size} bytes"
        ));
    }

    Ok(dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hashlittle_known_values() {
        assert_eq!(hashlittle(b"", 0), 0xDEAD_BEEF);
        assert_eq!(hashlittle(b"phm_01", 0), 0xF765_ED9B);
        assert_eq!(hashlittle(b"1_pc/1_phm/phm_01.pab", 0), 0x2FB2_2A8A);
        assert_eq!(hashlittle(b"phm_00_nude_00_0001", 0), 0x953E_4495);
    }

    #[test]
    fn test_chacha20_roundtrip_and_counter_matches_seed() {
        let pt = b"Crimson Desert ChaCha20 OpenSSL IV counter=seed test payload 1234567890!";
        let ct = decrypt_paz_entry(pt, "TestFile.xml");
        assert_ne!(ct.as_slice(), pt.as_slice());
        let rt = decrypt_paz_entry(&ct, "testfile.xml");
        assert_eq!(rt.as_slice(), pt.as_slice());
    }

    #[test]
    fn test_lz4_block_decompress_literal_and_overlap() {
        // 1 literal 'A' (token = 0x10), offset = 1 (0x01, 0x00), matchlen = 0+4 = 4 => "AAAAA"
        let src = [0x10u8, b'A', 0x01, 0x00];
        let out = lz4_block_decompress(&src, 5).unwrap();
        assert_eq!(&out, b"AAAAA");

        // Multi-byte match length: 2 literals "ab", offset 2, match 15+4+1 = 20 => 22 bytes "abab..."
        let src2 = [0x2Fu8, b'a', b'b', 0x02, 0x00, 0x01];
        let out2 = lz4_block_decompress(&src2, 22).unwrap();
        assert_eq!(&out2, b"ababababababababababab");
    }

    #[test]
    fn test_lz4_rejects_truncated_and_unallocatable_output() {
        let e1 = lz4_block_decompress(&[], 1024).unwrap_err();
        assert!(
            e1.contains("LZ4 block truncated"),
            "unexpected truncation error: {e1}"
        );
        let e2 = lz4_block_decompress(&[], usize::MAX).unwrap_err();
        assert!(
            e2.contains("LZ4 output allocation failed"),
            "unexpected alloc error: {e2}"
        );
    }

    #[test]
    fn test_lz4_rejects_bad_offset() {
        let src = [0x10u8, b'A', 0x05, 0x00];
        assert!(lz4_block_decompress(&src, 10).is_err());
    }
}
