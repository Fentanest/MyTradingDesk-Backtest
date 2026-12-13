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
