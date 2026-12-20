//! BT #150: adjusted-price basis-change detection consumed by the ingestion
//! summary and both backtest engines. The active predicate is intentionally
//! shared here instead of being duplicated by market-specific readers.
use crate::candle_store::{UpdateCoordinateState, UpdateCoverageState, UpdateExecutionState};
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BasisChange {
    pub detected_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_bucket: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_kind: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BasisChangeDetail {
    pub reference_bucket: Option<String>,
    pub ratio: Option<f64>,
    pub issue_kind: Option<String>,
}

#[derive(Debug)]
pub(crate) struct BasisMismatch {
    message: String,
    detail: BasisChangeDetail,
}

impl std::fmt::Display for BasisMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BasisMismatch {}

impl BasisMismatch {
    pub(crate) fn detail(&self) -> &BasisChangeDetail {
        &self.detail
    }
}

pub(crate) fn ratio(old_close: Option<f64>, new_close: Option<f64>) -> Option<f64> {
    let (old, new) = (old_close?, new_close?);
    if !(old.is_finite() && new.is_finite() && old > 0.0 && new > 0.0) {
        return None;
    }
    let value = ((new / old) * 10_000.0).round() / 10_000.0;
    value.is_finite().then_some(value)
}

/// Typed basis mismatch keeps the existing Display text while carrying the
/// overlap summary for checkpoint persistence.
pub(crate) fn mismatch(
    message: impl Into<String>,
    reference_bucket: Option<String>,
    old_close: Option<f64>,
    new_close: Option<f64>,
) -> anyhow::Error {
    let message = message.into();
    let issue_kind = basis_issue_kind(&message).to_string();
    anyhow::Error::new(BasisMismatch {
        message,
        detail: BasisChangeDetail {
            reference_bucket,
            ratio: ratio(old_close, new_close),
            issue_kind: Some(issue_kind),
        },
    })
}

pub(crate) fn basis_issue_kind(message: &str) -> &'static str {
    if message.contains("LS 마지막 기간 봉 확정 미확인") {
        "ls_period_unconfirmed"
    } else if message.contains("scale mismatch") {
        "kis_scale_mismatch"
    } else {
        "basis_other"
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ActiveBasisChange {
    pub market: String,
    pub venue: String,
    pub symbol: String,
    pub period: String,
    pub detected_at: String,
    pub issue_kind: String,
    pub reference_bucket: Option<String>,
    pub ratio: Option<f64>,
    pub receiving: bool,
    pub auto_reimport: Option<String>,
}

/// An active basis mismatch is still unresolved: the failure was isolated,
/// coverage is not complete, and no successful settlement resolved it. This
/// includes period-reset receiving states because reset_checkpoints preserves
/// `basis_change` until full reception completes.
pub(crate) fn active(state: &UpdateCoordinateState) -> bool {
    let has_basis =
        state.basis_change.is_some() || state.last_error_class == "basis_mismatch";
    has_basis
        && state.was_isolated
        && !state.coverage_state.is_complete()
        && state.resolved_at.is_none()
}

/// D548 automatic reimport is limited to daily price-overlap holds. Non-price
/// basis holds (`existing basis unproved`, LS recovery basis differs, period
/// unconfirmed) carry no old/new close ratio and stay on the manual list only.
/// Pre-12/15 records can lack the ratio/bucket detail; they qualify only when
/// the persisted failure reason classifies as a scale mismatch.
pub(crate) fn price_mismatch(state: &UpdateCoordinateState) -> bool {
    if !active(state) || state.timeframe != "D" {
        return false;
    }
    if state
        .basis_change
        .as_ref()
        .and_then(|basis| basis.issue_kind.as_deref())
        == Some("ls_period_unconfirmed")
    {
        return false;
    }
    if state.basis_change.as_ref().is_some_and(|basis| {
        basis.ratio.is_some() && basis.reference_bucket.is_some()
    }) {
        return true;
    }
    basis_issue_kind(&state.last_error) == "kis_scale_mismatch"
}

fn storage_venue(state: &UpdateCoordinateState) -> String {
    if state.market.eq_ignore_ascii_case("us") {
        return "us".to_string();
    }
    match state.venue.as_str() {
        "nxt" => "nxt".to_string(),
        "unified" => "unified".to_string(),
        _ => "krx".to_string(),
    }
}

fn normalized_symbol(state: &UpdateCoordinateState) -> String {
    if state.market.eq_ignore_ascii_case("us") {
        state.symbol.to_ascii_uppercase()
    } else {
        state.symbol.clone()
    }
}

fn detected_at(state: &UpdateCoordinateState) -> String {
    if let Some(value) = state
        .basis_change
        .as_ref()
        .map(|basis| basis.detected_at.as_str())
        .filter(|value| !value.is_empty())
    {
        return value.to_string();
    }
    if !state.last_seen_at.is_empty() {
        return state.last_seen_at.clone();
    }
    state.first_seen_at.clone()
}

pub(crate) fn active_change(state: &UpdateCoordinateState) -> Option<ActiveBasisChange> {
    if !active(state) || !warning_period(&state.timeframe) {
        return None;
    }
    let basis = state.basis_change.as_ref();
    let issue_kind = basis
        .and_then(|item| item.issue_kind.as_deref())
        .filter(|kind| !kind.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| basis_issue_kind(&state.last_error).to_string());
    Some(ActiveBasisChange {
        market: if state.market.eq_ignore_ascii_case("us") {
            "us".to_string()
        } else {
            "kr".to_string()
        },
        venue: storage_venue(state),
        symbol: normalized_symbol(state),
        period: state.timeframe.clone(),
        detected_at: detected_at(state),
        issue_kind,
        reference_bucket: basis.and_then(|item| item.reference_bucket.clone()),
        ratio: basis.and_then(|item| item.ratio),
        receiving: state.last_error_class == "period_reset_receiving",
        auto_reimport: None,
    })
}

/// Shared attempt recording for KR/US update states. Keeps one detected_at and
/// overlap detail across retries and other failures (sticky basis).
pub(crate) fn record_attempt(
    state: &mut UpdateCoordinateState,
    error_class: &str,
    detail: Option<&BasisChangeDetail>,
    now: &str,
) {
    let had_basis_mismatch = state.basis_change.is_some()
        || state.last_error_class == "basis_mismatch";
    if error_class == "basis_mismatch" {
        let previous = state.basis_change.clone();
        let detected_at = previous
            .as_ref()
            .map(|basis| basis.detected_at.clone())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| now.to_string());
        state.basis_change = Some(BasisChange {
            detected_at,
            reference_bucket: detail
                .and_then(|item| item.reference_bucket.clone())
                .or_else(|| previous.as_ref().and_then(|item| item.reference_bucket.clone())),
            ratio: detail
                .and_then(|item| item.ratio)
                .or_else(|| previous.as_ref().and_then(|item| item.ratio)),
            issue_kind: detail
                .and_then(|item| item.issue_kind.clone())
                .or_else(|| previous.as_ref().and_then(|item| item.issue_kind.clone())),
        });
    } else if had_basis_mismatch {
        if state.basis_change.is_none() {
            let detected_at = if state.last_seen_at.is_empty() {
                state.first_seen_at.clone()
            } else {
                state.last_seen_at.clone()
            };
            state.basis_change = Some(BasisChange {
                detected_at,
                ..Default::default()
            });
        }
    } else {
        state.basis_change = None;
    }
}

/// Clear BT #150 pending basis/receiving state from one coordinate record.
pub(crate) fn clear_pending(state: &mut UpdateCoordinateState) -> bool {
    let mut changed = false;
    if state.basis_change.is_some() {
        state.basis_change = None;
        changed = true;
    }
    if matches!(
        state.last_error_class.as_str(),
        "basis_mismatch" | "period_reset_receiving"
    ) {
        state.last_error_class.clear();
        state.last_error.clear();
        changed = true;
    }
    changed
}

/// Both engines expose adjusted-price warnings only for daily-family periods.
pub(crate) fn warning_period(period: &str) -> bool {
    matches!(period, "D" | "W" | "M" | "Y")
}

/// Exact cross-engine warning string. Keep this format in sync with
/// `backtester/lean_backend/basis_changes.py` and
/// `contracts/backtest-basis-change-warning-v1.md`.
pub(crate) fn warning_text(item: &ActiveBasisChange) -> String {
    format!(
        "{} {}: 소급 변경 감지 — 옛 배율 이력 포함 가능 (감지 {}). 다시 받기 전까지 옛 배율 이력이 포함될 수 있습니다.",
        item.symbol, item.period, item.detected_at
    )
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveCoordinateState {
    pub state: UpdateCoordinateState,
    pub security_key: Option<String>,
}

/// Streaming mirror of `UpdateCoordinateState` that intentionally omits the
/// multi-megabyte per-coordinate `kis_pages` journal. Serde ignores unknown
/// fields (including `kis_pages`) through `IgnoredAny` without allocating a
/// DOM subtree; every other state field keeps the exact persisted semantics.
#[derive(Deserialize)]
#[serde(default)]
struct FilteredCoordinateState {
    minute_policy_execution: Option<UpdateExecutionState>,
    commit_intent: Option<String>,
    manual_retry_id: Option<String>,
    last_manual_retry_id: Option<String>,
    manual_retry_ls_budget: u8,
    manual_retry_ls_remaining: Option<u8>,
    manual_retry_kis_remaining: Option<u8>,
    manual_retry_total_remaining: Option<u8>,
    campaign_id: String,
    asset: String,
    market: String,
    venue: String,
    symbol: String,
    timeframe: String,
    bucket_id: String,
    execution_state: UpdateExecutionState,
    coverage_state: UpdateCoverageState,
    provider_bad_rows: Vec<String>,
    provider_gap_unhandled_count: usize,
    provider_gap_excluded_count: usize,
    ls_attempts: u32,
    kis_attempts: u32,
    kis_physical_calls: u32,
    halt: crate::candle_store::halt::Check,
    source: String,
    first_seen_at: String,
    last_seen_at: String,
    next_retry_at: Option<String>,
    last_error_class: String,
    last_error: String,
    proof_ids: Vec<String>,
    resolved_at: Option<String>,
    was_isolated: bool,
    basis_change: Option<BasisChange>,
}

impl Default for FilteredCoordinateState {
    fn default() -> Self {
        // All fields mirror `UpdateCoordinateState` and are defaulted by serde.
        let state = UpdateCoordinateState::default();
        Self {
            minute_policy_execution: state.minute_policy_execution,
            commit_intent: state.commit_intent,
            manual_retry_id: state.manual_retry_id,
            last_manual_retry_id: state.last_manual_retry_id,
            manual_retry_ls_budget: state.manual_retry_ls_budget,
            manual_retry_ls_remaining: state.manual_retry_ls_remaining,
            manual_retry_kis_remaining: state.manual_retry_kis_remaining,
            manual_retry_total_remaining: state.manual_retry_total_remaining,
            campaign_id: state.campaign_id,
            asset: state.asset,
            market: state.market,
            venue: state.venue,
            symbol: state.symbol,
            timeframe: state.timeframe,
            bucket_id: state.bucket_id,
            execution_state: state.execution_state,
            coverage_state: state.coverage_state,
            provider_bad_rows: state.provider_bad_rows,
            provider_gap_unhandled_count: state.provider_gap_unhandled_count,
            provider_gap_excluded_count: state.provider_gap_excluded_count,
            ls_attempts: state.ls_attempts,
            kis_attempts: state.kis_attempts,
            kis_physical_calls: state.kis_physical_calls,
            halt: state.halt,
            source: state.source,
            first_seen_at: state.first_seen_at,
            last_seen_at: state.last_seen_at,
            next_retry_at: state.next_retry_at,
            last_error_class: state.last_error_class,
            last_error: state.last_error,
            proof_ids: state.proof_ids,
            resolved_at: state.resolved_at,
            was_isolated: state.was_isolated,
            basis_change: state.basis_change,
        }
    }
}

impl FilteredCoordinateState {
    fn into_state(self) -> UpdateCoordinateState {
        UpdateCoordinateState {
            minute_policy_execution: self.minute_policy_execution,
            commit_intent: self.commit_intent,
            manual_retry_id: self.manual_retry_id,
            last_manual_retry_id: self.last_manual_retry_id,
            manual_retry_ls_budget: self.manual_retry_ls_budget,
            manual_retry_ls_remaining: self.manual_retry_ls_remaining,
            manual_retry_kis_remaining: self.manual_retry_kis_remaining,
            manual_retry_total_remaining: self.manual_retry_total_remaining,
            campaign_id: self.campaign_id,
            asset: self.asset,
            market: self.market,
            venue: self.venue,
            symbol: self.symbol,
            timeframe: self.timeframe,
            bucket_id: self.bucket_id,
            execution_state: self.execution_state,
            coverage_state: self.coverage_state,
            provider_bad_rows: self.provider_bad_rows,
            provider_gap_unhandled_count: self.provider_gap_unhandled_count,
            provider_gap_excluded_count: self.provider_gap_excluded_count,
            ls_attempts: self.ls_attempts,
            kis_attempts: self.kis_attempts,
            kis_pages: None,
            kis_physical_calls: self.kis_physical_calls,
            halt: self.halt,
            source: self.source,
            first_seen_at: self.first_seen_at,
            last_seen_at: self.last_seen_at,
            next_retry_at: self.next_retry_at,
            last_error_class: self.last_error_class,
            last_error: self.last_error,
            proof_ids: self.proof_ids,
            resolved_at: self.resolved_at,
            was_isolated: self.was_isolated,
            basis_change: self.basis_change,
        }
    }
}

struct ParsedEntry {
    state: UpdateCoordinateState,
    security_key: Option<String>,
}

#[derive(Clone, Copy)]
enum EntryMode {
    KrState,
    UsIsolation,
}

fn parse_state_raw(raw: &RawValue) -> Option<UpdateCoordinateState> {
    serde_json::from_str::<FilteredCoordinateState>(raw.get())
        .ok()
        .map(FilteredCoordinateState::into_state)
}

struct SectionSeed {
    mode: EntryMode,
}
impl<'de> DeserializeSeed<'de> for SectionSeed {
    type Value = BTreeMap<String, ParsedEntry>;
    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        struct SectionVisitor(EntryMode);
        impl<'de> Visitor<'de> for SectionVisitor {
            type Value = BTreeMap<String, ParsedEntry>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("coordinate object")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(BTreeMap::new())
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(BTreeMap::new())
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(BTreeMap::new())
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(BTreeMap::new())
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(BTreeMap::new())
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(BTreeMap::new())
            }
            fn visit_string<E: serde::de::Error>(self, _: String) -> Result<Self::Value, E> {
                Ok(BTreeMap::new())
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(BTreeMap::new())
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut out = BTreeMap::new();
                while let Some(key) = map.next_key::<String>()? {
                    match self.0 {
                        EntryMode::KrState => {
                            let raw = map.next_value::<&'de RawValue>()?;
                            match parse_state_raw(raw) {
                                Some(state) => {
                                    out.insert(
                                        key,
                                        ParsedEntry {
                                            state,
                                            security_key: None,
                                        },
                                    );
                                }
                                None => {
                                    out.remove(&key);
                                }
                            }
                        }
                        EntryMode::UsIsolation => {
                            match map.next_value_seed(IsolationSeed)? {
                                Some(entry) => {
                                    out.insert(key, entry);
                                }
                                None => {
                                    out.remove(&key);
                                }
                            }
                        }
                    }
                }
                Ok(out)
            }
        }
        de.deserialize_any(SectionVisitor(self.mode))
    }
}

