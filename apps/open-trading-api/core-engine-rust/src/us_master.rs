//! KIS 미장 마스터 파일 수집기 — 미장 "전종목 명단"의 정본.
//!
//! # 왜 KIS 마스터인가
//! 국장 4,368종목 명단의 출처가 LS TR 이 아니라 KIS 정적 마스터 파일이었다
//! ([`crate::master`], `kospi_code.mst.zip` / `kosdaq_code.mst.zip`). 같은 서버가
//! 미장 3거래소 마스터도 같은 규칙으로 공개한다:
//!     https://new.real.download.dws.co.kr/common/master/nasmst.cod.zip  (나스닥)
//!     https://new.real.download.dws.co.kr/common/master/nysmst.cod.zip  (뉴욕)
//!     https://new.real.download.dws.co.kr/common/master/amsmst.cod.zip  (아멕스)
//!
//! **무인증·무유량 정적 다운로드다** — 브로커 REST 게이트(`ls_rest::pace()`, 계정 전역
//! 1.1초 직렬)를 지나지 않는다. 즉 국장 백필/일봉 업데이터/수급이 나눠 쓰는 예산을
//! 한 콜도 쓰지 않는다(CLAUDE.md 규칙 7 과 무관한 경로다).
//!
//! LS `g3190`(해외 마스터)은 쓰지 않는다: 현재 코드가 명세에 없는 `exgubun="0"` 을
//! 보내 실측 캐시(`data/archive/catalog/ls_overseas_symbols_US_0.json`)가 `items: 0`
//! 이고, 고쳐도 `10페이지 × 500건 = 5,000건` 상한이라 12,693건을 담지 못한다.
//!
//! # 레코드 포맷 (실측 2026-08-09, 3파일 전건)
//! - **탭(`0x09`) 구분 24필드, 헤더 없음**. 국장 `.mst` 의 고정폭과 **다르다** —
//!   [`crate::master::parse_mst`] 를 재사용하면 안 된다.
//! - 줄 끝 LF 단독(CR 0건, NUL 0건), 파일 끝 개행 있음 → 마지막 빈 줄 스킵 필요.
//! - 인코딩 cp949(`encoding_rs::EUC_KR` 로 전건 무오류 디코드).
//! - `[8] Security type` = `1`:지수 `2`:주식 `3`:ETP(ETF) `4`:워런트.
//!   실측은 `2`=6,701 / `3`=5,992 이고 `1`·`4` 는 0건이다.
//! - `[11] data type` 은 **전건 빈 문자열**, `[18] DR 국가코드`도 대부분 빈 문자열이다.
//!   그래서 `split_whitespace()` 나 "빈 토큰 필터링"을 쓰면 컬럼이 통째로 밀린다.
//!   반드시 `split(b'\t')` 로 자르고 **길이 24 를 검증**한 뒤 인덱스로 접근한다.
//!
//! # 저장소에 있던 파이썬 파서를 그대로 옮기지 않은 이유
//! `stocks_info/overseas_stock_code.py:43` 의 `pd.read_table(..., sep='\t')` 는
//! `header` 인자가 없어 pandas 기본값 `header=0` 이 걸리고, 헤더가 없는 이 파일의
//! **첫 데이터 행을 통째로 잃는다**(실측: NYS 의 `A` = Agilent Technologies 유실).
//! 그 뒤 `:44` 가 `df.columns = columns` 로 이름만 덮어써서 아무도 눈치채지 못했다.
//! `MCP/.../master_file.py:1081` 도 같은 버그다. **여기서는 첫 줄을 건너뛰지 않는다.**
//!
//! # 산출물 2종
//! 1. `${DATA_ROOT}/catalog/kis-us/us-master-latest.json` — **이 모듈이 소유하는 정본**.
//!    24필드에서 뽑은 전 종목이 들어가고, 백필 대상에서 **거른 종목도 지우지 않고**
//!    `eligible=false` + `exclude_reason` 으로 남긴다(지워버리면 왜 없는지 알 수 없다).
//! 2. `${DATA_ROOT}/shared/catalog/us/symbols.json` — [`crate::us_candle_store`] 매니페스트.
//!    마스터를 **세 번째 discovery source(`"master"`)** 로 append-only 승격한다.
//!
//! ## 승격 규약 — 왜 `active` 를 건드리지 않는가
//! `UsSymbol::active` 의 뜻은 *"워치리스트/피드 유니버스에서 발견됐었나"*(발견 코드는
//! PLAN-v0.3 §3.1 로 제거돼 지금은 아무도 쓰지 않는 동결값)이고,
//! `us_candle_store::active_universe()` 가 그것으로 **이번 런이 실제로 돌 종목**을
//! 고른 뒤 `US_CANDLE_MAX_SYMBOLS`(기본 64)로 **알파벳 앞에서 자른다**.
//! 마스터 12,228종을 `active=true` 로 올리면 `AAPL` 은 남고 `TSLA`·`XOM` 이 잘려나가
//! 지금 도는 백필이 조용히 망가진다. 그래서 **마스터로만 발견된 종목은 `active=false`**
//! 로 들어간다 — 기존 정의상 정확히 맞는 값이기도 하다(워치리스트/피드에 없으니까).
//! 명단은 12,228종이 되고 실행 대상은 종전 그대로다. 마스터 전체를 백필 대상으로
//! 삼는 것은 **우선순위 큐 도입과 같이** 결정할 별건이다(실측 추정 52만 콜/약 15일).
//!
//! ## `us-symbols.json` 확장 필드는 왕복에서 살아남는다 (정본은 여전히 1번 파일)
//! 종전에는 `us_candle_store::merge_universe` 가 `Vec<UsSymbol>`(5필드)로
//! 역/직렬화해서, 백필·증분·딥닝 런이 한 번만 돌아도 여기서 붙인
//! `name_en`/`security_type` **그리고 `exchcd_source`/`exchcd_conflict` 까지**
//! 통째로 지워졌다. 그 두 필드가 사라지면 아래 "exchcd 충돌은 마스터가 이긴다"는
//! 계약이 **쓰기 전용**이 된다 — 실제로 `merge_universe` 가 발견 토큰으로 `exchcd`
//! 를 무조건 덮어써서 마스터 판정이 매 런 되돌아갔다(실측 `WMT`: 마스터 82 ↔
//! `.env` `NYS:WMT` 81 무한 왕복, 그 종목만 25종 중 0봉).
//!
//! 그래서 `UsSymbol` 에 `#[serde(flatten)] extra` 를 두어 **모르는 필드를 전부
//! 보존**하고, `merge_universe` 가 `exchcd_source == "master"` 인 행의 조회 축을
//! 덮지 않게 했다. 그 발견 병합은 PLAN-v0.3 §3.1 로 제거돼 이제 매니페스트를
//! `Vec<UsSymbol>` 로 되쓰는 코드가 없다. 그래도 정본은
//! `catalog/kis-us/us-master-latest.json` 이고, 이 수집은 확장 필드를 **멱등하게 다시
//! 입힌다** — 보존은 계약이 아니라 안전장치다.
//!
//! # 실패해도 기존 명단을 지우지 않는다
//! - 3파일 중 **하나라도 실패하면 아무것도 쓰지 않는다**(`try_join!`). 2개만 쓰면
//!   나머지 거래소가 통째로 명단에서 빠진다.
//! - 어느 파일이든 0건이면 거부한다.
//! - 직전 성공 대비 **거래소별로** 70% 미만이면 거부한다. 총합만 보면 NYS(전체의
//!   22.5%)가 통째로 비어도 통과해 버린다 — 그래서 소스별로 본다.
//! - 기존 `us-symbols.json` 이 파싱되지 않으면 승격을 **중단**한다(덮어쓰지 않는다).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::master::unzip_first_entry;

