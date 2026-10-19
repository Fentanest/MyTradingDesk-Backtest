//! CALIMP P3. The core remains the sole ledger writer. Public GETs only.
use super::*;
use std::fs;

const BASE: &str =
    "https://raw.githubusercontent.com/Fentanest/WorklazyTools/market-calendar-data/public/v1/";

fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    fs::create_dir_all(path.parent().context("parent")?)?;
    let tmp = path.with_extension("incoming");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(tmp, path)?;
    fs::File::open(path.parent().unwrap())?.sync_all()?;
    Ok(())
}
fn save_state(root: &Path, state: &Value) -> Result<()> {
    atomic(
        &root.join(STORE).join("state.json"),
        &serde_json::to_vec(state)?,
    )
}
fn manifest(raw: &[u8]) -> Result<Value> {
    let m: Value = serde_json::from_slice(raw)?;
    if m["schema_version"] != 1 || text(&m["generation_id"]).is_empty() || !m["scopes"].is_array() {
        bail!("import manifest schema")
    }
    let mut seen = BTreeSet::new();
    for f in m["files"].as_array().context("manifest files")? {
        let y = f["year"].as_u64().context("year")?;
        if f["path"] != format!("calendar-{y}.json")
            || !is_hash(text(&f["sha256"]))
            || !seen.insert(y)
        {
            bail!("import manifest file")
        }
    }
    if seen.is_empty() {
        bail!("empty import bundle")
    }
    Ok(m)
}
pub(super) fn record_manifest(state: &mut Value, m: &Value, raw: &[u8], now: DateTime<Utc>) {
    if !state["pending_downgrades"].is_object() {
        state["pending_downgrades"] = json!({});
    }
    for s in arr(&m["scopes"]) {
        if s["validity"] != "valid" || s["included"] != true {
            state["pending_downgrades"][format!("{}-{}", text(&s["venue"]), s["year"])] = s.clone();
        }
    }
    state["latest_manifest"] =
        json!({"sha256":hash(raw),"generation_id":m["generation_id"],"fetched_at":now});
}

/// Install immutable bytes first; state is the atomic publication point.
/// A repeated bundle keeps its proof clock. Failed downloads never advance it.
pub(super) fn install(
    root: &Path,
    state: &mut Value,
    m: &Value,
    raw: &[u8],
    files: &BTreeMap<String, Vec<u8>>,
    now: DateTime<Utc>,
) -> Result<()> {
    for f in arr(&m["files"]) {
        let bytes = files.get(text(&f["path"])).context("year missing")?;
        if hash(bytes) != text(&f["sha256"]) || !serde_json::from_slice::<Value>(bytes)?.is_array()
        {
            bail!("import year hash/schema")
        }
    }
    let id = hash(raw);
    let dir = root.join(STORE).join("bundles").join(&id);
    for (name, bytes) in files {
        atomic(&dir.join(name), bytes)?;
    }
    atomic(&dir.join("manifest.json"), raw)?;
    let downloaded = if state["current"]["bundle"] == id {
        state["current"]["downloaded_at"].clone()
    } else {
        json!(now)
    };
    let inventory: serde_json::Map<String, Value> = arr(&m["files"])
        .iter()
        .map(|f| (text(&f["path"]).into(), f["sha256"].clone()))
        .collect();
    let mut candidate = state.clone();
    candidate["current"] = json!({"bundle":id,"generation_id":m["generation_id"],"downloaded_at":downloaded,"files":inventory});
    candidate["bundle_scopes"] = json!({});
    if !candidate["scope_success"].is_object() {
        candidate["scope_success"] = json!({});
    }
    for s in arr(&m["scopes"]) {
        let key = format!("{}-{}", text(&s["venue"]), s["year"]);
        candidate["bundle_scopes"][&key] = s.clone();
        if s["validity"] == "valid" && s["included"] == true {
            if let Ok(at) = timestamp(&s["last_checked_at"]) {
                candidate["scope_success"][&key] = json!({"last_valid_checked_at":at.min(now),"generation_id":m["generation_id"],"evidence_generation":s["evidence_generation"]});
            }
        }
    }
    // An omitted scope cannot release an earlier explicit revocation.
    for scope in arr(&m["scopes"]) {
        if scope["validity"] == "valid" && scope["included"] == true {
            if let Some(pending) = candidate["pending_downgrades"].as_object_mut() {
                pending.remove(&format!("{}-{}", text(&scope["venue"]), scope["year"]));
            }
        }
    }
    candidate["last_success_download_at"] = json!(now);
    candidate["last_attempt"] = json!({"at":now,"ok":true,"error":null});
    let l = build(root, Bundle::with_state(root, candidate.clone())?, now)?;
    // Readers fail closed during the short two-file publication interval.
    save_state(root, &candidate)?;
    if let Err(e) = ledger::write_market_ledger(
        root,
        &l,
        calendar_contract::MAX_MARKET_BYTES,
        calendar_contract::MAX_MARKET_ENTRIES,
    ) {
        save_state(root, state)?;
        return Err(e);
    }
    *state = candidate;
    if let Err(e) = prune(root) {
        tracing::warn!("CALIMP bundle cleanup stopped: {e:#}");
    }
    Ok(())
}

