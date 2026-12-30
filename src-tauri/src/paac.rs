//! Lossless parser/serializer and **Zero-Shift Additive Injector** for `fist_upper.paac`.
//!
//! Layout verified on `0010/actionchart/bin__/upperaction/1_pc/1_phm/fist_upper.paac` (2,333,275 B):
//! - Section 1: `u32 action_count` (1805) + 1805 variable-length action records + 2,546 B trailer
//! - Section 2: 9 `u16`-prefixed length-prefixed ASCII string tables (`[0]` = 713 `.paa` paths)
//! - Section 3: 68 B header (`state_count=867` at `+0x18`) + `867 × 288 B` states (sorted by `state_hash` at `+0x18`)
//! - Section 4: Condition bytecode + `u16` index table (preserved verbatim)
//! - Section 5: `u32 branch_count` (1942) + `1942 × 56 B` branch entries (`target_hash` at `+20`)
//! - Section 6: 28 B header (`u32=3` + 24 B) + `u16 sec6_count` (6145) + `6145 × 32 B` dispatch entries
//! - Sections 7 & 8: 550,456 B preserved verbatim (zero shifted indices!)

pub const STATE_RECORD_SIZE: usize = 288;
pub const BRANCH_RECORD_SIZE: usize = 56;
pub const SEC6_RECORD_SIZE: usize = 32;
pub const SEC3_HEADER_SIZE: usize = 68;
pub const SEC3_STATE_COUNT_OFF: usize = 0x16;
pub const SEC6_HEADER_SIZE: usize = 28;

// Exact verified offsets in `0010/actionchart/bin__/upperaction/1_pc/1_phm/fist_upper.paac`.
const FIST_UPPER_PAA_TABLE_OFF: usize = 0x11852f;
const FIST_UPPER_SEC3_OFF: usize = 0x1264b7;
const FIST_UPPER_SEC4_OFF: usize = 0x16345b;
const FIST_UPPER_SEC5_OFF: usize = 0x168b11;
const FIST_UPPER_SEC6_OFF: usize = 0x1833e5;
const FIST_UPPER_SEC7_OFF: usize = 0x1b3423;

#[inline]
fn read_u16(buf: &[u8], off: usize) -> Result<u16, String> {
    if off + 2 > buf.len() {
        return Err(format!(".paac read_u16 out of bounds at 0x{off:x}"));
    }
    Ok(u16::from_le_bytes([buf[off], buf[off + 1]]))
}

#[inline]
fn read_u32(buf: &[u8], off: usize) -> Result<u32, String> {
    if off + 4 > buf.len() {
        return Err(format!(".paac read_u32 out of bounds at 0x{off:x}"));
    }
    Ok(u32::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
    ]))
}

