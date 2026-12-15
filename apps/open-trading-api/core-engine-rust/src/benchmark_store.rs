//! N7-D shares the checked v2/legacy codec and recovery quarantine marker. A
//! private six-column parser was rejected because it silently dropped v2 history.
//! Canonical index candle-store view for graph-runtime beta/alpha.
//!
//! This store is intentionally separate from ordinary index operands.  Those
//! legacy operands previously had separate DB/broker paths; P4b makes every
//! confirmed historical read resolve to the E2 index store. The approved writer
//! sources remain LS `t8409`/`t8429`/`t3518`, but readers never invoke them.
//! Track D stores it only below the exact `candle-store/index` mount.  A private
//! `data_root/index` copy is rejected because it escapes the shared store owner.
//! Logical graph targets (`kospi`, `spx`) and API timeframes (`1d`, `1mo`) are
//! mapped to the checked seed filenames (`001`, `SPI@SPX`) and directories
//! (`D`, `M`) here. A second lowercase `index/{market}/1d/spx.csv` tree was
//! rejected because it silently bypassed the P4a seed. Fresh batches must already satisfy the Track E integrity contract; sorting or
//! deduplicating a malformed provider batch before validation was rejected.

use std::path::{Path, PathBuf};

use crate::candle::Candle;

fn safe_component(raw: &str) -> Option<String> {
    let value = raw.trim().to_string();
    (!value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'@')))
    .then_some(value)
}

fn canonical_timeframe(raw: &str) -> Option<String> {
    let normalized = crate::historical_reader::normalize_timeframe(raw);
    safe_component(&normalized)
}

fn canonical_target(market: &str, raw: &str) -> Option<String> {
    let market = market.trim().to_ascii_lowercase();
    let normalized = crate::graph_runtime::model::normalize_series_target(raw);
    let mapped = match (market.as_str(), normalized.as_str()) {
        ("krx", "kospi") => "001",
        ("krx", "kosdaq") => "301",
        ("krx", "kospi200") => "101",
        ("us", "spx") => "SPI@SPX",
        ("us", "comp") => "NAS@IXIC",
        ("us", "dji") => "DJI@DJI",
        _ => raw.trim(),
    };
    safe_component(mapped)
}

pub fn csv_path(data_root: &str, market: &str, timeframe: &str, target: &str) -> Option<PathBuf> {
    let market = safe_component(&market.trim().to_ascii_lowercase())?;
    Some(
        Path::new(data_root)
            .join("candle-store/index")
            .join(&market)
            .join(canonical_timeframe(timeframe)?)
            .join(format!(
                "{}.csv",
                canonical_target(market.as_str(), target)?
            )),
    )
}

/// Repo-relative canonical path (`candle-store/index/{krx|us}/{D|Nm}/{code}.csv`)
/// that a result carries as its benchmark `source`. Same mapping as `csv_path`.
pub fn relative_csv_path(market: &str, timeframe: &str, target: &str) -> Option<String> {
    let market = safe_component(&market.trim().to_ascii_lowercase())?;
    let timeframe = canonical_timeframe(timeframe)?;
    let code = canonical_target(&market, target)?;
    Some(format!("candle-store/index/{market}/{timeframe}/{code}.csv"))
}

/// Relabel session-filtered index minutes onto the equity bar labels so the
/// index and equity series intersect 1:1 (no bar is invented):
/// - `us`: provider end label -> equity start label (`ts - bar_secs`).
/// - `krx`: provider start label -> equity end label (`ts + bar_secs`); the
///   regular-close closing-auction bar (default 15:30 KST, or D546 calendar
///   override) stays at the close and wins a same-timestamp clash.
///
/// Input must already be filtered via `index_minute_session::filter_regular_index_minute_bars`;
/// output is sorted and unique by `ts`.
pub fn align_index_minutes_to_equity_bars(
    data_root: Option<&str>,
    market: &str,
    timeframe: &str,
    candles: Vec<Candle>,
) -> Vec<Candle> {
    use chrono::Timelike;
    let Some(minutes) = crate::index_minute_session::timeframe_minutes(timeframe) else {
        return candles;
    };
    let width = minutes * 60;
    let is_us = market.trim().eq_ignore_ascii_case("us");
    let default_kr_close = i64::from(crate::domestic_session::boundary("krx_session_close"));
    let kr_windows = if is_us {
        std::collections::BTreeMap::new()
    } else {
        data_root
            .map(|root| crate::index_minute_session::regular_session_window_map(root, market))
            .unwrap_or_default()
    };
    let mut sorted = candles;
    sorted.sort_by_key(|candle| candle.ts);
    let mut aligned: std::collections::BTreeMap<i64, Candle> = std::collections::BTreeMap::new();
    for mut candle in sorted {
        if is_us {
            candle.ts -= width;
        } else if let Some(utc) = chrono::DateTime::from_timestamp(candle.ts, 0) {
            let kst = utc.with_timezone(&chrono_tz::Asia::Seoul);
            let close_secs = kr_windows
                .get(&kst.date_naive())
                .map(|&(_, close)| close)
                .unwrap_or(default_kr_close);
            if i64::from(kst.num_seconds_from_midnight()) < close_secs {
                candle.ts += width;
            }
        }
        aligned.insert(candle.ts, candle);
    }
    aligned.into_values().collect()
}

