//! Reader for the old LinkMeter's rrdtool databases (`hm.rrd`, stashed cooks).
//!
//! The format is a memory dump of C structs, so it depends on the machine that
//! wrote it. The OpenWrt LinkMeter ran on 32-bit ARM, whose files a 64-bit
//! rrdtool refuses to open; hence this small reader, which handles both.
//! Layout: rrdtool 1.4 `rrd_format.h`, version "0003".

use lm_core::Sample;
use std::collections::BTreeMap;

const FLOAT_COOKIE: f64 = 8.642135E130;
/// Data source names in the order of `linkmeterd.lua`
const SOURCES: [&str; 8] = ["sp", "t0", "t1", "t2", "t3", "out", "f", "s"];

struct Reader<'a> {
    data: &'a [u8],
    /// Size of `unsigned long` and `time_t`: 4 or 8
    word: usize,
}

impl Reader<'_> {
    fn bytes<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        self.data.get(at..at.checked_add(N)?)?.try_into().ok()
    }

    fn word(&self, at: usize) -> Option<usize> {
        let v = if self.word == 4 {
            u64::from(u32::from_le_bytes(self.bytes(at)?))
        } else {
            u64::from_le_bytes(self.bytes(at)?)
        };
        usize::try_from(v).ok()
    }

    fn double(&self, at: usize) -> Option<f64> {
        Some(f64::from_le_bytes(self.bytes(at)?))
    }

    /// NUL terminated text in a 20 byte field.
    fn text(&self, at: usize) -> Option<String> {
        let b: [u8; 20] = self.bytes(at)?;
        let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        Some(String::from_utf8_lossy(&b[..end]).into_owned())
    }
}

fn align8(n: usize) -> usize {
    n.div_ceil(8) * 8
}

/// Samples of all archives in time order; where archives overlap, the finest
/// resolution is used. Rows without any data are left out.
pub fn read(data: &[u8]) -> Result<Vec<Sample>, String> {
    if !data.starts_with(b"RRD\0") {
        return Err("not an rrdtool database".into());
    }
    if data.get(4..8) != Some(b"0003") {
        return Err("unsupported rrdtool database version".into());
    }
    [4, 8]
        .into_iter()
        .find_map(|word| read_as(&Reader { data, word }))
        .ok_or_else(|| "damaged file, or not a LinkMeter database".into())
}

