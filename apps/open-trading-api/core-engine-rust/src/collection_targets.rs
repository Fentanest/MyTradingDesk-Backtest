//! 수집 대상(국장·미장) 저장소 — 코어가 유일한 기록자다(PLAN-v0.3 §3.1, C1).
//!
//! - 위치: `{DATA_ROOT}/shared/collection-targets/{kr,us}.json`
//!   (`{ version, mode:"all"|"list", symbols:[{code, exchange?, added_at}], updated_at, migrated_from? }`)
//! - 쓰기는 원자적이고 한 잠금([`TARGETS_LOCK`]) 아래 직렬화한다. 휴지통 판정(C4)도
//!   같은 잠금을 쓴다.
//! - 이행: 파일이 없으면 기동 시 국장·미장 모두 `mode:"all"` 로 한 번 기록한다
//!   (사용자 결정 2026-10-22 9번). 첫 미장 캠페인보다 먼저 불린다(`main.rs`).
//! - 파일이 없거나 깨졌으면 **모름**이다. 빈 목록으로 읽지 않는다(모름≠0).
//!
//! Automatic equity selection uses target membership and deletion history; explicit requests validate identity.
//! 여기 한 곳에 둔다. 추가 → 새 요청 즉시 시작, 빼기(목록 모드에서 대상 밖이 됨) →
//! 그 종목 equity 요청을 `target_removed` 로 은퇴, 종목별 진행 읽기 API.
//! 정기 작업 연결(C3), 휴지통 기록·필터(C4)는 이 판정을 쓰는 쪽에서 붙인다.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{anyhow, Context, Result};
use axum::{
    extract::{Path as UrlPath, State},
    http::StatusCode,
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Market {
    Kr,
    Us,
}

const LEGACY_SCHEMA_VERSION: u32 = 1;
const SCHEMA_VERSION: u32 = 2;
const KR_MINUTE_PERIODS: &[&str] = &["1m"];
const US_MINUTE_PERIODS: &[&str] = &["1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m"];
const MINUTE_DISABLED: &str = "분봉 수집 꺼짐";

impl Market {
    fn supported_minute_periods(self) -> &'static [&'static str] {
        match self {
            Self::Kr => KR_MINUTE_PERIODS,
            Self::Us => US_MINUTE_PERIODS,
        }
    }

    fn default_minute_periods(self) -> &'static [&'static str] {
        match self {
            Self::Kr => KR_MINUTE_PERIODS,
            Self::Us => &US_MINUTE_PERIODS[..7],
        }
    }

    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "kr" => Some(Self::Kr),
            "us" => Some(Self::Us),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Kr => "kr",
            Self::Us => "us",
        }
    }

    /// 적재 원장의 equity 자산 이름.
    pub(crate) fn equity_asset(self) -> &'static str {
        match self {
            Self::Kr => "equity_kr",
            Self::Us => "equity_us",
        }
    }

    /// equity 자산 → 시장. 지수·채권·파생은 수집 대상 메뉴 밖이다(계획 범위 밖).
    pub(crate) fn from_equity_asset(asset: &str) -> Option<Self> {
        match asset {
            "equity_kr" => Some(Self::Kr),
            "equity_us" => Some(Self::Us),
            _ => None,
        }
    }

    /// 이행 기록의 출처 — 이 저장소가 생기기 전 무엇이 대상이었나.
    fn migrated_from(self) -> &'static str {
        match self {
            // 국장 정기 갱신·백필은 마스터 전 종목을 돌았다.
            Self::Kr => "pre_targets_kr_master_all",
            // 미장은 사용자 결정 9번(2026-10-22): 초기 상태 = 전체(분봉 포함).
            Self::Us => "user_decision_20261022_us_all",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    All,
    List,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct TargetSymbol {
    pub code: String,
    /// 미장만: 매니페스트의 거래소 토큰(NAS/NYS/AMS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exchange: Option<String>,
    pub added_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ExcludedSymbol {
    pub code: String,
    pub excluded_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct CollectionTargets {
    pub version: u64,
    #[serde(default = "legacy_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_minute_collection")]
    pub minute_collection_default: bool,
    #[serde(default)]
    pub minute_periods: Option<Vec<String>>,
    #[serde(default)]
    pub symbol_minute_overrides: BTreeMap<String, bool>,
    pub mode: Mode,
    pub symbols: Vec<TargetSymbol>,
    #[serde(default)]
    pub excluded_symbols: Vec<ExcludedSymbol>,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrated_from: Option<String>,
}

fn legacy_schema_version() -> u32 {
    LEGACY_SCHEMA_VERSION
}

fn default_minute_collection() -> bool {
    true
}

impl CollectionTargets {
    pub(crate) fn minute_periods(&self, market: Market) -> impl Iterator<Item = &str> + '_ {
        let saved = self.minute_periods.as_deref();
        saved
            .into_iter()
            .flatten()
            .map(String::as_str)
            .chain(market.default_minute_periods().iter().copied().filter(move |_| saved.is_none()))
    }

    pub(crate) fn is_excluded(&self, code: &str) -> bool {
        self.excluded_symbols.iter().any(|row| row.code == code)
    }
}

/// 수집 대상 변경(그리고 C4 의 삭제 판정·휴지통 기록)을 직렬화하는 단일 잠금.
pub(crate) static TARGETS_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn path(data_root: &str, market: Market) -> PathBuf {
    Path::new(data_root)
        .join("shared/collection-targets")
        .join(format!("{}.json", market.as_str()))
}

fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// 수집 대상을 읽는다. 없음·읽기 실패·형식 오류는 모두 오류다(빈 목록이 아니다).
pub(crate) fn load(data_root: &str, market: Market) -> Result<CollectionTargets> {
    let path = path(data_root, market);
    let bytes = std::fs::read(&path)
        .with_context(|| format!("collection targets unavailable: {}", path.display()))?;
    let mut doc: CollectionTargets = serde_json::from_slice(&bytes)
        .with_context(|| format!("collection targets malformed: {}", path.display()))?;
    doc.minute_periods.get_or_insert_with(|| {
        market.default_minute_periods().iter().map(|period| (*period).to_owned()).collect()
    });
    Ok(doc)
}

fn write(data_root: &str, market: Market, doc: &CollectionTargets) -> Result<()> {
    let text = serde_json::to_string_pretty(doc)?;
    crate::backfill_util::write_atomic(&path(data_root, market), &text)
}

/// [`TARGETS_LOCK`] 을 잡는다. 순서: 이 잠금 → 적재 원장 잠금(등록·은퇴 모두 같은 순서).
pub(crate) fn lock() -> Result<MutexGuard<'static, ()>> {
    TARGETS_LOCK
        .lock()
        .map_err(|_| anyhow!("collection targets lock poisoned"))
}

// ---------------------------------------------------------------------------
// 입구 판정(C2, PLAN-v0.3 §3.2) — equity 새 적재 = 수집 대상 ∧ ¬휴지통
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MinuteLegDecision {
    Admitted,
    NotTarget,
    Trashed,
    Unknown(String),
    MinuteDisabled(&'static str),
}

impl MinuteLegDecision {
    fn as_admission(&self) -> Admission {
        match self {
            Self::Admitted => Admission::Admitted,
            Self::NotTarget => Admission::NotTarget,
            Self::Trashed => Admission::Trashed,
            Self::Unknown(_) => Admission::Unknown(String::new()),
            Self::MinuteDisabled(_) => Admission::Admitted,
        }
    }

    pub(crate) fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::MinuteDisabled(reason) => Some(reason),
            _ => self.as_admission().refusal(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Admission {
    Admitted,
    /// 목록 모드에서 목록 밖, 또는 마스터·매니페스트 밖, 또는 수집 제외 종목.
    NotTarget,
    Trashed,
    /// 대상 파일·마스터를 읽을 수 없음 — 모름은 허용이 아니다.
    Unknown(String),
}

impl Admission {
    /// 거부 사유(결손 응답에 싣는 짧은 문구 — 내부 경로는 싣지 않는다). 허용이면 `None`.
    pub(crate) fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::Admitted => None,
            Self::NotTarget => Some("수집 대상 아님"),
            Self::Trashed => Some("휴지통"),
            Self::Unknown(_) => Some(TARGET_UNKNOWN_REASON),
        }
    }
}

/// 수집 대상 파일을 읽지 못해 판정할 수 없을 때의 거부 사유(정책 OFF 가 아닌 읽기 실패).
pub(crate) const TARGET_UNKNOWN_REASON: &str = "수집 대상 확인 불가";

/// 입구 판정이 equity 새 적재를 거부했다(요청을 만들지 않았다).
#[derive(Debug)]
pub(crate) struct NotCollected {
    pub reason: String,
}

impl std::fmt::Display for NotCollected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "not_collected: {}", self.reason)
    }
}

impl std::error::Error for NotCollected {}

/// 거부 오류에서 사유를 꺼낸다(원장 등록 경로의 `anyhow` 오류).
pub(crate) fn not_collected_reason(error: &anyhow::Error) -> Option<&str> {
    error
        .downcast_ref::<NotCollected>()
        .map(|refusal| refusal.reason.as_str())
}

/// 정책 거절이 아니라 수집 대상 파일을 읽지 못해 판정 불가인 경우(일시적 읽기 실패).
pub(crate) fn not_collected_is_unreadable(error: &anyhow::Error) -> bool {
    not_collected_reason(error) == Some(TARGET_UNKNOWN_REASON)
}

/// 문자열로만 전달되는 경로(결손 요청 sink)에서 거부 사유를 꺼낸다.
pub(crate) fn not_collected_in_message(message: &str) -> Option<&str> {
    message
        .find("not_collected: ")
        .map(|start| &message[start + "not_collected: ".len()..])
}

/// 한 종목 판정(정규화된 코드). 입구 판정과 실효 집합(C3)이 **같은 함수**를 쓴다 —
/// 실효 집합 = 전체 모드면 마스터(미장 매니페스트) 전부, 목록 모드면 목록 ∩ 마스터,
/// 국장 수집 제외 종목은 언제나 대상 밖, 휴지통은 뺀다.
fn judge(
    data_root: &str,
    market: Market,
    doc: &CollectionTargets,
    known: &KnownSymbols,
    code: &str,
) -> Admission {
    match crate::candle_trash::is_trashed(data_root, market, code) {
        Ok(true) => return Admission::Trashed,
        Err(error) => return Admission::Unknown(error.to_string()),
        Ok(false) => {}
    }
    judge_membership(market, doc, known, code)
}

fn judge_membership(market: Market, doc: &CollectionTargets, known: &KnownSymbols, code: &str) -> Admission {
    if market == Market::Kr && crate::candle_store::is_ingestion_excluded(code) {
        return Admission::NotTarget;
    }
    if doc.mode == Mode::All && doc.is_excluded(code) {
        return Admission::NotTarget;
    }
    if doc.mode == Mode::List && !doc.symbols.iter().any(|row| row.code == code) {
        return Admission::NotTarget;
    }
    if !known.contains_key(code) {
        return Admission::NotTarget;
    }
    Admission::Admitted
}

/// Read-only projection snapshot: atomic documents, one master read, no per-row
/// target lock or file IO. Mutations still revalidate under TARGETS_LOCK.
pub(crate) fn projection_targets(root: &str, market: Market) -> Result<BTreeSet<String>> {
    let doc = load(root, market)?;
    projection_targets_in_doc(root, market, &doc)
}

/// Read-only O(1) single-symbol projection check for stored-data queries.
/// Mirrors `projection_targets` membership without building a market-wide set.
pub(crate) fn is_effective_projection(root: &str, market: Market, code: &str) -> Result<bool> {
    let doc = load(root, market)?;
    let known = known_symbols(root, market).map_err(|e| anyhow!("{e:?}"))?;
    Ok(judge_membership(market, &doc, &known, code) == Admission::Admitted)
}

/// Locked single-symbol effective membership check. Unreadable inputs fail
/// closed as `Err`; invalid, out-of-target, excluded, or trashed codes are
/// `Ok(false)`.
pub(crate) fn is_effective(data_root: &str, market: Market, raw: &str) -> Result<bool> {
    let _guard = lock()?;
    let Some(code) = normalize_code(market, raw) else {
        return Ok(false);
    };
    let doc = load(data_root, market)?;
    let known = known_symbols(data_root, market).map_err(|error| match error {
        TargetError::Unavailable(detail) => anyhow!("{detail}"),
        other => anyhow!("{other:?}"),
    })?;
    match judge(data_root, market, &doc, &known, &code) {
        Admission::Admitted => Ok(true),
        Admission::NotTarget | Admission::Trashed => Ok(false),
        Admission::Unknown(detail) => Err(anyhow!("{detail}")),
    }
}

fn projection_targets_in_doc(root: &str, market: Market, doc: &CollectionTargets) -> Result<BTreeSet<String>> {
    let known = known_symbols(root, market).map_err(|e| anyhow!("{e:?}"))?;
    let candidates: BTreeSet<_> = if doc.mode == Mode::All {
        known
            .keys()
            .filter(|code| !doc.is_excluded(code))
            .cloned()
            .collect()
    } else {
        doc.symbols.iter().filter(|s| known.contains_key(&s.code)).map(|s| s.code.clone()).collect()
    };
    Ok(candidates.into_iter().filter(|code| market != Market::Kr || !crate::candle_store::is_ingestion_excluded(code)).collect())
}

/// 잠금을 쥔 쪽이 부르는 판정.
pub(crate) fn admission_locked(data_root: &str, market: Market, raw: &str) -> Admission {
    match admitted_snapshot_locked(data_root, market, raw) {
        Ok(_) => Admission::Admitted,
        Err(admission) => admission,
    }
}

fn admitted_snapshot_locked(
    data_root: &str,
    market: Market,
    raw: &str,
) -> Result<(CollectionTargets, String), Admission> {
    let code = normalize_code(market, raw).ok_or(Admission::NotTarget)?;
    if market == Market::Kr && crate::candle_store::is_ingestion_excluded(&code) {
        return Err(Admission::NotTarget);
    }
    let doc = load(data_root, market)
        .map_err(|error| Admission::Unknown(format!("{error:#}")))?;
    let known = known_symbols(data_root, market).map_err(|error| match error {
        TargetError::Unavailable(detail) => Admission::Unknown(detail),
        other => Admission::Unknown(format!("{other:?}")),
    })?;
    match judge(data_root, market, &doc, &known, &code) {
        Admission::Admitted => Ok((doc, code)),
        other => Err(other),
    }
}

/// 분봉 설정만 판정한다. 호출자는 문서와 동일한 잠금 아래 대상 자격을 확인한다.
pub(crate) fn is_minute_enabled_in_doc(doc: &CollectionTargets, market: Market, raw: &str) -> bool {
    normalize_override_key(market, raw).is_some_and(|code| {
        doc.symbol_minute_overrides.get(&code).copied().unwrap_or(doc.minute_collection_default)
    })
}

