"""Apply the M1 measurement seam to a verified git-archive source tree."""

from __future__ import annotations

import difflib
import hashlib
import shutil
import subprocess
from pathlib import Path

from common import REPO_ROOT, REVISIONS, SafetyError, sha256_file, write_json_new

DATA = Path("apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs")
ALLOC = Path("apps/open-trading-api/core-engine-rust/src/watch_bot/cycle/metrics_fixture.rs")
CYCLE = Path("apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs")
WATCHBOT = Path("apps/open-trading-api/core-engine-rust/src/watch_bot.rs")
HELPER = Path("apps/open-trading-api/core-engine-rust/src/m1_bench.rs")


def _git_blob_sha(revision: str, relative: Path) -> str:
    raw = subprocess.check_output(["git", "show", f"{revision}:{relative.as_posix()}"], cwd=REPO_ROOT)
    return hashlib.sha256(raw).hexdigest()


def _replace_once(text: str, before: str, after: str, label: str) -> str:
    count = text.count(before)
    if count != 1:
        raise SafetyError(f"archive patch anchor {label} count={count}")
    return text.replace(before, after, 1)


def _instrument_data(text: str) -> str:
    text = _replace_once(
        text,
        "#[cfg(test)]\nmod tests {\n",
        "#[cfg(test)]\n#[path = \"m1_bench.rs\"]\nmod m1_bench;\n\n#[cfg(test)]\nmod tests {\n",
        "m1 module",
    )
    old = '''pub(crate) fn apply_wal_rows(
    data_root: &str,
    coordinate: &str,
    rows: &[crate::candle_csv::Row],
    error: Option<&str>,
) -> Result<()> {
    let _writer = SERIES_WRITE_LOCK
        .lock()
        .map_err(|_| anyhow!("series ledger lock poisoned"))?;
    let root = Path::new(data_root);
    let path = root.join(coordinate);
    let Some(key) = series_key_from_path(root, &path) else {
        return Err(anyhow!("unrecognized WAL series {coordinate}"));
    };
    let ledger_path = series_ledger_path(root);
    let mut ledger: SeriesDateLedger = match fs::read(&ledger_path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => SeriesDateLedger {
'''
    new = '''pub(crate) fn apply_wal_rows(
    data_root: &str,
    coordinate: &str,
    rows: &[crate::candle_csv::Row],
    error: Option<&str>,
) -> Result<()> {
    let phase = Instant::now();
    let _writer = SERIES_WRITE_LOCK
        .lock()
        .map_err(|_| anyhow!("series ledger lock poisoned"))?;
    #[cfg(test)]
    m1_bench::record_phase("series_lock_wait", phase, 0, 0, 0);
    let root = Path::new(data_root);
    let path = root.join(coordinate);
    let phase = Instant::now();
    let Some(key) = series_key_from_path(root, &path) else {
        return Err(anyhow!("unrecognized WAL series {coordinate}"));
    };
    #[cfg(test)]
    m1_bench::record_phase("series_lookup", phase, 0, 0, 0);
    let ledger_path = series_ledger_path(root);
    let phase = Instant::now();
    let raw = fs::read(&ledger_path);
    #[cfg(test)]
    m1_bench::record_phase(
        "ledger_read",
        phase,
        raw.as_ref().map_or(0, |bytes| bytes.len() as u64),
        0,
        1,
    );
    let phase = Instant::now();
    let mut ledger: SeriesDateLedger = match raw {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => SeriesDateLedger {
'''
    text = _replace_once(text, old, new, "projection read")
    old = '''        Err(e) => return Err(e.into()),
    };
    if !ledger.series.iter().any(|s| s.store_ref == coordinate) {
'''
    new = '''        Err(e) => return Err(e.into()),
    };
    #[cfg(test)]
    m1_bench::record_phase("ledger_parse", phase, 0, 0, 0);
    let phase = Instant::now();
    if !ledger.series.iter().any(|s| s.store_ref == coordinate) {
'''
    text = _replace_once(text, old, new, "projection parse")
    old = '''    let series = ledger
        .series
        .iter_mut()
        .find(|s| s.store_ref == coordinate)
        .unwrap();
    if let Some(error) = error {
'''
    new = '''    let series = ledger
        .series
        .iter_mut()
        .find(|s| s.store_ref == coordinate)
        .unwrap();
    #[cfg(test)]
    m1_bench::record_phase("series_lookup_mut", phase, 0, 0, 0);
    let phase = Instant::now();
    if let Some(error) = error {
'''
    text = _replace_once(text, old, new, "projection mutate start")
    old = '''    series
        .dates
        .sort_by(|a, b| a.trading_date.cmp(&b.trading_date));
    ledger.series.sort_by(|a, b| a.store_ref.cmp(&b.store_ref));
    write_json_durable(&ledger_path, &ledger)
}
'''
    new = '''    #[cfg(test)]
    m1_bench::record_phase("dates_group_mutate", phase, 0, 0, 0);
    let phase = Instant::now();
    series
        .dates
        .sort_by(|a, b| a.trading_date.cmp(&b.trading_date));
    #[cfg(test)]
    m1_bench::record_phase("dates_sort", phase, 0, 0, 0);
    let phase = Instant::now();
    ledger.series.sort_by(|a, b| a.store_ref.cmp(&b.store_ref));
    #[cfg(test)]
    m1_bench::record_phase("series_sort", phase, 0, 0, 0);
    write_json_durable(&ledger_path, &ledger)
}
'''
    text = _replace_once(text, old, new, "projection sort")
    old = '''    let mut file = options.open(&temporary)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.write_all(b"\\n")?;
    file.sync_all()?;
    drop(file);
    if let Err(error) = fs::rename(&temporary, path) {
'''
    new = '''    let mut file = options.open(&temporary)?;
    let phase = Instant::now();
    #[cfg(test)]
    let (logical_write, write_calls) = {
        let mut counted = m1_bench::CountingWriter::new(&mut file);
        serde_json::to_writer_pretty(&mut counted, value)?;
        counted.write_all(b"\\n")?;
        (counted.bytes(), counted.calls())
    };
    #[cfg(not(test))]
    {
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\\n")?;
    }
    #[cfg(test)]
    m1_bench::record_phase("json_encode_and_write", phase, 0, logical_write, write_calls);
    let phase = Instant::now();
    file.sync_all()?;
    #[cfg(test)]
    m1_bench::record_phase("file_fsync", phase, 0, 0, 1);
    drop(file);
    let phase = Instant::now();
    if let Err(error) = fs::rename(&temporary, path) {
'''
    text = _replace_once(text, old, new, "durable writer")
    old = '''        return Err(error.into());
    }
    File::open(parent)?.sync_all()?;
    Ok(())
}
'''
    new = '''        return Err(error.into());
    }
    #[cfg(test)]
    m1_bench::record_phase("ledger_rename", phase, 0, 0, 1);
    let phase = Instant::now();
    File::open(parent)?.sync_all()?;
    #[cfg(test)]
    m1_bench::record_phase("dir_fsync", phase, 0, 0, 1);
    Ok(())
}
'''
    text = _replace_once(text, old, new, "durable rename")
    return text


