//! CALIMP P3. The core remains the sole ledger writer. Public GETs only.
use super::*;
use crate::candle_store::collection_gate as gate;
use std::fs;

const BASE: &str =
    "https://raw.githubusercontent.com/Fentanest/WorklazyTools/market-calendar-data/public/v2/";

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
    if !matches!(m["schema_version"].as_u64(), Some(1 | 2))
        || text(&m["generation_id"]).is_empty()
        || !m["scopes"].is_array()
    {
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
    candidate["installed_bundle_signature"] = bundle_signature(&dir,m);
    candidate["installed_frozen_signature"] = frozen_signature(root);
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
    #[cfg(test)]
    tests::pause_before_ledger_publication(root);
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
    // Only an absent archive is optional. Present (including dangling) files
    // still undergo the full frozen validation; never fabricate history.
    let frozen = match fs::symlink_metadata(root.join(FREEZE)) {
        Ok(_) => load_frozen(root)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
        Err(e) => return Err(e.into()),
    };
    let mut entries = arr(&frozen["entries"])
        .iter()
        .map(|r| make_entry(r.clone(), text(&frozen["content_sha256"])))
        .collect::<Result<Vec<_>>>()?;
    let mut existing: BTreeSet<_> = entries
        .iter()
        .map(|e| (e.market.clone(), e.venue.clone(), e.date.clone()))
        .collect();
    // Native historical years are owned by the installed evidence. New public
    // history fills only absent market/venue years. Imports retain their own
    // bundle-replay and revocation rules on subsequent refreshes.
    let mut historical_years: BTreeSet<_> = entries
        .iter()
        .map(|e| (e.market.clone(), e.venue.clone(), e.date[..4].to_owned()))
        .collect();
    let ledger_path = root.join("shared/market-calendar/market-ledger.json");
    let mut retained = BTreeMap::new();
    if ledger_path.try_exists()? {
        let previous =
            ledger::read_market_calendar_inputs(root.to_str().context("root encoding")?)?;
        for e in previous.entries {
            let key = (e.market.clone(), e.venue.clone(), e.date.clone());
            if existing.contains(&key) {
                continue;
            }
            if e.proof.kind == IMPORT {
                if past(&e.market, &e.date, now) && bundle.missing(&e.market, &e.venue, &e.date) {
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
                        Ok(want) if serde_json::to_value(&want)? == serde_json::to_value(&e)? => {
                            // verified is runtime-only: use the replayed row for writer admission.
                            kept = want;
                        }
                        _ => {
                            kept.state = CalendarState::Unverified;
                            kept.basis = "unverified".into();
                            kept.boundary_overrides = None;
                        }
                    }
                    existing.insert(key);
                    entries.push(kept);
                }
                continue;
            }
            let historical = e.date.as_str() < "20260101"; // P2 migration cohort.
            if e.proof.kind == FROZEN || historical && super::super::tagged(&e) {
                bail!(
                    "historical official row missing from frozen archive: {}/{}/{}",
                    e.market,
                    e.venue,
                    e.date
                );
            }
            if historical
                || past(&e.market, &e.date, now)
                    && matches!(
                        e.state,
                        CalendarState::ConfirmedOpen | CalendarState::ConfirmedClosed
                    )
            {
                if historical && e.state != CalendarState::Unverified {
                    date(&e.date)?;
                    historical_years.insert((
                        e.market.clone(),
                        e.venue.clone(),
                        e.date[..4].to_owned(),
                    ));
                }
                existing.insert(key);
                entries.push(e);
            }
        }
    }
    let coordinates: BTreeSet<_> = bundle
        .rows
        .keys()
        .filter_map(|(v, d)| match v.as_str() {
            "krx" | "nxt" => Some(("kr", v.as_str(), d.as_str())),
            "nyse" | "nasdaq" => Some(("us", "regular", d.as_str())),
            _ => None,
        })
        .collect();
    for (market, venue, day) in coordinates {
        let year = date(day)?.format("%Y").to_string();
        if existing.contains(&(market.to_owned(), venue.to_owned(), day.to_owned()))
            || historical_years.contains(&(market.to_owned(), venue.to_owned(), year))
        {
            continue;
        }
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

async fn download(client: &reqwest::Client, base: &str, name: &str) -> Result<Vec<u8>> {
    Ok(client
        .get(format!("{base}{name}"))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?
        .to_vec())
}
async fn download_until_shutdown(
    root: &str,
    client: &reqwest::Client,
    base: &str,
    name: &str,
) -> Result<Option<Vec<u8>>> {
    tokio::select! {
        biased;
        _ = gate::wait_for_shutdown(root) => Ok(None),
        result = download(client, base, name) => result.map(Some),
    }
}

// Move the admission guard with the write. Dropping an async waiter must
// never release the guard while the blocking publication is still executing.
async fn write_on_blocking_thread(
    root: &str,
    write: impl FnOnce() -> Result<()> + Send + 'static,
) -> Result<()> {
    if gate::is_shutting_down(root) {
        return Ok(());
    }
    let guard = match gate::enter_named_writer(root, "calendar_import") {
        Ok(guard) => guard,
        Err(_) if gate::is_shutting_down(root) => return Ok(()),
        Err(error) => return Err(error),
    };
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        write()
    }).await?
}

