//! U11 raw-only bounded day reader. Never calls the tail reader's full-history
//! fallback and never synthesizes unified from K/N. Caps are failure evidence,
//! not evidence that a session was completely captured. CSV/writer are unchanged.
//! The row cap still permits its one boundary row; lint cleanup must not lower it.
use super::*;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;

/// BT #126 test-only probes: which thread ran each candle_wal-waiting reader,
/// keyed by `(data_root, code)` so parallel tests stay isolated.
#[cfg(test)]
pub(crate) type ThreadLog = std::sync::LazyLock<std::sync::Mutex<Vec<(String, String, std::thread::ThreadId)>>>;
#[cfg(test)]
pub(crate) static TODAY_READ_THREADS: ThreadLog = std::sync::LazyLock::new(Default::default);
#[cfg(test)]
pub(crate) static TODAY_GENERATION_IS_CURRENT_THREADS: ThreadLog = std::sync::LazyLock::new(Default::default);
#[cfg(test)]
pub(crate) static TODAY_GENERATION_SIGNAL_THREADS: ThreadLog = std::sync::LazyLock::new(Default::default);
#[cfg(test)]
fn probe(log: &ThreadLog, data_root: &str, code: &str) {
    log.lock().unwrap().push((data_root.into(), code.into(), std::thread::current().id()));
}

pub const MAX_ROWS: usize = 1500;
pub const MAX_BYTES: usize = 512 * 1024;
#[derive(Clone, Debug)]
pub struct RawDay {
    pub rows: Vec<crate::candle_csv::Row>,
    pub generation_id: Option<String>,
    pub termination: String,
    pub bytes_read: usize,
    pub rows_parsed: usize,
}
impl RawDay {
    pub fn boundary_proven(&self) -> bool {
        matches!(self.termination.as_str(), "eof" | "previous_day")
    }
}
fn identity(m: &std::fs::Metadata, wal: u64) -> String {
    crate::calendar_contract::hash(
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}",
            m.dev(),
            m.ino(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
            wal
        )
        .as_bytes(),
    )
}
/// The same generation used by the bounded reader, without opening the CSV.
/// A conflict or absent file must also change the admission revision.
pub fn generation_signal(data_root: &str, venue: &str, code: &str) -> String {
    #[cfg(test)]
    probe(&TODAY_GENERATION_SIGNAL_THREADS, data_root, code);
    let path = csv_path(data_root, venue, "1m", code);
    if !crate::candle_wal::readable(&path) {
        return "wal_conflict".into();
    }
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() => {
            identity(&meta, crate::candle_wal::file_commit_generation(&path))
        }
        Ok(_) => "not_file".into(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => "not_found".into(),
        Err(_) => "metadata_failed".into(),
    }
}
/// Metadata-only recheck after an awaited provider leg. No second CSV scan or
/// broker call is allowed; a replaced/committed source invalidates evidence.
pub fn generation_is_current(data_root: &str, venue: &str, code: &str, raw: &RawDay) -> bool {
    #[cfg(test)]
    probe(&TODAY_GENERATION_IS_CURRENT_THREADS, data_root, code);
    let path = csv_path(data_root, venue, "1m", code);
    if !crate::candle_wal::readable(&path) {
        return false;
    }
    match std::fs::metadata(&path) {
        Ok(meta) => {
            raw.generation_id.as_deref()
                == Some(
                    identity(
                        &meta,
                        crate::candle_wal::commit_generation(path.parent().unwrap()),
                    )
                    .as_str(),
                )
        }
        Err(e) => e.kind() == std::io::ErrorKind::NotFound && raw.termination == "not_found",
    }
}
pub fn read(
    data_root: &str,
    venue: &str,
    code: &str,
    from_ts: i64,
    to_ts_exclusive: i64,
) -> RawDay {
    #[cfg(test)]
    probe(&TODAY_READ_THREADS, data_root, code);
    let mut out = RawDay {
        rows: vec![],
        generation_id: None,
        termination: "read_failed".into(),
        bytes_read: 0,
        rows_parsed: 0,
    };
    if !matches!(venue, "krx" | "nxt" | "unified")
        || code.len() != 6
        || !code.bytes().all(|b| b.is_ascii_alphanumeric())
        || from_ts >= to_ts_exclusive
    {
        return out;
    }
    let path = csv_path(data_root, venue, "1m", code);
    if !crate::candle_wal::readable(&path) {
        out.termination = "wal_conflict".into();
        return out;
    }
    let mut file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            if e.kind() == std::io::ErrorKind::NotFound {
                out.termination = "not_found".into();
            }
            return out;
        }
    };
    let work = || -> Result<RawDay> {
        let before = file.metadata()?;
        let wal = crate::candle_wal::commit_generation(path.parent().unwrap());
        let generation = identity(&before, wal);
        let bytes = before.len().min(MAX_BYTES as u64) as usize;
        let start = before.len() - bytes as u64;
        file.seek(SeekFrom::Start(start))?;
        let mut buf = vec![0; bytes];
        file.read_exact(&mut buf)?;
        out.bytes_read = bytes;
        out.generation_id = Some(generation.clone());
        if !buf.is_empty() && buf.last() != Some(&b'\n') {
            out.termination = "partial_write".into();
            return Ok(out);
        }
        let first = if start == 0 {
            0
        } else {
            buf.iter()
                .position(|b| *b == b'\n')
                .map_or(buf.len(), |i| i + 1)
        };
        let text = std::str::from_utf8(&buf[first..])?;
        out.termination = if start == 0 { "eof" } else { "byte_cap" }.into();
        let mut later = None;
        for line in text.lines().rev() {
            if out.rows_parsed > MAX_ROWS {
                out.termination = "row_cap".into();
                break;
            }
            out.rows_parsed += 1;
            let row = match crate::candle_csv::Row::parse(line) {
                Ok(r) => r,
                Err(_) => {
                    out.termination = "malformed_row".into();
                    break;
                }
            };
            let ts = row.candle.ts;
            if later.is_some_and(|later| ts > later) {
                out.termination = "reverse_order".into();
                break;
            }
            later = Some(ts);
            if ts < from_ts {
                out.termination = "previous_day".into();
                break;
            }
            if ts >= to_ts_exclusive {
                out.termination = "future_date".into();
                break;
            }
            if out.rows.len() == MAX_ROWS {
                out.termination = "row_cap".into();
                break;
            }
            out.rows.push(row);
        }
        if identity(
            &file.metadata()?,
            crate::candle_wal::commit_generation(path.parent().unwrap()),
        ) != generation
            || identity(&std::fs::metadata(&path)?, wal) != generation
            || !crate::candle_wal::readable(&path)
        {
            out.rows.clear();
            out.generation_id = None;
            out.termination = "generation_changed".into();
        }
        out.rows.reverse();
        Ok(out)
    };
    work().unwrap_or_else(|_| RawDay {
        rows: vec![],
        generation_id: None,
        termination: "read_failed".into(),
        bytes_read: 0,
        rows_parsed: 0,
    })
}