struct IsolationSeed;
impl<'de> DeserializeSeed<'de> for IsolationSeed {
    type Value = Option<ParsedEntry>;
    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        struct IsolationVisitor;
        impl<'de> Visitor<'de> for IsolationVisitor {
            type Value = Option<ParsedEntry>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("US isolated coordinate record")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_string<E: serde::de::Error>(self, _: String) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(None)
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut state = None;
                let mut security_key = None;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "state" => {
                            state = Some(map.next_value::<&'de RawValue>()?);
                        }
                        "leg" => {
                            security_key = map.next_value_seed(LegSeed)?;
                        }
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                let Some(state) = state.and_then(parse_state_raw) else {
                    return Ok(None);
                };
                Ok(Some(ParsedEntry {
                    state,
                    security_key,
                }))
            }
        }
        de.deserialize_any(IsolationVisitor)
    }
}

struct LegSeed;
impl<'de> DeserializeSeed<'de> for LegSeed {
    type Value = Option<String>;
    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        struct LegVisitor;
        impl<'de> Visitor<'de> for LegVisitor {
            type Value = Option<String>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("US leg metadata")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_string<E: serde::de::Error>(self, _: String) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(None)
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                // Preserve `value.get("leg").and_then(|leg|
                // leg.get("security_key").or_else(|| leg.pointer(
                // "/symbol/security_key")))`: a present-but-null leg
                // `security_key` blocks the symbol fallback.
                let mut direct: Option<Value> = None;
                let mut nested: Option<Value> = None;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "security_key" => {
                            direct = Some(map.next_value::<Value>()?);
                        }
                        "symbol" => {
                            nested = map.next_value_seed(SymbolKeySeed)?;
                        }
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                if let Some(value) = direct {
                    return Ok(value.as_str().map(str::to_string));
                }
                Ok(nested.and_then(|value| value.as_str().map(str::to_string)))
            }
        }
        de.deserialize_any(LegVisitor)
    }
}