fn file_signature(path: &Path) -> Value {
    match std::fs::metadata(path) {
        Ok(m) => {
            use std::os::unix::fs::MetadataExt;
            json!({"present":true,"dev":m.dev(),"ino":m.ino(),"len":m.len(),
                "mtime":m.mtime(),"mtime_nsec":m.mtime_nsec(),
                "ctime":m.ctime(),"ctime_nsec":m.ctime_nsec(),"mode":m.mode()})
        }
        Err(_) => json!({"present":false}),
    }
}

fn frozen_signature(root: &Path) -> Value {
    file_signature(&root.join(FREEZE))
}

fn bundle_signature(dir: &Path, m: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for f in arr(&m["files"]) {
        let name = text(&f["path"]);
        out.insert(name.into(), file_signature(&dir.join(name)));
    }
    out.insert("manifest.json".into(), file_signature(&dir.join("manifest.json")));
    Value::Object(out)
}

/// True only when the received manifest proves the installed bundle and ledger
/// are byte-for-byte the current publication. Any revocation, held scope,
/// stale checked clock, missing/changed bundle file, frozen change or failed
/// last attempt forces the full install path.
fn can_skip_refresh(state: &Value, m: &Value, raw: &[u8], root: &Path, now: DateTime<Utc>) -> bool {
    if state["current"]["bundle"] != hash(raw)
        || state["current"]["generation_id"] != m["generation_id"]
        || state["last_attempt"]["ok"] != true
        || !state["last_attempt"]["error"].is_null()
    {
        return false;
    }
    if !state["pending_downgrades"]
        .as_object()
        .is_none_or(|pending| pending.is_empty())
    {
        return false;
    }
    let scopes = arr(&m["scopes"]);
    if scopes
        .iter()
        .any(|scope| scope["validity"] != "valid" || scope["included"] != true)
    {
        return false;
    }
    for scope in scopes {
        let key = format!("{}-{}", text(&scope["venue"]), scope["year"]);
        let Ok(checked) = timestamp(&scope["last_checked_at"]) else {
            return false;
        };
        let stored = timestamp(&state["scope_success"][key.as_str()]["last_valid_checked_at"]).ok();
        if stored != Some(checked.min(now)) {
            return false;
        }
    }
    let id = hash(raw);
    let dir = root.join(STORE).join("bundles").join(&id);
    if !dir.join("manifest.json").is_file() {
        return false;
    }
    let inventory: serde_json::Map<String, Value> = arr(&m["files"])
        .iter()
        .map(|f| (text(&f["path"]).into(), f["sha256"].clone()))
        .collect();
    if state["current"]["files"] != Value::Object(inventory) {
        return false;
    }
    if state["installed_bundle_signature"] != bundle_signature(&dir, m)
        || state["installed_frozen_signature"] != frozen_signature(root)
        || !fs::metadata(root.join("shared/market-calendar/market-ledger.json"))
            .is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        return false;
    }
    true
}

