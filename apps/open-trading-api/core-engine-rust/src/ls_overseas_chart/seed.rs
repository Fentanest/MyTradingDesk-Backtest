use super::*;

/// 정규장 중 날짜를 확정할 수 있을 때만 확보한 g3101 D 시드 원장.
///
/// g3101 본문에는 거래일이 없으므로 AFTER에 새로 호출해 그 시각의 날짜를 붙일 수 없다.
/// 정규장 요청에서 검증을 통과한 봉만 이 원장에 원자적으로 보존하고, 같은 거래일의
/// 16:00~20:00 provisional overlay에서만 다시 읽는다.
#[allow(unused_imports)]
pub(crate) use crate::ls_overseas_chart_core::{
    StoredRegularDailySeed, complete_daily_seed, json_f64, quote_seed_capture_allowed,
    quote_seed_from_g3101, quote_seed_outcome, quote_seed_overlay_allowed,
};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct RegularDailySeedLedger {
    pub(crate) version: u32,
    pub(crate) seeds: std::collections::HashMap<String, StoredRegularDailySeed>,
}

pub(crate) static REGULAR_DAILY_SEED_LOCK: std::sync::LazyLock<std::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(()));



pub(crate) fn regular_daily_seed_path(data_root: &str) -> std::path::PathBuf {
    std::path::Path::new(data_root)
        .join("candle-store")
        .join("_us_regular_daily_seeds.json")
}

pub(crate) fn regular_daily_seed_key(exchcd: &str, symbol: &str) -> String {
    format!("{}|{}", exchcd.trim(), symbol.trim().to_ascii_uppercase())
}



pub(crate) fn preserve_regular_daily_seed(
    data_root: &str,
    exchcd: &str,
    symbol: &str,
    seed: &OverseasCandle,
    captured_at: i64,
) {
    let _guard = REGULAR_DAILY_SEED_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let path = regular_daily_seed_path(data_root);
    let mut ledger: RegularDailySeedLedger = crate::backfill_util::load_progress_json(&path);
    ledger.version = 1;
    ledger.seeds.insert(
        regular_daily_seed_key(exchcd, symbol),
        StoredRegularDailySeed {
            trading_date: seed.trading_date.clone(),
            captured_at: rfc3339_epoch(captured_at),
            ts: seed.ts,
            open: seed.open,
            high: seed.high,
            low: seed.low,
            close: seed.close,
            volume: seed.volume,
            amount: seed.amount,
        },
    );
    crate::backfill_util::save_progress_json(&path, &ledger);
}

pub(crate) struct LoadedRegularDailySeed {
    pub(crate) candle: OverseasCandle,
    pub(crate) captured_at: String,
}

pub(crate) fn load_regular_daily_seed(
    data_root: &str,
    exchcd: &str,
    symbol: &str,
    trading_date: &str,
) -> Option<LoadedRegularDailySeed> {
    let _guard = REGULAR_DAILY_SEED_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let ledger: RegularDailySeedLedger =
        crate::backfill_util::load_progress_json(&regular_daily_seed_path(data_root));
    let seed = ledger.seeds.get(&regular_daily_seed_key(exchcd, symbol))?;
    if seed.trading_date != trading_date || !complete_daily_seed(seed) {
        return None;
    }
    Some(LoadedRegularDailySeed {
        captured_at: seed.captured_at.clone(),
        candle: OverseasCandle {
            ts: seed.ts,
            local_date: seed.trading_date.replace('-', ""),
            local_time: String::new(),
            trading_date: seed.trading_date.clone(),
            session: None,
            open: seed.open,
            high: seed.high,
            low: seed.low,
            close: seed.close,
            volume: seed.volume,
            amount: seed.amount,
        },
    })
}