struct BenchmarkBackfillUnavailable;

impl crate::historical_reader::BackfillSink for BenchmarkBackfillUnavailable {
    fn submit(&self, _request: crate::historical_reader::BackfillRequest) -> Result<(), String> {
        Err("benchmark_store_unavailable: canonical seed is missing".into())
    }
}

/// All benchmark consumers use the engine's canonical history cache and shared
/// candle budget. Its weak index cannot keep evicted candles alive.
pub fn read(
    cache: &crate::historical_reader::HistoricalCandleCache,
    data_root: &str,
    market: &str,
    timeframe: &str,
    target: &str,
) -> Result<Vec<Candle>, String> {
    if market == "us" && crate::historical_reader::normalize_timeframe(timeframe) == "Y" {
        return crate::index_year::read(data_root, target);
    }
    let market = safe_component(&market.trim().to_ascii_lowercase())
        .ok_or_else(|| format!("benchmark_store_unavailable: unsafe market {market:?}"))?;
    let symbol = canonical_target(&market, target)
        .ok_or_else(|| format!("benchmark_store_unavailable: unsafe target {target:?}"))?;
    let timeframe = canonical_timeframe(timeframe)
        .ok_or_else(|| format!("benchmark_store_unavailable: unsafe timeframe {timeframe:?}"))?;
    let asset = match market.as_str() {
        "krx" => crate::historical_reader::AssetClass::IndexKr,
        "us" => crate::historical_reader::AssetClass::IndexUs,
        _ => {
            return Err(format!(
                "benchmark_store_unavailable: unsupported market {market}"
            ))
        }
    };
    let key = crate::historical_reader::HistoricalKey {
        asset,
        market,
        symbol,
        timeframe,
        physical_id: None,
        identity_map_revision: None,
    };
    let authority = crate::historical_reader::HistoricalAuthorityProof::capture(data_root)?;
    let snapshot = crate::historical_reader::HistoricalReadSnapshot::new(authority);
    let view = format!("benchmark:{}", Path::new(data_root).display());
    cache
        .load_required(data_root, key.clone(), &view, None, None, &snapshot, || {
            crate::historical_reader::read_required_verified(
                data_root,
                key,
                &BenchmarkBackfillUnavailable,
            )
            .map_err(|error| error.to_string())
        })
        .map(|candles| candles.to_vec())
        .map_err(|error| format!("benchmark_store_unavailable: {error}"))
}

/// Optional graph inputs share the canonical reader's typed absence. A damaged
/// source (including a monthly source for synthesized Y) still fails the run.
pub(crate) fn read_optional(
    cache: &crate::historical_reader::HistoricalCandleCache, data_root: &str,
    market: &str, timeframe: &str, target: &str,
) -> Result<Vec<Candle>, String> {
    let market=safe_component(&market.trim().to_ascii_lowercase()).ok_or("unsafe optional index market")?;
    let symbol=canonical_target(&market,target).ok_or("unsafe optional index target")?;
    let mut physical=canonical_timeframe(timeframe).ok_or("unsafe optional index timeframe")?;
    if market=="us" && physical=="Y" {physical="M".into();}
    let asset=match market.as_str(){"krx"=>crate::historical_reader::AssetClass::IndexKr,
        "us"=>crate::historical_reader::AssetClass::IndexUs,_=>return Err("unsupported optional index market".into())};
    let _authority=crate::historical_reader::HistoricalAuthorityProof::capture(data_root)?;
    let key=crate::historical_reader::HistoricalKey{asset,market:market.clone(),symbol,timeframe:physical, physical_id: None, identity_map_revision: None };
    if crate::historical_reader::read_optional(data_root,key,true).map_err(|e|e.to_string())?.is_none(){return Ok(vec![]);}
    read(cache,data_root,&market,timeframe,target)
}