/// 마스터 파일이 놓인 KIS 정적 배포 경로. 국장 `.mst.zip` 과 같은 디렉터리다.
pub const MASTER_BASE_URL: &str = "https://new.real.download.dws.co.kr/common/master/";

/// 한 거래소 마스터 파일의 명세. `exchange_id` 는 파일 안 `[1]` 필드의 기대값이고,
/// 실제 값은 레코드에서 읽는다(여기 값은 대조용이다 — 추측으로 덮어쓰지 않는다).
#[derive(Debug, Clone, Copy)]
pub struct MasterSourceSpec {
    pub exchange: &'static str,
    pub exchange_id: &'static str,
    pub file: &'static str,
}

/// 다운로드 대상 3종. **순서가 규약이다** — 심볼이 두 거래소에 겹치면 앞이 이긴다
/// (실측 중복 0건이지만 스토어 경로가 `{SYMBOL}.csv` 로 거래소를 안 담으므로
/// 계약을 명시해 둔다).
pub const SOURCES: [MasterSourceSpec; 3] = [
    MasterSourceSpec {
        exchange: "NAS",
        exchange_id: "22",
        file: "nasmst.cod.zip",
    },
    MasterSourceSpec {
        exchange: "NYS",
        exchange_id: "21",
        file: "nysmst.cod.zip",
    },
    MasterSourceSpec {
        exchange: "AMS",
        exchange_id: "23",
        file: "amsmst.cod.zip",
    },
];

impl MasterSourceSpec {
    pub fn url(&self) -> String {
        format!("{MASTER_BASE_URL}{}", self.file)
    }
}

/// 탭 구분 레코드의 필드 수. 실측 3파일 전건 24이며, **다르면 그 줄을 버린다**
/// (밀린 인덱스로 엉뚱한 값을 읽느니 사유를 남기고 빠지는 편이 낫다).
const FIELD_COUNT: usize = 24;

const F_NATIONAL_CODE: usize = 0;
const F_EXCHANGE_ID: usize = 1;
const F_EXCHANGE_CODE: usize = 2;
const F_EXCHANGE_NAME: usize = 3;
const F_SYMBOL: usize = 4;
const F_KOREA_NAME: usize = 6;
const F_ENGLISH_NAME: usize = 7;
const F_SECURITY_TYPE: usize = 8;
const F_CURRENCY: usize = 9;
const F_INDUSTRY_CODE: usize = 19;
const F_TICK_SIZE_TYPE: usize = 21;
const F_CLASSIFICATION: usize = 22;

/// 백필 대상으로 삼을 `Security type`. 실측상 100% 통과하므로 **명단 축소 효과는
/// 0 이고, 스키마 계약 방어용**이다 — 나중에 지수(`1`)·워런트(`4`)가 섞여 들어오면
/// 그 즉시 `exclude_reason` 으로 드러난다.
const ELIGIBLE_SECURITY_TYPES: [&str; 2] = ["2", "3"];

// ---------------------------------------------------------------------------
// 파싱
// ---------------------------------------------------------------------------

/// 마스터 한 줄에서 우리가 쓰는 필드만 뽑은 것. 24필드 전부를 들고 다니지 않는
/// 이유는 나머지(호가단위 상세, 주문수량 등)가 명단·검색·조회축 어디에도 쓰이지
/// 않기 때문이다. 필요해지면 여기에 필드를 늘리면 된다(원본 zip 은 보관한다).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterRecord {
    /// `[4] Symbol` — 정규화 전 원본. `/` 가 섞인 우선주·유닛이 실측 465건 있다.
    pub raw_symbol: String,
    /// `[2] Exchange code` — `NAS` / `NYS` / `AMS`.
    pub exchange: String,
    /// `[1] Exchange id` — `22` / `21` / `23`. LS `exchcd`(81/82)와 다른 축이다.
    pub exchange_id: String,
    /// `[3] Exchange name` — `나스닥` / `뉴욕` / `아멕스` (cp949 한글).
    pub exchange_name: String,
    /// `[6] Korea name`.
    pub name_ko: String,
    /// `[7] English name`.
    pub name_en: String,
    /// `[8] Security type` — `1`지수 `2`주식 `3`ETP `4`워런트.
    pub security_type: String,
    /// `[9] currency` — 실측 전건 `USD`.
    pub currency: String,
    /// `[19] 업종분류코드`.
    pub industry_code: String,
    /// `[21] Tick size Type`.
    pub tick_size_type: String,
    /// `[22] 구분코드` — `001`ETF `002`ETN `003`ETC `004`Others `005`VIX ETF
    /// `006`VIX ETN. 주식은 공백 3자라 트림 후 빈 문자열이 된다.
    pub classification: String,
}

/// 한 파일 파싱 결과 + 버린 줄의 사유. 사유를 세지 않으면 "12,693 이어야 하는데
/// 12,600 이 나왔다"를 나중에 설명할 수 없다.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ParseOutcome {
    pub records: Vec<UsMasterRecord>,
    /// 필드 수가 24가 아니라 버린 줄.
    pub skipped_field_count: usize,
    /// `[4] Symbol` 이 빈 줄.
    pub skipped_empty_symbol: usize,
    /// `[2] Exchange code` 또는 `[1] Exchange id` 가 그 파일의 기대값과 다른 줄
    /// (버리지 않고 세기만 한다 — 값은 레코드 쪽을 믿는다).
    pub exchange_mismatch: usize,
}

/// 미장 마스터(`*.COD`) 한 파일 파싱.
///
/// `spec` 은 **검증용**이다 — 거래소는 레코드의 `[2]`/`[1]` 을 그대로 쓰고, 파일이
/// 선언한 기대값과 어긋난 줄만 세어서 로그에 남긴다(배포 포맷이 바뀌었을 때
/// 조용히 넘어가지 않게 한다. 추측으로 값을 고쳐 쓰지는 않는다).
pub fn parse_cod(bytes: &[u8], spec: MasterSourceSpec) -> ParseOutcome {
    let mut out = ParseOutcome::default();
    for line in bytes.split(|b| *b == b'\n') {
        // 지금 실측은 LF 단독이지만 CR 트림은 방어적으로 둔다(넣어서 손해가 없다).
        let line = match line.last() {
            Some(b'\r') => &line[..line.len() - 1],
            _ => line,
        };
        if line.is_empty() {
            continue; // 파일 끝 개행이 만드는 마지막 빈 줄.
        }
        let fields: Vec<&[u8]> = line.split(|b| *b == b'\t').collect();
        if fields.len() != FIELD_COUNT {
            out.skipped_field_count += 1;
            continue;
        }
        let raw_symbol = decode_field(fields[F_SYMBOL]);
        if raw_symbol.is_empty() {
            out.skipped_empty_symbol += 1;
            continue;
        }
        let exchange = decode_field(fields[F_EXCHANGE_CODE]);
        let exchange_id = decode_field(fields[F_EXCHANGE_ID]);
        if !exchange.eq_ignore_ascii_case(spec.exchange) || exchange_id != spec.exchange_id {
            out.exchange_mismatch += 1;
        }
        out.records.push(UsMasterRecord {
            raw_symbol,
            exchange,
            exchange_id,
            exchange_name: decode_field(fields[F_EXCHANGE_NAME]),
            name_ko: decode_field(fields[F_KOREA_NAME]),
            name_en: decode_field(fields[F_ENGLISH_NAME]),
            security_type: decode_field(fields[F_SECURITY_TYPE]),
            currency: decode_field(fields[F_CURRENCY]),
            industry_code: decode_field(fields[F_INDUSTRY_CODE]),
            tick_size_type: decode_field(fields[F_TICK_SIZE_TYPE]),
            classification: decode_field(fields[F_CLASSIFICATION]),
            // `[0] National code`(전건 `US`)는 대조만 하고 보관하지 않는다.
        });
        debug_assert_eq!(decode_field(fields[F_NATIONAL_CODE]), "US");
    }
    out
}

