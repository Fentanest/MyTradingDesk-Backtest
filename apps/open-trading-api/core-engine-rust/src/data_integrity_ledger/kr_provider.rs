//! CAL-0f mirrors Go market_calendar_kr_exact.go. Completed/schema_ok from old
//! one-call records are diagnostics; only bound raw first-page rows prove dates.
use super::*;
pub(super) const PREFIX: &str = "shared/market-calendar/provider-cache/kis-kr/";

pub(super) fn tagged(e: &MarketCalendarEntry) -> bool {
    e.market == "kr"
        && e.venue == "krx"
        && e.proof
            .provider_record_refs
            .iter()
            .any(|r| r.starts_with(PREFIX))
}

pub(super) fn entries(
    root: &Path,
    reference: &str,
    r: &ProviderCalendarRecord,
) -> Result<Vec<MarketCalendarEntry>> {
    let e = MarketCalendarEntry {
        market: "kr".into(),
        venue: "krx".into(),
        date: r.date.clone(),
        state: CalendarState::Unverified,
        basis: "unverified".into(),
        source: "kis:CTCA0903R/opnd_yn".into(),
        proof: provider_calendar_proof("kis_ctca0903r_opnd_yn", &[(reference.into(), r.clone())]),
        boundary_overrides: None,
        holiday_observation: None,
    };
    let invalid = || vec![e.clone()];
    if !PROVIDER_CACHE_READ_VERSIONS.contains(&r.schema_version)
        || r.provider != "kis"
        || r.market != "kr"
        || r.venue != "krx"
        || r.endpoint != "/uapi/domestic-stock/v1/quotations/chk-holiday"
        || r.tr != "CTCA0903R"
        || r.http_status != 200
        || r.provider_code != "0"
        || r.request.get("BASS_DT") != Some(&r.date)
        || ["CTX_AREA_FK", "CTX_AREA_NK"]
            .iter()
            .any(|k| r.request.get(*k).is_some_and(|v| !v.is_empty()))
        || sha256_hex(&serde_json::to_vec(&r.request)?) != r.request_hash
        || !matches!(r.error_class.as_str(), "" | "incomplete_continuation")
        || r.response_hash.len() != 64
        || r.raw_response_ref
            != format!(
                "shared/market-calendar/provider-raw/{}.json",
                r.response_hash
            )
    {
        return Ok(invalid());
    }
    let raw = match replay_cache::read(root.join(&r.raw_response_ref)) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(invalid()),
        Err(e) => return Err(e.into()),
    };
    if sha256_hex(&raw) != r.response_hash {
        return Ok(invalid());
    }
    let Ok(payload) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return Ok(invalid());
    };
    if payload["rt_cd"].as_str() != Some("0") {
        return Ok(invalid());
    }
    let rows = match &payload["output"] {
        serde_json::Value::Array(rows) => rows.clone(),
        row @ serde_json::Value::Object(_) => vec![row.clone()],
        _ => return Ok(invalid()),
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for row in rows {
        let date = row["bass_dt"].as_str().unwrap_or_default();
        let open = row["opnd_yn"].as_str().unwrap_or_default();
        if !valid_yyyymmdd(date) || !matches!(open, "Y" | "N") {
            return Ok(invalid());
        }
        if date != r.date || !seen.insert(open.to_owned()) {
            continue;
        }
        let mut c = e.clone();
        c.state = if open == "Y" {
            CalendarState::ConfirmedOpen
        } else {
            CalendarState::ConfirmedClosed
        };
        c.basis = "confirmed".into();
        out.push(c);
    }
    Ok(if out.is_empty() { invalid() } else { out })
}
