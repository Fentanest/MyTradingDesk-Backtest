use super::*;

/// 정규장 중 날짜를 확정할 수 있을 때만 확보한 g3101 D 시드 원장.
///
/// g3101 본문에는 거래일이 없으므로 AFTER에 새로 호출해 그 시각의 날짜를 붙일 수 없다.
/// 정규장 요청에서 검증을 통과한 봉만 이 원장에 원자적으로 보존하고, 같은 거래일의
/// 16:00~20:00 provisional overlay에서만 다시 읽는다.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct StoredRegularDailySeed {
    pub(crate) trading_date: String,
    pub(crate) captured_at: String,
    pub(crate) ts: i64,
    pub(crate) open: f64,
    pub(crate) high: f64,
    pub(crate) low: f64,
    pub(crate) close: f64,
    pub(crate) volume: f64,
    pub(crate) amount: f64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct RegularDailySeedLedger {
    pub(crate) version: u32,
    pub(crate) seeds: std::collections::HashMap<String, StoredRegularDailySeed>,
}

pub(crate) static REGULAR_DAILY_SEED_LOCK: std::sync::LazyLock<std::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(()));

pub(crate) fn json_f64(block: &Value, key: &str) -> f64 {
    block
        .get(key)
        .and_then(|value| {
            value.as_f64().or_else(|| {
                value
                    .as_str()
                    .and_then(|raw| raw.replace(',', "").trim().parse::<f64>().ok())
            })
        })
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
}

pub(crate) fn regular_daily_seed_path(data_root: &str) -> std::path::PathBuf {
    std::path::Path::new(data_root)
        .join("candle-store")
        .join("_us_regular_daily_seeds.json")
}

pub(crate) fn regular_daily_seed_key(exchcd: &str, symbol: &str) -> String {
    format!("{}|{}", exchcd.trim(), symbol.trim().to_ascii_uppercase())
}

pub(crate) fn complete_daily_seed(seed: &StoredRegularDailySeed) -> bool {
    seed.close > 0.0
        && seed.open > 0.0
        && seed.high >= seed.open.max(seed.close)
        && seed.low > 0.0
        && seed.low <= seed.open.min(seed.close)
        && seed.volume > 0.0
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

/// 날짜 없는 g3101은 공식 정규장 안에서만 같은 날 D 시드로 캡처할 수 있다.
pub(crate) fn quote_seed_capture_allowed(
    period: &str,
    include_today: bool,
    session: &us_session::UsSessionState,
) -> bool {
    period == "D" && include_today && session.open && session.code == us_session::REGULAR
}

/// 보존 시드는 정규장 시작부터 full-session 정산(ET 20:00) 전까지만 결손을 메운다.
/// canonical store가 이미 같은 날짜를 승격했거나 g3204가 행을 주면 쓰지 않는다.
pub(crate) fn quote_seed_overlay_allowed(
    period: &str,
    include_today: bool,
    session: &us_session::UsSessionState,
    has_current_daily: bool,
    store_promoted: bool,
) -> bool {
    period == "D"
        && include_today
        && matches!(session.code, us_session::REGULAR | us_session::AFTER)
        && !has_current_daily
        && !store_promoted
}

/// N15-R3-5: the seed's authority outcome for this D. `applied` = the overlay
/// used a seed; when the overlay was needed but had no seed, a failed capture
/// (provider error, budget timeout or no LS egress) is `error`, otherwise
/// `no_row` (no complete same-date seed). Not needed = `not_applicable`.
pub(crate) fn quote_seed_outcome(overlay_allowed: bool, applied: bool, capture_failed: bool) -> &'static str {
    match (overlay_allowed, applied, capture_failed) {
        (false, _, _) => "not_applicable",
        (true, true, _) => "applied",
        (true, false, true) => "error",
        (true, false, false) => "no_row",
    }
}

/// g3101의 강타입 정규장 스냅샷 → D 전용 quote seed. 불완전 OHLCV는 거절한다.
pub(crate) fn quote_seed_from_g3101(payload: &Value, trading_date: &str) -> Option<OverseasCandle> {
    let block = payload.get("g3101OutBlock")?;
    let price = json_f64(block, "price");
    let open = json_f64(block, "open");
    let high = json_f64(block, "high");
    let low = json_f64(block, "low");
    let volume = json_f64(block, "volume");
    if !(price > 0.0
        && open > 0.0
        && high >= open.max(price)
        && low > 0.0
        && low <= open.min(price)
        && volume > 0.0)
    {
        return None;
    }
    let date = chrono::NaiveDate::parse_from_str(trading_date, "%Y-%m-%d").ok()?;
    let ts = date.and_hms_opt(0, 0, 0)?.and_utc().timestamp();
    Some(OverseasCandle {
        ts,
        local_date: trading_date.replace('-', ""),
        local_time: String::new(),
        trading_date: trading_date.to_string(),
        session: None,
        open,
        high,
        low,
        close: price,
        volume,
        amount: json_f64(block, "amount"),
    })
}
