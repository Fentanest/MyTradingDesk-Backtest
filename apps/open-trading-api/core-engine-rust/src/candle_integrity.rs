//! Candle ingestion integrity boundary shared by every OHLCV writer (Track E-DQ).
//!
//! A batch is accepted only when every row has finite positive prices,
//! non-negative finite volume, and (only for positive volume)
//! `low <= min(open, close) <= max(open, close) <= high`,
//! preserving zero-volume provider prices without correction,
//! and strictly increasing source timestamps. Rejection is typed and the whole
//! batch is recorded under `_quarantine/rejected-writes` before the caller can
//! touch the canonical CSV. Partial-row salvage inside a writer was rejected:
//! it would make a successful checkpoint claim a range that was never complete.
//! A provider-declared non-market placeholder is a different typed disposition:
//! Toss bond-yield rows whose four price fields are all non-positive, and KIS
//! bond rows whose OHLC-open/high/low plus volume prove no trade while `bond_prpr`
//! merely carries the last price, are skipped. Their untouched source objects
//! are first recorded under `_quarantine/skipped-provider-rows`. Treating
//! malformed or partly-positive active rows as placeholders was rejected; they
//! still reach the normal batch gate.
//! V1a classified all 17 rows as source contamination and therefore leaves
//! [`violations`] globally strict in production. The test-only
//! `violations_with_index_us_evidence` contract proves the narrow boundary that
//! would be required before admitting any future independently reproduced (c)
//! row; wiring a tolerance with an empty evidence set was rejected as dead
//! production policy. Open departures and the measured over-cap rows remain rejected. New
//! provider-page rejections preserve the untouched raw JSON beside parsed rows,
//! and exact KIS replacements are recorded in a separate provenance lane.
//! N1 reclassifies these lanes explicitly: rejected active rows are
//! `confirmed_invalid`, proved non-market placeholders are `expected_empty`, and
//! independently replaced rows are `repaired`. A catch-all `suspect` write was
//! rejected because it cannot justify either ingestion or permanent omission.

#[cfg(test)]
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use serde_json::Value;
use thiserror::Error;

use crate::candle::Candle;