pub(crate) fn is_period_enabled_in_doc(
    doc: &CollectionTargets,
    market: Market,
    code: &str,
    period: &str,
) -> bool {
    matches!(period, "D" | "W" | "M" | "Y")
        || (market.supported_minute_periods().contains(&period)
            && doc.minute_periods(market).any(|enabled| enabled == period)
            && is_minute_enabled_in_doc(doc, market, code))
}

pub(crate) fn evaluate_minute_leg(
    data_root: &str,
    market: Market,
    code: &str,
    period: &str,
) -> MinuteLegDecision {
    match lock() {
        Ok(_guard) => evaluate_minute_leg_locked(data_root, market, code, period),
        Err(error) => MinuteLegDecision::Unknown(format!("{error:#}")),
    }
}

/// 대상 자격과 주기 정책을 동일 문서에서 읽는다. 호출자는 TARGETS_LOCK을 쥔다.
pub(crate) fn evaluate_minute_leg_locked(
    data_root: &str,
    market: Market,
    code: &str,
    period: &str,
) -> MinuteLegDecision {
    // A `UsSecurityKey` is a physical identity fixed by the identity map, not a
    // ticker membership query. Evaluate its own trash state and override.
    if market == Market::Us {
        if let Some(key) = normalize_override_key(market, code) {
            if key.parse::<crate::us_ticker_identity::UsSecurityKey>().is_ok() {
                match crate::candle_trash::is_trashed(data_root, market, &key) {
                    Ok(true) => return MinuteLegDecision::Trashed,
                    Err(error) => return MinuteLegDecision::Unknown(error.to_string()),
                    Ok(false) => {}
                }
                let doc = match load(data_root, market) {
                    Ok(doc) => doc,
                    Err(error) => return MinuteLegDecision::Unknown(format!("{error:#}")),
                };
                return if is_period_enabled_in_doc(&doc, market, &key, period) {
                    MinuteLegDecision::Admitted
                } else {
                    MinuteLegDecision::MinuteDisabled(MINUTE_DISABLED)
                };
            }
        }
    }
    match admitted_snapshot_locked(data_root, market, code) {
        Ok((doc, code)) => {
            if is_period_enabled_in_doc(&doc, market, &code, period) {
                MinuteLegDecision::Admitted
            } else {
                MinuteLegDecision::MinuteDisabled(MINUTE_DISABLED)
            }
        }
        Err(Admission::NotTarget) => MinuteLegDecision::NotTarget,
        Err(Admission::Trashed) => MinuteLegDecision::Trashed,
        Err(Admission::Unknown(detail)) => MinuteLegDecision::Unknown(detail),
        Err(Admission::Admitted) => unreachable!("admitted snapshots return Ok"),
    }
}

/// Automatic selection fails closed when membership cannot be read.
pub(crate) fn automatic_admission(data_root: &str, market: Market, code: &str) -> Admission {
    match lock() {
        Ok(_guard) => admission_locked(data_root, market, code),
        Err(error) => Admission::Unknown(format!("{error:#}")),
    }
}

/// Explicit requests validate identity, independently of automatic membership.
pub(crate) fn equity_admission(_root: &str, market: Market, code: &str) -> Admission {
    if normalize_code(market, code).is_some() { Admission::Admitted }
    else { Admission::Unknown("invalid_symbol".into()) }
}
pub(crate) fn admit_requested_equity_locked(market: Market, code: &str) -> Result<MutexGuard<'static, ()>> {
    anyhow::ensure!(normalize_code(market, code).is_some(), "invalid_symbol");
    lock()
}

/// 수집 대상 실효 집합(C3, PLAN-v0.3 §3.3) — 정기 갱신·백필·딥닝·기간 완성·분봉
/// 구성원의 유일한 입력. 캠페인이 시작할 때 **한 번** 계산해 동결한다.
#[derive(Clone, Debug)]
pub(crate) struct EffectiveSet {
    pub codes: BTreeSet<String>,
    /// 실효 집합의 해시(국장 `universe_proof_id`). 목록·마스터·휴지통이 바뀌어
    /// 구성원이 달라지면 값이 달라진다.
    pub proof_id: String,
}

impl EffectiveSet {
    pub(crate) fn contains(&self, code: &str) -> bool {
        self.codes.contains(code.trim().to_ascii_uppercase().as_str())
    }
}

/// 실효 집합을 계산한다. 대상 파일·마스터를 읽을 수 없으면 오류(모름 — 빈 집합이 아니다).
pub(crate) fn effective_set(data_root: &str, market: Market) -> Result<EffectiveSet> {
    let _guard = lock()?;
    effective_set_locked(data_root, market)
}

/// [`TARGETS_LOCK`] 을 이미 쥔 쪽(from-scratch 재시작)이 부른다.
pub(crate) fn effective_set_locked(data_root: &str, market: Market) -> Result<EffectiveSet> {
    let doc = load(data_root, market)?;
    let codes = effective_codes(data_root, market, &doc)?;
    let mut digest = Sha256::new();
    digest.update(format!("collection-targets-v1|{}", market.as_str()));
    for code in &codes {
        digest.update(b"\n");
        digest.update(code.as_bytes());
    }
    Ok(EffectiveSet {
        codes,
        proof_id: hex::encode(digest.finalize()),
    })
}

/// 주어진 대상 문서의 실효 집합 구성원.
fn effective_codes(
    data_root: &str,
    market: Market,
    doc: &CollectionTargets,
) -> Result<BTreeSet<String>> {
    let known = known_symbols(data_root, market).map_err(|error| match error {
        TargetError::Unavailable(detail) => anyhow!(detail),
        other => anyhow!("{other:?}"),
    })?;
    Ok(known
        .keys()
        .filter(|code| judge(data_root, market, doc, &known, code) == Admission::Admitted)
        .cloned()
        .collect())
}

// ---------------------------------------------------------------------------
// 목록→전체 전환의 즉시 적재(BT-C3-F1, 결정 7 — 총괄 판정): 전환 직전 실효 집합에 없던
// 종목의 백필 완료 키를 지우고 그 시장의 백필 캠페인을 즉시 시작한다. 적재 요청 원장
// (register_added)으로 수만 건을 넣지 않는다. 지울 종목은 이 파일에 먼저 영속하고(대상 파일
// 쓰기 전, 같은 잠금 아래), 캠페인이 시작할 때 키를 지운 뒤 비운다 — 재기동·왕복 전환에도
// 멱등이다(합집합으로 쌓이고, 적용이 끝나야 지운다).
// ---------------------------------------------------------------------------

#[derive(Default, Serialize, Deserialize)]
struct Reseed {
    symbols: BTreeSet<String>,
    #[serde(default)]
    applied_keys: BTreeSet<String>,
}

fn reseed_path(data_root: &str, market: Market) -> PathBuf {
    Path::new(data_root)
        .join("shared/collection-targets")
        .join(format!("reseed-{}.json", market.as_str()))
}

/// 백필 캠페인이 다시 받아야 할(완료 키를 지울) 종목. 파일이 없으면 빈 집합.
pub(crate) fn reseed_pending(data_root: &str, market: Market) -> Result<BTreeSet<String>> {
    match std::fs::read(reseed_path(data_root, market)) {
        Ok(bytes) => Ok(serde_json::from_slice::<Reseed>(&bytes)
            .context("reseed file malformed")?
            .symbols),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error).context("reseed file unreadable"),
    }
}

fn write_reseed(data_root: &str, market: Market, symbols: BTreeSet<String>) -> Result<()> {
    let path = reseed_path(data_root, market);
    if symbols.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        };
    }
    let mut doc = load_reseed(data_root, market)?;
    doc.applied_keys.retain(|key| key.split(':').nth(1).is_some_and(|code| symbols.contains(code)));
    doc.symbols = symbols;
    crate::backfill_util::write_atomic(&path, &serde_json::to_string(&doc)?)
}

fn load_reseed(root: &str, market: Market) -> Result<Reseed> {
    match std::fs::read(reseed_path(root, market)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Reseed::default()),
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn reseed_applied_keys(root: &str) -> Result<BTreeSet<String>> {
    Ok(load_reseed(root, Market::Kr)?.applied_keys)
}
pub(crate) fn mark_reseed_keys(root: &str, keys: BTreeSet<String>) -> Result<()> {
    let _guard = lock()?;
    let mut doc = load_reseed(root, Market::Kr)?;
    doc.applied_keys.extend(keys.into_iter().filter(|key| key.split(':').nth(1).is_some_and(|code| doc.symbols.contains(code))));
    crate::backfill_util::write_atomic(&reseed_path(root, Market::Kr), &serde_json::to_string(&doc)?)
}

/// 캠페인이 `applied` 의 완료 키를 영속적으로 지운 뒤 부른다(그 사이 더해진 종목은 남긴다).
pub(crate) fn finish_reseed(data_root: &str, market: Market, applied: &BTreeSet<String>) -> Result<()> {
    let _guard = lock()?;
    let rest = reseed_pending(data_root, market)?
        .into_iter()
        .filter(|code| !applied.contains(code))
        .collect();
    write_reseed(data_root, market, rest)
}

/// 모드가 전체가 되는 변경(쓰기 전, 잠금 아래): 디스크의 옛 문서 기준 실효 집합에 없던
/// 새 실효 집합 종목을 재적재 대상으로 쌓는다. 직전에도 대상이던 종목은 건드리지 않는다.
fn record_reseed_locked(data_root: &str, market: Market, next: &CollectionTargets) -> Result<usize> {
    if next.mode != Mode::All {
        return Ok(0);
    }
    let before = effective_codes(data_root, market, &load(data_root, market)?)?;
    crate::candle_trash::restore_targets_locked(data_root, market, next, "mode_all")?;
    let after = effective_codes(data_root, market, next)?;
    let newly: BTreeSet<String> = after.difference(&before).cloned().collect();
    if newly.is_empty() {
        return Ok(0);
    }
    let count = newly.len();
    let mut symbols = reseed_pending(data_root, market)?;
    symbols.extend(newly);
    write_reseed(data_root, market, symbols)?;
    Ok(count)
}

/// 재적재 대상이 남았고 모드가 전체면 그 시장의 백필 캠페인을 시작한다. 이미 돌고
/// 있으면 false — 30초 틱([`spawn_reseed_tick`])이 잠금이 빌 때 다시 부른다.
pub(crate) fn start_reseed(state: &Arc<crate::state::EngineState>, market: Market) -> bool {
    let pending = match reseed_pending(&state.data_root, market) {
        Ok(pending) => pending,
        Err(error) => {
            tracing::warn!(market = market.as_str(), "reseed pending unreadable: {error:#}");
            return false;
        }
    };
    if pending.is_empty()
        || !load(&state.data_root, market).is_ok_and(|doc| doc.mode == Mode::All)
    {
        return false;
    }
    match market {
        Market::Us => crate::us_candle_store::start_target_campaign(state.clone(), "reseed"),
        Market::Kr => crate::candle_store::start_reseed_backfill(state.clone()),
    }
}

/// 재기동·잠금 경합에도 재적재가 유실되지 않게 30초마다 남은 대상을 확인한다.
pub(crate) fn spawn_reseed_tick(state: Arc<crate::state::EngineState>) {
    use crate::candle_store::collection_gate as gate;
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = gate::wait_for_shutdown(&state.data_root) => return,
                _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
            }
            for market in [Market::Kr, Market::Us] {
                if gate::is_shutting_down(&state.data_root) {
                    return;
                }
                start_reseed(&state, market);
            }
        }
    });
}

/// 레그 실행 직전 판정(C3, §3.3): 동결 계획의 레그가 지금 빠졌는가(목록 밖·휴지통).
/// 마스터·수집 제외는 동결할 때 이미 걸렀으므로 보지 않는다. 빠졌으면 정산 근거
/// (대상 파일 해시)를 돌려준다. 대상 파일을 읽을 수 없으면 빼기의 증거가 없으므로
/// 동결 판정을 그대로 둔다(`None`) — 같은 상황의 새 캠페인은 시작하지 않는다.
pub(crate) fn leg_removed(data_root: &str, market: Market, code: &str) -> Option<String> {
    let path = path(data_root, market);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(market = market.as_str(), code, "collection targets unreadable at leg: {error}");
            return None;
        }
    };
    let doc: CollectionTargets = match serde_json::from_slice(&bytes) {
        Ok(doc) => doc,
        Err(error) => {
            tracing::warn!(market = market.as_str(), code, "collection targets malformed at leg: {error}");
            return None;
        }
    };
    let code = normalize_code(market, code)?;
    let removed = !listed_or_all(&doc, &code)
        || crate::candle_trash::is_trashed(data_root, market, &code).unwrap_or(true);
    removed.then(|| {
        format!(
            "collection_targets:{}",
            crate::util::sha256_hex(&[bytes, crate::candle_trash::proof_bytes(data_root, market, &code)].concat())
        )
    })
}

/// equity 새 적재 입구 판정 — 원장 등록(모든 요청 출처·WAL Abort 재큐)이 부른다.
/// 잠금을 쥔 채 판정하고, 허용이면 잠금을 돌려준다(호출자는 요청을 원장에 넣을 때까지
/// 쥔다 — 빼기 은퇴와 엇갈려 대상 밖 요청이 남지 않게). 지수·채권·파생은 판정 밖.
pub(crate) fn admit_equity_locked(
    data_root: &str,
    market: Market,
    code: &str,
) -> Result<MutexGuard<'static, ()>> {
    let (guard, admission) = match lock() {
        Ok(guard) => {
            let admission = admission_locked(data_root, market, code);
            (Some(guard), admission)
        }
        Err(error) => (None, Admission::Unknown(format!("{error:#}"))),
    };
    if let Admission::Unknown(detail) = &admission {
        tracing::warn!(market = market.as_str(), code, "collection target admission unknown: {detail}");
    }
    match (admission.refusal(), guard) {
        (None, Some(guard)) => Ok(guard),
        (reason, _) => Err(anyhow::Error::new(NotCollected {
            reason: reason.unwrap_or(TARGET_UNKNOWN_REASON).to_string(),
        })),
    }
}

/// 변경 뒤 문서 기준으로 그 종목이 여전히 대상인가(은퇴 판정용 — 마스터는 보지 않는다:
/// 목록 변경이 대상에서 빼는 종목만 은퇴시키고, 마스터 밖 종목은 입구에서 이미 막힌다).
pub(crate) fn listed_or_all(doc: &CollectionTargets, code: &str) -> bool {
    match doc.mode {
        Mode::All => !doc.is_excluded(code),
        Mode::List => doc.symbols.iter().any(|row| row.code == code),
    }
}

