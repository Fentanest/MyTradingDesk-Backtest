//! BT-BOOT-FAST: small, synchronous startup counters, not a metrics registry.
//! Read bytes count successful Read returns (including reads before an error).
//! Runtime callers are unobserved unless an explicit measurement is active.
use std::{
    cell::RefCell,
    io::Read,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Source {
    Wal,
    Descriptor,
    Settled,
    Metadata,
    Csv,
    Proof,
    Raw,
}
pub(crate) fn source(path: &Path) -> Source {
    match path.extension().and_then(|v| v.to_str()) {
        Some("wal") => Source::Wal,
        Some("coordinate") => Source::Descriptor,
        _ if path.to_string_lossy().contains("row-proofs/") => Source::Proof,
        _ if path.to_string_lossy().contains("provider-raw/") => Source::Raw,
        _ if path.to_string_lossy().ends_with(".settled.json") => Source::Settled,
        _ => Source::Csv,
    }
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Counts {
    pub bytes: [u64; 7],
    pub verified: u64,
    pub skipped_settled: u64,
    pub pending: u64,
    pub total: Option<u64>,
    pub validation_ns: u64,
    pub validation_calls: u64,
    pub reasons: [u64; 7],
    pub full_attempted: u64,
    pub redo_applied: u64,
    pub scope_failed: u64,
}
struct Active {
    counts: Counts,
    since: Instant,
    last: Instant,
    previous: Counts,
    startup: bool,
    io_start: Option<[u64; 4]>,
    io_last: Option<[u64; 4]>,
    coordinate: String,
    warnings: u32,
    validation_depth: usize,
}
thread_local! { static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) }; }
static BOOT: OnceLock<(Instant, String)> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);
fn boot() -> &'static (Instant, String) {
    BOOT.get_or_init(|| {
        (
            Instant::now(),
            format!(
                "{}-{}",
                std::process::id(),
                chrono::Utc::now().timestamp_millis()
            ),
        )
    })
}
pub(crate) fn first_ready() {
    if BOOT.get().is_some() && !READY.swap(true, Ordering::Relaxed) {
        tracing::info!(event="core_startup_phase", boot_id=%boot().1, phase="ready", state="end", elapsed_ms=boot().0.elapsed().as_millis());
    }
}
pub(crate) struct Phase {
    name: &'static str,
    since: Instant,
    outcome: &'static str,
}
impl Phase {
    pub fn start(name: &'static str) -> Self {
        tracing::info!(event="core_startup_phase", boot_id=%boot().1, phase=name, state="start");
        Self {
            name,
            since: Instant::now(),
            outcome: "incomplete",
        }
    }
    pub fn finish(mut self, ok: bool) {
        self.outcome = if ok { "ok" } else { "failed" };
    }
}
impl Drop for Phase {
    fn drop(&mut self) {
        tracing::info!(event="core_startup_phase", boot_id=%boot().1, phase=self.name, state="end", outcome=self.outcome,
            phase_ms=self.since.elapsed().as_millis(), elapsed_ms=boot().0.elapsed().as_millis());
    }
}
pub(crate) struct Capture {
    previous: Option<Active>,
}
impl Capture {
    pub fn start(startup: bool) -> Self {
        let now = Instant::now();
        let previous = ACTIVE.with(|a| {
            a.replace(Some(Active {
                counts: Counts::default(),
                since: now,
                last: now,
                previous: Counts::default(),
                startup,
                io_start: process_io(),
                io_last: process_io(),
                coordinate: String::new(),
                warnings: 0,
                validation_depth: 0,
            }))
        });
        Self { previous }
    }
    #[cfg(test)]
    pub fn counts(&self) -> Counts {
        ACTIVE.with(|a| a.borrow().as_ref().unwrap().counts.clone())
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        ACTIVE.with(|a| {
            a.replace(self.previous.take());
        });
    }
}
pub(crate) fn startup_phase(name: &'static str) -> Option<Phase> {
    ACTIVE
        .with(|a| a.borrow().as_ref().is_some_and(|a| a.startup))
        .then(|| Phase::start(name))
}
pub(crate) fn reason(reason: &str) {
    let index = match reason {
        "period_reset_incomplete" => 0,
        "writer_busy" => 1,
        "generation_busy" => 2,
        "evidence_conflict" => 3,
        "missing_or_stale_receipt" => 4,
        "storage_unavailable" => 5,
        _ => 6,
    };
    ACTIVE.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.counts.reasons[index] += 1;
        }
    });
}
pub(crate) fn full_attempted() {
    ACTIVE.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.counts.full_attempted += 1;
        }
    });
}
pub(crate) fn redo_applied() {
    ACTIVE.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.counts.redo_applied += 1;
        }
    });
}
pub(crate) fn scope_failed() {
    ACTIVE.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.counts.scope_failed += 1;
        }
    });
}
pub(crate) fn current_coordinate(c: &str) {
    ACTIVE.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.coordinate = c.to_owned();
        }
    });
}
pub(crate) fn detail_warning() -> bool {
    ACTIVE.with(|a| {
        let mut a = a.borrow_mut();
        let Some(a) = a.as_mut().filter(|a| a.startup) else {
            return true;
        };
        a.warnings += 1;
        a.warnings <= 20
    })
}
pub(crate) fn total(n: u64) {
    ACTIVE.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.counts.total = Some(n);
        }
    });
}
pub(crate) fn add(source: Source, bytes: usize) {
    ACTIVE.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.counts.bytes[source as usize] += bytes as u64;
        }
    });
}
pub(crate) struct CountRead<R> {
    pub inner: R,
    pub source: Source,
}
impl<R: Read> Read for CountRead<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = crate::candle_audit::read(&mut self.inner, buf, self.source)?;
        add(self.source, n);
        progress(false, "read");
        Ok(n)
    }
}
pub(crate) fn skipped_settled() {
    ACTIVE.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.counts.skipped_settled += 1;
        }
    });
    progress(false, "settled_for_startup");
}
pub(crate) fn coordinate(ok: bool) {
    ACTIVE.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            if ok {
                a.counts.verified += 1;
            } else {
                a.counts.pending += 1;
            }
        }
    });
    progress(false, "coordinate");
}
pub(crate) fn progress(force: bool, outcome: &str) {
    ACTIVE.with(|cell| {
        let mut borrow = cell.borrow_mut(); let Some(a) = borrow.as_mut().filter(|a| a.startup) else { return };
        let processed = a.counts.verified + a.counts.pending + a.counts.skipped_settled;
        let interval_processed = processed - a.previous.verified - a.previous.pending - a.previous.skipped_settled;
        if !force && (a.last.elapsed() < Duration::from_secs(5) || (interval_processed < 250 && a.last.elapsed() < Duration::from_secs(10))) { return; }
        let delta = std::array::from_fn::<_, 7, _>(|i| a.counts.bytes[i] - a.previous.bytes[i]);
        let io = process_io();
        let delta_io = |from: Option<[u64;4]>| io.zip(from).map(|(v, old)| std::array::from_fn::<_,4,_>(|i| v[i].saturating_sub(old[i])));
        tracing::info!(event="candle_wal_recovery_progress", scope="startup", boot_id=%boot().1, outcome,
            current_coordinate=%a.coordinate, current_phase=outcome, detail_warnings_suppressed=a.warnings.saturating_sub(20),
            full_attempted=a.counts.full_attempted, redo_applied=a.counts.redo_applied, scope_failed=a.counts.scope_failed,
            processed, full_verified=a.counts.verified, pending=a.counts.pending, skipped_settled=a.counts.skipped_settled,
            total_known=a.counts.total.is_some(), total_wals=?a.counts.total, elapsed_ms=a.since.elapsed().as_millis(), interval_ms=a.last.elapsed().as_millis(), interval_processed,
            reason_names="period_reset_incomplete,writer_busy,generation_busy,evidence_conflict,missing_or_stale_receipt,storage_unavailable,projection_unavailable", pending_by_reason=?a.counts.reasons,
            sources="wal,descriptor,settled,metadata,canonical_csv,row_proof,provider_raw", read_bytes=?a.counts.bytes, interval_read_bytes=?delta,
            process_io_delta=?delta_io(a.io_start), interval_process_io_delta=?delta_io(a.io_last));
        a.io_last = io;
        a.previous = a.counts.clone(); a.last = Instant::now();
    });
}
fn process_io() -> Option<[u64; 4]> {
    let raw = std::fs::read_to_string("/proc/self/io").ok()?;
    let mut out = [0; 4];
    for (i, key) in ["rchar:", "read_bytes:", "wchar:", "write_bytes:"]
        .iter()
        .enumerate()
    {
        out[i] = raw
            .lines()
            .find_map(|l| l.strip_prefix(key))?
            .trim()
            .parse()
            .ok()?;
    }
    Some(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boot_fast_read_bytes_and_exclusive_outcomes() {
        let capture = Capture::start(false);
        let mut r = CountRead {
            inner: &b"proof"[..],
            source: Source::Proof,
        };
        let mut buf = [0; 3];
        assert_eq!(r.read(&mut buf).unwrap(), 3);
        assert_eq!(r.read(&mut buf).unwrap(), 2);
        full_attempted();
        full_attempted();
        redo_applied();
        scope_failed();
        skipped_settled();
        coordinate(true);
        coordinate(false);
        let c = capture.counts();
        assert_eq!(c.bytes[Source::Proof as usize], 5);
        assert_eq!((c.verified, c.pending, c.skipped_settled), (1, 1, 1));
        assert_eq!(
            (c.full_attempted, c.redo_applied, c.scope_failed),
            (2, 1, 1)
        );
        {
            let nested = Capture::start(false);
            add(Source::Wal, 4);
            assert_eq!(nested.counts().bytes[0], 4);
        }
        assert_eq!(capture.counts().bytes[0], 0);
    }
}

/// Nested validation spans count once; filesystem publication/fsync is reported
/// separately as whole-commit wall time by the benchmark.
pub(crate) struct Validation {
    started: Option<Instant>,
}
impl Validation {
    pub fn start() -> Self {
        Self {
            started: ACTIVE.with(|a| {
                let mut a = a.borrow_mut();
                a.as_mut().map(|a| {
                    a.validation_depth += 1;
                    Instant::now()
                })
            }),
        }
    }
}
impl Drop for Validation {
    fn drop(&mut self) {
        if let Some(started) = self.started {
            ACTIVE.with(|a| {
                if let Some(a) = a.borrow_mut().as_mut() {
                    a.validation_depth -= 1;
                    if a.validation_depth == 0 {
                        a.counts.validation_ns += started.elapsed().as_nanos() as u64;
                        a.counts.validation_calls += 1;
                    }
                }
            });
        }
    }
}
