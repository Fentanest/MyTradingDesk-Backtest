//! N7-D CSV v2 codec. Hashes use UTF-8 comma-delimited canonical scalar fields
//! (Rust's round-trip Display), with no newline. content = SHA256(first 8 fields),
//! row = SHA256(content hex || proof_id hex). No self-reference in provider proof.
//! Six-column history is explicitly unattributed; inferring LS from its directory
//! was rejected because historical KIS repairs used the same files.

use crate::candle::Candle;
use anyhow::{bail, Result};

pub fn sha(bytes: &[u8]) -> String {
    crate::util::sha256_hex(bytes)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub candle: Candle,
    pub source: String,
    pub price_basis: String,
    pub proof_id: String,
    pub row_hash: String,
}

impl Row {
    pub fn legacy(candle: Candle) -> Self {
        let mut row = Self {
            candle,
            source: "legacy_unattributed".into(),
            price_basis: "unknown".into(),
            proof_id: String::new(),
            row_hash: String::new(),
        };
        row.seal();
        row
    }
    fn content(&self) -> String {
        let c = self.candle;
        format!(
            "{},{},{},{},{},{},{},{}",
            c.ts, c.open, c.high, c.low, c.close, c.volume, self.source, self.price_basis
        )
    }
    pub fn content_hash(&self) -> String {
        sha(self.content().as_bytes())
    }
    pub fn seal(&mut self) {
        self.row_hash = sha(format!("{}{}", self.content_hash(), self.proof_id).as_bytes());
    }
    pub fn encode(&self) -> String {
        format!("{},{},{}\n", self.content(), self.proof_id, self.row_hash)
    }
    pub fn parse(line: &str) -> Result<Self> {
        let p: Vec<_> = line.split(',').collect();
        if !matches!(p.len(), 6 | 10) {
            bail!("invalid candle CSV shape");
        }
        let candle = Candle::new(
            p[0].parse()?,
            p[1].parse()?,
            p[2].parse()?,
            p[3].parse()?,
            p[4].parse()?,
            p[5].parse()?,
        );
        if p.len() == 6 {
            return Ok(Self::legacy(candle));
        }
        let row = Self {
            candle,
            source: p[6].into(),
            price_basis: p[7].into(),
            proof_id: p[8].into(),
            row_hash: p[9].into(),
        };
        if !matches!(row.source.as_str(), "ls" | "kis" | "legacy_unattributed") {
            bail!("invalid candle source");
        }
        if row.source != "legacy_unattributed"
            && (!is_hash(&row.proof_id)
                || row.price_basis == "unknown"
                || row.price_basis.is_empty())
        {
            bail!("basis_mismatch: attributed row without basis/proof");
        }
        if row.source == "legacy_unattributed" && !row.proof_id.is_empty() {
            bail!("legacy row cannot claim provider proof");
        }
        if row.row_hash != sha(format!("{}{}", row.content_hash(), row.proof_id).as_bytes()) {
            bail!("candle row_hash mismatch");
        }
        Ok(row)
    }
}
/// Parse one 6/10-column CSV line to its candle, discarding invalid rows.
pub fn parse_candle(line: &str) -> Option<Candle> {
    Row::parse(line).ok().map(|row| row.candle)
}
pub fn is_hash(s: &str) -> bool {
    crate::util::is_valid_lowercase_sha256_hex(s)
}
/// BT #126 test probe: which thread ran each `read`.
#[cfg(test)]
pub(crate) static CSV_READ_THREADS: std::sync::LazyLock<
    std::sync::Mutex<Vec<(std::path::PathBuf, std::thread::ThreadId)>>,
> = std::sync::LazyLock::new(Default::default);
#[cfg(test)]
fn recorded_threads_for_path(
    store: &std::sync::LazyLock<
        std::sync::Mutex<Vec<(std::path::PathBuf, std::thread::ThreadId)>>,
    >,
    path: &std::path::Path,
) -> Vec<std::thread::ThreadId> {
    store
        .lock()
        .unwrap()
        .iter()
        .filter(|(p, _)| p == path)
        .map(|(_, t)| *t)
        .collect()
}
#[cfg(test)]
pub(crate) fn test_read_threads(path: &std::path::Path) -> Vec<std::thread::ThreadId> {
    recorded_threads_for_path(&CSV_READ_THREADS, path)
}
/// Runs blocking candle-store work (CSV/WAL reads) off the runtime thread.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| {
            #[cfg(test)]
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            Err(anyhow::anyhow!("candle store blocking task failed: {error}"))
        })
}
/// BT #126 test probe: threads that ran a `read_async` body (per path).
#[cfg(test)]
pub(crate) static CSV_ASYNC_READ_THREADS: std::sync::LazyLock<
    std::sync::Mutex<Vec<(std::path::PathBuf, std::thread::ThreadId)>>,
> = std::sync::LazyLock::new(Default::default);
#[cfg(test)]
pub(crate) fn test_async_read_threads(path: &std::path::Path) -> Vec<std::thread::ThreadId> {
    recorded_threads_for_path(&CSV_ASYNC_READ_THREADS, path)
}
/// `read` waits on candle_wal readability and does blocking file I/O; async
/// callers use this so the runtime worker thread is never held.
pub(crate) async fn read_async(path: std::path::PathBuf) -> Result<Vec<Row>> {
    tokio::task::spawn_blocking(move || {
        #[cfg(test)]
        CSV_ASYNC_READ_THREADS
            .lock()
            .unwrap()
            .push((path.clone(), std::thread::current().id()));
        read(&path)
    })
        .await
        .unwrap_or_else(|error| {
            #[cfg(test)]
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            Err(anyhow::anyhow!("candle CSV read task failed: {error}"))
        })
}
pub fn read(path: &std::path::Path) -> Result<Vec<Row>> {
    #[cfg(test)]
    CSV_READ_THREADS.lock().unwrap().push((path.to_path_buf(), std::thread::current().id()));
    if let Err(e) = crate::candle_wal::check_readable(path) {
        if crate::candle_wal::is_transient_read_contention(&e) {
            return Err(e);
        }
        return Err(e.context("recovery_conflict: isolated CSV"));
    }
    let body = match std::fs::read_to_string(path) {
        Ok(body) => body,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    body.lines().map(Row::parse).collect()
}
