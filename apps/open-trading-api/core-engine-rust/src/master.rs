//! Domestic symbol master persistence.
//!
//! U29: runtime collection uses the two KIS public fixed-width ZIP masters.
//! Both sources must download, parse and pass row-count guards before promotion.
//! No broker credentials are needed. NXT's separate trading roster is untouched.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Symbol {
    pub code: String,
    pub name: String,
    pub market: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomesticMasterSymbol {
    pub code: String,
    pub name: String,
    pub market: String,
    pub etf_gubun: String,
    pub security_group: String,
    pub is_spac: bool,
}

/// Append-only-in-meaning membership ledger for point-in-time backtests. The
/// current `symbols.json` remains a replaceable serving snapshot; this file is
/// the durable history and therefore never infers membership before its first
/// observed master snapshot.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DomesticLifecycleLedger {
    pub schema_version: u32,
    pub updated_at: String,
    #[serde(default)]
    pub symbols: BTreeMap<String, DomesticLifecycleSymbol>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DomesticLifecycleSymbol {
    pub code: String,
    #[serde(default)]
    pub generations: Vec<DomesticLifecycleGeneration>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomesticLifecycleGeneration {
    pub generation: u32,
    pub name: String,
    pub market: String,
    pub etf_gubun: String,
    pub security_group: String,
    pub is_spac: bool,
    pub first_observed_at: String,
    pub last_observed_at: String,
    #[serde(default)]
    pub inactive_observed_at: Option<String>,
    #[serde(default)]
    pub relisted_after: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointInTimeMembershipEvidence {
    pub symbol: String,
    pub status: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<u32>,
    pub requested_start: String,
    pub requested_end: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_observed_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_observed_date: Option<String>,
    /// `liquidate_at_last_observed_close` is set only when official daily
    /// presence ended and the symbol is absent from the current LS master.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_position_policy: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct OfficialMembershipLedger {
    schema_version: u32,
    source: String,
    global_last_day: String,
    #[serde(default)]
    trading_days: Vec<String>,
    #[serde(default)]
    symbols: BTreeMap<String, OfficialMembershipSymbol>,
}

#[derive(Debug, Clone, Deserialize)]
struct OfficialMembershipSymbol {
    first_day: String,
    last_day: String,
}

pub fn membership_status_verified(status: &str) -> bool {
    matches!(
        status,
        "verified" | "verified_official" | "verified_terminal"
    )
}

fn same_identity(left: &DomesticLifecycleGeneration, right: &DomesticMasterSymbol) -> bool {
    left.name == right.name
        && left.market == right.market
        && left.etf_gubun == right.etf_gubun
        && left.security_group == right.security_group
        && left.is_spac == right.is_spac
}

const DOMESTIC_CATALOG_DIR: &str = "shared/catalog/kr";
const LIFECYCLE_LEDGER_FILE: &str = "symbol-lifecycle.json";

/// Canonical KR `symbols.json` location under a data root.
pub(crate) fn domestic_symbols_path(data_root: &str) -> PathBuf {
    Path::new(data_root).join(DOMESTIC_CATALOG_DIR).join("symbols.json")
}

/// The lifecycle ledger always sits beside its `symbols.json`.
fn lifecycle_ledger_beside(symbols_path: &Path) -> PathBuf {
    symbols_path.with_file_name(LIFECYCLE_LEDGER_FILE)
}

/// Single canonical KR lifecycle ledger path; both the writer and the reader use it.
pub(crate) fn domestic_lifecycle_ledger_path(data_root: &str) -> PathBuf {
    lifecycle_ledger_beside(&domestic_symbols_path(data_root))
}

fn update_lifecycle_ledger(
    path: &Path,
    symbols: &[DomesticMasterSymbol],
    observed_at: &str,
) -> Result<()> {
    let lifecycle_path = lifecycle_ledger_beside(path);
    let mut ledger = match std::fs::read_to_string(&lifecycle_path) {
        Ok(text) => serde_json::from_str::<DomesticLifecycleLedger>(&text)
            .with_context(|| format!("parse {}", lifecycle_path.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => DomesticLifecycleLedger {
            schema_version: 1,
            updated_at: observed_at.to_string(),
            symbols: BTreeMap::new(),
        },
        Err(error) => {
            return Err(error).with_context(|| format!("read {}", lifecycle_path.display()))
        }
    };
    if ledger.schema_version != 1 {
        anyhow::bail!(
            "unsupported symbol lifecycle schema {}",
            ledger.schema_version
        );
    }

    let active_codes = symbols
        .iter()
        .map(|row| row.code.as_str())
        .collect::<BTreeSet<_>>();
    if active_codes.len() != symbols.len() {
        anyhow::bail!("domestic master contains duplicate codes; lifecycle update refused");
    }
    for (code, entry) in &mut ledger.symbols {
        if active_codes.contains(code.as_str()) {
            continue;
        }
        if let Some(current) = entry.generations.last_mut() {
            if current.inactive_observed_at.is_none() {
                current.inactive_observed_at = Some(observed_at.to_string());
            }
        }
    }

    for row in symbols {
        let entry =
            ledger
                .symbols
                .entry(row.code.clone())
                .or_insert_with(|| DomesticLifecycleSymbol {
                    code: row.code.clone(),
                    generations: Vec::new(),
                });
        let same = entry
            .generations
            .last()
            .is_some_and(|generation| same_identity(generation, row));
        if same {
            let current = entry.generations.last_mut().expect("checked generation");
            if let Some(inactive_at) = current.inactive_observed_at.clone() {
                // Same identity disappeared and returned: preserve the closed
                // interval and start a new generation so a PIT query cannot
                // bridge the absence silently.
                let generation = current.generation.saturating_add(1);
                entry.generations.push(DomesticLifecycleGeneration {
                    generation,
                    name: row.name.clone(),
                    market: row.market.clone(),
                    etf_gubun: row.etf_gubun.clone(),
                    security_group: row.security_group.clone(),
                    is_spac: row.is_spac,
                    first_observed_at: observed_at.to_string(),
                    last_observed_at: observed_at.to_string(),
                    inactive_observed_at: None,
                    relisted_after: Some(inactive_at),
                });
            } else {
                current.last_observed_at = observed_at.to_string();
            }
            continue;
        }
        let next_generation = entry
            .generations
            .last()
            .map(|generation| generation.generation.saturating_add(1))
            .unwrap_or(1);
        if let Some(previous) = entry.generations.last_mut() {
            if previous.inactive_observed_at.is_none() {
                previous.inactive_observed_at = Some(observed_at.to_string());
            }
        }
        entry.generations.push(DomesticLifecycleGeneration {
            generation: next_generation,
            name: row.name.clone(),
            market: row.market.clone(),
            etf_gubun: row.etf_gubun.clone(),
            security_group: row.security_group.clone(),
            is_spac: row.is_spac,
            first_observed_at: observed_at.to_string(),
            last_observed_at: observed_at.to_string(),
            inactive_observed_at: None,
            relisted_after: None,
        });
    }
    ledger.updated_at = observed_at.to_string();
    let text = serde_json::to_string_pretty(&ledger)?;
    crate::backfill_util::write_atomic(&lifecycle_path, &text)
        .context("write symbol-lifecycle.json")
}

/// Return the one observed generation active at `at`. `None` is intentionally
/// ambiguous between inactive and pre-ledger history; callers that require PIT
/// membership must fail closed rather than backfill it from today's master.
pub fn lifecycle_generation_at<'a>(
    ledger: &'a DomesticLifecycleLedger,
    code: &str,
    at: &str,
) -> Option<&'a DomesticLifecycleGeneration> {
    let query = chrono::DateTime::parse_from_rfc3339(at).ok()?;
    ledger
        .symbols
        .get(code)?
        .generations
        .iter()
        .find(|generation| {
            let Ok(first) = chrono::DateTime::parse_from_rfc3339(&generation.first_observed_at)
            else {
                return false;
            };
            let before_inactive = generation
                .inactive_observed_at
                .as_deref()
                .map(chrono::DateTime::parse_from_rfc3339)
                .transpose()
                .ok()
                .flatten()
                .is_none_or(|inactive| query < inactive);
            first <= query && before_inactive
        })
}

pub fn point_in_time_membership_evidence(
    data_root: &str,
    symbols: &[String],
    start_date: &str,
    end_date: &str,
    mode: &str,
) -> Result<Vec<PointInTimeMembershipEvidence>> {
    if mode.eq_ignore_ascii_case("off") {
        return Ok(Vec::new());
    }
    let start = chrono::NaiveDate::parse_from_str(start_date, "%Y-%m-%d")?
        .and_hms_opt(0, 0, 0)
        .context("invalid membership start time")?
        .and_utc();
    let end = chrono::NaiveDate::parse_from_str(end_date, "%Y-%m-%d")?
        .and_hms_opt(23, 59, 59)
        .context("invalid membership end time")?
        .and_utc();
    let path = domestic_lifecycle_ledger_path(data_root);
    let ledger = match std::fs::read_to_string(&path) {
        Ok(text) => Some(
            serde_json::from_str::<DomesticLifecycleLedger>(&text)
                .with_context(|| format!("parse {}", path.display()))?,
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
    };
    let official_path = Path::new(data_root)
        .join("operations/repair-ledger")
        .join("krx-official-membership.json");
    let official = match std::fs::read_to_string(&official_path) {
        Ok(text) => Some(
            serde_json::from_str::<OfficialMembershipLedger>(&text)
                .with_context(|| format!("parse {}", official_path.display()))?,
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error).with_context(|| format!("read {}", official_path.display()))
        }
    };
    if let Some(official) = official.as_ref() {
        if official.schema_version != 1 || official.trading_days.is_empty() {
            anyhow::bail!("unsupported or empty KRX official membership evidence");
        }
    }
    let catalog_path=domestic_symbols_path(data_root);
    let current_master_codes=match std::fs::read_to_string(&catalog_path) {
        Ok(text)=>serde_json::from_str::<Vec<DomesticMasterSymbol>>(&text)
            .with_context(||format!("parse {}",catalog_path.display()))?,
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>Vec::new(),
        Err(error)=>return Err(error).with_context(||format!("read {}",catalog_path.display())),
    }.into_iter().map(|row|row.code).collect::<BTreeSet<_>>();
    let compact_start = start_date.replace('-', "");
    let compact_end = end_date.replace('-', "");
    let mut evidence = Vec::with_capacity(symbols.len());
    for symbol in symbols {
        let mut source = None;
        let mut first_observed_date = None;
        let mut last_observed_date = None;
        let mut terminal_position_policy = None;
        let official_decision = official.as_ref().and_then(|official| {
            let symbol_row = official.symbols.get(symbol)?;
            let first_market_day = official
                .trading_days
                .iter()
                .find(|day| day.as_str() >= compact_start.as_str())?;
            let last_market_day = official
                .trading_days
                .iter()
                .rev()
                .find(|day| day.as_str() <= compact_end.as_str())?;
            source = Some(official.source.clone());
            first_observed_date = Some(symbol_row.first_day.clone());
            last_observed_date = Some(symbol_row.last_day.clone());
            if symbol_row.first_day > *first_market_day {
                return Some((
                    "pre_listing_window".to_string(),
                    "requested window begins before the first official KRX observation".to_string(),
                    None,
                ));
            }
            if symbol_row.last_day >= *last_market_day {
                return Some((
                    "verified_official".to_string(),
                    "official KRX code/date observations bracket the requested trading window".to_string(),
                    None,
                ));
            }
            if symbol_row.last_day < official.global_last_day
                && !current_master_codes.contains(symbol)
            {
                terminal_position_policy = Some("liquidate_at_last_observed_close".to_string());
                return Some((
                    "verified_terminal".to_string(),
                    "official observations end inside the requested window and the code is absent from the current LS master".to_string(),
                    None,
                ));
            }
            Some((
                "official_coverage_gap".to_string(),
                "official observations do not bracket the window; current membership does not prove a historical suspension/delisting boundary".to_string(),
                None,
            ))
        });
        let (status, reason, generation) = if let Some(decision) = official_decision {
            decision
        } else if let Some(ledger) = ledger.as_ref() {
            let start_generation = lifecycle_generation_at(ledger, symbol, &start.to_rfc3339());
            let end_generation = lifecycle_generation_at(ledger, symbol, &end.to_rfc3339());
            match (start_generation, end_generation) {
                (Some(left), Some(right)) if left.generation == right.generation => (
                    "verified".to_string(),
                    "one observed active generation covers the requested window".to_string(),
                    Some(left.generation),
                ),
                (None, _) if ledger.symbols.contains_key(symbol) => (
                    "unknown_or_inactive".to_string(),
                    "request begins before observed membership or inside an inactive gap"
                        .to_string(),
                    None,
                ),
                (Some(left), _) => (
                    "generation_boundary".to_string(),
                    "requested window crosses an inactive/relisting/code-reuse boundary"
                        .to_string(),
                    Some(left.generation),
                ),
                _ => (
                    "symbol_unobserved".to_string(),
                    "symbol is absent from the lifecycle ledger".to_string(),
                    None,
                ),
            }
        } else {
            (
                "ledger_unavailable".to_string(),
                "symbol-lifecycle.json has not been seeded by an LS master observation".to_string(),
                None,
            )
        };
        evidence.push(PointInTimeMembershipEvidence {
            symbol: symbol.clone(),
            status,
            reason,
            generation,
            requested_start: start_date.to_string(),
            requested_end: end_date.to_string(),
            source,
            first_observed_date,
            last_observed_date,
            terminal_position_policy,
        });
    }
    Ok(evidence)
}

/// US counterpart of [`point_in_time_membership_evidence`]. Reads only the US
/// identity map (`shared/us-identity/identity-map.json`); the KR lifecycle,
/// official-membership and catalog files are never opened. A corrupt map is an
/// `Err` (surfaced as `ledger_unavailable`), never hidden.
pub fn us_point_in_time_membership_evidence(
    data_root: &str,
    symbols: &[String],
    start_date: &str,
    end_date: &str,
    mode: &str,
) -> Result<Vec<PointInTimeMembershipEvidence>> {
    use crate::us_ticker_identity::identity_map::{AttributionGrade, ConflictState};
    if mode.eq_ignore_ascii_case("off") {
        return Ok(Vec::new());
    }
    let start = chrono::NaiveDate::parse_from_str(start_date, "%Y-%m-%d")?;
    let end = chrono::NaiveDate::parse_from_str(end_date, "%Y-%m-%d")?;
    let identity_dir = crate::us_ticker_identity::coords::identity_dir(data_root);
    let map_path = identity_dir.join("identity-map.json");
    let map = match std::fs::symlink_metadata(&map_path) {
        Ok(_) => Some(
            crate::us_ticker_identity::IdentityMapStore::new(&identity_dir)
                .load()
                .with_context(|| format!("load {}", map_path.display()))?,
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).with_context(|| format!("read {}", map_path.display())),
    };
    let mut evidence = Vec::with_capacity(symbols.len());
    for symbol in symbols {
        let normalized = crate::us_ticker_identity::normalize_symbol(symbol);
        let mut source = None;
        let mut first_observed_date = None;
        let mut last_observed_date = None;
        let mut terminal_position_policy = None;
        let (status, reason) = match (map.as_ref(), normalized.as_deref()) {
            (None, _) => (
                "unverified",
                "US identity map (shared/us-identity/identity-map.json) has not been initialized".to_string(),
            ),
            (Some(_), None) => (
                "unverified",
                "symbol is not a valid US ticker, so the US identity map cannot attribute it".to_string(),
            ),
            (Some(map), Some(ticker)) => {
                let candidates: Vec<_> = map
                    .records()
                    .iter()
                    .filter(|record| {
                        record.symbol == ticker
                            || record.aliases().iter().any(|alias| alias.symbol == ticker)
                    })
                    .collect();
                match candidates.as_slice() {
                    [] => (
                        "symbol_unobserved",
                        "symbol is absent from the US identity map".to_string(),
                    ),
                    [record]
                        if record.symbol == ticker
                            && record.conflict_state == ConflictState::None =>
                    {
                        if record.grade != AttributionGrade::FinalProven {
                            (
                                "unverified",
                                "US identity attribution is provisional, not proven".to_string(),
                            )
                        } else {
                            source = Some("us_ticker_identity".to_string());
                            first_observed_date = record.valid_from.map(|d| d.to_string());
                            last_observed_date = record.valid_to.map(|d| d.to_string());
                            if record.valid_from.is_some_and(|from| from > start) {
                                (
                                    "pre_listing_window",
                                    "requested window begins before the proven US identity validity start".to_string(),
                                )
                            } else if record.valid_to.is_some_and(|to| to < start) {
                                (
                                    "unknown_or_inactive",
                                    "proven US identity validity ended before the requested window".to_string(),
                                )
                            } else if record.valid_to.is_some_and(|to| to < end) {
                                terminal_position_policy =
                                    Some("liquidate_at_last_observed_close".to_string());
                                (
                                    "verified_terminal",
                                    "proven US identity validity ends inside the requested window".to_string(),
                                )
                            } else {
                                (
                                    "verified",
                                    "proven US identity validity covers the requested window".to_string(),
                                )
                            }
                        }
                    }
                    _ => (
                        "unverified",
                        "US identity map has conflicting, alias or multiple records for this ticker; no single security can be chosen".to_string(),
                    ),
                }
            }
        };
        evidence.push(PointInTimeMembershipEvidence {
            symbol: symbol.clone(),
            status: status.to_string(),
            reason,
            generation: None,
            requested_start: start_date.to_string(),
            requested_end: end_date.to_string(),
            source,
            first_observed_date,
            last_observed_date,
            terminal_position_policy,
        });
    }
    Ok(evidence)
}

/// Normalize one LS t8436 bulk snapshot. Unknown market rows are rejected
/// instead of being silently assigned to KOSPI.
#[cfg(test)]
pub fn parse_t8436(payload: &Value) -> Result<Vec<DomesticMasterSymbol>> {
    let rows = payload
        .get("t8436OutBlock")
        .and_then(Value::as_array)
        .context("t8436OutBlock missing")?;
    let mut out = Vec::with_capacity(rows.len());
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let text = |key: &str| {
            row.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let code = text("shcode");
        let name = text("hname");
        let market = match text("gubun").as_str() {
            "1" => "KOSPI",
            "2" => "KOSDAQ",
            _ => continue,
        };
        if code.is_empty() || name.is_empty() || !seen.insert(code.clone()) {
            continue;
        }
        let etf_gubun = match text("etfgubun").as_str() {
            "1" => "1".to_string(),
            "2" => "2".to_string(),
            _ => "0".to_string(),
        };
        out.push(DomesticMasterSymbol {
            code,
            name,
            market: market.to_string(),
            etf_gubun,
            security_group: text("bu12gubun"),
            is_spac: text("spac_gubun").eq_ignore_ascii_case("Y"),
        });
    }
    if out.is_empty() {
        anyhow::bail!("t8436 returned no valid domestic symbols");
    }
    Ok(out)
}

/// 갱신을 받아들이는 최소 비율(직전 성공 건수 대비). `0` 으로 두면 검사를 끈다 —
/// 상장 규칙이 실제로 크게 바뀐 날의 운영 탈출구다.
///
/// 국장/미장 마스터가 같은 서버·같은 배치라 문턱도 하나로 둔다
/// ([`crate::us_master`] 가 거래소별 floor 에 그대로 쓴다).
pub(crate) fn sanity_min_ratio() -> f64 {
    std::env::var("SYMBOL_MASTER_SANITY_MIN_RATIO")
        .or_else(|_| std::env::var("KIS_MASTER_SANITY_MIN_RATIO"))
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| (0.0..=1.0).contains(v))
        .unwrap_or(0.7)
}

/// 서버가 빈/잘린 파일을 줬을 때 기존 명단을 `[]` 로 덮지 않게 막는다.
///
/// 이 방어가 없던 동안 실패 모드가 조용했다: 파싱 0건이면 `symbols.json` 이 빈
/// 배열이 되고, 그것을 읽는 국장 백필·랭킹 종목명 보강·게이트웨이 카탈로그가
/// 전부 "종목이 없다"로 동작한다.
fn guard_record_floor(path: &Path, next: usize) -> Result<()> {
    if next == 0 {
        anyhow::bail!(
            "마스터 파싱 결과가 0건 — {} 를 덮어쓰지 않는다",
            path.display()
        );
    }
    let prev = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<Symbol>>(&t).ok())
        .map(|v| v.len())
        .unwrap_or(0);
    if prev == 0 {
        return Ok(()); // 최초 수집이거나 기존 파일이 이미 못 읽는 상태.
    }
    let ratio = sanity_min_ratio();
    let floor = (prev as f64 * ratio).ceil() as usize;
    if next < floor {
        anyhow::bail!(
            "마스터가 {next}건으로 직전 {prev}건 대비 {:.0}% 미만이다 — 기존 명단을 유지한다",
            ratio * 100.0
        );
    }
    Ok(())
}