#[inline]
fn write_u16(buf: &mut [u8], off: usize, v: u16) {
    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn write_u32(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[derive(Debug, Clone)]
pub struct ParsedFistUpperPaac {
    pub actions: Vec<Vec<u8>>,
    pub sec1_trailer: Vec<u8>,
    pub paa_paths: Vec<String>,
    pub str_tables_1_to_8: Vec<u8>,
    pub sec3_header: Vec<u8>,
    pub states: Vec<Vec<u8>>,
    pub sec4_raw: Vec<u8>,
    pub branches: Vec<Vec<u8>>,
    pub sec6_header: Vec<u8>,
    pub sec6_entries: Vec<Vec<u8>>,
    pub sec7_8_raw: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct AdditiveFinisherSpec {
    pub id: String,
    pub custom_state_hash: u32,
    /// Relative path stored in String Table 0 (e.g. `1_pc/1_phm/bks_finisher_groin_punch.paa`).
    pub custom_paa_rel: String,
    /// Donor Section 3 state index to clone.
    pub donor_state_idx: usize,
    /// Donor Section 5 branch indices that transition into the donor state.
    pub donor_branch_idxs: Vec<usize>,
    /// Parent states dispatching those branches: `(parent_state_idx, donor_branch_idx)`.
    pub parent_hooks: Vec<(usize, usize)>,
}

/// Lossless full-file parser for `fist_upper.paac`.
pub fn parse_fist_upper(buf: &[u8]) -> Result<ParsedFistUpperPaac, String> {
    if buf.len() < FIST_UPPER_SEC7_OFF {
        return Err(format!(
            "Invalid fist_upper.paac: truncated ({} B)",
            buf.len()
        ));
    }

    // Section 1: u32 action_count + variable-length action records + trailer up to PAA table.
    let action_count = read_u32(buf, 0)? as usize;
    let mut o = 4usize;
    let mut actions = Vec::with_capacity(action_count);
    for i in 0..action_count {
        let start = o;
        if start + 0xa8 > FIST_UPPER_PAA_TABLE_OFF {
            return Err(format!(".paac Sec1 action[{i}] header OOB at 0x{start:x}"));
        }
        let end_off9 = read_u16(buf, start + 0x98)? as usize;
        let cnt10 = read_u16(buf, start + 0x9a)? as usize;
        let ev_off = start + 0xa8 + end_off9 + cnt10 * 16;
        if ev_off >= FIST_UPPER_PAA_TABLE_OFF {
            return Err(format!(".paac Sec1 action[{i}] events OOB at 0x{ev_off:x}"));
        }
        let n_ev = buf[ev_off] as usize;
        let end = ev_off + 1 + n_ev * 20;
        if end > FIST_UPPER_PAA_TABLE_OFF {
            return Err(format!(
                ".paac Sec1 action[{i}] record end OOB at 0x{end:x}"
            ));
        }
        actions.push(buf[start..end].to_vec());
        o = end;
    }
    let sec1_trailer = buf[o..FIST_UPPER_PAA_TABLE_OFF].to_vec();

    // Section 2: String Table 0 (PAA paths) + preserved String Tables 1..8 (verbatim).
    let mut po = FIST_UPPER_PAA_TABLE_OFF;
    let paa_count = read_u16(buf, po)? as usize;
    po += 2;
    let mut paa_paths = Vec::with_capacity(paa_count);
    for i in 0..paa_count {
        if po >= FIST_UPPER_SEC3_OFF {
            return Err(format!(".paac PAA[{i}] length OOB at 0x{po:x}"));
        }
        let len = buf[po] as usize;
        po += 1;
        if len == 0 || po + len > FIST_UPPER_SEC3_OFF || buf[po + len - 1] != 0 {
            return Err(format!(".paac PAA[{i}] invalid null-terminated string"));
        }
        let s = String::from_utf8(buf[po..po + len - 1].to_vec())
            .map_err(|e| format!(".paac PAA[{i}] invalid UTF-8: {e}"))?;
        paa_paths.push(s);
        po += len;
    }
    let str_tables_1_to_8 = buf[po..FIST_UPPER_SEC3_OFF].to_vec();

    // Section 3: 68 B header + state_count × 288 B sorted states.
    let sec3_header = buf[FIST_UPPER_SEC3_OFF..FIST_UPPER_SEC3_OFF + SEC3_HEADER_SIZE].to_vec();
    let state_count = read_u32(&sec3_header, SEC3_STATE_COUNT_OFF)? as usize;
    let states_start = FIST_UPPER_SEC3_OFF + SEC3_HEADER_SIZE;
    let states_end = states_start + state_count * STATE_RECORD_SIZE;
    if states_end != FIST_UPPER_SEC4_OFF {
        return Err(format!(
            ".paac Sec3 size mismatch: got 0x{states_end:x}, expected 0x{FIST_UPPER_SEC4_OFF:x} (count={state_count})"
        ));
    }
    let mut states = Vec::with_capacity(state_count);
    for i in 0..state_count {
        let s = states_start + i * STATE_RECORD_SIZE;
        states.push(buf[s..s + STATE_RECORD_SIZE].to_vec());
    }

    // Section 4: Condition bytecode & u16 index table (verbatim).
    let sec4_raw = buf[FIST_UPPER_SEC4_OFF..FIST_UPPER_SEC5_OFF].to_vec();

    // Section 5: u32 branch_count + branch_count × 56 B.
    let branch_count = read_u32(buf, FIST_UPPER_SEC5_OFF)? as usize;
    let br_start = FIST_UPPER_SEC5_OFF + 4;
    let br_end = br_start + branch_count * BRANCH_RECORD_SIZE;
    if br_end != FIST_UPPER_SEC6_OFF {
        return Err(format!(
            ".paac Sec5 size mismatch: got 0x{br_end:x}, expected 0x{FIST_UPPER_SEC6_OFF:x} (count={branch_count})"
        ));
    }
    let mut branches = Vec::with_capacity(branch_count);
    for i in 0..branch_count {
        let s = br_start + i * BRANCH_RECORD_SIZE;
        branches.push(buf[s..s + BRANCH_RECORD_SIZE].to_vec());
    }

    // Section 6: 28 B header + u16 sec6_count + sec6_count × 32 B.
    let sec6_header = buf[FIST_UPPER_SEC6_OFF..FIST_UPPER_SEC6_OFF + SEC6_HEADER_SIZE].to_vec();
    let sec6_count = read_u16(buf, FIST_UPPER_SEC6_OFF + SEC6_HEADER_SIZE)? as usize;
    let s6_start = FIST_UPPER_SEC6_OFF + SEC6_HEADER_SIZE + 2;
    let s6_end = s6_start + sec6_count * SEC6_RECORD_SIZE;
    if s6_end != FIST_UPPER_SEC7_OFF {
        return Err(format!(
            ".paac Sec6 size mismatch: got 0x{s6_end:x}, expected 0x{FIST_UPPER_SEC7_OFF:x} (count={sec6_count})"
        ));
    }
    let mut sec6_entries = Vec::with_capacity(sec6_count);
    for i in 0..sec6_count {
        let s = s6_start + i * SEC6_RECORD_SIZE;
        sec6_entries.push(buf[s..s + SEC6_RECORD_SIZE].to_vec());
    }

    // Sections 7 & 8 (verbatim).
    let sec7_8_raw = buf[FIST_UPPER_SEC7_OFF..].to_vec();

    Ok(ParsedFistUpperPaac {
        actions,
        sec1_trailer,
        paa_paths,
        str_tables_1_to_8,
        sec3_header,
        states,
        sec4_raw,
        branches,
        sec6_header,
        sec6_entries,
        sec7_8_raw,
    })
}

/// Serializes a parsed/modified `fist_upper.paac` back to binary.
pub fn encode_fist_upper(p: &ParsedFistUpperPaac) -> Result<Vec<u8>, String> {
    if p.paa_paths.len() > u16::MAX as usize {
        return Err("Too many .paa paths in .paac String Table 0".into());
    }
    if p.sec6_entries.len() > u16::MAX as usize {
        return Err("Too many Sec6 dispatch entries in .paac".into());
    }
    let mut out = Vec::with_capacity(2_500_000);

    // Section 1
    out.extend_from_slice(&(p.actions.len() as u32).to_le_bytes());
    for a in &p.actions {
        out.extend_from_slice(a);
    }
    out.extend_from_slice(&p.sec1_trailer);

    // Section 2
    out.extend_from_slice(&(p.paa_paths.len() as u16).to_le_bytes());
    for s in &p.paa_paths {
        let b = s.as_bytes();
        if b.len() + 1 > 255 {
            return Err(format!(".paac path too long (max 254 B): {s}"));
        }
        out.push((b.len() + 1) as u8);
        out.extend_from_slice(b);
        out.push(0);
    }
    out.extend_from_slice(&p.str_tables_1_to_8);

    // Section 3 (keep header state_count synchronized)
    let mut s3h = p.sec3_header.clone();
    write_u32(&mut s3h, SEC3_STATE_COUNT_OFF, p.states.len() as u32);
    out.extend_from_slice(&s3h);
    for st in &p.states {
        if st.len() != STATE_RECORD_SIZE {
            return Err("Invalid .paac state record length".into());
        }
        out.extend_from_slice(st);
    }

    // Section 4
    out.extend_from_slice(&p.sec4_raw);

    // Section 5
    out.extend_from_slice(&(p.branches.len() as u32).to_le_bytes());
    for br in &p.branches {
        if br.len() != BRANCH_RECORD_SIZE {
            return Err("Invalid .paac branch record length".into());
        }
        out.extend_from_slice(br);
    }

    // Section 6
    out.extend_from_slice(&p.sec6_header);
    out.extend_from_slice(&(p.sec6_entries.len() as u16).to_le_bytes());
    for e in &p.sec6_entries {
        if e.len() != SEC6_RECORD_SIZE {
            return Err("Invalid .paac sec6 record length".into());
        }
        out.extend_from_slice(e);
    }

    // Sections 7 & 8
    out.extend_from_slice(&p.sec7_8_raw);
    Ok(out)
}

/// Injects custom unarmed finishers **additively** into `fist_upper.paac` using Zero-Shift
/// appending across Sections 1, 2, 3 (strictly sorted hashes > `0xfffca0da`), 5, and 6.
/// All vanilla actions, `.paa` paths, states, branches, conditions, and Sec7/Sec8 remain intact.
pub fn inject_additive_finishers(
    vanilla_paac: &[u8],
    specs: &[AdditiveFinisherSpec],
) -> Result<Vec<u8>, String> {
    if specs.is_empty() {
        return Err("At least one finisher must be enabled for injection.".into());
    }
    let mut paac = parse_fist_upper(vanilla_paac)?;

    // Ensure custom hashes are strictly ascending and greater than the last vanilla state hash.
    let last_vanilla_hash = {
        let last = paac
            .states
            .last()
            .ok_or_else(|| "No states in fist_upper.paac".to_string())?;
        read_u32(last, 0x18)?
    };
    let mut prev_hash = last_vanilla_hash;

    for spec in specs {
        if spec.custom_state_hash <= prev_hash {
            return Err(format!(
                "Finisher '{}' custom state hash 0x{:08x} must exceed previous hash 0x{:08x} to preserve Sec3 binary-search sort order.",
                spec.id, spec.custom_state_hash, prev_hash
            ));
        }
        prev_hash = spec.custom_state_hash;

        if spec.donor_state_idx >= paac.states.len() {
            return Err(format!(
                "Donor state index {} out of range for finisher '{}'",
                spec.donor_state_idx, spec.id
            ));
        }

        // 1. Append custom .paa path to String Table 0 (leaves 0..712 untouched).
        let new_paa_idx = paac.paa_paths.len() as u16;
        paac.paa_paths.push(spec.custom_paa_rel.clone());

        // 2. Clone donor's Section 1 action record, retargeting paaIdxA/B to new_paa_idx.
        let donor_action_idx = read_u16(&paac.states[spec.donor_state_idx], 0x54)? as usize;
        if donor_action_idx >= paac.actions.len() {
            return Err(format!(
                "Donor action index {donor_action_idx} out of range for finisher '{}'",
                spec.id
            ));
        }
        let mut new_action = paac.actions[donor_action_idx].clone();
        write_u16(&mut new_action, 0x9c, new_paa_idx);
        write_u16(&mut new_action, 0x9e, new_paa_idx);
        let new_action_idx = paac.actions.len() as u16;
        paac.actions.push(new_action);

        // 3. Clone donor's Section 3 state, patch hash & action_idx, append in sorted order.
        let mut new_state = paac.states[spec.donor_state_idx].clone();
        write_u32(&mut new_state, 0x18, spec.custom_state_hash);
        write_u16(&mut new_state, 0x54, new_action_idx);
        paac.states.push(new_state);

        // 4. For each unique donor branch, clone to end of Sec5 targeting custom_state_hash.
        let mut donor_to_new_br: Vec<(usize, u16)> = Vec::new();
        for &dbr in &spec.donor_branch_idxs {
            if dbr >= paac.branches.len() {
                return Err(format!(
                    "Donor branch index {dbr} out of range for finisher '{}'",
                    spec.id
                ));
            }
            let mut new_br = paac.branches[dbr].clone();
            write_u32(&mut new_br, 20, spec.custom_state_hash);
            let new_br_idx = paac.branches.len() as u16;
            paac.branches.push(new_br);
            donor_to_new_br.push((dbr, new_br_idx));
        }

        // 5. For each parent hook, copy parent's Sec6 range to the end + append 1 cloned dispatch entry.
        for &(parent_state_idx, donor_br_idx) in &spec.parent_hooks {
            if parent_state_idx >= paac.states.len() {
                return Err(format!(
                    "Parent state index {parent_state_idx} out of range for finisher '{}'",
                    spec.id
                ));
            }
            let new_br_idx = donor_to_new_br
                .iter()
                .find(|(d, _)| *d == donor_br_idx)
                .map(|(_, n)| *n)
                .ok_or_else(|| {
                    format!(
                        "Parent hook references unlisted donor branch {donor_br_idx} for '{}'",
                        spec.id
                    )
                })?;

            let old_start = read_u16(&paac.states[parent_state_idx], 0xe4)? as usize;
            let old_count = read_u16(&paac.states[parent_state_idx], 0xe8)? as usize;
            if old_start + old_count > paac.sec6_entries.len() {
                return Err(format!(
                    "Parent state {parent_state_idx} Sec6 range [{old_start}..+{old_count}] out of bounds"
                ));
            }

            // Locate donor dispatch entry inside parent state's current Sec6 slice.
            let mut donor_entry: Option<Vec<u8>> = None;
            let new_start = paac.sec6_entries.len() as u16;
            for k in 0..old_count {
                let entry = paac.sec6_entries[old_start + k].clone();
                if entry[31] == 1 && read_u16(&entry, 14)? as usize == donor_br_idx {
                    donor_entry = Some(entry.clone());
                }
                paac.sec6_entries.push(entry);
            }
            let mut cloned_dispatch = donor_entry.ok_or_else(|| {
                format!(
                    "Could not find donor branch {donor_br_idx} in parent state {parent_state_idx} Sec6 slice for '{}'",
                    spec.id
                )
            })?;
            write_u16(&mut cloned_dispatch, 14, new_br_idx);
            paac.sec6_entries.push(cloned_dispatch);

            write_u16(&mut paac.states[parent_state_idx], 0xe4, new_start);
            write_u16(
                &mut paac.states[parent_state_idx],
                0xe8,
                (old_count + 1) as u16,
            );
        }
    }

    encode_fist_upper(&paac)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_fist_upper_rejects_short_buffer() {
        assert!(parse_fist_upper(b"short").is_err());
    }
}