/// A store is usable only when it is both deep enough and current through the
/// newest completed asset bar that this evaluation can see.  Length alone is
/// not freshness: a one-time seed may remain large while every later asset
/// timestamp is missing from the benchmark.
#[cfg(test)]
pub fn covers(candles: &[Candle], minimum_bars: usize, required_through_ts: Option<i64>) -> bool {
    let usable = candles
        .iter()
        .filter(|candle| candle.ts > 0 && candle.close.is_finite() && candle.close > 0.0)
        .collect::<Vec<_>>();
    if usable.len() < minimum_bars {
        return false;
    }
    required_through_ts.is_none_or(|required| {
        usable
            .iter()
            .map(|candle| candle.ts)
            .max()
            .is_some_and(|latest| latest >= required)
    })
}

#[cfg(test)]
pub(crate) fn n13_fixture() -> (crate::test_temp::TestTempDir, PathBuf) {
    let root = crate::test_temp::TestTempDir::new("n13-r3c-benchmark");
    let path = csv_path(root.to_str().unwrap(), "krx", "1d", "kospi").unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
    std::fs::write(
        root.join("shared/market-calendar/market-ledger.json"),
        "authority",
    )
    .unwrap();
    (root, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v2_row() -> crate::candle_csv::Row {
        let mut row = crate::candle_csv::Row::legacy(Candle::new(
            1_704_153_600,
            100.0,
            110.0,
            90.0,
            100.0,
            10.0,
        ));
        row.source = "ls".into();
        row.price_basis = "adjusted".into();
        row.proof_id = crate::candle_csv::sha(b"benchmark fixture proof");
        row.seal();
        row
    }

    #[test]
    fn n13_f3_benchmark_v2_codec_cold_and_changed_warm_reject_corruption() {
        for (label, corrupt) in [
            ("row_hash", 0_u8),
            ("source", 1),
            ("basis", 2),
            ("proof_id", 3),
        ] {
            let (root, path) = n13_fixture();
            let cache = crate::historical_reader::HistoricalCandleCache::new();
            let data_root = root.to_str().unwrap();
            let valid = v2_row();
            let mut damaged = valid.clone();
            match corrupt {
                0 => damaged.candle.close = 105.0,
                1 => damaged.source = "invalid".into(),
                2 => damaged.price_basis = "unknown".into(),
                3 => damaged.proof_id = "invalid".into(),
                _ => unreachable!(),
            }
            let damaged_csv = damaged.encode(); // retain the original row_hash
            std::fs::write(&path, &damaged_csv).unwrap();
            let error = read(&cache, data_root, "krx", "1d", "kospi").unwrap_err();
            assert!(
                error.contains("invalid candle-store row"),
                "{label}: {error}"
            );

            std::fs::write(&path, valid.encode()).unwrap();
            assert_eq!(
                read(&cache, data_root, "krx", "1d", "kospi").unwrap()[0].close,
                100.0
            );
            crate::historical_reader::proof_io_reset();
            assert!(read(&cache, data_root, "krx", "1d", "kospi").is_ok());
            assert_eq!(crate::historical_reader::proof_io_take(), (0, 0), "{label}");
            std::fs::write(&path, damaged_csv).unwrap();
            let error = read(&cache, data_root, "krx", "1d", "kospi").unwrap_err();
            assert!(
                error.contains("invalid candle-store row"),
                "{label}: {error}"
            );
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn n13_f4_benchmark_and_candle_share_retained_and_pinned_budget() {
        let root = crate::test_temp::TestTempDir::new("n13-f4");
        let path = csv_path(root.to_str().unwrap(), "krx", "1d", "kospi").unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "authority",
        )
        .unwrap();
        let data_root = root.to_str().unwrap();
        let candle = Candle::new(1, 1.0, 1.0, 1.0, 1.0, 1.0);
        std::fs::write(&path, "1704153600,100,100,100,100,10\n").unwrap();
        // The cache honestly charges its bookkeeping, which depends on the temp
        // path length and struct sizes. Measure the real charge of each entry
        // against roomy probe budgets, then size the shared limit to fit
        // exactly one candle entry plus the benchmark entry, so a second candle
        // entry must evict.
        let candle_entry_bytes = {
            let probe = crate::candle_cache_budget::SharedCandleBudget::with_limits(1 << 20, 0, 1 << 20);
            let store = crate::candle::CandleStore::with_budget(probe.clone());
            store.put("A", vec![candle]).unwrap();
            probe.metrics().charged_bytes
        };
        let bench_entry_bytes = {
            let probe = crate::candle_cache_budget::SharedCandleBudget::with_limits(1 << 20, 0, 1 << 20);
            let probe_cache = crate::historical_reader::HistoricalCandleCache::with_budget(probe.clone());
            assert_eq!(
                read(&probe_cache, data_root, "krx", "1d", "kospi").unwrap().len(),
                1
            );
            probe.metrics().charged_bytes
        };
        assert!(candle_entry_bytes > 0 && bench_entry_bytes > 0);
        let limit = candle_entry_bytes + bench_entry_bytes;
        assert!(limit >= bench_entry_bytes && limit < 2 * candle_entry_bytes + bench_entry_bytes);
        let budget = crate::candle_cache_budget::SharedCandleBudget::with_limits(limit, 0, limit);
        let candles = crate::candle::CandleStore::with_budget(budget.clone());
        let cache = crate::historical_reader::HistoricalCandleCache::with_budget(budget.clone());
        candles.put("A", vec![candle]).unwrap();
        let pinned = candles.get("A").unwrap();
        assert_eq!(
            read(&cache, data_root, "krx", "1d", "kospi").unwrap().len(),
            1
        );
        candles.put("B", vec![candle]).unwrap();
        let shared = budget.metrics();
        assert!(shared.charged_bytes <= limit);
        assert!(shared.pinned_evicted_bytes > 0);
        assert!(shared.evictions > 0);
        assert_eq!(cache.metrics().retained_bytes, shared.charged_bytes);
        assert_eq!(
            cache.metrics().pinned_evicted_bytes,
            shared.pinned_evicted_bytes
        );
        assert_eq!(cache.metrics().evictions, shared.evictions);
        assert_eq!(pinned[0], candle);
        drop(pinned);
        assert_eq!(budget.metrics().pinned_evicted_bytes, 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n13_f3_benchmark_warm_change_corruption_and_diagnostic_marker() {
        let (root, path) = n13_fixture();
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let data_root = root.to_str().unwrap();
        let first = "1704153600,100,100,100,100,10\n1704240000,110,110,110,110,10\n";
        std::fs::write(&path, first).unwrap();
        let measure = || {
            crate::historical_reader::proof_io_reset();
            let result = read(&cache, data_root, "krx", "1d", "kospi");
            let io = crate::historical_reader::proof_io_take();
            (result, io)
        };
        let (cold, cold_io) = measure();
        assert_eq!(cold.unwrap()[0].close, 100.0);
        assert_eq!(cold_io, ((first.len() * 2) as u64, 1));
        let (warm, warm_io) = measure();
        assert_eq!(warm.unwrap()[0].close, 100.0);
        assert_eq!(warm_io, (0, 0));

        let changed = first.replace(",100,100,100,100,", ",101,101,101,101,");
        std::fs::write(&path, &changed).unwrap();
        let (revalidated, changed_io) = measure();
        assert_eq!(revalidated.unwrap()[0].close, 101.0);
        assert_eq!(changed_io, ((changed.len() * 2) as u64, 1));
        assert_eq!(measure().1, (0, 0));

        std::fs::write(&path, format!("{changed}bad,row\n")).unwrap();
        let error = read(&cache, data_root, "krx", "1d", "kospi").unwrap_err();
        assert!(error.contains("invalid candle-store row"), "{error}");
        std::fs::write(&path, &changed).unwrap();
        assert_eq!(
            read(&cache, data_root, "krx", "1d", "kospi").unwrap().len(),
            2
        );

        let marker = path.with_extension("csv.recovery-conflict");
        std::fs::write(&marker, "conflict").unwrap();
        let expected = vec![
            Candle::new(1704153600, 101.0, 101.0, 101.0, 101.0, 10.0),
            Candle::new(1704240000, 110.0, 110.0, 110.0, 110.0, 10.0),
        ];
        let (marked, _) = measure();
        assert_eq!(marked.unwrap(), expected);
        let cold_cache = crate::historical_reader::HistoricalCandleCache::new();
        assert_eq!(read(&cold_cache, data_root, "krx", "1d", "kospi").unwrap(), expected);
        assert_eq!(std::fs::read(&marker).unwrap(), b"conflict");
        std::fs::remove_dir_all(root).unwrap();
    }

    fn kst(day: u32, h: u32, m: u32) -> i64 {
        crate::candle::kst_naive_to_epoch(
            chrono::NaiveDate::from_ymd_opt(2026, 1, day).unwrap().and_hms_opt(h, m, 0).unwrap(),
        )
    }

    fn et(month: u32, day: u32, h: u32, m: u32) -> i64 {
        use chrono::TimeZone;
        chrono_tz::America::New_York
            .with_ymd_and_hms(2026, month, day, h, m, 0)
            .unwrap()
            .timestamp()
    }

    fn bar(ts: i64) -> Candle {
        Candle::new(ts, 100.0, 100.0, 100.0, 100.0, 0.0)
    }

    #[test]
    fn relative_path_matches_the_canonical_store_layout() {
        assert_eq!(relative_csv_path("krx", "1d", "kospi").unwrap(), "candle-store/index/krx/D/001.csv");
        assert_eq!(relative_csv_path("krx", "5m", "kospi200").unwrap(), "candle-store/index/krx/5m/101.csv");
        assert_eq!(relative_csv_path("krx", "240m", "kosdaq").unwrap(), "candle-store/index/krx/240m/301.csv");
        assert_eq!(relative_csv_path("us", "1m", "comp").unwrap(), "candle-store/index/us/1m/NAS@IXIC.csv");
        assert_eq!(relative_csv_path("us", "1d", "spx").unwrap(), "candle-store/index/us/D/SPI@SPX.csv");
        assert!(relative_csv_path("us", "1m", "../x").is_none());
    }

    #[test]
    fn us_session_filter_drops_flat_repeats_and_aligns_end_labels_to_start() {
        // Jan (EST) and Jul (EDT): the DST offset must not change the ET window.
        for (month, day) in [(1, 6), (7, 7)] {
            let rows = vec![
                bar(et(month, day, 9, 30)),
                bar(et(month, day, 9, 35)),
                bar(et(month, day, 16, 0)),
                bar(et(month, day, 16, 5)),
                bar(et(month, day, 16, 10)),
                bar(et(month, day, 19, 0)),
            ];
            let kept = crate::index_minute_session::filter_regular_index_minute_bars(None, "us", "5m", rows);
            assert_eq!(
                kept.iter().map(|c| c.ts).collect::<Vec<_>>(),
                vec![et(month, day, 9, 35), et(month, day, 16, 0)],
            );
            let aligned = align_index_minutes_to_equity_bars(None, "us", "5m", kept);
            assert_eq!(
                aligned.iter().map(|c| c.ts).collect::<Vec<_>>(),
                vec![et(month, day, 9, 30), et(month, day, 15, 55)],
            );
            // 1m drops the 16:01 post-close settlement tick as well.
            let kept_1m = crate::index_minute_session::filter_regular_index_minute_bars(
                None, "us", "1m",
                vec![bar(et(month, day, 9, 30)), bar(et(month, day, 9, 31)), bar(et(month, day, 16, 0)), bar(et(month, day, 16, 1))],
            );
            assert_eq!(
                kept_1m.iter().map(|c| c.ts).collect::<Vec<_>>(),
                vec![et(month, day, 9, 31), et(month, day, 16, 0)],
            );
        }
        // Saturday rows are never regular session.
        assert!(crate::index_minute_session::filter_regular_index_minute_bars(
            None, "us", "5m", vec![bar(et(1, 10, 10, 0))],
        ).is_empty());
        // In-session zero-volume rows are kept (t3518 indexes carry no volume).
        assert_eq!(
            crate::index_minute_session::filter_regular_index_minute_bars(
                None, "us", "5m", vec![bar(et(1, 6, 10, 0))],
            ).len(),
            1,
        );
        let hourly = align_index_minutes_to_equity_bars(None, "us", "240m", vec![bar(et(1, 6, 12, 0)), bar(et(1, 6, 16, 0))]);
        assert_eq!(hourly.iter().map(|c| c.ts).collect::<Vec<_>>(), vec![et(1, 6, 8, 0), et(1, 6, 12, 0)]);
    }

    #[test]
    fn kr_session_filter_drops_after_close_and_aligns_start_labels_to_end() {
        let rows = vec![
            bar(kst(2, 8, 59)),
            bar(kst(2, 9, 0)),
            bar(kst(2, 15, 25)),
            bar(kst(2, 15, 30)),
            bar(kst(2, 15, 31)),
            bar(kst(2, 15, 32)),
            bar(kst(3, 9, 0)), // 2026-01-03 is a Saturday
        ];
        let kept = crate::index_minute_session::filter_regular_index_minute_bars(None, "krx", "5m", rows);
        assert_eq!(kept.iter().map(|c| c.ts).collect::<Vec<_>>(), vec![kst(2, 9, 0), kst(2, 15, 25), kst(2, 15, 30)]);
        let mut real_close = bar(kst(2, 15, 30));
        real_close.close = 123.0;
        let aligned = align_index_minutes_to_equity_bars(
            None, "krx", "5m", vec![bar(kst(2, 9, 0)), bar(kst(2, 15, 25)), real_close],
        );
        assert_eq!(aligned.iter().map(|c| c.ts).collect::<Vec<_>>(), vec![kst(2, 9, 5), kst(2, 15, 30)]);
        // 15:25 + 5m collides with the 15:30 closing bar; the real closing bar wins.
        assert_eq!(aligned[1].close, 123.0);
        // Wide frames follow the equity End label (15:01..15:30 -> 16:00, 13:01..15:30 -> 17:00).
        let hourly = align_index_minutes_to_equity_bars(None, "krx", "60m", vec![bar(kst(2, 9, 0)), bar(kst(2, 15, 0))]);
        assert_eq!(hourly.iter().map(|c| c.ts).collect::<Vec<_>>(), vec![kst(2, 10, 0), kst(2, 16, 0)]);
        let wide = align_index_minutes_to_equity_bars(None, "krx", "240m", vec![bar(kst(2, 9, 0)), bar(kst(2, 13, 0))]);
        assert_eq!(wide.iter().map(|c| c.ts).collect::<Vec<_>>(), vec![kst(2, 13, 0), kst(2, 17, 0)]);
    }

    #[test]
    fn d546_early_close_and_special_kr_windows_filter_and_align_through_shared_module() {
        use crate::calendar_contract::{BoundaryOverrides, BoundaryWindow};
        use crate::data_integrity_ledger::{CalendarProof, CalendarState, MarketCalendarEntry, MarketCalendarLedger};
        let make_entry = |market: &str, venue: &str, date: &str, tz: &str, start: &str, end: &str| MarketCalendarEntry {
            basis: "confirmed".into(),
            market: market.into(),
            venue: venue.into(),
            date: date.into(),
            state: CalendarState::ConfirmedOpen,
            source: "fixture:boundary".into(),
            proof: CalendarProof {
                official: None,
                proof_id: String::new(),
                kind: "fixture_boundary".into(),
                provider_record_refs: Vec::new(),
                raw_response_refs: Vec::new(),
                request_hashes: Vec::new(),
                response_hashes: Vec::new(),
                end_proofs: Vec::new(),
                source_refs: Vec::new(),
                source_row_hashes: Vec::new(),
            },
            boundary_overrides: Some(BoundaryOverrides {
                suppressed_windows: Vec::new(),
                timezone: tz.into(),
                windows: vec![BoundaryWindow {
                    window_code: "regular".into(),
                    start: start.into(),
                    end: end.into(),
                }],
                candle_slot_contract_sha256: "fixture".into(),
                boundary_proof_id: "fixture".into(),
            }),
            holiday_observation: None,
        };
        let root = crate::test_temp::TestTempDir::new("bt116-d546-align");
        let ledger = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: "n14-holiday-observation-writer-v1".into(),
            generated_at: "2026-12-15T00:00:00Z".into(),
            entries: vec![
                make_entry("us", "regular", "20261127", "America/New_York", "09:30:00", "13:00:00"),
                make_entry("kr", "krx", "20261119", "Asia/Seoul", "10:00:00", "16:30:00"),
            ],
        };
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(root.join("shared/market-calendar/market-ledger.json"), serde_json::to_vec(&ledger).unwrap()).unwrap();
        let data_root = root.to_str().unwrap();

        // US 2026-11-27 early close (13:00 ET): 5m drops 13:05+; 120m keeps 14:00 (12:00..13:00 overlap) and drops 16:00.
        let us_5m = crate::index_minute_session::filter_regular_index_minute_bars(
            Some(data_root), "us", "5m",
            vec![bar(et(11, 27, 13, 0)), bar(et(11, 27, 13, 5)), bar(et(11, 27, 14, 0))],
        );
        assert_eq!(us_5m.iter().map(|c| c.ts).collect::<Vec<_>>(), vec![et(11, 27, 13, 0)]);
        let us_120m = crate::index_minute_session::filter_regular_index_minute_bars(
            Some(data_root), "us", "120m",
            vec![bar(et(11, 27, 12, 0)), bar(et(11, 27, 14, 0)), bar(et(11, 27, 16, 0))],
        );
        let us_120m_aligned = align_index_minutes_to_equity_bars(Some(data_root), "us", "120m", us_120m);
        assert_eq!(
            us_120m_aligned.iter().map(|c| c.ts).collect::<Vec<_>>(),
            vec![et(11, 27, 10, 0), et(11, 27, 12, 0)],
        );

        // KR 2026-11-19 delayed session (10:00..16:30 KST): 09:00 and 16:31 dropped, 16:30 closing bar stays at 16:30.
        let kst_nov = |h: u32, m: u32| crate::candle::kst_naive_to_epoch(
            chrono::NaiveDate::from_ymd_opt(2026, 11, 19).unwrap().and_hms_opt(h, m, 0).unwrap(),
        );
        let mut kr_close = bar(kst_nov(16, 30));
        kr_close.close = 777.0;
        let kr_kept = crate::index_minute_session::filter_regular_index_minute_bars(
            Some(data_root), "krx", "5m",
            vec![bar(kst_nov(9, 0)), bar(kst_nov(10, 0)), bar(kst_nov(16, 25)), kr_close, bar(kst_nov(16, 31))],
        );
        let kr_aligned = align_index_minutes_to_equity_bars(Some(data_root), "krx", "5m", kr_kept);
        assert_eq!(
            kr_aligned.iter().map(|c| c.ts).collect::<Vec<_>>(),
            vec![kst_nov(10, 5), kst_nov(16, 30)],
        );
        assert_eq!(kr_aligned[1].close, 777.0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_path_components() {
        assert!(csv_path("/tmp/data", "../us", "1d", "spx").is_none());
        assert!(csv_path("/tmp/data", "us", "1d", "spx/path").is_none());
    }

    #[test]
    fn logical_targets_resolve_to_the_p4a_seed_tree() {
        assert!(csv_path("/tmp/data", "krx", "1d", "kospi")
            .unwrap()
            .ends_with("candle-store/index/krx/D/001.csv"));
        assert!(csv_path("/tmp/data", "us", "1mo", "spx")
            .unwrap()
            .ends_with("candle-store/index/us/M/SPI@SPX.csv"));
    }

    #[test]
    fn coverage_requires_depth_and_the_latest_requested_timestamp() {
        let candle = |ts| Candle::new(ts, 1.0, 1.0, 1.0, 1.0, 0.0);
        let stored = vec![candle(100), candle(200), candle(300)];

        assert!(covers(&stored, 3, Some(300)));
        assert!(covers(&stored, 3, Some(250)));
        assert!(!covers(&stored, 4, Some(300)));
        assert!(!covers(&stored, 3, Some(301)));
        assert!(covers(&stored, 3, None));
    }

    #[test]
    fn daily_next_session_and_intraday_next_bucket_require_refresh() {
        let candle = |ts| Candle::new(ts, 1.0, 1.0, 1.0, 1.0, 0.0);

        let mut daily = vec![candle(86_400), candle(172_800)];
        assert!(!covers(&daily, 2, Some(259_200)));
        daily.push(candle(259_200));
        assert!(covers(&daily, 2, Some(259_200)));

        let mut intraday = vec![candle(32_400), candle(32_460)];
        assert!(!covers(&intraday, 2, Some(32_520)));
        intraday.push(candle(32_520));
        assert!(covers(&intraday, 2, Some(32_520)));
    }

    #[test]
    fn partial_seed_requires_refresh_even_when_its_last_timestamp_is_current() {
        let candle = |ts| Candle::new(ts, 1.0, 1.0, 1.0, 1.0, 0.0);
        let mut partial = vec![candle(100), candle(300)];
        assert!(!covers(&partial, 3, Some(300)));
        partial.push(candle(200));
        assert!(covers(&partial, 3, Some(300)));

        partial[1].close = 0.0;
        assert!(!covers(&partial, 3, Some(300)));
    }
}
