//! N14-A resolves a complete evidence set once, including post-validation reads.
//! A collapsed Unverified entry cannot stand in for its component evidence: it
//! loses direction and provenance. Replaying only ledger-bound sources avoids
//! borrowing a newer cache or guessing direction from a conflict source string.
use super::*;

#[derive(Default)]
pub(crate) struct CalendarAccumulator {
    pub(crate) evidence: BTreeMap<(String, String, String), Vec<MarketCalendarEntry>>,
}
impl CalendarAccumulator {
    pub(crate) fn push(&mut self, entry: MarketCalendarEntry) {
        self.evidence
            .entry((
                entry.market.clone(),
                entry.venue.clone(),
                entry.date.clone(),
            ))
            .or_default()
            .push(entry);
    }
    pub(crate) fn extend(&mut self, entries: impl IntoIterator<Item = MarketCalendarEntry>) {
        for entry in entries {
            self.push(entry);
        }
    }
    pub(crate) fn finalize(self) -> BTreeMap<(String, String, String), MarketCalendarEntry> {
        self.evidence
            .into_iter()
            .map(|(key, entries)| (key, resolve_calendar_evidence(entries)))
            .collect()
    }
}

pub(crate) fn resolve_calendar_evidence(
    mut evidence: Vec<MarketCalendarEntry>,
) -> MarketCalendarEntry {
    assert!(!evidence.is_empty());
    evidence.sort_by_key(|entry| (entry.source.clone(), entry.proof.proof_id.clone()));
    evidence.dedup();
    let confirmed: Vec<_> = evidence
        .iter()
        .filter(|entry| entry.state.is_confirmed())
        .collect();
    let conflict =
        confirmed.iter().any(|e| e.state.is_open()) && confirmed.iter().any(|e| !e.state.is_open());
    let projected: Vec<_> = evidence
        .iter()
        .filter(|e| {
            matches!(
                e.state,
                CalendarState::RuleProjectedOpen | CalendarState::RuleProjectedClosed
            )
        })
        .collect();
    let mut selected = confirmed
        .first()
        .or(projected.first())
        .copied()
        .unwrap_or(&evidence[0]);
    // N1: a rule-only boundary notice keeps its lower grade. A date-only open
    // observation cannot promote that window to a confirmed trading schedule.
    // CAL-0b: KRX daily observations confirm the date independently of hours.
    // Keep their boundary empty; live/settlement readers use the separately
    // validated rule schedule without casting it to confirmed history.
    if !conflict
        && selected.state == CalendarState::ConfirmedOpen
        && !(selected.market == "kr"
            && selected.venue == "krx"
            && selected.boundary_overrides.is_none())
    {
        if let Some(rule) = projected.iter().find(|rule| {
            rule.state == CalendarState::RuleProjectedOpen
                && !crate::calendar_rules::same_boundary_values(selected, rule)
        }) {
            selected = rule;
        }
    }
    let mut result = selected.clone();
    let observation = evidence
        .iter()
        .filter_map(|e| e.holiday_observation.as_ref())
        .max_by_key(|o| (&o.coverage.observed_at, &o.proof.proof_id))
        .cloned();
    let active: Vec<_> = evidence
        .iter()
        .filter(|e| {
            if e.holiday_observation.is_some() {
                return true;
            }
            if conflict {
                return e.state.is_confirmed();
            }
            if selected.state.is_confirmed() {
                return e.state.is_confirmed();
            }
            if selected.state != CalendarState::Unverified {
                return e.state == selected.state;
            }
            e.state == CalendarState::Unverified
        })
        .collect();
    if conflict {
        result.state = CalendarState::Unverified;
        result.source = "calendar:evidence-conflict:confirmed_open".into();
        result.boundary_overrides = None;
    }
    result.basis = result.state.basis().into();
    result.holiday_observation = observation;
    if active.len() > 1 {
        let kind = if conflict {
            "calendar_evidence_conflict"
        } else if active
            .iter()
            .any(|e| e.state == CalendarState::Unverified && e.holiday_observation.is_some())
        {
            "calendar_with_holiday_metadata"
        } else {
            "calendar_evidence_agreement"
        };
        result.proof = active
            .iter()
            .skip(1)
            .fold(active[0].proof.clone(), |proof, e| {
                combine_calendar_proofs_kind(kind, &proof, &e.proof)
            });
    }
    result
}

