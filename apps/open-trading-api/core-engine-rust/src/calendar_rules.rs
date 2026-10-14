//! N1 current/future rule evidence. Python owns the reviewed rule projection;
//! Rust validates its content-addressed inputs and alone publishes the ledger.
//! Historical C gates remain in market_date_entry/expected_periods. Promoting
//! projected dates to confirmed candles, or borrowing KRX for NXT, was rejected.
use crate::{
    calendar_contract::{self, Contract},
    data_integrity_ledger::{self, CalendarState, MarketCalendarEntry},
};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

pub(crate) fn collect_rule_projection(
    root: &Path,
    entries: &mut BTreeMap<(String, String, String), MarketCalendarEntry>,
) -> Result<()> {
    let path = root.join("nxt-archiver/calendar-rule-projection.json");
    let raw = match fs::read(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let mut document: Value = serde_json::from_slice(&raw)?;
    let revision = document
        .as_object_mut()
        .context("rule projection object")?
        .remove("projection_revision")
        .context("rule projection revision")?;
    if calendar_contract::hash(&[serde_json::to_vec(&document)?, vec![b'\n']].concat())
        != revision.as_str().unwrap_or("")
        || document["schema_version"] != 1
    {
        bail!("rule projection hash/schema mismatch");
    }
    let cutoff = document["confirmed_through"]
        .as_str()
        .context("rule cutoff")?;
    let horizon = document["horizon"].as_str().context("rule horizon")?;
    let source = document["source_revision"]
        .as_str()
        .context("rule source revision")?;
    data_integrity_ledger::read_nxt_raw(root, source)?;
    let projected: Vec<MarketCalendarEntry> = serde_json::from_value(document["entries"].clone())?;
    if projected.len() > 7320 {
        bail!("rule projection cap exceeded");
    }
    let contract = Contract::load()?;
    let mut seen = BTreeSet::new();
    for entry in projected {
        let key = (
            entry.market.clone(),
            entry.venue.clone(),
            entry.date.clone(),
        );
        // CAL-0a's independent Rust producer normally supplies this evidence.
        // A retained projection may carry it only with the full rule validator;
        // this is not permission to promote any other projected proof kind.
        if entry.proof.kind == data_integrity_ledger::weekend_rules::KIND {
            data_integrity_ledger::weekend_rules::restore(&entry)?;
            if entry.date.as_str() > horizon || !seen.insert(key.clone()) {
                bail!("weekend projection coordinate mismatch");
            }
            entries.insert(key, entry);
            continue;
        }
        if entry.market != "kr"
            || !matches!(entry.venue.as_str(), "nxt" | "krx")
            || entry.date.as_str() <= cutoff
            || entry.date.as_str() > horizon
            || !seen.insert(key.clone())
        {
            bail!("rule projection coordinate mismatch");
        }
        if entry.basis != entry.state.basis()
            || !matches!(
                entry.state,
                CalendarState::RuleProjectedOpen
                    | CalendarState::RuleProjectedClosed
                    | CalendarState::Unverified
            )
        {
            bail!("rule projection basis mismatch");
        }
        if entry.proof.proof_id.is_empty()
            || entry.proof.source_refs.len() != entry.proof.source_row_hashes.len()
            || !entry.proof.source_row_hashes.iter().any(|h| h == source)
        {
            bail!("rule projection source missing");
        }
        for (reference, hash) in entry
            .proof
            .source_refs
            .iter()
            .zip(&entry.proof.source_row_hashes)
        {
            if reference != &format!("nxt-archiver/calendar-raw/{hash}.json") {
                bail!("rule source path mismatch");
            }
            data_integrity_ledger::read_nxt_raw(root, hash)?;
        }
        let mut proof = serde_json::to_value(&entry.proof)?;
        proof["proof_id"] = Value::String(String::new());
        if calendar_contract::hash(&[serde_json::to_vec(&proof)?, vec![b'\n']].concat())
            != entry.proof.proof_id
        {
            bail!("rule proof identity mismatch");
        }
        data_integrity_ledger::validate_boundary(&contract, &entry)?;
        entries.insert(key, entry);
    }
    Ok(())
}

// Legacy callers and tests use the same final resolver as reconciliation.
#[cfg(test)]
pub(crate) fn apply_rule_projection(
    root: &Path,
    entries: &mut BTreeMap<(String, String, String), MarketCalendarEntry>,
) -> Result<()> {
    let mut rules = BTreeMap::new();
    collect_rule_projection(root, &mut rules)?;
    let mut accumulator = data_integrity_ledger::calendar_resolver::CalendarAccumulator::default();
    accumulator.extend(std::mem::take(entries).into_values());
    accumulator.extend(rules.into_values());
    *entries = accumulator.finalize();
    record_resolved_mismatches(root, entries)
}

pub(crate) fn record_resolved_mismatches(
    root: &Path,
    entries: &BTreeMap<(String, String, String), MarketCalendarEntry>,
) -> Result<()> {
    let mut rules = BTreeMap::new();
    collect_rule_projection(root, &mut rules)?;
    for (key, projected) in rules {
        if let Some(confirmed) = entries.get(&key).filter(|e| e.state.is_confirmed()) {
            if projected.state != CalendarState::Unverified
                && confirmed.state.is_open() != projected.state.is_open()
            {
                record_mismatch(root, confirmed, &projected)?;
            }
        }
    }
    // Compare the previous published projection to newly confirmed facts too,
    // even when the advancing projection no longer includes the confirmed date.
    if let Ok(previous) = data_integrity_ledger::load_market_calendar(&root.to_string_lossy()) {
        for old in previous
            .entries
            .into_iter()
            .filter(|e| e.basis == "rule_projected")
        {
            if let Some(new) = entries
                .get(&(old.market.clone(), old.venue.clone(), old.date.clone()))
                .filter(|e| e.state.is_confirmed())
            {
                if new.state.is_open() != old.state.is_open()
                    || (!needs_rule_schedule(new) && !same_boundary_values(new, &old))
                {
                    record_mismatch(root, new, &old)?;
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn same_boundary_values(
    left: &MarketCalendarEntry,
    right: &MarketCalendarEntry,
) -> bool {
    match (&left.boundary_overrides, &right.boundary_overrides) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.timezone == b.timezone
                && a.windows == b.windows
                && a.suppressed_windows == b.suppressed_windows
        }
        _ => false,
    }
}

pub(crate) fn needs_rule_schedule(date: &MarketCalendarEntry) -> bool {
    !crate::official_calendar::tagged(date)
        && date.market == "kr"
        && date.venue == "krx"
        && date.state == CalendarState::ConfirmedOpen
        && date.boundary_overrides.is_none()
}

/// Date confirmation does not certify exchange hours. A KRX date-only fact
/// borrows the separately validated open schedule at its original rule grade.
/// Confirmed boundaries, closed dates, conflicts and other venues stay intact.
pub(crate) fn schedule_entry<'a>(
    date: &'a MarketCalendarEntry,
    rules: &'a BTreeMap<(String, String, String), MarketCalendarEntry>,
) -> &'a MarketCalendarEntry {
    if needs_rule_schedule(date) {
        if let Some(rule) = rules
            .get(&(date.market.clone(), date.venue.clone(), date.date.clone()))
            .filter(|rule| rule.state == CalendarState::RuleProjectedOpen)
        {
            return rule;
        }
    }
    date
}

fn record_mismatch(
    root: &Path,
    confirmed: &MarketCalendarEntry,
    projected: &MarketCalendarEntry,
) -> Result<()> {
    let evidence = serde_json::json!({"kind":"rule_projection_mismatch","confirmed":confirmed,"projected":projected});
    let bytes = serde_json::to_vec(&evidence)?;
    let id = calendar_contract::hash(&bytes);
    let directory = root.join("shared/market-calendar/rule-mismatches");
    fs::create_dir_all(&directory)?;
    fs::write(directory.join(format!("{id}.json")), bytes)?;
    tracing::error!(market=%confirmed.market,venue=%confirmed.venue,date=%confirmed.date,proof=%id,"calendar rule projection disagrees with confirmed evidence");
    Ok(())
}

/// Public live-date seam. Projected dates may authorize current operations;
/// the historical reader continues to require confirmed evidence and C.
pub fn market_live_entry(
    root: &str,
    market: &str,
    venue: &str,
    date: &str,
) -> Result<MarketCalendarEntry> {
    let snapshot = data_integrity_ledger::live_snapshot::load(root)?;
    let entry = snapshot.entry(market, venue, date)?;
    validate_live_entry(&snapshot.contract, &entry)?;
    Ok(entry)
}

/// Same live admission for an immutable request snapshot; no confirmed cast.
pub(crate) fn validate_live_entry(contract: &Contract, entry: &MarketCalendarEntry) -> Result<()> {
    if entry.state == CalendarState::Unverified || entry.proof.proof_id.is_empty() {
        bail!("calendar_unverified");
    }
    if !entry.basis.is_empty() && entry.basis != entry.state.basis()
        || !entry.state.is_confirmed() && entry.basis != "rule_projected"
    {
        bail!("calendar_basis_mismatch");
    }
    if crate::official_calendar::tagged(entry) {
        if !crate::official_calendar::admitted(entry) {
            bail!("official date unverified");
        }
        if entry.state.is_open() {
            crate::official_calendar::windows(entry, contract)?;
        }
    }
    data_integrity_ledger::validate_boundary(contract, entry)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct TestRoot(std::path::PathBuf);
    impl TestRoot {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn setup() -> TestRoot {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let temp = TestRoot(std::env::temp_dir().join(format!(
            "n1-rule-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        )));
        let root = temp.path().join("nxt-archiver");
        fs::create_dir_all(root.join("calendar-raw")).unwrap();
        let fixtures = calendar_contract::contract_dir().join("fixtures/nxt-calendar");
        for item in fs::read_dir(fixtures.join("calendar-raw")).unwrap() {
            let item = item.unwrap();
            fs::copy(
                item.path(),
                root.join("calendar-raw").join(item.file_name()),
            )
            .unwrap();
        }
        fs::copy(
            fixtures.join("rule-projection-fixture.json"),
            root.join("calendar-rule-projection.json"),
        )
        .unwrap();
        temp
    }
    #[test]
    fn rule_projection_is_live_only_and_confirmed_promotion_records_mismatch() {
        let temp = setup();
        let root = temp.path();
        let mut entries = BTreeMap::new();
        apply_rule_projection(root, &mut entries).unwrap();
        assert_eq!(
            entries[&("kr".into(), "nxt".into(), "20260907".into())].state,
            CalendarState::RuleProjectedOpen
        );
        let ledger = data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
            generated_at: "test".into(),
            entries: entries.values().cloned().collect(),
        };
        data_integrity_ledger::write_market_ledger(
            root,
            &ledger,
            calendar_contract::MAX_MARKET_BYTES,
            calendar_contract::MAX_MARKET_ENTRIES,
        )
        .unwrap();
        assert_eq!(
            market_live_entry(root.to_str().unwrap(), "kr", "nxt", "20260907")
                .unwrap()
                .basis,
            "rule_projected"
        );
        assert!(market_live_entry(root.to_str().unwrap(), "kr", "krx", "20260907").is_err());
        assert!(data_integrity_ledger::market_date_entry(
            root.to_str().unwrap(),
            "kr",
            "nxt",
            "20260907"
        )
        .is_err());
        let mut confirmed = entries[&("kr".into(), "nxt".into(), "20260907".into())].clone();
        confirmed.state = CalendarState::ConfirmedClosed;
        confirmed.basis.clear();
        entries.insert(("kr".into(), "nxt".into(), "20260907".into()), confirmed);
        apply_rule_projection(root, &mut entries).unwrap();
        assert_eq!(
            entries[&("kr".into(), "nxt".into(), "20260907".into())].state,
            CalendarState::ConfirmedClosed
        );
        assert!(
            fs::read_dir(root.join("shared/market-calendar/rule-mismatches"))
                .unwrap()
                .next()
                .is_some()
        );
    }
    #[test]
    fn krx_verified_sources_open_monday_live_but_never_confirm_candles() {
        let temp = setup();
        fs::copy(
            calendar_contract::contract_dir()
                .join("fixtures/nxt-calendar/krx-rule-projection-fixture.json"),
            temp.path()
                .join("nxt-archiver/calendar-rule-projection.json"),
        )
        .unwrap();
        let mut entries = BTreeMap::new();
        apply_rule_projection(temp.path(), &mut entries).unwrap();
        let key = ("kr".into(), "krx".into(), "20260907".into());
        assert_eq!(entries[&key].state, CalendarState::RuleProjectedOpen);
        assert_eq!(entries[&key].proof.request_hashes.len(), 4);
        let ledger = data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
            generated_at: "test".into(),
            entries: entries.values().cloned().collect(),
        };
        data_integrity_ledger::write_market_ledger(
            temp.path(),
            &ledger,
            calendar_contract::MAX_MARKET_BYTES,
            calendar_contract::MAX_MARKET_ENTRIES,
        )
        .unwrap();
        assert_eq!(
            market_live_entry(temp.path().to_str().unwrap(), "kr", "krx", "20260907")
                .unwrap()
                .basis,
            "rule_projected"
        );
        assert!(data_integrity_ledger::market_date_entry(
            temp.path().to_str().unwrap(),
            "kr",
            "krx",
            "20260907"
        )
        .is_err());
        let mut confirmed = entries[&key].clone();
        confirmed.state = CalendarState::ConfirmedClosed;
        confirmed.basis.clear();
        entries.insert(key.clone(), confirmed);
        apply_rule_projection(temp.path(), &mut entries).unwrap();
        assert_eq!(entries[&key].state, CalendarState::ConfirmedClosed);
        assert!(
            fs::read_dir(temp.path().join("shared/market-calendar/rule-mismatches"))
                .unwrap()
                .next()
                .is_some()
        );
    }
    #[test]
    fn n14_a_krx_annual_fixture_closes_20260924_and_supports_20260928_open() {
        let temp = setup();
        fs::copy(
            calendar_contract::contract_dir()
                .join("fixtures/nxt-calendar/krx-rule-projection-fixture.json"),
            temp.path()
                .join("nxt-archiver/calendar-rule-projection.json"),
        )
        .unwrap();
        let mut entries = BTreeMap::new();
        apply_rule_projection(temp.path(), &mut entries).unwrap();
        assert_eq!(
            entries[&("kr".into(), "krx".into(), "20260924".into())].state,
            CalendarState::RuleProjectedClosed
        );
        let raw = data_integrity_ledger::read_nxt_raw(
            temp.path(),
            "89ccce131de8d0c4baa6a30d62b7d2e8e3bdc872c71a21d7d81d4b667330d384",
        )
        .unwrap();
        let annual: Value = serde_json::from_slice(&raw).unwrap();
        let listed = annual["block1"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["calnd_dd"].as_str().unwrap())
            .collect::<BTreeSet<_>>();
        assert!(listed.contains("2026-09-24"));
        assert!(!listed.contains("2026-09-28"));
        assert_eq!(
            chrono::NaiveDate::parse_from_str("2026-09-28", "%Y-%m-%d")
                .unwrap()
                .format("%A")
                .to_string(),
            "Monday"
        );
        // Python owns rule generation and separately asserts this exact date as
        // rule_projected_open; Rust verifies the same annual raw/proof chain.
    }
    #[test]
    fn tampered_projection_retains_previous_entries() {
        let temp = setup();
        let path = temp
            .path()
            .join("nxt-archiver/calendar-rule-projection.json");
        let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        value["entries"][0]["state"] = Value::String("rule_projected_open".into());
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        let mut entries = BTreeMap::new();
        assert!(apply_rule_projection(temp.path(), &mut entries).is_err());
        assert!(entries.is_empty());
    }
}