/// Persist a symbol list as JSON for the Go gateway to read.
///
/// 원자적 쓰기(write→rename)다. `std::fs::write` 로 직접 쓰던 시절에는 쓰는 도중
/// 프로세스가 죽으면 잘린 JSON 이 남아 읽는 쪽이 통째로 빈 목록으로 떨어졌다.
#[cfg(test)]
pub fn write_json(path: &Path, symbols: &[Symbol]) -> Result<()> {
    guard_record_floor(path, symbols.len())?;
    let text = serde_json::to_string_pretty(symbols)?;
    crate::backfill_util::write_atomic(path, &text).context("write symbols.json")
}

pub fn write_domestic_json(path: &Path, symbols: &[DomesticMasterSymbol]) -> Result<()> {
    guard_record_floor(path, symbols.len())?;
    let observed_at = chrono::Utc::now().to_rfc3339();
    update_lifecycle_ledger(path, symbols, &observed_at)?;
    let text = serde_json::to_string_pretty(symbols)?;
    crate::backfill_util::write_atomic(path, &text).context("write symbols.json")
}

pub async fn collect_domestic(path: &Path) -> Result<Value> {
    collect_domestic_from(path, crate::us_master::MASTER_BASE_URL).await
}

async fn collect_domestic_from(path: &Path, base_url: &str) -> Result<Value> {
    let client = crate::net_egress::ipv4_client_builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()?;
    let (kospi, kosdaq) = tokio::try_join!(
        fetch_domestic(&client, base_url, "kospi_code.mst.zip", "KOSPI"),
        fetch_domestic(&client, base_url, "kosdaq_code.mst.zip", "KOSDAQ"),
    )?;
    let previous = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<Symbol>>(&text).ok())
        .unwrap_or_default();
    for (market, next) in [("KOSPI", kospi.len()), ("KOSDAQ", kosdaq.len())] {
        let prev = previous.iter().filter(|row| row.market == market).count();
        // Each official market has well over 1,000 entries. Reject tiny first
        // downloads too, and never let growth in one market hide the other's loss.
        if next < 1_000 || next < (prev as f64 * sanity_min_ratio()).ceil() as usize {
            anyhow::bail!("{market} 마스터 {next}건(직전 {prev}건) — 비정상 행 수, 기존 명단 유지");
        }
    }
    let kospi_count = kospi.len();
    let kosdaq_count = kosdaq.len();
    let mut list = kospi;
    list.extend(kosdaq);
    write_domestic_json(path, &list)?;
    Ok(serde_json::json!({
        "status": "success", "count": list.len(),
        "kospi_count": kospi_count, "kosdaq_count": kosdaq_count,
        "synced_at": chrono::Utc::now().to_rfc3339(),
        "path": path.display().to_string(),
    }))
}