fn bound_proof(candidate: &CalendarProof, published: &CalendarProof) -> bool {
    [
        (
            &candidate.provider_record_refs,
            &published.provider_record_refs,
        ),
        (&candidate.raw_response_refs, &published.raw_response_refs),
        (&candidate.request_hashes, &published.request_hashes),
        (&candidate.response_hashes, &published.response_hashes),
        (&candidate.end_proofs, &published.end_proofs),
        (&candidate.source_refs, &published.source_refs),
        (&candidate.source_row_hashes, &published.source_row_hashes),
    ]
    .iter()
    .all(|(values, retained)| values.iter().all(|v| retained.contains(v)))
}

pub(crate) fn replay_holiday_entry(
    root: &Path,
    entry: &MarketCalendarEntry,
    writer: &str,
) -> Result<MarketCalendarEntry> {
    let replayed = replay_holiday_evidence(root, entry, writer)?;
    // A surviving weekend rule must not erase a missing/changed opposing fact.
    if (weekend_rules::tagged(entry) || kr_provider::tagged(entry))
        && replayed.proof.proof_id != entry.proof.proof_id
    {
        return Ok(invalid_holiday_entry(entry));
    }
    Ok(replayed)
}

fn replay_holiday_evidence(
    root: &Path,
    entry: &MarketCalendarEntry,
    writer: &str,
) -> Result<MarketCalendarEntry> {
    let weekend = weekend_rules::tagged(entry);
    // Official agreement replay also retains pure legacy KR observations.
    // Admission still comes from the exact bound CSV/provider/NXT raw below.
    let kr_observation = entry.market == "kr"
        && (entry.venue == "nxt"
            || entry.venue == "krx"
                && ["001", "101", "301"].iter().all(|s| {
                    entry
                        .proof
                        .source_refs
                        .contains(&format!("candle-store/index/krx/D/{s}.csv"))
                }));
    if (!weekend
        && !kr_provider::tagged(entry)
        && !kr_observation
        && (entry.market != "us" || entry.venue != "regular"))
        || !valid_yyyymmdd(&entry.date)
    {
        return Ok(invalid_holiday_entry(entry));
    }
    let mut evidence = Vec::new();
    let published = &entry.proof;
    // Bind the entire union before using any surviving source. The existing
    // CalendarProof serialization/hash algorithm is deliberately unchanged.
    if finalize_calendar_proof(published.clone()).proof_id != published.proof_id {
        return Ok(invalid_holiday_entry(entry));
    }
    if weekend {
        let Ok(rules) = weekend_rules::restore(entry) else {
            return Ok(invalid_holiday_entry(entry));
        };
        evidence.extend(rules);
        if entry.proof.kind == weekend_rules::KIND {
            return Ok(resolve_calendar_evidence(evidence));
        }
    }
    if entry.market == "kr" {
        // Restore only facts bound by this published union. Neither a newer
        // cache nor a projected schedule can replace a missing component.
        let mut candidates = CalendarAccumulator::default();
        if entry.venue == "krx" {
            // Only published records may contribute; never borrow a newer cache.
            for reference in &published.provider_record_refs {
                if !reference.starts_with(kr_provider::PREFIX)
                    || reference[kr_provider::PREFIX.len()..].contains('/')
                {
                    continue;
                }
                let raw = match replay_cache::read(root.join(reference)) {
                    Ok(raw) => raw,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e.into()),
                };
                if let Ok(record) = serde_json::from_slice::<ProviderCalendarRecord>(&raw) {
                    candidates.extend(kr_provider::entries(root, reference, &record)?);
                }
            }
            let refs = CALENDAR_EVIDENCE_INDEX_SYMBOLS
                .map(|s| format!("candle-store/index/krx/D/{s}.csv"));
            if refs.iter().all(|r| published.source_refs.contains(r)) {
                match index_intersection(&refs.clone().map(|r| root.join(r)), None) {
                    Ok(mut rows) => {
                        if let Some(hashes) = rows.remove(&entry.date) {
                            candidates.push(MarketCalendarEntry {
                                state: CalendarState::ConfirmedOpen,
                                basis: "confirmed".into(),
                                source: "ls:kr-index-three-way-intersection".into(),
                                proof: calendar_proof(
                                    "ls_kr_index_three_way_intersection",
                                    refs.to_vec(),
                                    hashes,
                                ),
                                boundary_overrides: None,
                                holiday_observation: None,
                                ..entry.clone()
                            });
                        }
                    }
                    Err(e) if is_calendar_io_failure(&e) => return Err(e),
                    Err(_) => (),
                }
            }
        } else if entry.venue == "nxt"
            && published
                .source_refs
                .iter()
                .any(|r| r.starts_with("nxt-archiver/"))
        {
            let mut nxt = BTreeMap::new();
            apply_nxt_calendar(root, &mut nxt)?;
            candidates.extend(nxt.into_values());
        }
        if let Some(bound) = candidates.evidence.remove(&(
            entry.market.clone(),
            entry.venue.clone(),
            entry.date.clone(),
        )) {
            evidence.extend(
                bound
                    .into_iter()
                    .filter(|e| bound_proof(&e.proof, published)),
            );
        }
        return Ok(if evidence.is_empty() {
            invalid_holiday_entry(entry)
        } else {
            resolve_calendar_evidence(evidence)
        });
    }
    let seed_refs = [
        "candle-store/index/us/D/SPI@SPX.csv",
        "candle-store/index/us/D/DJI@DJI.csv",
    ];
    if entry.market == "us"
        && entry.venue == "regular"
        && seed_refs
            .iter()
            .all(|r| published.source_refs.iter().any(|v| v == r))
    {
        let seed = index_intersection(&seed_refs.map(|r| root.join(r)), Some("20120101"));
        match seed {
            Ok(mut rows) => {
                if let Some(hashes) = rows.remove(&entry.date) {
                    let proof = calendar_proof(
                        "ls_us_spx_dji_intersection",
                        seed_refs.map(str::to_owned).to_vec(),
                        hashes,
                    );
                    if bound_proof(&proof, published) {
                        evidence.push(MarketCalendarEntry {
                            basis: "confirmed".into(),
                            state: CalendarState::ConfirmedOpen,
                            source: "ls:SPX-DJI-intersection".into(),
                            proof,
                            holiday_observation: None,
                            boundary_overrides: None,
                            ..entry.clone()
                        });
                    }
                }
            }
            Err(e) if is_calendar_io_failure(&e) => return Err(e),
            Err(_) => (),
        }
    }
    let mut records = Vec::new();
    for provider in ["kis-us", "ls-us"] {
        let reference = format!(
            "shared/market-calendar/provider-cache/{provider}/{}.json",
            entry.date
        );
        if !published.provider_record_refs.contains(&reference) {
            continue;
        }
        let raw = match replay_cache::read(root.join(&reference)) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("read calendar evidence {reference}")),
        };
        let Ok(record) = serde_json::from_slice::<ProviderCalendarRecord>(&raw) else {
            continue;
        };
        if !PROVIDER_CACHE_READ_VERSIONS.contains(&record.schema_version)
            || record.date != entry.date
            || record.market != "us"
            || record.venue != "regular"
            || !record.schema_ok
        {
            continue;
        }
        let proof = provider_calendar_proof(
            "us_exact_date_provider",
            &[(reference.clone(), record.clone())],
        );
        if !bound_proof(&proof, published) {
            continue;
        }
        if !validate_us_provider_raw(root, provider, &record)? {
            continue;
        }
        records.push((reference, record));
    }
    let positive = records.iter().any(|(_, r)| r.exact_positive_rows > 0);
    let ls_zero = records.iter().any(|(_, r)| {
        r.provider == "ls" && r.completed && r.error_class.is_empty() && r.exact_positive_rows == 0
    });
    if positive || ls_zero || !records.is_empty() {
        let direct = provider_calendar_proof("us_exact_date_provider", &records);
        let (state, source, proof) = if positive {
            (
                CalendarState::ConfirmedOpen,
                "kis-or-ls:exact-date-positive".into(),
                direct,
            )
        } else if ls_zero {
            (
                CalendarState::ConfirmedClosed,
                "ls:exact-date-zero".into(),
                direct,
            )
        } else {
            (CalendarState::Unverified, "ls:unverified".into(), direct)
        };
        evidence.push(MarketCalendarEntry {
            state,
            source,
            proof,
            basis: state.basis().into(),
            holiday_observation: None,
            boundary_overrides: None,
            ..entry.clone()
        });
    }
    if let Some(observation) = &entry.holiday_observation {
        let valid = validate_holiday_observation(
            root,
            &entry.market,
            &entry.venue,
            &entry.date,
            observation,
        );
        if let Err(error) = &valid {
            if is_calendar_io_failure(error) {
                return Err(valid.unwrap_err());
            }
        }
        if writer == HOLIDAY_WRITER_REVISION && valid.is_ok() {
            // Rebuild the exact original proof from a bound, validated manifest.
            for reference in &published.provider_record_refs {
                let prefix = "shared/market-calendar/provider-cache/finnhub-us-holiday/";
                let Some(date) = reference
                    .strip_prefix(prefix)
                    .and_then(|r| r.strip_suffix(".json"))
                else {
                    continue;
                };
                if !valid_yyyymmdd(date) {
                    continue;
                }
                let raw = match replay_cache::read(root.join(reference)) {
                    Ok(raw) => raw,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e).context("read Finnhub ledger-bound manifest"),
                };
                let Ok(record) = serde_json::from_slice::<ProviderCalendarRecord>(&raw) else {
                    continue;
                };
                if record.date != date
                    || record.holiday_observations.get(&entry.date) != Some(observation)
                {
                    continue;
                }
                match validate_finnhub_snapshot(root, &record) {
                    Ok(()) => (),
                    Err(e) if is_calendar_io_failure(&e) => return Err(e),
                    Err(_) => continue,
                }
                let full = observation.kind == "full_close";
                let proof = provider_calendar_proof(
                    if full {
                        "finnhub_explicit_full_close"
                    } else {
                        "finnhub_early_close_metadata"
                    },
                    &[(reference.clone(), record)],
                );
                if bound_proof(&proof, published) {
                    evidence.push(MarketCalendarEntry {
                        state: if full {
                            CalendarState::ConfirmedClosed
                        } else {
                            CalendarState::Unverified
                        },
                        source: FINNHUB_HOLIDAY_SOURCE.into(),
                        proof,
                        boundary_overrides: None,
                        ..entry.clone()
                    });
                }
            }
        }
    }
    if evidence.is_empty() {
        return Ok(invalid_holiday_entry(entry));
    }
    Ok(resolve_calendar_evidence(evidence))
}
fn invalid_holiday_entry(entry: &MarketCalendarEntry) -> MarketCalendarEntry {
    MarketCalendarEntry {
        state: CalendarState::Unverified,
        basis: "unverified".into(),
        source: "finnhub:invalid-holiday-observation".into(),
        proof: calendar_proof("invalid_holiday_observation", vec![], vec![]),
        boundary_overrides: None,
        holiday_observation: None,
        ..entry.clone()
    }
}

