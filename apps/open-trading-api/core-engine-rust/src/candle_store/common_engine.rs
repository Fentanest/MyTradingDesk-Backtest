//! L7-L L3a: ledger-write engine shared by the KR (`candle_store`) and US
//! (`us_candle_store`) adapters.
//!
//! The adapters keep market authority (paths, identity, providers) and keep the
//! `runtime_write` / `validate_or_quarantine` admission calls in their own files
//! so the M2 boundary scanner still sees them. This module only owns the part
//! that was byte-for-byte duplicated: row attribution, the CSV-lock + WAL merge
//! loop with the pre-commit `GenerationBusy` backoff, and small shared helpers.

use std::path::Path;

use anyhow::Result;

use crate::candle::Candle;

/// Day-and-above periods snap their timestamp to the UTC-midnight form before
/// provenance attribution; minute periods keep their timestamp.
pub(crate) fn attribute_normalized_rows(
    data_root: &str,
    path: &Path,
    new: &[Candle],
    period: &str,
) -> Result<Vec<crate::candle_csv::Row>> {
    let coordinate = crate::candle_wal::coordinate(data_root, path)?;
    let normalized: Vec<_> = new
        .iter()
        .copied()
        .map(|mut c| {
            if super::minute_ncnt(period).is_none() {
                c.ts = super::normalize_daily_ts(c.ts);
            }
            c
        })
        .collect();
    crate::candle_provenance::attribute(data_root, &coordinate, &normalized, period)
}

/// Pre-commit `GenerationBusy` retry loop. The caller admits the first `permit`
/// (so the scanner sees it); on a retryable busy error the lock guard and permit
/// are dropped before backing off and re-admitting.
///
/// * `lock_wait` - called before each lock wait; its return value is dropped as
///   soon as the lock is held (metrics timer hook).
/// * `pre_check` - adapter check run under the lock before each merge attempt
///   (async so its CSV reads run off the runtime thread); an error aborts
///   before any WAL mutation.
/// * `merge` - the adapter's WAL merge call (kept in the admitted owner file so the
///   M2 raw-access scanner keeps its exact owners).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn merge_runtime_with_precommit_retry<G, Fut>(
    data_root: &str,
    path: &Path,
    mut permit: crate::series_ledger_store::RuntimeWritePermit,
    new: &[Candle],
    period: &str,
    lock_wait: impl Fn() -> G,
    mut pre_check: impl FnMut() -> Fut,
    mut merge: impl FnMut(
        &crate::series_ledger_store::RuntimeWritePermit,
        Vec<crate::candle_csv::Row>,
    ) -> Result<usize>,
) -> Result<usize>
where
    Fut: std::future::Future<Output = Result<()>>,
{
    let lock = crate::backfill_util::file_lock(path);
    let mut attributed_rows: Option<Vec<crate::candle_csv::Row>> = None;
    let mut retry_idx = 0usize;
    loop {
        let wait = lock_wait();
        let guard = lock.lock().await;
        drop(wait);
        pre_check().await?;
        let rows = match &attributed_rows {
            Some(rows) => rows.clone(),
            None => {
                let rows = attribute_normalized_rows(data_root, path, new, period)?;
                attributed_rows = Some(rows.clone());
                rows
            }
        };
        match merge(&permit, rows) {
            Ok(count) => return Ok(count),
            Err(error)
                if crate::candle_wal::is_pre_commit_generation_busy(&error)
                    && retry_idx < crate::candle_wal::PRE_COMMIT_BUSY_BACKOFF_MS.len() =>
            {
                let delay_ms = crate::candle_wal::PRE_COMMIT_BUSY_BACKOFF_MS[retry_idx];
                retry_idx += 1;
                drop(guard);
                drop(permit);
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                permit =
                    crate::series_ledger_store::runtime_write_after_contention(data_root).await?;
            }
            Err(error) => return Err(error),
        }
    }
}

pub(crate) fn is_generation_busy_error(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<crate::series_ledger_store::StoreError>()
            .is_some_and(|e| e.kind == crate::series_ledger_store::ErrorKind::GenerationBusy)
    })
}

/// Assigns a fresh WAL intent transaction id for a new collection attempt so a
/// retry never reuses an earlier failed attempt's intent id.
pub(crate) fn issue_commit_intent(slot: &mut Option<String>) -> String {
    let id = crate::candle_wal::tx_id();
    *slot = Some(id.clone());
    id
}