async fn fetch_domestic(
    client: &reqwest::Client,
    base_url: &str,
    file: &str,
    market: &'static str,
) -> Result<Vec<DomesticMasterSymbol>> {
    let response = client
        .get(format!("{base_url}{file}"))
        .send()
        .await
        .with_context(|| format!("download {file}"))?
        .error_for_status()
        .with_context(|| format!("download {file}"))?;
    let zip = response
        .bytes()
        .await
        .with_context(|| format!("read {file}"))?;
    let bytes = unzip_first_entry(&zip).with_context(|| format!("unzip {file}"))?;
    parse_domestic(&bytes, file, market)
}

fn parse_domestic(
    bytes: &[u8],
    file: &str,
    market: &'static str,
) -> Result<Vec<DomesticMasterSymbol>> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    // Official stocks_info layouts: 61-byte identity + 227/221-byte metadata.
    // ETP and SPAC byte offsets differ between the two market layouts.
    let (tail_len, etp_offset, spac_offset) = if market == "KOSPI" {
        (227, 22, 29)
    } else {
        (221, 18, 24)
    };
    for line in bytes.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        if line.len() != 61 + tail_len || encoding_rs::EUC_KR.decode(line).2 {
            anyhow::bail!("{file}: invalid fixed-width/CP949 record");
        }
        if !line[..9].is_ascii() {
            anyhow::bail!("{file}: invalid symbol code");
        }
        let code = ascii_trim(&line[..9]);
        // KIS prefixes six-digit ETN codes with Q. Other non-six-character
        // securities (e.g. beneficiary certificates and rights) are excluded.
        let code = code
            .strip_prefix('Q')
            .filter(|suffix| suffix.len() == 6 && suffix.bytes().all(|b| b.is_ascii_digit()))
            .unwrap_or(&code);
        if code.len() != 6 {
            continue;
        }
        if !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            anyhow::bail!("{file}: invalid symbol code");
        }
        if !seen.insert(code.to_string()) {
            anyhow::bail!("{file}: duplicate symbol code {code}");
        }
        let row = parse_mst(line, market)
            .pop()
            .context("invalid master identity")?;
        let tail = &line[61..];
        let etf_gubun = match tail[etp_offset] {
            b'1' | b'2' => "1", // KIS investment-company / beneficiary ETF
            b'3' | b'4' => "2", // KIS ETN / loss-limited ETN
            _ => "0",
        };
        out.push(DomesticMasterSymbol {
            code: code.to_string(),
            name: row.name,
            market: row.market,
            etf_gubun: etf_gubun.to_string(),
            security_group: ascii_trim(&tail[..2]),
            is_spac: tail[spac_offset] == b'Y',
        });
    }
    Ok(out)
}