/// cp949 한 필드 디코드. 탭으로 이미 잘린 뒤라 경계가 확정돼 있고, cp949 다바이트
/// 트레일 범위에 `0x09` 가 없어 바이트 단위 분리가 안전하다(실측 검증).
fn decode_field(b: &[u8]) -> String {
    let (decoded, _enc, _had_errors) = encoding_rs::EUC_KR.decode(b);
    decoded.trim().to_string()
}

// ---------------------------------------------------------------------------
// 카탈로그(정본)
// ---------------------------------------------------------------------------

/// 명단 한 줄. **거른 종목도 지우지 않고** `eligible=false` + `exclude_reason` 으로
/// 남긴다 — "왜 12,693 이 아니라 12,228 인가"를 나중에 이 파일만 보고 답할 수 있어야
/// 한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterCatalogEntry {
    /// 스토어/조회 키(대문자 `A-Z0-9.-`). 정규화에 실패했으면 `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(flatten)]
    pub record: UsMasterRecord,
    /// LS 조회 축(`81` 뉴욕·아멕스 / `82` 나스닥). `normalize_exchcd` 단일 진실원.
    pub exchcd: String,
    /// 백필/승격 대상인가.
    pub eligible: bool,
    /// 제외 사유(`symbol_charset` / `security_type` / `duplicate_symbol`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_reason: Option<String>,
}

/// 한 다운로드 소스의 출처 기록. 다음 런의 조건부 GET(`If-Modified-Since`)과
/// 거래소별 sanity floor 가 이 값을 쓴다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterSourceMeta {
    pub exchange: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
    pub zip_bytes: usize,
    pub raw_bytes: usize,
    pub records: usize,
    #[serde(default)]
    pub skipped_field_count: usize,
    #[serde(default)]
    pub skipped_empty_symbol: usize,
    #[serde(default)]
    pub exchange_mismatch: usize,
    /// 보관한 원본 zip 경로(실패하면 `None` — 보관 실패가 갱신을 막지는 않는다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_zip: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterCounts {
    pub total: usize,
    pub eligible: usize,
    pub excluded: usize,
    pub by_exchange: BTreeMap<String, usize>,
    pub by_security_type: BTreeMap<String, usize>,
    pub by_exclude_reason: BTreeMap<String, usize>,
    /// `exchcd` 별 대상 종목 수(81/82) — LS 조회 축 기준 분포.
    pub eligible_by_exchcd: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterCatalog {
    /// 이 카탈로그가 만들어진 시각(RFC3339 UTC). `us-symbols.json` 각 행의
    /// `last_seen_in_master` 와 비교해 상폐·티커변경 후보를 판정한다.
    pub synced_at: String,
    pub sources: Vec<UsMasterSourceMeta>,
    pub counts: UsMasterCounts,
    pub symbols: Vec<UsMasterCatalogEntry>,
}

/// `{data_root}/catalog/kis-us/us-master-latest.json`.
pub fn catalog_path(data_root: &str) -> PathBuf {
    Path::new(data_root)
        .join("catalog/kis-us")
        .join("us-master-latest.json")
}

/// 직전 카탈로그(없거나 깨졌으면 `None`). 조건부 GET 과 sanity floor 의 기준값이다.
pub fn load_catalog(data_root: &str) -> Option<UsMasterCatalog> {
    let text = std::fs::read_to_string(catalog_path(data_root)).ok()?;
    match serde_json::from_str::<UsMasterCatalog>(&text) {
        Ok(c) => Some(c),
        Err(err) => {
            // 조용히 삼키지 않는다 — 기준값이 사라지면 floor 가 무력해진다.
            tracing::warn!("us master 카탈로그 파싱 실패(기준값 없이 진행): {err}");
            None
        }
    }
}

/// 파싱 결과를 카탈로그로 접는다. 필터 두 층을 여기서 적용하되 **거른 줄도 남긴다**.
///
/// - L1 `symbol_charset`: [`crate::us_candle_store::normalize_symbol`] 이 거부
///   (`A-Z0-9.-` 만 허용). 파일명이 되는 값이라 경로 조작 방어선이기도 하다.
/// - L2 `security_type`: [`ELIGIBLE_SECURITY_TYPES`] 밖.
/// - L3 `duplicate_symbol`: 앞선 소스가 이미 가져간 심볼([`SOURCES`] 순서가 우선순위).
pub fn build_catalog(
    synced_at: String,
    parsed: Vec<(UsMasterSourceMeta, Vec<UsMasterRecord>)>,
) -> UsMasterCatalog {
    let mut counts = UsMasterCounts::default();
    let mut symbols = Vec::new();
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    let mut sources = Vec::with_capacity(parsed.len());

    for (meta, records) in parsed {
        for record in records {
            counts.total += 1;
            *counts
                .by_exchange
                .entry(record.exchange.clone())
                .or_insert(0) += 1;
            *counts
                .by_security_type
                .entry(record.security_type.clone())
                .or_insert(0) += 1;

            let normalized = crate::us_candle_store::normalize_symbol(&record.raw_symbol);
            let exchcd =
                crate::ls_overseas_chart::normalize_exchcd(Some(&record.exchange)).to_string();

            let exclude_reason = if normalized.is_none() {
                Some("symbol_charset")
            } else if !ELIGIBLE_SECURITY_TYPES.contains(&record.security_type.as_str()) {
                Some("security_type")
            } else if normalized
                .as_ref()
                .is_some_and(|s| claimed.contains(s.as_str()))
            {
                Some("duplicate_symbol")
            } else {
                None
            };

            match exclude_reason {
                None => {
                    if let Some(sym) = normalized.as_ref() {
                        claimed.insert(sym.clone());
                    }
                    counts.eligible += 1;
                    *counts.eligible_by_exchcd.entry(exchcd.clone()).or_insert(0) += 1;
                }
                Some(reason) => {
                    counts.excluded += 1;
                    *counts
                        .by_exclude_reason
                        .entry(reason.to_string())
                        .or_insert(0) += 1;
                }
            }

            symbols.push(UsMasterCatalogEntry {
                symbol: normalized,
                record,
                exchcd,
                eligible: exclude_reason.is_none(),
                exclude_reason: exclude_reason.map(str::to_string),
            });
        }
        sources.push(meta);
    }

    UsMasterCatalog {
        synced_at,
        sources,
        counts,
        symbols,
    }
}

/// 갱신을 받아들일지 판정한다. 통과하지 못하면 **기존 파일을 그대로 둔다**.
///
/// 총합이 아니라 거래소별로 보는 이유: NYS 는 전체의 22.5% 라 통째로 비어도
/// 총합 기준 70% 문턱을 통과해 버린다.
pub fn check_sanity(prev: Option<&UsMasterCatalog>, next: &UsMasterCatalog) -> Result<()> {
    for src in &next.sources {
        if src.records == 0 {
            bail!(
                "{} 마스터가 0건 — 기존 명단을 덮어쓰지 않는다 ({})",
                src.exchange,
                src.url
            );
        }
    }
    if next.counts.eligible == 0 {
        bail!("대상 종목이 0건 — 기존 명단을 덮어쓰지 않는다");
    }
    let Some(prev) = prev else {
        return Ok(()); // 최초 수집: 기준값이 없다.
    };
    let ratio = crate::master::sanity_min_ratio();
    if ratio <= 0.0 {
        return Ok(()); // 운영 탈출구(KIS_MASTER_SANITY_MIN_RATIO=0).
    }
    for src in &next.sources {
        let Some(before) = prev
            .sources
            .iter()
            .find(|s| s.exchange == src.exchange)
            .map(|s| s.records)
        else {
            continue; // 새 거래소: 비교 대상이 없다.
        };
        if before == 0 {
            continue;
        }
        let floor = (before as f64 * ratio).round() as usize;
        if src.records < floor {
            bail!(
                "{} 마스터가 {}건으로 직전 {}건 대비 {:.0}% 미만이다 — 기존 명단을 유지한다",
                src.exchange,
                src.records,
                before,
                ratio * 100.0
            );
        }
    }
    Ok(())
}

