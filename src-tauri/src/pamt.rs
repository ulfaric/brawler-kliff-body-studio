//! Parser and entry reader for Crimson Desert `0.pamt` + `*.paz` archives (`0009`, `0010`, etc.).

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::crypto::{decrypt_paz_entry, lz4_block_decompress};

#[derive(Clone, Debug)]
pub struct PazEntry {
    pub folder: String,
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
    archive_name: String,
    paz_dir: PathBuf,
    entries: Vec<PazEntry>,
    /// Index by lowercase `(filename, ext)` for O(1) lookup (last match wins, matching JS loop).
    by_fn_ext: HashMap<(String, String), usize>,
    /// Index by normalized lowercase `folder/filename.ext` for exact path lookup.
    by_path: HashMap<String, usize>,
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
        Self::open_archive(game_dir, "0009")
    }

    pub fn open_archive(game_dir: &Path, archive_name: &str) -> Result<Self, String> {
        let paz_dir = game_dir.join(archive_name);
        let pamt_path = paz_dir.join("0.pamt");
        let d09 = fs::read(&pamt_path)
            .map_err(|e| format!("Failed to read {}: {}", pamt_path.display(), e))?;

        let paz_count = read_u32(&d09, 4)? as usize;
        let paz_table_bytes = paz_count
            .checked_mul(12)
            .ok_or_else(|| "0.pamt PAZ table size overflow".to_string())?;
        let mut o = 12usize
            .checked_add(paz_table_bytes)
            .ok_or_else(|| "0.pamt PAZ table offset overflow".to_string())?;
        let s1 = read_u32(&d09, o)? as usize;
        o = o
            .checked_add(4)
            .ok_or_else(|| "0.pamt folder trie offset overflow".to_string())?;
        let f1 = parse_trie(&d09, o, s1)?;
        o = o
            .checked_add(s1)
            .ok_or_else(|| "0.pamt folder trie size overflow".to_string())?;

        let s2 = read_u32(&d09, o)? as usize;
        o = o
            .checked_add(4)
            .ok_or_else(|| "0.pamt file trie offset overflow".to_string())?;
        let f2 = parse_trie(&d09, o, s2)?;
        o = o
            .checked_add(s2)
            .ok_or_else(|| "0.pamt file trie size overflow".to_string())?;

        let fc = read_u32(&d09, o)? as usize;
        o = o
            .checked_add(8)
            .ok_or_else(|| "0.pamt file entry table offset overflow".to_string())?;
        if o > d09.len() {
            return Err("0.pamt file entry table header out of bounds".into());
        }
        let fes_bytes = fc
            .checked_mul(16)
            .ok_or_else(|| "0.pamt file entry count overflow".to_string())?;
        let fes_end = o
            .checked_add(fes_bytes)
            .ok_or_else(|| "0.pamt file entry table offset overflow".to_string())?;
        if fes_end > d09.len() {
            return Err("0.pamt file entry table out of bounds".into());
        }

        let mut fes = Vec::with_capacity(fc);
        let mut trc = 0usize;
        let mut total_records = 0usize;
        for _ in 0..fc {
            let folder_ref = read_u32(&d09, o)? as usize;
            let start_idx = read_u32(&d09, o + 4)? as usize;
            let count = read_u32(&d09, o + 8)? as usize;
            let end_idx = start_idx
                .checked_add(count)
                .ok_or_else(|| "0.pamt record range overflow".to_string())?;
            if end_idx > trc {
                trc = end_idx;
            }
            total_records = total_records
                .checked_add(count)
                .ok_or_else(|| "0.pamt total record count overflow".to_string())?;
            fes.push((folder_ref, start_idx, count));
            o += 16;
        }
        if total_records > trc {
            return Err(format!(
                "0.pamt overlapping record ranges: total_records={total_records} > trc={trc}"
            ));
        }

        let rs = o;
        let rec_bytes = trc
            .checked_mul(20)
            .ok_or_else(|| "0.pamt record table size overflow".to_string())?;
        let mut eo = rs
            .checked_add(rec_bytes)
            .ok_or_else(|| "0.pamt record table offset overflow".to_string())?;
        if eo > d09.len() {
            return Err("0.pamt record table out of bounds".into());
        }
        let es = read_u32(&d09, eo)? as usize;
        eo = eo
            .checked_add(4)
            .ok_or_else(|| "0.pamt extension table offset overflow".to_string())?;
        let ext_end = eo
            .checked_add(es)
            .ok_or_else(|| "0.pamt extension table size overflow".to_string())?;
        if ext_end > d09.len() {
            return Err("0.pamt extension table out of bounds".into());
        }
        let mut el = Vec::new();
        let mut cur = eo;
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
        let mut by_path = HashMap::with_capacity(trc);
        for (folder_ref, start_idx, count) in fes {
            let folder = build_trie_str(&f1, folder_ref)
                .replace('\\', "/")
                .trim_end_matches('/')
                .to_ascii_lowercase();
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
                let fn_low = fn_name.to_ascii_lowercase();
                let ext_low = ext.to_ascii_lowercase();
                let rel_path = if folder.is_empty() {
                    format!("{fn_low}{ext_low}")
                } else {
                    format!("{folder}/{fn_low}{ext_low}")
                };
                by_fn_ext.insert((fn_low, ext_low), idx);
                by_path.insert(rel_path, idx);
                entries.push(PazEntry {
                    folder: folder.clone(),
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
            archive_name: archive_name.to_string(),
            paz_dir,
            entries,
            by_fn_ext,
            by_path,
        })
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub fn entries(&self) -> &[PazEntry] {
        &self.entries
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
                format!(
                    "Missing required entry in {}/0.pamt: {name_no_ext}{ext_with_dot}",
                    self.archive_name
                )
            })
    }

    pub fn get_path(&self, rel_path: &str) -> Result<&PazEntry, String> {
        let norm = rel_path.replace('\\', "/").to_ascii_lowercase();
        self.by_path
            .get(&norm)
            .map(|&i| &self.entries[i])
            .ok_or_else(|| {
                format!(
                    "Missing required path in {}/0.pamt: {rel_path}",
                    self.archive_name
                )
            })
    }

    pub fn read_path(&self, rel_path: &str) -> Result<Vec<u8>, String> {
        let entry = self.get_path(rel_path)?;
        self.read_entry(entry)
    }

    pub fn read_entry(&self, entry: &PazEntry) -> Result<Vec<u8>, String> {
        let paz_path = self.paz_dir.join(format!("{}.paz", entry.paz_idx));
        let mut f = File::open(&paz_path)
            .map_err(|e| format!("Failed to open {}: {}", paz_path.display(), e))?;
        let paz_len = f
            .metadata()
            .map_err(|e| format!("Failed to stat {}: {}", paz_path.display(), e))?
            .len();
        let end_off = entry
            .offset
            .checked_add(entry.comp_size as u64)
            .ok_or_else(|| {
                format!(
                    "PAZ entry range overflow for {}{}",
                    entry.fn_name, entry.ext
                )
            })?;
        if end_off > paz_len {
            return Err(format!(
                "PAZ entry out of bounds for {}{} in {}: need {end_off}, file len {paz_len}",
                entry.fn_name,
                entry.ext,
                paz_path.display()
            ));
        }
        f.seek(SeekFrom::Start(entry.offset))
            .map_err(|e| format!("Seek failed in {}: {}", paz_path.display(), e))?;
        let mut raw = crate::crypto::try_alloc_zeroed(entry.comp_size, "PAZ entry")?;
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

#[cfg(test)]
mod tests {
    use super::*;

    struct TempPamtDir(std::path::PathBuf);
    impl Drop for TempPamtDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_pamt(tag: &str, data: &[u8]) -> TempPamtDir {
        let dir = std::env::temp_dir().join(format!(
            "bk_studio_pamt_{tag}_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("0009")).unwrap();
        fs::write(dir.join("0009").join("0.pamt"), data).unwrap();
        TempPamtDir(dir)
    }

    #[test]
    fn test_pamt_open_rejects_huge_file_count_and_record_overflow() {
        // 28-byte buffer: paz_count=0 (at 4), s1=0 (at 12), s2=0 (at 16), fc=0xFFFF_FFFF (at 20),
        // pad=0 (at 24..28) so o=28 <= len and 64-bit checked fes_end rejects the table bounds.
        let mut huge_fc = vec![0u8; 28];
        huge_fc[20..24].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        let d1 = write_pamt("huge_fc", &huge_fc);
        let err1 = PamtArchive::open(&d1.0)
            .err()
            .expect("expected huge fc error");
        assert!(
            err1.contains("file entry table out of bounds"),
            "unexpected error: {err1}"
        );

        // 44-byte buffer: paz_count=0, s1=0, s2=0, fc=1, start_idx=0xFFFF_FFFF, count=1 (trc overflow)
        let mut trc_ovf = vec![0u8; 44];
        trc_ovf[20..24].copy_from_slice(&1u32.to_le_bytes());
        trc_ovf[28 + 4..28 + 8].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        trc_ovf[28 + 8..28 + 12].copy_from_slice(&1u32.to_le_bytes());
        let d2 = write_pamt("trc_ovf", &trc_ovf);
        let err2 = PamtArchive::open(&d2.0)
            .err()
            .expect("expected trc overflow error");
        assert!(
            err2.contains("record range overflow") || err2.contains("record table out of bounds"),
            "unexpected error: {err2}"
        );

        // 44-byte buffer: start_idx=100, count=1 fits in usize, exceeds record table bounds
        let mut rec_oob = vec![0u8; 44];
        rec_oob[20..24].copy_from_slice(&1u32.to_le_bytes());
        rec_oob[28 + 4..28 + 8].copy_from_slice(&100u32.to_le_bytes());
        rec_oob[28 + 8..28 + 12].copy_from_slice(&1u32.to_le_bytes());
        let d3 = write_pamt("rec_oob", &rec_oob);
        let err3 = PamtArchive::open(&d3.0)
            .err()
            .expect("expected record table OOB error");
        assert!(
            err3.contains("record table out of bounds"),
            "unexpected error: {err3}"
        );
    }

    #[test]
    fn test_pamt_open_rejects_overlapping_record_ranges() {
        let fc = 1000usize;
        let trc = 1000usize;
        let mut buf = vec![0u8; 28 + fc * 16 + trc * 20 + 4];
        buf[20..24].copy_from_slice(&(fc as u32).to_le_bytes());
        for i in 0..fc {
            let e = 28 + i * 16;
            buf[e + 4..e + 8].copy_from_slice(&0u32.to_le_bytes());
            buf[e + 8..e + 12].copy_from_slice(&(trc as u32).to_le_bytes());
        }
        let d = write_pamt("overlap", &buf);
        let err = PamtArchive::open(&d.0)
            .err()
            .expect("expected overlapping record ranges to be rejected");
        assert!(
            err.contains("overlapping record ranges"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_pamt_read_entry_rejects_short_paz_before_allocating() {
        let d = write_pamt("short_paz", b"");
        fs::write(d.0.join("0009").join("0.paz"), b"tiny").unwrap();
        let archive = PamtArchive {
            archive_name: "0009".into(),
            paz_dir: d.0.join("0009"),
            entries: vec![],
            by_fn_ext: HashMap::new(),
            by_path: HashMap::new(),
        };
        let entry = PazEntry {
            folder: String::new(),
            fn_name: "bad".into(),
            ext: ".pac".into(),
            paz_idx: 0,
            offset: 0,
            comp_size: 0x7FFF_FFFF,
            decomp_size: 0,
            enc_mode: 0,
            comp_mode: 0,
        };
        let err = archive.read_entry(&entry).unwrap_err();
        assert!(err.contains("out of bounds"), "unexpected error: {err}");
    }
}
