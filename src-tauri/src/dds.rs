//! Pure-Rust DDS decoder supporting DXT1/BC1, DXT5/BC3, and BC5U,
//! including compF=1 partial LZ4 mip-0 decompression and 2x2 box downsampling.

use crate::crypto::lz4_block_decompress;

pub struct DecodedDds {
    pub width: u32,
    pub height: u32,
    pub format: &'static str,
    pub four_cc: String,
    pub data: Vec<u8>,
}

#[inline]
fn rgb565_to_rgb8(c: u16) -> (u8, u8, u8) {
    let r5 = ((c >> 11) & 31) as u8;
    let g6 = ((c >> 5) & 63) as u8;
    let b5 = (c & 31) as u8;
    (
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    )
}

#[inline]
fn decode_bc4_block(buf: &[u8], off: usize, out_vals: &mut [u8; 8]) {
    let a0 = buf[off] as u32;
    let a1 = buf[off + 1] as u32;
    out_vals[0] = a0 as u8;
    out_vals[1] = a1 as u8;
    if a0 > a1 {
        out_vals[2] = ((6 * a0 + a1) as f64 / 7.0).round() as u8;
        out_vals[3] = ((5 * a0 + 2 * a1) as f64 / 7.0).round() as u8;
        out_vals[4] = ((4 * a0 + 3 * a1) as f64 / 7.0).round() as u8;
        out_vals[5] = ((3 * a0 + 4 * a1) as f64 / 7.0).round() as u8;
        out_vals[6] = ((2 * a0 + 5 * a1) as f64 / 7.0).round() as u8;
        out_vals[7] = ((a0 + 6 * a1) as f64 / 7.0).round() as u8;
    } else {
        out_vals[2] = ((4 * a0 + a1) as f64 / 5.0).round() as u8;
        out_vals[3] = ((3 * a0 + 2 * a1) as f64 / 5.0).round() as u8;
        out_vals[4] = ((2 * a0 + 3 * a1) as f64 / 5.0).round() as u8;
        out_vals[5] = ((a0 + 4 * a1) as f64 / 5.0).round() as u8;
        out_vals[6] = 0;
        out_vals[7] = 255;
    }
}

#[inline]
fn read_bc4_indices(buf: &[u8], off: usize, out_idx: &mut [usize; 16]) {
    let mut lo = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
    let mut hi = u16::from_le_bytes([buf[off + 4], buf[off + 5]]);
    for (i, slot) in out_idx.iter_mut().enumerate() {
        if i < 10 {
            *slot = (lo & 7) as usize;
            lo >>= 3;
        } else if i == 10 {
            *slot = ((lo & 3) | (((hi & 1) as u32) << 2)) as usize & 7;
            hi >>= 1;
        } else {
            *slot = (hi & 7) as usize;
            hi >>= 3;
        }
    }
}

#[inline]
fn decode_bc1_color_block(
    buf: &[u8],
    off: usize,
    out_r: &mut [u8; 4],
    out_g: &mut [u8; 4],
    out_b: &mut [u8; 4],
    force_opaque: bool,
) {
    let c0 = u16::from_le_bytes([buf[off], buf[off + 1]]);
    let c1 = u16::from_le_bytes([buf[off + 2], buf[off + 3]]);
    let (r0, g0, b0) = rgb565_to_rgb8(c0);
    let (r1, g1, b1) = rgb565_to_rgb8(c1);
    out_r[0] = r0;
    out_g[0] = g0;
    out_b[0] = b0;
    out_r[1] = r1;
    out_g[1] = g1;
    out_b[1] = b1;
    if c0 > c1 || !force_opaque {
        out_r[2] = ((2 * r0 as u32 + r1 as u32) as f64 / 3.0).round() as u8;
        out_g[2] = ((2 * g0 as u32 + g1 as u32) as f64 / 3.0).round() as u8;
        out_b[2] = ((2 * b0 as u32 + b1 as u32) as f64 / 3.0).round() as u8;
        out_r[3] = ((r0 as u32 + 2 * r1 as u32) as f64 / 3.0).round() as u8;
        out_g[3] = ((g0 as u32 + 2 * g1 as u32) as f64 / 3.0).round() as u8;
        out_b[3] = ((b0 as u32 + 2 * b1 as u32) as f64 / 3.0).round() as u8;
    } else {
        out_r[2] = ((r0 as u32 + r1 as u32) >> 1) as u8;
        out_g[2] = ((g0 as u32 + g1 as u32) >> 1) as u8;
        out_b[2] = ((b0 as u32 + b1 as u32) >> 1) as u8;
        out_r[3] = 0;
        out_g[3] = 0;
        out_b[3] = 0;
    }
}