/// KIS 마스터 zip 은 항상 엔트리 1개짜리라, 두어 개 엔드포인트 때문에 `zip` 크레이트를
/// 끌어오는 대신 로컬 파일 헤더를 직접 읽는다.
///
/// 실측(2026-08-09) 4파일 전부 **DEFLATE(method=8)** 다 —
/// `kospi_code.mst.zip` / `nasmst.cod.zip` / `nysmst.cod.zip` / `amsmst.cod.zip`
/// 모두 `flag=0x0002, comp=8`. 예전 주석은 "STORED" 라고 적었는데 사실이 아니었고,
/// 실제로 도는 경로는 아래 `8` 분기다. STORED 분기는 방어적으로만 남겨 둔다.
///
/// 헤더의 `compressed_size` 를 믿을 수 있는 전제는 **데이터 디스크립터 비트가
/// 꺼져 있다**는 것이다(실측 4파일 모두 꺼짐). 켜져 있으면 크기 필드가 0 이라
/// 조용히 빈 본문을 읽게 되므로 그 자리에서 거절한다.
///
/// [`crate::us_master`] 가 미장 `.cod.zip` 3종에 그대로 재사용한다(엔트리 이름을
/// 보지 않으므로 대문자 `NASMST.COD` 든 소문자 `kospi_code.mst` 든 무관하다).
pub(crate) fn unzip_first_entry(data: &[u8]) -> Result<Vec<u8>> {
    // Local file header signature 0x04034b50.
    if data.len() < 30 || &data[0..4] != b"PK\x03\x04" {
        anyhow::bail!("not a ZIP archive (no PK header)");
    }
    let flags = u16::from_le_bytes([data[6], data[7]]);
    if flags & 0x08 != 0 {
        anyhow::bail!("zip local header has the data-descriptor bit set; size fields are unusable");
    }
    let compression = u16::from_le_bytes([data[8], data[9]]);
    let compressed_size = u32::from_le_bytes([data[18], data[19], data[20], data[21]]) as usize;
    let uncompressed_size = u32::from_le_bytes([data[22], data[23], data[24], data[25]]) as usize;
    let name_len = u16::from_le_bytes([data[26], data[27]]) as usize;
    let extra_len = u16::from_le_bytes([data[28], data[29]]) as usize;
    let body_start = 30 + name_len + extra_len;
    let body_end = body_start
        .checked_add(compressed_size)
        .context("zip header size overflow")?;
    if body_end > data.len() {
        anyhow::bail!(
            "zip body truncated: need {body_end} bytes, archive has {}",
            data.len()
        );
    }

    let body = &data[body_start..body_end];
    match compression {
        0 => Ok(body.to_vec()), // STORED
        8 => {
            // 헤더의 `uncompressed_size` 는 신뢰 대상이 아니라 힌트다 — 상한을 씌워
            // 손상된 값이 거대한 선할당을 만들지 못하게 한다(내용은 어차피 다 읽는다).
            const RESERVE_CAP: usize = 64 << 20;
            let reserve = uncompressed_size.max(body.len() * 2).min(RESERVE_CAP);
            let mut out = Vec::with_capacity(reserve);
            let mut decoder = DeflateDecoder::new(body);
            decoder.read_to_end(&mut out).context("inflate")?;
            Ok(out)
        }
        n => anyhow::bail!("unsupported zip compression method: {n}"),
    }
}

