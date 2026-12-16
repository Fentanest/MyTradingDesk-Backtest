//! BT #150: adjusted-price basis-change detection consumed by the ingestion
//! summary and both backtest engines. The active predicate is intentionally
//! shared here instead of being duplicated by market-specific readers.
use crate::candle_store::UpdateCoordinateState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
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

fn leg_security_key(value: &Value) -> Option<String> {
    value
        .get("leg")
        .and_then(|leg| {
            leg.get("security_key")
                .or_else(|| leg.pointer("/symbol/security_key"))
        })
        .and_then(Value::as_str)
        .map(str::to_string)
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
        let Ok(raw) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let mut parse = |value: &Value, security_key: Option<String>| {
            let Ok(mut state) =
                serde_json::from_value::<UpdateCoordinateState>(value.clone())
            else {
                return;
            };
            if kr && state.market.is_empty() {
                state.market = "kr".to_string();
            }
            if !kr && state.market.is_empty() {
                state.market = "us".to_string();
            }
            if state.venue.is_empty() && !kr {
                state.venue = "regular".to_string();
            }
            if active(&state) && warning_period(&state.timeframe) {
                out.push(ActiveCoordinateState { state, security_key });
            }
        };
        if kr {
            if let Some(coordinates) = raw.get("coordinates").and_then(Value::as_object) {
                for value in coordinates.values() {
                    parse(value, None);
                }
            }
            if let Some(markers) = raw.get("basis_markers").and_then(Value::as_object) {
                for value in markers.values() {
                    parse(value, None);
                }
            }
        } else {
            if let Some(isolated) = raw.get("isolated").and_then(Value::as_object) {
                for value in isolated.values() {
                    if let Some(state) = value.get("state") {
                        parse(state, leg_security_key(value));
                    }
                }
            }
            if let Some(inflight) = raw.get("inflight").filter(|v| !v.is_null()) {
                if let Some(state) = inflight.get("state") {
                    parse(state, leg_security_key(inflight));
                }
            }
        }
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

}
