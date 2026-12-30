//! Parser and entry reader for Crimson Desert `0009/0.pamt` + `*.paz` archives.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::crypto::{decrypt_paz_entry, lz4_block_decompress};

#[derive(Clone, Debug)]
pub struct PazEntry {
    pub fn_name: String,
    pub ext: String,
    pub paz_idx: u8,
    pub offset: u64,
    pub comp_size: usize,
    pub decomp_size: usize,
    pub enc_mode: u8,
    pub comp_mode: u8,
}

pub struct PamtArchive {
    paz_dir: PathBuf,
    entries: Vec<PazEntry>,
    /// Index by lowercase `(filename, ext)` for O(1) lookup (last match wins, matching JS loop).
    by_fn_ext: HashMap<(String, String), usize>,
}

fn read_u32(buf: &[u8], off: usize) -> Result<u32, String> {
    if off + 4 > buf.len() {
        return Err(format!("0.pamt read_u32 out of bounds at {off}"));
    }
    Ok(u32::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
    ]))
}

fn read_varint(buf: &[u8], mut o: usize) -> Result<(usize, usize), String> {
    let mut v = 0usize;
    let mut s = 0u32;
    loop {
        if o >= buf.len() {
            return Err("0.pamt varint out of bounds".into());
        }
        let b = buf[o];
        o += 1;
        v |= ((b & 0x7F) as usize) << s;
        if (b & 0x80) == 0 {
            break;
        }
        s += 7;
        if s >= 35 {
            return Err("0.pamt varint overflow".into());
        }
    }
    Ok((v, o))
}

fn parse_trie(
    buf: &[u8],
    start: usize,
    size: usize,
) -> Result<HashMap<usize, (isize, String)>, String> {
    let mut m = HashMap::new();
    let mut o = start;
    let end = start + size;
    if end > buf.len() {
        return Err("0.pamt trie out of bounds".into());
    }
    while o < end {
        let r = o - start;
        let (d, o1) = read_varint(buf, o)?;
        let (l, o2) = read_varint(buf, o1)?;
        if o2 + l > end {
            return Err("0.pamt trie string out of bounds".into());
        }
        let s = String::from_utf8_lossy(&buf[o2..o2 + l]).into_owned();
        let parent = if d == 0 {
            -1isize
        } else {
            (r as isize) - (d as isize)
        };
        m.insert(r, (parent, s));
        o = o2 + l;
    }
    Ok(m)
}

fn build_trie_str(m: &HashMap<usize, (isize, String)>, leaf_ref: usize) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut c = leaf_ref as isize;
    while c >= 0 && parts.len() < 128 {
        if let Some((parent, s)) = m.get(&(c as usize)) {
            parts.push(s.as_str());
            c = *parent;
        } else {
            break;
        }
    }
    parts.reverse();
    parts.concat()
}