/// 이행 기록 — 파일이 없는 시장만 `mode:"all"` 로 만든다. 있는 파일은 건드리지
/// 않는다(깨진 파일도 덮지 않는다 — 읽는 쪽이 모름으로 막는다).
pub(crate) fn ensure_migrated(data_root: &str) -> Result<()> {
    let _guard = TARGETS_LOCK
        .lock()
        .map_err(|_| anyhow!("collection targets lock poisoned"))?;
    for market in [Market::Kr, Market::Us] {
        let path = path(data_root, market);
        match std::fs::symlink_metadata(&path) {
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("stat {}", path.display()));
            }
        }
        let now = now_rfc3339();
        write(
            data_root,
            market,
            &CollectionTargets {
                version: 1,
                schema_version: SCHEMA_VERSION,
                minute_collection_default: default_minute_collection(),
                minute_periods: Some(market.default_minute_periods().iter().map(|period| (*period).to_owned()).collect()),
                symbol_minute_overrides: BTreeMap::new(),
                mode: Mode::All,
                symbols: Vec::new(),
                excluded_symbols: Vec::new(),
                updated_at: now,
                migrated_from: Some(market.migrated_from().to_string()),
            },
        )?;
        tracing::info!(
            market = market.as_str(),
            "collection targets migrated: mode=all"
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 변경
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub(crate) enum TargetError {
    /// 저장소·마스터를 읽을 수 없음(모름) — 503.
    Unavailable(String),
    /// 요청 형식 오류 — 400.
    BadRequest(String),
    /// 추가 거부(종목별 사유) — 422. 아무것도 쓰지 않았다.
    Rejected(Vec<Value>),
    /// 목록에 없는 종목 빼기 — 404.
    NotListed(String),
    VersionConflict(u64),
    MinutePolicyRejected(Vec<Value>),
}

impl TargetError {
    fn into_response(self) -> (StatusCode, Json<Value>) {
        match self {
            Self::Unavailable(message) => (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"status": "error", "message": message})),
            ),
            Self::BadRequest(message) => (
                StatusCode::BAD_REQUEST,
                Json(json!({"status": "error", "message": message})),
            ),
            Self::Rejected(rejected) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({
                    "status": "error",
                    "message": "추가할 수 없는 종목이 있다(아무것도 바꾸지 않음)",
                    "rejected": rejected,
                })),
            ),
            Self::VersionConflict(version) => (
                StatusCode::CONFLICT,
                Json(json!({"status": "error", "message": "봉 수집 설정이 변경되었습니다. 다시 조회해 주세요.", "version": version})),
            ),
            Self::MinutePolicyRejected(rejected) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"status": "error", "message": "설정을 변경할 수 없는 종목이 있습니다.", "rejected": rejected})),
            ),
            Self::NotListed(code) => (
                StatusCode::NOT_FOUND,
                Json(json!({"status": "error", "message": "목록에 없음", "code": code})),
            ),
        }
    }
}

fn unavailable(error: anyhow::Error) -> TargetError {
    TargetError::Unavailable(format!("{error:#}"))
}

/// 잠금 아래에서 읽고·바꾸고·쓴다. `apply` 가 `false` 를 돌려주면 바뀐 것이 없어
/// 쓰지 않는다(판도 그대로). `before_write` 는 바뀐 문서로 **쓰기 전에, 같은 잠금
/// 아래에서** 불린다 — 빼기 은퇴가 실패하면 대상 파일도 바꾸지 않는다(다시 시도가
/// 같은 은퇴를 반복해 수렴한다).
fn mutate(
    data_root: &str,
    market: Market,
    apply: impl FnOnce(&mut CollectionTargets) -> Result<bool, TargetError>,
    before_write: impl FnOnce(&CollectionTargets) -> Result<(), TargetError>,
) -> Result<(CollectionTargets, bool), TargetError> {
    let _guard = lock().map_err(unavailable)?;
    let mut doc = load(data_root, market).map_err(unavailable)?;
    if !apply(&mut doc)? {
        return Ok((doc, false));
    }
    before_write(&doc)?;
    write_revision(data_root, market, &mut doc).map_err(unavailable)?;
    Ok((doc, true))
}

fn write_revision(data_root: &str, market: Market, doc: &mut CollectionTargets) -> Result<()> {
    doc.version = doc.version.checked_add(1).context("collection target revision exhausted")?;
    doc.schema_version = SCHEMA_VERSION;
    doc.updated_at = now_rfc3339();
    write(data_root, market, doc)
}

/// 휴지통 변경과 같은 TARGETS_LOCK 범위에서 호출한다.
pub(crate) fn clear_minute_overrides_locked(data_root: &str, market: Market, code: &str) -> Result<()> {
    let code = normalize_override_key(market, code).context("invalid collection target code")?;
    let mut doc = load(data_root, market)?;
    if doc.symbol_minute_overrides.remove(&code).is_some() {
        write_revision(data_root, market, &mut doc)?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct MinutePolicyBody {
    expected_version: Option<u64>,
    #[serde(flatten)]
    action: MinutePolicyAction,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum MinutePolicyAction {
    SetDefault { enabled: bool },
    BulkAll { enabled: bool },
    BulkSelected { codes: Vec<String>, enabled: bool },
    SetPeriods { periods: Vec<String> },
}

fn set_minute_policy(
    data_root: &str,
    market: Market,
    body: MinutePolicyBody,
) -> Result<(CollectionTargets, bool), TargetError> {
    mutate(data_root, market, |doc| {
        if body.expected_version.is_some_and(|version| version != doc.version) {
            return Err(TargetError::VersionConflict(doc.version));
        }
        match body.action {
            MinutePolicyAction::SetDefault { enabled } => {
                Ok(std::mem::replace(&mut doc.minute_collection_default, enabled) != enabled)
            }
            MinutePolicyAction::BulkAll { enabled } => {
                let changed = doc.minute_collection_default != enabled || !doc.symbol_minute_overrides.is_empty();
                doc.minute_collection_default = enabled;
                doc.symbol_minute_overrides.clear();
                Ok(changed)
            }
            MinutePolicyAction::BulkSelected { codes, enabled } => {
                if codes.is_empty() {
                    return Err(TargetError::BadRequest("codes 가 비어 있음".into()));
                }
                let known = known_symbols(data_root, market)?;
                let mut selected = BTreeSet::new();
                let mut rejected = Vec::new();
                for raw in codes {
                    let Some(code) = normalize_override_key(market, &raw) else {
                        rejected.push(json!({"code": raw, "reason": "형식 오류"}));
                        continue;
                    };
                    // A valid `UsSecurityKey` is an explicit physical identity:
                    // its membership is already fixed by the identity map, so
                    // only the per-key trash gate applies here.
                    if market == Market::Us
                        && code.parse::<crate::us_ticker_identity::UsSecurityKey>().is_ok()
                    {
                        match crate::candle_trash::is_trashed(data_root, market, &code) {
                            Ok(true) => rejected.push(json!({"code": code, "reason": "휴지통"})),
                            Ok(false) => { selected.insert(code); }
                            Err(_) => {
                                return Err(TargetError::Unavailable(
                                    TARGET_UNKNOWN_REASON.to_string(),
                                ))
                            }
                        }
                        continue;
                    }
                    match judge(data_root, market, doc, &known, &code) {
                        Admission::Admitted => { selected.insert(code); }
                        Admission::Unknown(detail) => return Err(TargetError::Unavailable(detail)),
                        refusal => rejected.push(json!({"code": code, "reason": refusal.refusal()})),
                    }
                }
                if !rejected.is_empty() {
                    return Err(TargetError::MinutePolicyRejected(rejected));
                }
                let mut changed = false;
                for code in selected {
                    changed |= doc.symbol_minute_overrides.insert(code, enabled) != Some(enabled);
                }
                Ok(changed)
            }
            MinutePolicyAction::SetPeriods { periods } => {
                let supported = market.supported_minute_periods();
                if periods.is_empty()
                    || (market == Market::Kr && periods != ["1m"])
                    || periods.iter().any(|period| !supported.contains(&period.as_str()))
                {
                    return Err(TargetError::BadRequest("지원하는 분봉 주기를 선택해 주세요.".into()));
                }
                let periods = Some(supported.iter()
                    .filter(|period| periods.iter().any(|input| input == **period))
                    .map(|period| (*period).to_owned())
                    .collect());
                if doc.minute_periods == periods {
                    return Ok(false);
                }
                doc.minute_periods = periods;
                Ok(true)
            }
        }
    }, |_| Ok(()))
}

/// 모드 변경. `retire` 는 바뀐 문서로 불린다(목록 모드가 되면 목록 밖 종목의 요청 은퇴).
pub(crate) fn set_mode(
    data_root: &str,
    market: Market,
    mode: Mode,
    retire: impl FnOnce(&CollectionTargets) -> Result<(), TargetError>,
) -> Result<(CollectionTargets, bool), TargetError> {
    mutate(
        data_root,
        market,
        |doc| {
            if doc.mode == mode {
                return Ok(false);
            }
            doc.mode = mode;
            Ok(true)
        },
        retire,
    )
}

/// 국장 코드 형식(마스터 대조 전 거름). 신형 영숫자 코드(예: `0009K0`)도 받는다.
fn normalize_kr_code(raw: &str) -> Option<String> {
    let code = raw.trim().to_ascii_uppercase();
    (!code.is_empty()
        && code.len() <= 12
        && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
    .then_some(code)
}

pub(crate) fn normalize_code(market: Market, raw: &str) -> Option<String> {
    match market {
        Market::Kr => normalize_kr_code(raw),
        Market::Us => crate::us_ticker_identity::normalize_symbol(raw),
    }
}

/// Minute-override identity. A US `UsSecurityKey` (up to the 96B grammar cap,
/// case preserved) is a first-class override key so two lives of one ticker
/// keep independent minute settings. Legacy tickers still use `normalize_code`.
pub(crate) fn normalize_override_key(market: Market, raw: &str) -> Option<String> {
    let raw = raw.trim();
    if market == Market::Us {
        if let Ok(key) = raw.parse::<crate::us_ticker_identity::UsSecurityKey>() {
            return Some(key.as_str().to_owned());
        }
    }
    normalize_code(market, raw)
}

/// 마스터 코드(국장) / 매니페스트 종목 → 거래소(미장).
type KnownSymbols = Arc<std::collections::BTreeMap<String, Option<String>>>;

/// 파일 정체성(장치·inode·크기·수정 시각). 원자적 교체는 새 inode 를 만든다.
type FileStamp = (u64, u64, u64, Option<std::time::SystemTime>);

/// 마스터·매니페스트 파싱 메모(BT-C2 검수 비차단 3) — 결손 등록·캠페인 계획마다
/// 같은 파일을 다시 파싱하지 않는다. 파일이 바뀌면(정체성이 다르면) 다시 읽는다.
static KNOWN_MEMO: Mutex<Option<std::collections::BTreeMap<PathBuf, (FileStamp, KnownSymbols)>>> =
    Mutex::new(None);

fn file_stamp(path: &Path) -> Option<FileStamp> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.dev(), meta.ino(), meta.len(), meta.modified().ok()))
}

/// 추가 검증 기준 — 국장 = KR 마스터 코드, 미장 = 매니페스트 종목 → 거래소.
/// 읽을 수 없거나 비어 있으면 모름(503)이다.
pub(crate) fn known_symbols(data_root: &str, market: Market) -> Result<KnownSymbols, TargetError> {
    let path = match market {
        Market::Kr => Path::new(data_root).join("shared/catalog/kr/symbols.json"),
        Market::Us => crate::us_candle_store::manifest_path(data_root),
    };
    let stamp = file_stamp(&path);
    if let Some(stamp) = &stamp {
        let memo = KNOWN_MEMO.lock().ok();
        if let Some((_, known)) = memo
            .as_ref()
            .and_then(|memo| memo.as_ref())
            .and_then(|memo| memo.get(&path))
            .filter(|(seen, _)| seen == stamp)
        {
            return Ok(known.clone());
        }
    }
    let known: KnownSymbols = Arc::new(read_known_symbols(data_root, market)?);
    if let (Some(stamp), Ok(mut memo)) = (stamp, KNOWN_MEMO.lock()) {
        memo.get_or_insert_with(Default::default)
            .insert(path, (stamp, known.clone()));
    }
    Ok(known)
}

fn read_known_symbols(
    data_root: &str,
    market: Market,
) -> Result<std::collections::BTreeMap<String, Option<String>>, TargetError> {
    match market {
        Market::Kr => {
            let path = Path::new(data_root).join("shared/catalog/kr/symbols.json");
            let bytes = std::fs::read(&path)
                .map_err(|e| TargetError::Unavailable(format!("국장 마스터를 읽을 수 없음: {e}")))?;
            let rows: Vec<crate::master::Symbol> = serde_json::from_slice(&bytes)
                .map_err(|e| TargetError::Unavailable(format!("국장 마스터 형식 오류: {e}")))?;
            if rows.is_empty() {
                return Err(TargetError::Unavailable("국장 마스터가 비어 있음".into()));
            }
            Ok(rows
                .into_iter()
                .map(|row| (row.code.trim().to_ascii_uppercase(), None))
                .collect())
        }
        Market::Us => {
            let rows = crate::us_candle_store::read_universe_manifest(data_root)
                .map_err(|e| TargetError::Unavailable(format!("미장 매니페스트를 읽을 수 없음: {e:#}")))?;
            if rows.is_empty() {
                return Err(TargetError::Unavailable("미장 매니페스트가 비어 있음".into()));
            }
            Ok(rows
                .into_iter()
                .map(|row| {
                    let exchange = Some(row.exchange.trim().to_ascii_uppercase())
                        .filter(|value| !value.is_empty());
                    (row.symbol, exchange)
                })
                .collect())
        }
    }
}

/// 여러 종목을 한 번에 추가한다. 하나라도 거부되면 아무것도 쓰지 않는다.
/// 이미 목록에 있는 종목은 건너뛰고 `already` 로 알린다.
pub(crate) fn add_symbols(
    data_root: &str,
    market: Market,
    codes: &[String],
) -> Result<(CollectionTargets, Vec<String>, Vec<String>), TargetError> {
    if codes.is_empty() {
        return Err(TargetError::BadRequest("codes 가 비어 있음".into()));
    }
    let known = known_symbols(data_root, market)?;
    let mut rejected = Vec::new();
    let mut wanted: Vec<(String, Option<String>)> = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in codes {
        let Some(code) = normalize_code(market, raw) else {
            rejected.push(json!({"code": raw, "reason": "형식 오류"}));
            continue;
        };
        if market == Market::Kr && crate::candle_store::is_ingestion_excluded(&code) {
            rejected.push(json!({"code": code, "reason": "수집 제외 종목"}));
            continue;
        }
        let Some(exchange) = known.get(&code) else {
            let reason = match market {
                Market::Kr => "국장 마스터에 없음",
                Market::Us => "미장 매니페스트에 없음",
            };
            rejected.push(json!({"code": code, "reason": reason}));
            continue;
        };
        if seen.insert(code.clone()) {
            wanted.push((code, exchange.clone()));
        }
    }
    if !rejected.is_empty() {
        return Err(TargetError::Rejected(rejected));
    }
    let mut added = Vec::new();
    let mut already = Vec::new();
    let (doc, _) = mutate(
        data_root,
        market,
        |doc| {
            let now = now_rfc3339();
            for (code, exchange) in wanted {
                crate::candle_trash::restore_locked(data_root, market, &code, "target_added", true).map_err(unavailable)?;
                if doc.symbols.iter().any(|row| row.code == code) {
                    already.push(code);
                    continue;
                }
                doc.symbols.push(TargetSymbol {
                    code: code.clone(),
                    exchange,
                    added_at: now.clone(),
                });
                added.push(code);
            }
            Ok(!added.is_empty())
        },
        |_| Ok(()),
    )?;
    Ok((doc, added, already))
}

fn mutate_normalized_symbol(
    data_root: &str,
    market: Market,
    raw: &str,
    edit: impl FnOnce(&mut CollectionTargets, &str) -> Result<bool, TargetError>,
    after: impl FnOnce(&CollectionTargets) -> Result<(), TargetError>,
) -> Result<(CollectionTargets, String), TargetError> {
    let code = normalize_code(market, raw)
        .ok_or_else(|| TargetError::BadRequest("종목 코드 형식 오류".into()))?;
    let (doc, _) = mutate(data_root, market, |doc| edit(doc, &code), after)?;
    Ok((doc, code))
}

fn retain_or_not_listed<T>(
    rows: &mut Vec<T>,
    code: &str,
    row_code: impl Fn(&T) -> &str,
) -> Result<(), TargetError> {
    let before = rows.len();
    rows.retain(|row| row_code(row) != code);
    if rows.len() == before {
        return Err(TargetError::NotListed(code.to_owned()));
    }
    Ok(())
}

/// 빼기. `retire` 는 바뀐 문서로 불린다(목록 모드면 그 종목 요청 은퇴, 전체 모드면
/// 여전히 대상이라 은퇴할 것이 없다).
pub(crate) fn remove_symbol(
    data_root: &str,
    market: Market,
    raw: &str,
    retire: impl FnOnce(&CollectionTargets) -> Result<(), TargetError>,
) -> Result<CollectionTargets, TargetError> {
    let (doc, _) = mutate_normalized_symbol(
        data_root,
        market,
        raw,
        |doc, code| {
            retain_or_not_listed(&mut doc.symbols, code, |row| &row.code)?;
            doc.symbol_minute_overrides.remove(code);
            Ok(true)
        },
        retire,
    )?;
    Ok(doc)
}

/// `all` 모드에서 앞으로의 수집만 제외한다(목록 모드는 무관, 저장된 봉은 유지).
/// 하나라도 거부되면 아무것도 쓰지 않는다.
pub(crate) fn exclude_symbols(
    data_root: &str,
    market: Market,
    codes: &[String],
    retire: impl FnOnce(&CollectionTargets) -> Result<(), TargetError>,
) -> Result<(CollectionTargets, Vec<String>, Vec<String>), TargetError> {
    if codes.is_empty() {
        return Err(TargetError::BadRequest("codes 가 비어 있음".into()));
    }
    let known = known_symbols(data_root, market)?;
    let mut rejected = Vec::new();
    let mut wanted = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in codes {
        let Some(code) = normalize_code(market, raw) else {
            rejected.push(json!({"code": raw, "reason": "형식 오류"}));
            continue;
        };
        if market == Market::Kr && crate::candle_store::is_ingestion_excluded(&code) {
            rejected.push(json!({"code": code, "reason": "수집 제외 종목"}));
            continue;
        }
        if !known.contains_key(&code) {
            let reason = match market {
                Market::Kr => "국장 마스터에 없음",
                Market::Us => "미장 매니페스트에 없음",
            };
            rejected.push(json!({"code": code, "reason": reason}));
            continue;
        }
        if seen.insert(code.clone()) {
            wanted.push(code);
        }
    }
    if !rejected.is_empty() {
        return Err(TargetError::Rejected(rejected));
    }
    let mut excluded = Vec::new();
    let mut already = Vec::new();
    let (doc, _) = mutate(
        data_root,
        market,
        |doc| {
            let now = now_rfc3339();
            for code in wanted {
                if doc.is_excluded(&code) {
                    already.push(code);
                    continue;
                }
                doc.excluded_symbols.push(ExcludedSymbol {
                    code: code.clone(),
                    excluded_at: now.clone(),
                });
                excluded.push(code);
            }
            Ok(!excluded.is_empty())
        },
        retire,
    )?;
    Ok((doc, excluded, already))
}

/// `all` 모드 제외 목록에서 빠른 재포함. 휴지통과는 독립이다.
pub(crate) fn include_symbol(
    data_root: &str,
    market: Market,
    raw: &str,
    before_write: impl FnOnce(&CollectionTargets) -> Result<(), TargetError>,
) -> Result<(CollectionTargets, String), TargetError> {
    mutate_normalized_symbol(
        data_root,
        market,
        raw,
        |doc, code| {
            retain_or_not_listed(&mut doc.excluded_symbols, code, |row| &row.code)?;
            Ok(true)
        },
        before_write,
    )
}

// ---------------------------------------------------------------------------
// 추가 즉시 적재·빼기 은퇴·종목별 진행(C2, PLAN-v0.3 §3.2)
// ---------------------------------------------------------------------------

/// 추가 즉시 적재가 등록하는 봉(국장 krx·nxt, 미장 us 공통).
const TARGET_PERIOD_BARS: [&str; 4] = ["D", "W", "M", "Y"];
/// 추가 즉시 적재가 만드는 요청의 출처(원장 중복 판정은 출처별이다).
pub(crate) const TARGET_REQUEST_SOURCE: &str = "collection_target";

/// 추가된 종목의 등록 키: 국장 `krx`×봉 + `nxt`×봉(현행 NXT 로스터에 있을 때만),
/// 미장 `us`×봉. 로스터를 모르면 nxt 는 등록하지 않고 그 사실을 돌려준다.
fn target_keys(
    data_root: &str,
    market: Market,
    code: &str,
    doc: &CollectionTargets,
) -> (Vec<crate::candle_ingestion::IngestionKey>, Option<&'static str>) {
    let (venues, nxt_note): (&[&str], _) = match market {
        Market::Us => (&["us"], None),
        Market::Kr => match crate::candle_store::nxt_roster_current_lists(data_root, code) {
            Some(true) => (&["krx", "nxt"], None),
            Some(false) => (&["krx"], None),
            None => (&["krx"], Some("nxt_roster_unavailable")),
        },
    };
    let periods: Vec<_> = TARGET_PERIOD_BARS.into_iter()
        .chain(doc.minute_periods(market).filter(|period| is_period_enabled_in_doc(doc, market, code, period)))
        .collect();
    let keys = venues.iter().flat_map(|venue| {
        periods.iter().map(move |timeframe| crate::candle_ingestion::IngestionKey {
            asset: market.equity_asset().to_string(),
            market: (*venue).to_string(),
            symbol: code.to_string(),
            timeframe: (*timeframe).to_string(),

            physical_id: None,
            identity_map_revision: None,})
    }).collect();
    (keys, nxt_note)
}

/// 추가된 종목마다 등록 키를 **새 요청**으로 등록하고 바로 시작한다. 은퇴(`target_removed`)
/// 요청은 중복 판정에서 빠지므로 다시 추가하면 새 요청이 생긴다.
fn register_added(
    state: &Arc<crate::state::EngineState>,
    market: Market,
    codes: &[String],
    doc: &CollectionTargets,
) -> Value {
    let mut rows = Vec::new();
    let mut manual_ids = Vec::new();
    for code in codes {
        let (keys, nxt_note) = target_keys(&state.data_root, market, code, doc);
        for key in keys {
            let mut row = json!({"code": code, "market": key.market, "timeframe": key.timeframe});
            match state
                .candle_ingestion
                .register(key, TARGET_REQUEST_SOURCE)
                .and_then(|(request_id, duplicate)| {
                    if !duplicate {
                        state.candle_ingestion.start(&crate::candle_ingestion::ControlScope {
                            request_id: Some(request_id.clone()),
                            ..Default::default()
                        })?;
                    }
                    Ok((request_id, duplicate))
                }) {
                Ok((request_id, duplicate)) => {
                    manual_ids.push(request_id.clone());
                    row["request_id"] = json!(request_id);
                    row["duplicate"] = json!(duplicate);
                }
                Err(error) => {
                    row["refused"] = json!(not_collected_reason(&error)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("{error:#}")));
                }
            }
            rows.push(row);
        }
        if let Some(note) = nxt_note {
            rows.push(json!({"code": code, "market": "nxt", "skipped": note}));
        }
    }
    crate::candle_ingestion::spawn_worker_for_requests(state.clone(), manual_ids);
    Value::Array(rows)
}