/// Parse assuming a word size; `None` if the file does not fit that layout.
fn read_as(r: &Reader) -> Option<Vec<Sample>> {
    const UNIVALS: usize = 10 * 8;
    let w = r.word;
    if r.double(16)? != FLOAT_COOKIE {
        return None;
    }
    let (ds_cnt, rra_cnt, step) = (r.word(24)?, r.word(24 + w)?, r.word(24 + 2 * w)?);
    if !(1..=64).contains(&ds_cnt) || !(1..=64).contains(&rra_cnt) || !(1..=86400).contains(&step) {
        return None;
    }
    let ds_defs = align8(24 + 3 * w) + UNIVALS;
    let rra_defs = ds_defs + ds_cnt * (40 + UNIVALS);
    // cf_nam[20], then two words, then the parameters
    let (rra_words, rra_size) = if w == 4 { (20, 32 + UNIVALS) } else { (24, 40 + UNIVALS) };
    let live_head = rra_defs + rra_cnt * rra_size;
    let pdp_prep = live_head + 2 * w;
    let cdp_prep = pdp_prep + ds_cnt * (32 + UNIVALS);
    let rra_ptrs = cdp_prep + ds_cnt * rra_cnt * UNIVALS;
    let mut pos = rra_ptrs + rra_cnt * w;

    let mut column = [0; SOURCES.len()];
    for (c, name) in column.iter_mut().zip(SOURCES) {
        *c = (0..ds_cnt).find(|i| r.text(ds_defs + i * (40 + UNIVALS)).as_deref() == Some(name))?;
    }
    let last_update = r.word(live_head)?;

    struct Archive {
        step: usize,
        rows: usize,
        newest: usize,
        pos: usize,
    }
    let mut archives = Vec::new();
    for i in 0..rra_cnt {
        let def = rra_defs + i * rra_size;
        let (rows, per_row) = (r.word(def + rra_words)?, r.word(def + rra_words + w)?);
        let newest = r.word(rra_ptrs + i * w)?;
        if rows == 0 || newest >= rows || per_row == 0 {
            return None;
        }
        if r.text(def)? == "AVERAGE" {
            archives.push(Archive { step: step.checked_mul(per_row)?, rows, newest, pos });
        }
        pos = pos.checked_add(rows.checked_mul(ds_cnt * 8)?)?;
    }
    // The size must match exactly; this is also what tells the word sizes apart
    if pos != r.data.len() {
        return None;
    }

    // Coarsest first, so that finer archives replace the period they cover
    archives.sort_by_key(|a| std::cmp::Reverse(a.step));
    let mut samples: BTreeMap<i64, Sample> = BTreeMap::new();
    for a in &archives {
        let end = (last_update - last_update % a.step) as i64;
        let mut rows = Vec::new();
        for age in (0..a.rows).rev() {
            let row = (a.newest + a.rows - age) % a.rows;
            let value = |src: usize| r.double(a.pos + (row * ds_cnt + column[src]) * 8).filter(|v| v.is_finite());
            let s = Sample {
                time: end - (age * a.step) as i64,
                sp: value(0),
                temps: [value(1), value(2), value(3), value(4)],
                out: value(5),
                fan: value(6),
                servo: value(7),
            };
            if s.time > 0 && (s.sp.is_some() || s.out.is_some() || s.temps.iter().any(Option::is_some)) {
                rows.push(s);
            }
        }
        if let Some(first) = rows.first() {
            // rows are stamped with the end of their period
            samples.split_off(&(first.time - a.step as i64 + 1));
        }
        samples.extend(rows.into_iter().map(|s| (s.time, s)));
    }
    Some(samples.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Written by rrdtool 1.7 on armhf and arm64 with the data sources of
    // linkmeterd.lua: 15 minutes of data from 1700000000, probes 2 and 3 not
    // connected, lid open (output -100) from second 602 to 638.
    const FILE_32: &[u8] = include_bytes!("../testdata/lm-32bit.rrd");
    const FILE_64: &[u8] = include_bytes!("../testdata/lm-64bit.rrd");
    const T: i64 = 1_700_000_000;

    #[test]
    fn reads_both_word_sizes_alike() {
        let a = read(FILE_32).unwrap();
        assert!(!a.is_empty());
        assert_eq!(a, read(FILE_64).unwrap());
    }

    #[test]
    fn values_match_rrdtool_fetch() {
        let s = read(FILE_32).unwrap();
        assert!(s.windows(2).all(|w| w[0].time < w[1].time));
        let at = |t: i64| s.iter().find(|s| s.time == t).unwrap_or_else(|| panic!("no row at {t}"));
        // newest rows come from the 10 s archive
        let last = s.last().unwrap();
        assert_eq!(last.time, T + 900);
        assert_eq!((last.sp, last.fan, last.servo), (Some(225.0), Some(40.0), Some(0.0)));
        assert_eq!(last.temps[2], None);
        assert_eq!(s[s.len() - 2].time, T + 890);
        // the lid period is only in the coarser archives and stays negative
        assert!(at(T + 640).out.unwrap() < 0.0);
        // values printed by `rrdtool fetch` for the 120 s archive
        assert_eq!((s[0].time, s[0].temps[0]), (T + 40, Some(200.0)));
        let row = at(T + 160);
        assert!((row.temps[0].unwrap() - 201.2).abs() < 1e-9 && (row.temps[1].unwrap() - 102.9).abs() < 1e-9);
    }

    #[test]
    fn rejects_other_files() {
        assert!(read(b"").is_err());
        assert!(read(b"<html>").is_err());
        assert!(read(&FILE_32[..FILE_32.len() - 8]).is_err());
        // no panics on corrupted headers
        for i in 0..1200 {
            let mut d = FILE_32.to_vec();
            d[i] = 0xff;
            let _ = read(&d);
        }
    }
}
