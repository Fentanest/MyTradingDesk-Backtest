//! B#33(b) single US coordinate resolver and the §3-1 eight-case table.
//!
//! This module owns the on-disk layout decision (`us_by_id_v1` marker versus
//! the pre-migration legacy layout), the shared `by-id` coordinate helpers and
//! the single point where a ticker request becomes one immutable
//! `security_key` plus an effective date window. It never guesses: a missing or
//! corrupt map, a straddled lifecycle, an ambiguous same-symbol exchange or a
//! pending conflict all fail closed.

use super::identity_map::{
    AttributionGrade, ConflictState, IdentityMap, IdentityMapStore, IdentityRecord,
};
use super::security_key::UsSecurityKey;
use super::storage;
use super::Status;
use crate::candle::Candle;
use anyhow::{bail, ensure, Context, Result};
use chrono::{Datelike, Days, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const LAYOUT_MARKER: &str = "us_by_id_v1";
pub(crate) const LAYOUT_MARKER_FILE: &str = ".layout-marker.json";
pub(crate) const IDENTITY_DIR: &str = "shared/us-identity";
pub(crate) const LAYOUT_CORRUPT: &str = "us_identity_layout_corrupt";
pub(crate) const MIGRATION_REQUIRED: &str = "us_identity_migration_required";
pub(crate) const MAP_UNAVAILABLE: &str = "us_identity_map_unavailable";

/// `{data_root}/shared/us-identity`, the directory holding `identity-map.json`.
pub(crate) fn identity_dir(data_root: &str) -> PathBuf {
    Path::new(data_root).join(IDENTITY_DIR)
}

/// `{data_root}/candle-store/us/.layout-marker.json`.
pub(crate) fn layout_marker_path(data_root: &str) -> PathBuf {
    Path::new(data_root)
        .join("candle-store/us")
        .join(LAYOUT_MARKER_FILE)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LayoutMarker {
    schema_version: u32,
    layout_marker: String,
    active_generation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UsStoreLayout {
    Empty,
    LegacyV0,
    ByIdV1 { active_generation: String },
}

/// Read the layout marker, or infer the pre-migration layout from legacy CSVs.
/// A marker that exists but cannot be trusted is never downgraded to legacy.
pub(crate) fn detect_layout(data_root: &str) -> Result<UsStoreLayout> {
    let marker = layout_marker_path(data_root);
    match fs::read(&marker) {
        Ok(bytes) => {
            let parsed: LayoutMarker = serde_json::from_slice(&bytes)
                .with_context(|| format!("{LAYOUT_CORRUPT}: {}", marker.display()))?;
            ensure!(
                parsed.schema_version == 1
                    && parsed.layout_marker == LAYOUT_MARKER
                    && !parsed.active_generation.trim().is_empty(),
                "{LAYOUT_CORRUPT}: {}", marker.display()
            );
            Ok(UsStoreLayout::ByIdV1 {
                active_generation: parsed.active_generation,
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if legacy_csv_exists(data_root)? {
                Ok(UsStoreLayout::LegacyV0)
            } else {
                Ok(UsStoreLayout::Empty)
            }
        }
        Err(error) => {
            Err(error).with_context(|| format!("{LAYOUT_CORRUPT}: {}", marker.display()))
        }
    }
}

fn legacy_csv_exists(data_root: &str) -> Result<bool> {
    let us = Path::new(data_root).join("candle-store/us");
    let entries = match fs::read_dir(&us) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(error).with_context(|| format!("{LAYOUT_CORRUPT}: {}", us.display()))
        }
    };
    for entry in entries {
        let entry = entry.with_context(|| format!("{LAYOUT_CORRUPT}: {}", us.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "by-id" || name.starts_with('.') {
            continue;
        }
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let inner = match fs::read_dir(entry.path()) {
            Ok(inner) => inner,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("{LAYOUT_CORRUPT}: {}", entry.path().display())
                })
            }
        };
        for file in inner {
            let file = file
                .with_context(|| format!("{LAYOUT_CORRUPT}: {}", entry.path().display()))?;
            if file
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Initialize the `by-id` layout only over an empty legacy store. Unmigrated
/// legacy CSVs forbid any automatic initialization or double write.
pub(crate) fn initialize_by_id_layout(
    data_root: &str,
    active_generation: &str,
) -> Result<IdentityMap> {
    ensure!(
        !active_generation.trim().is_empty(),
        "{LAYOUT_CORRUPT}: empty active generation"
    );
    let store = IdentityMapStore::new(&identity_dir(data_root));
    match detect_layout(data_root)? {
        UsStoreLayout::LegacyV0 => bail!("{MIGRATION_REQUIRED}"),
        UsStoreLayout::ByIdV1 { .. } => store.load(),
        UsStoreLayout::Empty => {
            let map = store.initialize_from_registry()?;
            let marker = LayoutMarker {
                schema_version: 1,
                layout_marker: LAYOUT_MARKER.into(),
                active_generation: active_generation.into(),
            };
            let marker_path = layout_marker_path(data_root);
            crate::backfill_util::create_parent(&marker_path)?;
            storage::publish(&marker_path, &serde_json::to_vec(&marker)?, None)?;
            Ok(map)
        }
    }
}

pub(crate) fn valid_period(period: &str) -> bool {
    matches!(period, "D" | "W" | "M" | "Y")
        || crate::candle_store::minute_ncnt(period).is_some()
}

fn ensure_period(period: &str) -> Result<()> {
    ensure!(valid_period(period), "invalid US period coordinate: {period}");
    Ok(())
}

/// Physical store reference `candle-store/us/by-id/{period}/{security_key}.csv`.
pub(crate) fn by_id_store_ref(period: &str, key: &UsSecurityKey) -> Result<String> {
    ensure_period(period)?;
    Ok(format!(
        "candle-store/us/by-id/{period}/{}.csv",
        key.as_str()
    ))
}

pub(crate) fn by_id_csv_path(
    data_root: &str,
    period: &str,
    key: &UsSecurityKey,
) -> Result<PathBuf> {
    Ok(Path::new(data_root).join(by_id_store_ref(period, key)?))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ParsedUsCoordinate {
    ById {
        period: String,
        security_key: UsSecurityKey,
    },
    Legacy {
        period: String,
        symbol: String,
    },
}

/// Parse a US store coordinate. Anything outside the two US layouts (domestic,
/// index, path escape, invalid key grammar) yields `None`.
pub(crate) fn parse_us_coordinate(coordinate: &str) -> Option<ParsedUsCoordinate> {
    let parts: Vec<&str> = coordinate.split('/').collect();
    match parts.as_slice() {
        ["candle-store", "us", "by-id", period, file] if valid_period(period) => {
            let stem = file.strip_suffix(".csv")?;
            Some(ParsedUsCoordinate::ById {
                period: (*period).into(),
                security_key: stem.parse().ok()?,
            })
        }
        ["candle-store", "us", period, file] if *period != "by-id" && valid_period(period) => {
            let symbol = file.strip_suffix(".csv")?;
            if crate::us_candle_store::normalize_symbol(symbol).as_deref() != Some(symbol) {
                return None;
            }
            Some(ParsedUsCoordinate::Legacy {
                period: (*period).into(),
                symbol: symbol.into(),
            })
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResolveWarning {
    ProvisionalUnverified,
    LifecycleClipped,
    HistoricalLifecycleSelected,
    DelistedBeforeEndDate,
}

impl ResolveWarning {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::ProvisionalUnverified => "us_identity_provisional_unverified",
            Self::LifecycleClipped => "us_ticker_lifecycle_clipped",
            Self::HistoricalLifecycleSelected => "us_historical_ticker_lifecycle_selected",
            Self::DelistedBeforeEndDate => "us_ticker_delisted_before_end_date",
        }
    }
}

/// One resolved US request. Consumers read `record`, the effective window and
/// the warnings; the record keeps provenance metadata (quarantine/rules).
#[derive(Clone, Debug)]
pub(crate) struct ResolvedUsCoordinate {
    pub record: IdentityRecord,
    pub requested_symbol: String,
    pub identity_map_revision: u64,
    pub effective_start: NaiveDate,
    pub effective_end: NaiveDate,
    pub warnings: Vec<ResolveWarning>,
    pub prior_lifecycle_registered: bool,
}

impl ResolvedUsCoordinate {
    pub(crate) fn security_key(&self) -> &UsSecurityKey {
        self.record.security_key()
    }

    pub(crate) fn grade(&self) -> AttributionGrade {
        self.record.grade
    }
}

/// Fail-closed resolver error. `code()` is the exact consumer-facing token.
#[derive(Debug)]
pub(crate) struct ResolveError {
    code: String,
    detail: String,
}

impl ResolveError {
    fn new(code: impl Into<String>, detail: impl std::fmt::Display) -> Self {
        Self {
            code: code.into(),
            detail: detail.to_string(),
        }
    }

    fn unavailable(kind: &str) -> Self {
        Self::new(
            format!("historical_data_unavailable: {kind}"),
            kind.to_owned(),
        )
    }

    pub(crate) fn code(&self) -> &str {
        &self.code
    }
}

impl std::fmt::Display for ResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.code)
    }
}

impl std::error::Error for ResolveError {}

fn conflict_code(state: ConflictState) -> &'static str {
    match state {
        ConflictState::PendingBoundaryVerification => "pending_boundary_verification",
        ConflictState::OverlappingAliasConflict => "overlapping_alias_conflict",
        ConflictState::SameCikSecurityAmbiguous => "same_cik_security_ambiguous",
        ConflictState::None => "none",
    }
}

/// Load the map and resolve a symbol request at once. Map absence/corruption is
/// reported as `us_identity_map_unavailable`; every other refusal uses the
/// `historical_data_unavailable: {reason}` contract.
pub(crate) fn resolve_us_coordinate(
    data_root: &str,
    symbol: &str,
    exchange_hint: Option<&str>,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<ResolvedUsCoordinate, ResolveError> {
    if start_date > end_date {
        return Err(ResolveError::new(
            "historical_data_unavailable: invalid_date_range",
            format!("{start_date} > {end_date}"),
        ));
    }
    let map = IdentityMapStore::new(&identity_dir(data_root))
        .load()
        .map_err(|error| ResolveError::new(MAP_UNAVAILABLE, error))?;
    resolve_in_map(&map, symbol, exchange_hint, start_date, end_date)
}

/// Symbol matches the primary `(symbol, exchange)` or any proven alias.
fn record_matches(record: &IdentityRecord, symbol: &str, exchange_hint: Option<&str>) -> bool {
    let exchange_ok = |exchange: &str| exchange_hint.is_none_or(|hint| hint == exchange);
    (record.symbol == symbol && exchange_ok(&record.exchange))
        || record
            .aliases()
            .iter()
            .any(|alias| alias.symbol == symbol && exchange_ok(&alias.exchange))
}

fn active_at_end(record: &IdentityRecord, end: NaiveDate) -> bool {
    record.valid_from.is_none_or(|from| from <= end)
        && record.valid_to.is_none_or(|to| to >= end)
}

fn is_synthetic(record: &IdentityRecord) -> bool {
    !record.rules.is_empty()
        || matches!(
            record.registry_status(),
            Some(Status::SameCompanySyntheticRows)
        )
}

/// §3-1 complete eight-case table over an already validated map.
pub(crate) fn resolve_in_map(
    map: &IdentityMap,
    symbol: &str,
    exchange_hint: Option<&str>,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<ResolvedUsCoordinate, ResolveError> {
    if start_date > end_date {
        return Err(ResolveError::new(
            "historical_data_unavailable: invalid_date_range",
            format!("{start_date} > {end_date}"),
        ));
    }
    let Some(symbol) = crate::us_candle_store::normalize_symbol(symbol) else {
        return Err(ResolveError::unavailable("invalid_symbol"));
    };
    let candidates: Vec<&IdentityRecord> = map
        .records()
        .iter()
        .filter(|record| record_matches(record, &symbol, exchange_hint))
        .collect();
    if candidates.is_empty() {
        return Err(ResolveError::unavailable("no_active_ticker_lifecycle"));
    }
    // Case 5: any pending/overlapping/ambiguous candidate blocks the request.
    for record in &candidates {
        if record.conflict_state != ConflictState::None {
            return Err(ResolveError::unavailable(conflict_code(
                record.conflict_state,
            )));
        }
    }
    // Two distinct security keys that are simultaneously valid inside the
    // request are never guessed, whether or not an exchange hint was supplied.
    // Non-overlapping registered lives (case 2a) are resolved below instead.
    let spans: Vec<(NaiveDate, NaiveDate, &str)> = candidates
        .iter()
        .map(|record| {
            (
                record.valid_from.unwrap_or(NaiveDate::MIN),
                record.valid_to.unwrap_or(NaiveDate::MAX),
                record.security_key().as_str(),
            )
        })
        .collect();
    for (index, left) in spans.iter().enumerate() {
        for right in &spans[index + 1..] {
            if left.2 == right.2 {
                continue;
            }
            let low = left.0.max(right.0).max(start_date);
            let high = left.1.min(right.1).min(end_date);
            if low <= high {
                return Err(ResolveError::unavailable(
                    "same_symbol_exchange_ambiguous",
                ));
            }
        }
    }

    let revision = map.revision();
    let resolve = |record: &IdentityRecord,
                   effective_start: NaiveDate,
                   effective_end: NaiveDate,
                   warnings: Vec<ResolveWarning>,
                   prior_lifecycle_registered: bool| ResolvedUsCoordinate {
        record: record.clone(),
        requested_symbol: symbol.clone(),
        identity_map_revision: revision,
        effective_start,
        effective_end,
        warnings,
        prior_lifecycle_registered,
    };
    let provisional = |record: &IdentityRecord| {
        if is_synthetic(record) || record.grade == AttributionGrade::FinalProven {
            Vec::new()
        } else {
            vec![ResolveWarning::ProvisionalUnverified]
        }
    };

    // Every record is one interval [valid_from or MIN, valid_to or MAX]; a
    // missing start must never hide a proven end or a following life.
    if let Some(active) = candidates
        .iter()
        .copied()
        .find(|record| active_at_end(record, end_date))
    {
        let successor = candidates.iter().any(|record| {
            record
                .valid_from
                .is_some_and(|other| active.valid_to.is_some_and(|to| other > to))
        });
        let closed_history = active.valid_to.is_some() && successor;
        let Some(from) = active.valid_from else {
            // Cases 0a/0b/0c: no proven start. A proven close plus a follow-on
            // life is still a selected historical (closed) lifecycle.
            if closed_history {
                return Ok(resolve(
                    active,
                    start_date,
                    end_date,
                    vec![ResolveWarning::HistoricalLifecycleSelected],
                    false,
                ));
            }
            return Ok(resolve(active, start_date, end_date, provisional(active), false));
        };
        if start_date >= from {
            if closed_history {
                // Case 3: request lies wholly inside a registered closed life.
                return Ok(resolve(
                    active,
                    start_date.max(from),
                    end_date,
                    vec![ResolveWarning::HistoricalLifecycleSelected],
                    false,
                ));
            }
            // Case 1: request covered by one proven life.
            return Ok(resolve(active, start_date, end_date, Vec::new(), false));
        }
        // Case 2a/2b: request starts before the active life begins.
        let prior_registered = candidates.iter().any(|record| {
            record.valid_from.is_none_or(|other| other < from)
                && record
                    .valid_to
                    .is_some_and(|to| to >= start_date && to < from)
        });
        let mut warnings = vec![ResolveWarning::LifecycleClipped];
        if closed_history {
            warnings.push(ResolveWarning::HistoricalLifecycleSelected);
        }
        return Ok(resolve(active, from, end_date, warnings, prior_registered));
    }

    // No life is active at end_date.
    if candidates
        .iter()
        .all(|record| record.valid_from.is_some_and(|from| from > end_date))
    {
        // Case 2b listing-before: fail closed, never extend history backwards.
        return Err(ResolveError::unavailable(
            "prior_ticker_lifecycle_unregistered",
        ));
    }
    // Case 4: the last registered life closed before end_date. A missing start
    // still bounds the end; never return a delisted life beyond valid_to.
    let Some(old) = candidates
        .iter()
        .copied()
        .filter(|record| record.valid_from.is_none_or(|from| from <= end_date))
        .max_by_key(|record| (record.valid_to, record.valid_from))
    else {
        return Err(ResolveError::unavailable("no_active_ticker_lifecycle"));
    };
    let Some(to) = old.valid_to else {
        return Err(ResolveError::unavailable("no_active_ticker_lifecycle"));
    };
    let from = old.valid_from.unwrap_or(NaiveDate::MIN);
    if start_date <= to {
        let mut warnings = vec![ResolveWarning::DelistedBeforeEndDate];
        warnings.extend(provisional(old));
        return Ok(resolve(old, start_date.max(from), to, warnings, false));
    }
    Err(ResolveError::unavailable("no_active_ticker_lifecycle"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowAttribution {
    Keep,
    Quarantine(QuarantineReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuarantineReason {
    OutsideProvenLifecycle,
    PriorLifecycleUnregisteredQuarantined,
    PostDelistingGap,
    BoundaryStraddlingPeriodBar,
    SyntheticFlatZeroVolume,
    SyntheticNonTradingPeriodLabel,
    ConflictPendingQuarantined,
}

impl QuarantineReason {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::OutsideProvenLifecycle => "outside_proven_lifecycle",
            Self::PriorLifecycleUnregisteredQuarantined => {
                "prior_lifecycle_unregistered_quarantined"
            }
            Self::PostDelistingGap => "post_delisting_gap",
            Self::BoundaryStraddlingPeriodBar => "boundary_straddling_period_bar",
            Self::SyntheticFlatZeroVolume => "synthetic_flat_zero_volume",
            Self::SyntheticNonTradingPeriodLabel => "non_trading_period_label",
            Self::ConflictPendingQuarantined => "conflict_pending_quarantined",
        }
    }
}

fn candle_date(period: &str, ts: i64) -> Option<NaiveDate> {
    let time = chrono::DateTime::from_timestamp(ts, 0)?;
    Some(if crate::candle_store::minute_ncnt(period).is_some() {
        use chrono::TimeZone;
        chrono_tz::America::New_York
            .timestamp_opt(time.timestamp(), 0)
            .single()?
            .date_naive()
    } else {
        // Daily and W/M/Y labels are UTC dates (project-contracts rule 13).
        time.date_naive()
    })
}

fn period_bucket(period: &str, date: NaiveDate) -> (NaiveDate, NaiveDate) {
    match period {
        "W" => {
            let offset = date.weekday().num_days_from_monday() as u64;
            let monday = date - Days::new(offset);
            (monday, monday + Days::new(6))
        }
        "M" => {
            let first = NaiveDate::from_ymd_opt(date.year(), date.month(), 1).expect("month start");
            let next = if date.month() == 12 {
                NaiveDate::from_ymd_opt(date.year() + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 1)
            }
            .expect("next month");
            (first, next - Days::new(1))
        }
        "Y" => (
            NaiveDate::from_ymd_opt(date.year(), 1, 1).expect("year start"),
            NaiveDate::from_ymd_opt(date.year(), 12, 31).expect("year end"),
        ),
        _ => (date, date),
    }
}

fn rule_matches(record: &IdentityRecord, candle: &Candle) -> bool {
    record.rules.iter().any(|rule| match rule {
        super::Rule::FlatOhlcZeroVolume => candle.volume == 0.0,
        super::Rule::NonTradingPeriodLabel { .. } => false,
    }) && candle.open == candle.high
        && candle.high == candle.low
        && candle.low == candle.close
}

fn nontrading_label(
    root: &str,
    record: &IdentityRecord,
    date: NaiveDate,
) -> Result<Option<bool>> {
    for rule in &record.rules {
        if let super::Rule::NonTradingPeriodLabel { known_closed_dates } = rule {
            if known_closed_dates.contains(&date)
                || date.weekday() == Weekday::Sat
                || date.weekday() == Weekday::Sun
            {
                return Ok(Some(true));
            }
            let calendar = crate::data_integrity_ledger::cached_market_calendar(root)?;
            let label = date.format("%Y%m%d").to_string();
            let axis = calendar
                .entries
                .iter()
                .filter(|day| day.market == "us" && day.venue == "regular");
            if let Some(day) = axis.clone().find(|day| day.date == label) {
                use crate::data_integrity_ledger::CalendarState;
                return match day.state {
                    CalendarState::ConfirmedClosed => Ok(Some(true)),
                    CalendarState::ConfirmedOpen => Ok(Some(false)),
                    _ => bail!("ticker identity label calendar unverified: {label}"),
                };
            }
            if axis
                .clone()
                .map(|day| day.date.as_str())
                .min()
                .is_some_and(|start| label.as_str() < start)
            {
                return Ok(Some(false));
            }
            bail!("ticker identity label calendar absent: {label}");
        }
    }
    Ok(None)
}

/// Write and read share this row attribution. Minute rows use the ET date;
/// daily and W/M/Y rows use the UTC label. A W/M/Y bucket that only partially
/// intersects a proven boundary is quarantined rather than guessed.
pub(crate) fn classify_row_for_record(
    root: &str,
    record: &IdentityRecord,
    period: &str,
    candle: &Candle,
) -> Result<RowAttribution> {
    use RowAttribution::{Keep, Quarantine};
    if record.conflict_state != ConflictState::None {
        return Ok(Quarantine(QuarantineReason::ConflictPendingQuarantined));
    }
    let Some(date) = candle_date(period, candle.ts) else {
        return Ok(Quarantine(QuarantineReason::OutsideProvenLifecycle));
    };
    let (bucket_start, bucket_end) = period_bucket(period, date);
    let period_bar = matches!(period, "W" | "M" | "Y");

    if is_synthetic(record) {
        // §3-1 0c preserves TR-1 exactly: normal rows inside the quarantine
        // interval and FLAT V0 rows outside it are retained.
        let inside = record
            .quarantine_from
            .is_some_and(|from| date >= from)
            && record.quarantine_to.is_some_and(|to| date <= to);
        if !inside {
            return Ok(Keep);
        }
        if rule_matches(record, candle) {
            return Ok(Quarantine(QuarantineReason::SyntheticFlatZeroVolume));
        }
        if period_bar && nontrading_label(root, record, date)? == Some(true) {
            return Ok(Quarantine(QuarantineReason::SyntheticNonTradingPeriodLabel));
        }
        return Ok(Keep);
    }

    if let Some(from) = record.valid_from {
        if period_bar {
            if bucket_end < from {
                return Ok(Quarantine(if record.valid_to.is_none() {
                    QuarantineReason::PriorLifecycleUnregisteredQuarantined
                } else {
                    QuarantineReason::OutsideProvenLifecycle
                }));
            }
            if bucket_start < from && from <= bucket_end {
                return Ok(Quarantine(QuarantineReason::BoundaryStraddlingPeriodBar));
            }
        } else if date < from {
            return Ok(Quarantine(if record.valid_to.is_none() {
                QuarantineReason::PriorLifecycleUnregisteredQuarantined
            } else {
                QuarantineReason::OutsideProvenLifecycle
            }));
        }
    }
    // A proven end bounds rows even when the start is unknown.
    if let Some(to) = record.valid_to {
        if period_bar {
            if bucket_start > to {
                return Ok(Quarantine(QuarantineReason::PostDelistingGap));
            }
            if bucket_start <= to && to < bucket_end {
                return Ok(Quarantine(QuarantineReason::BoundaryStraddlingPeriodBar));
            }
        } else if date > to {
            return Ok(Quarantine(QuarantineReason::PostDelistingGap));
        }
    }
    Ok(Keep)
}

#[cfg(test)]
#[path = "coords/tests.rs"]
mod tests;
