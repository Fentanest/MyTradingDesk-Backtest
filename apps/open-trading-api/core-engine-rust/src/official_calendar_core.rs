//! Official-calendar parser, canonicalization, entry projection and decision
//! core shared byte-for-byte by the WTS and BT engines. No generation loading.
use crate::calendar_types::{CalendarProof, CalendarState, MarketCalendarEntry};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Published official row proof. Generic over the import-proof payload so the
/// WTS typed import evidence and BT's serde-compatible Value stay wire-equal.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct OfficialEvidence<I = Value> {
    pub generation_sha256: String,
    pub entry: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed: Option<Box<MarketCalendarEntry<I>>>,
    #[serde(skip)]
    pub(crate) verified: bool,
    #[serde(skip)]
    pub(crate) health_failures: Value,
}

pub(crate) fn canonical(v: &Value) -> Vec<u8> {
    let mut b = serde_json::to_vec(v).expect("JSON value");
    b.push(b'\n');
    b
}
pub(crate) fn digest(v: &Value) -> String {
    crate::util::sha256_hex(&canonical(v))
}
pub(crate) fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
pub(crate) fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
pub(crate) fn has(v: &Value, s: &str) -> bool {
    arr(v).iter().any(|x| x == s)
}
pub(crate) fn pattern(p: &str) -> std::sync::Arc<regex_automata::meta::Regex> {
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
pub(crate) fn matches(s: &str, p: &str) -> Vec<Vec<String>> {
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
pub(crate) fn plain(s: &str) -> String {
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
pub(crate) fn date(s: &str) -> Result<NaiveDate> {
    let d = NaiveDate::parse_from_str(s, "%Y%m%d")?;
    if d.format("%Y%m%d").to_string() != s {
        bail!("official date")
    };
    Ok(d)
}
pub(crate) fn days(start: &str, end: &str) -> Result<Vec<String>> {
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
pub(crate) fn krx(raw: &[u8], year: &str) -> Result<Vec<String>> {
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
pub(crate) fn kasi(raw: &[u8], year: &str, publication: bool) -> Result<Value> {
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
pub(crate) fn semantic(raw: &[u8], parser: &str) -> Result<Vec<u8>> {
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
pub(crate) fn scopes(c: &Value, id: &str) -> Value {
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
pub(crate) fn affects(f: &Value, venue: &str, day: &str, axis: &str) -> bool {
    if f["kind"] != "semantic" || f["venue"] != venue {
        return false;
    };
    let fallback = vec![f.clone()];
    let scopes = f["scopes"].as_array().unwrap_or(&fallback);
    scopes
        .iter()
        .any(|s| s["axis"] == axis && text(&s["start"]) <= day && day <= text(&s["end"]))
}
pub(crate) fn entry(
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
pub(crate) fn coverage(entries: &[Value]) -> Result<Value> {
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

/// Pure decision projection over one official-calendar row. Callers pass the
/// already-merged status/source maps; no repository-specific state is read.
pub(crate) fn decision(
    status: &Value,
    doc: &Value,
    entries: &BTreeMap<(String, String), Value>,
    local_failures: &Value,
    venue: &str,
    day: &str,
    now: DateTime<Utc>,
) -> Value {
        let mut failures = json!({});
        for (id, f) in local_failures.as_object().unwrap() {
            if f["venue"] == venue {
                failures[id] = f.clone()
            }
        }
        if let Some(fs) = doc["failures"].as_object() {
            for (id, f) in fs {
                if f["venue"] == venue {
                    failures[id] = f.clone()
                }
            }
        };
        if status["generation_sha256"] == doc["generation_sha256"] {
            if let Some(fs) = status["sources"].as_object() {
                for (id, f) in fs {
                    if f["venue"] == venue && f["state"] != "verified" {
                        failures[id] = f.clone()
                    }
                }
            }
        };
        let empty = json!({});
        let r = entries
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

/// True when the row carries published official-calendar evidence.
pub(crate) fn tagged<I>(e: &MarketCalendarEntry<I>) -> bool {
    e.is_official_tagged()
}

pub(crate) fn ledger_entry<I>(
    status: &Value,
    doc: &Value,
    entries: &BTreeMap<(String, String), Value>,
    local_failures: &Value,
    venue: &str,
    day: &str,
    now: DateTime<Utc>,
) -> Result<MarketCalendarEntry<I>> {
    let r = entries
        .get(&(venue.into(), day.into()))
        .context("official date absent")?;
    let decision = decision(status, doc, entries, local_failures, venue, day, now);
    let admissible = decision["date_admissible"] == true;
    let mut proof = CalendarProof::<I> {
        import: None,
        official: Some(crate::official_calendar_core::OfficialEvidence::<I> {
            generation_sha256: text(&doc["generation_sha256"]).into(),
            entry: r.clone(),
            observed: None,
            verified: admissible,
            health_failures: decision["failures"].clone(),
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
        proof.kind = text(&r["proof"]["kind"]).into();
        proof.proof_id = text(&r["proof"]["proof_sha256"]).into();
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
        proof,
        boundary_overrides: None,
        holiday_observation: None,
    })
}