impl PamtArchive {
    pub fn open(game_dir: &Path) -> Result<Self, String> {
        let paz_dir = game_dir.join("0009");
        let pamt_path = paz_dir.join("0.pamt");
        let d09 = fs::read(&pamt_path)
            .map_err(|e| format!("Failed to read {}: {}", pamt_path.display(), e))?;

        let mut o = 12 + (read_u32(&d09, 4)? as usize) * 12;
        let s1 = read_u32(&d09, o)? as usize;
        o += 4;
        // Skip folder trie parsing once offset verified — filenames uniquely identify our targets
        if o + s1 > d09.len() {
            return Err("0.pamt folder trie out of bounds".into());
        }
        o += s1;

        let s2 = read_u32(&d09, o)? as usize;
        o += 4;
        let f2 = parse_trie(&d09, o, s2)?;
        o += s2;

        let fc = read_u32(&d09, o)? as usize;
        o += 8;

        let mut fes = Vec::with_capacity(fc);
        let mut trc = 0usize;
        for _ in 0..fc {
            let start_idx = read_u32(&d09, o + 4)? as usize;
            let count = read_u32(&d09, o + 8)? as usize;
            if start_idx + count > trc {
                trc = start_idx + count;
            }
            fes.push((start_idx, count));
            o += 16;
        }

        let rs = o;
        let mut eo = rs + trc * 20;
        let es = read_u32(&d09, eo)? as usize;
        eo += 4;
        if eo + es > d09.len() {
            return Err("0.pamt extension table out of bounds".into());
        }
        let mut el = Vec::new();
        let mut cur = eo;
        let ext_end = eo + es;
        while cur < ext_end {
            if let Some(rel_nul) = d09[cur..ext_end].iter().position(|&b| b == 0) {
                let s = String::from_utf8_lossy(&d09[cur..cur + rel_nul]).into_owned();
                el.push(s);
                cur += rel_nul + 1;
            } else {
                break;
            }
        }

        let mut entries = Vec::with_capacity(trc);
        let mut by_fn_ext = HashMap::with_capacity(trc);
        for (start_idx, count) in fes {
            for j in 0..count {
                let ro = rs + (start_idx + j) * 20;
                let fn_ref = read_u32(&d09, ro)? as usize;
                let offset = read_u32(&d09, ro + 4)? as u64;
                let comp_size = read_u32(&d09, ro + 8)? as usize;
                let decomp_size = read_u32(&d09, ro + 12)? as usize;
                let flags = read_u32(&d09, ro + 16)?;
                let ext_idx = (flags >> 24) as usize;
                let ext = el.get(ext_idx).cloned().unwrap_or_default();
                let fn_name = build_trie_str(&f2, fn_ref);

                let idx = entries.len();
                by_fn_ext.insert(
                    (fn_name.to_ascii_lowercase(), ext.to_ascii_lowercase()),
                    idx,
                );
                entries.push(PazEntry {
                    fn_name,
                    ext,
                    paz_idx: (flags & 0xFF) as u8,
                    offset,
                    comp_size,
                    decomp_size,
                    enc_mode: ((flags >> 20) & 0xF) as u8,
                    comp_mode: ((flags >> 16) & 0xF) as u8,
                });
            }
        }

        Ok(Self {
            paz_dir,
            entries,
            by_fn_ext,
        })
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub fn get(&self, name_no_ext: &str, ext_with_dot: &str) -> Result<&PazEntry, String> {
        let key = (
            name_no_ext.to_ascii_lowercase(),
            ext_with_dot.to_ascii_lowercase(),
        );
        self.by_fn_ext
            .get(&key)
            .map(|&i| &self.entries[i])
            .ok_or_else(|| {
                format!("Missing required entry in 0009/0.pamt: {name_no_ext}{ext_with_dot}")
            })
    }

    pub fn read_entry(&self, entry: &PazEntry) -> Result<Vec<u8>, String> {
        let paz_path = self.paz_dir.join(format!("{}.paz", entry.paz_idx));
        let mut f = File::open(&paz_path)
            .map_err(|e| format!("Failed to open {}: {}", paz_path.display(), e))?;
        f.seek(SeekFrom::Start(entry.offset))
            .map_err(|e| format!("Seek failed in {}: {}", paz_path.display(), e))?;
        let mut raw = vec![0u8; entry.comp_size];
        f.read_exact(&mut raw).map_err(|e| {
            format!(
                "Read failed for {}{} in {}: {}",
                entry.fn_name,
                entry.ext,
                paz_path.display(),
                e
            )
        })?;

        let buf = if entry.enc_mode == 3 {
            let basename = format!("{}{}", entry.fn_name, entry.ext);
            decrypt_paz_entry(&raw, &basename)
        } else {
            raw
        };

        if entry.comp_mode == 2 {
            lz4_block_decompress(&buf, entry.decomp_size)
        } else {
            Ok(buf)
        }
    }

    pub fn read(&self, name_no_ext: &str, ext_with_dot: &str) -> Result<(Vec<u8>, usize), String> {
        let entry = self.get(name_no_ext, ext_with_dot)?;
        let decomp = entry.decomp_size;
        let data = self.read_entry(entry)?;
        Ok((data, decomp))
    }
}
