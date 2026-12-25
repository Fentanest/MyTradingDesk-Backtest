//! TR-1 bounded identity policy. Unknown identities are annotations only.
//! Daily timestamps denote UTC dates; minute timestamps use the ET date.
//! The registry is embedded so deployment never silently loses the guard.
use crate::candle::Candle;
use anyhow::{ensure, Context, Result};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    sync::LazyLock,
};
// The by-id writer and readers are wired in B#33(b) stage 2.
#[allow(dead_code)]
pub(crate) mod coords;
// B#33(b) stage 3: offline `--us-identity-migrate` plan/apply/verify/rollback.
pub(crate) mod by_id_migration;
#[allow(dead_code)]
pub(crate) mod identity_map;
pub(crate) mod migration;
pub(crate) mod sec_filings;
pub(crate) mod sec_sync;
#[allow(dead_code)]
pub(crate) mod security_key;
mod storage;

pub(crate) use coords::ParsedUsCoordinate;
pub(crate) use identity_map::{IdentityMapStore, SecReconcileSummary};
pub(crate) use security_key::UsSecurityKey;

/// 티커 정규화 — 대문자 + `A-Z0-9.-` 만 허용, 1~16자.
///
/// 파일명이 되는 값이라 **경로 조작 방어선**이기도 하다(`..`, `/` 가 섞이면 스토어
/// 밖으로 쓸 수 있다). 허용 문자가 아니면 `None` 이고, 호출부는 그것을 "이 종목은
/// 스토어 대상이 아니다"로 다룬다 — 추측해서 고치지 않는다.
pub fn normalize_symbol(raw: &str) -> Option<String> {
    let s = raw.trim().to_ascii_uppercase();
    if s.is_empty() || s.len() > 16 {
        return None;
    }
    if s.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && !s.contains("..")
    {
        Some(s)
    } else {
        None
    }
}

pub(crate) const SOURCE: &str = include_str!("us_ticker_identity/registry.json");

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Registry {
    schema_version: u32,
    pub revision: String,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    pub symbol: String,
    // Null explicitly means exchange identity still unverified; never guessed.
    pub exchange: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cik: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_id: Option<String>,
    pub valid_from: Option<NaiveDate>,
    pub quarantine_from: Option<NaiveDate>,
    pub quarantine_to: Option<NaiveDate>,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    pub evidence_urls: Vec<String>,
    pub checked_on: NaiveDate,
}

/// OR predicates inside the entry's inclusive quarantine interval. Explicit
/// closed dates are facts approved in TR-1 revision 1, not calendar overrides.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Rule {
    FlatOhlcZeroVolume,
    NonTradingPeriodLabel {
        known_closed_dates: BTreeSet<NaiveDate>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    ReuseConfirmed,
    SameCompanySyntheticRows,
    SameCompanyVerified,
    IdentityUnverified,
}