/// 바뀐 문서 기준으로 대상 밖이 된 종목의 equity 요청을 은퇴시킨다.
fn retire_hook(
    state: &Arc<crate::state::EngineState>,
    market: Market,
) -> impl FnOnce(&CollectionTargets) -> Result<(), TargetError> {
    let ingestion = state.candle_ingestion.clone();
    move |doc| {
        ingestion
            .retire_target_removed(market.equity_asset(), |code| listed_or_all(doc, code))
            .map(|_| ())
            .map_err(unavailable)
    }
}

/// 종목별 진행: 추가 즉시 적재 요청(은퇴 제외, 봉·거래소별 최신)으로 대기·진행·완료·실패,
/// 요청이 없으면 미확인(`unknown`). 목록의 종목만 돌려준다.
fn progress(
    market: Market,
    doc: &CollectionTargets,
    requests: &[crate::candle_ingestion::IngestionRequest],
) -> Value {
    use crate::candle_ingestion::RequestState;
    let symbols: Vec<Value> = doc
        .symbols
        .iter()
        .map(|row| {
            let mut latest: std::collections::BTreeMap<(String, String), &crate::candle_ingestion::IngestionRequest> =
                std::collections::BTreeMap::new();
            for request in requests.iter().filter(|request| {
                request.key.asset == market.equity_asset()
                    && request.key.symbol == row.code
                    && request.request_source == TARGET_REQUEST_SOURCE
                    && !crate::candle_ingestion::is_retired(request)
            }) {
                // 원장은 추가 순서다 — 뒤의 것이 최신.
                latest.insert((request.key.market.clone(), request.key.timeframe.clone()), request);
            }
            let states: Vec<RequestState> = latest.values().map(|request| request.state).collect();
            let state = if states.is_empty() {
                "unknown"
            } else if states.contains(&RequestState::Failed) {
                "failed"
            } else if states.iter().any(|s| matches!(s, RequestState::Running | RequestState::Pausing)) {
                "running"
            } else if states.iter().all(|s| *s == RequestState::Completed) {
                "completed"
            } else {
                "waiting"
            };
            let legs: Vec<Value> = latest
                .values()
                .map(|request| {
                    json!({
                        "market": request.key.market,
                        "timeframe": request.key.timeframe,
                        "state": request.state,
                        "progress_percent": request.progress_percent,
                        "request_id": request.request_id,
                        "error_class": request.error.as_ref().map(|error| error.error_class.clone()),
                    })
                })
                .collect();
            json!({"code": row.code, "state": state, "requests": legs})
        })
        .collect();
    json!({"mode": doc.mode, "symbols": symbols})
}

// ---------------------------------------------------------------------------
// HTTP (게이트웨이가 중계하고, 변경은 게이트웨이에서 운영자 챌린지를 거친다)
// ---------------------------------------------------------------------------

type RouteState = Arc<crate::state::EngineState>;

pub(crate) fn routes<S: Clone + Send + Sync + 'static>(state: RouteState) -> Router<S> {
    Router::new()
        .route("/api/collection-targets/:market", get(get_handler))
        .route("/api/collection-targets/:market/progress", get(progress_handler))
        .route("/api/collection-targets/:market/mode", put(mode_handler))
        .route("/api/collection-targets/:market/minute-policy", post(minute_policy_handler))
        .route("/api/collection-targets/:market/symbols", post(add_handler))
        .route(
            "/api/collection-targets/:market/symbols/:code",
            delete(remove_handler),
        )
        .route("/api/collection-targets/:market/exclusions", post(exclude_handler))
        .route(
            "/api/collection-targets/:market/exclusions/:code",
            delete(include_handler),
        )
        .with_state(state)
}

fn parse_market(raw: &str) -> Result<Market, TargetError> {
    Market::parse(raw).ok_or_else(|| TargetError::BadRequest("market 은 kr 또는 us".into()))
}

fn ok_body(market: Market, doc: &CollectionTargets, extra: Value) -> (StatusCode, Json<Value>) {
    let mut body = json!({"status": "success", "market": market.as_str(), "targets": doc});
    if let (Some(body), Value::Object(extra)) = (body.as_object_mut(), extra) {
        body.extend(extra);
    }
    (StatusCode::OK, Json(body))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, TargetError> + Send + 'static,
) -> Result<T, TargetError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|_| Err(TargetError::Unavailable("collection targets task failed".into())))
}

const CAPACITY_WINDOW_SECONDS: f64 = 18_000.0;
const CAPACITY_BUDGET_RATIO: f64 = 0.90;
const CAPACITY_BUDGET_SECONDS: f64 = 16_200.0;
const CAPACITY_SECONDS_PER_CALL: f64 = 1.10;
const CAPACITY_OVERHEAD_FACTOR: f64 = 1.15;
const CAPACITY_READ_PROTECTION_MS: u64 = 500;
/// KIS 수집 한도 5 req/s(0.20s) + 10% 마진.
const KR_CAPACITY_SECONDS_PER_CALL: f64 = 0.22;
/// 정규장 390분 ÷ 30봉/페이지 = 13 페이지(1m 전체 갱신).
const KR_CAPACITY_MAX_PAGES_PER_SYMBOL: usize = 13;