struct SymbolKeySeed;
impl<'de> DeserializeSeed<'de> for SymbolKeySeed {
    type Value = Option<Value>;
    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        struct SymbolVisitor;
        impl<'de> Visitor<'de> for SymbolVisitor {
            type Value = Option<Value>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("symbol metadata")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_string<E: serde::de::Error>(self, _: String) -> Result<Self::Value, E> {
                Ok(None)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(None)
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut key: Option<Value> = None;
                while let Some(field) = map.next_key::<String>()? {
                    if field == "security_key" {
                        key = Some(map.next_value::<Value>()?);
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(key)
            }
        }
        de.deserialize_any(SymbolVisitor)
    }
}

struct CheckpointSeed<'a> {
    kr: bool,
    out: &'a mut Vec<ActiveCoordinateState>,
}
impl<'de> DeserializeSeed<'de> for CheckpointSeed<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<(), D::Error> {
        struct CheckpointVisitor<'a> {
            kr: bool,
            out: &'a mut Vec<ActiveCoordinateState>,
        }
        impl<'de> Visitor<'de> for CheckpointVisitor<'_> {
            type Value = ();
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("checkpoint object")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
                Ok(())
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<(), E> {
                Ok(())
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<(), E> {
                Ok(())
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<(), E> {
                Ok(())
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<(), E> {
                Ok(())
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<(), E> {
                Ok(())
            }
            fn visit_string<E: serde::de::Error>(self, _: String) -> Result<(), E> {
                Ok(())
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<(), A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(())
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<(), A::Error> {
                let kr = self.kr;
                let mut coordinates = BTreeMap::new();
                let mut basis_markers = BTreeMap::new();
                let mut isolated = BTreeMap::new();
                let mut inflight = None;
                while let Some(key) = map.next_key::<String>()? {
                    match (kr, key.as_str()) {
                        (true, "coordinates") => {
                            coordinates = map.next_value_seed(SectionSeed {
                                mode: EntryMode::KrState,
                            })?;
                        }
                        (true, "basis_markers") => {
                            basis_markers = map.next_value_seed(SectionSeed {
                                mode: EntryMode::KrState,
                            })?;
                        }
                        (false, "isolated") => {
                            isolated = map.next_value_seed(SectionSeed {
                                mode: EntryMode::UsIsolation,
                            })?;
                        }
                        (false, "inflight") => {
                            inflight = map.next_value_seed(IsolationSeed)?;
                        }
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                let mut push = |entry: ParsedEntry| {
                    let ParsedEntry {
                        mut state,
                        security_key,
                    } = entry;
                    if state.market.is_empty() {
                        state.market = if kr { "kr".to_string() } else { "us".to_string() };
                    }
                    if state.venue.is_empty() && !kr {
                        state.venue = "regular".to_string();
                    }
                    if active(&state) && warning_period(&state.timeframe) {
                        self.out.push(ActiveCoordinateState {
                            state,
                            security_key,
                        });
                    }
                };
                if kr {
                    for entry in coordinates.into_values() {
                        push(entry);
                    }
                    for entry in basis_markers.into_values() {
                        push(entry);
                    }
                } else {
                    for entry in isolated.into_values() {
                        push(entry);
                    }
                    if let Some(entry) = inflight {
                        push(entry);
                    }
                }
                Ok(())
            }
        }
        de.deserialize_any(CheckpointVisitor { kr: self.kr, out: self.out })
    }
}

fn parse_checkpoint_states(bytes: &[u8], kr: bool) -> serde_json::Result<Vec<ActiveCoordinateState>> {
    let mut out = Vec::new();
    let mut de = serde_json::Deserializer::from_slice(bytes);
    CheckpointSeed { kr, out: &mut out }.deserialize(&mut de)?;
    de.end()?;
    Ok(out)
}

/// Active warning-period states (D/W/M/Y) from the three update checkpoints.
pub(crate) fn load_checkpoint_states(root: &str) -> Vec<ActiveCoordinateState> {
    let store = Path::new(root).join("candle-store");
    let mut out = Vec::new();
    for (name, kr) in [
        ("_update.json", true),
        ("_us_update.json", false),
        ("_us_period_update.json", false),
    ] {
        let Ok(bytes) = std::fs::read(store.join(name)) else {
            continue;
        };
        let Ok(states) = parse_checkpoint_states(&bytes, kr) else {
            continue;
        };
        out.extend(states);
    }
    out
}

/// BT #160: active warning-period states persisted as backfill basis holds in
/// `candle-store/_progress.json` (BackfillProgress.basis_markers).
pub(crate) fn load_backfill_marker_states(root: &str) -> Vec<ActiveCoordinateState> {
    let path = Path::new(root).join("candle-store").join("_progress.json");
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(raw) = serde_json::from_slice::<Value>(&bytes) else {
        return Vec::new();
    };
    let Some(markers) = raw.get("basis_markers").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for value in markers.values() {
        let Ok(mut state) = serde_json::from_value::<UpdateCoordinateState>(value.clone())
        else {
            continue;
        };
        if state.market.is_empty() {
            state.market = "kr".to_string();
        }
        if active(&state) && warning_period(&state.timeframe) {
            out.push(ActiveCoordinateState {
                state,
                security_key: None,
            });
        }
    }
    out
}

/// All active warning-period states (D/W/M/Y) from KR/US checkpoints and KR
/// backfill basis holds, with the resolved US security key when the isolation
/// record carries one. This is the single reader shared by the #150 list/
/// warnings and the D548 queue scanner.
pub(crate) fn load_active_states(root: &str) -> Vec<ActiveCoordinateState> {
    let mut out = load_checkpoint_states(root);
    out.extend(load_backfill_marker_states(root));
    out
}

/// #150 warning items originating only from backfill basis holds.
pub(crate) fn load_backfill_changes(root: &str) -> Vec<ActiveBasisChange> {
    let statuses = crate::candle_store::basis_reimport::status_snapshot(root);
    let mut items: Vec<ActiveBasisChange> = load_backfill_marker_states(root)
        .into_iter()
        .filter_map(|entry| active_change(&entry.state))
        .collect();
    for item in &mut items {
        item.auto_reimport = statuses
            .get(&(
                item.market.clone(),
                item.venue.clone(),
                item.symbol.clone(),
                item.period.clone(),
            ))
            .map(|status| (*status).to_string());
    }
    items
}

/// Read-only snapshot used by backtests. Unreadable checkpoint files contribute
/// no warning and never block a run (the warning is advisory; ingestion
/// observability reports checkpoint read problems on its own surface).
pub(crate) fn load_active_changes(root: &str) -> Vec<ActiveBasisChange> {
    let mut items: Vec<ActiveBasisChange> = load_active_states(root)
        .into_iter()
        .filter_map(|entry| active_change(&entry.state))
        .collect();
    items.sort_by(|left, right| {
        (
            &left.market,
            &left.venue,
            &left.symbol,
            &left.period,
        )
            .cmp(&(
                &right.market,
                &right.venue,
                &right.symbol,
                &right.period,
            ))
    });
    items.dedup_by(|left, right| {
        (left.market.as_str(), left.venue.as_str(), left.symbol.as_str(), left.period.as_str())
            == (
                right.market.as_str(),
                right.venue.as_str(),
                right.symbol.as_str(),
                right.period.as_str(),
            )
    });
    let statuses = crate::candle_store::basis_reimport::status_snapshot(root);
    for item in &mut items {
        item.auto_reimport = statuses
            .get(&(
                item.market.clone(),
                item.venue.clone(),
                item.symbol.clone(),
                item.period.clone(),
            ))
            .map(|status| (*status).to_string());
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candle_store::{UpdateCoordinateState, UpdateCoverageState};

    fn state() -> UpdateCoordinateState {
        UpdateCoordinateState {
            market: "kr".into(),
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: "D".into(),
            last_error_class: "basis_mismatch".into(),
            last_error: "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요".into(),
            last_seen_at: "2026-12-15T01:00:00Z".into(),
            was_isolated: true,
            coverage_state: UpdateCoverageState::MissingRetryable,
            basis_change: Some(BasisChange {
                detected_at: "2026-12-15T01:00:00Z".into(),
                reference_bucket: Some("2026-12-12".into()),
                ratio: Some(0.5),
                issue_kind: Some("kis_scale_mismatch".into()),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn active_change_requires_all_resolution_conditions() {
        let current = state();
        assert!(active(&current));
        let mut changed = current.clone();
        changed.was_isolated = false;
        assert!(!active(&changed));
        let mut changed = current.clone();
        changed.coverage_state = UpdateCoverageState::CompleteKis;
        assert!(!active(&changed));
        let mut changed = current.clone();
        changed.resolved_at = Some("2026-12-15T02:00:00Z".into());
        assert!(!active(&changed));
    }

    #[test]
    fn warning_text_matches_cross_engine_fixture() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../contracts/backtest-basis-change-warning-v1.fixture.json"
        ))
        .unwrap();
        let item = ActiveBasisChange {
            market: "kr".into(),
            venue: "krx".into(),
            symbol: fixture["item"]["symbol"].as_str().unwrap().into(),
            period: fixture["item"]["period"].as_str().unwrap().into(),
            detected_at: fixture["item"]["detected_at"].as_str().unwrap().into(),
            issue_kind: "basis_change".into(),
            reference_bucket: None,
            ratio: None,
            receiving: false,
            auto_reimport: None,
        };
        assert_eq!(warning_text(&item), fixture["warning"].as_str().unwrap());
    }

    #[test]
    fn load_active_changes_normalizes_us_and_reads_legacy_fallback() {
        let dir = crate::test_temp::TestTempDir::new("bt150-basis-load");
        let root = dir.to_path_buf();
        std::fs::create_dir_all(root.join("candle-store")).unwrap();
        std::fs::write(
            root.join("candle-store/_update.json"),
            serde_json::json!({"coordinates": {
                "k": {
                    "market":"kr","venue":"krx","symbol":"005930","timeframe":"D",
                    "coverage_state":"missing_retryable","resolved_at":null,"was_isolated":true,
                    "last_error_class":"basis_mismatch","last_error":"basis_mismatch: scale mismatch",
                    "last_seen_at":"2026-12-15T01:00:00Z"
                }
            }}).to_string(),
        )
        .unwrap();
        std::fs::write(
            root.join("candle-store/_us_period_update.json"),
            serde_json::json!({"isolated": {"u": {"state": {
                "market":"us","venue":"regular","symbol":"aapl","timeframe":"W",
                "coverage_state":"missing_retryable","resolved_at":null,"was_isolated":true,
                "last_error_class":"period_reset_receiving","last_error":"",
                "last_seen_at":"2026-12-15T01:00:00Z",
                "basis_change":{"detected_at":"2026-12-15T01:00:00Z","reference_bucket":"2026-12-12","ratio":0.5}
            }}}}).to_string(),
        )
        .unwrap();
        let loaded = load_active_changes(root.to_str().unwrap());
        assert_eq!(loaded.len(), 2);
        assert_eq!((loaded[0].market.as_str(), loaded[0].symbol.as_str()), ("kr", "005930"));
        assert_eq!(loaded[0].detected_at, "2026-12-15T01:00:00Z");
        assert_eq!((loaded[1].market.as_str(), loaded[1].venue.as_str(), loaded[1].symbol.as_str()), ("us", "us", "AAPL"));
        assert!(loaded[1].receiving);
    }

    #[test]
    fn backfill_progress_marker_matches_cross_engine_warning_fixture() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../contracts/backtest-basis-change-warning-v1.fixture.json"
        ))
        .unwrap();
        let detected_at = fixture["item"]["detected_at"].as_str().unwrap();
        let dir = crate::test_temp::TestTempDir::new("bt160-backfill-warning");
        let root = dir.to_path_buf();
        std::fs::create_dir_all(root.join("candle-store")).unwrap();
        std::fs::write(
            root.join("candle-store/_progress.json"),
            serde_json::json!({"basis_markers": {
                "krx:005930:D": {
                    "market": "kr",
                    "venue": "krx",
                    "symbol": fixture["item"]["symbol"],
                    "timeframe": fixture["item"]["period"],
                    "bucket_id": "D:2025-01-02",
                    "coverage_state": "missing_retryable",
                    "resolved_at": null,
                    "was_isolated": true,
                    "last_error_class": "basis_mismatch",
                    "last_error": "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요",
                    "last_seen_at": detected_at,
                    "basis_change": {
                        "detected_at": detected_at,
                        "reference_bucket": "2025-01-02",
                        "ratio": 0.5,
                        "issue_kind": "kis_scale_mismatch"
                    }
                }
            }})
            .to_string(),
        )
        .unwrap();
        let active = load_active_changes(root.to_str().unwrap());
        assert_eq!(active.len(), 1, "{active:?}");
        assert_eq!(
            warning_text(&active[0]),
            fixture["warning"].as_str().unwrap()
        );
    }

    #[test]
    fn mismatch_error_preserves_detail_for_classification() {
        let error = mismatch(
            "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요",
            Some("2026-12".into()),
            Some(100.0),
            Some(50.0),
        );
        let detail = error
            .chain()
            .find_map(|cause| cause.downcast_ref::<BasisMismatch>())
            .map(|item| item.detail().clone())
            .expect("typed detail survives");
        assert_eq!(detail.reference_bucket.as_deref(), Some("2026-12"));
        assert_eq!(detail.ratio, Some(0.5));
    }
    #[test]
    fn load_active_changes_normalizes_market_and_excludes_minute_like_lean() {
        let dir = crate::test_temp::TestTempDir::new("bt150-basis-parity");
        let root = dir.to_path_buf();
        std::fs::create_dir_all(root.join("candle-store")).unwrap();
        std::fs::write(
            root.join("candle-store/_us_update.json"),
            serde_json::json!({"isolated": {"u": {"state": {
                "venue":"regular","symbol":"aapl","timeframe":"D",
                "coverage_state":"missing_retryable","resolved_at":null,"was_isolated":true,
                "last_error_class":"basis_mismatch","last_error":"basis_mismatch: LS",
                "last_seen_at":"2026-12-15T01:00:00Z",
                "basis_change":{"detected_at":"2026-12-15T01:00:00Z"}
            }}}}).to_string(),
        )
        .unwrap();
        std::fs::write(
            root.join("candle-store/_update.json"),
            serde_json::json!({
                "coordinates": {
                    "minute": {
                        "market":"kr","venue":"krx","symbol":"005930","timeframe":"1m",
                        "coverage_state":"missing_retryable","resolved_at":null,"was_isolated":true,
                        "last_error_class":"basis_mismatch","last_error":"basis_mismatch",
                        "basis_change":{"detected_at":"2026-12-15T01:00:00Z"}
                    }
                },
                "basis_markers": {
                    "krx:000001:D": {
                        "venue":"krx","symbol":"000001","timeframe":"D",
                        "coverage_state":"missing_retryable","resolved_at":null,"was_isolated":true,
                        "last_error_class":"period_reset_receiving","last_error":"",
                        "basis_change":{"detected_at":"2026-12-15T01:00:00Z"}
                    }
                }
            }).to_string(),
        )
        .unwrap();
        let loaded = load_active_changes(root.to_str().unwrap());
        assert_eq!(loaded.len(), 2, "{loaded:?}");
        assert_eq!(
            (loaded[0].market.as_str(), loaded[0].venue.as_str(), loaded[0].symbol.as_str(), loaded[0].period.as_str()),
            ("kr", "krx", "000001", "D")
        );
        assert_eq!(
            (loaded[1].market.as_str(), loaded[1].venue.as_str(), loaded[1].symbol.as_str(), loaded[1].period.as_str()),
            ("us", "us", "AAPL", "D")
        );
        assert!(loaded.iter().all(|item| item.period != "1m"));
    }

    #[test]
    fn streaming_checkpoint_reader_skips_large_kis_pages_and_matches_active_states() {
        use serde_json::json;
        let dir = crate::test_temp::TestTempDir::new("bt-ui-r2-streaming");
        let root = dir.to_path_buf();
        std::fs::create_dir_all(root.join("candle-store")).unwrap();
        let huge_pages = json!({
            "cursor": {"period": "D", "start": "19850101", "end": "20260904"},
            "calls": 512,
            "call_cap": 512,
            "execution_cap": 65536,
            "deadline_utc": 1,
            "pages": (0..2000).map(|i| json!({
                "page": i,
                "reason": "x".repeat(2048),
            })).collect::<Vec<_>>(),
        });
        let mut kr_active = serde_json::to_value(state()).unwrap();
        kr_active["symbol"] = json!("000001");
        kr_active["market"] = json!("");
        kr_active["last_error"] = json!("kept-error");
        kr_active["kis_pages"] = huge_pages.clone();
        let mut kr_minute = kr_active.clone();
        kr_minute["symbol"] = json!("000002");
        kr_minute["timeframe"] = json!("1m");
        let mut kr_resolved = kr_active.clone();
        kr_resolved["symbol"] = json!("000003");
        kr_resolved["resolved_at"] = json!("2026-12-16T00:00:00Z");
        let mut marker = kr_active.clone();
        marker["symbol"] = json!("000004");
        let kr_checkpoint = json!({
            "coordinates": {
                "k_a": kr_active,
                "k_minute": kr_minute,
                "k_resolved": kr_resolved,
            },
            "basis_markers": {"m_b": marker},
        });
        std::fs::write(
            root.join("candle-store/_update.json"),
            kr_checkpoint.to_string(),
        )
        .unwrap();

        let mut us_direct = serde_json::to_value(state()).unwrap();
        us_direct["market"] = json!("us");
        us_direct["venue"] = json!("");
        us_direct["symbol"] = json!("AAPL");
        us_direct["kis_pages"] = huge_pages;
        let mut us_nested = us_direct.clone();
        us_nested["venue"] = json!("regular");
        us_nested["symbol"] = json!("MSFT");
        let mut us_null = us_direct.clone();
        us_null["venue"] = json!("regular");
        us_null["symbol"] = json!("NULLKEY");
        let mut us_inflight = us_direct.clone();
        us_inflight["venue"] = json!("regular");
        us_inflight["symbol"] = json!("INFL");
        let mut us_resolved = us_direct.clone();
        us_resolved["venue"] = json!("regular");
        us_resolved["symbol"] = json!("OLD");
        us_resolved["resolved_at"] = json!("2026-12-16T00:00:00Z");
        let us_checkpoint = json!({
            "isolated": {
                "a:direct": {
                    "state": us_direct,
                    "leg": {
                        "symbol": {"symbol": "AAPL", "security_key": "should-not-use"},
                        "security_key": "cik-0000320193__sym-AAPL__g-001",
                        "completion": {"allowed": ["unused", "x".repeat(2048)]},
                    },
                },
                "b:nested": {
                    "state": us_nested,
                    "leg": {
                        "symbol": {"symbol": "MSFT", "security_key": "fb__exch-NAS__sym-MSFT__g-002"},
                        "completion": {"allowed": ["unused"]},
                    },
                },
                "c:null": {
                    "state": us_null,
                    "leg": {"security_key": null, "symbol": {"security_key": "ignored"}},
                },
                "d:resolved": {
                    "state": us_resolved,
                    "leg": {"security_key": "ignored"},
                },
            },
            "inflight": {
                "state": us_inflight.clone(),
                "leg": {"security_key": "fb__exch-NAS__sym-INFL__g-003"},
            },
        });
        std::fs::write(
            root.join("candle-store/_us_update.json"),
            us_checkpoint.to_string(),
        )
        .unwrap();
        std::fs::write(root.join("candle-store/_us_period_update.json"), "{corrupt").unwrap();

        let loaded = load_checkpoint_states(root.to_str().unwrap());
        let summary: Vec<(&str, &str, Option<&str>, bool)> = loaded
            .iter()
            .map(|entry| {
                (
                    entry.state.market.as_str(),
                    entry.state.symbol.as_str(),
                    entry.security_key.as_deref(),
                    entry.state.kis_pages.is_none(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("kr", "000001", None, true),
                ("kr", "000004", None, true),
                ("us", "AAPL", Some("cik-0000320193__sym-AAPL__g-001"), true),
                ("us", "MSFT", Some("fb__exch-NAS__sym-MSFT__g-002"), true),
                ("us", "NULLKEY", None, true),
                ("us", "INFL", Some("fb__exch-NAS__sym-INFL__g-003"), true),
            ]
        );
        assert_eq!(loaded[0].state.market, "kr");
        assert_eq!(loaded[0].state.last_error, "kept-error");
        assert_eq!(loaded[0].state.basis_change.as_ref().unwrap().ratio, Some(0.5));
        assert!(loaded
            .iter()
            .filter(|entry| entry.state.market == "us")
            .all(|entry| entry.state.venue == "regular"));

        // A corrupt primary checkpoint is skipped without losing the other files.
        let dir2 = crate::test_temp::TestTempDir::new("bt-ui-r2-streaming-corrupt");
        let root2 = dir2.to_path_buf();
        std::fs::create_dir_all(root2.join("candle-store")).unwrap();
        std::fs::write(root2.join("candle-store/_update.json"), "{broken").unwrap();
        std::fs::write(
            root2.join("candle-store/_us_update.json"),
            json!({"isolated": {}, "inflight": {"state": us_inflight, "leg": {"security_key": "us-key"}}})
                .to_string(),
        )
        .unwrap();
        let loaded2 = load_checkpoint_states(root2.to_str().unwrap());
        assert_eq!(loaded2.len(), 1);
        assert_eq!(loaded2[0].state.symbol, "INFL");
        assert_eq!(loaded2[0].security_key.as_deref(), Some("us-key"));
    }

}