/// 카탈로그를 원자적으로 쓴다(쓰다 죽어도 잘린 JSON 이 남지 않는다).
pub fn write_catalog(data_root: &str, catalog: &UsMasterCatalog) -> Result<()> {
    let text = serde_json::to_string_pretty(catalog)?;
    crate::backfill_util::write_atomic(&catalog_path(data_root), &text)
        .context("write us-master-latest.json")
}

// ---------------------------------------------------------------------------
// us-symbols.json 승격
// ---------------------------------------------------------------------------

/// `exchcd` 가 기존 판정과 어긋난 종목. **조용히 덮어쓰지 않는다** — 무엇이 무엇으로
/// 바뀌었고 종전 값이 어디서 왔는지 남긴다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchcdConflict {
    pub symbol: String,
    pub was: String,
    pub now: String,
    /// 종전 값의 출처(`source` 배열을 그대로 옮긴다: watchlist/feed/…).
    pub was_from: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromotionReport {
    pub manifest_total: usize,
    pub added: usize,
    pub updated: usize,
    /// 매니페스트에 있지만 이번 마스터에 없던 종목 — **삭제하지 않는다**(상폐/티커변경
    /// 후보. 생존편향 방지를 위해 스토어 CSV 도 지우지 않는다).
    pub missing_from_master: usize,
    /// 여전히 `active=true` 인 종목 수(= 이번 승격이 실행 대상을 바꾸지 않았다는 증거).
    pub active_after: usize,
    pub exchcd_conflicts: Vec<ExchcdConflict>,
}

/// 카탈로그의 `eligible` 종목을 `us-symbols.json` 에 append-only 로 승격한다.
///
/// # 규약
/// - `active` 는 **읽지도 쓰지도 않는다**(모듈 문서 "승격 규약" 참조). 새 엔트리는
///   `active=false` 로 들어간다.
/// - `source` 에 `"master"` 를 중복 없이 추가한다(기존 `watchlist`/`feed` 유지).
/// - `exchcd` 충돌은 **마스터가 이긴다**. 근거: 실측 `WMT` 가 `.env`/compose 의
///   `NYS:WMT` 때문에 `81` 로 조회돼 **0봉·0틱**이었고, 마스터는 `NAS(22)` 라고 답한다.
///   경로가 `candle-store/us/{period}/{SYMBOL}.csv` 라 거래소를 담지 않으므로
///   축을 바꿔도 스토어가 고아가 되지 않는다.
/// - 마스터에 없는 기존 엔트리는 **손대지 않는다**.
///
/// # 실패 시
/// 기존 파일이 파싱되지 않으면 `Err` 로 중단한다 — 읽지 못한 파일을 덮어쓰면
/// 워치리스트·피드 이력이 통째로 사라진다.
pub fn promote_to_universe(data_root: &str, catalog: &UsMasterCatalog) -> Result<PromotionReport> {
    let path = crate::us_candle_store::manifest_path(data_root);
    let mut index = load_manifest_rows(&path)?;

    let mut report = PromotionReport::default();
    let seen_now: BTreeSet<&str> = catalog
        .symbols
        .iter()
        .filter(|e| e.eligible)
        .filter_map(|e| e.symbol.as_deref())
        .collect();

    for entry in catalog.symbols.iter().filter(|e| e.eligible) {
        let Some(symbol) = entry.symbol.clone() else {
            continue; // eligible 이면 항상 Some 이지만 unwrap 하지 않는다.
        };
        let is_new = !index.contains_key(&symbol);
        let row = index.entry(symbol.clone()).or_insert_with(|| {
            let mut fresh = Map::new();
            fresh.insert("symbol".into(), json!(symbol));
            // 마스터로만 발견된 종목은 실행 대상이 아니다 — 모듈 문서 "승격 규약".
            fresh.insert("active".into(), json!(false));
            fresh.insert("source".into(), json!([]));
            fresh.insert("first_seen_in_master".into(), json!(catalog.synced_at));
            fresh
        });
        if is_new {
            report.added += 1;
        } else {
            report.updated += 1;
        }

        // exchcd — 마스터 우선, 충돌은 기록한다.
        let was = row
            .get("exchcd")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if !was.is_empty() && was != entry.exchcd {
            let was_from = row
                .get("source")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            tracing::warn!(
                "us master: {symbol} exchcd {was} -> {} (마스터 우선, 종전 출처 {was_from:?})",
                entry.exchcd
            );
            row.insert(
                "exchcd_conflict".into(),
                json!({
                    "was": was,
                    "was_from": was_from,
                    "at": catalog.synced_at,
                }),
            );
            report.exchcd_conflicts.push(ExchcdConflict {
                symbol: symbol.clone(),
                was,
                now: entry.exchcd.clone(),
                was_from,
            });
        }
        row.insert("exchcd".into(), json!(entry.exchcd));
        row.insert("exchcd_source".into(), json!("master"));
        row.insert("exchange".into(), json!(entry.record.exchange));

        // 확장 필드 — 지워져도 다음 수집이 다시 입힌다(멱등).
        row.insert("name_en".into(), json!(entry.record.name_en));
        row.insert("name_ko".into(), json!(entry.record.name_ko));
        row.insert("security_type".into(), json!(entry.record.security_type));
        row.insert("classification".into(), json!(entry.record.classification));
        row.insert("master_exchange".into(), json!(entry.record.exchange));
        row.insert("master_exchange_id".into(), json!(entry.record.exchange_id));
        row.insert("last_seen_in_master".into(), json!(catalog.synced_at));
        // "언제부터 매니페스트에 있었나"가 아니라 **"마스터에서 처음 본 때"**다.
        // 워치리스트/피드로 먼저 들어와 있던 종목도 이 값은 첫 마스터 수집 시각이
        // 된다 — 상장일이 아니고, 그렇게 읽히지 않도록 이름에 `_in_master` 를 붙였다.
        row.entry("first_seen_in_master".to_string())
            .or_insert_with(|| json!(catalog.synced_at));

        // source append-only.
        let sources = row
            .entry("source".to_string())
            .or_insert_with(|| json!([]))
            .as_array_mut();
        if let Some(arr) = sources {
            if !arr.iter().any(|v| v.as_str() == Some("master")) {
                arr.push(json!("master"));
            }
        } else {
            row.insert("source".into(), json!(["master"]));
        }
    }

    report.missing_from_master = index
        .keys()
        .filter(|k| !seen_now.contains(k.as_str()))
        .count();
    report.active_after = index
        .values()
        .filter(|r| r.get("active").and_then(Value::as_bool).unwrap_or(false))
        .count();
    report.manifest_total = index.len();

    let rows: Vec<Value> = index.into_values().map(Value::Object).collect();
    let text = serde_json::to_string_pretty(&rows)?;
    crate::backfill_util::write_atomic(&path, &text).context("write us-symbols.json")?;
    Ok(report)
}

