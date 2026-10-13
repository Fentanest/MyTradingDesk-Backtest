//! UC-4 — 포커스된 미장 분봉 차트의 주기 점검(꼬리 g3203)과 확인 범위 교정.
//!
//! 승인: `uc-us-chart-overhaul-plan-20260927.md` v3 UC-4 행, D4(UC 검증 예산), D6·G3
//! (시간 의미·경계). 프런트가 T(기본 3분)마다 `validation=periodic` 으로 부르면, 코어는
//! 직전 조회가 남긴 API 관측(`Provenance::api_observation`, 차트 캐시)의 권위 경계
//! `B_old`(= 그 조회 첫 페이지 요청 분 내림)까지 **꼬리만** 다시 받는다.
//!
//! ## 판정
//! - **연결(connected)**: 최신부터 거슬러 간 페이지에 구간 시작이 `B_old` 보다 이른 행이
//!   나타났다(`reached_floor`) — `[꼬리 최소 시각, B_new)` 가 전부 관측됐다. 또는 공급자가
//!   종료 신호로 목록 끝을 알렸다(꼬리 자체가 전체 조회와 같다).
//! - **미연결**: 연속조회가 남았는데 페이지 상한에 걸렸다(500행 ≠ 500분). 이때는
//!   표시·경계를 **바꾸지 않는다**. 꼬리 범위가 전부 `B_old` 이후라 그 분들은 G3 상
//!   소켓 단독 권위이고, 경계를 전진시키지 않은 채 API 값을 넣으면 같은 분에 두 권위가
//!   생긴다.
//! - 예산 초과(`chart_validation_budget_exhausted`)·오류는 건너뜀으로 표시하고 직전
//!   관측·경계를 그대로 둔다.
//!
//! ## 교정 범위(D6 「확인한 범위만」)
//! 연결이면 직전 관측의 `[꼬리 최소 시각, …)` 행만 꼬리 값으로 바꾸고 그 앞은 손대지
//! 않는다. 새 경계 `B_new` 는 꼬리 첫 페이지 요청 분 내림이다(G3). 합친 관측은 직전
//! 조회의 요청 하한·종료 신호를 그대로 물려받아 D1 완주 판정이 전체 조회와 같은 입력을
//! 보게 한다(직전 prefix + 이어진 꼬리 = 세션 개시부터 `B_new` 까지).
//!
//! ## journal
//! 직전 API 값과 꼬리 API 값의 차이(`price_mismatch`/`api_only`/`prior_only`)는 UC-3
//! journal 에 `event:"periodic_correction"` 으로 남긴다(차이 없으면 기록하지 않음).
//! 저장본과의 대조는 합친 관측이 차트 라우트의 기존 UC-3 대조 입력으로 그대로 들어간다.
//!
//! ## 기각
//! - 매 점검마다 하루 전체(3페이지) 재조회: F4/D4 — 초당 한도를 불필요하게 태운다.
//! - 행 수(500)로 덮은 분 수를 추정: 무체결 분에는 행이 없다.
//! - 미연결 꼬리를 경계 이후에 부분 반영: G3 단일 권위 위반.

use crate::ls_rest::{OverseasCandle, OverseasChartFetch};
use serde::Serialize;
use serde_json::{json, Value};

pub(crate) const CONTRACT: &str = "uc4_periodic_check_v1";
/// 꼬리 한 번의 페이지 상한(= 코어 UC 예산 burst). 넘으면 미연결로 남는다.
pub(crate) const TAIL_MAX_PAGES: u32 = 4;
const FINDINGS_CAP: usize = 50;

pub(crate) fn boundary_of(fetch: &OverseasChartFetch) -> Option<i64> {
    fetch
        .first_page_requested_at
        .map(|at| at.div_euclid(60) * 60)
}