def _instrument_allocator(text: str) -> str:
    text = _replace_once(
        text,
        "static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);\n",
        "static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);\n"
        "static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);\n"
        "static PEAK_LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);\n"
        "static LIVE_UNDERFLOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);\n",
        "allocator counters",
    )
    text = _replace_once(text, "        count_allocation(layout.size());\n        std::alloc::GlobalAlloc::alloc(&std::alloc::System, layout)\n",
                         "        let ptr = std::alloc::GlobalAlloc::alloc(&std::alloc::System, layout);\n        if !ptr.is_null() { count_allocation(layout.size()); add_live(layout.size()); }\n        ptr\n", "allocator alloc")
    text = _replace_once(text, "        count_allocation(layout.size());\n        std::alloc::GlobalAlloc::alloc_zeroed(&std::alloc::System, layout)\n",
                         "        let ptr = std::alloc::GlobalAlloc::alloc_zeroed(&std::alloc::System, layout);\n        if !ptr.is_null() { count_allocation(layout.size()); add_live(layout.size()); }\n        ptr\n", "allocator alloc_zeroed")
    text = _replace_once(text, "        count_allocation(size);\n        std::alloc::GlobalAlloc::realloc(&std::alloc::System, ptr, layout, size)\n",
                         "        let next = std::alloc::GlobalAlloc::realloc(&std::alloc::System, ptr, layout, size);\n        if !next.is_null() {\n            count_allocation(size);\n            if size >= layout.size() { add_live(size - layout.size()); } else { sub_live(layout.size() - size); }\n        }\n        next\n", "allocator realloc")
    text = _replace_once(text, "    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {\n        std::alloc::GlobalAlloc::dealloc(&std::alloc::System, ptr, layout)\n    }\n",
                         "    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {\n        sub_live(layout.size());\n        std::alloc::GlobalAlloc::dealloc(&std::alloc::System, ptr, layout)\n    }\n", "allocator dealloc")
    anchor = '''fn count_allocation(size: usize) {
    if COUNTING.load(Ordering::Relaxed) {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED_BYTES.fetch_add(size, Ordering::Relaxed);
    }
}
'''
    replacement = anchor + '''fn add_live(size: usize) {
    let live = LIVE_BYTES.fetch_add(size, Ordering::Relaxed).saturating_add(size);
    let mut peak = PEAK_LIVE_BYTES.load(Ordering::Relaxed);
    while live > peak {
        match PEAK_LIVE_BYTES.compare_exchange_weak(peak, live, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => peak = actual,
        }
    }
}
fn sub_live(size: usize) {
    let mut current = LIVE_BYTES.load(Ordering::Relaxed);
    loop {
        if current < size {
            LIVE_UNDERFLOW.store(true, Ordering::Relaxed);
            return;
        }
        match LIVE_BYTES.compare_exchange_weak(current, current - size, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return,
            Err(actual) => current = actual,
        }
    }
}
pub(crate) fn m1_allocator_snapshot() -> (usize, usize, bool) {
    (LIVE_BYTES.load(Ordering::Relaxed), PEAK_LIVE_BYTES.load(Ordering::Relaxed),
     LIVE_UNDERFLOW.load(Ordering::Relaxed))
}
'''
    return _replace_once(text, anchor, replacement, "allocator helpers")


