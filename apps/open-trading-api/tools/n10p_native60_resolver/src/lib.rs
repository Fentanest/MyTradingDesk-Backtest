//! N10 착수 게이트용 provider-native 60분봉 resolver.
//!
//! 이 준비 모듈은 production dispatch에 연결하지 않는다. 보존된 LS t8452
//! 실물의 revision 1 mapping만 검증하며 다른 날짜나 축을 일반화하지 않는다.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};
use thiserror::Error;

pub const MAPPING_REVISION: &str = "n10p-ls-t8452-krx-native60-r1";
pub const FIXTURE_SHA256: &str = "7797d6f464b808280f08e2186d9b1caed75b13eefba78746846e91d25cb59055";
pub const CALENDAR_PROOF_ID: &str = "n10p-synthetic-krx-20260904-boundary-r1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotDispatch {
    Grid(u16),
    ProviderNative(u16),
    OfficialPeriod(String),
}

pub fn dispatch(interval: &str) -> Result<SlotDispatch, Native60Error> {
    Ok(match interval {
        "1m" => SlotDispatch::Grid(1),
        "3m" => SlotDispatch::Grid(3),
        "5m" => SlotDispatch::Grid(5),
        "15m" => SlotDispatch::Grid(15),
        "30m" => SlotDispatch::Grid(30),
        "60m" => SlotDispatch::ProviderNative(60),
        "D" | "W" | "M" | "Y" => SlotDispatch::OfficialPeriod(interval.into()),
        _ => return Err(Native60Error::UnsupportedInterval),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeKey<'a> {
    pub provider: &'a str,
    pub tr: &'a str,
    pub axis: &'a str,
    pub symbol: &'a str,
    pub interval: &'a str,
    pub trading_date: &'a str,
    pub price_convention: &'a str,
    pub label_convention: &'a str,
    pub calendar_proof: &'a str,
    pub mapping_revision: &'a str,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct NativeBucket {
    pub bucket_start_epoch_ms: i64,
    pub provider_label: String,
    pub coverage: Vec<Coverage>,
    pub settled_at_epoch_ms: i64,
    pub finality: &'static str,
    pub provenance: &'static str,
    pub calendar_proof_id: &'static str,
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
    pub volume: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Coverage {
    Interval {
        start_epoch_ms: i64,
        end_epoch_ms: i64,
    },
    AuctionPoint {
        at_epoch_ms: i64,
    },
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Native60Error {
    #[error("native_mapping_unverified")]
    NativeMappingUnverified,
    #[error("native_fixture_digest_mismatch")]
    FixtureDigestMismatch,
    #[error("native_row_missing:{0}")]
    Missing(String),
    #[error("native_row_duplicate:{0}")]
    Duplicate(String),
    #[error("native_row_unmatched:{0}")]
    Unmatched(String),
    #[error("unsupported_interval")]
    UnsupportedInterval,
    #[error("fixture_io_or_shape")]
    Fixture,
}

#[derive(Deserialize)]
struct Root {
    payload: Payload,
}
#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "t8452OutBlock1")]
    rows: Vec<Row>,
}
#[derive(Clone, Deserialize)]
struct Row {
    date: String,
    time: String,
    open: i64,
    high: i64,
    low: i64,
    close: i64,
    jdiff_vol: i64,
}

pub fn resolve_fixture(
    path: &Path,
    key: &NativeKey<'_>,
    as_of_epoch_ms: i64,
) -> Result<Vec<NativeBucket>, Native60Error> {
    if key.provider != "LS"
        || key.tr != "t8452"
        || key.axis != "KRX"
        || key.symbol != "005930"
        || key.interval != "60m"
        || key.trading_date != "20260904"
        || key.price_convention != "raw_provider_ohlcv"
        || key.label_convention != "interval_end"
        || key.calendar_proof != CALENDAR_PROOF_ID
        || key.mapping_revision != MAPPING_REVISION
    {
        return Err(Native60Error::NativeMappingUnverified);
    }
    let bytes = fs::read(path).map_err(|_| Native60Error::Fixture)?;
    if format!("{:x}", Sha256::digest(&bytes)) != FIXTURE_SHA256 {
        return Err(Native60Error::FixtureDigestMismatch);
    }
    let root: Root = serde_json::from_slice(&bytes).map_err(|_| Native60Error::Fixture)?;
    resolve_rows(root.payload.rows, as_of_epoch_ms)
}

fn resolve_rows(rows: Vec<Row>, as_of_epoch_ms: i64) -> Result<Vec<NativeBucket>, Native60Error> {
    let specs = [
        (
            "100000",
            1788480000000,
            1788480000000,
            1788483600000,
            1788483600000,
        ),
        (
            "110000",
            1788483600000,
            1788483600000,
            1788487200000,
            1788487200000,
        ),
        (
            "120000",
            1788487200000,
            1788487200000,
            1788490800000,
            1788490800000,
        ),
        (
            "130000",
            1788490800000,
            1788490800000,
            1788494400000,
            1788494400000,
        ),
        (
            "140000",
            1788494400000,
            1788494400000,
            1788498000000,
            1788498000000,
        ),
        (
            "150000",
            1788498000000,
            1788498000000,
            1788501600000,
            1788501600000,
        ),
        (
            "153000",
            1788501600000,
            1788501600000,
            1788502800000,
            1788503400000,
        ),
    ];
    let mut by_label = BTreeMap::new();
    for row in rows {
        if row.date != "20260904" {
            return Err(Native60Error::Unmatched(format!(
                "{}:{}",
                row.date, row.time
            )));
        }
        let label = row.time.clone();
        if !specs.iter().any(|s| s.0 == label) {
            return Err(Native60Error::Unmatched(label));
        }
        if by_label.insert(label.clone(), row).is_some() {
            return Err(Native60Error::Duplicate(label));
        }
    }
    specs
        .iter()
        .map(|(label, start, cov_start, cov_end, settled)| {
            let r = by_label
                .remove(*label)
                .ok_or_else(|| Native60Error::Missing((*label).into()))?;
            let mut coverage = vec![Coverage::Interval {
                start_epoch_ms: *cov_start,
                end_epoch_ms: *cov_end,
            }];
            if *label == "153000" {
                coverage.push(Coverage::AuctionPoint {
                    at_epoch_ms: 1788503400000,
                });
            }
            Ok(NativeBucket {
                bucket_start_epoch_ms: *start,
                provider_label: (*label).into(),
                coverage,
                settled_at_epoch_ms: *settled,
                finality: if as_of_epoch_ms >= *settled {
                    "closed"
                } else {
                    "forming"
                },
                provenance: "ls_t8452_provider_native",
                calendar_proof_id: CALENDAR_PROOF_ID,
                open: r.open,
                high: r.high,
                low: r.low,
                close: r.close,
                volume: r.jdiff_vol,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-60m-response.json",
        )
    }
    fn key() -> NativeKey<'static> {
        NativeKey {
            provider: "LS",
            tr: "t8452",
            axis: "KRX",
            symbol: "005930",
            interval: "60m",
            trading_date: "20260904",
            price_convention: "raw_provider_ohlcv",
            label_convention: "interval_end",
            calendar_proof: CALENDAR_PROOF_ID,
            mapping_revision: MAPPING_REVISION,
        }
    }
    #[test]
    fn n10p_dispatch_separates_grid_native_and_official() {
        assert_eq!(dispatch("30m").unwrap(), SlotDispatch::Grid(30));
        assert_eq!(dispatch("60m").unwrap(), SlotDispatch::ProviderNative(60));
        assert_eq!(
            dispatch("D").unwrap(),
            SlotDispatch::OfficialPeriod("D".into())
        );
    }
    #[test]
    fn n10p_native60_start_end_coverage_and_auction() {
        let b = resolve_fixture(&fixture(), &key(), 1788503400000).unwrap();
        assert_eq!(b.len(), 7);
        assert_eq!(b[0].bucket_start_epoch_ms, 1788480000000);
        let last = &b[6];
        assert_eq!(last.bucket_start_epoch_ms, 1788501600000);
        assert_eq!(
            last.coverage,
            vec![
                Coverage::Interval {
                    start_epoch_ms: 1788501600000,
                    end_epoch_ms: 1788502800000
                },
                Coverage::AuctionPoint {
                    at_epoch_ms: 1788503400000
                }
            ]
        );
        assert_eq!(last.provider_label, "153000");
        assert_eq!(last.finality, "closed");
    }
    #[test]
    fn n10p_native60_finality_uses_as_of_settled_at_and_proof() {
        let before = resolve_fixture(&fixture(), &key(), 1788503399999).unwrap();
        assert_eq!(before[6].finality, "forming");
        let at = resolve_fixture(&fixture(), &key(), 1788503400000).unwrap();
        assert_eq!(at[6].finality, "closed");
        let mut bad = key();
        bad.calendar_proof = "unknown";
        assert_eq!(
            resolve_fixture(&fixture(), &bad, 1788503400000).unwrap_err(),
            Native60Error::NativeMappingUnverified
        );
    }
    #[test]
    fn n10p_native60_missing_row_is_typed_and_never_stretches_previous() {
        let mut root: Root = serde_json::from_slice(&fs::read(fixture()).unwrap()).unwrap();
        root.payload.rows.retain(|r| r.time != "120000");
        assert_eq!(
            resolve_rows(root.payload.rows, 1788503400000).unwrap_err(),
            Native60Error::Missing("120000".into())
        );
    }
    #[test]
    fn n10p_native60_duplicate_and_unmatched_are_typed() {
        let mut root: Root = serde_json::from_slice(&fs::read(fixture()).unwrap()).unwrap();
        root.payload.rows.push(root.payload.rows[0].clone());
        assert_eq!(
            resolve_rows(root.payload.rows, 1788503400000).unwrap_err(),
            Native60Error::Duplicate("100000".into())
        );
        let mut root: Root = serde_json::from_slice(&fs::read(fixture()).unwrap()).unwrap();
        root.payload.rows[0].time = "093000".into();
        assert_eq!(
            resolve_rows(root.payload.rows, 1788503400000).unwrap_err(),
            Native60Error::Unmatched("093000".into())
        );
    }
    #[test]
    fn n10p_native60_unverified_axes_are_rejected() {
        let mut k = key();
        k.axis = "NXT";
        assert_eq!(
            resolve_fixture(&fixture(), &k, 1788503400000).unwrap_err(),
            Native60Error::NativeMappingUnverified
        );
        let mut k = key();
        k.trading_date = "20260905";
        assert_eq!(
            resolve_fixture(&fixture(), &k, 1788503400000).unwrap_err(),
            Native60Error::NativeMappingUnverified
        );
    }
}