/// 점검 결과 — 응답 `desk_chart.periodic_check` 로 나간다.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub(crate) struct Check {
    pub contract: &'static str,
    /// `applied` | `skipped` | `prefix_not_connected` | `error` | `full_recompletion`
    pub state: &'static str,
    pub reason: String,
    pub prior_request_generation: Option<u64>,
    pub prior_api_authority_before: Option<i64>,
    pub request_generation: Option<u64>,
    /// 이 응답이 싣는 권위 경계(미적용이면 직전 값 그대로).
    pub api_authority_before: Option<i64>,
    pub boundary_advanced: bool,
    pub pages: u32,
    pub tail_reached_start: Option<i64>,
    pub confirmed_from: Option<i64>,
    pub confirmed_to: Option<i64>,
    pub corrected: Counts,
    /// `B_old..B_new` 사이에서 새로 API 권위가 된 분(행 수).
    pub newly_authoritative_rows: usize,
    pub journal_id: Option<String>,
}

impl Check {
    pub(crate) fn not_applied(
        state: &'static str,
        reason: &str,
        prior: Option<&OverseasChartFetch>,
        pages: u32,
    ) -> Self {
        let before = prior.and_then(boundary_of);
        Self {
            contract: CONTRACT,
            state,
            reason: reason.to_string(),
            prior_request_generation: prior.map(|p| p.request_generation),
            prior_api_authority_before: before,
            request_generation: prior.map(|p| p.request_generation),
            api_authority_before: before,
            boundary_advanced: false,
            pages,
            tail_reached_start: None,
            confirmed_from: None,
            confirmed_to: None,
            corrected: Counts::default(),
            newly_authoritative_rows: 0,
            journal_id: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub(crate) struct Counts {
    pub matched: usize,
    pub price_mismatch: usize,
    pub api_only: usize,
    pub prior_only: usize,
}

impl Counts {
    pub(crate) fn changed(&self) -> bool {
        self.price_mismatch + self.api_only + self.prior_only > 0
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub(crate) struct Finding {
    pub kind: &'static str,
    pub key: i64,
    pub trading_date: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prior: Option<Value>,
}

/// 꼬리 결과의 분류.
#[derive(Debug)]
pub(crate) enum Tail {
    /// 합친 관측과 점검 결과. 호출부가 이 관측으로 응답을 다시 조립한다.
    Connected {
        fetch: Box<OverseasChartFetch>,
        check: Check,
        findings: Vec<Finding>,
    },
    NotApplied(Check),
}

fn bar_json(c: &OverseasCandle) -> Value {
    json!({"ts": c.ts, "open": c.open, "high": c.high, "low": c.low, "close": c.close, "volume": c.volume})
}

fn differs(a: &OverseasCandle, b: &OverseasCandle) -> Vec<&'static str> {
    let same = |x: f64, y: f64| (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0);
    let mut fields = Vec::new();
    for (name, x, y) in [
        ("open", a.open, b.open),
        ("high", a.high, b.high),
        ("low", a.low, b.low),
        ("close", a.close, b.close),
        ("volume", a.volume, b.volume),
    ] {
        if !same(x, y) {
            fields.push(name);
        }
    }
    fields
}

/// 직전 API 관측과 꼬리를 판정·병합한다(순수). `tail` 은 `since = boundary_of(prior)`
/// 로 받은 결과다.
pub(crate) fn splice(prior: &OverseasChartFetch, tail: OverseasChartFetch) -> Tail {
    let Some(before) = boundary_of(prior) else {
        return Tail::NotApplied(Check::not_applied(
            "error",
            "prior_boundary_missing",
            Some(prior),
            tail.pages,
        ));
    };
    // Even a later well-formed row or an end signal cannot prove a range that
    // also contained a malformed row. Preserve the prior display and boundary.
    if tail.parse_errors > 0 {
        return Tail::NotApplied(Check::not_applied(
            "error", "tail_parse_failed", Some(prior), tail.pages,
        ));
    }
    let full_listing = tail.end_signal.is_some() && !tail.truncated;
    if !tail.reached_floor && !full_listing {
        let mut check = Check::not_applied(
            "prefix_not_connected",
            "tail_continuation_remaining",
            Some(prior),
            tail.pages,
        );
        check.tail_reached_start = tail.candles.iter().map(|c| c.ts).min();
        return Tail::NotApplied(check);
    }
    let Some(after) = boundary_of(&tail) else {
        return Tail::NotApplied(Check::not_applied(
            "error",
            "tail_boundary_missing",
            Some(prior),
            tail.pages,
        ));
    };
    if after < before {
        // A tail requested before the prior's first page cannot move time back.
        return Tail::NotApplied(Check::not_applied(
            "error",
            "tail_older_than_prior",
            Some(prior),
            tail.pages,
        ));
    }
    let tail_min = tail.candles.iter().map(|c| c.ts).min();
    // Confirmed range: the whole listing when the provider ended it, otherwise
    // from the earliest re-observed row. Prior rows before it stay untouched.
    let from = if full_listing {
        i64::MIN
    } else {
        tail_min.unwrap_or(before)
    };
    let prior_in: std::collections::BTreeMap<i64, &OverseasCandle> = prior
        .candles
        .iter()
        .filter(|c| c.ts >= from && c.ts < before)
        .map(|c| (c.ts, c))
        .collect();
    let tail_in: std::collections::BTreeMap<i64, &OverseasCandle> = tail
        .candles
        .iter()
        .filter(|c| c.ts >= from && c.ts < before)
        .map(|c| (c.ts, c))
        .collect();
    let mut counts = Counts::default();
    let mut findings = Vec::new();
    for (ts, api) in &tail_in {
        match prior_in.get(ts) {
            Some(old) => {
                let fields = differs(api, old);
                if fields.is_empty() {
                    counts.matched += 1;
                } else {
                    counts.price_mismatch += 1;
                    findings.push(Finding {
                        kind: "price_mismatch",
                        key: *ts,
                        trading_date: api.trading_date.clone(),
                        fields,
                        api: Some(bar_json(api)),
                        prior: Some(bar_json(old)),
                    });
                }
            }
            None => {
                counts.api_only += 1;
                findings.push(Finding {
                    kind: "api_only",
                    key: *ts,
                    trading_date: api.trading_date.clone(),
                    fields: vec![],
                    api: Some(bar_json(api)),
                    prior: None,
                });
            }
        }
    }
    for (ts, old) in &prior_in {
        if !tail_in.contains_key(ts) {
            counts.prior_only += 1;
            findings.push(Finding {
                kind: "prior_only",
                key: *ts,
                trading_date: old.trading_date.clone(),
                fields: vec![],
                api: None,
                prior: Some(bar_json(old)),
            });
        }
    }
    findings.sort_by_key(|f| f.key);
    let newly = tail
        .candles
        .iter()
        .filter(|c| c.ts >= before && c.ts < after)
        .count();
    let pages = tail.pages;
    let fetch = if full_listing {
        tail
    } else {
        let mut merged = prior.clone();
        merged.candles = prior
            .candles
            .iter()
            .filter(|c| c.ts < from)
            .cloned()
            .chain(tail.candles.iter().cloned())
            .collect();
        merged.candles.sort_by_key(|c| c.ts);
        merged.candles.dedup_by_key(|c| c.ts);
        merged.request_generation = tail.request_generation;
        merged.first_page_requested_at = tail.first_page_requested_at;
        merged.completed_at = tail.completed_at;
        merged.parse_errors = prior.parse_errors + tail.parse_errors;
        merged.pages = tail.pages;
        merged.genuine_empty = merged.candles.is_empty() && prior.genuine_empty;
        merged
    };
    let check = Check {
        contract: CONTRACT,
        state: "applied",
        reason: if counts.changed() {
            "corrected".into()
        } else {
            "unchanged".into()
        },
        prior_request_generation: Some(prior.request_generation),
        prior_api_authority_before: Some(before),
        request_generation: Some(fetch.request_generation),
        api_authority_before: Some(after),
        boundary_advanced: after > before,
        pages,
        tail_reached_start: tail_min,
        confirmed_from: tail_min.map(|t| if full_listing { t.min(before) } else { t }),
        confirmed_to: Some(after),
        corrected: counts,
        newly_authoritative_rows: newly,
        journal_id: None,
    };
    Tail::Connected {
        fetch: Box::new(fetch),
        check,
        findings,
    }
}

fn rfc3339(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

/// UC-3 journal 한 줄(`event:"periodic_correction"`). 차이가 있을 때만 호출한다.
pub(crate) fn journal_entry(
    symbol: &str,
    exchcd: &str,
    tail: &OverseasChartFetch,
    check: &Check,
    findings: &[Finding],
    id: &str,
    now: i64,
) -> Value {
    json!({
        "contract": crate::us_chart_reconcile::JOURNAL_CONTRACT,
        "event": "periodic_correction",
        "id": id,
        "recorded_at": rfc3339(chrono::Utc::now().timestamp()),
        "observed_at": rfc3339(now),
        "symbol": symbol,
        "exchcd": exchcd,
        "request_timeframe": "1m",
        "period": "1m",
        "api": {
            "tr": "g3203",
            "source": "ls",
            "price_basis": crate::us_chart_reconcile::api_basis("1m"),
            "request_generation": check.request_generation,
            "first_page_requested_at": tail.first_page_requested_at.map(rfc3339),
            "completed_at": tail.completed_at.map(rfc3339),
            "pages": check.pages,
            "end_signal": tail.end_signal.is_some(),
            "reached_prior_boundary": tail.reached_floor,
        },
        "prior": {
            "request_generation": check.prior_request_generation,
            "api_authority_before": check.prior_api_authority_before,
        },
        "outcome": "corrected",
        "window": {
            "from": check.confirmed_from.map(rfc3339),
            "to": check.prior_api_authority_before.map(rfc3339),
        },
        "boundary": {
            "before": check.prior_api_authority_before,
            "after": check.api_authority_before,
            "advanced": check.boundary_advanced,
        },
        "counts": check.corrected,
        "findings": findings.iter().take(FINDINGS_CAP).collect::<Vec<_>>(),
        "findings_truncated": findings.len() > FINDINGS_CAP,
    })
}

/// A malformed tail is an attempted observation, not an API deletion. Record
/// the failed check without changing the prior display or authority boundary.
pub(crate) fn failure_journal_entry(
    symbol: &str,
    exchcd: &str,
    tail: &OverseasChartFetch,
    check: &Check,
    id: &str,
    now: i64,
) -> Value {
    json!({
        "contract": crate::us_chart_reconcile::JOURNAL_CONTRACT,
        "event": "periodic_check_failure",
        "id": id,
        "recorded_at": rfc3339(chrono::Utc::now().timestamp()),
        "observed_at": rfc3339(now),
        "symbol": symbol,
        "exchcd": exchcd,
        "request_timeframe": "1m",
        "period": "1m",
        "api": {
            "tr": "g3203",
            "source": "ls",
            "price_basis": crate::us_chart_reconcile::api_basis("1m"),
            "request_generation": tail.request_generation,
            "first_page_requested_at": tail.first_page_requested_at.map(rfc3339),
            "completed_at": tail.completed_at.map(rfc3339),
            "pages": tail.pages,
            "parse_errors": tail.parse_errors,
        },
        "prior": {
            "request_generation": check.prior_request_generation,
            "api_authority_before": check.prior_api_authority_before,
        },
        "outcome": "failed",
        "reason": check.reason,
        "boundary": {
            "before": check.prior_api_authority_before,
            "after": check.api_authority_before,
            "advanced": false,
        },
        "retained_prior": true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ls_rest::EndSignal;

    const B0: i64 = 1_789_133_400; // 2026-09-09 09:30 ET (13:30Z)

    fn bar(ts: i64, close: f64) -> OverseasCandle {
        OverseasCandle {
            ts,
            open: close,
            high: close + 1.0,
            low: close - 1.0,
            close,
            volume: 5.0,
            amount: 0.0,
            local_date: "20260909".into(),
            local_time: String::new(),
            session: Some("regular"),
            trading_date: "2026-09-09".into(),
        }
    }

    fn prior() -> OverseasChartFetch {
        OverseasChartFetch {
            tr: "g3203".into(),
            request_generation: 10,
            first_page_requested_at: Some(B0 + 10 * 60 + 17),
            completed_at: Some(B0 + 10 * 60 + 20),
            requested_start_date: "20260902".into(),
            end_signal: Some(EndSignal::TrContN),
            // prior API authority: minutes 0..10 (the 10th minute was forming)
            candles: (0..11).map(|m| bar(B0 + m * 60, 100.0 + m as f64)).collect(),
            ..Default::default()
        }
    }

    fn tail(first_page: i64, rows: Vec<OverseasCandle>, reached: bool) -> OverseasChartFetch {
        OverseasChartFetch {
            tr: "g3203".into(),
            request_generation: 20,
            first_page_requested_at: Some(first_page),
            completed_at: Some(first_page + 2),
            requested_start_date: "20260902".into(),
            reached_floor: reached,
            truncated: !reached,
            pages: 1,
            candles: rows,
            ..Default::default()
        }
    }

    #[test]
    fn uc4_connected_tail_corrects_only_the_confirmed_range_and_advances_boundary() {
        let p = prior();
        let before = boundary_of(&p).unwrap();
        assert_eq!(before, B0 + 600);
        // Tail re-observes minutes 7..13 (first page three minutes later): minute 8
        // was revised by the provider, minute 9 disappeared, minute 10 (socket
        // era, never API authority) is now API authority.
        let mut rows: Vec<_> = (7..14).filter(|m| *m != 9).map(|m| bar(B0 + m * 60, 100.0 + m as f64)).collect();
        rows[1].close = 999.0;
        let Tail::Connected { fetch, check, findings } =
            splice(&p, tail(B0 + 13 * 60 + 5, rows, true))
        else {
            panic!("connected");
        };
        assert_eq!(check.state, "applied");
        assert_eq!(check.reason, "corrected");
        assert_eq!(check.api_authority_before, Some(B0 + 13 * 60));
        assert!(check.boundary_advanced);
        assert_eq!(check.confirmed_from, Some(B0 + 7 * 60));
        assert_eq!(
            check.corrected,
            Counts { matched: 1, price_mismatch: 1, api_only: 0, prior_only: 1 }
        );
        assert_eq!(check.newly_authoritative_rows, 3); // minutes 10, 11, 12
        assert_eq!(findings.iter().map(|f| f.kind).collect::<Vec<_>>(), vec!["price_mismatch", "prior_only"]);
        // Rows before the confirmed range are the prior's, untouched.
        assert_eq!(fetch.candles.iter().filter(|c| c.ts < B0 + 7 * 60).count(), 7);
        assert!(fetch.candles.iter().all(|c| c.ts != B0 + 9 * 60));
        assert_eq!(fetch.candles.iter().find(|c| c.ts == B0 + 8 * 60).unwrap().close, 999.0);
        // D1 inputs: the combined observation keeps the prior's range and end.
        assert_eq!(fetch.requested_start_date, "20260902");
        assert_eq!(fetch.end_signal, Some(EndSignal::TrContN));
        assert_eq!(fetch.request_generation, 20);
        assert_eq!(boundary_of(&fetch), Some(B0 + 13 * 60));
    }

    #[test]
    fn uc4_unchanged_tail_advances_boundary_without_findings() {
        let p = prior();
        let rows: Vec<_> = (8..12).map(|m| bar(B0 + m * 60, 100.0 + m as f64)).collect();
        let Tail::Connected { check, findings, fetch } = splice(&p, tail(B0 + 12 * 60 + 1, rows, true)) else {
            panic!("connected");
        };
        assert_eq!(check.reason, "unchanged");
        assert!(!check.corrected.changed());
        assert!(findings.is_empty());
        assert_eq!(check.corrected.matched, 2);
        assert_eq!(fetch.candles.len(), 12);
    }

    #[test]
    fn uc4_unconnected_tail_keeps_prior_boundary_and_values() {
        let p = prior();
        // One page whose earliest start (minute 11) is after the prior
        // boundary (minute 10) and the provider still had more pages.
        let rows: Vec<_> = (11..14).map(|m| bar(B0 + m * 60, 1.0)).collect();
        let Tail::NotApplied(check) = splice(&p, tail(B0 + 14 * 60, rows, false)) else {
            panic!("not connected");
        };
        assert_eq!(check.state, "prefix_not_connected");
        assert_eq!(check.reason, "tail_continuation_remaining");
        assert_eq!(check.api_authority_before, Some(B0 + 600));
        assert!(!check.boundary_advanced);
        assert_eq!(check.request_generation, Some(10));
        assert_eq!(check.tail_reached_start, Some(B0 + 11 * 60));
    }

    #[test]
    fn uc4_malformed_tail_never_deletes_prior_rows_or_advances_boundary() {
        let p = prior();
        for end_signal in [None, Some(EndSignal::TrContN)] {
            let mut t = tail(B0 + 13 * 60, (7..14).filter(|m| *m != 8)
                .map(|m| bar(B0 + m * 60, 100.0 + m as f64)).collect(), true);
            t.parse_errors = 1; // The missing minute 8 row failed to parse.
            t.end_signal = end_signal;
            let Tail::NotApplied(check) = splice(&p, t) else { panic!("malformed tail applied"); };
            assert_eq!(check.state, "error");
            assert_eq!(check.reason, "tail_parse_failed");
            assert_eq!(check.api_authority_before, boundary_of(&p));
            assert!(!check.boundary_advanced);
            assert_eq!(check.corrected.prior_only, 0);
            assert!(check.journal_id.is_none());
        }
    }

    #[test]
    fn uc4_full_listing_tail_is_a_full_observation() {
        let p = prior();
        let mut t = tail(B0 + 12 * 60, (0..12).map(|m| bar(B0 + m * 60, 100.0 + m as f64)).collect(), false);
        t.truncated = false;
        t.end_signal = Some(EndSignal::TrContN);
        let Tail::Connected { fetch, check, .. } = splice(&p, t) else {
            panic!("connected");
        };
        assert_eq!(check.corrected.matched, 10);
        assert_eq!(fetch.candles.len(), 12);
        assert_eq!(fetch.request_generation, 20);
    }

    #[test]
    fn uc4_older_tail_never_moves_the_boundary_back() {
        let p = prior();
        let Tail::NotApplied(check) = splice(&p, tail(B0 + 60, vec![bar(B0, 1.0)], true)) else {
            panic!("rejected");
        };
        assert_eq!(check.reason, "tail_older_than_prior");
        assert_eq!(check.api_authority_before, Some(B0 + 600));
    }

    #[test]
    fn uc4_journal_entry_shape() {
        let p = prior();
        let mut rows: Vec<_> = (9..12).map(|m| bar(B0 + m * 60, 100.0 + m as f64)).collect();
        rows[0].volume = 77.0;
        let t = tail(B0 + 12 * 60, rows, true);
        let Tail::Connected { check, findings, .. } = splice(&p, t.clone()) else {
            panic!();
        };
        let entry = journal_entry("AAPL", "82", &t, &check, &findings, "pc-1", B0 + 12 * 60);
        assert_eq!(entry["contract"], "uc3_reconcile_journal_v1");
        assert_eq!(entry["event"], "periodic_correction");
        assert_eq!(entry["counts"]["price_mismatch"], 1);
        assert_eq!(entry["findings"][0]["fields"], json!(["volume"]));
        assert_eq!(entry["boundary"]["before"], B0 + 600);
        assert_eq!(entry["boundary"]["after"], B0 + 720);
        assert_eq!(entry["api"]["price_basis"], "provider_intraday");
        let mut failed = t;
        failed.parse_errors = 1;
        let check = Check::not_applied("error", "tail_parse_failed", Some(&p), failed.pages);
        let failure = failure_journal_entry("AAPL", "82", &failed, &check, "pcf-1", B0 + 12 * 60);
        assert_eq!(failure["event"], "periodic_check_failure");
        assert_eq!(failure["outcome"], "failed");
        assert_eq!(failure["api"]["parse_errors"], 1);
        assert_eq!(failure["boundary"]["before"], failure["boundary"]["after"]);
        assert_eq!(failure["retained_prior"], true);
    }
}