fn capacity_round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// 국장·미장 공용 처리량 투영 본체(비 SLA 추정). `daily`·`minute` 정규 필드를 채우고
/// 미장은 기존 `#32` 계약의 `daily_g3204`·`minute_g3203` 별칭도 병행한다.
fn capacity_projection(
    market: Market,
    effective_daily_symbols: usize,
    effective_minute_symbols: usize,
    active_minute_periods: &[&str],
) -> Value {
    let supported = market.supported_minute_periods();
    let mut active: Vec<&str> = Vec::new();
    for period in active_minute_periods {
        if supported.contains(period) && !active.contains(period) {
            active.push(period);
        }
    }
    let is_us = market == Market::Us;
    let period_count = active.len();
    let has_1m = active.contains(&"1m");
    let (min_per, max_per) = if is_us {
        (period_count, period_count + if has_1m { 2 } else { 0 })
    } else if has_1m {
        (1, KR_CAPACITY_MAX_PAGES_PER_SYMBOL)
    } else {
        (0, 0)
    };
    let seconds_per_call = if is_us { CAPACITY_SECONDS_PER_CALL } else { KR_CAPACITY_SECONDS_PER_CALL };
    let min_calls = effective_minute_symbols * min_per;
    let max_calls = effective_minute_symbols * max_per;
    let daily_calls = effective_daily_symbols;
    let cost = seconds_per_call * CAPACITY_OVERHEAD_FACTOR;
    let pct = |seconds: f64| capacity_round1(seconds / CAPACITY_WINDOW_SECONDS * 100.0);
    let max_symbols = |keys: f64, per: usize| {
        (per > 0).then(|| (CAPACITY_BUDGET_SECONDS * keys / (per as f64 * cost)).floor() as usize)
    };
    let with_legacy = |mut v: Value, daily: &Value, minute: &Value| {
        v["daily"] = daily.clone();
        v["minute"] = minute.clone();
        if is_us {
            v["daily_g3204"] = daily.clone();
            v["minute_g3203"] = minute.clone();
        }
        v
    };
    let by_key_count: Vec<Value> = [1usize, 2].iter().map(|&keys| {
        let k = keys as f64;
        let daily_seconds = daily_calls as f64 * cost / k;
        let min_seconds = min_calls as f64 * cost / k;
        let max_seconds = max_calls as f64 * cost / k;
        let no_minute = effective_minute_symbols == 0 || period_count == 0;
        let daily = json!({
            "estimated_seconds": capacity_round1(daily_seconds),
            "pct_of_window": pct(daily_seconds),
            "fits_budget": daily_seconds <= CAPACITY_BUDGET_SECONDS,
            "max_symbols_in_budget": (CAPACITY_BUDGET_SECONDS * k / cost).floor() as usize,
        });
        let minute = json!({
            "min_seconds": capacity_round1(min_seconds),
            "max_seconds": capacity_round1(max_seconds),
            "min_pct_of_window": pct(min_seconds),
            "max_pct_of_window": pct(max_seconds),
            "fits_budget_min": no_minute || min_seconds <= CAPACITY_BUDGET_SECONDS,
            "fits_budget_max": no_minute || max_seconds <= CAPACITY_BUDGET_SECONDS,
            "max_symbols_in_budget_conservative": max_symbols(k, max_per),
            "max_symbols_in_budget_optimistic": max_symbols(k, min_per),
        });
        with_legacy(json!({"keys": keys}), &daily, &minute)
    }).collect();
    let daily = json!({"calls_per_symbol": 1, "estimated_calls": daily_calls});
    let minute = json!({
        "min_calls_per_symbol": min_per,
        "max_calls_per_symbol": max_per,
        "min_calls": min_calls,
        "max_calls": max_calls,
    });
    let mut view = with_legacy(json!({
        "non_sla_estimate": true,
        "market": if is_us { "us" } else { "kr" },
        "provider_label": if is_us { "LS g3204·g3203 (키당 1 req/s)" } else { "KIS 5 req/s 수집 예산(1m 조립)" },
        "effective_daily_symbols": effective_daily_symbols,
        "effective_minute_symbols": effective_minute_symbols,
        "active_minute_periods": active,
        "window_seconds": CAPACITY_WINDOW_SECONDS as u64,
        "budget_ratio": CAPACITY_BUDGET_RATIO,
        "budget_seconds": CAPACITY_BUDGET_SECONDS as u64,
        "seconds_per_call": seconds_per_call,
        "overhead_factor": CAPACITY_OVERHEAD_FACTOR,
    }), &daily, &minute);
    if is_us {
        view["read_response_protection_ms"] = json!(CAPACITY_READ_PROTECTION_MS);
    }
    view["by_key_count"] = json!(by_key_count);
    view
}

fn us_capacity_projection(daily: usize, minute: usize, periods: &[&str]) -> Value {
    capacity_projection(Market::Us, daily, minute, periods)
}

fn kr_capacity_projection(daily: usize, minute: usize, periods: &[&str]) -> Value {
    capacity_projection(Market::Kr, daily, minute, periods)
}

fn effective_view_for_doc(
    root: &str,
    market: Market,
    doc: &CollectionTargets,
) -> Result<(Vec<Value>, usize), TargetError> {
    let codes = projection_targets_in_doc(root, market, doc).map_err(unavailable)?;
    let mut symbols = Vec::new();
    let mut effective_minute_count = 0;
    let has_minute_period = doc.minute_periods(market)
        .any(|period| market.supported_minute_periods().contains(&period));
    for code in &codes {
        if !crate::candle_trash::is_trashed(root, market, code).map_err(unavailable)? {
            symbols.push(json!({"code":code}));
            effective_minute_count += usize::from(has_minute_period && is_minute_enabled_in_doc(doc, market, code));
        }
    }
    Ok((symbols, effective_minute_count))
}

fn capacity_projection_for_doc(
    root: &str,
    market: Market,
    doc: &CollectionTargets,
) -> Result<Value, TargetError> {
    let (symbols, effective_minute_count) = effective_view_for_doc(root, market, doc)?;
    let periods: Vec<&str> = doc.minute_periods(market).collect();
    Ok(capacity_projection(market, symbols.len(), effective_minute_count, &periods))
}

fn target_read_view(root: &str, market: Market) -> Result<(CollectionTargets, Value), TargetError> {
    let _guard = lock().map_err(unavailable)?;
    let doc = load(root, market).map_err(unavailable)?;
    let (symbols, effective_minute_count) = effective_view_for_doc(root, market, &doc)?;
    let call_budget_scenario = (market == Market::Us).then(|| json!({
        "symbols": 12000,
        "seven_period_calls_per_day_min": 84000,
        "seven_period_calls_per_day_max": 108000,
        "nine_period_additional_calls_per_day": 24000,
        "seconds_per_call": 1.10,
        "overhead_factor": 1.15,
    }));
    let capacity_projection = {
        let periods: Vec<&str> = doc.minute_periods(market).collect();
        capacity_projection(market, symbols.len(), effective_minute_count, &periods)
    };
    let view = json!({
        "effective_symbols": symbols,
        "observed_at": now_rfc3339(),
        "schema_version": doc.schema_version,
        "minute_collection_default": doc.minute_collection_default,
        "minute_periods": doc.minute_periods(market).collect::<Vec<_>>(),
        "symbol_minute_overrides": doc.symbol_minute_overrides,
        "effective_minute_count": effective_minute_count,
        "minute_supported_periods": market.supported_minute_periods(),
        "call_budget_scenario": call_budget_scenario,
        "capacity_projection": capacity_projection,
    });
    Ok((doc, view))
}

async fn minute_policy_handler(
    State(state): State<RouteState>,
    UrlPath(market): UrlPath<String>,
    body: Result<Json<MinutePolicyBody>, axum::extract::rejection::JsonRejection>,
) -> (StatusCode, Json<Value>) {
    let market = match parse_market(&market) {
        Ok(market) => market,
        Err(error) => return error.into_response(),
    };
    let Ok(Json(body)) = body else {
        return TargetError::BadRequest("분봉 수집 설정 요청 형식 오류".into()).into_response();
    };
    let root = state.data_root.clone();
    match blocking(move || set_minute_policy(&root, market, body)).await {
        Ok((doc, changed)) => ok_body(market, &doc, json!({"changed": changed})),
        Err(error) => error.into_response(),
    }
}

async fn get_handler(
    State(state): State<RouteState>,
    UrlPath(market): UrlPath<String>,
) -> (StatusCode, Json<Value>) {
    let market = match parse_market(&market) {
        Ok(market) => market,
        Err(error) => return error.into_response(),
    };
    let root = state.data_root.clone();
    match blocking(move || target_read_view(&root, market)).await {
        Ok((doc, extra)) => ok_body(market, &doc, extra),
        Err(error) => error.into_response(),
    }
}