// The retained raw must reproduce the provider's claimed exact-date row counts
// and terminal proof. A hash-valid payload alone cannot validate mutable manifest
// counters. This mirrors the existing Go parsers, using their local API contract.
pub(super) fn validate_us_provider_raw(
    root: &Path,
    provider: &str,
    record: &ProviderCalendarRecord,
) -> Result<bool> {
    if !PROVIDER_CACHE_READ_VERSIONS.contains(&record.schema_version)
        || record.market != "us"
        || record.venue != "regular"
        || !record.schema_ok
        || record.raw_response_ref
            != format!("shared/market-calendar/provider-raw/{}.json", record.response_hash)
    {
        return Ok(false);
    }
    let raw = match replay_cache::read(root.join(&record.raw_response_ref)) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => {
            return Err(e).with_context(|| format!("read calendar raw {}", record.raw_response_ref))
        }
    };
    Ok(sha256_hex(&raw) == record.response_hash && replay_us_record(provider, record, &raw))
}

fn replay_us_record(provider: &str, record: &ProviderCalendarRecord, raw: &[u8]) -> bool {
    let r = record;
    if sha256_hex(&serde_json::to_vec(&r.request).unwrap()) != r.request_hash {
        return false;
    }
    let Ok(payload) = serde_json::from_slice::<serde_json::Value>(raw) else {
        return false;
    };
    let string = |v: &serde_json::Value, keys: &[&str]| -> String {
        keys.iter()
            .filter_map(|k| v.get(k))
            .find_map(|v| match v {
                serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().into()),
                serde_json::Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .unwrap_or_default()
    };
    let (rows, date_keys, price_keys, complete, end): (
        &Vec<serde_json::Value>,
        &[&str],
        &[&str],
        bool,
        &str,
    );
    if provider == "kis-us" {
        if r.provider != "kis"
            || r.endpoint != "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice"
            || r.tr != "FHKST03030100"
            || r.request.get("FID_INPUT_DATE_1") != Some(&r.date)
            || r.request.get("FID_INPUT_DATE_2") != Some(&r.date)
            || string(&payload, &["rt_cd"]) != "0"
            || payload.get("output1").is_none()
        {
            return false;
        }
        let Some(values) = payload["output2"].as_array() else {
            return false;
        };
        if matches!(r.tr_cont.trim().to_ascii_uppercase().as_str(), "M" | "F") {
            return false;
        }
        rows = values;
        date_keys = &["xymd", "stck_bsop_date", "date"];
        price_keys = &["clos", "close", "ovrs_nmix_prpr"];
        complete = true;
        end = "exact_date_single_page";
    } else {
        if r.provider != "ls"
            || r.endpoint != "/overseas-stock/chart"
            || r.tr != "g3204"
            || r.request.get("sdate") != Some(&r.date)
            || r.request.get("edate") != Some(&r.date)
        {
            return false;
        }
        let code = string(&payload, &["rsp_cd"]);
        // IGW40011 can report a qrycnt type error, not a completed empty query.
        if !matches!(code.as_str(), "00000" | "00001" | "00136")
            || payload.get("g3204OutBlock").is_none()
        {
            return false;
        }
        let Some(values) = payload["g3204OutBlock1"].as_array() else {
            return false;
        };
        rows = values;
        date_keys = &["date"];
        price_keys = &["close", "price"];
        let cursor = string(&payload["g3204OutBlock"], &["cts_date"]);
        let sentinel = cursor.len() >= 6 && cursor.bytes().all(|b| b == b'9');
        let terminal = r.tr_cont.trim().eq_ignore_ascii_case("N");
        complete = terminal || sentinel;
        end = if terminal {
            "tr_cont_n"
        } else if sentinel {
            "cursor_sentinel"
        } else {
            ""
        };
    }
    if rows.iter().any(|row| string(row, date_keys) != r.date) {
        return false;
    }
    let positives = rows
        .iter()
        .filter(|row| {
            price_keys.iter().any(|k| {
                string(row, &[k])
                    .replace(',', "")
                    .parse::<f64>()
                    .is_ok_and(|v| v > 0.0)
            })
        })
        .count();
    positives == r.exact_positive_rows
        && rows.len() == r.rows_total
        && complete == r.completed
        && end == r.end_proof
}

#[cfg(test)]
#[test]
fn p8_us_calendar_type_error_and_normal_replay_contract() {
    // Same HTTP 200 payloads and claimed metadata as the Go mock contract test.
    for (kind, raw, rows, end, expected) in [
        (
            "qrycnt-error",
            r#"{"rsp_cd":"IGW40011","rsp_msg":"요청건수(최대-압축:2000비압축:500)(qrycnt) data type을 확인하세요."}"#,
            0,
            "provider_no_data",
            CalendarState::Unverified,
        ),
        (
            "zero",
            r#"{"rsp_cd":"00000","rsp_msg":"ok","g3204OutBlock":{"cts_date":"99999999"},"g3204OutBlock1":[]}"#,
            0,
            "tr_cont_n",
            CalendarState::ConfirmedClosed,
        ),
        (
            "positive",
            r#"{"rsp_cd":"00000","rsp_msg":"ok","g3204OutBlock":{"cts_date":"99999999"},"g3204OutBlock1":[{"date":"20261005","close":"650.10"}]}"#,
            1,
            "tr_cont_n",
            CalendarState::ConfirmedOpen,
        ),
    ] {
        let root = super::tests::temp_root(&format!("p8-us-type-{kind}"));
        let request = BTreeMap::from([
            ("sdate".into(), "20261005".into()),
            ("edate".into(), "20261005".into()),
            ("qrycnt".into(), "500".into()),
        ]);
        let response_hash = sha256_hex(raw.as_bytes());
        let record = ProviderCalendarRecord {
            schema_version: 2,
            provider: "ls".into(),
            market: "us".into(),
            venue: "regular".into(),
            date: "20261005".into(),
            endpoint: "/overseas-stock/chart".into(),
            tr: "g3204".into(),
            tr_cont: "N".into(),
            http_status: 200,
            request_hash: sha256_hex(&serde_json::to_vec(&request).unwrap()),
            request,
            raw_response_ref: format!("shared/market-calendar/provider-raw/{response_hash}.json"),
            response_hash,
            schema_ok: true,
            completed: true,
            end_proof: end.into(),
            exact_positive_rows: rows,
            rows_total: rows,
            ..Default::default()
        };
        let reference = "shared/market-calendar/provider-cache/ls-us/20261005.json";
        write_json_durable(&root.join(reference), &record).unwrap();
        super::tests::write(&root.join(&record.raw_response_ref), raw);
        let entry = MarketCalendarEntry {
            market: "us".into(),
            venue: "regular".into(),
            date: record.date.clone(),
            state: if rows > 0 {
                CalendarState::ConfirmedOpen
            } else {
                CalendarState::ConfirmedClosed
            },
            basis: "confirmed".into(),
            source: "ls:exact-date-zero".into(),
            proof: provider_calendar_proof(
                "us_exact_date_provider",
                &[(reference.into(), record.clone())],
            ),
            boundary_overrides: None,
            holiday_observation: None,
        };
        let replayed = replay_holiday_entry(&root, &entry, "").unwrap();
        let mut ledger = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: HOLIDAY_WRITER_REVISION.into(),
            generated_at: "2026-10-06T00:13:00Z".into(),
            entries: vec![entry],
        };
        replay_market_calendar(root.to_str().unwrap(), &mut ledger).unwrap();
        let mut produced = BTreeMap::new();
        apply_us_provider_cache(&root, &mut produced).unwrap();
        assert_eq!(produced.values().next().unwrap().state, expected, "{kind}: cache producer");
        assert_eq!(replayed.state, expected, "{kind}: ledger reader");
        assert_eq!(
            replay_us_record("ls-us", &record, raw.as_bytes()),
            kind != "qrycnt-error",
            "{kind}: raw replay"
        );
        assert_eq!(ledger.entries[0].state, expected, "{kind}: ledger replay dispatch");
        // Old provider-cache schema still carries verifiable raw evidence.
        if kind == "zero" {
            let mut legacy = record.clone();
            legacy.schema_version = 1;
            write_json_durable(&root.join(reference), &legacy).unwrap();
            apply_us_provider_cache(&root, &mut produced).unwrap();
            replay_market_calendar(root.to_str().unwrap(), &mut ledger).unwrap();
            assert_eq!(produced.values().next().unwrap().state, expected);
            assert_eq!(ledger.entries[0].state, expected);
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
#[test]
fn cal0f_kr_exact_reader_parity() {
    super::cal0f_tests::cal0f_production_and_replay_parity();
}
