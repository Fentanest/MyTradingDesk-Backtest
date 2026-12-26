//! Shared fixtures for us_candle_store / us_candle_update test modules.
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use crate::state::EngineState;
use crate::us_candle_store::UsSymbol;

pub(crate) fn engine_state(
    root: &str,
    ls_url: Option<&str>,
    gateway_url: &str,
) -> Arc<EngineState> {
    Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: ls_url.map(crate::ls_rest::LsAuth::test_fixture_at),
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
        ),
        data_root: root.to_owned(),
        gateway_internal_url: gateway_url.to_owned(),
        backtest_jobs: crate::backtester::JobStore::new(),
    })
}

pub(crate) fn state_for(root: &str, url: &str) -> Arc<EngineState> {
    engine_state(root, Some(url), url)
}

pub(crate) fn state_without_ls_auth(root: &str, url: &str) -> Arc<EngineState> {
    engine_state(root, None, url)
}

pub(crate) fn write_us_manifest(root: &str, entries: &[(&str, &str)]) {
    write_us_manifest_with_active(root, entries, true);
}

pub(crate) fn write_us_manifest_inactive(root: &str, entries: &[(&str, &str)]) {
    write_us_manifest_with_active(root, entries, false);
}

fn write_us_manifest_with_active(root: &str, entries: &[(&str, &str)], active: bool) {
    let rows: Vec<serde_json::Value> = entries
        .iter()
        .map(|(symbol, exchange)| {
            serde_json::json!({
                "symbol": symbol,
                "exchcd": if *exchange == "NYS" { "81" } else { "82" },
                "exchange": exchange,
                "active": active,
                "source": ["test"],
            })
        })
        .collect();
    let path = crate::us_candle_store::manifest_path(root);
    crate::backfill_util::create_parent(&path).unwrap();
    std::fs::write(path, serde_json::to_vec(&rows).unwrap()).unwrap();
}

pub(crate) fn us_symbol(symbol: &str, active: bool, source: &str) -> UsSymbol {
    UsSymbol {
        security_key: None,
        symbol: symbol.into(),
        exchcd: "82".into(),
        exchange: "NAS".into(),
        active,
        source: vec![source.into()],
        extra: BTreeMap::new(),
    }
}

pub(crate) fn us_symbol_for_exchange(
    symbol: &str,
    exchange: &str,
    key: Option<&str>,
) -> UsSymbol {
    UsSymbol {
        symbol: symbol.into(),
        exchcd: if exchange == "NYS" { "81" } else { "82" }.into(),
        exchange: exchange.into(),
        active: false,
        source: vec!["test".into()],
        security_key: key.map(str::to_owned),
        extra: BTreeMap::new(),
    }
}

pub(crate) struct ParserHold {
    release: Option<std::sync::mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for ParserHold {
    fn drop(&mut self) {
        drop(self.release.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(crate) fn hold_parser(root: &str) -> ParserHold {
    let owner =
        crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(root)).unwrap();
    *owner.root_cache.lock().unwrap() = None;
    let (ready, started) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let _guard = owner.parse.lock().unwrap();
        ready.send(()).unwrap();
        let _ = released.recv();
    });
    started.recv().unwrap();
    ParserHold {
        release: Some(release),
        thread: Some(thread),
    }
}

pub(super) fn policy() -> super::incremental::Policy {
    super::incremental::Policy {
        deadline: None,
        delays: [std::time::Duration::ZERO; 2],
    }
}

pub(crate) fn reset_progress_caches() {
    crate::candle_store::reset_progress_cache_for_tests();
    crate::us_candle_store::reset_progress_cache_for_tests();
}
