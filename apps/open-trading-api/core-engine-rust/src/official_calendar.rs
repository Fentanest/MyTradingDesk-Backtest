//! Native replay of C1's published schedules, never observed trades or candle
//! completeness. The private admission marker is lost on deserialization.
pub mod import;

use crate::{
    calendar_contract::{self, hash, Contract, Window},
    data_integrity_ledger::{
        self as ledger, CalendarProof, CalendarState, MarketCalendarEntry, MarketCalendarLedger,
    },
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use ledger::replay_cache::read;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[cfg(test)]
static READINESS_COMPUTATIONS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, usize>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

#[cfg(test)]
pub(crate) fn readiness_computations(root: &Path) -> usize {
    READINESS_COMPUTATIONS
        .lock()
        .ok()
        .and_then(|counts| counts.get(root).copied())
        .unwrap_or(0)
}

pub fn canonical(v: &Value) -> Vec<u8> {
    let mut b = serde_json::to_vec(v).expect("JSON value");
    b.push(b'\n');
    b
}
fn digest(v: &Value) -> String {
    crate::util::sha256_hex(&canonical(v))
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn readiness_timestamp(v: &Value) -> Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(text(v))?.with_timezone(&Utc))
}
fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn has(v: &Value, s: &str) -> bool {
    arr(v).iter().any(|x| x == s)
}
fn pattern(p: &str) -> std::sync::Arc<regex_automata::meta::Regex> {
    static PATTERNS: std::sync::LazyLock<
        std::sync::Mutex<BTreeMap<String, std::sync::Arc<regex_automata::meta::Regex>>>,
    > = std::sync::LazyLock::new(|| std::sync::Mutex::new(BTreeMap::new()));
    PATTERNS
        .lock()
        .unwrap()
        .entry(p.to_owned())
        .or_insert_with(|| {
            std::sync::Arc::new(regex_automata::meta::Regex::new(p).expect("fixed official regex"))
        })
        .clone()
}
fn matches(s: &str, p: &str) -> Vec<Vec<String>> {
    pattern(p)
        .captures_iter(s)
        .map(|c| {
            (0..c.group_len())
                .map(|i| {
                    c.get_group(i)
                        .map(|m| s[m.start..m.end].to_owned())
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect()
}
fn plain(s: &str) -> String {
    // Same tag and HTML5 character-reference rules as C1 html.unescape, including
    // an unmatched '<', missing semicolons and invalid numeric code points.
    let mut stripped = String::new();
    let mut end = 0;
    for m in pattern(r"<[^>]*>").find_iter(s) {
        stripped.push_str(&s[end..m.start()]);
        stripped.push(' ');
        end = m.end()
    }
    stripped.push_str(&s[end..]);
    static NAMED: std::sync::LazyLock<BTreeMap<String, String>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("official_calendar_html_entities.json"))
            .expect("generated HTML5 table")
    });
    let mut decoded = String::new();
    end = 0;
    for cap in
        pattern(r"&(#[0-9]+;?|#[xX][0-9a-fA-F]+;?|[^\t\n\f <&#;]{1,32};?)").captures_iter(&stripped)
    {
        let m = cap.get_group(0).unwrap();
        let group = cap.get_group(1).unwrap();
        let name = &stripped[group.start..group.end];
        decoded.push_str(&stripped[end..m.start]);
        end = m.end;
        if let Some(number) = name.strip_prefix('#') {
            let number = number.trim_end_matches(';');
            let n = if let Some(hex) = number
                .strip_prefix('x')
                .or_else(|| number.strip_prefix('X'))
            {
                u32::from_str_radix(hex, 16)
            } else {
                number.parse::<u32>()
            }
            .unwrap_or(0x110000);
            if n == 0 || (0xd800..=0xdfff).contains(&n) || n > 0x10ffff {
                decoded.push('�')
            } else if (128..=159).contains(&n) {
                let replacement = [
                    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}',
                    'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›',
                    'œ', '\u{9d}', 'ž', 'Ÿ',
                ];
                decoded.push(replacement[(n - 128) as usize]);
            } else if !(matches!(n,1..=8|11|14..=31|127)
                || (0xfdd0..=0xfdef).contains(&n)
                || n & 0xffff >= 0xfffe)
            {
                decoded.push(char::from_u32(n).unwrap())
            }
        } else if let Some(value) = NAMED.get(name) {
            decoded.push_str(value)
        } else if let Some((i, value)) = name
            .char_indices()
            .rev()
            .filter(|(i, _)| *i > 1)
            .find_map(|(i, _)| NAMED.get(&name[..i]).map(|v| (i, v)))
        {
            decoded.push_str(value);
            decoded.push_str(&name[i..])
        } else {
            decoded.push('&');
            decoded.push_str(name)
        }
    }
    decoded.push_str(&stripped[end..]);
    decoded
        .split(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
fn date(s: &str) -> Result<NaiveDate> {
    let d = NaiveDate::parse_from_str(s, "%Y%m%d")?;
    if d.format("%Y%m%d").to_string() != s {
        bail!("official date")
    };
    Ok(d)
}
fn days(start: &str, end: &str) -> Result<Vec<String>> {
    let mut d = date(start)?;
    let end = date(end)?;
    if d > end {
        bail!("official date range")
    };
    let mut out = vec![];
    while d <= end {
        out.push(d.format("%Y%m%d").to_string());
        d = d.succ_opt().context("date overflow")?
    }
    Ok(out)
}
fn krx(raw: &[u8], year: &str) -> Result<Vec<String>> {
    let doc: Value = serde_json::from_slice(raw)?;
    let rows = doc["block1"].as_array().context("KRX rows")?;
    if rows.is_empty() || rows.len() > 100 {
        bail!("KRX rows")
    };
    let mut out = BTreeSet::new();
    let mut ends = 0;
    for r in rows {
        let ds = text(&r["calnd_dd"]);
        let d = NaiveDate::parse_from_str(ds, "%Y-%m-%d")?;
        let key = d.format("%Y%m%d").to_string();
        let w = d.weekday().num_days_from_monday() as usize;
        if d.format("%Y-%m-%d").to_string() != ds
            || !key.starts_with(year)
            || w >= 5
            || !out.insert(key)
            || r["calnd_dd_dy"] != ds
            || r["dy_tp_cd"] != ["MON", "TUE", "WED", "THU", "FRI"][w]
            || text(&r["holdy_nm"]).trim().is_empty()
        {
            bail!("KRX annual row identity")
        };
        if r["holdy_nm"] == "연말휴장일" {
            ends += 1
        }
    }
    if ends != 1
        || date(&format!("{year}0101"))?
            .weekday()
            .num_days_from_monday()
            < 5
            && !out.contains(&format!("{year}0101"))
    {
        bail!("KRX annual incomplete")
    };
    Ok(out.into_iter().collect())
}
fn kasi(raw: &[u8], year: &str, publication: bool) -> Result<Value> {
    let s = std::str::from_utf8(raw)?;
    if matches(s, &format!(r#"name="search_year"[^>]*value="{year}""#)).is_empty() {
        bail!("KASI year")
    }
    if publication {
        if !s.contains(&format!("{year}년 월력요항"))
            || matches(s, r"https://(?:www\.)?gwanbo.go.kr/").is_empty()
        {
            bail!("KASI unpublished")
        };
        return Ok(json!({"year":year,"published":true}));
    }
    let tables: Vec<_> = matches(s, r"(?s)<table\b.*?</table>")
        .into_iter()
        .filter(|m| m[0].contains("대체공휴일") && m[0].contains("기독탄신일"))
        .collect();
    if tables.len() != 1 {
        bail!("KASI table")
    };
    let mut out = BTreeSet::new();
    for m in matches(&tables[0][0], r"(?s)<td[^>]*>(.*?)</td>") {
        let cell = plain(&m[1]);
        if !matches(&cell, r"^\*\s*\d+월").is_empty() {
            if !plain(s).contains("국경일이지만 공휴일 아님") {
                bail!("KASI marker")
            };
            continue;
        };
        let mut values = vec![];
        for p in matches(&cell, r"(\d+)월\s*(\d+)일") {
            let ds = format!(
                "{year}{:02}{:02}",
                p[1].parse::<u32>()?,
                p[2].parse::<u32>()?
            );
            date(&ds)?;
            values.push(ds)
        }
        if cell.contains('~') && values.len() == 2 {
            values = days(&values[0], &values[1])?
        };
        out.extend(values);
    }
    if !out.contains(&format!("{year}0101"))
        || !out.contains(&format!("{year}1225"))
        || !(15..=40).contains(&out.len())
    {
        bail!("KASI incomplete")
    };
    Ok(json!({"year":year,"holidays":out}))
}
fn semantic(raw: &[u8], parser: &str) -> Result<Vec<u8>> {
    if parser.starts_with("kasi_") {
        let (kind, year) = parser.split_once(':').context("KASI parser")?;
        return Ok(canonical(&kasi(raw, year, kind == "kasi_publication")?));
    }
    if !matches!(parser, "html" | "krx_rule" | "nxt_notice" | "nxt_list") {
        return Ok(raw.to_vec());
    };
    let s = std::str::from_utf8(raw)?;
    if matches!(parser, "html" | "krx_rule") {
        if parser == "krx_rule"
            && (!s.contains(r#"<p class="title">"#) || !s.contains("layerViewW"))
        {
            bail!("KRX law")
        };
        return Ok(plain(s).into_bytes());
    }
    if parser == "nxt_notice" {
        let titles = matches(s, r#"(?s)<h2 class="tit[^>]*>(.*?)</h2>"#);
        let bodies = matches(
            s,
            r#"(?s)<div class="board-bx" id="conDiv">(.*?)<!-- E : 관리자"#,
        );
        let title = titles.first().context("NXT title")?;
        let body = bodies.first().context("NXT body")?;
        let images: Vec<_> = matches(&body[1], r#"<img[^>]*src="([^"]+)""#)
            .into_iter()
            .map(|m| m[1].clone())
            .collect();
        let attachments: Vec<_> = matches(s, r"gfn_fileDown\('([^']+)','([^']+)'")
            .into_iter()
            .map(|m| vec![m[1].clone(), m[2].clone()])
            .collect();
        return Ok(canonical(
            &json!({"title":plain(&title[1]),"text":plain(&body[1]),"images":images,"attachments":attachments}),
        ));
    }
    let totals = matches(s, r"총\s*<strong>(\d+)</strong>건");
    let total = totals.first().context("NXT total")?[1].parse::<u32>()?;
    let ids: Vec<_> = matches(s, r#"data-nttNo="(\d+)""#)
        .into_iter()
        .map(|m| m[1].clone())
        .collect();
    if ids.is_empty() || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
        bail!("NXT list duplicate")
    };
    let mut titles = BTreeMap::new();
    for m in matches(s, r#"(?s)<a\b[^>]*data-nttNo="(\d+)"[^>]*>(.*?)</a>"#) {
        let t = matches(&m[2], r#"(?s)<strong[^>]*class="tit"[^>]*>(.*?)</strong>"#);
        titles.insert(
            m[1].clone(),
            plain(&t.first().context("NXT list title")?[1]),
        );
    }
    Ok(canonical(&json!({"total":total,"ids":ids,"titles":titles})))
}
fn scopes(c: &Value, id: &str) -> Value {
    let mut out = vec![];
    for venue in ["krx", "nxt"] {
        let v = &c["venues"][venue];
        if let Some(annual) = v["annual"].as_object() {
            for (year, a) in annual {
                if has(&a["sources"], id) {
                    out.push(json!({"start":format!("{year}0101"),"end":format!("{year}1231"),"axis":"date"}))
                }
            }
        };
        for (group, key, axis) in [
            ("rules", "date_sources", "date"),
            ("schedules", "sources", "schedule"),
        ] {
            for r in arr(&v[group]) {
                if has(&r[key], id) {
                    out.push(json!({"start":r["start"],"end":r["end"],"axis":axis}))
                }
            }
        }
        for n in arr(&v["notices"]) {
            if has(&n["sources"], id) {
                out.push(json!({"start":n["date"],"end":n["date"],"axis":"date"}))
            }
        }
    }
    json!(out)
}
fn affects(f: &Value, venue: &str, day: &str, axis: &str) -> bool {
    if f["kind"] != "semantic" || f["venue"] != venue {
        return false;
    };
    let fallback = vec![f.clone()];
    let scopes = f["scopes"].as_array().unwrap_or(&fallback);
    scopes
        .iter()
        .any(|s| s["axis"] == axis && text(&s["start"]) <= day && day <= text(&s["end"]))
}
fn entry(
    day: &str,
    venue: &str,
    c: &Value,
    sources: &Value,
    failures: &Value,
    holidays: &BTreeMap<String, Vec<String>>,
) -> Result<Value> {
    let v = &c["venues"][venue];
    let unknown = |reason: &str| json!({"venue":venue,"date":day,"state":"unverified","windows":[],"reason":reason,"proof":null});
    let fail = failures.as_object().context("official failures")?;
    if fail.values().any(|f| affects(f, venue, day, "date")) {
        return Ok(unknown("source_review_pending"));
    };
    if venue == "nxt" && day < text(&v["launch"]) {
        return Ok(unknown("not_launched"));
    };
    let year = &day[..4];
    let annual = &v["annual"][year];
    let rule = arr(&v["rules"])
        .iter()
        .find(|r| text(&r["start"]) <= day && day <= text(&r["end"]));
    let notices: Vec<_> = arr(&v["notices"])
        .iter()
        .filter(|n| n["date"] == day)
        .collect();
    let mut deps = vec![];
    let (mut state, mut kind) = ("unverified", "official_schedule_v1");
    let mut windows = json!([]);
    let d = date(day)?;
    if !annual.is_null() {
        deps.extend_from_slice(arr(&annual["sources"]));
        if venue == "krx" {
            if holidays
                .get(year)
                .is_some_and(|h| h.iter().any(|s| s == day))
            {
                (state, kind) = ("confirmed_closed", "official_explicit_v1")
            } else if let Some(r) = rule {
                deps.extend_from_slice(arr(&r["date_sources"]));
                state = if d.weekday().num_days_from_monday() >= 5 {
                    "rule_projected_closed"
                } else {
                    "rule_projected_open"
                }
            }
        } else if let Some(r) = rule {
            deps.extend_from_slice(arr(&r["date_sources"]));
            let mut end = date(&format!("{year}1231"))?;
            loop {
                let ds = end.format("%Y%m%d").to_string();
                let closed = has(&annual["holidays"], &ds)
                    || arr(&v["notices"])
                        .iter()
                        .any(|n| n["date"] == ds && text(&n["state"]).ends_with("closed"));
                if end.weekday().num_days_from_monday() < 5 && !closed {
                    break;
                };
                if ds == format!("{year}1231")
                    && end.weekday().num_days_from_monday() < 5
                    && !has(&annual["holidays"], &ds)
                {
                    break;
                };
                end = end.pred_opt().context("year end")?
            }
            let year_end = end.format("%Y%m%d").to_string();
            if day == year_end && !day.ends_with("1231") {
                for n in arr(&v["notices"]) {
                    if year_end.as_str() < text(&n["date"])
                        && text(&n["date"]) <= format!("{year}1231").as_str()
                    {
                        deps.extend_from_slice(arr(&n["sources"]))
                    }
                }
            };
            state = if has(&annual["holidays"], day)
                || d.weekday().num_days_from_monday() >= 5
                || r["labor_day"] == true && day.ends_with("0501")
                || day == year_end
            {
                "rule_projected_closed"
            } else {
                "rule_projected_open"
            }
        }
    }
    if !notices.is_empty() {
        for n in &notices {
            deps.extend_from_slice(arr(&n["sources"]));
            if n["state"] != notices[0]["state"] || n["windows"] != notices[0]["windows"] {
                return Ok(unknown("official_conflict"));
            }
        }
        if state.ends_with("closed") && notices[0]["state"] == "confirmed_open" {
            return Ok(unknown("official_conflict"));
        };
        state = text(&notices[0]["state"]);
        windows = notices[0]["windows"].clone();
        kind = "official_explicit_v1"
    }
    if state == "unverified" {
        return Ok(unknown("outside_evidence"));
    };
    if kind == "official_schedule_v1" && state.ends_with("open") {
        if let Some(clock) = arr(&v["schedules"])
            .iter()
            .find(|r| text(&r["start"]) <= day && day <= text(&r["end"]))
        {
            deps.extend_from_slice(arr(&clock["sources"]));
            windows = clock["windows"].clone()
        }
    }
    let mut reason = "published_schedule";
    for b in arr(&c["review_pending"]) {
        if b["venue"] == venue && text(&b["start"]) <= day && day <= text(&b["end"]) {
            if b["axis"] == "date" {
                return Ok(unknown(text(&b["reason"])));
            };
            if state.ends_with("open") {
                windows = json!([]);
                reason = text(&b["reason"])
            }
        }
    }
    let bad: BTreeSet<_> = fail
        .iter()
        .filter(|(_, f)| affects(f, venue, day, "schedule"))
        .map(|(id, _)| id.as_str())
        .collect();
    if !bad.is_empty() && state.ends_with("open") {
        windows = json!([]);
        reason = "schedule_source_review_pending";
        deps.retain(|id| !bad.contains(text(id)))
    }
    let ids: BTreeSet<_> = deps.iter().map(text).collect();
    if ids.iter().any(|id| sources[*id].is_null()) {
        return Ok(unknown("source_missing"));
    };
    let verified = ids
        .iter()
        .map(|id| text(&sources[*id]["verified_at"]))
        .min()
        .context("official dependencies")?;
    let proof = json!({"kind":kind,"evidence_scope":"published_schedule","venue":venue,"date":day,"year":year,"source_ids":ids,"last_verified_at":verified,"rule_edition":rule.map(|r|r["id"].clone()),"schedule_revision":digest(&windows)});
    let mut row = json!({"venue":venue,"date":day,"state":state,"windows":windows,"reason":reason,"proof":proof});
    row["proof"]["proof_sha256"] = json!(digest(&row));
    Ok(row)
}
fn coverage(entries: &[Value]) -> Result<Value> {
    let mut out = json!({});
    for venue in ["krx", "nxt"] {
        for axis in ["date", "schedule"] {
            let mut ranges: Vec<Value> = vec![];
            for r in entries {
                if r["venue"] != venue
                    || r["state"] == "unverified"
                    || axis == "schedule"
                        && arr(&r["windows"]).is_empty()
                        && !text(&r["state"]).ends_with("closed")
                {
                    continue;
                };
                let day = text(&r["date"]);
                if let Some(last) = ranges.last_mut() {
                    if date(text(&last["end"]))?.succ_opt() == Some(date(day)?) {
                        last["end"] = json!(day);
                        continue;
                    }
                };
                ranges.push(json!({"start":day,"end":day}))
            }
            out[venue][axis] = json!(ranges)
        }
    }
    Ok(out)
}

pub struct OfficialCalendar {
    pub doc: Value,
    pub entries: BTreeMap<(String, String), Value>,
    status: Value,
    local_failures: Value,
}
impl OfficialCalendar {
    pub fn load(root: &Path) -> Result<Self> {
        let dir = calendar_contract::contract_dir();
        let raw = read(root.join("nxt-archiver/official-calendar.json"))?;
        if raw.len() as u64 > calendar_contract::MAX_MARKET_BYTES {
            bail!("official byte cap")
        };
        let mut doc: Value = serde_json::from_slice(&raw)?;
        let identity = doc
            .as_object_mut()
            .context("official object")?
            .remove("generation_sha256")
            .context("official identity")?;
        if doc.as_object().unwrap().len() != 14
            || identity != digest(&doc)
            || doc["schema_version"] != 1
            || doc["timezone"] != "Asia/Seoul"
        {
            bail!("official generation identity")
        };
        for key in [
            "catalog",
            "catalog_sha256",
            "contract_sha256",
            "coverage",
            "entries",
            "failures",
            "generated_at",
            "producer_revision",
            "review_pending",
            "schedule_contract_sha256",
            "schema_sha256",
            "schema_version",
            "sources",
            "timezone",
        ] {
            if doc.get(key).is_none() {
                bail!("official envelope field missing: {key}")
            }
        }
        doc["generation_sha256"] = identity;
        for (field, file) in [
            ("contract_sha256", "candle-slot-contract.json"),
            ("schedule_contract_sha256", "domestic-session-contract.json"),
            ("schema_sha256", "official-calendar-v1.schema.json"),
        ] {
            if doc[field] != hash(&read(dir.join(file))?) {
                bail!("official contract {field}")
            }
        }
        let package = dir.join("fixtures/official-calendar");
        let approved: Value = serde_json::from_slice(&read(package.join("catalog.json"))?)?;
        let c = &doc["catalog"];
        let mut known = c.clone();
        for venue in ["krx", "nxt"] {
            if !known["venues"][venue].is_object() {
                bail!("official catalog")
            };
            known["venues"][venue]["annual"] = approved["venues"][venue]["annual"].clone()
        }
        if known != approved
            || doc["catalog_sha256"] != digest(c)
            || doc["review_pending"] != c["review_pending"]
        {
            bail!("unreviewed official catalog")
        }
        let manifest: Value = serde_json::from_slice(&read(package.join("source-manifest.json"))?)?;
        let specs: BTreeMap<_, _> = arr(&manifest["assets"])
            .iter()
            .map(|s| (text(&s["id"]), s))
            .collect();
        let sources = &doc["sources"];
        let mut effective_failures = doc["failures"].clone();
        let mut local_failures = json!({});
        let mut holidays = BTreeMap::new();
        let mut raws = BTreeMap::new();
        for (id, s) in sources.as_object().context("official sources")? {
            if s["id"] != *id {
                bail!("official source key")
            };
            let quarantine = effective_failures[id]["reason"] == "raw_integrity";
            let scope = &s["scope"];
            if quarantine {
                let f = &effective_failures[id];
                let start = scope["start"].as_str().unwrap_or("20250101");
                let end = scope["end"].as_str().unwrap_or("99991231");
                let axis = if scope["kind"] == "time_rule" {
                    "schedule"
                } else {
                    "date"
                };
                if f["kind"] != "semantic"
                    || f["venue"] != scope["venue"]
                    || f["start"] != start
                    || f["end"] != end
                    || f["axis"] != axis
                    || f["scopes"] != scopes(c, id)
                {
                    bail!("official quarantine scope")
                }
            }
            if let Some(y) = id.strip_prefix("krx-annual-") {
                if matches(y, r"^20\d{2}$").is_empty() {
                    bail!("official year")
                };
                let url = "https://open.krx.co.kr/contents/OPN/99/OPN99000001.jspx";
                let req = json!({"method":"POST","url":url,"body":{"search_bas_yy":y,"gridTp":"KRX","pagePath":"/contents/MKD/01/0110/01100305/MKD01100305.jsp"}});
                if s["url"] != url
                    || s["parser"] != "bytes"
                    || s["request"] != req
                    || *scope
                        != json!({"venue":"krx","start":format!("{y}0101"),"end":format!("{y}1231")})
                {
                    bail!("KRX source binding")
                }
            } else if id.starts_with("kasi-annual-") || id.starts_with("kasi-publication-") {
                let y = &id[id.len() - 4..];
                if matches(y, r"^20\d{2}$").is_empty() {
                    bail!("KASI year")
                };
                let (page, parser) = if id.contains("publication") {
                    ("almanac", "kasi_publication:")
                } else {
                    ("calendarData", "kasi_annual:")
                };
                let url = format!("https://astro.kasi.re.kr/kor/life/post/{page}?search_year={y}");
                if s["url"] != url
                    || s["parser"] != format!("{parser}{y}")
                    || s["request"] != json!({"method":"GET","url":url,"body":{}})
                    || *scope
                        != json!({"venue":"nxt","start":format!("{y}0101"),"end":format!("{y}1231")})
                {
                    bail!("KASI source binding")
                }
            } else {
                let spec = specs
                    .get(id.as_str())
                    .context("unreviewed official source")?;
                for key in ["request", "scope", "parser", "semantic_sha256"] {
                    if s[key] != spec[key] {
                        bail!("official source {key}")
                    }
                }
            }
            if quarantine {
                continue;
            };
            let h = text(&s["raw_sha256"]);
            if matches(h, r"^[0-9a-f]{64}$").is_empty() {
                bail!("official raw identity")
            };
            let raw = match read(root.join(format!("nxt-archiver/calendar-raw/{h}.json"))) {
                Ok(raw) if hash(&raw) == h => raw,
                _ => {
                    let f = json!({"kind":"semantic","venue":scope["venue"],"start":scope["start"].as_str().unwrap_or("20250101"),"end":scope["end"].as_str().unwrap_or("99991231"),"axis":if scope["kind"]=="time_rule" {"schedule"}else{"date"},"scopes":scopes(c,id),"reason":"raw_integrity"});
                    effective_failures[id] = f.clone();
                    local_failures[id] = f;
                    continue;
                }
            };
            if hash(&semantic(&raw, text(&s["parser"]))?) != s["semantic_sha256"]
                || digest(&s["request"]) != s["request_sha256"]
            {
                bail!("official semantic/request {id}")
            };
            if let Some(y) = id.strip_prefix("krx-annual-") {
                holidays.insert(y.to_string(), krx(&raw, y)?);
            };
            raws.insert(id.clone(), raw);
        }
        for (y, a) in c["venues"]["krx"]["annual"]
            .as_object()
            .context("KRX annual")?
        {
            if *a != json!({"sources":[format!("krx-annual-{y}")]}) {
                bail!("KRX annual binding")
            }
        }
        for (y, a) in c["venues"]["nxt"]["annual"]
            .as_object()
            .context("NXT annual")?
        {
            let mut ids = vec![format!("kasi-annual-{y}"), format!("kasi-publication-{y}")];
            if y.as_str() < "2026" {
                ids.push("law2023-body.html".into())
            } else if y == "2026" {
                ids.extend(["law2023-body.html".into(), "law-body.html".into()])
            } else {
                ids.push("law-body.html".into())
            };
            if a["sources"] != json!(ids) {
                bail!("NXT annual binding")
            };
            for (i, id) in ids[..2].iter().enumerate() {
                if effective_failures[id]["reason"] == "raw_integrity" {
                    continue;
                };
                let parsed = kasi(raws.get(id).context("KASI source missing")?, y, i == 1)?;
                if i == 0 && a["holidays"] != parsed["holidays"] {
                    bail!("NXT annual extraction")
                }
            }
        }
        let mut entries = vec![];
        let mut index = BTreeMap::new();
        for venue in ["krx", "nxt"] {
            for y in c["venues"][venue]["annual"]
                .as_object()
                .context("official annual")?
                .keys()
            {
                if matches(y, r"^20\d{2}$").is_empty() {
                    bail!("official annual year")
                };
                for d in days(&format!("{y}0101"), &format!("{y}1231"))? {
                    let r = entry(&d, venue, c, sources, &effective_failures, &holidays)?;
                    index.insert((venue.into(), d), r.clone());
                    entries.push(r)
                }
            }
        }
        let published = doc["entries"].as_array().context("official entries")?;
        if published.len() != entries.len() || doc["coverage"] != coverage(published)? {
            bail!("official entry/coverage mismatch")
        }
        for (r, old) in entries.iter().zip(published) {
            let affected = local_failures.as_object().unwrap().values().any(|f| {
                affects(f, text(&r["venue"]), text(&r["date"]), "date")
                    || affects(f, text(&r["venue"]), text(&r["date"]), "schedule")
            });
            if r["venue"] != old["venue"] || r["date"] != old["date"] || !affected && r != old {
                bail!("official entry mismatch")
            }
        }
        let status = read(root.join("nxt-archiver/official-calendar-status.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(json!({}));
        Ok(Self {
            doc,
            entries: index,
            status,
            local_failures,
        })
    }
    pub fn decision(&self, venue: &str, day: &str, now: DateTime<Utc>) -> Value {
        let mut failures = json!({});
        for (id, f) in self.local_failures.as_object().unwrap() {
            if f["venue"] == venue {
                failures[id] = f.clone()
            }
        }
        if let Some(fs) = self.doc["failures"].as_object() {
            for (id, f) in fs {
                if f["venue"] == venue {
                    failures[id] = f.clone()
                }
            }
        };
        if self.status["generation_sha256"] == self.doc["generation_sha256"] {
            if let Some(fs) = self.status["sources"].as_object() {
                for (id, f) in fs {
                    if f["venue"] == venue && f["state"] != "verified" {
                        failures[id] = f.clone()
                    }
                }
            }
        };
        let empty = json!({});
        let r = self
            .entries
            .get(&(venue.into(), day.into()))
            .unwrap_or(&empty);
        let mut out = json!({"as_of":null,"age_seconds":null,"stale":false,"degraded":!failures.as_object().unwrap().is_empty(),"failures":failures,"date_admissible":false,"schedule_admissible":false,"reason":r["reason"].as_str().unwrap_or("outside_evidence")});
        let p = &r["proof"];
        if p.is_null() {
            return out;
        };
        let Ok(at) = DateTime::parse_from_rfc3339(text(&p["last_verified_at"])) else {
            out["reason"] = json!("verification_time_invalid");
            return out;
        };
        let age = (now - at.with_timezone(&Utc)).num_seconds();
        out["as_of"] = p["last_verified_at"].clone();
        out["age_seconds"] = json!(age);
        out["stale"] = json!(age > 86400);
        out["degraded"] = json!(out["degraded"] == true || age > 86400);
        if now < at {
            out["reason"] = json!("verification_in_future");
            return out;
        };
        out["date_admissible"] = json!(true);
        out["schedule_admissible"] =
            json!(!arr(&r["windows"]).is_empty() || text(&r["state"]).ends_with("closed"));
        out
    }
    pub fn ledger_entry(
        &self,
        venue: &str,
        day: &str,
        now: DateTime<Utc>,
    ) -> Result<MarketCalendarEntry> {
        let r = self
            .entries
            .get(&(venue.into(), day.into()))
            .context("official date absent")?;
        let admissible = self.decision(venue, day, now)["date_admissible"] == true;
        let mut p = CalendarProof {
            official: Some(OfficialEvidence {
                generation_sha256: text(&self.doc["generation_sha256"]).into(),
                entry: r.clone(),
                observed: None,
                verified: admissible,
                health_failures: self.decision(venue, day, now)["failures"].clone(),
            }),
            proof_id: String::new(),
            kind: "official_schedule_v1".into(),
            provider_record_refs: vec![],
            raw_response_refs: vec![],
            request_hashes: vec![],
            response_hashes: vec![],
            end_proofs: vec![],
            source_refs: vec![],
            source_row_hashes: vec![],
        };
        let state = if admissible {
            p.kind = text(&r["proof"]["kind"]).into();
            p.proof_id = text(&r["proof"]["proof_sha256"]).into();
            serde_json::from_value(r["state"].clone())?
        } else {
            CalendarState::Unverified
        };
        Ok(MarketCalendarEntry {
            basis: state.basis().into(),
            market: "kr".into(),
            venue: venue.into(),
            date: day.into(),
            state,
            source: "official:published_schedule".into(),
            proof: p,
            boundary_overrides: None,
            holiday_observation: None,
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct OfficialEvidence {
    pub generation_sha256: String,
    pub entry: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed: Option<Box<MarketCalendarEntry>>,
    #[serde(skip)]
    verified: bool,
    #[serde(skip)]
    health_failures: Value,
}
pub fn admitted(e: &MarketCalendarEntry) -> bool {
    if import::tagged(e) { return import::admitted_at(e, Utc::now()); }
    e.proof.official.as_ref().is_some_and(|p| {
        p.verified
            && DateTime::parse_from_rfc3339(text(&p.entry["proof"]["last_verified_at"]))
                .is_ok_and(|at| at <= Utc::now())
    }) && e.state != CalendarState::Unverified
}
pub fn tagged(e: &MarketCalendarEntry) -> bool {
    e.proof.official.is_some()
        || e.source.starts_with("official:")
        || e.proof.kind.starts_with("official_")
}

// A clean published copy may cross generations, but its old proof only checks
// stored format. Authority and the entire returned entry come from current raw.
// Same-generation mismatches and every retained observation still replay.
fn generation_refreshable(e: &MarketCalendarEntry, current: &MarketCalendarEntry) -> Result<bool> {
    let Some(o) = e.proof.official.as_ref() else {
        return Ok(false);
    };
    if o.observed.is_some()
        || e.source != "official:published_schedule"
        || !admitted(current)
        || o.generation_sha256 == current.proof.official.as_ref().unwrap().generation_sha256
        || o.generation_sha256.len() != 64
        || !o
            .generation_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Ok(false);
    }
    let mut r = o.entry.clone();
    let p = &r["proof"];
    if !p.is_object()
        || r["venue"] != e.venue
        || r["date"] != e.date
        || r["state"] != serde_json::to_value(e.state)?
        || p["venue"] != e.venue
        || p["date"] != e.date
        || p["evidence_scope"] != "published_schedule"
        || p["schedule_revision"] != digest(&r["windows"])
    {
        return Ok(false);
    }
    let kind = match e.state {
        CalendarState::ConfirmedOpen | CalendarState::ConfirmedClosed => "official_explicit_v1",
        CalendarState::RuleProjectedOpen | CalendarState::RuleProjectedClosed => {
            "official_schedule_v1"
        }
        CalendarState::Unverified => return Ok(false),
    };
    let proof_id = p["proof_sha256"].clone();
    if p["kind"] != kind {
        return Ok(false);
    }
    r["proof"].as_object_mut().unwrap().remove("proof_sha256");
    if proof_id != digest(&r) {
        return Ok(false);
    }
    let mut previous = current.clone();
    previous.state = e.state;
    previous.basis = e.state.basis().into();
    previous.proof.kind = kind.into();
    previous.proof.proof_id = text(&proof_id).into();
    previous.proof.official = Some(o.clone());
    Ok(serde_json::to_value(e)? == serde_json::to_value(previous)?)
}

pub fn binding(root: &Path) -> Result<Value> {
    let b: Value =
        serde_json::from_slice(&read(root.join("shared/market-calendar/nxt-cutover.json"))?)?;
    let rev = calendar_contract::revision();
    if b["schema_version"] != 4
        || b["mode"] != "official"
        || rev.is_empty()
        || rev == "unversioned"
        || b["reader_revisions"]["rust"] != rev
        || b["reader_revisions"]["go"] != rev
        || b["producer_revision"] != rev
        || text(&b["verified_at"]).is_empty()
    {
        bail!("official reader revision")
    };
    for (field, file) in [
        ("candle_slot_contract_sha256", "candle-slot-contract.json"),
        ("schedule_contract_sha256", "domestic-session-contract.json"),
        ("official_schema_sha256", "official-calendar-v1.schema.json"),
    ] {
        if b[field] != hash(&read(calendar_contract::contract_dir().join(file))?) {
            bail!("official binding contract")
        }
    }
    Ok(b)
}
pub fn replay(root: &Path, l: &mut ledger::MarketCalendarLedger) -> Result<()> {
    import::replay(root, l)?;
    let stop = || root.to_str().is_some_and(crate::candle_store::collection_gate::is_shutting_down);
    let had_tagged = l.entries.iter().any(|e| tagged(e) && !import::tagged(e));
    let requested = if l.entries.iter().any(|e| e.market == "kr") {
        read(root.join("shared/market-calendar/nxt-cutover.json"))
            .ok()
            .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
            .is_some_and(|b| b["schema_version"] == 4 || b["mode"] == "official")
    } else {
        false
    };
    let c = OfficialCalendar::load(root);
    let b = binding(root);
    for (index, e) in l.entries.iter_mut().enumerate() {
        if index % 64 == 0 && stop() {
            return Err(crate::candle_store::collection_gate::ShuttingDown.into());
        }
        if requested && e.market == "kr" && !tagged(e) {
            if let Some(mut want) = c
                .as_ref()
                .ok()
                .filter(|c| {
                    b.as_ref()
                        .is_ok_and(|b| b["producer_revision"] == c.doc["producer_revision"])
                })
                .and_then(|c| c.ledger_entry(&e.venue, &e.date, Utc::now()).ok())
            {
                reconcile_observed(&mut want, e);
                *e = want;
                continue;
            }
            e.state = CalendarState::Unverified;
            e.basis = "unverified".into();
            e.proof.proof_id.clear();
            e.boundary_overrides = None;
        }
    }
    if !had_tagged {
        return Ok(());
    };
    for (index, e) in l.entries.iter_mut().enumerate() {
        if index % 64 == 0 && stop() {
            return Err(crate::candle_store::collection_gate::ShuttingDown.into());
        }
        if !tagged(e) || import::tagged(e) {
            continue;
        };
        let expected = c
            .as_ref()
            .ok()
            .filter(|c| {
                l.schema_version == 3
                    && b.as_ref()
                        .is_ok_and(|b| b["producer_revision"] == c.doc["producer_revision"])
            })
            .and_then(|c| c.ledger_entry(&e.venue, &e.date, Utc::now()).ok());
        if let Some(mut want) = expected {
            if generation_refreshable(e, &want)? {
                *e = want;
                continue;
            }
            if let Some(o) = e.proof.official.as_ref().and_then(|p| p.observed.as_ref()) {
                // A matching observation is auxiliary metadata. Only an actual
                // conflict requires replay; never certify missing auxiliary raw.
                if tagged(o) || observation_conflict(&want, o) {
                    let checked = ledger::replay_official_observation(root, o, &l.writer_revision);
                    if checked
                        .as_ref()
                        .ok()
                        .and_then(|v| serde_json::to_value(v).ok())
                        != serde_json::to_value(o).ok()
                    {
                        e.state = CalendarState::Unverified;
                        e.basis = "unverified".into();
                        e.proof.official = None;
                        e.source = "official:invalid-observation".into();
                        continue;
                    }
                }
                want.proof.official.as_mut().unwrap().observed = Some(o.clone());
                reconcile_observed(&mut want, o);
            }
            if serde_json::to_value(&*e)? == serde_json::to_value(&want)? {
                *e = want;
                continue;
            }
        };
        e.state = CalendarState::Unverified;
        e.basis = "unverified".into();
        e.boundary_overrides = None;
        e.proof.official = None;
        e.source = "official:invalid".into()
    }
    Ok(())
}

pub fn collect(
    root: &Path,
    now: DateTime<Utc>,
    entries: &mut BTreeMap<(String, String, String), MarketCalendarEntry>,
) -> Result<()> {
    if binding(root).is_err() {
        return Ok(());
    };
    let c = OfficialCalendar::load(root)?;
    if binding(root)?["producer_revision"] != c.doc["producer_revision"] {
        bail!("official producer revision")
    };
    // Read the bounded stored input, not the reader's replayed copy: replay
    // deliberately strips invalid observations, which are still unresolved here.
    let previous =
        match ledger::read_market_calendar_inputs(root.to_str().context("calendar root")?) {
            Ok(previous) => Some(previous),
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
    for (venue, day) in c.entries.keys() {
        let key = ("kr".into(), venue.clone(), day.clone());
        let mut e = c.ledger_entry(venue, day, now)?;
        if let Some(observed) = entries
            .get(&key)
            .filter(|e| e.state.is_confirmed() || e.proof.kind == "calendar_evidence_conflict")
        {
            if observation_conflict(&e, observed) {
                e.proof.official.as_mut().unwrap().observed = Some(Box::new(observed.clone()));
                reconcile_observed(&mut e, observed)
            }
        };
        entries.insert(key, e);
    }
    if let Some(previous) = previous {
        for old in &previous.entries {
            if old.market != "kr" || !tagged(old) {
                continue;
            }
            let observed = old
                .proof
                .official
                .as_ref()
                .and_then(|p| p.observed.as_deref());
            let marked =
                old.source == "official:conflict" || old.source == "official:invalid-observation";
            if !marked && observed.is_none() {
                continue;
            }
            let current = c.ledger_entry(&old.venue, &old.date, now).ok();
            let unresolved = marked
                || observed.is_some_and(|o| {
                    old.state == CalendarState::Unverified
                        || current.as_ref().is_none_or(|e| observation_conflict(e, o))
                });
            if !unresolved {
                continue;
            }
            // A retained marker is a reason to quarantine, never proof of a
            // fact. Resolve only against current official authority AND an
            // exact replay of the old observation. Missing/replaced CSV is not
            // resolution, even if a changed schedule now appears to agree.
            let resolved = observed.zip(current.as_ref()).is_some_and(|(o, e)| {
                admitted(e)
                    && o.state.is_confirmed()
                    // Date authority alone cannot resolve a retained clock
                    // conflict when the current schedule is still unknown.
                    && (o.boundary_overrides.is_none()
                        || e.proof.official.as_ref().is_some_and(|p| {
                            !arr(&p.entry["windows"]).is_empty()
                        }))
                    && (o.market.as_str(), o.venue.as_str(), o.date.as_str())
                        == (old.market.as_str(), old.venue.as_str(), old.date.as_str())
                    && !tagged(o)
                    && !observation_conflict(e, o)
                    && ledger::replay_official_observation(root, o, &previous.writer_revision)
                        .is_ok_and(|checked| checked == *o)
            });
            if !resolved {
                // Preserve the original generation and raw references for a
                // later replay; do not certify them under this generation.
                let mut retained = old.clone();
                retained.state = CalendarState::Unverified;
                retained.basis = "unverified".into();
                retained.boundary_overrides = None;
                if let Some(proof) = &mut retained.proof.official {
                    proof.verified = false;
                }
                entries.insert(
                    (old.market.clone(), old.venue.clone(), old.date.clone()),
                    retained,
                );
            }
        }
    }
    Ok(())
}
fn observation_conflict(e: &MarketCalendarEntry, o: &MarketCalendarEntry) -> bool {
    o.proof.kind == "calendar_evidence_conflict"
        || clock_conflict(e, o)
        || o.state.is_confirmed()
            && e.state != CalendarState::Unverified
            && o.state.is_open() != e.state.is_open()
}
fn reconcile_observed(e: &mut MarketCalendarEntry, o: &MarketCalendarEntry) {
    if observation_conflict(e, o) {
        e.state = CalendarState::Unverified;
        e.basis = "unverified".into();
        e.source = "official:conflict".into();
        e.proof.official.as_mut().unwrap().verified = false
    }
}
fn clock_conflict(e: &MarketCalendarEntry, o: &MarketCalendarEntry) -> bool {
    let Some(b) = &o.boundary_overrides else {
        return false;
    };
    if !e.state.is_open()
        || !o.state.is_open()
        || e.proof
            .official
            .as_ref()
            .is_none_or(|p| arr(&p.entry["windows"]).is_empty())
    {
        return false;
    }
    let compare = || -> Result<bool> {
        let c = Contract::load()?;
        ledger::validate_boundary(&c, o)?;
        let mut expected: Vec<_> = windows(e, &c)?
            .into_iter()
            .map(|w| (w.code, w.start, w.end))
            .collect();
        let mut observed = vec![];
        for w in &b.windows {
            let d = c.axes[&o.venue]
                .iter()
                .find(|d| d.code == w.window_code)
                .context("observed clock code")?;
            let mut start = calendar_contract::clock_seconds(&w.start)?;
            let mut end = calendar_contract::clock_seconds(&w.end)?;
            if d.emission == "SinglePrintAtBoundary" {
                start = if end - start == 1 { start } else { end };
                end = start + 1
            };
            observed.push((w.window_code.clone(), start, end))
        }
        expected.sort();
        observed.sort();
        Ok(expected != observed)
    };
    compare().unwrap_or(true)
}
// A schedule interval is not an emission declaration. KRX auctions keep the
// installed slot contract; NXT intervals replace only their named continuous axis.
pub fn windows(e: &MarketCalendarEntry, c: &Contract) -> Result<Vec<Window>> {
    if import::tagged(e) { return import::windows(e, c); }
    if !admitted(e) {
        bail!("official date unverified")
    };
    let p = e.proof.official.as_ref().unwrap();
    let schedule = arr(&p.entry["windows"]);
    if e.state.is_open() && schedule.is_empty() {
        bail!("official_schedule_unverified")
    };
    let mut out = vec![];
    if e.venue == "krx" {
        let regular = schedule
            .iter()
            .find(|w| w["window_code"] == "regular")
            .context("official regular window missing")?;
        let start = calendar_contract::clock_seconds(text(&regular["start"]))?;
        let end = calendar_contract::clock_seconds(text(&regular["end"]))?;
        let ordinary = &c.axes["krx"];
        let auction = ordinary
            .iter()
            .find(|w| w.code == "closing_auction")
            .context("KRX closing declaration")?;
        let regular_decl = ordinary
            .iter()
            .find(|w| w.code == "regular")
            .context("KRX regular declaration")?;
        // C1's reviewed KRX clocks are ordinary. A future source review must also
        // establish special auction attribution before it can authorize minute bars.
        if start != regular_decl.start || end != auction.start {
            bail!("official_auction_attribution_unverified")
        };
        out = ordinary
            .iter()
            .filter(|w| w.emission != "None")
            .cloned()
            .collect();
    } else {
        for w in schedule {
            let code = text(&w["window_code"]);
            let declared = c.axes["nxt"]
                .iter()
                .find(|d| d.code == code && d.emission == "Continuous")
                .context("official continuous code")?;
            out.push(Window {
                code: code.into(),
                start: calendar_contract::clock_seconds(text(&w["start"]))?,
                end: calendar_contract::clock_seconds(text(&w["end"]))?,
                emission: declared.emission.clone(),
            })
        }
    };
    Ok(out)
}
pub fn close(e: &MarketCalendarEntry) -> Result<i64> {
    if import::tagged(e) { return import::close(e, false); }
    if !admitted(e) {
        bail!("official date unverified")
    };
    let p = e.proof.official.as_ref().unwrap();
    arr(&p.entry["windows"])
        .iter()
        .filter(|w| {
            e.venue != "krx"
                || w["window_code"] == "regular"
                || w["window_code"] == "krx_aftermarket"
        })
        .map(|w| calendar_contract::clock_seconds(text(&w["end"])))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .max()
        .context("official_schedule_unverified")
}
/// End (KST seconds of day) of this official/import row's KRX after-market window
/// (16:00~20:00 from 2026-09-14), or `None` when the day's schedule has none.
/// [`close`] already includes it; settlement counts its lag from this end.
pub fn krx_after_close(e: &MarketCalendarEntry) -> Result<Option<i64>> {
    if e.venue != "krx" {
        return Ok(None);
    }
    if import::tagged(e) {
        if e.proof.kind == import::FROZEN {
            return Ok(None); // frozen rows are dates before 2026-01-01 — no after-market
        }
        return Ok(import::windows(e, &Contract::load()?)?
            .iter()
            .find(|w| w.code == "krx_aftermarket")
            .map(|w| w.end));
    }
    if !admitted(e) {
        bail!("official date unverified")
    };
    let p = e.proof.official.as_ref().unwrap();
    arr(&p.entry["windows"])
        .iter()
        .find(|w| w["window_code"] == "krx_aftermarket")
        .map(|w| calendar_contract::clock_seconds(text(&w["end"])))
        .transpose()
}
#[allow(dead_code)] // exercised by official_calendar import tests; production reads the cached generation
pub fn readiness(root: &Path) -> Value {
    let loaded = ledger::cached_market_calendar(root.to_str().unwrap_or(""));
    readiness_from_ledger(root, loaded.as_deref().ok(), Utc::now())
}

const READINESS_MAX_TIME: i64 = 1 << 62;

/// Time-invariant facts captured from one validated generation. Time-dependent
/// values (admission, 48h warnings, source freshness, krx/nxt decisions) are
/// rendered from these facts at each call, so a generation never freezes them.
pub(crate) struct ReadinessFacts {
    published: bool,
    kind: ReadinessKind,
    diagnostics: Value,
}

enum ReadinessKind {
    Import {
        rows: usize,
        legacy: usize,
        never: usize,
        interval_rows: usize,
        admitted_starts: Vec<i64>,
        admitted_ends: Vec<i64>,
        warning_starts: Vec<i64>,
        warning_ends: Vec<i64>,
    },
    Official {
        status: String,
        generation: Value,
        coverage: Value,
        review_pending: Value,
        calendar: OfficialCalendar,
    },
    Unavailable {
        status: String,
        reason: String,
    },
}

impl ReadinessFacts {
    pub(crate) fn render(&self, now: DateTime<Utc>) -> Value {
        let mut diagnostics = self.diagnostics.clone();
        refresh_diagnostic_sources(&mut diagnostics, now);
        let mut out = match &self.kind {
            ReadinessKind::Import { rows, legacy, never, interval_rows, admitted_starts, admitted_ends, warning_starts, warning_ends } => {
                let now_ts = now.timestamp();
                let active = count_active(admitted_starts, admitted_ends, now_ts);
                let unverified = never + interval_rows.saturating_sub(active);
                let warnings = count_active(warning_starts, warning_ends, now_ts);
                json!({"status":if unverified == 0 {"ready"}else{"degraded"},
                    "reader":"market-calendar-import-v1","rows":rows,
                    "legacy_rows":legacy,"unverified":unverified,"warnings":warnings})
            }
            ReadinessKind::Official { status, generation, coverage, review_pending, calendar } => {
                let today = now.with_timezone(&chrono_tz::Asia::Seoul).format("%Y%m%d").to_string();
                json!({"status":status,"generation_sha256":generation,"coverage":coverage,
                    "review_pending":review_pending,"krx":calendar.decision("krx",&today,now),
                    "nxt":calendar.decision("nxt",&today,now)})
            }
            ReadinessKind::Unavailable { status, reason } => json!({"status":status,"reason":reason}),
        };
        out["publication_status"] = json!(if self.published { "published" } else { "unpublished" });
        if let (Some(out), Some(diagnostics)) = (out.as_object_mut(), diagnostics.as_object()) {
            for (key, value) in diagnostics {
                out.insert(key.clone(), value.clone());
            }
        }
        out
    }
}

#[derive(Default)]
struct IntervalBuilder {
    never: usize,
    interval_rows: usize,
    admitted_starts: Vec<i64>,
    admitted_ends: Vec<i64>,
    warning_starts: Vec<i64>,
    warning_ends: Vec<i64>,
}

impl IntervalBuilder {
    fn push_admitted(&mut self, start: i64, end: i64) -> bool {
        if start >= end {
            return false;
        }
        self.admitted_starts.push(start);
        if end < READINESS_MAX_TIME {
            self.admitted_ends.push(end);
        }
        true
    }
    fn push_warning(&mut self, start: i64, end: i64) {
        if start >= end {
            return;
        }
        self.warning_starts.push(start);
        if end < READINESS_MAX_TIME {
            self.warning_ends.push(end);
        }
    }
    fn sort(&mut self) {
        self.admitted_starts.sort_unstable();
        self.admitted_ends.sort_unstable();
        self.warning_starts.sort_unstable();
        self.warning_ends.sort_unstable();
    }
    fn coverage_window(&self, e: &MarketCalendarEntry, at: DateTime<Utc>) -> (bool, i64) {
        if e.market != "us" && e.market != "kr" {
            return (false, READINESS_MAX_TIME);
        }
        let zone: chrono_tz::Tz = if e.market == "us" {
            chrono_tz::America::New_York
        } else {
            chrono_tz::Asia::Seoul
        };
        let Ok(day) = NaiveDate::parse_from_str(&e.date, "%Y%m%d") else {
            return (false, READINESS_MAX_TIME);
        };
        let covered = day <= at.with_timezone(&zone).date_naive() + chrono::Days::new(7);
        let next = day.succ_opt().unwrap_or(day);
        let midnight = zone
            .from_local_datetime(&next.and_hms_opt(0, 0, 0).unwrap())
            .earliest()
            .map(|value| value.timestamp())
            .unwrap_or(READINESS_MAX_TIME);
        (covered, midnight)
    }
    fn push_entry(&mut self, e: &MarketCalendarEntry) {
        let p = e.proof.official.as_ref();
        // Warnings are admission-independent: the old health counted stale
        // import proofs even when the row itself was unverified.
        if let Some(at) = p.and_then(|p| readiness_timestamp(&p.entry["last_valid_checked_at"]).ok()) {
            let (covered, midnight) = self.coverage_window(e, at);
            let warn_start = at.timestamp() + 48 * 3600 + 1;
            if covered {
                if warn_start < midnight {
                    self.push_warning(warn_start, midnight);
                }
            } else {
                self.push_warning(warn_start, READINESS_MAX_TIME);
            }
        }
        if !tagged(e) {
            if e.state.is_confirmed()
                && !e.proof.proof_id.is_empty()
                && self.push_admitted(-READINESS_MAX_TIME, READINESS_MAX_TIME)
            {
                self.interval_rows += 1;
            } else {
                self.never += 1;
            }
            return;
        }
        let Some(p) = p else {
            self.never += 1;
            return;
        };
        if !p.verified || e.state == CalendarState::Unverified {
            self.never += 1;
            return;
        }
        let mut row = false;
        if import::tagged(e) {
            if e.proof.kind == import::FROZEN {
                row = self.push_admitted(-READINESS_MAX_TIME, READINESS_MAX_TIME);
            } else {
                let Some(at) = readiness_timestamp(&p.entry["last_valid_checked_at"]).ok() else {
                    self.never += 1;
                    return;
                };
                let (covered, midnight) = self.coverage_window(e, at);
                let at_ts = at.timestamp();
                if at_ts >= midnight {
                    row = self.push_admitted(at_ts, READINESS_MAX_TIME);
                } else {
                    let end = at_ts + 7 * 24 * 3600 + 1;
                    row = self.push_admitted(at_ts, end.min(midnight)) || row;
                    if covered {
                        row = self.push_admitted(midnight, READINESS_MAX_TIME) || row;
                    }
                }
            }
        } else {
            let Some(at) = readiness_timestamp(&p.entry["proof"]["last_verified_at"]).ok() else {
                self.never += 1;
                return;
            };
            row = self.push_admitted(at.timestamp(), READINESS_MAX_TIME);
        }
        if row {
            self.interval_rows += 1;
        } else {
            self.never += 1;
        }
    }

}

fn count_active(starts: &[i64], ends: &[i64], now: i64) -> usize {
    starts
        .partition_point(|&start| start <= now)
        .saturating_sub(ends.partition_point(|&end| end <= now))
}

fn refresh_diagnostic_sources(diagnostics: &mut Value, now: DateTime<Utc>) {
    let Some(sources) = diagnostics.get_mut("sources").and_then(Value::as_array_mut) else {
        return;
    };
    for source in sources {
        let checked = source["checked_at"]
            .as_str()
            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
            .map(|value| value.with_timezone(&Utc));
        let age = checked.map(|at| (now - at).num_seconds());
        source["age_seconds"] = age.map_or(Value::Null, |value| json!(value));
        let valid = text(&source["validity"]) == "valid"
            && source["included"] == true
            && checked.is_some_and(|at| now >= at);
        let freshness = if !valid {
            "unverified"
        } else if age.unwrap_or(i64::MAX) > 7 * 24 * 3600 {
            "expired"
        } else if age.unwrap_or(i64::MAX) > 48 * 3600 {
            "warning"
        } else {
            "fresh"
        };
        source["freshness"] = json!(freshness);
    }
}

pub(crate) fn readiness_facts(
    root: &Path,
    loaded: Option<&MarketCalendarLedger>,
    now: DateTime<Utc>,
) -> ReadinessFacts {
    #[cfg(test)]
    if let Ok(mut counts) = READINESS_COMPUTATIONS.lock() {
        *counts.entry(root.to_path_buf()).or_insert(0) += 1;
    }
    let diagnostics = import::producer::diagnostics(root, now);
    let published = loaded.is_some();
    if let Some(l) = loaded {
        if l.entries.iter().any(import::tagged) {
            let mut builder = IntervalBuilder::default();
            for entry in &l.entries {
                builder.push_entry(entry);
            }
            builder.sort();
            return ReadinessFacts {
                published,
                diagnostics,
                kind: ReadinessKind::Import {
                    rows: l.entries.len(),
                    legacy: l.entries.iter().filter(|e| !import::tagged(e)).count(),
                    never: builder.never,
                    interval_rows: builder.interval_rows,
                    admitted_starts: builder.admitted_starts,
                    admitted_ends: builder.admitted_ends,
                    warning_starts: builder.warning_starts,
                    warning_ends: builder.warning_ends,
                },
            };
        }
    }
    let b = binding(root);
    match OfficialCalendar::load(root) {
        Ok(c) => {
            let status = if b
                .as_ref()
                .is_ok_and(|b| b["producer_revision"] == c.doc["producer_revision"])
            {
                "ready"
            } else {
                "binding_required"
            };
            let coverage = coverage(&c.entries.values().cloned().collect::<Vec<_>>())
                .unwrap_or(json!({}));
            ReadinessFacts {
                published,
                diagnostics,
                kind: ReadinessKind::Official {
                    status: status.into(),
                    generation: c.doc["generation_sha256"].clone(),
                    coverage,
                    review_pending: c.doc["review_pending"].clone(),
                    calendar: c,
                },
            }
        }
        Err(e) => ReadinessFacts {
            published,
            diagnostics,
            kind: ReadinessKind::Unavailable {
                status: "input_unavailable".into(),
                reason: e.to_string(),
            },
        },
    }
}

/// Readiness metadata derived from an already replayed generation.
pub(crate) fn readiness_from_ledger(
    root: &Path,
    loaded: Option<&MarketCalendarLedger>,
    now: DateTime<Utc>,
) -> Value {
    readiness_facts(root, loaded, now).render(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(crate) fn fixture() -> (crate::test_temp::TestTempDir, Value) {
        let root = crate::test_temp::TestTempDir::new("p8-c2-official");
        let package = calendar_contract::contract_dir().join("fixtures/official-calendar");
        let p: Value =
            serde_json::from_slice(&std::fs::read(package.join("parity.json")).unwrap()).unwrap();
        let dir = root.join("nxt-archiver");
        std::fs::create_dir_all(dir.join("calendar-raw")).unwrap();
        std::fs::write(dir.join("official-calendar.json"), canonical(&p["wire"])).unwrap();
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(package.join("source-manifest.json")).unwrap())
                .unwrap();
        for s in arr(&manifest["assets"]) {
            std::fs::copy(
                package.join(text(&s["path"])),
                dir.join(format!("calendar-raw/{}.json", text(&s["sha256"]))),
            )
            .unwrap();
        }
        (root, p)
    }
    #[test]
    fn official_calendar_c1_parity() {
        assert_eq!(
            plain("<b>&copy;&NotEqualTilde;&#x80;&#1;</b><unfinished"),
            "©≂̸€ <unfinished"
        );
        let (root, p) = super::tests::fixture();
        let c = OfficialCalendar::load(&root).unwrap();
        assert_eq!(
            digest(&p["canonical_sample"]["value"]),
            p["canonical_sample"]["sha256"]
        );
        for case in arr(&p["cases"]) {
            let r = &c.entries[&(text(&case["venue"]).into(), text(&case["date"]).into())];
            for (key, want) in case["expected"].as_object().unwrap() {
                assert_eq!(&r[key], want, "{} {key}", case["date"])
            }
        }
        for case in arr(&p["read_cases"]) {
            let now = DateTime::parse_from_rfc3339(text(&case["now"]))
                .unwrap()
                .with_timezone(&Utc);
            assert_eq!(
                c.decision(text(&case["venue"]), text(&case["date"]), now),
                case["expected"]
            )
        }
        let mut forged = p["wire"].clone();
        forged["entries"][0]["state"] = json!("confirmed_open");
        forged.as_object_mut().unwrap().remove("generation_sha256");
        forged["generation_sha256"] = json!(digest(&forged));
        std::fs::write(
            root.join("nxt-archiver/official-calendar.json"),
            canonical(&forged),
        )
        .unwrap();
        assert!(OfficialCalendar::load(&root).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}

pub fn query_health(root: &Path, e: &MarketCalendarEntry, now: DateTime<Utc>) -> Value {
    if import::tagged(e) { return import::health(e, now); }
    let Some(p) = e.proof.official.as_ref() else {
        return json!({"date_admissible":false,"schedule_admissible":false,"reason":"official_calendar_unverified","evidence_scope":"published_schedule"});
    };
    // The canonical reader already replays and tracks every raw dependency.
    // Refresh health is descriptive; do not repeat the whole source replay per GET.
    let status = read(root.join("nxt-archiver/official-calendar-status.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(json!({}));
    let c = OfficialCalendar {
        doc: json!({"generation_sha256":p.generation_sha256,"failures":p.health_failures}),
        entries: BTreeMap::from([((e.venue.clone(), e.date.clone()), p.entry.clone())]),
        status,
        local_failures: json!({}),
    };
    let mut status = c.decision(&e.venue, &e.date, now);
    if !admitted(e) {
        status["date_admissible"] = json!(false);
        status["schedule_admissible"] = json!(false)
    };
    status["evidence_scope"] = json!("published_schedule");
    status
}

#[cfg(test)]
mod consumer_tests {
    use super::*;
    use crate::candle_expectations::{
        DateRange, ExpectationEngine, LedgerCalendar, PeriodOutcome, PeriodState, SlotOutcome,
    };
    #[test]
    fn official_calendar_generation_ahead_of_ledger() {
        let test =
            "official_calendar::consumer_tests::official_calendar_generation_ahead_of_ledger";
        if std::env::var("C2_OFFICIAL_FIXTURE").ok().as_deref() != Some(test) {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env("C2_OFFICIAL_FIXTURE", test)
                .env("IMAGE_REVISION", "source-checkout")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout
                .lines()
                .chain(String::from_utf8_lossy(&output.stderr).lines())
            {
                println!("[isolated {test}] {line}");
            }
            assert!(output.status.success() && stdout.contains("test result: ok. 1 passed;"));
            return;
        }
        let (root, p) = super::tests::fixture();
        let mut wire = p["wire"].clone();
        let shared = root.join("shared/market-calendar");
        std::fs::create_dir_all(&shared).unwrap();
        let mut b = json!({"schema_version":4,"mode":"official","producer_revision":"source-checkout","reader_revisions":{"rust":"source-checkout","go":"source-checkout"},"verified_at":"2026-10-14T00:00:00Z"});
        for (key, file) in [
            ("candle_slot_contract_sha256", "candle-slot-contract.json"),
            ("schedule_contract_sha256", "domestic-session-contract.json"),
            ("official_schema_sha256", "official-calendar-v1.schema.json"),
        ] {
            b[key] = json!(hash(
                &std::fs::read(calendar_contract::contract_dir().join(file)).unwrap()
            ));
        }
        std::fs::write(shared.join("nxt-cutover.json"), canonical(&b)).unwrap();
        let c = OfficialCalendar::load(&root).unwrap();
        let old = ledger::MarketCalendarLedger {
            schema_version: 3,
            writer_revision: String::new(),
            generated_at: Utc::now().to_rfc3339(),
            entries: ["krx", "nxt"]
                .iter()
                .map(|v| c.ledger_entry(v, "20261013", Utc::now()).unwrap())
                .collect(),
        };
        let ledger_path = shared.join("market-ledger.json");
        let write_ledger = |l: &ledger::MarketCalendarLedger| {
            std::fs::write(&ledger_path, serde_json::to_vec(l).unwrap()).unwrap();
        };
        let read_entry = |venue: &str| {
            ledger::market_date_entry(root.to_str().unwrap(), "kr", venue, "20261013")
        };
        write_ledger(&old);
        assert!(admitted(&read_entry("krx").unwrap()));
        // G2 refreshes KRX verification only; the persisted ledger stays at G1.
        for s in wire["sources"].as_object_mut().unwrap().values_mut() {
            if s["scope"]["venue"] == "krx" {
                s["verified_at"] = json!("2026-10-15T00:00:00Z");
            }
        }
        for r in wire["entries"].as_array_mut().unwrap() {
            if r["venue"] == "krx" && !r["proof"].is_null() {
                r["proof"]["last_verified_at"] = json!("2026-10-15T00:00:00Z");
                r["proof"].as_object_mut().unwrap().remove("proof_sha256");
                r["proof"]["proof_sha256"] = json!(digest(r));
            }
        }
        wire.as_object_mut().unwrap().remove("generation_sha256");
        wire["generation_sha256"] = json!(digest(&wire));
        std::fs::write(
            root.join("nxt-archiver/official-calendar.json"),
            canonical(&wire),
        )
        .unwrap();
        let current = OfficialCalendar::load(&root).unwrap();
        assert_ne!(
            old.entries[0].proof.official.as_ref().unwrap().entry,
            current.entries[&("krx".into(), "20261013".into())]
        );
        assert_eq!(
            old.entries[1].proof.official.as_ref().unwrap().entry,
            current.entries[&("nxt".into(), "20261013".into())]
        );
        let mut projected = old.clone();
        for e in &mut projected.entries {
            *e = current.ledger_entry(&e.venue, &e.date, Utc::now()).unwrap();
            let got = read_entry(&e.venue).expect("current authority lost while ledger is G1");
            assert!(admitted(&got));
            assert_eq!(got, *e);
            assert_eq!(
                query_health(&root, &got, Utc::now())["as_of"],
                e.proof.official.as_ref().unwrap().entry["proof"]["last_verified_at"]
            );
        }
        write_ledger(&projected);
        for want in &projected.entries {
            assert_eq!(
                read_entry(&want.venue).unwrap(),
                *want,
                "writer catch-up changed result"
            );
        }
        // Same-generation tampering and malformed/marked G1 still fail closed.
        for input in [&projected, &old] {
            let mut bad = input.clone();
            bad.entries[0].proof.proof_id = "tampered".into();
            write_ledger(&bad);
            assert!(read_entry("krx").is_err());
        }
        let mut marked = old.clone();
        marked.entries[0].source = "official:conflict".into();
        write_ledger(&marked);
        assert!(read_entry("krx").is_err());
        write_ledger(&old);
        let h = text(&wire["sources"]["krx-annual-2026"]["raw_sha256"]);
        std::fs::write(
            root.join(format!("nxt-archiver/calendar-raw/{h}.json")),
            b"tampered",
        )
        .unwrap();
        assert!(
            read_entry("krx").is_err(),
            "G1 ledger hid damaged current raw"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn official_calendar_writer_reader_periods_and_raw() {
        // Match the existing U28C/CAL0H fixture process isolation.
        let test =
            "official_calendar::consumer_tests::official_calendar_writer_reader_periods_and_raw";
        if std::env::var("C2_OFFICIAL_FIXTURE").ok().as_deref() != Some(test) {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env("C2_OFFICIAL_FIXTURE", test)
                .env("IMAGE_REVISION", "c2-test")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout
                .lines()
                .chain(String::from_utf8_lossy(&output.stderr).lines())
            {
                println!("[isolated {test}] {line}");
            }
            assert!(
                output.status.success() && stdout.contains("test result: ok. 1 passed;"),
                "isolated fixture failed or selected no test: {test}"
            );
            return;
        }
        let (root, p) = super::tests::fixture();
        let mut wire = p["wire"].clone();
        wire["producer_revision"] = json!("c2-test");
        wire.as_object_mut().unwrap().remove("generation_sha256");
        wire["generation_sha256"] = json!(digest(&wire));
        std::fs::write(
            root.join("nxt-archiver/official-calendar.json"),
            canonical(&wire),
        )
        .unwrap();
        let dir = calendar_contract::contract_dir();
        let mut binding = json!({"schema_version":4,"mode":"official","producer_revision":"c2-test","reader_revisions":{"rust":"c2-test","go":"c2-test"},"verified_at":"2026-10-14T06:00:00Z"});
        for (k, f) in [
            ("candle_slot_contract_sha256", "candle-slot-contract.json"),
            ("schedule_contract_sha256", "domestic-session-contract.json"),
            ("official_schema_sha256", "official-calendar-v1.schema.json"),
        ] {
            binding[k] = json!(hash(&std::fs::read(dir.join(f)).unwrap()))
        }
        let shared = root.join("shared/market-calendar");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("nxt-cutover.json"), canonical(&binding)).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-10-18T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let published = ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
        assert_eq!(published.schema_version, 3);
        let row =
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "nxt", "20261013").unwrap();
        assert_eq!(row.state, CalendarState::RuleProjectedOpen);
        assert!(admitted(&row));
        let mut observed = row.clone();
        observed.proof.official = None;
        observed.state = CalendarState::ConfirmedOpen;
        let raw_hash = text(&wire["sources"]["rules_pdf.pdf"]["raw_sha256"]).to_string();
        observed.proof.source_refs = vec![format!("nxt-archiver/calendar-raw/{raw_hash}.json")];
        observed.proof.source_row_hashes = vec![raw_hash];
        let mut boundary = calendar_contract::BoundaryOverrides {
            suppressed_windows: vec![],
            timezone: "Asia/Seoul".into(),
            windows: serde_json::from_value(
                row.proof.official.as_ref().unwrap().entry["windows"].clone(),
            )
            .unwrap(),
            candle_slot_contract_sha256: Contract::load().unwrap().sha256,
            boundary_proof_id: String::new(),
        };
        let pairs = observed
            .proof
            .source_refs
            .iter()
            .cloned()
            .zip(observed.proof.source_row_hashes.iter().cloned())
            .collect::<Vec<_>>();
        boundary.boundary_proof_id =
            calendar_contract::boundary_proof_id("kr", "nxt", &row.date, &boundary, &pairs);
        observed.boundary_overrides = Some(boundary.clone());
        assert!(!clock_conflict(&row, &observed));
        boundary.windows[0].start = "08:01:00".into();
        boundary.boundary_proof_id =
            calendar_contract::boundary_proof_id("kr", "nxt", &row.date, &boundary, &pairs);
        observed.boundary_overrides = Some(boundary);
        assert!(clock_conflict(&row, &observed));

        let restored: MarketCalendarEntry =
            serde_json::from_value(serde_json::to_value(&row).unwrap()).unwrap();
        assert!(!admitted(&restored));
        let loaded = LedgerCalendar::load(&root, Contract::load().unwrap()).unwrap();
        let engine = ExpectationEngine::with_calendar(loaded, &dir, 0).unwrap();
        for (session, venue, tf, label) in [
            ("J", "krx", "W", "20261005"),
            ("J", "krx", "Y", "20250101"),
            ("J", "krx", "Y", "20160101"),
            ("NX", "nxt", "Y", "20250101"),
        ] {
            let d = date(label).unwrap();
            let outcome = engine
                .expected_periods(
                    session,
                    venue,
                    tf,
                    DateRange {
                        start: d,
                        end: d,
                        as_of: now,
                    },
                )
                .unwrap();
            match outcome {
                PeriodOutcome::Available { periods, .. } => {
                    assert_eq!(periods[0].state, PeriodState::Closed, "{venue}/{label}")
                }
                other => panic!("{venue}/{label}: {other:?}"),
            }
        }
        let d = date("20261116").unwrap();
        assert!(
            !matches!(engine.expected_periods("NX","nxt","W",DateRange{start:d,end:d,as_of:now}).unwrap(),PeriodOutcome::Available{periods,..} if periods.iter().any(|p|p.state==PeriodState::Closed))
        );
        assert!(matches!(
            engine
                .expected_slots("NX", date("20261119").unwrap(), "1m")
                .unwrap(),
            SlotOutcome::Unavailable { .. }
        ));
        assert!(
            matches!(engine.expected_slots("NX",date("20250304").unwrap(),"1m").unwrap(),SlotOutcome::Available{slots,..} if !slots.is_empty())
        );
        let query = ledger::query_market_calendar(
            root.to_str().unwrap(),
            "kr",
            Some("nxt"),
            "20261013",
            now,
        )
        .unwrap();
        assert_eq!(query.official_schedule.unwrap()["date_admissible"], true);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for (venue, label, timeframe, closed) in [
            ("krx", "20261005", Some("W"), Some(true)),
            ("krx", "20250101", Some("Y"), Some(true)),
            ("nxt", "20261116", Some("W"), Some(false)),
            ("nxt", "20261013", None, None),
        ] {
            let response = crate::market_calendar_response(
                root.to_str().unwrap(),
                &crate::MarketCalendarQuery {
                    market: "kr".into(),
                    venue: Some(venue.into()),
                    date: label.into(),
                    timeframe: timeframe.map(str::to_string),
                },
                now,
            );
            assert_eq!(response.status(), axum::http::StatusCode::OK);
            let body = runtime
                .block_on(axum::body::to_bytes(response.into_body(), 1 << 20))
                .unwrap();
            let value: Value = serde_json::from_slice(&body).unwrap();
            if let Some(closed) = closed {
                assert_eq!(value["target_period_closed"], closed)
            } else {
                assert_eq!(value["official_schedule"]["date_admissible"], true);
                assert_eq!(value["state"], "rule_projected_open")
            }
        }
        // Existing observation agrees with an open and contradicts an explicit
        // holiday. Only the conflict remains an approval dependency.
        let mut rows = String::new();
        for day in ["20261009", "20261013"] {
            rows.push_str(&format!(
                "{},1,1,1,1,1\n",
                date(day)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp()
            ));
        }
        let seeds = root.join("candle-store/index/krx/D");
        std::fs::create_dir_all(&seeds).unwrap();
        for symbol in ["001", "101", "301"] {
            std::fs::write(seeds.join(format!("{symbol}.csv")), &rows).unwrap();
        }
        ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
        assert!(ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261013").is_ok());
        assert!(
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261009").is_err()
        );
        // U10 Replace, absence and restored raw must not revoke independent
        // official agreement. A real conflict remains quarantined throughout.
        for replacement in [
            Some(rows.replace(",1,1,1,1,1", ",2,2,2,2,2")),
            None,
            Some(rows.clone()),
        ] {
            for symbol in ["001", "101", "301"] {
                let path = seeds.join(format!("{symbol}.csv"));
                if let Some(raw) = &replacement {
                    std::fs::write(path, raw).unwrap();
                } else {
                    std::fs::remove_file(path).unwrap();
                }
            }
            ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
            assert!(
                ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261013").is_ok()
            );
            assert!(
                ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261009").is_err()
            );
        }
        // Synthetic source correction: remove the holiday from the annual raw,
        // rebuild its bound entries, and verify the native generation loader.
        // This is a test correction, not a change to the approved source assets.
        let annual = "krx-annual-2026";
        let raw_path = root.join(format!(
            "nxt-archiver/calendar-raw/{}.json",
            text(&wire["sources"][annual]["raw_sha256"])
        ));
        let mut corrected: Value =
            serde_json::from_slice(&std::fs::read(raw_path).unwrap()).unwrap();
        corrected["block1"]
            .as_array_mut()
            .unwrap()
            .retain(|r| r["calnd_dd"] != "2026-10-09");
        let raw = canonical(&corrected);
        let raw_hash = hash(&raw);
        std::fs::write(
            root.join(format!("nxt-archiver/calendar-raw/{raw_hash}.json")),
            &raw,
        )
        .unwrap();
        wire["sources"][annual]["raw_sha256"] = json!(raw_hash);
        wire["sources"][annual]["semantic_sha256"] = json!(hash(&semantic(&raw, "bytes").unwrap()));
        let holidays = BTreeMap::from([("2026".into(), krx(&raw, "2026").unwrap())]);
        let corrected_rows: Vec<_> = arr(&wire["entries"])
            .iter()
            .map(|r| {
                if r["venue"] == "krx" && text(&r["date"]).starts_with("2026") {
                    entry(
                        text(&r["date"]),
                        "krx",
                        &wire["catalog"],
                        &wire["sources"],
                        &wire["failures"],
                        &holidays,
                    )
                    .unwrap()
                } else {
                    r.clone()
                }
            })
            .collect();
        wire["coverage"] = coverage(&corrected_rows).unwrap();
        wire["entries"] = json!(corrected_rows);
        wire.as_object_mut().unwrap().remove("generation_sha256");
        wire["generation_sha256"] = json!(digest(&wire));
        std::fs::write(
            root.join("nxt-archiver/official-calendar.json"),
            canonical(&wire),
        )
        .unwrap();
        let corrected_calendar = OfficialCalendar::load(&root).unwrap();
        assert!(corrected_calendar
            .ledger_entry("krx", "20261009", now)
            .unwrap()
            .state
            .is_open());
        for symbol in ["001", "101", "301"] {
            std::fs::remove_file(seeds.join(format!("{symbol}.csv"))).unwrap();
        }
        ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
        assert!(
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261009").is_err(),
            "source correction cannot certify a lost opposing observation"
        );
        for symbol in ["001", "101", "301"] {
            std::fs::write(seeds.join(format!("{symbol}.csv")), &rows).unwrap();
        }
        ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
        let resolved =
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261009").unwrap();
        assert!(admitted(&resolved) && resolved.state.is_open());
        println!("source_correction=verified; missing_observation=quarantined; restored_observation=resolved");

        // An arbitrary persisted marker may retain quarantine, but cannot be
        // promoted to verified conflict evidence or admission by reconciliation.
        let mut marked = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
        let marker = marked
            .entries
            .iter_mut()
            .find(|e| e.venue == "krx" && e.date == "20261014")
            .unwrap();
        marker.state = CalendarState::Unverified;
        marker.basis = "unverified".into();
        marker.source = "official:conflict".into();
        let mut unproven = marker.clone();
        unproven.proof.official = None;
        unproven.proof.kind = "unproven".into();
        unproven.source = "unproven".into();
        // The replay API returns an Unverified sentinel for invalid input.
        // Replaying that sentinel again is byte-equal, but is not validation.
        let unproven =
            ledger::replay_official_observation(&root, &unproven, &marked.writer_revision).unwrap();
        assert!(!unproven.state.is_confirmed());
        assert_eq!(
            ledger::replay_official_observation(&root, &unproven, &marked.writer_revision).unwrap(),
            unproven
        );
        marker.proof.official.as_mut().unwrap().observed = Some(Box::new(unproven));
        std::fs::write(
            shared.join("market-ledger.json"),
            serde_json::to_vec(&marked).unwrap(),
        )
        .unwrap();
        let republished = ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
        let marker = republished
            .entries
            .iter()
            .find(|e| e.venue == "krx" && e.date == "20261014")
            .unwrap();
        assert!(!admitted(marker));
        assert!(
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261014").is_err()
        );
        assert!(ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261013").is_ok());
        println!("marker_with_unverified_replay=unverified; neighboring_normal_date=admitted");
        binding["reader_revisions"]["rust"] = json!("different");
        std::fs::write(shared.join("nxt-cutover.json"), canonical(&binding)).unwrap();
        assert!(
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "nxt", "20261013").is_err()
        );
        binding["reader_revisions"]["rust"] = json!("c2-test");
        std::fs::write(shared.join("nxt-cutover.json"), canonical(&binding)).unwrap();
        let h = text(&wire["sources"]["rules_pdf.pdf"]["raw_sha256"]);
        std::fs::remove_file(root.join(format!("nxt-archiver/calendar-raw/{h}.json"))).unwrap();
        assert!(
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "nxt", "20261013").is_err()
        );
        assert!(
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261013").is_ok(),
            "unrelated KRX lost on NXT raw failure"
        );
        let mut old = published;
        old.schema_version = 2;
        std::fs::write(
            shared.join("market-ledger.json"),
            serde_json::to_vec(&old).unwrap(),
        )
        .unwrap();
        assert!(ledger::load_market_calendar(root.to_str().unwrap()).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "requires Root-approved offline capture"]
    fn official_calendar_captured_history_replay() {
        // Match the existing U28C/CAL0H fixture process isolation.
        let test = "official_calendar::consumer_tests::official_calendar_captured_history_replay";
        if std::env::var("C2_OFFICIAL_FIXTURE").ok().as_deref() != Some(test) {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture", "--ignored"])
                .env("C2_OFFICIAL_FIXTURE", test)
                .env("IMAGE_REVISION", "c2-history")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout
                .lines()
                .chain(String::from_utf8_lossy(&output.stderr).lines())
            {
                println!("[isolated {test}] {line}");
            }
            assert!(
                output.status.success() && stdout.contains("test result: ok. 1 passed;"),
                "isolated fixture failed or selected no test: {test}"
            );
            return;
        }
        let capture = std::env::var("P8_F1_HISTORY").expect("approved offline capture required");
        let (root, p) = super::tests::fixture();
        let mut wire = p["wire"].clone();
        wire["producer_revision"] = json!("c2-history");
        wire.as_object_mut().unwrap().remove("generation_sha256");
        wire["generation_sha256"] = json!(digest(&wire));
        std::fs::write(
            root.join("nxt-archiver/official-calendar.json"),
            canonical(&wire),
        )
        .unwrap();
        for name in [
            "shared/market-calendar/market-ledger.json",
            "candle-store/index/krx/D/001.csv",
            "candle-store/index/krx/D/101.csv",
            "candle-store/index/krx/D/301.csv",
        ] {
            let dest = root.join(name);
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            std::fs::copy(Path::new(&capture).join(name), dest).unwrap();
        }
        let before = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
        assert_eq!(before.entries.len(), 2912);
        for e in &before.entries {
            let checked =
                ledger::replay_official_observation(&root, e, &before.writer_revision).unwrap();
            assert_eq!(checked, *e, "native raw replay {}", e.date);
            assert!(
                ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", &e.date).is_ok(),
                "before {}",
                e.date
            );
        }
        let dir = calendar_contract::contract_dir();
        let b = json!({"schema_version":4,"mode":"official","producer_revision":"c2-history","reader_revisions":{"rust":"c2-history","go":"c2-history"},"verified_at":"2026-10-14T00:00:00Z","candle_slot_contract_sha256":hash(&std::fs::read(dir.join("candle-slot-contract.json")).unwrap()),"schedule_contract_sha256":hash(&std::fs::read(dir.join("domestic-session-contract.json")).unwrap()),"official_schema_sha256":hash(&std::fs::read(dir.join("official-calendar-v1.schema.json")).unwrap())});
        std::fs::write(
            root.join("shared/market-calendar/nxt-cutover.json"),
            canonical(&b),
        )
        .unwrap();
        for e in &before.entries {
            let after =
                ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", &e.date).unwrap();
            assert!(admitted(&after), "after {}", e.date);
            assert_eq!(
                e.state.is_open(),
                after.state.is_open(),
                "direction {}",
                e.date
            );
        }
        println!("native_raw_replayed=2912 before_after_date_admissible=2912 differences=0");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod f1_review_writer_probe {
    use super::*;
    #[test]
    fn retained_conflict_after_auxiliary_loss_and_reconcile() {
        // Match the existing U28C/CAL0H fixture process isolation.
        let test = "official_calendar::f1_review_writer_probe::retained_conflict_after_auxiliary_loss_and_reconcile";
        if std::env::var("C2_OFFICIAL_FIXTURE").ok().as_deref() != Some(test) {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env("C2_OFFICIAL_FIXTURE", test)
                .env("IMAGE_REVISION", "source-checkout")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout
                .lines()
                .chain(String::from_utf8_lossy(&output.stderr).lines())
            {
                println!("[isolated {test}] {line}");
            }
            assert!(
                output.status.success() && stdout.contains("test result: ok. 1 passed;"),
                "isolated fixture failed or selected no test: {test}"
            );
            return;
        }
        let (root, p) = super::tests::fixture();
        let dir = calendar_contract::contract_dir();
        let shared = root.join("shared/market-calendar");
        std::fs::create_dir_all(&shared).unwrap();
        let rev = p["wire"]["producer_revision"].clone();
        let b = json!({"schema_version":4,"mode":"official","producer_revision":rev,"reader_revisions":{"rust":rev,"go":rev},"verified_at":"2026-10-14T00:00:00Z","candle_slot_contract_sha256":hash(&std::fs::read(dir.join("candle-slot-contract.json")).unwrap()),"schedule_contract_sha256":hash(&std::fs::read(dir.join("domestic-session-contract.json")).unwrap()),"official_schema_sha256":hash(&std::fs::read(dir.join("official-calendar-v1.schema.json")).unwrap())});
        std::fs::write(shared.join("nxt-cutover.json"), canonical(&b)).unwrap();
        let seeds = root.join("candle-store/index/krx/D");
        std::fs::create_dir_all(&seeds).unwrap();
        let ts = date("20261009")
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        for symbol in ["001", "101", "301"] {
            std::fs::write(
                seeds.join(format!("{symbol}.csv")),
                format!("{ts},1,1,1,1,1\n"),
            )
            .unwrap();
        }
        let now = DateTime::parse_from_rfc3339("2026-10-18T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
        assert!(
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261009").is_err()
        );
        for symbol in ["001", "101", "301"] {
            std::fs::remove_file(seeds.join(format!("{symbol}.csv"))).unwrap();
        }
        assert!(
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261009").is_err()
        );
        println!("before_reconcile=quarantined; auxiliary_raw=absent");
        let second = ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
        let row = second
            .entries
            .iter()
            .find(|e| e.market == "kr" && e.venue == "krx" && e.date == "20261009")
            .unwrap();
        let admitted_after =
            ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261009").is_ok();
        println!(
            "after_reconcile_state={:?}; observed={}; reader_admitted={}",
            row.state,
            row.proof.official.as_ref().unwrap().observed.is_some(),
            admitted_after
        );
        std::fs::remove_dir_all(root).unwrap();
        assert!(!admitted_after,"retained known conflict silently cleared solely by auxiliary raw loss + writer reconcile");
    }
}

#[cfg(test)]
mod historical_clock_tests {
    use super::*;
    use crate::candle_expectations::{
        DateRange, ExpectationEngine, LedgerCalendar, PeriodOutcome, PeriodState,
    };

    #[test]
    fn official_nxt_historical_first_periods() {
        let test =
            "official_calendar::historical_clock_tests::official_nxt_historical_first_periods";
        if std::env::var("C2_OFFICIAL_FIXTURE").ok().as_deref() != Some(test) {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env("C2_OFFICIAL_FIXTURE", test)
                .env("IMAGE_REVISION", "source-checkout")
                .env("CANDLE_UPDATE_AT_NXT", "20:30")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout
                .lines()
                .chain(String::from_utf8_lossy(&output.stderr).lines())
            {
                println!("[isolated {test}] {line}");
            }
            assert!(output.status.success() && stdout.contains("test result: ok. 1 passed;"));
            return;
        }
        let (root, p) = super::tests::fixture();
        let dir = calendar_contract::contract_dir();
        let shared = root.join("shared/market-calendar");
        std::fs::create_dir_all(&shared).unwrap();
        let rev = p["wire"]["producer_revision"].clone();
        let binding = json!({"schema_version":4,"mode":"official","producer_revision":rev,"reader_revisions":{"rust":rev,"go":rev},"verified_at":"2026-10-15T00:00:00Z","candle_slot_contract_sha256":hash(&std::fs::read(dir.join("candle-slot-contract.json")).unwrap()),"schedule_contract_sha256":hash(&std::fs::read(dir.join("domestic-session-contract.json")).unwrap()),"official_schema_sha256":hash(&std::fs::read(dir.join("official-calendar-v1.schema.json")).unwrap())});
        std::fs::write(shared.join("nxt-cutover.json"), canonical(&binding)).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-10-18T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
        let engine = ExpectationEngine::with_calendar(
            LedgerCalendar::load(&root, Contract::load().unwrap()).unwrap(),
            &dir,
            0,
        )
        .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // Expectations fixed from historical Article 8 before importing sources:
        // close 20:00 KST + existing 30-minute settlement; bucket labels unchanged.
        for (tf, label, last, settlement) in [
            ("W", "20250303", "20250307", "2025-03-07T11:30:00Z"),
            ("M", "20250301", "20250331", "2025-03-31T11:30:00Z"),
        ] {
            let d = date(label).unwrap();
            let settled = DateTime::parse_from_rfc3339(settlement)
                .unwrap()
                .with_timezone(&Utc);
            for (as_of, state) in [
                (settled - chrono::Duration::seconds(1), PeriodState::Forming),
                (settled, PeriodState::Closed),
            ] {
                let outcome = engine
                    .expected_periods(
                        "NX",
                        "nxt",
                        tf,
                        DateRange {
                            start: d,
                            end: d,
                            as_of,
                        },
                    )
                    .unwrap();
                let PeriodOutcome::Available { periods, .. } = outcome else {
                    panic!("{tf}: {outcome:?}")
                };
                assert_eq!(periods.len(), 1);
                let period = &periods[0];
                assert_eq!(
                    period.physical_ts,
                    d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
                );
                assert_eq!(period.first_trading_date, date("20250304").unwrap());
                assert_eq!(period.last_trading_date, date(last).unwrap());
                assert_eq!(period.settlement_at, settled.timestamp());
                assert_eq!(period.state, state);
            }
            let response = crate::market_calendar_response(
                root.to_str().unwrap(),
                &crate::MarketCalendarQuery {
                    market: "kr".into(),
                    venue: Some("nxt".into()),
                    date: label.into(),
                    timeframe: Some(tf.into()),
                },
                now,
            );
            assert_eq!(response.status(), axum::http::StatusCode::OK);
            let raw = runtime
                .block_on(axum::body::to_bytes(response.into_body(), 1 << 20))
                .unwrap();
            let body: Value = serde_json::from_slice(&raw).unwrap();
            assert_eq!(body["official_schedule"]["reason"], "not_launched");
            assert_eq!(body["target_period_closed"], true);
            println!("first_{tf}: physical={label} first=20250304 last={last} settlement={settlement}; daily_label=not_launched period_closed=true");
        }
        let c = OfficialCalendar::load(&root).unwrap();
        assert_eq!(
            c.entries[&("nxt".into(), "20250304".into())]["windows"][0]["start"],
            "10:00:00"
        );
        assert!(windows(
            &c.ledger_entry("nxt", "20250818", now).unwrap(),
            &Contract::load().unwrap()
        )
        .is_err());
        let h = text(&p["wire"]["sources"]["nxt-bylaw-amend-250325"]["raw_sha256"]);
        std::fs::remove_file(root.join(format!("nxt-archiver/calendar-raw/{h}.json"))).unwrap();
        let c = OfficialCalendar::load(&root).unwrap();
        assert!(windows(
            &c.ledger_entry("nxt", "20250307", now).unwrap(),
            &Contract::load().unwrap()
        )
        .is_err());
        assert_eq!(
            close(&c.ledger_entry("nxt", "20250331", now).unwrap()).unwrap(),
            20 * 3600
        );
        assert_eq!(
            close(&c.ledger_entry("nxt", "20261013", now).unwrap()).unwrap(),
            20 * 3600
        );
        let engine = ExpectationEngine::with_calendar(
            LedgerCalendar::load(&root, Contract::load().unwrap()).unwrap(),
            &dir,
            0,
        )
        .unwrap();
        let d = date("20250303").unwrap();
        assert!(
            !matches!(engine.expected_periods("NX","nxt","W",DateRange{start:d,end:d,as_of:now}).unwrap(),PeriodOutcome::Available{periods,..} if periods.iter().any(|p|p.state==PeriodState::Closed))
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod krx_settle_tests {
    use super::*;
    use crate::candle_expectations::{DateRange, ExpectationEngine, LedgerCalendar, PeriodOutcome, PeriodState};

    /// Opus B1 (2026-10-22): the official close already ends at the KRX after-market
    /// (20:00), so the official path must settle at 20:10 — not 20:00 + 4h40 = 00:40.
    #[test]
    fn official_krx_after_market_day_settles_at_2010() {
        let test = "official_calendar::krx_settle_tests::official_krx_after_market_day_settles_at_2010";
        if std::env::var("C2_OFFICIAL_FIXTURE").ok().as_deref() != Some(test) {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env("C2_OFFICIAL_FIXTURE", test)
                .env("IMAGE_REVISION", "c2-test")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("test result: ok. 1 passed;"),
                "{stdout}{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let (root, p) = super::tests::fixture();
        let mut wire = p["wire"].clone();
        wire["producer_revision"] = json!("c2-test");
        wire.as_object_mut().unwrap().remove("generation_sha256");
        wire["generation_sha256"] = json!(digest(&wire));
        std::fs::write(root.join("nxt-archiver/official-calendar.json"), canonical(&wire)).unwrap();
        let dir = calendar_contract::contract_dir();
        let mut binding = json!({"schema_version":4,"mode":"official","producer_revision":"c2-test","reader_revisions":{"rust":"c2-test","go":"c2-test"},"verified_at":"2026-10-14T06:00:00Z"});
        for (k, f) in [
            ("candle_slot_contract_sha256", "candle-slot-contract.json"),
            ("schedule_contract_sha256", "domestic-session-contract.json"),
            ("official_schema_sha256", "official-calendar-v1.schema.json"),
        ] {
            binding[k] = json!(hash(&std::fs::read(dir.join(f)).unwrap()))
        }
        let shared = root.join("shared/market-calendar");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("nxt-cutover.json"), canonical(&binding)).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-10-18T00:00:00Z").unwrap().with_timezone(&Utc);
        ledger::reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
        let row = ledger::market_date_entry(root.to_str().unwrap(), "kr", "krx", "20261008").unwrap();
        assert!(tagged(&row));
        assert_eq!(close(&row).unwrap(), 20 * 3600);
        assert_eq!(krx_after_close(&row).unwrap(), Some(20 * 3600));
        let engine = ExpectationEngine::with_calendar(
            LedgerCalendar::load(&root, Contract::load().unwrap()).unwrap(),
            &dir,
            0,
        )
        .unwrap();
        let kst = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        let settle = kst("2026-10-08T20:10:00+09:00");
        for (tf, label) in [("D", "20261008"), ("W", "20261005")] {
            let d = date(label).unwrap();
            for (as_of, state) in [
                (settle - chrono::Duration::seconds(1), PeriodState::Forming),
                (settle, PeriodState::Closed),
            ] {
                let outcome = engine
                    .expected_periods("J", "krx", tf, DateRange { start: d, end: d, as_of })
                    .unwrap();
                let PeriodOutcome::Available { periods, .. } = outcome else {
                    panic!("{tf}: {outcome:?}")
                };
                assert_eq!(periods[0].settlement_at, settle.timestamp(), "{tf}");
                assert_eq!(periods[0].state, state, "{tf} {as_of}");
            }
        }
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn readiness_facts_render_time_dependent_values_at_call_time() {
        let base = DateTime::parse_from_rfc3339("2026-11-09T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut entry: MarketCalendarEntry = serde_json::from_value(json!({
            "market":"kr","venue":"krx","date":"20261230","state":"confirmed_closed","source":"test",
            "proof":{"proof_id":"p","kind":import::IMPORT,
                "provider_record_refs":[],"raw_response_refs":[],"request_hashes":[],
                "response_hashes":[],"end_proofs":[],"source_refs":[],"source_row_hashes":[],
                "official":{"generation_sha256":"gen","entry":{"last_valid_checked_at":base.to_rfc3339()}}}
        }))
        .unwrap();
        entry.proof.official.as_mut().unwrap().verified = true;
        let root = crate::test_temp::TestTempDir::new("b52-facts");
        let ledger = MarketCalendarLedger {
            schema_version: 3,
            writer_revision: "b52".into(),
            generated_at: "b52".into(),
            entries: vec![entry],
        };
        let facts = readiness_facts(root.to_path_buf().as_path(), Some(&ledger), base);
        let early = facts.render(base);
        assert_eq!(early["status"], "ready");
        assert_eq!(early["unverified"], 0);
        assert_eq!(early["warnings"], 0);
        let warning = facts.render(base + chrono::Duration::hours(49));
        assert_eq!(warning["warnings"], 1);
        assert_eq!(warning["unverified"], 0);
        let expired = facts.render(base + chrono::Duration::days(8));
        assert_eq!(expired["warnings"], 1);
        assert_eq!(expired["unverified"], 1);
        assert_eq!(expired["status"], "degraded");
    }

    #[test]
    fn readiness_facts_match_legacy_per_row_predicates() {
        let base = DateTime::parse_from_rfc3339("2026-11-09T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let at = base.to_rfc3339();
        let proof = |kind: &str, verified: bool, entry: Value| {
            let mut e: MarketCalendarEntry = serde_json::from_value(json!({
                "market":"kr","venue":"krx","date":"20261230","state":"confirmed_closed","source":"test",
                "proof":{"proof_id":"p","kind":kind,"provider_record_refs":[],"raw_response_refs":[],
                    "request_hashes":[],"response_hashes":[],"end_proofs":[],"source_refs":[],
                    "source_row_hashes":[],"official":{"generation_sha256":"gen","entry":entry}}})).unwrap();
            e.proof.official.as_mut().unwrap().verified = verified;
            e
        };
        let mut entries = vec![
            proof(import::IMPORT, true, json!({"last_valid_checked_at":at})),
            proof(import::FROZEN, true, json!({"last_valid_checked_at":at})),
        ];
        let mut covered = proof(import::IMPORT, true, json!({"last_valid_checked_at":at}));
        covered.date = "20261110".into();
        entries.push(covered);
        // D2: official-tagged non-import with unverified evidence.
        let mut unverified = proof("official_schedule_v1", false, json!({"proof":{"last_verified_at":"2025-01-01T00:00:00Z"}}));
        unverified.market = "us".into();
        unverified.venue = "regular".into();
        entries.push(unverified);
        let mut verified = proof("official_schedule_v1", true, json!({"proof":{"last_verified_at":"2025-01-01T00:00:00Z"}}));
        verified.market = "us".into();
        verified.venue = "regular".into();
        entries.push(verified);
        // D3: import-tagged through the official entry kind, different proof.kind.
        let mixed = proof("official_schedule_v1", true, json!({"kind":import::IMPORT,"last_valid_checked_at":at}));
        entries.push(mixed);
        let mut legacy: MarketCalendarEntry = serde_json::from_value(json!({
            "market":"us","venue":"regular","date":"20250103","state":"confirmed_open","source":"legacy",
            "proof":{"proof_id":"legacy","kind":"legacy","provider_record_refs":[],"raw_response_refs":[],
                "request_hashes":[],"response_hashes":[],"end_proofs":[],"source_refs":[],"source_row_hashes":[]}})).unwrap();
        entries.push(legacy.clone());
        legacy.proof.proof_id.clear();
        legacy.state = CalendarState::Unverified;
        entries.push(legacy);
        let root = crate::test_temp::TestTempDir::new("b52-equivalence");
        let ledger = MarketCalendarLedger { schema_version: 3, writer_revision: "r3".into(), generated_at: "r3".into(), entries };
        let facts = readiness_facts(root.to_path_buf().as_path(), Some(&ledger), base);
        for when in [base, base + chrono::Duration::days(1), base + chrono::Duration::days(60), base + chrono::Duration::days(400)] {
            let old_valid = |e: &MarketCalendarEntry| if tagged(e) {
                if import::tagged(e) {
                    import::admitted_at(e, when)
                } else {
                    e.state != CalendarState::Unverified
                        && e.proof.official.as_ref().is_some_and(|p| p.verified && readiness_timestamp(&p.entry["proof"]["last_verified_at"]).is_ok_and(|at| at <= when))
                }
            } else {
                e.state.is_confirmed() && !e.proof.proof_id.is_empty()
            };
            let unverified = ledger.entries.iter().filter(|e| !old_valid(e)).count();
            let warnings = ledger.entries.iter().filter(|e| import::health(e, when)["stale"] == true).count();
            let out = facts.render(when);
            assert_eq!(out["unverified"], unverified, "{when}");
            assert_eq!(out["warnings"], warnings, "{when}");
        }
    }
}
