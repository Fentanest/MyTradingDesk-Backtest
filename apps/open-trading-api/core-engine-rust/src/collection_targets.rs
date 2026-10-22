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
//! 이 모듈은 저장·이행·조회/변경 API 만 맡는다. 추가 즉시 적재·빼기 은퇴(C2),
//! 정기 작업 연결(C3), 휴지통(C4)은 이 저장소를 읽는 쪽에서 붙인다.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Mutex,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Market {
    Kr,
    Us,
}

impl Market {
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
pub(crate) struct CollectionTargets {
    pub version: u64,
    pub mode: Mode,
    pub symbols: Vec<TargetSymbol>,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrated_from: Option<String>,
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
    serde_json::from_slice(&bytes)
        .with_context(|| format!("collection targets malformed: {}", path.display()))
}

fn write(data_root: &str, market: Market, doc: &CollectionTargets) -> Result<()> {
    let text = serde_json::to_string_pretty(doc)?;
    crate::backfill_util::write_atomic(&path(data_root, market), &text)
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
                mode: Mode::All,
                symbols: Vec::new(),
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
/// 쓰지 않는다(판도 그대로).
fn mutate(
    data_root: &str,
    market: Market,
    apply: impl FnOnce(&mut CollectionTargets) -> Result<bool, TargetError>,
) -> Result<(CollectionTargets, bool), TargetError> {
    let _guard = TARGETS_LOCK
        .lock()
        .map_err(|_| TargetError::Unavailable("collection targets lock poisoned".into()))?;
    let mut doc = load(data_root, market).map_err(unavailable)?;
    if !apply(&mut doc)? {
        return Ok((doc, false));
    }
    doc.version += 1;
    doc.updated_at = now_rfc3339();
    write(data_root, market, &doc).map_err(unavailable)?;
    Ok((doc, true))
}

pub(crate) fn set_mode(
    data_root: &str,
    market: Market,
    mode: Mode,
) -> Result<(CollectionTargets, bool), TargetError> {
    mutate(data_root, market, |doc| {
        if doc.mode == mode {
            return Ok(false);
        }
        doc.mode = mode;
        Ok(true)
    })
}

/// 국장 코드 형식(마스터 대조 전 거름). 신형 영숫자 코드(예: `0009K0`)도 받는다.
fn normalize_kr_code(raw: &str) -> Option<String> {
    let code = raw.trim().to_ascii_uppercase();
    (!code.is_empty()
        && code.len() <= 12
        && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
    .then_some(code)
}

fn normalize_code(market: Market, raw: &str) -> Option<String> {
    match market {
        Market::Kr => normalize_kr_code(raw),
        Market::Us => crate::us_candle_store::normalize_symbol(raw),
    }
}

/// 추가 검증 기준 — 국장 = KR 마스터 코드, 미장 = 매니페스트 종목 → 거래소.
/// 읽을 수 없거나 비어 있으면 모름(503)이다.
fn known_symbols(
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
    let (doc, _) = mutate(data_root, market, |doc| {
        let now = now_rfc3339();
        for (code, exchange) in wanted {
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
    })?;
    Ok((doc, added, already))
}

pub(crate) fn remove_symbol(
    data_root: &str,
    market: Market,
    raw: &str,
) -> Result<CollectionTargets, TargetError> {
    let code = normalize_code(market, raw)
        .ok_or_else(|| TargetError::BadRequest("종목 코드 형식 오류".into()))?;
    let (doc, _) = mutate(data_root, market, |doc| {
        let before = doc.symbols.len();
        doc.symbols.retain(|row| row.code != code);
        if doc.symbols.len() == before {
            return Err(TargetError::NotListed(code.clone()));
        }
        Ok(true)
    })?;
    Ok(doc)
}

// ---------------------------------------------------------------------------
// HTTP (게이트웨이가 중계하고, 변경은 게이트웨이에서 운영자 챌린지를 거친다)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct RouteState {
    root: String,
}

pub(crate) fn routes<S: Clone + Send + Sync + 'static>(root: String) -> Router<S> {
    Router::new()
        .route("/api/collection-targets/:market", get(get_handler))
        .route("/api/collection-targets/:market/mode", put(mode_handler))
        .route("/api/collection-targets/:market/symbols", post(add_handler))
        .route(
            "/api/collection-targets/:market/symbols/:code",
            delete(remove_handler),
        )
        .with_state(RouteState { root })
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

async fn get_handler(
    State(state): State<RouteState>,
    UrlPath(market): UrlPath<String>,
) -> (StatusCode, Json<Value>) {
    let market = match parse_market(&market) {
        Ok(market) => market,
        Err(error) => return error.into_response(),
    };
    let root = state.root;
    match blocking(move || load(&root, market).map_err(unavailable)).await {
        Ok(doc) => ok_body(market, &doc, json!({})),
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
    let root = state.root;
    match blocking(move || set_mode(&root, market, body.mode)).await {
        Ok((doc, changed)) => ok_body(market, &doc, json!({"changed": changed})),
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
    let root = state.root;
    match blocking(move || add_symbols(&root, market, &body.codes)).await {
        Ok((doc, added, already)) => {
            ok_body(market, &doc, json!({"added": added, "already": already}))
        }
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
    let root = state.root;
    match blocking(move || remove_symbol(&root, market, &code)).await {
        Ok(doc) => ok_body(market, &doc, json!({})),
        Err(error) => error.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(tag: &str) -> String {
        let dir = std::env::temp_dir().join(format!(
            "collection-targets-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.to_string_lossy().into_owned()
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

    /// 이행은 없는 파일만 `all` 로 만들고, 있는 파일(깨진 것 포함)은 덮지 않는다.
    #[test]
    fn migration_writes_all_once_and_never_overwrites() {
        let root = root("migrate");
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
        set_mode(&root, Market::Us, Mode::List).unwrap();
        ensure_migrated(&root).unwrap();
        assert_eq!(load(&root, Market::Us).unwrap().mode, Mode::List, "재기동이 사용자 선택을 되돌리지 않는다");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 추가는 마스터·매니페스트 대조, 제외 종목 거부, 하나라도 거부면 아무것도 안 쓴다.
    #[test]
    fn add_validates_against_master_and_is_all_or_nothing() {
        let root = root("add");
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

        let doc = remove_symbol(&root, Market::Us, "AAPL").unwrap();
        assert!(doc.symbols.is_empty());
        assert!(matches!(
            remove_symbol(&root, Market::Us, "AAPL"),
            Err(TargetError::NotListed(_))
        ));
        let _ = std::fs::remove_dir_all(&root);
    }
}