pub(crate) fn parse(source: &str) -> Result<Registry> {
    let registry: Registry = serde_json::from_str(source)?;
    ensure!(
        registry.schema_version == 2 && !registry.revision.is_empty(),
        "invalid identity schema"
    );
    let mut seen = BTreeSet::new();
    for e in &registry.entries {
        ensure!(
            crate::us_ticker_identity::normalize_symbol(&e.symbol).as_ref() == Some(&e.symbol)
                && seen.insert(&e.symbol),
            "invalid/duplicate identity symbol"
        );
        ensure!(
            e.exchange
                .as_deref()
                .is_none_or(|v| matches!(v, "NAS" | "NYS" | "AMS")),
            "invalid exchange"
        );
        ensure!(
            e.cik.as_deref().is_none_or(|v| {
                v.len() == 10 && v.bytes().all(|b| b.is_ascii_digit()) && v != "0000000000"
            }),
            "invalid CIK"
        );
        ensure!(
            e.series_id.as_deref().is_none_or(|v| {
                v.len() == 10 && v.starts_with('S') && v[1..].bytes().all(|b| b.is_ascii_digit())
            }),
            "invalid series ID"
        );
        ensure!(
            !e.evidence_urls.is_empty()
                && e.evidence_urls.iter().all(|u| u.starts_with("https://")),
            "missing identity evidence"
        );
        match e.status {
            Status::ReuseConfirmed => ensure!(
                e.exchange.is_some()
                    && e.valid_from.is_some()
                    && e.quarantine_to.is_some()
                    && e.quarantine_to < e.valid_from
                    && e.quarantine_from.is_none()
                    && e.rules.is_empty(),
                "invalid reuse boundary"
            ),
            Status::SameCompanySyntheticRows => ensure!(
                e.exchange.is_some()
                    && e.valid_from.is_none()
                    && e.quarantine_from.is_some()
                    && e.quarantine_to.is_some()
                    && e.quarantine_from <= e.quarantine_to
                    && e.rules.len() == 2
                    && e.rules.iter().filter(|r| matches!(r, Rule::FlatOhlcZeroVolume)).count() == 1
                    && e.rules.iter().any(|r| matches!(r, Rule::NonTradingPeriodLabel { known_closed_dates }
                        if !known_closed_dates.is_empty() && known_closed_dates.iter().all(|d| Some(*d) >= e.quarantine_from && Some(*d) <= e.quarantine_to))),
                "invalid synthetic interval"
            ),
            Status::SameCompanyVerified => ensure!(
                e.exchange.is_some()
                    && e.cik.is_some()
                    && e.valid_from.is_none()
                    && e.quarantine_from.is_none()
                    && e.quarantine_to.is_none()
                    && e.rules.is_empty(),
                "verified same-company identity cannot filter data"
            ),
            Status::IdentityUnverified => ensure!(
                e.valid_from.is_none() && e.quarantine_from.is_none() && e.quarantine_to.is_none() && e.rules.is_empty(),
                "unverified identity cannot filter data"
            ),
        }
    }
    Ok(registry)
}

pub(crate) fn registry() -> &'static Registry {
    static REGISTRY: LazyLock<Registry> =
        LazyLock::new(|| parse(SOURCE).expect("versioned identity registry"));
    &REGISTRY
}

pub(crate) fn entry(symbol: &str) -> Option<&'static Entry> {
    static INDEX: LazyLock<HashMap<&'static str, &'static Entry>> = LazyLock::new(|| {
        registry()
            .entries
            .iter()
            .map(|e| (e.symbol.as_str(), e))
            .collect()
    });
    INDEX.get(symbol).copied()
}

pub(crate) fn excluded(symbol: &str, period: &str, c: &Candle) -> bool {
    let Some(e) = entry(symbol) else { return false };
    if matches!(
        e.status,
        Status::IdentityUnverified | Status::SameCompanyVerified
    ) {
        return false;
    }
    let Some(time) = chrono::DateTime::from_timestamp(c.ts, 0) else {
        return false;
    };
    let date = if crate::candle_store::minute_ncnt(period).is_some() {
        time.with_timezone(&chrono_tz::America::New_York)
            .date_naive()
    } else {
        time.date_naive()
    };
    match e.status {
        Status::ReuseConfirmed => Some(date) < e.valid_from,
        Status::SameCompanySyntheticRows => {
            Some(date) >= e.quarantine_from
                && Some(date) <= e.quarantine_to
                && e.rules
                    .iter()
                    .any(|rule| matches!(rule, Rule::FlatOhlcZeroVolume))
                && c.volume == 0.0
                && c.open == c.high
                && c.high == c.low
                && c.low == c.close
        }
        Status::IdentityUnverified | Status::SameCompanyVerified => false,
    }
}

/// 한 번의 쓰기(또는 한 파일의 행 묶음) 안에서 identity map 을 행마다 다시
/// 읽지 않도록 미리 해석한 행 배제 판정기. ById 좌표만 map 을 읽는다.
pub(crate) struct CoordinateGate<'a> {
    root: &'a str,
    coordinate: &'a str,
    by_id: Option<(String, UsSecurityKey, identity_map::IdentityMap)>,
}