pub(super) fn build(
    root: &Path,
    bundle: Bundle,
    now: DateTime<Utc>,
) -> Result<ledger::MarketCalendarLedger> {
    // No automatic history fabrication. A reviewed P2 archive is a prerequisite.
    let frozen = load_frozen(root)?;
    let mut entries = arr(&frozen["entries"])
        .iter()
        .map(|r| make_entry(r.clone(), text(&frozen["content_sha256"])))
        .collect::<Result<Vec<_>>>()?;
    // P2 freezes official history only. Preserve other historical evidence
    // byte-for-byte instead of deleting the old US/index date coverage.
    let ledger_path = root.join("shared/market-calendar/market-ledger.json");
    let mut retained = BTreeMap::new();
    if ledger_path.exists() {
        let previous =
            ledger::read_market_calendar_inputs(root.to_str().context("root encoding")?)?;
        for e in previous.entries {
            if e.date.as_str() >= "20260101" {
                if e.proof.kind == IMPORT
                    && past(&e.market, &e.date, now)
                    && bundle.missing(&e.market, &e.venue, &e.date)
                {
                    let checked = bundle
                        .for_entry(root, &e, now, &mut retained)
                        .and_then(|old| {
                            old.entry(
                                &e.proof.official.as_ref().context("proof")?.entry["projection"],
                                now,
                            )
                        });
                    // Preserve source/proof even on revocation; never invent a verified row.
                    let mut kept = e.clone();
                    match checked {
                        Ok(want) if serde_json::to_value(&want).ok() == serde_json::to_value(&e).ok() => {
                            // verified is runtime-only: use the replayed row for writer admission.
                            kept = want;
                        }
                        _ => {
                            kept.state = CalendarState::Unverified;
                            kept.basis = "unverified".into();
                            kept.boundary_overrides = None;
                        }
                    }
                    entries.push(kept);
                }
                continue;
            }
            if entries
                .iter()
                .any(|f| (&f.market, &f.venue, &f.date) == (&e.market, &e.venue, &e.date))
            {
                continue;
            }
            if super::super::tagged(&e) {
                bail!(
                    "historical official row missing from frozen archive: {}/{}/{}",
                    e.market,
                    e.venue,
                    e.date
                );
            }
            entries.push(e);
        }
    }
    let coordinates: BTreeSet<_> = bundle
        .rows
        .keys()
        .filter(|(_, d)| d.as_str() >= "20260101")
        .filter_map(|(v, d)| match v.as_str() {
            "krx" | "nxt" => Some(("kr", v.as_str(), d.as_str())),
            "nyse" | "nasdaq" => Some(("us", "regular", d.as_str())),
            _ => None,
        })
        .collect();
    for (market, venue, day) in coordinates {
        if entries
            .iter()
            .any(|e| e.market == market && e.venue == venue && e.date == day)
        {
            continue;
        }
        date(day)?; // Invalid coordinates reject the candidate, not every consumer snapshot.
        let entry = match bundle
            .projection(market, venue, day, now)
            .and_then(|(r, _)| bundle.entry(&r, now))
        {
            Ok(e) => e,
            Err(err) => make_entry(
                json!({"kind":IMPORT,"projection":{"market":market,"venue":venue,"date":day,
                "state":"unverified","reason":err.to_string()}}),
                text(&bundle.state["current"]["bundle"]),
            )?,
        };
        entries.push(entry);
    }
    let l = ledger::MarketCalendarLedger {
        schema_version: 3,
        writer_revision: ledger::HOLIDAY_WRITER_REVISION.into(),
        generated_at: now.to_rfc3339(),
        entries,
    };
    Ok(l)
}