fn downsample_2x(src: &[u8], w: u32, h: u32, ch: usize) -> (u32, u32, Vec<u8>) {
    let nw = (w >> 1).max(1);
    let nh = (h >> 1).max(1);
    let mut out = vec![0u8; (nw * nh) as usize * ch];
    for y in 0..nh {
        let sy = (y * 2).min(h - 1) as usize;
        let sy2 = (sy + 1).min(h as usize - 1);
        for x in 0..nw {
            let sx = (x * 2).min(w - 1) as usize;
            let sx2 = (sx + 1).min(w as usize - 1);
            let i00 = (sy * w as usize + sx) * ch;
            let i10 = (sy * w as usize + sx2) * ch;
            let i01 = (sy2 * w as usize + sx) * ch;
            let i11 = (sy2 * w as usize + sx2) * ch;
            let di = (y as usize * nw as usize + x as usize) * ch;
            for c in 0..ch {
                out[di + c] = ((src[i00 + c] as u32
                    + src[i10 + c] as u32
                    + src[i01 + c] as u32
                    + src[i11 + c] as u32
                    + 2)
                    >> 2) as u8;
            }
        }
    }
    (nw, nh, out)
}

pub fn decode_dds(
    dds_buf: &[u8],
    target_mip: u32,
    name: &str,
    expected_decomp_size: usize,
) -> Result<DecodedDds, String> {
    if dds_buf.len() < 128 || &dds_buf[0..4] != b"DDS " {
        return Err(format!("Invalid DDS magic or header for {name}"));
    }
    let h0 = u32::from_le_bytes([dds_buf[12], dds_buf[13], dds_buf[14], dds_buf[15]]);
    let w0 = u32::from_le_bytes([dds_buf[16], dds_buf[17], dds_buf[18], dds_buf[19]]);
    if w0 == 0 || h0 == 0 {
        return Err(format!("Invalid DDS dimensions for {name}: {w0}x{h0}"));
    }
    let mip_count = u32::from_le_bytes([dds_buf[28], dds_buf[29], dds_buf[30], dds_buf[31]]).max(1);
    let four_cc = String::from_utf8_lossy(&dds_buf[84..88]).into_owned();
    let header_size = 128usize;

    let (block_bytes, format): (usize, &'static str) = match four_cc.as_str() {
        "DXT1" => (8, "RGBA8"),
        "DXT5" => (16, "RGBA8"),
        "BC5U" => (16, "RG8"),
        _ => return Err(format!("Unsupported DDS fourCC for {name}: {four_cc}")),
    };

    let mut use_mip = target_mip.min(mip_count - 1);
    let mut need_downsample = 0u32;
    let owned_src: Vec<u8>;
    let (src_buf, mut data_off): (&[u8], usize) = if expected_decomp_size > 0
        && dds_buf.len() < expected_decomp_size
    {
        let bw0 = (w0 as usize).div_ceil(4);
        let bh0 = (h0 as usize).div_ceil(4);
        let mip0_bytes = bw0
            .checked_mul(bh0)
            .and_then(|n| n.checked_mul(block_bytes))
            .ok_or_else(|| format!("DDS dimensions overflow for {name}: {w0}x{h0}"))?;
        let cap = header_size
            .checked_add(mip0_bytes)
            .ok_or_else(|| format!("DDS buffer size overflow for {name}"))?;
        if cap > expected_decomp_size {
            return Err(format!(
                    "DDS mip0 exceeds expected decompressed size for {name}: {cap} > {expected_decomp_size}"
                ));
        }
        owned_src = lz4_block_decompress(&dds_buf[header_size..], mip0_bytes)?;
        need_downsample = use_mip;
        use_mip = 0;
        (&owned_src, 0)
    } else {
        (dds_buf, header_size)
    };

    let mut w = w0;
    let mut h = h0;
    for _ in 0..use_mip {
        let bw = (w as usize).div_ceil(4);
        let bh = (h as usize).div_ceil(4);
        let mip_bytes = bw
            .checked_mul(bh)
            .and_then(|n| n.checked_mul(block_bytes))
            .ok_or_else(|| format!("DDS mip dimensions overflow for {name}: {w}x{h}"))?;
        data_off = data_off
            .checked_add(mip_bytes)
            .ok_or_else(|| format!("DDS mip offset overflow for {name}"))?;
        w = (w >> 1).max(1);
        h = (h >> 1).max(1);
    }

    let bw = (w as usize).div_ceil(4);
    let bh = (h as usize).div_ceil(4);
    let expected_size = bw
        .checked_mul(bh)
        .and_then(|n| n.checked_mul(block_bytes))
        .ok_or_else(|| format!("DDS dimensions overflow for {name}: {w}x{h}"))?;
    let end_off = data_off
        .checked_add(expected_size)
        .ok_or_else(|| format!("DDS buffer size overflow for {name}"))?;
    if end_off > src_buf.len() {
        return Err(format!(
            "DDS buffer truncated for {name}: need {end_off}, got {}",
            src_buf.len()
        ));
    }

    let mut c_r = [0u8; 4];
    let mut c_g = [0u8; 4];
    let mut c_b = [0u8; 4];
    let mut a_lut = [0u8; 8];
    let mut a_idx = [0usize; 16];
    let mut b_lut = [0u8; 8];
    let mut b_idx = [0usize; 16];

    if format == "RGBA8" {
        let out_len = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| format!("DDS output dimensions overflow for {name}: {w}x{h}"))?;
        let mut out = crate::crypto::try_alloc_zeroed(out_len, "DDS output")?;
        let mut b_off = data_off;
        let has_bc3_alpha = four_cc == "DXT5";
        for by in 0..bh {
            for bx in 0..bw {
                let col_off = if has_bc3_alpha {
                    decode_bc4_block(src_buf, b_off, &mut a_lut);
                    read_bc4_indices(src_buf, b_off + 2, &mut a_idx);
                    b_off + 8
                } else {
                    b_off
                };
                decode_bc1_color_block(
                    src_buf,
                    col_off,
                    &mut c_r,
                    &mut c_g,
                    &mut c_b,
                    !has_bc3_alpha,
                );
                let lut_bits = u32::from_le_bytes([
                    src_buf[col_off + 4],
                    src_buf[col_off + 5],
                    src_buf[col_off + 6],
                    src_buf[col_off + 7],
                ]);
                for py in 0..4usize {
                    let y = by * 4 + py;
                    if y >= h as usize {
                        continue;
                    }
                    for px in 0..4usize {
                        let x = bx * 4 + px;
                        if x >= w as usize {
                            continue;
                        }
                        let pi = py * 4 + px;
                        let ci = ((lut_bits >> (pi * 2)) & 3) as usize;
                        let di = (y * w as usize + x) * 4;
                        out[di] = c_r[ci];
                        out[di + 1] = c_g[ci];
                        out[di + 2] = c_b[ci];
                        out[di + 3] = if has_bc3_alpha { a_lut[a_idx[pi]] } else { 255 };
                    }
                }
                b_off += block_bytes;
            }
        }
        let (mut cw, mut ch, mut cd) = (w, h, out);
        for _ in 0..need_downsample {
            let (nw, nh, nd) = downsample_2x(&cd, cw, ch, 4);
            cw = nw;
            ch = nh;
            cd = nd;
        }
        Ok(DecodedDds {
            width: cw,
            height: ch,
            format,
            four_cc,
            data: cd,
        })
    } else {
        let out_len = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(2))
            .ok_or_else(|| format!("DDS output dimensions overflow for {name}: {w}x{h}"))?;
        let mut out = crate::crypto::try_alloc_zeroed(out_len, "DDS output")?;
        let mut b_off = data_off;
        for by in 0..bh {
            for bx in 0..bw {
                decode_bc4_block(src_buf, b_off, &mut a_lut);
                read_bc4_indices(src_buf, b_off + 2, &mut a_idx);
                decode_bc4_block(src_buf, b_off + 8, &mut b_lut);
                read_bc4_indices(src_buf, b_off + 10, &mut b_idx);
                for py in 0..4usize {
                    let y = by * 4 + py;
                    if y >= h as usize {
                        continue;
                    }
                    for px in 0..4usize {
                        let x = bx * 4 + px;
                        if x >= w as usize {
                            continue;
                        }
                        let pi = py * 4 + px;
                        let di = (y * w as usize + x) * 2;
                        out[di] = a_lut[a_idx[pi]];
                        out[di + 1] = b_lut[b_idx[pi]];
                    }
                }
                b_off += block_bytes;
            }
        }
        let (mut cw, mut ch, mut cd) = (w, h, out);
        for _ in 0..need_downsample {
            let (nw, nh, nd) = downsample_2x(&cd, cw, ch, 2);
            cw = nw;
            ch = nh;
            cd = nd;
        }
        Ok(DecodedDds {
            width: cw,
            height: ch,
            format,
            four_cc,
            data: cd,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_dds(four_cc: &[u8; 4], w: u32, h: u32, mip_count: u32) -> Vec<u8> {
        let mut buf = vec![0u8; 128];
        buf[0..4].copy_from_slice(b"DDS ");
        buf[12..16].copy_from_slice(&h.to_le_bytes());
        buf[16..20].copy_from_slice(&w.to_le_bytes());
        buf[28..32].copy_from_slice(&mip_count.to_le_bytes());
        buf[84..88].copy_from_slice(four_cc);
        buf
    }

    #[test]
    fn test_decode_dds_rejects_overflowing_dimensions() {
        let expect_err = |res: Result<DecodedDds, String>| -> String {
            res.err().expect("expected Err from decode_dds")
        };

        let dxt5 = fake_dds(b"DXT5", 0xFFFF_FFFF, 0xFFFF_FFFF, 1);
        let e1 = expect_err(decode_dds(&dxt5, 0, "bad_dxt5.dds", 0));
        assert!(e1.contains("overflow"), "unexpected error: {e1}");
        let e2 = expect_err(decode_dds(&dxt5, 0, "bad_dxt5_lz4.dds", 200));
        assert!(
            e2.contains("overflow") || e2.contains("exceeds expected"),
            "unexpected error: {e2}"
        );

        let bc5u = fake_dds(b"BC5U", 0xFFFF_FFFF, 0xFFFF_FFFF, 1);
        let e3 = expect_err(decode_dds(&bc5u, 0, "bad_bc5u.dds", 0));
        assert!(e3.contains("overflow"), "unexpected error: {e3}");
        let e4 = expect_err(decode_dds(&bc5u, 0, "bad_bc5u_lz4.dds", 200));
        assert!(
            e4.contains("overflow") || e4.contains("exceeds expected"),
            "unexpected error: {e4}"
        );

        // R2-04: zero dimensions, huge DXT1/DXT5 LZ4 capacity overflow, and DX10 rejection
        let zero_w = fake_dds(b"DXT5", 0, 4, 2);
        let ez1 = expect_err(decode_dds(&zero_w, 1, "zero_w.dds", 200));
        assert!(ez1.contains("Invalid DDS dimensions"), "unexpected: {ez1}");

        let zero_h = fake_dds(b"DXT5", 4, 0, 2);
        let ez2 = expect_err(decode_dds(&zero_h, 1, "zero_h.dds", 200));
        assert!(ez2.contains("Invalid DDS dimensions"), "unexpected: {ez2}");

        let huge_dxt1 = fake_dds(b"DXT1", 0xFFFF_FFFF, 0xFFFF_FFFF, 1);
        let eh1 = expect_err(decode_dds(&huge_dxt1, 0, "huge_dxt1.dds", 200));
        assert!(
            eh1.contains("overflow") || eh1.contains("exceeds expected"),
            "unexpected: {eh1}"
        );

        let huge_dxt5 = fake_dds(b"DXT5", 0xFFFF_FFFF, 0x7FFF_FFFF, 1);
        let eh2 = expect_err(decode_dds(&huge_dxt5, 0, "huge_dxt5.dds", 200));
        assert!(
            eh2.contains("overflow") || eh2.contains("exceeds expected"),
            "unexpected: {eh2}"
        );

        let dx10 = fake_dds(b"DX10", 4, 4, 1);
        let edx = expect_err(decode_dds(&dx10, 0, "dx10.dds", 0));
        assert!(edx.contains("Unsupported DDS fourCC"), "unexpected: {edx}");
    }

    #[test]
    fn test_decode_dds_partial_lz4_all_formats_mips_0_and_1() {
        // 8x8 => 2x2 = 4 blocks; DXT1=32B, DXT5/BC5U=64B.
        // Encode as raw LZ4 literals: token=(15<<4) + extra len byte(s) + zero bytes.
        let encode_lz4_zeros = |len: usize| -> Vec<u8> {
            let mut out = Vec::new();
            out.push(0xF0);
            let mut rem = len - 15;
            while rem >= 255 {
                out.push(255);
                rem -= 255;
            }
            out.push(rem as u8);
            out.resize(out.len() + len, 0);
            out
        };

        for (four_cc, mip0_len, expected_fmt, channels) in [
            (b"DXT1", 32usize, "RGBA8", 4usize),
            (b"DXT5", 64usize, "RGBA8", 4usize),
            (b"BC5U", 64usize, "RG8", 2usize),
        ] {
            let mut dds = fake_dds(four_cc, 8, 8, 2);
            dds.extend_from_slice(&encode_lz4_zeros(mip0_len));
            let expected_decomp = 128 + mip0_len * 2;

            let m0 = decode_dds(&dds, 0, "lz4_m0.dds", expected_decomp).unwrap_or_else(|e| {
                panic!("{} mip0 failed: {e}", String::from_utf8_lossy(four_cc))
            });
            assert_eq!((m0.width, m0.height, m0.format), (8, 8, expected_fmt));
            assert_eq!(m0.data.len(), 8 * 8 * channels);

            let m1 = decode_dds(&dds, 1, "lz4_m1.dds", expected_decomp).unwrap_or_else(|e| {
                panic!("{} mip1 failed: {e}", String::from_utf8_lossy(four_cc))
            });
            assert_eq!((m1.width, m1.height, m1.format), (4, 4, expected_fmt));
            assert_eq!(m1.data.len(), 4 * 4 * channels);
        }
    }
}