def apply_archive_patch(source: Path, revision: str, output: Path) -> dict[str, object]:
    if revision not in REVISIONS:
        raise SafetyError("revision is outside the fixed M1 comparison set")
    before: dict[str, str] = {}
    after: dict[str, str] = {}
    diffs: list[str] = []
    for relative in (DATA, ALLOC, CYCLE, WATCHBOT):
        path = source / relative
        if not path.is_file() or path.is_symlink():
            raise SafetyError(f"verified archive source missing: {relative}")
        actual = sha256_file(path)
        expected = _git_blob_sha(revision, relative)
        if actual != expected:
            raise SafetyError(f"archive source digest mismatch: {relative}")
        before[relative.as_posix()] = actual
        old = path.read_text()
        if relative == DATA:
            new = _instrument_data(old)
        elif relative == ALLOC:
            new = _instrument_allocator(old)
        elif relative == CYCLE:
            new = _replace_once(old, "#[cfg(test)]\nmod metrics_fixture;\n",
                                "#[cfg(test)]\npub(crate) mod metrics_fixture;\n", "allocator visibility")
        else:
            new = _replace_once(old, "mod cycle;\n", "pub(crate) mod cycle;\n", "cycle visibility")
        path.write_text(new)
        after[relative.as_posix()] = sha256_file(path)
        diffs.extend(difflib.unified_diff(old.splitlines(True), new.splitlines(True),
                                          fromfile=f"a/{relative}", tofile=f"b/{relative}"))
    helper_source = Path(__file__).with_name("m1_bench.rs")
    helper_target = source / HELPER
    if helper_target.exists():
        raise SafetyError("archive helper target already exists")
    shutil.copyfile(helper_source, helper_target)
    after[HELPER.as_posix()] = sha256_file(helper_target)
    patch_path = output / "archive.patch"
    patch_path.write_text("".join(diffs))
    manifest = {
        "revision": revision,
        "before": before,
        "after": after,
        "patch_sha256": sha256_file(patch_path),
        "helper_source_sha256": sha256_file(helper_source),
        "patch_driver_sha256": sha256_file(Path(__file__)),
        "purpose": "archive-only phase/allocation seam; production worktree unchanged",
    }
    write_json_new(output / "patch-manifest.json", manifest)
    return manifest