// Read all references before removing anything. Any read/delete error stops
// cleanup only; successful publication remains successful.
pub(super) fn prune(root: &Path) -> Result<()> {
    let state = json_file(root.join(STORE).join("state.json"))?;
    let l = ledger::read_market_calendar_inputs(root.to_str().context("root encoding")?)?;
    let mut keep = BTreeSet::new();
    let current = text(&state["current"]["bundle"]);
    if !is_hash(current) {
        bail!("cleanup state identity")
    }
    keep.insert(current.to_string());
    for e in &l.entries {
        if e.proof.kind == IMPORT {
            let id = &e
                .proof
                .official
                .as_ref()
                .context("cleanup row proof")?
                .generation_sha256;
            if !is_hash(id) {
                bail!("cleanup row identity")
            }
            keep.insert(id.clone());
        }
    }
    let mut bundles = vec![];
    for entry in fs::read_dir(root.join(STORE).join("bundles"))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_hash(&name) && entry.file_type()?.is_dir() {
            bundles.push((entry.metadata()?.modified()?, name, entry.path()));
        }
    }
    bundles.sort_by(|a, b| b.cmp(a));
    keep.extend(bundles.iter().take(3).map(|(_, id, _)| id.clone()));
    for (_, id, path) in bundles {
        if !keep.contains(&id) {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

async fn download(client: &reqwest::Client, name: &str) -> Result<Vec<u8>> {
    Ok(client
        .get(format!("{BASE}{name}"))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?
        .to_vec())
}
pub async fn refresh(root: &Path) -> Result<()> {
    let now = Utc::now();
    let mut state = json_file(root.join(STORE).join("state.json"))
        .ok()
        .filter(Value::is_object)
        .unwrap_or(json!({"schema_version":1}));
    state["last_attempt"] = json!({"at":now,"ok":false,"error":null});
    let result = async {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        let raw = download(&client, "manifest.json").await?;
        let m = manifest(&raw)?;
        record_manifest(&mut state, &m, &raw, now);
        // Publish revocations before any potentially failing/slow year request.
        save_state(root, &state)?;
        let mut files = BTreeMap::new();
        for f in arr(&m["files"]) {
            files.insert(
                text(&f["path"]).to_string(),
                download(&client, text(&f["path"])).await?,
            );
        }
        install(root, &mut state, &m, &raw, &files, now)
    }
    .await;
    if let Err(e) = &result {
        state["last_attempt"] = json!({"at":now,"ok":false,"error":e.to_string()});
        save_state(root, &state)?;
        // A complete candidate may have been stored before ledger construction
        // failed. Bound these unreferenced bundles on failed attempts too.
        if let Err(cleanup) = prune(root) {
            tracing::warn!("CALIMP bundle cleanup stopped: {cleanup:#}");
        }
    }
    result
}
pub(super) fn next_fetch(now: DateTime<Utc>) -> DateTime<Utc> {
    use chrono::TimeZone;
    let kst = chrono_tz::Asia::Seoul;
    let day = now.with_timezone(&kst).date_naive();
    for offset in 0..=1 {
        for (h, m) in [(6, 30), (7, 30), (12, 0), (18, 0)] {
            let at = kst
                .from_local_datetime(
                    &(day + chrono::Duration::days(offset))
                        .and_hms_opt(h, m, 0)
                        .unwrap(),
                )
                .single()
                .unwrap()
                .with_timezone(&Utc);
            if at > now {
                return at;
            }
        }
    }
    unreachable!()
}
// The initial request is followed by at most twelve five-minute retries.
// A success permanently ends the startup retry phase for this process.
fn next_attempt(now: DateTime<Utc>, ok: bool, retries: &mut Option<u8>) -> DateTime<Utc> {
    if ok {
        *retries = None;
    }
    if let Some(left) = retries.as_mut() {
        if *left > 0 {
            *left -= 1;
            return now + chrono::Duration::minutes(5);
        }
        *retries = None;
    }
    next_fetch(now)
}
pub fn start(data_root: String) {
    tokio::spawn(async move {
        let mut retries = Some(12);
        loop {
            let result = refresh(Path::new(&data_root)).await;
            if let Err(e) = &result {
                tracing::error!(
                    "CALIMP refresh failed; previous bundle retained, revocations applied: {e:#}"
                );
            }
            let now = Utc::now();
            tokio::time::sleep(
                (next_attempt(now, result.is_ok(), &mut retries) - now)
                    .to_std()
                    .unwrap(),
            )
            .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_retry_limit_and_success_stop() {
        let mut now = timestamp(&json!("2027-01-08T00:00:00Z")).unwrap();
        let mut retries = Some(12);
        for _ in 0..12 {
            let next = next_attempt(now, false, &mut retries);
            assert_eq!((next - now).num_minutes(), 5);
            now = next;
        }
        assert_eq!(next_attempt(now, false, &mut retries), next_fetch(now));
        let mut retries = Some(12);
        now = next_attempt(now, false, &mut retries);
        assert_eq!(next_attempt(now, true, &mut retries), next_fetch(now));
        assert_eq!(next_attempt(now, false, &mut retries), next_fetch(now));
    }
}