async fn progress_handler(
    State(state): State<RouteState>,
    UrlPath(market): UrlPath<String>,
) -> (StatusCode, Json<Value>) {
    let market = match parse_market(&market) {
        Ok(market) => market,
        Err(error) => return error.into_response(),
    };
    let root = state.data_root.clone();
    match blocking(move || load(&root, market).map_err(unavailable)).await {
        Ok(doc) => {
            let body = progress(market, &doc, &state.candle_ingestion.snapshot());
            ok_body(market, &doc, json!({"progress": body}))
        }
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
struct ModeBody {
    mode: Mode,
}

async fn mode_handler(
    State(state): State<RouteState>,
    UrlPath(market): UrlPath<String>,
    Json(body): Json<ModeBody>,
) -> (StatusCode, Json<Value>) {
    let market = match parse_market(&market) {
        Ok(market) => market,
        Err(error) => return error.into_response(),
    };
    let root = state.data_root.clone();
    let retire = retire_hook(&state, market);
    let reseed_root = state.data_root.clone();
    let hook = move |doc: &CollectionTargets| {
        retire(doc)?;
        record_reseed_locked(&reseed_root, market, doc)
            .map(|count| {
                if count > 0 {
                    tracing::info!(market = market.as_str(), count, "list→all: reseed recorded");
                }
            })
            .map_err(unavailable)
    };
    match blocking(move || set_mode(&root, market, body.mode, hook)).await {
        Ok((doc, changed)) => {
            // NB2: 미장이 전체가 되면 코어가 D/W/M/Y·분봉 백필 캠페인을 스스로 시작한다.
            // F1: 목록→전체로 새로 든 종목은 그 시장 백필 캠페인이 즉시 다시 받는다.
            let campaign = (doc.mode == Mode::All).then(|| match market {
                Market::Us => crate::us_candle_store::start_target_campaign(state.clone(), "mode_all"),
                Market::Kr => start_reseed(&state, Market::Kr),
            });
            ok_body(market, &doc, json!({"changed": changed, "campaign_started": campaign}))
        }
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
struct AddBody {
    codes: Vec<String>,
}

async fn add_handler(
    State(state): State<RouteState>,
    UrlPath(market): UrlPath<String>,
    Json(body): Json<AddBody>,
) -> (StatusCode, Json<Value>) {
    let market = match parse_market(&market) {
        Ok(market) => market,
        Err(error) => return error.into_response(),
    };
    match blocking(move || {
        let (doc, added, already) = add_symbols(&state.data_root, market, &body.codes)?;
        // 이미 목록에 있던 종목도 등록한다(BT-C2 검수 비차단 5): 추가 직후 등록이
        // 거부·중단됐으면 다시 추가가 복구한다. 진행 중·완료 요청은 중복 판정으로 멱등이다.
        let wanted: Vec<String> = added.iter().chain(&already).cloned().collect();
        let registrations = register_added(&state, market, &wanted, &doc);
        Ok((doc, added, already, registrations))
    })
    .await
    {
        Ok((doc, added, already, registrations)) => ok_body(
            market,
            &doc,
            json!({"added": added, "already": already, "registrations": registrations}),
        ),
        Err(error) => error.into_response(),
    }
}

async fn remove_handler(
    State(state): State<RouteState>,
    UrlPath((market, code)): UrlPath<(String, String)>,
) -> (StatusCode, Json<Value>) {
    let market = match parse_market(&market) {
        Ok(market) => market,
        Err(error) => return error.into_response(),
    };
    let root = state.data_root.clone();
    let retire = retire_hook(&state, market);
    match blocking(move || remove_symbol(&root, market, &code, retire)).await {
        Ok(doc) => ok_body(market, &doc, json!({})),
        Err(error) => error.into_response(),
    }
}

async fn exclude_handler(
    State(state): State<RouteState>,
    UrlPath(market): UrlPath<String>,
    Json(body): Json<AddBody>,
) -> (StatusCode, Json<Value>) {
    let market = match parse_market(&market) {
        Ok(market) => market,
        Err(error) => return error.into_response(),
    };
    let root = state.data_root.clone();
    let retire = retire_hook(&state, market);
    match blocking(move || {
        let (doc, excluded, already) = exclude_symbols(&root, market, &body.codes, retire)?;
        let projection = capacity_projection_for_doc(&root, market, &doc)?;
        Ok((doc, excluded, already, projection))
    })
    .await
    {
        Ok((doc, excluded, already, projection)) => ok_body(
            market,
            &doc,
            json!({"excluded": excluded, "already": already, "capacity_projection": projection}),
        ),
        Err(error) => error.into_response(),
    }
}

async fn include_handler(
    State(state): State<RouteState>,
    UrlPath((market, code)): UrlPath<(String, String)>,
) -> (StatusCode, Json<Value>) {
    let market = match parse_market(&market) {
        Ok(market) => market,
        Err(error) => return error.into_response(),
    };
    let root = state.data_root.clone();
    match blocking(move || {
        let (doc, included) = include_symbol(&root, market, &code, |_| Ok(()))?;
        let projection = capacity_projection_for_doc(&root, market, &doc)?;
        Ok((doc, included, projection))
    })
    .await
    {
        Ok((doc, included, projection)) => ok_body(
            market,
            &doc,
            json!({"included": included, "capacity_projection": projection}),
        ),
        Err(error) => error.into_response(),
    }
}

/// 시험 고정물: 수집 대상 「전체」 이행 + 주어진 종목을 국장 마스터·미장 매니페스트에
/// 더한다(이미 있는 파일은 보존하고 빠진 종목만 덧붙인다). 입구 판정을 지나야 하는
/// 기존 equity 등록 시험이 쓴다.
#[cfg(test)]
pub(crate) fn test_set_minute_default(root: &str, market: Market, enabled: bool) {
    set_minute_policy(root, market, MinutePolicyBody {
        expected_version: None,
        action: MinutePolicyAction::SetDefault { enabled },
    }).unwrap();
}

#[cfg(test)]
pub(crate) fn test_admit(root: impl AsRef<Path>, kr: &[&str], us: &[&str]) {
    let root = root.as_ref().to_string_lossy().into_owned();
    std::fs::create_dir_all(&root).unwrap();
    ensure_migrated(&root).unwrap();
    let append = |path: PathBuf, key: &str, codes: &[&str], row: &dyn Fn(&str) -> Value| {
        if codes.is_empty() {
            return;
        }
        let mut rows: Vec<Value> = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        for code in codes {
            if !rows.iter().any(|existing| existing[key] == *code) {
                rows.push(row(code));
            }
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_vec(&rows).unwrap()).unwrap();
    };
    append(
        Path::new(&root).join("shared/catalog/kr/symbols.json"),
        "code",
        kr,
        &|code| json!({"code": code, "name": code, "market": "KOSPI"}),
    );
    append(
        crate::us_candle_store::manifest_path(&root),
        "symbol",
        us,
        &|code| json!({"symbol": code, "exchcd": "82", "exchange": "NAS", "active": false, "source": ["master"]}),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(tag: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("collection-targets-{tag}"))
    }

    fn write_masters(root: &str) {
        let kr = Path::new(root).join("shared/catalog/kr/symbols.json");
        std::fs::create_dir_all(kr.parent().unwrap()).unwrap();
        std::fs::write(
            &kr,
            r#"[{"code":"005930","name":"삼성전자","market":"KOSPI"},
                {"code":"008500","name":"일정실업","market":"KOSPI"}]"#,
        )
        .unwrap();
        let us = crate::us_candle_store::manifest_path(root);
        std::fs::create_dir_all(us.parent().unwrap()).unwrap();
        std::fs::write(
            &us,
            r#"[{"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":false,"source":["master"]}]"#,
        )
        .unwrap();
    }

    fn policy(root: &str, market: Market, body: Value) -> Result<CollectionTargets, TargetError> {
        set_minute_policy(root, market, serde_json::from_value(body).unwrap()).map(|(doc, _)| doc)
    }

    #[test]
    fn us_capacity_projection_matches_budget_scenario_and_stage_ceilings() {
        let seven = Market::Us.default_minute_periods().to_vec();
        let nine = Market::Us.supported_minute_periods().to_vec();
        let p = us_capacity_projection(12_000, 12_000, &seven);
        assert_eq!(p["minute_g3203"]["min_calls"], 84_000);
        assert_eq!(p["minute_g3203"]["max_calls"], 108_000);
        let p = us_capacity_projection(12_000, 12_000, &nine);
        assert_eq!(p["minute_g3203"]["min_calls"], 108_000);
        assert_eq!(p["minute_g3203"]["max_calls"], 132_000);

        let two = |p: &Value| p["by_key_count"][1].clone();
        for n in [500, 2_000] {
            let k = two(&us_capacity_projection(n, n, &seven));
            assert_eq!(k["keys"], 2);
            assert_eq!(k["daily_g3204"]["fits_budget"], true);
            assert_eq!(k["minute_g3203"]["fits_budget_min"], true);
            assert_eq!(k["minute_g3203"]["fits_budget_max"], true);
        }
        let k = two(&us_capacity_projection(6_000, 6_000, &seven));
        assert_eq!(k["minute_g3203"]["fits_budget_min"], false);
        assert_eq!(k["minute_g3203"]["fits_budget_max"], false);
        assert_eq!(k["minute_g3203"]["max_symbols_in_budget_conservative"], 2845);
        assert_eq!(k["minute_g3203"]["max_symbols_in_budget_optimistic"], 3658);
        let k = two(&us_capacity_projection(12_407, 12_407, &seven));
        assert_eq!(k["daily_g3204"]["fits_budget"], true);
        assert_eq!(k["daily_g3204"]["pct_of_window"], 43.6);
        assert_eq!(k["minute_g3203"]["fits_budget_max"], false);
        let one = us_capacity_projection(1, 1, &seven)["by_key_count"][0]["daily_g3204"]["max_symbols_in_budget"].clone();
        assert_eq!(one, 12_806);
        assert_eq!(two(&us_capacity_projection(1, 1, &seven))["daily_g3204"]["max_symbols_in_budget"], 25_612);

        let k = two(&us_capacity_projection(6_000, 6_000, &["1m"]));
        assert_eq!(k["minute_g3203"]["fits_budget_min"], true);
        assert_eq!(k["minute_g3203"]["fits_budget_max"], true);
        assert_eq!(k["minute_g3203"]["max_symbols_in_budget_conservative"], 8537);
        assert_eq!(k["minute_g3203"]["max_symbols_in_budget_optimistic"], 25_612);

        let p = us_capacity_projection(6_000, 0, &seven);
        assert_eq!(p["minute_g3203"]["min_calls"], 0);
        assert_eq!(p["minute_g3203"]["max_calls"], 0);
        assert_eq!(two(&p)["minute_g3203"]["fits_budget_min"], true);
        assert_eq!(two(&p)["minute_g3203"]["fits_budget_max"], true);
        let p = us_capacity_projection(6_000, 6_000, &[]);
        assert_eq!(p["minute_g3203"]["max_calls"], 0);
        assert!(two(&p)["minute_g3203"]["max_symbols_in_budget_conservative"].is_null());
    }

    #[test]
    fn us_target_read_view_exposes_capacity_projection_and_tracks_policy_changes() {
        let root_dir = root("capacity-projection");
        let root = root_dir.as_str().to_owned();
        test_admit(&root, &["005930"], &["AAPL", "MSFT"]);
        let (_, view) = target_read_view(&root, Market::Us).unwrap();
        assert_eq!(view["call_budget_scenario"]["symbols"], 12000);
        assert_eq!(view["call_budget_scenario"]["seconds_per_call"], 1.10);
        let cp = &view["capacity_projection"];
        assert_eq!(cp["non_sla_estimate"], true);
        assert_eq!(cp["effective_daily_symbols"], 2);
        assert_eq!(cp["effective_minute_symbols"], 2);
        assert_eq!(cp["active_minute_periods"].as_array().unwrap().len(), 7);
        assert_eq!(cp["minute_g3203"]["min_calls"], 14);
        assert_eq!(cp["minute_g3203"]["max_calls"], 18);

        set_mode(&root, Market::Us, Mode::List, |_| Ok(())).unwrap();
        let (_, view) = target_read_view(&root, Market::Us).unwrap();
        assert_eq!(view["capacity_projection"]["effective_daily_symbols"], 0);
        assert_eq!(view["capacity_projection"]["effective_minute_symbols"], 0);
        assert_eq!(view["capacity_projection"]["minute_g3203"]["max_calls"], 0);
        set_mode(&root, Market::Us, Mode::All, |_| Ok(())).unwrap();

        policy(&root, Market::Us, json!({"action":"set_periods","periods":["1m"]})).unwrap();
        let (_, view) = target_read_view(&root, Market::Us).unwrap();
        let cp = &view["capacity_projection"];
        assert_eq!(cp["active_minute_periods"], json!(["1m"]));
        assert_eq!(cp["minute_g3203"]["min_calls"], 2);
        assert_eq!(cp["minute_g3203"]["max_calls"], 6);

        policy(&root, Market::Us, json!({"action":"set_default","enabled":false})).unwrap();
        let (_, view) = target_read_view(&root, Market::Us).unwrap();
        assert_eq!(view["capacity_projection"]["effective_daily_symbols"], 2);
        assert_eq!(view["capacity_projection"]["effective_minute_symbols"], 0);
        assert_eq!(view["capacity_projection"]["minute_g3203"]["max_calls"], 0);

        let (_, kr) = target_read_view(&root, Market::Kr).unwrap();
        assert_eq!(kr["capacity_projection"]["market"], "kr");
        assert!(kr["capacity_projection"]["daily_g3204"].is_null());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn kr_capacity_projection_bounds_and_policy_tracking() {
        let two = |p: &Value| p["by_key_count"][1].clone();
        let p = kr_capacity_projection(100, 100, &["1m"]);
        assert_eq!(p["market"], "kr");
        assert_eq!(p["minute"]["min_calls"], 100);
        assert_eq!(p["minute"]["max_calls"], 1_300);
        assert_eq!(p["daily"]["estimated_calls"], 100);
        assert_eq!(two(&p)["minute"]["fits_budget_max"], true);
        let p = kr_capacity_projection(12_000, 12_000, &["1m"]);
        assert_eq!(two(&p)["minute"]["fits_budget_min"], true);
        assert_eq!(two(&p)["minute"]["fits_budget_max"], false);
        assert_eq!(p["by_key_count"][0]["minute"]["fits_budget_max"], false);
        let p = kr_capacity_projection(5_000, 0, &["1m"]);
        assert_eq!(p["minute"]["max_calls"], 0);
        assert_eq!(two(&p)["minute"]["fits_budget_max"], true);
        let p = kr_capacity_projection(5_000, 5_000, &[]);
        assert_eq!(p["minute"]["max_calls"], 0);
        assert!(two(&p)["minute"]["max_symbols_in_budget_conservative"].is_null());

        let root_dir = root("kr-capacity-projection");
        let root = root_dir.as_str().to_owned();
        test_admit(&root, &["005930", "000660"], &["AAPL"]);
        let (_, view) = target_read_view(&root, Market::Kr).unwrap();
        let cp = &view["capacity_projection"];
        assert_eq!(cp["effective_daily_symbols"], 2);
        assert_eq!(cp["minute"]["max_calls"], 26);
        set_mode(&root, Market::Kr, Mode::List, |_| Ok(())).unwrap();
        let (_, view) = target_read_view(&root, Market::Kr).unwrap();
        assert_eq!(view["capacity_projection"]["effective_daily_symbols"], 0);
        set_mode(&root, Market::Kr, Mode::All, |_| Ok(())).unwrap();
        policy(&root, Market::Kr, json!({"action":"set_default","enabled":false})).unwrap();
        let (_, view) = target_read_view(&root, Market::Kr).unwrap();
        assert_eq!(view["capacity_projection"]["effective_minute_symbols"], 0);
        assert_eq!(view["capacity_projection"]["minute"]["max_calls"], 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn minute_policy_reads_legacy_revisions_and_writes_schema_two() {
        let root_dir = root("legacy-policy");
        let root = root_dir.as_str().to_owned();
        write_masters(&root);
        for market in [Market::Kr, Market::Us] {
            let file = path(&root, market);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            for version in [1, 2, 200] {
                let legacy = json!({"version":version,"mode":"all","symbols":[],"updated_at":"legacy"});
                std::fs::write(&file, legacy.to_string()).unwrap();
                let doc = load(&root, market).unwrap();
                assert_eq!(doc.version, version);
                assert_eq!(doc.schema_version, 1);
                assert!(doc.minute_collection_default);
                assert_eq!(doc.minute_periods(market).collect::<Vec<_>>(), market.default_minute_periods());
                assert!(doc.symbol_minute_overrides.is_empty());
                let (_, view) = target_read_view(&root, market).unwrap();
                assert_eq!(view["minute_periods"], json!(market.default_minute_periods()));
                assert_eq!(view["minute_supported_periods"], json!(market.supported_minute_periods()));
                assert_eq!(view["effective_minute_count"], 1);
                let on_disk: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
                assert_eq!(on_disk, legacy);
                let doc = policy(&root, market, json!({"action":"set_default","enabled":false,"expected_version":version})).unwrap();
                assert_eq!(doc.schema_version, 2);
                assert_eq!(doc.version, version + 1);
                assert_eq!(load(&root, market).unwrap(), doc);
                assert!(matches!(
                    policy(&root, market, json!({"action":"bulk_all","enabled":true,"expected_version":version})),
                    Err(TargetError::VersionConflict(current)) if current == version + 1
                ));
                assert_eq!(load(&root, market).unwrap(), doc);
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn minute_policy_actions_preserve_period_bars_and_validate_market_codes() {
        let root_dir = root("minute-actions");
        let root = root_dir.as_str().to_owned();
        let kr = Market::Kr;
        let us = Market::Us;
        test_admit(&root, &["0009K0", "A1234567890B"], &["AAPL", "MSFT"]);
        let csv = Path::new(&root).join("candle-store/krx/1m/0009K0.csv");
        std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
        std::fs::write(&csv, "fixture candle").unwrap();

        let doc = policy(&root, kr, json!({"action":"bulk_selected","codes":[" 0009k0 "],"enabled":false})).unwrap();
        assert_eq!(doc.symbol_minute_overrides, BTreeMap::from([("0009K0".into(), false)]));
        assert_eq!(evaluate_minute_leg(&root, kr, "0009K0", "1m"), MinuteLegDecision::MinuteDisabled(MINUTE_DISABLED));
        assert_eq!(evaluate_minute_leg(&root, kr, "a1234567890b", "1m"), MinuteLegDecision::Admitted);
        assert_eq!(std::fs::read_to_string(csv).unwrap(), "fixture candle");
        let (keys, _) = target_keys(&root, kr, "0009K0", &doc);
        assert!(keys.iter().all(|key| TARGET_PERIOD_BARS.contains(&key.timeframe.as_str())));
        assert!(keys.iter().any(|key| key.timeframe == "D"));
        for period in ["D", "W", "M", "Y"] {
            assert_eq!(evaluate_minute_leg(&root, kr, "0009K0", period), MinuteLegDecision::Admitted);
        }
        assert!(matches!(
            policy(&root, kr, json!({"action":"bulk_selected","codes":["A1234567890B","WRONG"],"enabled":false})),
            Err(TargetError::MinutePolicyRejected(rows)) if rows.len() == 1
        ));
        assert_eq!(load(&root, kr).unwrap(), doc);
        assert!(matches!(
            policy(&root, kr, json!({"action":"set_periods","periods":["1m","5m"]})),
            Err(TargetError::BadRequest(_))
        ));
        assert_eq!(load(&root, kr).unwrap(), doc);

        let doc = policy(&root, kr, json!({"action":"set_default","enabled":false})).unwrap();
        assert!(!doc.minute_collection_default);
        assert_eq!(doc.symbol_minute_overrides.get("0009K0"), Some(&false));
        let doc = policy(&root, kr, json!({"action":"bulk_all","enabled":false})).unwrap();
        assert!(!doc.minute_collection_default);
        assert!(doc.symbol_minute_overrides.is_empty());
        let (_, view) = target_read_view(&root, kr).unwrap();
        assert_eq!(view["effective_minute_count"], 0);
        assert_eq!(policy(&root, kr, json!({"action":"bulk_all","enabled":false})).unwrap().version, doc.version);

        let doc = policy(&root, us, json!({"action":"set_periods","periods":["120m","5m","1m","5m"]})).unwrap();
        assert_eq!(doc.minute_periods(us).collect::<Vec<_>>(), ["1m", "5m", "120m"]);
        let (keys, _) = target_keys(&root, us, "AAPL", &doc);
        assert_eq!(keys.iter().map(|key| key.timeframe.as_str()).collect::<Vec<_>>(),
            ["D", "W", "M", "Y", "1m", "5m", "120m"]);
        assert_eq!(evaluate_minute_leg(&root, us, "aapl", "120m"), MinuteLegDecision::Admitted);
        assert_eq!(evaluate_minute_leg(&root, us, "AAPL", "240m"), MinuteLegDecision::MinuteDisabled(MINUTE_DISABLED));
        assert_eq!(evaluate_minute_leg(&root, us, "MISSING", "120m"), MinuteLegDecision::NotTarget);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn target_removal_and_minute_policy_share_the_lock() {
        let root_dir = root("minute-removal");
        let root = root_dir.as_str().to_owned();
        let market = Market::Kr;
        test_admit(&root, &["0009K0", "A1234567890B"], &[]);
        set_mode(&root, market, Mode::List, |_| Ok(())).unwrap();
        add_symbols(&root, market, &["0009K0".into()]).unwrap();
        assert_eq!(evaluate_minute_leg(&root, market, "A1234567890B", "1m"), MinuteLegDecision::NotTarget);
        policy(&root, market, json!({"action":"bulk_selected","codes":["0009K0"],"enabled":false})).unwrap();

        let (removing, started) = std::sync::mpsc::channel();
        let (release, finish) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let root = &root;
            let remove = scope.spawn(move || {
                remove_symbol(root, market, "0009k0", |_| {
                    removing.send(()).unwrap();
                    finish.recv().unwrap();
                    Ok(())
                })
            });
            started.recv().unwrap();
            let (changing, change_started) = std::sync::mpsc::channel();
            let change = scope.spawn(move || {
                assert!(matches!(TARGETS_LOCK.try_lock(), Err(std::sync::TryLockError::WouldBlock)));
                changing.send(()).unwrap();
                policy(root, market, json!({"action":"bulk_selected","codes":["0009K0"],"enabled":true}))
            });
            change_started.recv().unwrap();
            release.send(()).unwrap();
            assert!(remove.join().unwrap().is_ok());
            assert!(matches!(change.join().unwrap(), Err(TargetError::MinutePolicyRejected(_))));
        });
        assert!(load(&root, market).unwrap().symbol_minute_overrides.is_empty());
        assert_eq!(evaluate_minute_leg(&root, market, "0009K0", "D"), MinuteLegDecision::NotTarget);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn trash_excludes_minute_targets_and_clears_only_the_matching_override() {
        let root_dir = root("minute-trash");
        let root = root_dir.as_str().to_owned();
        let market = Market::Us;
        test_admit(&root, &[], &["AAPL", "MSFT"]);
        let doc = policy(&root, market, json!({"action":"bulk_selected","codes":["AAPL","MSFT"],"enabled":true})).unwrap();
        let trash = Path::new(&root).join("shared/candle-trash");
        std::fs::create_dir_all(&trash).unwrap();
        {
            let _guard = lock().unwrap();
            std::fs::write(trash.join("us-AAPL.json"), json!({
                "id":"trash-1","market":"us","symbol":"AAPL","coordinates":[],
                "deleted_at":"2026-10-01T00:00:00Z","expires_at":"2026-10-08T00:00:00Z","state":"trashed"
            }).to_string()).unwrap();
            assert_eq!(evaluate_minute_leg_locked(&root, market, "AAPL", "1m"), MinuteLegDecision::Trashed);
            clear_minute_overrides_locked(&root, market, "aapl").unwrap();
            clear_minute_overrides_locked(&root, market, "aapl").unwrap();
        }
        let (after, view) = target_read_view(&root, market).unwrap();
        assert_eq!(view["effective_symbols"], json!([{"code":"MSFT"}]));
        assert_eq!(view["effective_minute_count"], 1);
        assert_eq!(after.symbol_minute_overrides, BTreeMap::from([("MSFT".into(), true)]));
        assert_eq!(after.version, doc.version + 1);
        std::fs::remove_file(path(&root, market)).unwrap();
        assert!(matches!(evaluate_minute_leg(&root, market, "MSFT", "1m"), MinuteLegDecision::Unknown(_)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn b33b_s2d_minute_override_keys_are_isolated() {
        let root_dir = root("b33b-s2d-key");
        let root = root_dir.as_str().to_owned();
        let market = Market::Us;
        test_admit(&root, &[], &["GPRO"]);
        let key_old = "cik-0001500435__sym-GPRO__g-001";
        let key_new = "cik-0001500435__sym-GPRO__g-002";
        let doc = policy(
            &root,
            market,
            json!({"action":"bulk_selected","codes":[key_old, key_new],"enabled":false}),
        )
        .unwrap();
        assert_eq!(doc.symbol_minute_overrides.get(key_old), Some(&false));
        assert_eq!(doc.symbol_minute_overrides.get(key_new), Some(&false));

        // Clearing S_old's override (retirement) leaves S_new untouched.
        {
            let _guard = lock().unwrap();
            clear_minute_overrides_locked(&root, market, key_old).unwrap();
        }
        let after = load(&root, market).unwrap();
        assert_eq!(after.symbol_minute_overrides.get(key_old), None);
        assert_eq!(after.symbol_minute_overrides.get(key_new), Some(&false));
        assert!(!is_minute_enabled_in_doc(&after, market, key_new));
        assert!(is_minute_enabled_in_doc(&after, market, key_old)); // default

        // Trashing S_old blocks only its own minute leg.
        let trash = Path::new(&root).join("shared/candle-trash");
        std::fs::create_dir_all(&trash).unwrap();
        std::fs::write(
            trash.join(format!("us-{key_old}.json")),
            json!({
                "id":"trash-b33b","market":"us","symbol":key_old,"coordinates":[],
                "deleted_at":"2026-10-01T00:00:00Z","expires_at":"2026-10-08T00:00:00Z","state":"trashed"
            })
            .to_string(),
        )
        .unwrap();
        let _guard = lock().unwrap();
        assert_eq!(
            evaluate_minute_leg_locked(&root, market, key_old, "1m"),
            MinuteLegDecision::Trashed
        );
        assert!(matches!(
            evaluate_minute_leg_locked(&root, market, key_new, "1m"),
            MinuteLegDecision::MinuteDisabled(_)
        ));
    }

    #[test]
    fn qa_read_view_expands_all_without_changing_the_saved_list() {
        let root_dir = root("qa-read");
        let root = root_dir.as_str().to_owned();
        write_masters(&root);
        ensure_migrated(&root).unwrap();
        let (doc, view) = target_read_view(&root, Market::Kr).unwrap();
        assert!(doc.symbols.is_empty());
        assert_eq!(view["effective_symbols"], json!([{"code":"005930"}]));
        assert_eq!(load(&root, Market::Kr).unwrap(), doc);
        set_mode(&root, Market::Kr, Mode::List, |_| Ok(())).unwrap();
        let (_, empty) = target_read_view(&root, Market::Kr).unwrap();
        assert_eq!(empty["effective_symbols"], json!([]));
        std::fs::remove_file(Path::new(&root).join("shared/catalog/kr/symbols.json")).unwrap();
        assert!(target_read_view(&root, Market::Kr).is_err(), "missing source is not an empty roster");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 이행은 없는 파일만 `all` 로 만들고, 있는 파일(깨진 것 포함)은 덮지 않는다.
    #[test]
    fn migration_writes_all_once_and_never_overwrites() {
        let root_dir = root("migrate");
        let root = root_dir.as_str().to_owned();
        assert!(load(&root, Market::Us).is_err(), "이행 전은 모름이다");
        let broken = path(&root, Market::Kr);
        std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
        std::fs::write(&broken, b"{torn").unwrap();

        ensure_migrated(&root).unwrap();
        let us = load(&root, Market::Us).unwrap();
        assert_eq!(us.mode, Mode::All);
        assert_eq!(us.migrated_from.as_deref(), Some("user_decision_20261022_us_all"));
        assert_eq!(std::fs::read(&broken).unwrap(), b"{torn", "깨진 파일은 덮지 않는다");
        assert!(load(&root, Market::Kr).is_err(), "깨진 파일은 빈 목록이 아니라 모름");

        std::fs::remove_file(&broken).unwrap();
        ensure_migrated(&root).unwrap();
        assert_eq!(load(&root, Market::Kr).unwrap().mode, Mode::All);
        set_mode(&root, Market::Us, Mode::List, |_| Ok(())).unwrap();
        ensure_migrated(&root).unwrap();
        assert_eq!(load(&root, Market::Us).unwrap().mode, Mode::List, "재기동이 사용자 선택을 되돌리지 않는다");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 추가는 마스터·매니페스트 대조, 제외 종목 거부, 하나라도 거부면 아무것도 안 쓴다.
    #[test]
    fn add_validates_against_master_and_is_all_or_nothing() {
        let root_dir = root("add");
        let root = root_dir.as_str().to_owned();
        ensure_migrated(&root).unwrap();
        assert!(matches!(
            add_symbols(&root, Market::Kr, &["005930".into()]),
            Err(TargetError::Unavailable(_))
        ), "마스터가 없으면 모름(503)");
        write_masters(&root);

        let before = load(&root, Market::Kr).unwrap();
        match add_symbols(&root, Market::Kr, &["005930".into(), "008500".into(), "999999".into()]) {
            Err(TargetError::Rejected(rows)) => {
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0]["reason"], "수집 제외 종목");
                assert_eq!(rows[1]["reason"], "국장 마스터에 없음");
            }
            other => panic!("expected rejection: {other:?}"),
        }
        assert_eq!(load(&root, Market::Kr).unwrap(), before, "거부면 판도 그대로");

        let (doc, added, already) = add_symbols(&root, Market::Us, &["aapl".into()]).unwrap();
        assert_eq!(added, vec!["AAPL"]);
        assert!(already.is_empty());
        assert_eq!(doc.symbols[0].exchange.as_deref(), Some("NAS"), "거래소는 매니페스트 값");
        assert_eq!(doc.version, 2);
        let (_, added, already) = add_symbols(&root, Market::Us, &["AAPL".into()]).unwrap();
        assert!(added.is_empty());
        assert_eq!(already, vec!["AAPL"]);

        let doc = remove_symbol(&root, Market::Us, "AAPL", |_| Ok(())).unwrap();
        assert!(doc.symbols.is_empty());
        assert!(matches!(
            remove_symbol(&root, Market::Us, "AAPL", |_| Ok(())),
            Err(TargetError::NotListed(_))
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// C3: 실효 집합 = 전체면 마스터(수집 제외 빼고), 목록이면 목록 ∩ 마스터. 증명은
    /// 구성원이 바뀌면 바뀐다. 레그 직전 판정은 목록에서 빠진 종목만 집는다.
    #[test]
    fn effective_set_and_leg_removal_follow_the_targets() {
        let root_dir = root("c3");
        let root = root_dir.as_str().to_owned();
        write_masters(&root);
        assert!(effective_set(&root, Market::Kr).is_err(), "이행 전은 모름");
        ensure_migrated(&root).unwrap();
        let all = effective_set(&root, Market::Kr).unwrap();
        assert_eq!(all.codes.iter().map(String::as_str).collect::<Vec<_>>(), ["005930"], "수집 제외 008500 은 빠진다");
        assert!(leg_removed(&root, Market::Kr, "005930").is_none());

        set_mode(&root, Market::Kr, Mode::List, |_| Ok(())).unwrap();
        let empty = effective_set(&root, Market::Kr).unwrap();
        assert!(empty.codes.is_empty(), "빈 목록은 확인된 0");
        assert_ne!(empty.proof_id, all.proof_id);
        let proof = leg_removed(&root, Market::Kr, "005930").expect("목록 밖 = 빠짐");
        assert!(proof.starts_with("collection_targets:"));

        add_symbols(&root, Market::Kr, &["005930".into()]).unwrap();
        let listed = effective_set(&root, Market::Kr).unwrap();
        assert_eq!(listed.proof_id, all.proof_id, "같은 구성원 = 같은 증명");
        assert!(leg_removed(&root, Market::Kr, "005930").is_none());

        let mut doc = load(&root, Market::Us).unwrap();
        doc.mode = Mode::List;
        doc.symbols.push(TargetSymbol { code: "ZZZZ".into(), exchange: None, added_at: String::new() });
        write(&root, Market::Us, &doc).unwrap();
        assert!(effective_set(&root, Market::Us).unwrap().codes.is_empty(), "매니페스트 밖 목록 종목은 대상 아님");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// F1(결정 7 — 총괄 판정): 목록→전체 전환은 전환 직전 실효 집합에 없던 종목만 재적재
    /// 대상으로 영속한다(직전에도 대상이던 종목은 제외). 왕복 전환은 합집합으로 멱등이고,
    /// 캠페인이 적용을 끝낸 종목만 비운다.
    #[test]
    fn list_to_all_records_only_newly_targeted_symbols_for_reseed() {
        let root_dir = root("f1-reseed");
        let root = root_dir.as_str().to_owned();
        write_masters(&root);
        test_admit(&root, &[], &["MSFT"]);
        let to = |mode| {
            set_mode(&root, Market::Us, mode, |doc: &CollectionTargets| {
                record_reseed_locked(&root, Market::Us, doc).map(|_| ()).map_err(unavailable)
            })
            .unwrap()
        };
        to(Mode::List);
        add_symbols(&root, Market::Us, &["AAPL".into()]).unwrap();
        to(Mode::All);
        let only_msft: BTreeSet<String> = ["MSFT".to_string()].into();
        assert_eq!(reseed_pending(&root, Market::Us).unwrap(), only_msft, "AAPL 은 직전에도 대상");
        to(Mode::List);
        to(Mode::All);
        assert_eq!(reseed_pending(&root, Market::Us).unwrap(), only_msft, "왕복은 멱등");
        finish_reseed(&root, Market::Us, &only_msft).unwrap();
        assert!(reseed_pending(&root, Market::Us).unwrap().is_empty());
        assert!(!reseed_path(&root, Market::Us).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn c4_f2_restored_and_retired_data_are_reseeded() {
        let root_dir = root("c4-retained");
        let root = root_dir.as_str().to_owned();
        test_admit(&root, &[], &["AAPL", "MSFT"]);
        set_mode(&root, Market::Us, Mode::List, |_| Ok(())).unwrap();
        let csv = Path::new(&root).join("candle-store/us/D/AAPL.csv");
        std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
        std::fs::write(&csv, "1788739200,1,2,1,2,3\n").unwrap();
        let trash = Path::new(&root).join("shared/candle-trash");
        std::fs::create_dir_all(&trash).unwrap();
        for (symbol, state) in [("AAPL","trashed"),("MSFT","deleted")] {
            std::fs::write(trash.join(format!("us-{symbol}.json")), json!({
                "id":format!("trash-{symbol}"),"market":"us","symbol":symbol,
                "coordinates":[format!("candle-store/us/D/{symbol}.csv")],
                "deleted_at":"2026-10-01T00:00:00Z","expires_at":"2026-10-08T00:00:00Z","state":state
            }).to_string()).unwrap();
        }
        assert!(set_mode(&root, Market::Us, Mode::All, |doc| {
            record_reseed_locked(&root, Market::Us, doc).map_err(unavailable)?;
            Err(TargetError::Unavailable("injected target write failure after restore".into()))
        }).is_err());
        assert_eq!(load(&root, Market::Us).unwrap().mode, Mode::List);
        set_mode(&root, Market::Us, Mode::All, |doc| record_reseed_locked(&root, Market::Us, doc).map(|_| ()).map_err(unavailable)).unwrap();
        assert_eq!(reseed_pending(&root, Market::Us).unwrap(), BTreeSet::from(["AAPL".into(), "MSFT".into()]));
        assert_eq!(std::fs::read_to_string(csv).unwrap(), "1788739200,1,2,1,2,3\n");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// C2: 입구 판정(모든 출처·WAL Abort), 빼기 = `target_removed` 은퇴(실행 중 포함,
    /// 늦은 결과·from-scratch 재시작이 되살리지 않음), 다시 추가 = 새 요청, 종목별 진행.
    #[test]
    fn admission_retirement_and_readd_creates_a_new_request() {
        use crate::candle_ingestion::{
            CandleIngestionService, Checkpoint, ControlScope, IngestionKey, RequestState,
            RestartMode,
        };
        let root_dir = root("c2");
        let root = root_dir.as_str().to_owned();
        // Physical-id-less registration is a legacy-coordinate contract; the
        // anchor keeps `LegacyV0` (D511 initializes only a completely empty store).
        let anchor = Path::new(&root).join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        write_masters(&root);
        ensure_migrated(&root).unwrap();
        let service = CandleIngestionService::open(&root).unwrap();
        let key = |asset: &str, market: &str, symbol: &str| IngestionKey {
            asset: asset.into(),
            market: market.into(),
            symbol: symbol.into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        let refusal = |result: anyhow::Result<(String, bool)>| {
            not_collected_reason(&result.unwrap_err()).map(str::to_string)
        };
        let retire = |doc: &CollectionTargets| {
            service
                .retire_target_removed("equity_us", |code| listed_or_all(doc, code))
                .map(|_| ())
                .map_err(unavailable)
        };
        let state_of = |id: &str| {
            service.snapshot().into_iter().find(|request| request.request_id == id).unwrap()
        };

        // 전체 모드: 매니페스트·마스터 안은 허용, 밖·수집 제외는 거부. 지수는 판정 밖.
        let (miss, _) = service.register(key("equity_us", "us", "AAPL"), TARGET_REQUEST_SOURCE).unwrap();
        for (asset, market, symbol) in [("equity_us", "us", "MSFT"), ("equity_kr", "krx", "008500")] {
            assert_eq!(
                refusal(service.register(key(asset, market, symbol), TARGET_REQUEST_SOURCE)).as_deref(),
                Some("수집 대상 아님")
            );
        }
        service.register(key("index_kr", "krx", "001"), TARGET_REQUEST_SOURCE).unwrap();

        // 목록 모드로 바꾸면 목록 밖 AAPL 요청은 은퇴, 어느 입구로도 새 요청이 안 생긴다.
        set_mode(&root, Market::Us, Mode::List, retire).unwrap();
        assert_eq!(state_of(&miss).error.unwrap().error_class, "target_removed");
        let before = service.snapshot().len();
        assert_eq!(
            refusal(service.register(key("equity_us", "us", "AAPL"), TARGET_REQUEST_SOURCE)).as_deref(),
            Some("수집 대상 아님")
        );
        service.requeue_wal_abort(key("equity_us", "us", "AAPL")).unwrap();
        assert_eq!(service.snapshot().len(), before, "WAL Abort 재큐도 대상 밖이면 요청 없음");

        // 추가 → 새 요청 → 완료 → 빼기 → 은퇴(완료도) → 다시 추가 → 새 요청.
        add_symbols(&root, Market::Us, &["AAPL".into()]).unwrap();
        let (first, duplicate) = service.register(key("equity_us", "us", "AAPL"), TARGET_REQUEST_SOURCE).unwrap();
        assert!(!duplicate);
        let scope = ControlScope { request_id: Some(first.clone()), ..Default::default() };
        service.start(&scope).unwrap();
        assert_eq!(service.dispatch_next().unwrap().unwrap().request_id, first);
        service.checkpoint(&first, Checkpoint::default(), 100, true).unwrap();
        assert_eq!(state_of(&first).state, RequestState::Completed);
        remove_symbol(&root, Market::Us, "AAPL", retire).unwrap();
        assert_eq!(state_of(&first).state, RequestState::Failed);
        let explicit = service.restart(&ControlScope { request_id:Some(first.clone()), ..Default::default() }, RestartMode::FromScratch).unwrap();
        assert_eq!(explicit.len(),1, "explicit restart is independent of automatic membership");
        service.pause(&ControlScope {request_id:Some(explicit[0].clone()),..Default::default()}).unwrap();
        add_symbols(&root, Market::Us, &["AAPL".into()]).unwrap();
        let (second, duplicate) = service.register(key("equity_us", "us", "AAPL"), TARGET_REQUEST_SOURCE).unwrap();
        assert!(!duplicate && second != first, "다시 추가는 새 요청");

        // 실행 중 빼기: 늦은 체크포인트·실패가 은퇴를 덮지 않는다.
        service.start(&ControlScope { request_id: Some(second.clone()), ..Default::default() }).unwrap();
        assert_eq!(service.dispatch_next().unwrap().unwrap().request_id, second);
        remove_symbol(&root, Market::Us, "AAPL", retire).unwrap();
        assert_eq!(service.checkpoint(&second, Checkpoint::default(), 100, true).unwrap(), RequestState::Failed);
        service.fail(&second, "fetch_or_write", "ingestion_failed", "late", true).unwrap();
        assert_eq!(state_of(&second).error.unwrap().error_class, "target_removed");

        // 종목별 진행: 다시 추가한 AAPL 은 대기, 요청 없는 종목은 미확인.
        add_symbols(&root, Market::Us, &["AAPL".into()]).unwrap();
        let (third, _) = service.register(key("equity_us", "us", "AAPL"), TARGET_REQUEST_SOURCE).unwrap();
        let mut doc = load(&root, Market::Us).unwrap();
        doc.symbols.push(TargetSymbol { code: "ZZZZ".into(), exchange: None, added_at: String::new() });
        let view = progress(Market::Us, &doc, &service.snapshot());
        assert_eq!(view["symbols"][0]["state"], "waiting");
        assert_eq!(view["symbols"][0]["requests"][0]["request_id"], third.as_str());
        assert_eq!(view["symbols"][1]["state"], "unknown");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_targets_without_exclusions_deserialize_and_serialize_empty_array() {
        let root_dir = root("legacy-exclusions");
        let root = root_dir.as_str().to_owned();
        write_masters(&root);
        for market in [Market::Kr, Market::Us] {
            let file = path(&root, market);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let legacy = json!({"version": 3, "mode": "all", "symbols": [], "updated_at": "legacy"});
            std::fs::write(&file, legacy.to_string()).unwrap();
            let doc = load(&root, market).unwrap();
            assert!(doc.excluded_symbols.is_empty());
            let (_, Json(body)) = ok_body(market, &doc, json!({}));
            assert_eq!(body["targets"]["excluded_symbols"], json!([]));
            assert_eq!(std::fs::read(&file).unwrap(), legacy.to_string().into_bytes());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn all_mode_exclusions_retire_keep_csv_apply_everywhere_and_reinclude() {
        use crate::candle_ingestion::{
            CandleIngestionService, ControlScope, IngestionKey, RequestState,
        };
        let root_dir = root("all-exclusions");
        let root = root_dir.as_str().to_owned();
        let anchor = Path::new(&root).join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        test_admit(&root, &["005930", "000660"], &["AAPL", "MSFT"]);
        let csv = Path::new(&root).join("candle-store/us/D/AAPL.csv");
        std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
        std::fs::write(&csv, "1788739200,1,2,1,2,3\n").unwrap();

        let service = CandleIngestionService::open(&root).unwrap();
        let key = |timeframe: &str| IngestionKey {
            asset: "equity_us".into(),
            market: "us".into(),
            symbol: "AAPL".into(),
            timeframe: timeframe.into(),
            physical_id: None,
            identity_map_revision: None,
        };
        let (running, _) = service.register(key("D"), TARGET_REQUEST_SOURCE).unwrap();
        service
            .start(&ControlScope { request_id: Some(running.clone()), ..Default::default() })
            .unwrap();
        assert_eq!(service.dispatch_next().unwrap().unwrap().request_id, running);
        let (waiting, _) = service.register(key("W"), TARGET_REQUEST_SOURCE).unwrap();
        let state_of = |id: &str| {
            service.snapshot().into_iter().find(|request| request.request_id == id).unwrap()
        };
        assert_eq!(state_of(&running).state, RequestState::Running);
        assert!(matches!(state_of(&waiting).state, RequestState::New | RequestState::Queued));

        let (_, before_view) = target_read_view(&root, Market::Us).unwrap();
        assert_eq!(before_view["effective_minute_count"], 2);
        assert_eq!(before_view["capacity_projection"]["effective_daily_symbols"], 2);

        let retire = |doc: &CollectionTargets| {
            service
                .retire_target_removed("equity_us", |code| listed_or_all(doc, code))
                .map(|_| ())
                .map_err(unavailable)
        };
        let before = load(&root, Market::Us).unwrap();
        let (doc, excluded, already) =
            exclude_symbols(&root, Market::Us, &[" aapl ".into(), "AAPL".into()], retire).unwrap();
        assert_eq!(excluded, vec!["AAPL"]);
        assert!(already.is_empty());
        assert_eq!(doc.version, before.version + 1);
        assert_eq!(doc.excluded_symbols.len(), 1);
        assert_eq!(doc.excluded_symbols[0].code, "AAPL");
        assert!(!doc.excluded_symbols[0].excluded_at.is_empty());
        assert_eq!(state_of(&running).state, RequestState::Failed);
        assert_eq!(state_of(&running).error.unwrap().error_class, "target_removed");
        assert_eq!(state_of(&waiting).state, RequestState::Failed);
        assert_eq!(state_of(&waiting).error.unwrap().error_class, "target_removed");
        assert_eq!(std::fs::read_to_string(&csv).unwrap(), "1788739200,1,2,1,2,3\n");

        let version = doc.version;
        let (idempotent, again_excluded, again_already) =
            exclude_symbols(&root, Market::Us, &["AAPL".into()], |_| Ok(())).unwrap();
        assert!(again_excluded.is_empty());
        assert_eq!(again_already, vec!["AAPL"]);
        assert_eq!(idempotent.version, version);
        assert_eq!(load(&root, Market::Us).unwrap(), idempotent);

        let effective = effective_set(&root, Market::Us).unwrap();
        assert!(!effective.codes.contains("AAPL"));
        assert!(effective.codes.contains("MSFT"));
        assert!(!is_effective(&root, Market::Us, "AAPL").unwrap());
        assert!(is_effective(&root, Market::Us, "MSFT").unwrap());
        assert!(!is_effective(&root, Market::Us, "../bad").unwrap());
        assert!(!is_effective_projection(&root, Market::Us, "AAPL").unwrap());
        assert!(is_effective_projection(&root, Market::Us, "MSFT").unwrap());
        let projected = projection_targets(&root, Market::Us).unwrap();
        assert!(!projected.contains("AAPL"));
        assert!(projected.contains("MSFT"));
        let (_, view) = target_read_view(&root, Market::Us).unwrap();
        assert_eq!(view["effective_symbols"], json!([{"code": "MSFT"}]));
        assert_eq!(view["effective_minute_count"], 1);
        assert_eq!(view["capacity_projection"]["effective_daily_symbols"], 1);
        assert_eq!(view["capacity_projection"]["effective_minute_symbols"], 1);
        let projection = capacity_projection_for_doc(&root, Market::Us, &idempotent).unwrap();
        assert_eq!(projection["effective_daily_symbols"], 1);
        assert_eq!(projection["effective_minute_symbols"], 1);
        assert!(leg_removed(&root, Market::Us, "AAPL")
            .expect("excluded in all mode is removed")
            .starts_with("collection_targets:"));
        assert!(leg_removed(&root, Market::Us, "MSFT").is_none());

        let (included_doc, included_code) =
            include_symbol(&root, Market::Us, " aapl ", |_| Ok(())).unwrap();
        assert_eq!(included_code, "AAPL");
        assert_eq!(included_doc.version, idempotent.version + 1);
        assert!(included_doc.excluded_symbols.is_empty());
        assert_eq!(load(&root, Market::Us).unwrap(), included_doc);
        let restored = effective_set(&root, Market::Us).unwrap();
        assert!(restored.codes.contains("AAPL"));
        assert!(is_effective(&root, Market::Us, "AAPL").unwrap());
        assert!(is_effective_projection(&root, Market::Us, "AAPL").unwrap());
        let (_, view) = target_read_view(&root, Market::Us).unwrap();
        assert_eq!(view["capacity_projection"]["effective_daily_symbols"], 2);
        assert_eq!(view["capacity_projection"]["effective_minute_symbols"], 2);
        assert!(leg_removed(&root, Market::Us, "AAPL").is_none());
        assert!(matches!(
            include_symbol(&root, Market::Us, "AAPL", |_| Ok(())),
            Err(TargetError::NotListed(code)) if code == "AAPL"
        ));
        assert!(matches!(
            include_symbol(&root, Market::Us, "../bad", |_| Ok(())),
            Err(TargetError::BadRequest(_))
        ));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn list_mode_preserves_exclusions_and_reapplies_on_return_to_all() {
        let root_dir = root("list-exclusions");
        let root = root_dir.as_str().to_owned();
        test_admit(&root, &["005930", "000660"], &[]);
        let (excluded_doc, excluded, already) =
            exclude_symbols(&root, Market::Kr, &["005930".into()], |_| Ok(())).unwrap();
        assert_eq!(excluded, vec!["005930"]);
        assert!(already.is_empty());
        assert!(!is_effective(&root, Market::Kr, "005930").unwrap());

        set_mode(&root, Market::Kr, Mode::List, |_| Ok(())).unwrap();
        let listed = load(&root, Market::Kr).unwrap();
        assert_eq!(listed.excluded_symbols, excluded_doc.excluded_symbols);
        add_symbols(&root, Market::Kr, &["005930".into()]).unwrap();
        let listed = load(&root, Market::Kr).unwrap();
        assert_eq!(listed.excluded_symbols, excluded_doc.excluded_symbols);
        assert!(listed_or_all(&listed, "005930"));
        assert!(is_effective(&root, Market::Kr, "005930").unwrap());
        assert!(is_effective_projection(&root, Market::Kr, "005930").unwrap());
        assert!(projection_targets(&root, Market::Kr).unwrap().contains("005930"));
        assert!(effective_set(&root, Market::Kr).unwrap().codes.contains("005930"));
        let (_, view) = target_read_view(&root, Market::Kr).unwrap();
        assert_eq!(view["effective_symbols"], json!([{"code": "005930"}]));
        assert!(leg_removed(&root, Market::Kr, "005930").is_none());

        set_mode(&root, Market::Kr, Mode::All, |_| Ok(())).unwrap();
        let all = load(&root, Market::Kr).unwrap();
        assert_eq!(all.excluded_symbols, excluded_doc.excluded_symbols);
        assert!(!listed_or_all(&all, "005930"));
        assert!(!is_effective(&root, Market::Kr, "005930").unwrap());
        assert!(!is_effective_projection(&root, Market::Kr, "005930").unwrap());
        assert!(!projection_targets(&root, Market::Kr).unwrap().contains("005930"));
        let effective = effective_set(&root, Market::Kr).unwrap();
        assert!(!effective.codes.contains("005930"));
        assert!(effective.codes.contains("000660"));
        let (_, view) = target_read_view(&root, Market::Kr).unwrap();
        assert_eq!(view["effective_symbols"], json!([{"code": "000660"}]));
        assert!(leg_removed(&root, Market::Kr, "005930")
            .expect("reapplied exclusion")
            .starts_with("collection_targets:"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exclusions_validate_codes_and_are_all_or_nothing() {
        let root_dir = root("exclude-validation");
        let root = root_dir.as_str().to_owned();
        test_admit(&root, &["005930"], &["AAPL"]);
        let before = load(&root, Market::Kr).unwrap();
        match exclude_symbols(
            &root,
            Market::Kr,
            &[
                "005930".into(),
                "008500".into(),
                "999999".into(),
                "bad code".into(),
            ],
            |_| Ok(()),
        ) {
            Err(TargetError::Rejected(rows)) => {
                assert_eq!(rows.len(), 3);
                assert_eq!(rows[0]["reason"], "수집 제외 종목");
                assert_eq!(rows[1]["reason"], "국장 마스터에 없음");
                assert_eq!(rows[2]["reason"], "형식 오류");
            }
            other => panic!("expected rejection: {other:?}"),
        }
        assert_eq!(load(&root, Market::Kr).unwrap(), before);
        assert!(matches!(
            exclude_symbols(&root, Market::Kr, &[], |_| Ok(())),
            Err(TargetError::BadRequest(_))
        ));
        let us_before = load(&root, Market::Us).unwrap();
        assert!(matches!(
            exclude_symbols(&root, Market::Us, &["ZZZZ".into()], |_| Ok(())),
            Err(TargetError::Rejected(rows))
                if rows.len() == 1 && rows[0]["reason"] == "미장 매니페스트에 없음"
        ));
        assert_eq!(load(&root, Market::Us).unwrap(), us_before);
        std::fs::remove_dir_all(root).unwrap();
    }

}