/// Parse one fixed-width KIS master file. Each line is a record; we extract
/// code (offset 0..9) and name (offset 21..61, 40-byte EUC-KR field).
///
/// The layout matches the official KIS `kospi_code.mst` / `kosdaq_code.mst`
/// specification: a fixed-width text file where the issuer name occupies
/// exactly 40 bytes after a 12-byte standard-code field.
pub fn parse_mst(bytes: &[u8], market: &'static str) -> Vec<Symbol> {
    let mut out = Vec::new();
    for line in bytes.split(|b| *b == b'\n') {
        if line.len() < 61 {
            continue;
        }
        let code = ascii_trim(&line[0..9]);
        if code.is_empty() {
            continue;
        }
        let name = decode_name(&line[21..61]);
        if name.is_empty() {
            continue;
        }
        out.push(Symbol {
            code,
            name,
            market: market.to_string(),
        });
    }
    out
}

fn ascii_trim(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b).trim().to_string();
    s
}

/// Decode a CP949 (Windows Korean) byte slice — KIS master files use this
/// legacy Korean encoding. `encoding_rs::EUC_KR` is the CP949 superset that
/// covers all KIS symbol names.
fn decode_name(b: &[u8]) -> String {
    let end = b
        .iter()
        .rposition(|&c| c != 0 && c != b' ')
        .map(|i| i + 1)
        .unwrap_or(0);
    let slice = &b[..end];
    let (decoded, _enc, _had_errors) = encoding_rs::EUC_KR.decode(slice);
    decoded.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p5h_dir(label: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("p5h-master-{label}"))
    }

    fn p5h_zip(market: &str, count: usize) -> Vec<u8> {
        let (size, start, etp, spac) = if market == "KOSPI" {
            (288, 0, 22, 29)
        } else {
            (282, 10_000, 18, 24)
        };
        let mut body = Vec::new();
        for i in 0..count {
            let mut line = vec![b' '; size];
            line[..6].copy_from_slice(format!("{:06}", start + i).as_bytes());
            line[21..25].copy_from_slice(b"\xbb\xef\xbc\xba"); // CP949 삼성
            line[61..63].copy_from_slice(b"ST");
            line[61 + etp] = b'0';
            line[61 + spac] = b'Y';
            body.extend(line);
            body.push(b'\n');
        }
        stored_zip("master.mst", &body, 0)
    }

    fn p8_kmaster_row(code: &str, group: &[u8; 2], etp: u8) -> Vec<u8> {
        let mut line = vec![b' '; 288];
        line[..code.len()].copy_from_slice(code.as_bytes());
        line[21..25].copy_from_slice(b"\xbb\xef\xbc\xba"); // CP949 삼성
        line[61..63].copy_from_slice(group);
        line[61 + 22] = etp;
        line.push(b'\n');
        line
    }

    #[test]
    fn p8_kmaster_normalizes_etn_and_preserves_six_character_codes() {
        let rows = [
            p8_kmaster_row("005930", b"ST", b'0'),
            p8_kmaster_row("0001A0", b"ST", b'0'),
            p8_kmaster_row("Q500067", b"EN", b'3'),
        ]
        .concat();
        let parsed = parse_domestic(&rows, "synthetic.mst", "KOSPI").unwrap();
        assert_eq!(
            parsed
                .iter()
                .map(|row| row.code.as_str())
                .collect::<Vec<_>>(),
            ["005930", "0001A0", "500067"]
        );
        assert_eq!(parsed[2].name, "삼성");
        assert_eq!(parsed[2].market, "KOSPI");
        assert_eq!(parsed[2].security_group, "EN");
        assert_eq!(parsed[2].etf_gubun, "2");
    }

    #[test]
    fn p8_kmaster_excludes_non_six_character_securities() {
        let rows = [
            p8_kmaster_row("F70100034", b"BC", b'0'),
            p8_kmaster_row("J0036221D", b"SR", b'0'),
            p8_kmaster_row("Q50006A", b"EN", b'3'),
            p8_kmaster_row("005930", b"ST", b'0'),
        ]
        .concat();
        let parsed = parse_domestic(&rows, "synthetic.mst", "KOSPI").unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].code, "005930");
    }

    #[test]
    fn p8_kmaster_rejects_non_ascii_code_before_length_filter() {
        let mut invalid = p8_kmaster_row("00001", b"ST", b'0');
        invalid[5..7].copy_from_slice(b"\xb0\xa1"); // CP949 가: code is 00001가
        let rows = [p8_kmaster_row("005930", b"ST", b'0'), invalid].concat();
        let error = parse_domestic(&rows, "synthetic.mst", "KOSPI").unwrap_err();
        assert_eq!(error.to_string(), "synthetic.mst: invalid symbol code");
    }

    #[test]
    fn p8_kmaster_rejects_duplicate_after_etn_normalization() {
        let rows = [
            p8_kmaster_row("Q500067", b"EN", b'3'),
            p8_kmaster_row("500067", b"ST", b'0'),
        ]
        .concat();
        let error = parse_domestic(&rows, "synthetic.mst", "KOSPI").unwrap_err();
        assert!(error.to_string().contains("duplicate symbol code 500067"));
    }

    async fn p5h_server(
        kospi_count: usize,
        kosdaq_status: u16,
        kosdaq: Vec<u8>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        use axum::{routing::get, Router};
        let kospi = p5h_zip("KOSPI", kospi_count);
        let app = Router::new()
            .route(
                "/kospi_code.mst.zip",
                get(move || {
                    let body = kospi.clone();
                    async move { body }
                }),
            )
            .route(
                "/kosdaq_code.mst.zip",
                get(move || {
                    let body = kosdaq.clone();
                    async move {
                        (
                            axum::http::StatusCode::from_u16(kosdaq_status).unwrap(),
                            body,
                        )
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (base, task)
    }

    #[tokio::test]
    async fn p5h_domestic_collect_writes_both_markets_and_lifecycle() {
        let dir = p5h_dir("success");
        let path = dir.join("symbols.json");
        let (base, server) = p5h_server(2_000, 200, p5h_zip("KOSDAQ", 2_000)).await;
        let result = collect_domestic_from(&path, &base).await.unwrap();
        server.abort();
        assert_eq!(result["count"], 4_000);
        assert_eq!(result["kospi_count"], 2_000);
        assert_eq!(result["kosdaq_count"], 2_000);
        assert!(result["synced_at"].as_str().is_some());
        let rows: Vec<DomesticMasterSymbol> =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(rows[0].name, "삼성");
        assert!(rows[0].is_spac);
        assert_eq!(rows[2_000].market, "KOSDAQ");
        let ledger: DomesticLifecycleLedger = serde_json::from_slice(
            &std::fs::read(path.with_file_name("symbol-lifecycle.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(ledger.symbols.len(), 4_000);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn p5h_domestic_download_or_parse_failure_preserves_files() {
        let dir = p5h_dir("failure");
        let path = dir.join("symbols.json");
        let rows = [lifecycle_row("005930", "기존", "KOSPI")];
        write_domestic_json(&path, &rows).unwrap();
        let before = std::fs::read(&path).unwrap();
        let lifecycle = path.with_file_name("symbol-lifecycle.json");
        let ledger_before = std::fs::read(&lifecycle).unwrap();
        for (status, zip) in [
            (503, Vec::new()),
            (200, stored_zip("bad.mst", b"short\n", 0)),
        ] {
            let (base, server) = p5h_server(2_000, status, zip).await;
            assert!(collect_domestic_from(&path, &base).await.is_err());
            server.abort();
            assert_eq!(std::fs::read(&path).unwrap(), before);
            assert_eq!(std::fs::read(&lifecycle).unwrap(), ledger_before);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn p5h_domestic_abnormal_market_count_preserves_files() {
        let dir = p5h_dir("count");
        let path = dir.join("symbols.json");
        let (base, server) = p5h_server(2_000, 200, p5h_zip("KOSDAQ", 2_000)).await;
        collect_domestic_from(&path, &base).await.unwrap();
        server.abort();
        let before = std::fs::read(&path).unwrap();
        let lifecycle = path.with_file_name("symbol-lifecycle.json");
        let ledger_before = std::fs::read(&lifecycle).unwrap();
        // Total stays at 75%, but KOSPI falls to 50%; market-specific guard rejects.
        let (base, server) = p5h_server(1_000, 200, p5h_zip("KOSDAQ", 2_000)).await;
        assert!(collect_domestic_from(&path, &base).await.is_err());
        server.abort();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(std::fs::read(&lifecycle).unwrap(), ledger_before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn parses_synthetic_record() {
        // 9 chars code, 12 chars padding (=21 offset), 40 chars name
        let mut line = Vec::new();
        line.extend_from_slice(b"005930   "); // 9
        line.extend_from_slice(b"            "); // 12 padding → offset 21
        line.extend_from_slice(b"Samsung Electronics                     "); // 40
        line.push(b'\n');
        let parsed = parse_mst(&line, "KOSPI");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].code, "005930");
        assert!(parsed[0].name.contains("Samsung"));
    }

    #[test]
    fn skips_short_lines() {
        let line = b"short\n";
        assert!(parse_mst(line, "KOSPI").is_empty());
    }

    #[test]
    fn parses_t8436_and_preserves_security_metadata() {
        let payload = serde_json::json!({"t8436OutBlock": [
            {"shcode":"005930", "hname":"삼성전자", "gubun":"1", "etfgubun":"", "bu12gubun":"01", "spac_gubun":"N"},
            {"shcode":"069500", "hname":"KODEX 200", "gubun":"1", "etfgubun":"1", "bu12gubun":"03", "spac_gubun":"N"},
            {"shcode":"999999", "hname":"시장불명", "gubun":"9"}
        ]});
        let parsed = parse_t8436(&payload).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].market, "KOSPI");
        assert_eq!(parsed[0].security_group, "01");
        assert_eq!(parsed[1].etf_gubun, "1");
    }

    fn lifecycle_row(code: &str, name: &str, market: &str) -> DomesticMasterSymbol {
        DomesticMasterSymbol {
            code: code.to_string(),
            name: name.to_string(),
            market: market.to_string(),
            etf_gubun: "0".to_string(),
            security_group: "01".to_string(),
            is_spac: false,
        }
    }

    #[test]
    fn lifecycle_preserves_absence_relisting_and_code_reuse() {
        let fixture_dir = crate::test_temp::TestTempDir::new("symbol_lifecycle");
        let dir = fixture_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let master_path = dir.join("symbols.json");

        update_lifecycle_ledger(
            &master_path,
            &[lifecycle_row("000001", "첫회사", "KOSPI")],
            "2026-01-01T00:00:00+00:00",
        )
        .unwrap();
        update_lifecycle_ledger(&master_path, &[], "2026-02-01T00:00:00+00:00").unwrap();
        update_lifecycle_ledger(
            &master_path,
            &[lifecycle_row("000001", "첫회사", "KOSPI")],
            "2026-03-01T00:00:00+00:00",
        )
        .unwrap();
        update_lifecycle_ledger(
            &master_path,
            &[lifecycle_row("000001", "새회사", "KOSDAQ")],
            "2026-04-01T00:00:00+00:00",
        )
        .unwrap();

        let ledger: DomesticLifecycleLedger = serde_json::from_str(
            &std::fs::read_to_string(dir.join("symbol-lifecycle.json")).unwrap(),
        )
        .unwrap();
        let generations = &ledger.symbols["000001"].generations;
        assert_eq!(generations.len(), 3);
        assert_eq!(
            generations[0].inactive_observed_at.as_deref(),
            Some("2026-02-01T00:00:00+00:00")
        );
        assert_eq!(
            generations[1].relisted_after.as_deref(),
            Some("2026-02-01T00:00:00+00:00")
        );
        assert_eq!(
            generations[1].inactive_observed_at.as_deref(),
            Some("2026-04-01T00:00:00+00:00")
        );
        assert_eq!(generations[2].name, "새회사");
        assert_eq!(generations[2].market, "KOSDAQ");
        assert!(lifecycle_generation_at(&ledger, "000001", "2025-12-31T23:59:59+00:00").is_none());
        assert!(lifecycle_generation_at(&ledger, "000001", "2026-02-15T00:00:00+00:00").is_none());
        assert_eq!(
            lifecycle_generation_at(&ledger, "000001", "2026-03-15T00:00:00+00:00")
                .map(|generation| generation.generation),
            Some(2)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lifecycle_corruption_and_duplicate_master_fail_closed() {
        let fixture_dir = crate::test_temp::TestTempDir::new("symbol_lifecycle_invalid");
        let dir = fixture_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let master_path = dir.join("symbols.json");
        std::fs::write(dir.join("symbol-lifecycle.json"), "{broken").unwrap();
        assert!(update_lifecycle_ledger(
            &master_path,
            &[lifecycle_row("000001", "첫회사", "KOSPI")],
            "2026-01-01T00:00:00+00:00",
        )
        .is_err());
        std::fs::remove_file(dir.join("symbol-lifecycle.json")).unwrap();
        let duplicate = lifecycle_row("000001", "첫회사", "KOSPI");
        assert!(update_lifecycle_ledger(
            &master_path,
            &[duplicate.clone(), duplicate],
            "2026-01-01T00:00:00+00:00",
        )
        .is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn written_lifecycle_ledger_is_read_back_by_membership_evidence() {
        let fixture_dir = crate::test_temp::TestTempDir::new("symbol_lifecycle_roundtrip");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_str().unwrap();
        let symbols_path = domestic_symbols_path(root);
        std::fs::create_dir_all(symbols_path.parent().unwrap()).unwrap();
        update_lifecycle_ledger(
            &symbols_path,
            &[lifecycle_row("000001", "첫회사", "KOSPI")],
            "2026-01-01T00:00:00+00:00",
        )
        .unwrap();
        assert!(domestic_lifecycle_ledger_path(root).is_file());
        let evidence = point_in_time_membership_evidence(
            root,
            &["000001".to_string()],
            "2026-01-02",
            "2026-01-31",
            "strict",
        )
        .unwrap();
        assert_ne!(evidence[0].status, "ledger_unavailable", "{:?}", evidence[0]);
        assert_eq!(evidence[0].status, "verified");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn official_ledger_coexists_with_lifecycle_ledger_at_canonical_path() {
        let fixture_dir = crate::test_temp::TestTempDir::new("symbol_lifecycle_official");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_str().unwrap();
        let symbols_path = domestic_symbols_path(root);
        std::fs::create_dir_all(symbols_path.parent().unwrap()).unwrap();
        // Only lifecycle-backed cases depend on the ledger path.
        update_lifecycle_ledger(
            &symbols_path,
            &[lifecycle_row("000001", "첫회사", "KOSPI"), lifecycle_row("000020", "일반주", "KOSPI")],
            "2026-01-01T00:00:00+00:00",
        )
        .unwrap();
        let official_dir = Path::new(root).join("operations/repair-ledger");
        std::fs::create_dir_all(&official_dir).unwrap();
        std::fs::write(
            official_dir.join("krx-official-membership.json"),
            r#"{"schema_version":1,"source":"fixture-krx","global_last_day":"20260130",
            "trading_days":["20260102","20260130"],
            "symbols":{"000020":{"first_day":"20260102","last_day":"20260130"}}}"#,
        )
        .unwrap();
        let check = |symbol: &str, start: &str, end: &str| {
            point_in_time_membership_evidence(root, &[symbol.to_string()], start, end, "strict")
                .unwrap()
                .remove(0)
        };
        let inside = check("000020", "2026-01-02", "2026-01-30");
        assert_eq!(inside.status, "verified_official", "{inside:?}");
        let not_in_official = check("000001", "2026-01-02", "2026-01-30");
        assert_eq!(not_in_official.status, "verified", "{not_in_official:?}");
        let after_global_last_day = check("000020", "2026-02-02", "2026-02-27");
        assert_eq!(after_global_last_day.status, "verified", "{after_global_last_day:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn point_in_time_membership_is_advisory_without_proof() {
        let fixture_dir = crate::test_temp::TestTempDir::new("symbol_lifecycle_pit");
        let dir = fixture_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        update_lifecycle_ledger(
            &{let p=domestic_symbols_path(dir.to_str().unwrap());std::fs::create_dir_all(p.parent().unwrap()).unwrap();p},
            &[lifecycle_row("000001", "첫회사", "KOSPI")],
            "2026-01-01T00:00:00+00:00",
        )
        .unwrap();
        let root = dir.to_str().unwrap();
        let verified = point_in_time_membership_evidence(
            root,
            &["000001".to_string()],
            "2026-01-02",
            "2026-01-31",
            "strict",
        )
        .unwrap();
        assert_eq!(verified[0].status, "verified");
        let warning = point_in_time_membership_evidence(
            root,
            &["000001".to_string()],
            "2025-12-01",
            "2026-01-31",
            "warn",
        )
        .unwrap();
        assert_eq!(warning[0].status, "unknown_or_inactive");
        let strict = point_in_time_membership_evidence(
            root,
            &["000001".to_string()],
            "2025-12-01",
            "2026-01-31",
            "strict",
        ).unwrap();
        assert_eq!(serde_json::to_value(&strict).unwrap(), serde_json::to_value(&warning).unwrap());
        assert_eq!(serde_json::to_value(&verified).unwrap(), serde_json::json!([{
            "symbol":"000001", "status":"verified",
            "reason":"one observed active generation covers the requested window",
            "generation":1, "requested_start":"2026-01-02", "requested_end":"2026-01-31"
        }]));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 엔트리 1개짜리 STORED zip 조립(고정 픽스처 — 네트워크 비의존).
    fn stored_zip(name: &str, body: &[u8], flags: u16) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"PK\x03\x04");
        v.extend_from_slice(&20u16.to_le_bytes()); // version
        v.extend_from_slice(&flags.to_le_bytes()); // flags
        v.extend_from_slice(&0u16.to_le_bytes()); // compression = STORED
        v.extend_from_slice(&0u16.to_le_bytes()); // mod time
        v.extend_from_slice(&0u16.to_le_bytes()); // mod date
        v.extend_from_slice(&0u32.to_le_bytes()); // crc32
        v.extend_from_slice(&(body.len() as u32).to_le_bytes()); // compressed size
        v.extend_from_slice(&(body.len() as u32).to_le_bytes()); // uncompressed size
        v.extend_from_slice(&(name.len() as u16).to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes()); // extra len
        v.extend_from_slice(name.as_bytes());
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn unzips_single_stored_entry() {
        let zip = stored_zip("KOSPI_CODE.MST", b"hello", 0);
        assert_eq!(unzip_first_entry(&zip).unwrap(), b"hello");
    }

    #[test]
    fn rejects_data_descriptor_archives() {
        // 비트 3(0x08)이 켜지면 로컬 헤더의 크기 필드가 0 이라 조용히 빈 본문이 된다.
        let zip = stored_zip("X", b"hello", 0x0008);
        assert!(unzip_first_entry(&zip).is_err());
    }

    #[test]
    fn rejects_truncated_body() {
        let mut zip = stored_zip("X", b"hello", 0);
        zip.truncate(zip.len() - 2);
        assert!(unzip_first_entry(&zip).is_err());
    }

    #[test]
    fn rejects_non_zip() {
        assert!(unzip_first_entry(b"not a zip at all, really not").is_err());
    }

    fn sample(n: usize) -> Vec<Symbol> {
        (0..n)
            .map(|i| Symbol {
                code: format!("{i:06}"),
                name: format!("종목{i}"),
                market: "KOSPI".to_string(),
            })
            .collect()
    }

    #[test]
    fn guard_record_floor_uses_ceil_boundary() {
        let fixture_dir = crate::test_temp::TestTempDir::new("kis_master_ceil_floor");
        let dir = fixture_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("symbols.json");
        write_json(&path, &sample(10)).expect("최초 수집");

        let key = "SYMBOL_MASTER_SANITY_MIN_RATIO";
        let previous = std::env::var(key).ok();
        std::env::set_var(key, "0.74");
        let rejected = guard_record_floor(&path, 7);
        let accepted = guard_record_floor(&path, 8);
        match previous {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        }

        assert!(rejected.is_err(), "prev=10 * 0.74 = 7.4 rounds up to 8");
        assert!(accepted.is_ok(), "8 meets the ceil floor");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_json_keeps_existing_list_when_the_new_one_collapses() {
        let fixture_dir = crate::test_temp::TestTempDir::new("kis_master_floor");
        let dir = fixture_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("symbols.json");

        write_json(&path, &sample(100)).expect("최초 수집");
        let before = std::fs::read_to_string(&path).unwrap();

        // 30% 로 쪼그라든 응답은 거부하고 기존 파일을 유지한다.
        assert!(write_json(&path, &sample(30)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

        // 빈 응답도 거부한다.
        assert!(write_json(&path, &[]).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

        // 정상 범위의 변동은 받아들인다.
        write_json(&path, &sample(98)).expect("정상 변동");
        assert_eq!(
            serde_json::from_str::<Vec<Symbol>>(&std::fs::read_to_string(&path).unwrap())
                .unwrap()
                .len(),
            98
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod uncover_d4_tests {
    use super::*;
    #[test]
    fn uncover_d4_catalog_absence_and_actual_read_errors_are_distinct() {
        let root_dir = crate::test_temp::TestTempDir::new("uncover-d4");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let read=||point_in_time_membership_evidence(root.to_str().unwrap(),&["005930".into()],"2026-01-02","2026-01-03","warn");
        assert!(read().is_ok());
        let path=root.join("shared/catalog/kr/symbols.json");std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path,"broken").unwrap();
        let error=format!("{:#}",read().unwrap_err());assert!(error.contains("parse") && error.contains("symbols.json"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(),"broken");
        std::fs::remove_file(&path).unwrap();std::fs::create_dir(&path).unwrap();
        let error=format!("{:#}",read().unwrap_err());assert!(error.contains("read") && error.contains("symbols.json"));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod us_membership_tests {
    use super::*;
    use crate::us_ticker_identity::identity_map::{
        AttributionGrade, ConflictState, IdentityRecord, ValidityBasis,
    };
    use crate::us_ticker_identity::tests::TempRoot;
    use crate::us_ticker_identity::{coords, IdentityMapStore};

    fn proven(symbol: &str, from: Option<&str>, to: Option<&str>) -> IdentityRecord {
        let mut record = IdentityRecord::new(symbol, "NAS", None, None, None, 1).unwrap();
        record.validity_basis = ValidityBasis::RegistryOverride;
        record.grade = AttributionGrade::FinalProven;
        record.evidence_urls = vec!["https://example.com/evidence".into()];
        record.valid_from = from.map(|d| d.parse().unwrap());
        record.valid_to = to.map(|d| d.parse().unwrap());
        record
    }

    fn seeded_root(records: Vec<IdentityRecord>) -> (TempRoot, String) {
        let root = TempRoot::new();
        let data_root = root.0.to_string_lossy().to_string();
        let store = IdentityMapStore::new(&coords::identity_dir(&data_root));
        std::fs::create_dir_all(coords::identity_dir(&data_root)).unwrap();
        store.initialize_from_registry().unwrap();
        for record in records {
            store.register(record).unwrap();
        }
        (root, data_root)
    }

    fn one(root: &str, symbol: &str, mode: &str) -> Vec<PointInTimeMembershipEvidence> {
        us_point_in_time_membership_evidence(root, &[symbol.to_string()], "2024-01-02", "2024-12-31", mode)
            .unwrap()
    }

    #[test]
    fn us_statuses_follow_identity_map() {
        let mut conflicted = proven("ZZCF", None, None);
        conflicted.conflict_state = ConflictState::SameCikSecurityAmbiguous;
        let (_root, dr) = seeded_root(vec![
            proven("ZZOK", None, None),
            proven("ZZEND", Some("2020-01-01"), Some("2024-06-30")),
            proven("ZZLATE", Some("2024-03-01"), None),
            proven("ZZOLD", Some("2020-01-01"), Some("2023-06-30")),
            IdentityRecord::new("ZZPRV", "NAS", None, None, None, 1).unwrap(),
            conflicted,
        ]);
        let v = one(&dr, "zzok", "warn");
        assert_eq!(v[0].status, "verified");
        assert_eq!(v[0].source.as_deref(), Some("us_ticker_identity"));
        let t = one(&dr, "ZZEND", "strict");
        assert_eq!(t[0].status, "verified_terminal");
        assert_eq!(t[0].terminal_position_policy.as_deref(), Some("liquidate_at_last_observed_close"));
        assert_eq!(t[0].last_observed_date.as_deref(), Some("2024-06-30"));
        let old = one(&dr, "ZZOLD", "warn");
        assert_eq!(old[0].status, "unknown_or_inactive");
        assert!(old[0].terminal_position_policy.is_none());
        assert_eq!(one(&dr, "ZZLATE", "warn")[0].status, "pre_listing_window");
        assert_eq!(one(&dr, "ZZNONE", "warn")[0].status, "symbol_unobserved");
        assert_eq!(one(&dr, "ZZPRV", "warn")[0].status, "unverified");
        assert_eq!(one(&dr, "ZZCF", "warn")[0].status, "unverified");
        assert!(one(&dr, "ZZOK", "off").is_empty());
        assert!(!one(&dr, "ZZNONE", "warn")[0].reason.contains("symbol-lifecycle"));
    }

    #[test]
    fn us_never_opens_kr_ledgers_and_corrupt_us_map_is_an_error() {
        let (_root, dr) = seeded_root(vec![proven("ZZOK", None, None)]);
        let kr = Path::new(&dr);
        std::fs::create_dir_all(kr.join("shared/catalog/kr")).unwrap();
        std::fs::write(domestic_lifecycle_ledger_path(&dr), "{broken").unwrap();
        std::fs::create_dir_all(kr.join("operations/repair-ledger")).unwrap();
        std::fs::write(kr.join("operations/repair-ledger/krx-official-membership.json"), "{broken").unwrap();
        std::fs::create_dir_all(kr.join("shared/catalog/kr")).unwrap();
        std::fs::write(kr.join("shared/catalog/kr/symbols.json"), "{broken").unwrap();
        let symbols = ["ZZOK".to_string()];
        let us = crate::backtest_api::membership_evidence_for_market(true, &dr, &symbols, "2024-01-02", "2024-12-31", "warn").unwrap();
        assert_eq!(us[0].status, "verified");
        // control: the KR path does read those files and fails on them
        assert!(crate::backtest_api::membership_evidence_for_market(false, &dr, &symbols, "2024-01-02", "2024-12-31", "warn").is_err());
        std::fs::write(coords::identity_dir(&dr).join("identity-map.json"), "{broken").unwrap();
        assert!(us_point_in_time_membership_evidence(&dr, &symbols, "2024-01-02", "2024-12-31", "warn").is_err());
    }

    #[test]
    fn us_missing_map_is_unverified() {
        let root = TempRoot::new();
        let dr = root.0.to_string_lossy().to_string();
        assert_eq!(one(&dr, "AAPL", "warn")[0].status, "unverified");
    }
}

pub(crate) struct LoadedSymbols {
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) proof_id: String,
}

/// Checked loader used by the incremental updater. Missing, unreadable, malformed,
/// and empty masters all block the scope before the first provider call.
pub(crate) fn load_symbols_checked(data_root: &str) -> Result<LoadedSymbols> {
    let path = Path::new(data_root).join("shared/catalog/kr/symbols.json");
    let bytes = std::fs::read(&path).with_context(|| format!("read {}", path.display()))?;
    let symbols = serde_json::from_slice::<Vec<Symbol>>(&bytes)
        .with_context(|| format!("parse {}", path.display()))?;
    if symbols.is_empty() {
        return Err(anyhow::anyhow!("domestic symbol master contains zero symbols"));
    }
    Ok(LoadedSymbols {
        symbols,
        proof_id: crate::util::sha256_hex(&bytes),
    })
}

/// Compatibility projection for read/backfill consumers. The incremental updater
/// uses [`load_symbols_checked`] and therefore never turns this fallback into a
/// successful zero-task campaign.
pub(crate) fn load_symbols(data_root: &str) -> Vec<Symbol> {
    load_symbols_checked(data_root)
        .map(|loaded| loaded.symbols)
        .unwrap_or_default()
}