pub(crate) fn is_collection_intent_committed(
    root: &str,
    path: &Path,
    intent: &str,
) -> Result<bool> {
    crate::candle_wal::collection_committed(root, path, intent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series_ledger_store::{ErrorKind, StoreError};

    #[test]
    fn generation_busy_only_matches_that_kind() {
        let busy: anyhow::Error = StoreError::new(ErrorKind::GenerationBusy, "busy").into();
        assert!(is_generation_busy_error(&busy));
        let other: anyhow::Error = StoreError::new(ErrorKind::InvalidFormat, "x").into();
        assert!(!is_generation_busy_error(&other));
        assert!(!is_generation_busy_error(&anyhow::anyhow!("plain")));
    }

    #[test]
    fn commit_intent_issues_fresh_id_per_attempt() {
        let mut slot = None;
        let first = issue_commit_intent(&mut slot);
        assert!(!first.is_empty());
        assert_eq!(slot.as_deref(), Some(first.as_str()));
        let second = issue_commit_intent(&mut slot);
        assert!(!second.is_empty());
        assert_ne!(second, first);
        assert_eq!(slot.as_deref(), Some(second.as_str()));
    }

    const DAY: i64 = 1788220800; // 2026-09-01T00:00:00Z

    fn candle(ts: i64, close: f64) -> Candle {
        Candle::new(ts, close, close + 1.0, close - 1.0, close, 100.0)
    }

    fn fixture() -> (impl Drop, std::sync::Arc<crate::series_ledger_store::StoreHandle>, String) {
        let (f, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let anchor = Path::new(&root).join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, format!("{DAY},10,11,9,10,1\n")).unwrap();
        (f, owner, root)
    }

    #[test]
    fn daily_ts_is_normalized_and_minute_ts_is_kept() {
        let (_f, _o, root) = fixture();
        let path = Path::new(&root).join("candle-store/us/D/AAPL.csv");
        let kst_midnight = DAY - 9 * 3600;
        let daily =
            attribute_normalized_rows(&root, &path, &[candle(kst_midnight, 5.0)], "D").unwrap();
        assert_eq!(daily[0].candle.ts, DAY);
        let minute_path = Path::new(&root).join("candle-store/us/1m/AAPL.csv");
        let minute =
            attribute_normalized_rows(&root, &minute_path, &[candle(DAY + 60, 5.0)], "1m").unwrap();
        assert_eq!(minute[0].candle.ts, DAY + 60);
    }

    fn must_not_merge(
        _: &crate::series_ledger_store::RuntimeWritePermit,
        _: Vec<crate::candle_csv::Row>,
    ) -> Result<usize> {
        panic!("adapter pre-check rejection must precede any WAL merge")
    }

    #[tokio::test]
    async fn precheck_reject_never_reaches_merge() {
        let (_f, _o, root) = fixture();
        let path = Path::new(&root).join("candle-store/us/D/AAPL.csv");
        let permit = crate::series_ledger_store::runtime_write_after_contention(&root)
            .await
            .unwrap();
        let err = merge_runtime_with_precommit_retry(
            &root,
            &path,
            permit,
            &[candle(DAY, 1.0)],
            "D",
            || (),
            || async { anyhow::bail!("adapter reject") },
            must_not_merge,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("adapter reject"));
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn non_busy_merge_error_is_returned_without_retry() {
        let (_f, _o, root) = fixture();
        let path = Path::new(&root).join("candle-store/us/D/AAPL.csv");
        let permit = crate::series_ledger_store::runtime_write_after_contention(&root)
            .await
            .unwrap();
        let mut calls = 0;
        let err = merge_runtime_with_precommit_retry(
            &root,
            &path,
            permit,
            &[candle(DAY, 1.0)],
            "D",
            || (),
            || async { Ok(()) },
            |_, rows| {
                calls += 1;
                assert_eq!(rows.len(), 1);
                anyhow::bail!("plain failure")
            },
        )
        .await
        .unwrap_err();
        assert_eq!(calls, 1);
        assert!(err.to_string().contains("plain failure"));
    }

    #[tokio::test]
    async fn adapters_commit_dedup_through_engine() {
        let (_f, _o, root) = fixture();
        let path = Path::new(&root).join("candle-store/us/D/AAPL.csv");
        crate::us_candle_store::merge_write(&root, "D", "AAPL", &[candle(DAY, 100.0)])
            .await
            .unwrap();
        crate::us_candle_store::merge_write(&root, "D", "AAPL", &[candle(DAY, 200.0)])
            .await
            .unwrap();
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].candle.close, 200.0);
    }
}