async fn refresh_from(root: &Path, base: &str) -> Result<()> {
    let key = root.to_str().context("root encoding")?;
    if gate::is_shutting_down(key) {
        return Ok(());
    }
    let now = Utc::now();
    let mut state = json_file(root.join(STORE).join("state.json"))
        .ok()
        .filter(Value::is_object)
        .unwrap_or(json!({"schema_version":1}));
    let downloaded = async {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        let Some(raw) = download_until_shutdown(key, &client, base, "manifest.json").await? else {
            return Ok::<_, anyhow::Error>(None);
        };
        let m = manifest(&raw)?;
        if can_skip_refresh(&state, &m, &raw, root, now) {
            return Ok(None);
        }
        state["last_attempt"] = json!({"at":now,"ok":false,"error":null});
        record_manifest(&mut state, &m, &raw, now);
        // Publish revocations before any potentially failing/slow year request.
        let state_to_save = state.clone();
        let state_root = root.to_owned();
        write_on_blocking_thread(key, move || save_state(&state_root, &state_to_save)).await?;
        let mut files = BTreeMap::new();
        for f in arr(&m["files"]) {
            let name = text(&f["path"]);
            let Some(bytes) = download_until_shutdown(key, &client, base, name).await? else {
                return Ok(None);
            };
            files.insert(name.to_owned(), bytes);
        }
        Ok(Some((m, raw, files)))
    }.await;
    if matches!(&downloaded, Ok(None)) {
        return Ok(());
    }
    let root = root.to_owned();
    write_on_blocking_thread(key, move || {
        let result = downloaded.and_then(|candidate| match candidate {
            Some((m, raw, files)) => install(&root, &mut state, &m, &raw, &files, now),
            None => Ok(()),
        });
        if let Err(e) = &result {
            state["last_attempt"] = json!({"at":now,"ok":false,"error":e.to_string()});
            save_state(&root, &state)?;
            // A failed build may have left an unreferenced immutable bundle.
            if let Err(cleanup) = prune(&root) {
                tracing::warn!("CALIMP bundle cleanup stopped: {cleanup:#}");
            }
        }
        result
    }).await
}
// The interval starts after each completed attempt, regardless of its result.
pub(super) fn next_fetch(completed: DateTime<Utc>) -> DateTime<Utc> {
    completed + chrono::Duration::minutes(5)
}
pub fn start(data_root: String) {
    tokio::spawn(run(data_root, BASE));
}

async fn run(data_root: String, base: &str) {
    while !gate::is_shutting_down(&data_root) {
        if let Err(e) = refresh_from(Path::new(&data_root), base).await {
            tracing::error!(
                "CALIMP refresh failed; previous bundle retained, revocations applied: {e:#}"
            );
        }
        let now = Utc::now();
        tokio::select! {
            _ = gate::wait_for_shutdown(&data_root) => return,
            _ = tokio::time::sleep((next_fetch(now) - now).to_std().unwrap()) => {}
        }
    }
}

/// Descriptive scope freshness is for today/future, never date admission.
/// Historical F1/F2 exceptions remain the row reader's responsibility.
pub fn diagnostics(root: &Path, now: DateTime<Utc>) -> Value {
    let state = json_file(root.join(STORE).join("state.json")).unwrap_or(Value::Null);
    let bundle = Bundle::load(root);
    let mut sources = vec![];
    if let Ok(b) = &bundle {
        let keys: BTreeSet<_> = arr(&b.manifest["scopes"]).iter()
            .chain(b.state["pending_downgrades"].as_object().into_iter().flat_map(|m| m.values()))
            .filter_map(|s| Some((s["venue"].as_str()?.to_string(), s["year"].as_i64()? as i32)))
            .collect();
        for (venue, year) in keys {
            let scope = b.scope(&venue, year);
            let checked = timestamp(&scope["last_checked_at"]).ok().zip(
                timestamp(&state["current"]["downloaded_at"]).ok()
            ).map(|(a, d)| a.min(d));
            let age = checked.map(|at| (now - at).num_seconds());
            let valid = scope["validity"] == "valid" && scope["included"] == true
                && checked.is_some_and(|at| now >= at);
            let freshness = if !valid { "unverified" }
                else if age.unwrap() > EXPIRE { "expired" }
                else if age.unwrap() > 48 * 3600 { "warning" } else { "fresh" };
            sources.push(json!({"venue":venue,"year":year,"validity":scope["validity"],
                "included":scope["included"],"last_valid_checked_at":state["scope_success"][format!("{venue}-{year}")]["last_valid_checked_at"],
                "checked_at":checked,"age_seconds":age,"freshness":freshness,
                "unpublished":scope["unpublished"],"unpublished_evidence":scope["unpublished_evidence"],
                "reason":scope["reason"]}));
        }
    }
    json!({"generation_id":state["current"]["generation_id"],
        "manifest_sha256":state["current"]["bundle"],"last_attempt":state["last_attempt"],
        "last_success_download_at":state["last_success_download_at"],
        "last_error":state["last_attempt"]["error"],"latest_manifest":state["latest_manifest"],
        "bundle_status":if bundle.is_ok() {"validated"} else {"unavailable"},
        "bundle_error":bundle.err().map(|e|e.to_string()),"sources":sources})
}

#[cfg(test)]
mod tests;