/// 기존 매니페스트를 심볼 색인으로 읽는다. **파싱 실패는 에러다** — 못 읽은 파일을
/// 덮어쓰면 기존 명단이 사라진다(요구: 실패 시 기존 유지).
///
/// `Vec<UsSymbol>` 이 아니라 `Vec<Value>` 로 읽는 이유: `UsSymbol` 로 왕복시키면
/// 이 모듈이 붙인 확장 필드가 그 자리에서 전부 날아간다.
fn load_manifest_rows(path: &Path) -> Result<BTreeMap<String, Map<String, Value>>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(err) => return Err(err).with_context(|| format!("read {}", path.display())),
    };
    if text.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows: Vec<Value> = serde_json::from_str(&text)
        .with_context(|| format!("{} 파싱 실패 — 덮어쓰지 않는다", path.display()))?;
    let mut index = BTreeMap::new();
    for row in rows {
        let Value::Object(obj) = row else {
            bail!(
                "{} 에 객체가 아닌 행이 있다 — 덮어쓰지 않는다",
                path.display()
            );
        };
        let Some(symbol) = obj
            .get("symbol")
            .and_then(Value::as_str)
            .map(str::to_string)
        else {
            bail!(
                "{} 에 symbol 없는 행이 있다 — 덮어쓰지 않는다",
                path.display()
            );
        };
        if index.insert(symbol.clone(), obj).is_some() {
            tracing::warn!("us-symbols.json 에 중복 심볼 {symbol} — 마지막 행을 남긴다");
        }
    }
    Ok(index)
}

// ---------------------------------------------------------------------------
// 다운로드
// ---------------------------------------------------------------------------

enum FetchOutcome {
    NotModified,
    Fetched {
        bytes: Vec<u8>,
        last_modified: Option<String>,
    },
}

/// 정적 파일 3개(합 371KB)라 넉넉하고 유한한 값이면 충분하다. 한 연결이 매달려도
/// 수집 태스크가 영원히 붙잡히지 않게 하는 것이 목적이다.
const HTTP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

async fn fetch_zip(
    client: &reqwest::Client,
    url: &str,
    if_modified_since: Option<&str>,
) -> Result<FetchOutcome> {
    let mut req = client.get(url);
    if let Some(v) = if_modified_since {
        req = req.header(reqwest::header::IF_MODIFIED_SINCE, v);
    }
    let resp = req.send().await.with_context(|| format!("GET {url}"))?;
    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(FetchOutcome::NotModified);
    }
    let resp = resp.error_for_status()?;
    let last_modified = resp
        .headers()
        .get(reqwest::header::LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = resp.bytes().await?.to_vec();
    Ok(FetchOutcome::Fetched {
        bytes,
        last_modified,
    })
}

/// 한 소스: 조건부 GET → (변경 없음이면 그대로) → unzip → 파싱.
async fn fetch_source(
    client: &reqwest::Client,
    spec: MasterSourceSpec,
    if_modified_since: Option<String>,
) -> Result<Option<(UsMasterSourceMeta, Vec<u8>, Vec<UsMasterRecord>)>> {
    let url = spec.url();
    let outcome = fetch_zip(client, &url, if_modified_since.as_deref()).await?;
    let (zip, last_modified) = match outcome {
        FetchOutcome::NotModified => return Ok(None),
        FetchOutcome::Fetched {
            bytes,
            last_modified,
        } => (bytes, last_modified),
    };
    let raw = unzip_first_entry(&zip).with_context(|| format!("unzip {url}"))?;
    let parsed = parse_cod(&raw, spec);
    if parsed.skipped_field_count > 0 || parsed.exchange_mismatch > 0 {
        tracing::warn!(
            "us master {}: 필드수 불일치 {}줄, 거래소 불일치 {}줄 (포맷 변경 의심)",
            spec.exchange,
            parsed.skipped_field_count,
            parsed.exchange_mismatch
        );
    }
    let meta = UsMasterSourceMeta {
        exchange: spec.exchange.to_string(),
        url,
        last_modified,
        zip_bytes: zip.len(),
        raw_bytes: raw.len(),
        records: parsed.records.len(),
        skipped_field_count: parsed.skipped_field_count,
        skipped_empty_symbol: parsed.skipped_empty_symbol,
        exchange_mismatch: parsed.exchange_mismatch,
        archived_zip: None,
    };
    Ok(Some((meta, zip, parsed.records)))
}

/// 원본 zip 보관 — `{data_root}/catalog/kis-us/{KST YYYYMMDD}/{파일명}`.
///
/// 상폐 판정 로직이 *"어제 명단에 있었는데 오늘 없다"* 라서, 원본이 없으면 그 판정을
/// 재검증할 수 없다. 371KB/일 × 365 ≈ 135MB — 싸다. **실패는 경고로만 다룬다**
/// (보관 실패로 명단 갱신을 막을 이유가 없다).
fn archive_zip(data_root: &str, spec: &MasterSourceSpec, zip: &[u8]) -> Option<String> {
    let kst = crate::util::kst_offset();
    let day = Utc::now().with_timezone(&kst).format("%Y%m%d").to_string();
    let dir = Path::new(data_root).join("catalog/kis-us").join(day);
    if let Err(err) = std::fs::create_dir_all(&dir) {
        tracing::warn!("us master 원본 보관 디렉터리 생성 실패: {err}");
        return None;
    }
    let path = dir.join(spec.file);
    match std::fs::write(&path, zip) {
        Ok(()) => Some(path.display().to_string()),
        Err(err) => {
            tracing::warn!("us master 원본 보관 실패({}): {err}", path.display());
            None
        }
    }
}