static QUARANTINE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ViolationKind {
    NonpositiveTimestamp,
    TimestampNotStrictlyIncreasing,
    NonfinitePrice,
    NonpositivePrice,
    NonfiniteVolume,
    NegativeVolume,
    OhlcOutsideRange,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CandleViolation {
    pub index: usize,
    pub kind: ViolationKind,
    pub previous_ts: Option<i64>,
    pub row: Candle,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderSkipKind {
    // P1: NonMarketZeroPadding was produced only by the removed Toss bond-yield
    // parser; quarantine records already on disk are JSON and stay readable.
    KisBondNoTradeSnapshot,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ProviderRowSkip {
    pub index: usize,
    pub kind: ProviderSkipKind,
    pub raw: Value,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderRepairKind {
    IndependentProviderReplacement,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ProviderRowRepair {
    pub index: usize,
    pub kind: ProviderRepairKind,
    pub evidence_id: String,
    pub raw: Value,
    pub replacement: Candle,
}

#[derive(Debug, Error)]
pub enum IntegrityError {
    #[error("candle integrity rejected {target}: {violations:?}; quarantine={quarantine}")]
    Rejected {
        target: String,
        violations: Vec<ViolationKind>,
        quarantine: String,
    },
    #[error("candle quarantine write failed for {target}: {source}")]
    QuarantineWrite {
        target: String,
        #[source]
        source: anyhow::Error,
    },
}

#[derive(Serialize)]
struct QuarantineRecord<'a> {
    schema_version: u32,
    reason: &'static str,
    classification: &'static str,
    target: &'a str,
    source: &'a str,
    recorded_at: String,
    violations: &'a [CandleViolation],
    rows: &'a [Candle],
    #[serde(skip_serializing_if = "Option::is_none")]
    raw_rows: Option<&'a [Value]>,
}

#[derive(Serialize)]
struct ProviderIntegrityRecord<'a, P: Serialize> {
    schema_version: u32,
    reason: &'static str,
    classification: &'static str,
    target: &'a str,
    source: &'a str,
    request_id: &'a str,
    recorded_at: String,
    #[serde(flatten)]
    payload: P,
}

#[derive(Serialize)]
struct SkippedRowsPayload<'a> {
    skipped_rows: &'a [ProviderRowSkip],
}

#[derive(Serialize)]
struct RepairsPayload<'a> {
    repairs: &'a [ProviderRowRepair],
}

struct IntegrityRecordSpec {
    lane: &'static str,
    reason: &'static str,
    classification: &'static str,
}

pub fn violations(rows: &[Candle]) -> Vec<CandleViolation> {
    violations_iter(rows.iter().copied())
}
fn violations_iter(rows: impl Iterator<Item=Candle>) -> Vec<CandleViolation> {
    let mut out = Vec::new();
    let mut previous_ts = None;
    for (index, row) in rows.enumerate() {
        let kind = if row.ts <= 0 {
            Some(ViolationKind::NonpositiveTimestamp)
        } else if previous_ts.is_some_and(|previous| row.ts <= previous) {
            Some(ViolationKind::TimestampNotStrictlyIncreasing)
        } else if ![row.open, row.high, row.low, row.close]
            .into_iter()
            .all(f64::is_finite)
        {
            Some(ViolationKind::NonfinitePrice)
        } else if row.open <= 0.0 || row.high <= 0.0 || row.low <= 0.0 || row.close <= 0.0 {
            Some(ViolationKind::NonpositivePrice)
        } else if !row.volume.is_finite() {
            Some(ViolationKind::NonfiniteVolume)
        } else if row.volume < 0.0 {
            Some(ViolationKind::NegativeVolume)
        } else if row.volume > 0.0
            && (row.low > row.open.min(row.close) || row.open.max(row.close) > row.high)
        {
            Some(ViolationKind::OhlcOutsideRange)
        } else {
            None
        };
        if let Some(kind) = kind {
            out.push(CandleViolation {
                index,
                kind,
                previous_ts,
                row,
            });
        }
        previous_ts = Some(row.ts);
    }
    out
}

/// Narrow (c) disposition gate. The generic validator remains strict; only an
/// exact independently evidenced timestamp may tolerate a small close-only
/// departure in the approved t3518 daily/weekly/monthly context.
#[cfg(test)]
fn violations_with_index_us_evidence(
    rows: &[Candle],
    asset: &str,
    source: &str,
    kind: &str,
    timeframe: &str,
    independently_evidenced_timestamps: &BTreeSet<i64>,
) -> Vec<CandleViolation> {
    let exact_context = asset == "index_us"
        && source == "ls:t3518"
        && kind == "S"
        && matches!(timeframe, "D" | "W" | "M");
    violations(rows)
        .into_iter()
        .filter(|violation| {
            if !exact_context
                || violation.kind != ViolationKind::OhlcOutsideRange
                || !independently_evidenced_timestamps.contains(&violation.row.ts)
            {
                return true;
            }
            let row = violation.row;
            let open_valid = row.low <= row.open && row.open <= row.high;
            let close_departure = (row.low - row.close).max(row.close - row.high).max(0.0);
            let epsilon = 0.05_f64.max(row.close.abs() * 0.0005);
            !(open_valid && close_departure <= epsilon)
        })
        .collect()
}

/// Validate one complete source batch and atomically quarantine it on any error.
/// The canonical target is never opened here, so a returned error proves no
/// partial ingestion occurred.
/// Staged CSV was compared row-for-row with this input by the authority reader.
/// Valid input needs no candle copy; rejection retains the existing whole-batch
/// quarantine contract and typed error.
pub(crate) fn validate_rows_or_quarantine(root: &str, target: &str, rows: &[crate::candle_csv::Row]) -> anyhow::Result<()> {
    let _measurement = crate::boot_recovery_metrics::Validation::start();
    if violations_iter(rows.iter().map(|r| r.candle)).is_empty() { return Ok(()); }
    Ok(validate_or_quarantine(root, target, "csv_v2", &rows.iter().map(|r| r.candle).collect::<Vec<_>>())?)
}

pub fn validate_or_quarantine(
    data_root: &str,
    target: &str,
    source: &str,
    rows: &[Candle],
) -> Result<(), IntegrityError> {
    validate_or_quarantine_with_raw(data_root, target, source, rows, None)
}

/// Provider-page variant that preserves the source objects which produced the
/// parsed batch. The raw objects are evidence only and never become candles.
pub fn validate_or_quarantine_with_raw(
    data_root: &str,
    target: &str,
    source: &str,
    rows: &[Candle],
    raw_rows: Option<&[Value]>,
) -> Result<(), IntegrityError> {
    let found = violations(rows);
    if found.is_empty() {
        return Ok(());
    }
    let path = quarantine_path(data_root, target);
    let record = QuarantineRecord {
        schema_version: 2,
        reason: "candle_integrity_rejected_batch",
        classification: "confirmed_invalid",
        target,
        source,
        recorded_at: chrono::Utc::now().to_rfc3339(),
        violations: &found,
        rows,
        raw_rows,
    };
    let body =
        serde_json::to_string_pretty(&record).map_err(|error| IntegrityError::QuarantineWrite {
            target: target.to_string(),
            source: anyhow::Error::new(error),
        })?;
    crate::backfill_util::write_atomic(&path, &(body + "\n")).map_err(|error| {
        IntegrityError::QuarantineWrite {
            target: target.to_string(),
            source: error,
        }
    })?;
    Err(IntegrityError::Rejected {
        target: target.to_string(),
        violations: found.iter().map(|item| item.kind).collect(),
        quarantine: path.display().to_string(),
    })
}

/// Persist one integrity record to its quarantine lane.
fn write_integrity_record<T: Serialize>(
    data_root: &str,
    target: &str,
    lane: &str,
    record: &T,
) -> Result<PathBuf, IntegrityError> {
    let path = quarantine_path_in_lane(data_root, target, lane);
    let body = serde_json::to_string_pretty(record)
        .map_err(|error| IntegrityError::QuarantineWrite {
            target: target.to_string(),
            source: anyhow::Error::new(error),
        })?;
    crate::backfill_util::write_atomic(&path, &(body + "\n")).map_err(|error| {
        IntegrityError::QuarantineWrite {
            target: target.to_string(),
            source: error,
        }
    })?;
    Ok(path)
}

fn write_non_empty_integrity_record<P: Serialize>(
    data_root: &str,
    target: &str,
    source: &str,
    request_id: &str,
    spec: IntegrityRecordSpec,
    is_empty: bool,
    payload: P,
) -> Result<Option<PathBuf>, IntegrityError> {
    if is_empty {
        return Ok(None);
    }
    let record = ProviderIntegrityRecord {
        schema_version: 2,
        reason: spec.reason,
        classification: spec.classification,
        target,
        source,
        request_id,
        recorded_at: chrono::Utc::now().to_rfc3339(),
        payload,
    };
    write_integrity_record(data_root, target, spec.lane, &record).map(Some)
}

const REPAIR_RECORD_SPEC: IntegrityRecordSpec = IntegrityRecordSpec {
    lane: "provider-repairs",
    reason: "independent_provider_row_replacement",
    classification: "repaired",
};

const SKIP_RECORD_SPEC: IntegrityRecordSpec = IntegrityRecordSpec {
    lane: "skipped-provider-rows",
    reason: "provider_non_market_rows_skipped",
    classification: "expected_empty",
};

/// Record exact source-row replacements before the canonical writer runs.
pub fn record_provider_repairs(
    data_root: &str, target: &str, source: &str, request_id: &str, repairs: &[ProviderRowRepair],
) -> Result<Option<PathBuf>, IntegrityError> {
    write_non_empty_integrity_record(data_root, target, source, request_id, REPAIR_RECORD_SPEC, repairs.is_empty(), RepairsPayload { repairs })
}

/// Persist every explicitly skippable provider placeholder before ingestion
/// continues. A recording failure is fatal so a skip can never be silent.
pub fn quarantine_provider_skips(
    data_root: &str, target: &str, source: &str, request_id: &str, skipped_rows: &[ProviderRowSkip],
) -> Result<Option<PathBuf>, IntegrityError> {
    write_non_empty_integrity_record(data_root, target, source, request_id, SKIP_RECORD_SPEC, skipped_rows.is_empty(), SkippedRowsPayload { skipped_rows })
}

fn quarantine_path(data_root: &str, target: &str) -> PathBuf {
    quarantine_path_in_lane(data_root, target, "rejected-writes")
}

fn quarantine_path_in_lane(data_root: &str, target: &str, lane: &str) -> PathBuf {
    let safe_target = target
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') {
                byte as char
            } else {
                '-'
            }
        })
        .collect::<String>();
    let now = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let sequence = QUARANTINE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    Path::new(data_root)
        .join("candle-store/_quarantine")
        .join(lane)
        .join(format!("{now}-{sequence}-{safe_target}.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(ts: i64) -> Candle {
        Candle::new(ts, 10.0, 12.0, 9.0, 11.0, 3.0)
    }

    #[tokio::test]
    async fn zerovol_0000y0_is_stored_unchanged() {
        let fixture_dir = crate::test_temp::TestTempDir::new("zerovol-accept");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let ts = chrono::NaiveDate::from_ymd_opt(2026, 10, 16)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let row = Candle::new(ts, 102235.0, 102235.0, 102235.0, 102250.0, 0.0);
        assert!(violations(&[row]).is_empty());
        assert_eq!(
            crate::candle_store::merge_write(&root, "krx", "D", "0000Y0", &[row])
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            crate::candle_store::read_candles(&root, "krx", "D", "0000Y0"),
            vec![row]
        );
        assert!(!dir.join("candle-store/_quarantine/rejected-writes").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn zerovol_positive_volume_range_violation_is_rejected() {
        let fixture_dir = crate::test_temp::TestTempDir::new("zerovol-reject");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let ts = chrono::NaiveDate::from_ymd_opt(2026, 10, 16)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let row = Candle::new(ts, 102235.0, 102235.0, 102235.0, 102250.0, 1.0);
        assert_eq!(violations(&[row])[0].kind, ViolationKind::OhlcOutsideRange);
        let error = crate::candle_store::merge_write(&root, "krx", "D", "0000Y0", &[row])
            .await
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<IntegrityError>(),
            Some(IntegrityError::Rejected { .. })
        ));
        assert!(!dir.join("candle-store/krx/D/0000Y0.csv").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn contract_detects_each_required_violation() {
        let rows = [
            valid(2),
            valid(1),
            Candle::new(3, -1.0, 2.0, 1.0, 1.0, 0.0),
            Candle::new(4, 1.0, 1.0, 1.0, 1.0, -1.0),
            Candle::new(5, 3.0, 2.0, 1.0, 1.5, 1.0),
        ];
        assert_eq!(
            violations(&rows)
                .into_iter()
                .map(|item| item.kind)
                .collect::<Vec<_>>(),
            [
                ViolationKind::TimestampNotStrictlyIncreasing,
                ViolationKind::NonpositivePrice,
                ViolationKind::NegativeVolume,
                ViolationKind::OhlcOutsideRange,
            ]
        );
    }

    #[test]
    fn rejected_batch_is_quarantined_with_reason_and_target() {
        let root_dir = crate::test_temp::TestTempDir::new("candle-integrity");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let result = validate_or_quarantine(
            &root.to_string_lossy(),
            "equity/krx/D/005930",
            "fixture",
            &[Candle::new(1, 10.0, 9.0, 8.0, 9.0, 1.0)],
        );
        let IntegrityError::Rejected { quarantine, .. } = result.unwrap_err() else {
            panic!("expected typed rejection");
        };
        let text = std::fs::read_to_string(quarantine).unwrap();
        assert!(text.contains("candle_integrity_rejected_batch"));
        assert!(text.contains("\"classification\": \"confirmed_invalid\""));
        assert!(text.contains("equity/krx/D/005930"));
        assert!(text.contains("ohlc_outside_range"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn provider_placeholder_skip_is_typed_and_preserves_raw_row() {
        let root_dir = crate::test_temp::TestTempDir::new("candle-provider-skip");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let raw = serde_json::json!({
            "stck_bsop_date": "20260902",
            "bond_oprc": "0.00",
            "bond_hgpr": "0.00",
            "bond_lwpr": "0.00",
            "bond_prpr": "10076.00",
            "acml_vol": "0"
        });
        let path = quarantine_provider_skips(
            &root.to_string_lossy(),
            "bond_security/krx/D/KR2033022D33",
            "kis:bond-fixture",
            "request-1",
            &[ProviderRowSkip {
                index: 2,
                kind: ProviderSkipKind::KisBondNoTradeSnapshot,
                raw: raw.clone(),
            }],
        )
        .unwrap()
        .unwrap();
        let record: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(record["reason"], "provider_non_market_rows_skipped");
        assert_eq!(record["classification"], "expected_empty");
        assert_eq!(record["request_id"], "request-1");
        assert_eq!(record["skipped_rows"][0]["kind"], "kis_bond_no_trade_snapshot");
        assert_eq!(record["skipped_rows"][0]["raw"], raw);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn index_us_close_epsilon_requires_exact_context_and_evidence() {
        let ts = 1_700_000_000;
        let close = 1_000.0;
        let epsilon = close * 0.0005;
        let boundary = Candle::new(ts, 1_001.0, 1_002.0, close + epsilon, close, 1.0);
        let exceeded = Candle::new(ts, 1_001.0, 1_002.0, close + epsilon + 0.01, close, 1.0);
        let open_invalid = Candle::new(ts, 1_003.0, 1_002.0, close, 1_001.0, 1.0);
        let evidence = BTreeSet::from([ts]);

        assert!(violations_with_index_us_evidence(
            &[boundary],
            "index_us",
            "ls:t3518",
            "S",
            "D",
            &evidence,
        )
        .is_empty());
        assert_eq!(
            violations_with_index_us_evidence(
                &[exceeded],
                "index_us",
                "ls:t3518",
                "S",
                "D",
                &evidence,
            )[0]
            .kind,
            ViolationKind::OhlcOutsideRange
        );
        assert!(!violations_with_index_us_evidence(
            &[open_invalid],
            "index_us",
            "ls:t3518",
            "S",
            "D",
            &evidence,
        )
        .is_empty());
        for (asset, source, kind, timeframe) in [
            ("equity_us", "ls:t3518", "S", "D"),
            ("index_us", "ls:g3204", "S", "D"),
            ("index_us", "ls:t3518", "F", "D"),
            ("index_us", "ls:t3518", "S", "15m"),
        ] {
            assert!(!violations_with_index_us_evidence(
                &[boundary],
                asset,
                source,
                kind,
                timeframe,
                &evidence,
            )
            .is_empty());
        }
        assert!(!violations_with_index_us_evidence(
            &[boundary],
            "index_us",
            "ls:t3518",
            "S",
            "D",
            &BTreeSet::new(),
        )
        .is_empty());
    }

    #[test]
    fn provider_repair_provenance_preserves_raw_and_replacement() {
        let root_dir = crate::test_temp::TestTempDir::new("candle-provider-repair");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let raw = serde_json::json!({"date":"20080929","low":"11.0642","price":"11.0639"});
        let replacement = Candle::new(1_222_646_400, 1209.07, 1209.07, 1106.39, 1106.39, 1.0);
        let path = record_provider_repairs(
            &root.to_string_lossy(),
            "index_us/us/D/SPI@SPX",
            "ls:t3518",
            "request-1",
            &[ProviderRowRepair {
                index: 0,
                kind: ProviderRepairKind::IndependentProviderReplacement,
                evidence_id: "v1a-SPI@SPX-D-20080929".into(),
                raw: raw.clone(),
                replacement,
            }],
        )
        .unwrap()
        .unwrap();
        let record: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(record["classification"], "repaired");
        assert_eq!(record["repairs"][0]["raw"], raw);
        assert_eq!(record["repairs"][0]["replacement"]["close"], 1106.39);
        let _ = std::fs::remove_dir_all(root);
    }
}
