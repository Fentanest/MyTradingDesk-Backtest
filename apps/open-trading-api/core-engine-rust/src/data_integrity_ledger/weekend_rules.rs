//! CAL-0a: exchange-local regular weekends, independent of Python projections.
//! Material is retained in source_refs (not a filesystem path), so a union proof
//! can reconstruct the rule without a mutable catalog or a new proof schema.
use super::*;

pub(crate) const KIND: &str = "calendar_rule_confirmed_weekend";
const PREFIX: &str = "calendar-rule:weekend|";
const SOURCE: &str = "calendar-rule:weekend";

pub(crate) fn tagged(entry: &MarketCalendarEntry) -> bool {
    entry.proof.kind == KIND
        || entry.source == SOURCE
        || entry
            .proof
            .source_refs
            .iter()
            .any(|r| r.starts_with(PREFIX))
}

pub(crate) fn make(
    market: &str,
    venue: &str,
    date: &str,
    start: &str,
    end: &str,
) -> Result<MarketCalendarEntry> {
    let zone = match (market, venue) {
        ("kr", "krx" | "nxt") => "Asia/Seoul",
        ("us", "regular") => "America/New_York",
        _ => return Err(anyhow!("weekend rule axis")),
    };
    let day = NaiveDate::parse_from_str(date, "%Y%m%d")?;
    if ![date, start, end].into_iter().all(valid_yyyymmdd)
        || start > date
        || date > end
        || day.weekday().number_from_monday() < 6
    {
        return Err(anyhow!("weekend rule date/range"));
    }
    let material = format!("{PREFIX}v1|{market}|{venue}|{zone}|{start}|{end}|{date}");
    Ok(MarketCalendarEntry {
        basis: "confirmed".into(),
        market: market.into(),
        venue: venue.into(),
        date: date.into(),
        state: CalendarState::ConfirmedClosed,
        source: SOURCE.into(),
        proof: calendar_proof(
            KIND,
            vec![material.clone()],
            vec![sha256_hex(material.as_bytes())],
        ),
        boundary_overrides: None,
        holiday_observation: None,
    })
}

/// Validate every retained rule component, even after provider agreement/conflict.
pub(crate) fn restore(entry: &MarketCalendarEntry) -> Result<Vec<MarketCalendarEntry>> {
    if finalize_calendar_proof(entry.proof.clone()).proof_id != entry.proof.proof_id {
        return Err(anyhow!("weekend proof identity"));
    }
    let mut rules = Vec::new();
    for reference in entry
        .proof
        .source_refs
        .iter()
        .filter(|r| r.starts_with(PREFIX))
    {
        let p: Vec<_> = reference.split('|').collect();
        if p.len() != 8
            || p[1] != "v1"
            || p[2] != entry.market
            || p[3] != entry.venue
            || p[7] != entry.date
        {
            return Err(anyhow!("weekend rule coordinate/revision"));
        }
        let rule = make(p[2], p[3], p[7], p[5], p[6])?;
        if rule.proof.source_refs[0] != *reference
            || !entry
                .proof
                .source_row_hashes
                .contains(&rule.proof.source_row_hashes[0])
        {
            return Err(anyhow!("weekend rule timezone/material"));
        }
        rules.push(rule);
    }
    if rules.is_empty() || entry.basis != entry.state.basis() {
        return Err(anyhow!("weekend rule missing/basis"));
    }
    if entry.proof.kind == KIND && (rules.len() != 1 || *entry != rules[0]) {
        return Err(anyhow!("weekend rule standalone mismatch"));
    }
    Ok(rules)
}

/// Coverage comes from the axis' retained and freshly collected dates. Its
/// horizon includes the validated projection and today's explicit market zone.
/// No cutoff is moved, and no weekday is manufactured when coverage is sparse.
pub(crate) fn collect(
    root: &Path,
    now: DateTime<Utc>,
    acc: &mut CalendarAccumulator,
) -> Result<()> {
    let mut dates: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for (market, venue, date) in acc.evidence.keys() {
        dates
            .entry((market.clone(), venue.clone()))
            .or_default()
            .insert(date.clone());
    }
    match read_market_calendar_inputs(&root.to_string_lossy()) {
        Ok(old) => {
            for e in old.entries {
                if valid_yyyymmdd(&e.date) {
                    dates.entry((e.market, e.venue)).or_default().insert(e.date);
                }
            }
        }
        Err(e) if is_calendar_io_failure(&e) => return Err(e),
        Err(_) => (), // absent/invalid old output cannot prevent rebuilding from current inputs
    }
    // collect_rule_projection has already authenticated this document in reconcile.
    let projection = root.join("nxt-archiver/calendar-rule-projection.json");
    let horizon = if projection.exists() {
        let value: serde_json::Value = serde_json::from_slice(&fs::read(projection)?)?;
        value["horizon"]
            .as_str()
            .filter(|d| valid_yyyymmdd(d))
            .map(str::to_owned)
    } else {
        None
    };
    for (market, venue, zone) in [
        ("kr", "krx", chrono_tz::Asia::Seoul),
        ("kr", "nxt", chrono_tz::Asia::Seoul),
        ("us", "regular", chrono_tz::America::New_York),
    ] {
        let Some(axis) = dates.get(&(market.into(), venue.into())) else {
            continue;
        };
        let start = axis.first().unwrap();
        let today = now.with_timezone(&zone).format("%Y%m%d").to_string();
        let end = axis
            .last()
            .unwrap()
            .max(&today)
            .max(horizon.as_ref().unwrap_or(&today));
        let mut day = NaiveDate::parse_from_str(start, "%Y%m%d")?;
        let last = NaiveDate::parse_from_str(end, "%Y%m%d")?;
        if (last - day).num_days() > 366 * 200 {
            return Err(anyhow!("weekend coverage cap"));
        }
        while day <= last {
            if day.weekday().number_from_monday() >= 6 {
                acc.push(make(
                    market,
                    venue,
                    &day.format("%Y%m%d").to_string(),
                    start,
                    end,
                )?);
            }
            day = day.succ_opt().context("weekend date overflow")?;
        }
    }
    Ok(())
}