/// 3거래소 마스터를 받아 카탈로그를 갱신하고 `us-symbols.json` 으로 승격한다.
///
/// `force=true` 면 조건부 GET 을 건너뛰고 무조건 다시 받는다.
///
/// **부분 성공을 만들지 않는다** — 3파일 중 하나라도 실패하면 `Err` 이고 아무것도
/// 쓰지 않는다. 2개만 반영하면 나머지 거래소가 통째로 명단에서 빠진다.
///
/// 전부 `304 Not Modified` 면 다운로드·파싱을 건너뛰고 **캐시된 카탈로그로 승격만**
/// 다시 돌린다(로컬 연산이고 멱등이라, 지워진 확장 필드를 되살린다).
pub async fn collect_and_promote(data_root: &str, force: bool) -> Result<Value> {
    let prev = load_catalog(data_root);
    let since = |exchange: &str| -> Option<String> {
        if force {
            return None;
        }
        prev.as_ref()?
            .sources
            .iter()
            .find(|s| s.exchange == exchange)?
            .last_modified
            .clone()
    };

    let client = reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .build()
        .context("build http client")?;

    // 3파일 동시 요청. 하나라도 Err 면 전체 Err — 부분 반영 금지.
    let (nas, nys, ams) = tokio::try_join!(
        fetch_source(&client, SOURCES[0], since(SOURCES[0].exchange)),
        fetch_source(&client, SOURCES[1], since(SOURCES[1].exchange)),
        fetch_source(&client, SOURCES[2], since(SOURCES[2].exchange)),
    )?;
    let fetched = [nas, nys, ams];

    if fetched.iter().all(Option::is_none) {
        let Some(cached) = prev else {
            bail!("전부 304 인데 캐시된 카탈로그가 없다 — force=true 로 다시 받아라");
        };
        let report = promote_to_universe(data_root, &cached)?;
        return Ok(json!({
            "status": "not_modified",
            "synced_at": cached.synced_at,
            "counts": cached.counts,
            "promotion": report,
        }));
    }

    // 일부만 304 면 그 소스는 조건부 헤더 없이 한 번 더 받는다(정적 파일이라 값싸다).
    let mut parsed: Vec<(UsMasterSourceMeta, Vec<UsMasterRecord>)> = Vec::with_capacity(3);
    for (spec, got) in SOURCES.iter().zip(fetched) {
        let (mut meta, zip, records) = match got {
            Some(v) => v,
            None => fetch_source(&client, *spec, None)
                .await?
                .with_context(|| format!("{} 재요청이 또 304 를 답했다", spec.exchange))?,
        };
        meta.archived_zip = archive_zip(data_root, spec, &zip);
        parsed.push((meta, records));
    }

    let catalog = build_catalog(Utc::now().to_rfc3339(), parsed);
    check_sanity(prev.as_ref(), &catalog)?;
    write_catalog(data_root, &catalog)?;
    let report = promote_to_universe(data_root, &catalog)?;

    tracing::info!(
        "us master 수집: 총 {}건 / 대상 {}건 / 제외 {}건, 매니페스트 {}종(추가 {}, 활성 {})",
        catalog.counts.total,
        catalog.counts.eligible,
        catalog.counts.excluded,
        report.manifest_total,
        report.added,
        report.active_after
    );

    Ok(json!({
        "status": "success",
        "synced_at": catalog.synced_at,
        "catalog_path": catalog_path(data_root).display().to_string(),
        "manifest_path": crate::us_candle_store::manifest_path(data_root).display().to_string(),
        "sources": catalog.sources,
        "counts": catalog.counts,
        "promotion": report,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── 픽스처 ────────────────────────────────────────────────────────────
    // 실측 레코드를 줄여 옮긴 것(24필드 탭 구분, cp949 한글, LF).
    // 한글은 cp949 바이트로 직접 박는다 — 소스 파일 인코딩에 의존하지 않으려는 것.

    const NAS_KO: &[u8] = b"\xb3\xaa\xbd\xba\xb4\xda"; // 나스닥
    const NYS_KO: &[u8] = b"\xb4\xba\xbf\xe5"; // 뉴욕
    const APPLE_KO: &[u8] = b"\xbe\xd6\xc7\xc3"; // 애플
    const AGILENT_KO: &[u8] =
        b"\xbe\xd6\xc1\xfa\xb7\xb1\xc6\xae\x20\xc5\xd7\xc5\xa9\xb3\xee\xb7\xce\xc1\xf6\xbd\xba"; // 애질런트 테크놀로지스

    /// 거래소 한글명(`[3]`). 픽스처가 [`SOURCES`] 와 같은 어휘를 쓰게 묶어 둔다.
    fn exchange_name_ko(exchange: &str) -> &'static [u8] {
        match exchange {
            "NAS" => NAS_KO,
            "NYS" => NYS_KO,
            _ => b"\xbe\xc6\xb8\xdf\xbd\xba", // 아멕스
        }
    }

    /// 24필드 한 줄 조립. 거래소 3필드(`[1][2][3]`)는 항상 같이 움직이므로
    /// [`MasterSourceSpec`] 하나로 받는다. `korea_name` 만 원시 바이트(cp949)다.
    fn line(
        spec: MasterSourceSpec,
        symbol: &str,
        korea_name: &[u8],
        english_name: &str,
        security_type: &str,
        classification: &str,
    ) -> Vec<u8> {
        let exchange_code = spec.exchange;
        let mut v: Vec<u8> = Vec::new();
        let mut push = |b: &[u8]| {
            if !v.is_empty() {
                v.push(b'\t');
            }
            v.extend_from_slice(b);
        };
        push(b"US"); // 0
        push(spec.exchange_id.as_bytes()); // 1
        push(exchange_code.as_bytes()); // 2
        push(exchange_name_ko(exchange_code)); // 3
        push(symbol.as_bytes()); // 4
        push(format!("{exchange_code}{symbol}").as_bytes()); // 5 realtime symbol
        push(korea_name); // 6
        push(english_name.as_bytes()); // 7
        push(security_type.as_bytes()); // 8
        push(b"USD"); // 9
        push(b"4"); // 10 float position
        push(b""); // 11 data type — 실측 전건 빈 문자열
        push(b"141.3400"); // 12 base price
        push(b"1"); // 13
        push(b"1"); // 14
        push(b"930"); // 15
        push(b"1600"); // 16
        push(b"N"); // 17
        push(b""); // 18 DR 국가코드 — 대부분 빈 문자열
        push(b"530"); // 19 업종분류코드
        push(b"0"); // 20
        push(b"0"); // 21 tick size type
        push(classification.as_bytes()); // 22
        push(b"   "); // 23 — 실측 전건 공백 3자
        v
    }

    fn nas_fixture() -> Vec<u8> {
        let nas = spec("NAS");
        let mut v = Vec::new();
        // 첫 줄이 헤더로 먹히지 않는지 확인하는 회귀 픽스처(파이썬 파서의 버그).
        v.extend(line(nas, "AAAP", b"", "PACER BARINGS CLO ETF", "3", "001"));
        v.push(b'\n');
        v.extend(line(nas, "AAPL", APPLE_KO, "APPLE INC", "2", "   "));
        v.push(b'\n');
        // `/` 우선주 — normalize_symbol 이 거른다(security_type 은 2 로 표기돼 있다).
        v.extend(line(nas, "BRK/A", b"", "BERKSHIRE HATHAWAY A", "2", "   "));
        v.push(b'\n');
        // 지수(1) — 실측 0건이지만 계약 방어용 필터가 잡아야 한다.
        v.extend(line(nas, "IXIC", b"", "NASDAQ COMPOSITE", "1", "   "));
        v.push(b'\n');
        // 필드 수가 모자란 줄 — 버려야 한다.
        v.extend_from_slice(b"US\t22\tNAS\tbroken\n");
        // CRLF 방어 확인용.
        v.extend(line(nas, "WMT", b"", "WALMART INC", "2", "   "));
        v.extend_from_slice(b"\r\n");
        v
    }

    fn nys_fixture() -> Vec<u8> {
        let mut v = Vec::new();
        v.extend(line(
            spec("NYS"),
            "A",
            AGILENT_KO,
            "AGILENT TECHNOLOGIES INC",
            "2",
            "   ",
        ));
        v.push(b'\n'); // 파일 끝 개행 → 마지막 빈 줄
        v
    }

    /// [`SOURCES`] 에서 거래소 명세를 집어 온다 — 테스트가 기대값을 따로 지어내지
    /// 않고 운영 상수를 그대로 쓰게 한다.
    fn spec(exchange: &str) -> MasterSourceSpec {
        *SOURCES
            .iter()
            .find(|s| s.exchange == exchange)
            .expect("known exchange")
    }

    fn catalog_from_fixtures() -> UsMasterCatalog {
        let nas = parse_cod(&nas_fixture(), spec("NAS"));
        let nys = parse_cod(&nys_fixture(), spec("NYS"));
        let meta = |exchange: &str, records: usize| UsMasterSourceMeta {
            exchange: exchange.to_string(),
            url: format!("{MASTER_BASE_URL}{}", exchange.to_lowercase()),
            records,
            ..Default::default()
        };
        build_catalog(
            "2026-08-09T00:00:00+00:00".to_string(),
            vec![
                (meta("NAS", nas.records.len()), nas.records),
                (meta("NYS", nys.records.len()), nys.records),
            ],
        )
    }

    // ── 파싱 ──────────────────────────────────────────────────────────────

    #[test]
    fn parses_tab_separated_records_without_losing_first_line() {
        let out = parse_cod(&nas_fixture(), spec("NAS"));
        // AAAP(첫 줄) 포함 5건, broken 1줄 탈락.
        let symbols: Vec<&str> = out.records.iter().map(|r| r.raw_symbol.as_str()).collect();
        assert_eq!(symbols, vec!["AAAP", "AAPL", "BRK/A", "IXIC", "WMT"]);
        assert_eq!(out.skipped_field_count, 1);
        assert_eq!(out.skipped_empty_symbol, 0);
        assert_eq!(out.exchange_mismatch, 0);
    }

    #[test]
    fn decodes_cp949_names_and_keeps_empty_fields_aligned() {
        let out = parse_cod(&nas_fixture(), spec("NAS"));
        let aapl = out
            .records
            .iter()
            .find(|r| r.raw_symbol == "AAPL")
            .expect("AAPL");
        assert_eq!(aapl.name_ko, "애플");
        assert_eq!(aapl.name_en, "APPLE INC");
        assert_eq!(aapl.exchange_name, "나스닥");
        // `[11] data type` 이 빈 필드인데도 뒤쪽 인덱스가 밀리지 않아야 한다.
        assert_eq!(aapl.currency, "USD");
        assert_eq!(aapl.industry_code, "530");
        // `[22]` 공백 3자는 트림되어 빈 문자열이 된다(ETF 는 001 이 들어온다).
        assert_eq!(aapl.classification, "");
        let etf = out
            .records
            .iter()
            .find(|r| r.raw_symbol == "AAAP")
            .expect("AAAP");
        assert_eq!(etf.classification, "001");
        assert_eq!(etf.security_type, "3");
    }

    #[test]
    fn parses_cp949_korean_across_files() {
        let out = parse_cod(&nys_fixture(), spec("NYS"));
        assert_eq!(out.records.len(), 1);
        assert_eq!(out.records[0].raw_symbol, "A");
        assert_eq!(out.records[0].name_ko, "애질런트 테크놀로지스");
        assert_eq!(out.records[0].exchange_name, "뉴욕");
    }

    #[test]
    fn counts_exchange_mismatch_without_dropping_rows() {
        let out = parse_cod(&nys_fixture(), spec("NAS"));
        assert_eq!(out.records.len(), 1);
        assert_eq!(out.exchange_mismatch, 1);
    }

    #[test]
    fn empty_input_yields_no_records() {
        assert_eq!(parse_cod(b"", spec("NAS")).records.len(), 0);
        assert_eq!(parse_cod(b"\n\n", spec("NAS")).records.len(), 0);
    }

    // ── 카탈로그 / 필터 ───────────────────────────────────────────────────

    #[test]
    fn classifies_security_types_and_keeps_excluded_rows() {
        let catalog = catalog_from_fixtures();
        assert_eq!(catalog.counts.total, 6);
        // AAAP(ETF) AAPL WMT A = 4 대상, BRK/A(문자셋) IXIC(지수) = 2 제외.
        assert_eq!(catalog.counts.eligible, 4);
        assert_eq!(catalog.counts.excluded, 2);
        assert_eq!(catalog.symbols.len(), 6, "거른 종목도 명단에 남는다");
        assert_eq!(
            catalog.counts.by_exclude_reason.get("symbol_charset"),
            Some(&1)
        );
        assert_eq!(
            catalog.counts.by_exclude_reason.get("security_type"),
            Some(&1)
        );
        let brk = catalog
            .symbols
            .iter()
            .find(|e| e.record.raw_symbol == "BRK/A")
            .expect("BRK/A");
        assert!(!brk.eligible);
        assert_eq!(brk.exclude_reason.as_deref(), Some("symbol_charset"));
        assert_eq!(brk.symbol, None);
        assert_eq!(catalog.counts.by_security_type.get("2"), Some(&4));
        assert_eq!(catalog.counts.by_security_type.get("3"), Some(&1));
        assert_eq!(catalog.counts.by_security_type.get("1"), Some(&1));
    }

    #[test]
    fn maps_exchange_to_ls_exchcd() {
        let catalog = catalog_from_fixtures();
        let by = |sym: &str| {
            catalog
                .symbols
                .iter()
                .find(|e| e.record.raw_symbol == sym)
                .map(|e| e.exchcd.clone())
                .expect("entry")
        };
        assert_eq!(by("AAPL"), "82", "NAS → 82");
        assert_eq!(by("A"), "81", "NYS → 81");
        assert_eq!(catalog.counts.eligible_by_exchcd.get("82"), Some(&3));
        assert_eq!(catalog.counts.eligible_by_exchcd.get("81"), Some(&1));
    }

    #[test]
    fn first_source_wins_on_duplicate_symbol() {
        let dup = |exchange: &'static str, id: &'static str| UsMasterRecord {
            raw_symbol: "DUP".into(),
            exchange: exchange.into(),
            exchange_id: id.into(),
            exchange_name: String::new(),
            name_ko: String::new(),
            name_en: String::new(),
            security_type: "2".into(),
            currency: "USD".into(),
            industry_code: String::new(),
            tick_size_type: "0".into(),
            classification: String::new(),
        };
        let meta = |exchange: &str| UsMasterSourceMeta {
            exchange: exchange.to_string(),
            records: 1,
            ..Default::default()
        };
        let catalog = build_catalog(
            "2026-08-09T00:00:00+00:00".into(),
            vec![
                (meta("NAS"), vec![dup("NAS", "22")]),
                (meta("NYS"), vec![dup("NYS", "21")]),
            ],
        );
        assert_eq!(catalog.counts.eligible, 1);
        assert_eq!(
            catalog.counts.by_exclude_reason.get("duplicate_symbol"),
            Some(&1)
        );
        let kept = catalog.symbols.iter().find(|e| e.eligible).expect("kept");
        assert_eq!(kept.record.exchange, "NAS", "SOURCES 순서가 우선순위다");
    }

    // ── sanity floor ──────────────────────────────────────────────────────

    fn catalog_with(sources: Vec<(&str, usize)>, eligible: usize) -> UsMasterCatalog {
        UsMasterCatalog {
            synced_at: "2026-08-09T00:00:00+00:00".into(),
            sources: sources
                .into_iter()
                .map(|(exchange, records)| UsMasterSourceMeta {
                    exchange: exchange.to_string(),
                    records,
                    ..Default::default()
                })
                .collect(),
            counts: UsMasterCounts {
                eligible,
                ..Default::default()
            },
            symbols: vec![],
        }
    }

    #[test]
    fn sanity_rejects_empty_source() {
        let next = catalog_with(vec![("NAS", 5234), ("NYS", 0)], 5234);
        assert!(check_sanity(None, &next).is_err());
    }

    #[test]
    fn sanity_rejects_per_exchange_collapse_even_when_total_holds() {
        // NYS 가 통째로 사라져도 총합은 78% 라 총합 기준 문턱은 통과한다.
        let prev = catalog_with(vec![("NAS", 5234), ("NYS", 2857), ("AMS", 4602)], 12228);
        let next = catalog_with(vec![("NAS", 5234), ("NYS", 1), ("AMS", 4602)], 9836);
        let err = check_sanity(Some(&prev), &next).expect_err("거래소별 floor 가 잡아야 한다");
        assert!(err.to_string().contains("NYS"), "{err}");
    }

    #[test]
    fn sanity_accepts_normal_drift_and_bootstrap() {
        let prev = catalog_with(vec![("NAS", 5234), ("NYS", 2857), ("AMS", 4602)], 12228);
        let next = catalog_with(vec![("NAS", 5210), ("NYS", 2860), ("AMS", 4590)], 12200);
        assert!(check_sanity(Some(&prev), &next).is_ok());
        assert!(
            check_sanity(None, &next).is_ok(),
            "최초 수집은 기준값이 없다"
        );
    }

    // ── 승격 병합 규약 ────────────────────────────────────────────────────

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "us_master_test_{tag}_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn test_manifest_path(root: &Path) -> PathBuf {
        let path = crate::us_candle_store::manifest_path(&root.display().to_string());
        std::fs::create_dir_all(path.parent().expect("manifest parent")).expect("manifest parent");
        path
    }

    fn read_manifest(root: &Path) -> Vec<Map<String, Value>> {
        let text = std::fs::read_to_string(test_manifest_path(root)).expect("manifest");
        serde_json::from_str::<Vec<Value>>(&text)
            .expect("json")
            .into_iter()
            .map(|v| match v {
                Value::Object(o) => o,
                other => panic!("객체가 아님: {other}"),
            })
            .collect()
    }

    #[test]
    fn promotion_is_append_only_and_never_activates_master_only_symbols() {
        let root = temp_root("append_only");
        let root_str = root.display().to_string();
        // 기존 매니페스트: 워치리스트/피드에서 온 활성 2종 + 마스터에 없는 1종.
        std::fs::write(
            test_manifest_path(&root),
            serde_json::to_string_pretty(&json!([
                {"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":true,
                 "source":["watchlist","feed"],"custom_field":"보존되어야 한다"},
                {"symbol":"WMT","exchcd":"81","exchange":"NYS","active":true,"source":["feed"]},
                {"symbol":"DELISTED","exchcd":"82","exchange":"NAS","active":false,"source":["watchlist"]}
            ]))
            .unwrap(),
        )
        .unwrap();

        let catalog = catalog_from_fixtures();
        let report = promote_to_universe(&root_str, &catalog).expect("promote");

        let rows = read_manifest(&root);
        let by = |sym: &str| {
            rows.iter()
                .find(|r| r["symbol"] == json!(sym))
                .unwrap_or_else(|| panic!("{sym} 없음"))
                .clone()
        };

        // 기존 활성 상태는 손대지 않는다.
        assert_eq!(by("AAPL")["active"], json!(true));
        assert_eq!(by("WMT")["active"], json!(true));
        // 마스터로만 발견된 종목은 실행 대상이 아니다 → active=false.
        assert_eq!(by("AAAP")["active"], json!(false));
        assert_eq!(by("A")["active"], json!(false));
        assert_eq!(report.active_after, 2, "실행 대상 수가 바뀌지 않았다");

        // source append-only, 중복 없음.
        assert_eq!(by("AAPL")["source"], json!(["watchlist", "feed", "master"]));
        assert_eq!(by("AAAP")["source"], json!(["master"]));

        // 마스터에 없는 기존 종목은 삭제하지 않고, 손대지도 않는다.
        assert_eq!(by("DELISTED")["active"], json!(false));
        assert!(
            by("DELISTED").get("last_seen_in_master").is_none(),
            "이번 마스터에 없었으니 목격 시각이 갱신되면 안 된다"
        );
        assert_eq!(report.missing_from_master, 1);
        // 마스터 최초 목격 시각은 붙되, 상장일이나 매니페스트 편입일이 아니다.
        assert_eq!(by("AAPL")["first_seen_in_master"], json!(catalog.synced_at));

        // us_candle_store 가 모르는 필드도 왕복에서 살아남는다.
        assert_eq!(by("AAPL")["custom_field"], json!("보존되어야 한다"));

        // 확장 필드가 붙는다.
        assert_eq!(by("AAPL")["name_en"], json!("APPLE INC"));
        assert_eq!(by("AAPL")["name_ko"], json!("애플"));
        assert_eq!(by("AAAP")["security_type"], json!("3"));
        assert_eq!(by("AAAP")["classification"], json!("001"));
        assert_eq!(by("A")["master_exchange"], json!("NYS"));

        // 거른 종목은 승격되지 않는다(명단은 카탈로그가 들고 있다).
        assert!(rows.iter().all(|r| r["symbol"] != json!("IXIC")));
        assert!(rows.iter().all(|r| r["symbol"] != json!("BRK/A")));

        assert_eq!(report.added, 2, "AAAP, A");
        assert_eq!(report.updated, 2, "AAPL, WMT");
        assert_eq!(report.manifest_total, 5);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn master_wins_exchcd_conflict_and_records_provenance() {
        let root = temp_root("exchcd_conflict");
        let root_str = root.display().to_string();
        std::fs::write(
            test_manifest_path(&root),
            serde_json::to_string_pretty(&json!([
                {"symbol":"WMT","exchcd":"81","exchange":"NYS","active":true,"source":["feed"]}
            ]))
            .unwrap(),
        )
        .unwrap();

        let catalog = catalog_from_fixtures();
        let report = promote_to_universe(&root_str, &catalog).expect("promote");

        assert_eq!(report.exchcd_conflicts.len(), 1);
        let conflict = &report.exchcd_conflicts[0];
        assert_eq!(conflict.symbol, "WMT");
        assert_eq!(conflict.was, "81");
        assert_eq!(conflict.now, "82");
        assert_eq!(conflict.was_from, vec!["feed".to_string()]);

        let rows = read_manifest(&root);
        let wmt = rows.iter().find(|r| r["symbol"] == json!("WMT")).unwrap();
        assert_eq!(wmt["exchcd"], json!("82"), "마스터가 이긴다");
        assert_eq!(wmt["exchange"], json!("NAS"));
        assert_eq!(wmt["exchcd_source"], json!("master"));
        assert_eq!(wmt["exchcd_conflict"]["was"], json!("81"));
        assert_eq!(wmt["exchcd_conflict"]["was_from"], json!(["feed"]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn promotion_is_idempotent() {
        let root = temp_root("idempotent");
        let root_str = root.display().to_string();
        let catalog = catalog_from_fixtures();
        promote_to_universe(&root_str, &catalog).expect("first");
        let first = std::fs::read_to_string(test_manifest_path(&root)).unwrap();
        let report = promote_to_universe(&root_str, &catalog).expect("second");
        let second = std::fs::read_to_string(test_manifest_path(&root)).unwrap();
        assert_eq!(first, second, "두 번 돌려도 결과가 같아야 한다");
        assert_eq!(report.added, 0);
        assert_eq!(report.updated, 4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn promotion_refuses_to_clobber_unparseable_manifest() {
        let root = temp_root("clobber");
        let root_str = root.display().to_string();
        let broken = "{ 이건 배열이 아니다";
        std::fs::write(test_manifest_path(&root), broken).unwrap();
        let catalog = catalog_from_fixtures();
        assert!(promote_to_universe(&root_str, &catalog).is_err());
        assert_eq!(
            std::fs::read_to_string(test_manifest_path(&root)).unwrap(),
            broken,
            "기존 파일이 그대로 남아야 한다"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn promotion_bootstraps_when_manifest_missing() {
        let root = temp_root("bootstrap");
        let root_str = root.display().to_string();
        let catalog = catalog_from_fixtures();
        let report = promote_to_universe(&root_str, &catalog).expect("promote");
        assert_eq!(report.added, 4);
        assert_eq!(report.active_after, 0);
        assert!(test_manifest_path(&root).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn catalog_round_trips_through_json() {
        let root = temp_root("catalog_rt");
        let root_str = root.display().to_string();
        let catalog = catalog_from_fixtures();
        write_catalog(&root_str, &catalog).expect("write");
        let loaded = load_catalog(&root_str).expect("load");
        assert_eq!(loaded, catalog);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 실 네트워크 수집. 기본 `cargo test` 에서는 돌지 않는다(요구: 테스트는
    /// 네트워크 비의존). 수동 검증용:
    /// `cargo test --bin core-engine-rust us_master::tests::live -- --ignored --nocapture`
    ///
    /// `US_MASTER_LIVE_SEED_MANIFEST` 에 기존 `us-symbols.json` 경로를 주면 그것을
    /// **임시 디렉터리로 복사한 뒤** 승격한다 — 운영 명단을 건드리지 않고 "지금 이걸
    /// 돌리면 내 매니페스트가 어떻게 되는가"(추가 수, exchcd 충돌)를 미리 볼 수 있다.
    /// 쓰기는 언제나 임시 디렉터리 안에서만 일어난다.
    #[tokio::test]
    #[ignore = "실 네트워크 — KIS 정적 마스터 3파일을 실제로 받는다"]
    async fn live_collect_reports_distribution() {
        let root = temp_root("live");
        let root_str = root.display().to_string();
        if let Ok(seed) = std::env::var("US_MASTER_LIVE_SEED_MANIFEST") {
            let text = std::fs::read_to_string(&seed).expect("seed manifest");
            std::fs::write(test_manifest_path(&root), text).expect("copy seed");
            println!("seeded manifest from {seed}");
        }
        let out = collect_and_promote(&root_str, true).await.expect("collect");
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        assert_eq!(out["status"], json!("success"));
        assert!(out["counts"]["eligible"].as_u64().unwrap() > 10_000);
    }
}
