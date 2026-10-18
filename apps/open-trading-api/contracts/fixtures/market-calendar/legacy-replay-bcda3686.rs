// Exact previous-reader replay from bcda3686; test-only rollback probe.
pub fn replay(root: &Path, l: &mut ledger::MarketCalendarLedger) -> Result<()> {
    let had_tagged = l.entries.iter().any(tagged);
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
    for e in &mut l.entries {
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
    for e in &mut l.entries {
        if !tagged(e) {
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