impl<'a> CoordinateGate<'a> {
    pub(crate) fn prepare(root: &'a str, coordinate: &'a str) -> Result<Self> {
        let by_id = match coords::parse_us_coordinate(coordinate) {
            Some(ParsedUsCoordinate::ById {
                period,
                security_key,
            }) => Some((
                period,
                security_key,
                IdentityMapStore::new(&coords::identity_dir(root)).load()?,
            )),
            _ => None,
        };
        Ok(Self {
            root,
            coordinate,
            by_id,
        })
    }

    pub(crate) fn excluded(&self, c: &Candle) -> Result<bool> {
        match &self.by_id {
            Some((period, security_key, map)) => {
                let record = map
                    .record(security_key)
                    .with_context(|| format!("{}: {security_key:?}", coords::MAP_UNAVAILABLE))?;
                Ok(matches!(
                    coords::classify_row_for_record(self.root, record, period, c)?,
                    coords::RowAttribution::Quarantine(_)
                ))
            }
            None => legacy_coordinate_excluded(self.root, self.coordinate, c),
        }
    }

    pub(crate) fn any_excluded<'b>(
        &self,
        candles: impl IntoIterator<Item = &'b Candle>,
    ) -> Result<bool> {
        for c in candles {
            if self.excluded(c)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

pub(crate) fn coordinate_excluded(root: &str, coordinate: &str, c: &Candle) -> Result<bool> {
    CoordinateGate::prepare(root, coordinate)?.excluded(c)
}

/// Pre-migration `candle-store/us/{period}/{symbol}.csv` TR-1 behavior is
/// preserved byte for byte; only the coordinate parser was added in front.
fn legacy_coordinate_excluded(root: &str, coordinate: &str, c: &Candle) -> Result<bool> {
    let Some(tail) = coordinate.strip_prefix("candle-store/us/") else {
        return Ok(false);
    };
    let Some((period, symbol)) = tail.split_once('/') else {
        return Ok(false);
    };
    let symbol = symbol.trim_end_matches(".csv");
    if excluded(symbol, period, c) {
        return Ok(true);
    }
    let Some(e) = entry(symbol) else {
        return Ok(false);
    };
    if e.status != Status::SameCompanySyntheticRows || !matches!(period, "W" | "M" | "Y") {
        return Ok(false);
    }
    let Some(time) = chrono::DateTime::from_timestamp(c.ts, 0) else {
        return Ok(false);
    };
    let date = time.date_naive();
    if Some(date) < e.quarantine_from || Some(date) > e.quarantine_to {
        return Ok(false);
    }
    for rule in &e.rules {
        if let Rule::NonTradingPeriodLabel { known_closed_dates } = rule {
            // Bounded US regular-session rule. D real rows never take this path.
            if known_closed_dates.contains(&date) || date.weekday().number_from_monday() >= 6 {
                return Ok(true);
            }
            let calendar = crate::data_integrity_ledger::cached_market_calendar(root)?;
            let label = date.format("%Y%m%d").to_string();
            let axis = calendar
                .entries
                .iter()
                .filter(|d| d.market == "us" && d.venue == "regular");
            if let Some(day) = axis.clone().find(|d| d.date == label) {
                use crate::data_integrity_ledger::CalendarState;
                return match day.state {
                    CalendarState::ConfirmedClosed => Ok(true),
                    CalendarState::ConfirmedOpen => Ok(false),
                    _ => anyhow::bail!("ticker identity label calendar unverified: {label}"),
                };
            }
            // Preserve the existing before-coverage contract. Only approved
            // closure facts/weekends above can remove a pre-coverage label.
            if axis
                .clone()
                .map(|d| d.date.as_str())
                .min()
                .is_some_and(|start| label.as_str() < start)
            {
                return Ok(false);
            }
            anyhow::bail!("ticker identity label calendar absent: {label}");
        }
    }
    Ok(false)
}

pub(crate) fn filter(root: &str, coordinate: &str, candles: &[Candle]) -> Result<Vec<Candle>> {
    let gate = CoordinateGate::prepare(root, coordinate)?;
    let mut kept = Vec::with_capacity(candles.len());
    for c in candles {
        if !gate.excluded(c)? {
            kept.push(*c);
        }
    }
    if kept.len() != candles.len() {
        tracing::warn!(coordinate, rejected_rows=candles.len()-kept.len(),
            revision=%registry().revision, reason="ticker_identity_boundary", "provider rows excluded");
    }
    Ok(kept)
}

pub(crate) fn annotation(symbol: &str) -> serde_json::Value {
    entry(symbol)
        .map(|e| {
            serde_json::json!({"status":e.status,
        "exchange":e.exchange,"cik":e.cik,"series_id":e.series_id,
        "valid_from":e.valid_from,"checked_on":e.checked_on,
        "registry_revision":registry().revision})
        })
        .unwrap_or(serde_json::Value::Null)
}

pub(crate) fn summary() -> serde_json::Value {
    serde_json::json!({"registry_revision":registry().revision,
        "identity_unverified":registry().entries.iter()
            .filter(|e| e.status == Status::IdentityUnverified).map(|e| &e.symbol).collect::<Vec<_>>()})
}

/// 캠페인 계획 때 1회 원자적으로 쓰는 미장 식별 진단(거래소 불일치·미해석).
pub(crate) fn publish_identity_diagnostics(data_root: &str, bytes: &[u8]) -> Result<()> {
    storage::publish(
        &coords::identity_dir(data_root).join("exchange-mismatch-diagnostics.json"),
        bytes,
        None,
    )
}

/// §2-1/§3-2 SEC snapshot reconciliation. Only the writable `by-id` layout is
/// touched: an unmigrated legacy store returns zero changes instead of
/// auto-initializing a second layout. All record edits (adds, metadata
/// backfill, conflict marks) are committed as one atomic `identity-map.json`
/// replacement; a pure observation-timestamp refresh never bumps `revision`.
pub(crate) fn reconcile_sec_snapshot(
    data_root: &str,
    snapshot: &sec_sync::SecTickerSnapshot,
    observed_at: chrono::DateTime<chrono::Utc>,
) -> Result<SecReconcileSummary> {
    if !matches!(coords::detect_layout(data_root)?, coords::UsStoreLayout::ByIdV1 { .. }) {
        return Ok(SecReconcileSummary::default());
    }
    let observations = sec_sync::sec_observations(data_root, snapshot)?;
    let store = IdentityMapStore::new(&coords::identity_dir(data_root));
    let retirable = find_retirable_unexchanged_fund_conflicts(data_root, &store)?;
    let retirable_same_cik_phantoms =
        find_retirable_same_cik_post_form25_phantoms(data_root, &store)?;
    let outcome = store.reconcile_sec_with_retirements(
        &observations,
        observed_at,
        &retirable,
        &retirable_same_cik_phantoms,
    )?;
    let mut summary = outcome.summary;
    for key in &outcome.conflicted_keys {
        summary.demoted_dates += coords::demote_conflicted_key(data_root, key)?;
    }
    Ok(summary)
}

/// Identify existing `OverlappingAliasConflict` provisional fund records that
/// hold zero candle files on disk across all timeframes, so `reconcile_sec`
/// may safely retire them if an exchange-listed operating company uniquely owns
/// `(symbol, exchange)` in `company_tickers_exchange.json`.
fn find_retirable_unexchanged_fund_conflicts(
    data_root: &str,
    store: &IdentityMapStore,
) -> Result<std::collections::HashSet<UsSecurityKey>> {
    let map = store.load()?;
    let mut retirable = std::collections::HashSet::new();
    for record in map.records() {
        if record.conflict_state != identity_map::ConflictState::OverlappingAliasConflict
            || record.series_id.is_none()
            || record.grade != identity_map::AttributionGrade::ProvisionalUnverified
            || record.valid_from.is_some()
            || record.valid_to.is_some()
            || !record.evidence_urls.is_empty()
            || !record.aliases().is_empty()
        {
            continue;
        }
        if coords::by_id_coordinates_for_key(data_root, record.security_key())?.is_empty() {
            retirable.insert(record.security_key().clone());
        }
    }
    Ok(retirable)
}

/// Identify existing `OverlappingAliasConflict` provisional equity phantom
/// records (`g-002` style) that hold zero candle files on disk across all
/// timeframes, so `reconcile_sec` may safely retire them when a closed same-CIK
/// `FinalProven` `Form25Rule10d` sibling exists on the same `(symbol, exchange)`
/// and SEC does not actively confirm that exchange.
fn find_retirable_same_cik_post_form25_phantoms(
    data_root: &str,
    store: &IdentityMapStore,
) -> Result<std::collections::HashSet<UsSecurityKey>> {
    let map = store.load()?;
    let mut retirable = std::collections::HashSet::new();
    for record in map.records() {
        if record.conflict_state != identity_map::ConflictState::OverlappingAliasConflict
            || record.series_id.is_some()
            || record.grade != identity_map::AttributionGrade::ProvisionalUnverified
            || record.valid_from.is_some()
            || record.valid_to.is_some()
            || !record.evidence_urls.is_empty()
            || !record.aliases().is_empty()
            || record.cik.is_none()
        {
            continue;
        }
        if coords::by_id_coordinates_for_key(data_root, record.security_key())?.is_empty() {
            retirable.insert(record.security_key().clone());
        }
    }
    Ok(retirable)
}

#[cfg(test)]
pub(crate) mod tests;

/// WAL receives the complete canonical image. Retire former-security dates
/// from the projection too; keep unrelated expected/missing dates intact.
#[cfg(test)]
pub(crate) fn retain_projected_date(
    root: &str,
    coordinate: &str,
    date: &str,
    present: bool,
    observed_rows: usize,
) -> Result<bool> {
    let map = match coords::parse_us_coordinate(coordinate) {
        Some(ParsedUsCoordinate::ById { .. }) => {
            Some(IdentityMapStore::new(&coords::identity_dir(root)).load()?)
        }
        _ => None,
    };
    retain_projected_date_with(map.as_ref(), coordinate, date, present, observed_rows)
}

/// 이미 읽은 map 을 재사용하는 변형 — 완료 원장 투영은 날짜마다 이 함수를
/// 부르므로 호출자가 map 을 한 번만 읽는다.
pub(crate) fn retain_projected_date_with(
    map: Option<&identity_map::IdentityMap>,
    coordinate: &str,
    date: &str,
    present: bool,
    observed_rows: usize,
) -> Result<bool> {
    if let Some(ParsedUsCoordinate::ById {
        period: _,
        security_key,
    }) = coords::parse_us_coordinate(coordinate)
    {
        let map = map.context(coords::MAP_UNAVAILABLE)?;
        let record = map
            .record(&security_key)
            .with_context(|| format!("{}: {security_key:?}", coords::MAP_UNAVAILABLE))?;
        if record.conflict_state != identity_map::ConflictState::None {
            return Ok(true);
        }
        let Ok(date) = NaiveDate::parse_from_str(date, "%Y%m%d") else {
            return Ok(true);
        };
        if !record.rules.is_empty() {
            return Ok(present
                || observed_rows == 0
                || Some(date) < record.quarantine_from
                || Some(date) > record.quarantine_to);
        }
        Ok(record.effective_lower_bound().is_none_or(|from| date >= from)
            && record.valid_to.is_none_or(|to| date <= to))
    } else {
        Ok(legacy_retain_projected_date(coordinate, date, present, observed_rows))
    }
}

fn legacy_retain_projected_date(
    coordinate: &str,
    date: &str,
    present: bool,
    observed_rows: usize,
) -> bool {
    let Some(tail) = coordinate.strip_prefix("candle-store/us/") else {
        return true;
    };
    let Some((_, symbol)) = tail.split_once('/') else {
        return true;
    };
    let Some(e) = entry(symbol.trim_end_matches(".csv")) else {
        return true;
    };
    let Ok(date) = NaiveDate::parse_from_str(date, "%Y%m%d") else {
        return true;
    };
    match e.status {
        Status::ReuseConfirmed => Some(date) >= e.valid_from,
        Status::SameCompanySyntheticRows => {
            present
                || observed_rows == 0
                || Some(date) < e.quarantine_from
                || Some(date) > e.quarantine_to
        }
        Status::IdentityUnverified | Status::SameCompanyVerified => true,
    }
}
