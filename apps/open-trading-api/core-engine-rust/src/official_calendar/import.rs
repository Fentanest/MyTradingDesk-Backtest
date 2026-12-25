//! CALIMP: raw-backed imported and frozen row proofs.
//! Hash the bundle bytes, then recompute the P1 projection before admission.
use super::*;
pub mod producer;

pub const IMPORT: &str = "market-calendar-import-v1";
pub const FROZEN: &str = "market-calendar-frozen-v1";
const STORE: &str = "shared/market-calendar/import";
const FREEZE: &str = "shared/market-calendar/frozen-history.json";
const EXPIRE: i64 = 7 * 86400;

pub fn tagged(e: &MarketCalendarEntry) -> bool {
    matches!(e.proof.kind.as_str(), IMPORT | FROZEN)
        || e.proof
            .official
            .as_ref()
            .is_some_and(|p| matches!(text(&p.entry["kind"]), IMPORT | FROZEN))
}
fn sha(v: &Value) -> String {
    crate::util::sha256_hex(&serde_json::to_vec(v).expect("JSON"))
}
fn json_file(path: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_slice(&read(path)?)?)
}
fn timestamp(v: &Value) -> Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(text(v))?.with_timezone(&Utc))
}
// Past means strictly before today in the market's own timezone (A/C).
fn past(market: &str, day: &str, now: DateTime<Utc>) -> bool {
    let zone = match market {
        "kr" => chrono_tz::Asia::Seoul,
        "us" => chrono_tz::America::New_York,
        _ => return false,
    };
    date(day).is_ok_and(|d| d < now.with_timezone(&zone).date_naive())
}
// A': a stopped publisher cannot certify dates beyond its last valid local day + 7.
fn past_covered(market: &str, day: &str, now: DateTime<Utc>, checked: DateTime<Utc>) -> bool {
    let zone = match market {
        "kr" => chrono_tz::Asia::Seoul,
        "us" => chrono_tz::America::New_York,
        _ => return false,
    };
    past(market, day, now)
        && date(day).is_ok_and(|d| {
            checked
                .with_timezone(&zone)
                .date_naive()
                .checked_add_days(chrono::Days::new(7))
                .is_some_and(|last| d <= last)
        })
}
fn is_hash(s: &str) -> bool {
    crate::util::is_valid_sha256_hex(s)
}

pub struct Bundle {
    state: Value,
    manifest: Value,
    rows: BTreeMap<(String, String), Value>,
    files: BTreeMap<(String, String), String>,
    duplicates: BTreeSet<(String, String)>,
    kr: Value,
    us: Value,
    projection_contract: Value,
}
impl Bundle {
    pub fn load(root: &Path) -> Result<Self> {
        let store = root.join(STORE);
        let state = json_file(store.join("state.json"))?;
        Self::with_state(root, state)
    }
    fn with_state(root: &Path, state: Value) -> Result<Self> {
        let store = root.join(STORE);
        let id = text(&state["current"]["bundle"]);
        if !is_hash(id) {
            bail!("import bundle identity")
        }
        let dir = store.join("bundles").join(id);
        let raw = read(dir.join("manifest.json"))?;
        let manifest: Value = serde_json::from_slice(&raw)?;
        if hash(&raw) != id
            || !matches!(manifest["schema_version"].as_u64(), Some(1 | 2))
            || manifest["generation_id"] != state["current"]["generation_id"]
            || !manifest["files"].is_array()
            || !manifest["scopes"].is_array()
        {
            bail!("import manifest integrity")
        }
        let mut rows = BTreeMap::new();
        let mut files = BTreeMap::new();
        let mut duplicates = BTreeSet::new();
        let mut declared = serde_json::Map::new();
        for f in arr(&manifest["files"]) {
            let year = f["year"].as_u64().context("import year")?;
            let name = format!("calendar-{year}.json");
            if f["path"] != name || declared.contains_key(&name) {
                bail!("import file path")
            }
            let raw = read(dir.join(&name))?;
            if hash(&raw) != text(&f["sha256"]) {
                bail!("import file hash")
            }
            declared.insert(name, f["sha256"].clone());
            let list: Vec<Value> = serde_json::from_slice(&raw)?;
            for row in list {
                let key = (
                    text(&row["venue"]).to_string(),
                    text(&row["date"]).to_string(),
                );
                if rows.insert(key.clone(), row).is_some() {
                    duplicates.insert(key.clone());
                }
                files.insert(key, text(&f["sha256"]).into());
            }
        }
        if state["current"]["files"] != Value::Object(declared) {
            bail!("import file manifest mismatch")
        }
        let dir = calendar_contract::contract_dir();
        Ok(Self {
            state,
            manifest,
            rows,
            files,
            duplicates,
            kr: json_file(dir.join("domestic-session-contract.json"))?,
            us: json_file(dir.join("us-session-contract.json"))?,
            projection_contract: json_file(dir.join("calendar-projection-contract.json"))?,
        })
    }
    fn scope(&self, venue: &str, year: i32) -> Value {
        let key = format!("{venue}-{year}");
        // Installed manifest is authoritative; state may only lower validity.
        if let Some(s) = self.state["pending_downgrades"].get(&key) {
            if s["validity"] != "valid" || s["included"] != true {
                return s.clone();
            }
        }
        arr(&self.manifest["scopes"])
            .iter()
            .find(|s| s["venue"] == venue && s["year"] == year)
            .cloned()
            .unwrap_or(Value::Null)
    }
    fn gate(
        &self,
        market: &str,
        venue: &str,
        day: &str,
        now: DateTime<Utc>,
    ) -> Result<DateTime<Utc>> {
        let s = self.scope(venue, date(day)?.year());
        if s["validity"] != "valid" || s["included"] != true {
            bail!("import scope held/stale/absent")
        }
        // Do not trust a locally advanced scope_success clock. The current valid
        // manifest's own last_checked_at and download time bound the authority.
        let at = timestamp(&s["last_checked_at"])?
            .min(timestamp(&self.state["current"]["downloaded_at"])?);
        if now < at || (!past_covered(market, day, now, at) && (now - at).num_seconds() > EXPIRE) {
            bail!("import scope expired/future")
        }
        Ok(at)
    }
    fn missing(&self, market: &str, venue: &str, day: &str) -> bool {
        let venues = if market == "us" {
            vec!["nyse", "nasdaq"]
        } else {
            vec![venue]
        };
        venues.iter().any(|v| {
            let s = self.scope(v, date(day).map(|d| d.year()).unwrap_or(0));
            let unpublished = market == "us"
                && s["validity"] == "held"
                && s["unpublished"] == true
                && !arr(&s["unpublished_evidence"]).is_empty();
            !unpublished && !self.rows.contains_key(&(v.to_string(), day.to_string()))
        })
    }
    // B: only a missing past row may use its original immutable bundle. Explicit
    // revocations still win, and the caller compares the entire replayed proof.
    fn for_entry<'a>(
        &'a self,
        root: &Path,
        e: &MarketCalendarEntry,
        now: DateTime<Utc>,
        retained: &'a mut BTreeMap<String, Bundle>,
    ) -> Result<&'a Bundle> {
        if !past(&e.market, &e.date, now) || !self.missing(&e.market, &e.venue, &e.date) {
            return Ok(self);
        }
        for v in if e.market == "us" {
            vec!["nyse", "nasdaq"]
        } else {
            vec![e.venue.as_str()]
        } {
            let s = self.scope(v, date(&e.date)?.year());
            if !s.is_null() && (s["validity"] != "valid" || s["included"] != true) {
                bail!("retained import scope revoked")
            }
        }
        let proof = e.proof.official.as_ref().context("retained proof")?;
        let id = &proof.generation_sha256;
        if !is_hash(id) {
            bail!("retained bundle identity")
        }
        if !retained.contains_key(id) {
            let m = json_file(
                root.join(STORE)
                    .join("bundles")
                    .join(id)
                    .join("manifest.json"),
            )?;
            let files: serde_json::Map<String, Value> = arr(&m["files"])
                .iter()
                .map(|f| (text(&f["path"]).into(), f["sha256"].clone()))
                .collect();
            let state = json!({"current":{"bundle":id,"generation_id":m["generation_id"],
                "files":files,"downloaded_at":proof.entry["projection"]["proof"]["downloaded_at"]}});
            retained.insert(id.clone(), Self::with_state(root, state)?);
        }
        Ok(&retained[id])
    }
    fn required(&self, venue: &str, day: &str) -> Result<Vec<Value>> {
        let mut bounds = self.kr["boundaries"].clone();
        let selector = &self.kr["effective_selector"];
        if day
            < text(&selector["rules"][0]["effective_from"])
                .replace('-', "")
                .as_str()
        {
            for (k, v) in selector["legacy_overrides"]["boundaries"]
                .as_object()
                .context("legacy bounds")?
            {
                bounds[k] = v.clone();
            }
        }
        let mut out = vec![];
        for w in arr(&self.kr["official_windows"][venue]) {
            if required_code(venue, text(&w["code"])) {
                out.push(window(
                    text(&w["code"]),
                    bounds[text(&w["start_boundary"])]
                        .as_i64()
                        .context("start")?,
                    bounds[text(&w["end_boundary"])].as_i64().context("end")?,
                ));
            }
        }
        sort_windows(&mut out);
        Ok(out)
    }
    /// The stored P1 row is compared without its time-varying freshness label.
    pub fn projection(
        &self,
        market: &str,
        venue: &str,
        day: &str,
        now: DateTime<Utc>,
    ) -> Result<(Value, DateTime<Utc>)> {
        let d = date(day)?;
        if (venue == "nxt" && day < "20250304")
            || !matches!((market, venue), ("kr", "krx" | "nxt") | ("us", "regular"))
        {
            bail!("import coordinate")
        }
        let mut used = vec![];
        let mut held = vec![];
        let mut grades = serde_json::Map::new();
        let mut regular_break = String::new();
        let mut at = now;
        for v in if market == "us" {
            vec!["nyse", "nasdaq"]
        } else {
            vec![venue]
        } {
            let s = self.scope(v, d.year());
            if market == "us"
                && s["validity"] == "held"
                && s["unpublished"] == true
                && s["unpublished_evidence"]
                    .as_array()
                    .is_some_and(|evidence| !evidence.is_empty())
            {
                held.push(v);
                continue;
            }
            at = at.min(self.gate(market, v, day, now)?);
            if let Some(grade) = s["basis"].as_str().filter(|s| !s.is_empty()) {
                grades.insert(v.to_owned(), json!(grade));
            }
            let key = (v.to_string(), day.to_string());
            if self.duplicates.contains(&key) {
                bail!("import duplicate row")
            }
            let row = self.rows.get(&key).context("import source row absent")?;
            used.push((key, row));
        }
        if used.is_empty() {
            bail!("import no published venue")
        }
        let mut candidates = vec![];
        for (_, r) in &used {
            let mut windows = vec![];
            let sessions = r["sessions"].as_array().context("import sessions")?;
            let break_prefix = text(&self.projection_contract["krx_regular_break_note_prefix"]);
            if r["status"] == "closed"
                && (!sessions.is_empty()
                    || arr(&r["notes"])
                        .iter()
                        .any(|note| text(note).starts_with(break_prefix)))
            {
                bail!("closed with sessions or regular_break")
            }
            let ignored =
                arr(&self.projection_contract["ignored_source_sessions"][text(&r["venue"])]);
            for s in sessions {
                if s["tz"]
                    != if market == "kr" {
                        "Asia/Seoul"
                    } else {
                        "America/New_York"
                    }
                {
                    bail!("import timezone")
                }
                if ignored.contains(&s["code"]) {
                    continue;
                }
                let code = if venue == "nxt" && s["code"] == "after" {
                    "after_execution"
                } else {
                    text(&s["code"])
                };
                if !(if market == "us" {
                    code == "regular"
                } else {
                    required_code(venue, code)
                }) {
                    bail!("import session code")
                }
                let start = calendar_contract::clock_seconds(text(&s["start"]))?;
                let end = calendar_contract::clock_seconds(text(&s["end"]))?;
                if start >= end {
                    bail!("import invalid session interval")
                }
                windows.push(window(code, start, end));
            }
            if venue == "krx" {
                if let Some(end) = windows
                    .iter()
                    .find(|w| w["window_code"] == "closing_auction")
                    .map(|w| w["start"].clone())
                {
                    for w in &mut windows {
                        if w["window_code"] == "regular" && text(&w["end"]) > text(&end) {
                            w["end"] = end.clone();
                        }
                    }
                }
            }
            sort_windows(&mut windows);
            if venue == "krx" && r["status"] == "open" {
                if break_prefix.is_empty() {
                    bail!("missing KRX break note contract")
                }
                // 새 세대 번들은 정규장 2창으로 점심 휴장을 표현한다. L7-D 와 같은
                // 의미(정규장 외곽 + 장중 휴장 구간)로 접고, 메모와 동시에 오면 미확인.
                let regular: Vec<Value> = windows
                    .iter()
                    .filter(|w| w["window_code"] == "regular")
                    .cloned()
                    .collect();
                if regular.len() > 1 {
                    if arr(&r["notes"])
                        .iter()
                        .any(|note| text(note).starts_with(break_prefix))
                    {
                        bail!("regular_break with split sessions")
                    }
                    if regular.len() != 2 {
                        bail!("split regular count")
                    }
                    let (first, second) = (&regular[0], &regular[1]);
                    if text(&first["end"]) >= text(&second["start"]) {
                        bail!("split regular overlap")
                    }
                    windows.retain(|w| w["window_code"] != "regular");
                    windows.push(window(
                        "regular",
                        calendar_contract::clock_seconds(text(&first["start"]))?,
                        calendar_contract::clock_seconds(text(&second["end"]))?,
                    ));
                    sort_windows(&mut windows);
                    regular_break =
                        format!("{}/{}", text(&first["end"]), text(&second["start"]));
                }
                for value in arr(&r["notes"])
                    .iter()
                    .filter_map(|note| text(note).strip_prefix(break_prefix))
                {
                    let (start, end) = value.split_once('/').context("regular_break format")?;
                    if !regular_break.is_empty()
                        || calendar_contract::clock_seconds(start)?
                            >= calendar_contract::clock_seconds(end)?
                        || !windows.iter().any(|w| {
                            w["window_code"] == "regular"
                                && text(&w["start"]) < start
                                && end < text(&w["end"])
                        })
                    {
                        bail!("invalid regular_break")
                    }
                    regular_break = value.to_string();
                }
            }
            if market == "kr" {
                validate_windows(&windows)?;
            }
            candidates.push((r["status"].clone(), windows));
        }
        if candidates.iter().any(|c| c != &candidates[0]) {
            bail!("import US venue mismatch")
        }
        let (status, mut windows) = candidates.remove(0);
        let closed = status == "closed" && windows.is_empty();
        if !closed
            && (status != "open" || windows.is_empty() || (market == "us" && windows.len() != 1))
        {
            bail!("import external unknown")
        }
        let mut special = false;
        let mut unknown = Value::Null;
        if !closed {
            if market == "kr" {
                special = !regular_break.is_empty() || windows != self.required(venue, day)?;
            } else {
                let ordinary = self.us_window("regular")?;
                special = windows[0] != ordinary;
                if special {
                    let regular = windows.remove(0);
                    let mut unverified = vec!["daytime_previous", "daytime_current"];
                    let after = &self.projection_contract["us_early_close_after"];
                    let early = regular["end"] == after["start"];
                    if early && regular["start"] == ordinary["start"] {
                        windows.push(self.us_window("premarket")?);
                    } else {
                        unverified.push("premarket");
                    }
                    let start = calendar_contract::clock_seconds(text(&after["start"]))?;
                    let end = calendar_contract::clock_seconds(text(&after["end"]))?;
                    if start >= end {
                        bail!("invalid US early-close window contract")
                    }
                    windows.push(regular);
                    if early {
                        windows.push(window("after", start, end));
                    } else {
                        unverified.insert(1, "after");
                    }
                    unknown = json!(unverified);
                }
            }
        }
        let file_hashes: BTreeSet<_> = used.iter().map(|(k, _)| self.files[k].clone()).collect();
        let mut row = json!({"market":market,"venue":venue,"date":day,
            "state":if closed {"confirmed_closed"} else {"confirmed_open"},
            "reason":if closed {"external_closed"} else {"external_open"}, "special":special,
            "windows":windows,"boundary_overrides":if special {json!({"timezone":if market=="kr" {"Asia/Seoul"} else {"America/New_York"},"windows":windows})} else {Value::Null},
            "proof":{"kind":IMPORT,"generation_id":self.manifest["generation_id"],"file_sha256":file_hashes,
                "source_row_sha256":used.iter().map(|(_,r)|sha(r)).collect::<Vec<_>>(),
                "converter_version":"calimp-p1-v1","downloaded_at":self.state["current"]["downloaded_at"]}});
        if !grades.is_empty() {
            row["proof"]["source_grades"] = Value::Object(grades);
        }
        if !regular_break.is_empty() {
            row["regular_break"] = json!(regular_break);
        }
        if market == "us" {
            row["us_source"] = json!(used.iter().map(|(k, _)| &k.0).collect::<Vec<_>>());
            row["us_unpublished"] = json!(held);
            if special {
                row["unverified_windows"] = unknown;
            }
        }
        Ok((row, at))
    }
    fn us_window(&self, code: &str) -> Result<Value> {
        let w = arr(&self.us["windows"])
            .iter()
            .find(|w| w["code"] == code)
            .context("US contract window")?;
        Ok(window(
            code,
            w["start_min"].as_i64().context("start")? * 60,
            w["end_min"].as_i64().context("end")? * 60,
        ))
    }
    pub fn entry(&self, projection: &Value, now: DateTime<Utc>) -> Result<MarketCalendarEntry> {
        let mut stored = projection.clone();
        stored
            .as_object_mut()
            .context("projection object")?
            .remove("freshness");
        let (expected, at) = self.projection(
            text(&stored["market"]),
            text(&stored["venue"]),
            text(&stored["date"]),
            now,
        )?;
        if stored != expected {
            bail!("import conversion mismatch")
        }
        make_entry(
            json!({"kind":IMPORT,"projection":expected,"last_valid_checked_at":at.to_rfc3339()}),
            text(&self.state["current"]["bundle"]),
        )
    }
}
fn required_code(venue: &str, code: &str) -> bool {
    match venue {
        "krx" => matches!(code, "opening_auction" | "regular" | "closing_auction"),
        "nxt" => matches!(code, "pre" | "main" | "after_execution"),
        _ => false,
    }
}
fn clock(s: i64) -> String {
    format!("{:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}
fn window(code: &str, start: i64, end: i64) -> Value {
    json!({"window_code":code,"start":clock(start),"end":clock(end)})
}
fn sort_windows(w: &mut [Value]) {
    w.sort_by_key(|w| (text(&w["start"]).to_string(), text(&w["end"]).to_string()));
}
fn validate_windows(w: &[Value]) -> Result<()> {
    let mut prev = None;
    for v in w {
        let start = calendar_contract::clock_seconds(text(&v["start"]))?;
        let end = calendar_contract::clock_seconds(text(&v["end"]))?;
        if start >= end || prev.is_some_and(|p| start < p) {
            bail!("import overlapping/empty sessions")
        }
        prev = Some(end);
    }
    Ok(())
}
fn make_entry(material: Value, generation: &str) -> Result<MarketCalendarEntry> {
    let row = &material["projection"];
    let state: CalendarState = serde_json::from_value(row["state"].clone())?;
    let mut source_refs = vec![];
    let mut source_row_hashes = vec![];
    let boundary_overrides = if material["kind"] == IMPORT && row["special"] == true {
        let contract = Contract::load()?;
        let mut boundary: calendar_contract::BoundaryOverrides = serde_json::from_value(json!({
            "timezone":row["boundary_overrides"]["timezone"],"windows":row["windows"],
            "candle_slot_contract_sha256":contract.boundary_proof_write_sha256,"boundary_proof_id":""}))?;
        let reference = format!("{STORE}/bundles/{generation}/manifest.json");
        let pairs = vec![(reference.clone(), generation.to_string())];
        boundary.boundary_proof_id = calendar_contract::boundary_proof_id(
            text(&row["market"]),
            text(&row["venue"]),
            text(&row["date"]),
            &boundary,
            &pairs,
        );
        contract.validate(
            text(&row["market"]),
            text(&row["venue"]),
            text(&row["date"]),
            &boundary,
            &pairs,
        )?;
        source_refs.push(reference);
        source_row_hashes.push(generation.to_string());
        Some(boundary)
    } else {
        None
    };
    Ok(MarketCalendarEntry {
        market: text(&row["market"]).into(),
        venue: text(&row["venue"]).into(),
        date: text(&row["date"]).into(),
        state,
        basis: state.basis().into(),
        source: format!("official:{}", text(&material["kind"])),
        boundary_overrides,
        holiday_observation: None,
        proof: CalendarProof {
            import: None,
            kind: text(&material["kind"]).into(),
            proof_id: sha(&material),
            official: Some(OfficialEvidence {
                generation_sha256: generation.into(),
                entry: material,
                observed: None,
                verified: true,
                health_failures: json!({}),
            }),
            provider_record_refs: vec![],
            raw_response_refs: vec![],
            request_hashes: vec![],
            response_hashes: vec![],
            end_proofs: vec![],
            source_refs,
            source_row_hashes,
        },
    })
}
pub fn admitted_at(e: &MarketCalendarEntry, now: DateTime<Utc>) -> bool {
    e.proof.official.as_ref().is_some_and(|p| {
        p.verified
            && e.state != CalendarState::Unverified
            && (e.proof.kind == FROZEN
                || timestamp(&p.entry["last_valid_checked_at"]).is_ok_and(|at| {
                    at <= now
                        && (past_covered(&e.market, &e.date, now, at) || (now - at).num_seconds() <= EXPIRE)
                }))
    })
}
pub fn expires(e: &MarketCalendarEntry) -> Option<i64> {
    use chrono::TimeZone;
    let now = Utc::now();
    if e.proof.kind != IMPORT || past(&e.market, &e.date, now) {
        return None;
    }
    let zone = if e.market == "us" {
        chrono_tz::America::New_York
    } else {
        chrono_tz::Asia::Seoul
    };
    let midnight = zone
        .from_local_datetime(
            &now.with_timezone(&zone)
                .date_naive()
                .succ_opt()?
                .and_hms_opt(0, 0, 0)?,
        )
        .single()?
        .timestamp();
    // Re-evaluate at market midnight; replay still compares the stored publication
    // and cannot promote a published unknown merely because its date has passed.
    let expiry = e
        .proof
        .official
        .as_ref()
        .and_then(|p| timestamp(&p.entry["last_valid_checked_at"]).ok())
        .map(|at| at.timestamp() + EXPIRE + 1)
        .filter(|at| *at > now.timestamp() && e.state != CalendarState::Unverified);
    Some(expiry.map_or(midnight, |at| at.min(midnight)))
}
pub fn replay(root: &Path, l: &mut ledger::MarketCalendarLedger) -> Result<()> {
    let stop = || root.to_str().is_some_and(crate::candle_store::collection_gate::is_shutting_down);
    if stop() {
        return Err(crate::candle_store::collection_gate::ShuttingDown.into());
    }
    let bundle = l
        .entries
        .iter()
        .any(|e| e.proof.kind == IMPORT)
        .then(|| Bundle::load(root));
    let frozen = l
        .entries
        .iter()
        .any(|e| e.proof.kind == FROZEN)
        .then(|| load_frozen(root));
    // Index the first row at each coordinate, matching the previous lookup.
    let mut frozen_entries = BTreeMap::new();
    if let Some(Ok(doc)) = &frozen {
        for row in arr(&doc["entries"]) {
            let p = &row["projection"];
            frozen_entries.entry((text(&p["market"]), text(&p["venue"]), text(&p["date"])))
                .or_insert(row);
        }
    }
    let now = Utc::now();
    let mut retained = BTreeMap::new();
    for (index, e) in l.entries.iter_mut().filter(|e| tagged(e)).enumerate() {
        if index % 64 == 0 && stop() {
            return Err(crate::candle_store::collection_gate::ShuttingDown.into());
        }
        let expected = (|| -> Result<MarketCalendarEntry> {
            let p = e.proof.official.as_ref().context("import proof absent")?;
            let want = match e.proof.kind.as_str() {
                IMPORT => bundle
                    .as_ref()
                    .context("import bundle absent")?
                    .as_ref()
                    .map_err(|e| anyhow::anyhow!("{e}"))?
                    .for_entry(root, e, now, &mut retained)?
                    .entry(&p.entry["projection"], now)?,
                FROZEN => {
                    let doc = frozen
                        .as_ref()
                        .context("frozen absent")?
                        .as_ref()
                        .map_err(|e| anyhow::anyhow!("{e}"))?;
                    let r = frozen_entries
                        .get(&(e.market.as_str(), e.venue.as_str(), e.date.as_str()))
                        .context("frozen date absent")?;
                    make_entry((*r).clone(), text(&doc["content_sha256"]))?
                }
                _ => bail!("unknown import proof"),
            };
            if serde_json::to_value(&want)? != serde_json::to_value(&*e)? {
                bail!("import ledger projection mismatch")
            }
            Ok(want)
        })();
        match expected {
            Ok(want) => *e = want,
            Err(err) => {
                e.state = CalendarState::Unverified;
                e.basis = "unverified".into();
                e.boundary_overrides = None;
                if let Some(p) = &mut e.proof.official {
                    p.verified = false;
                    p.health_failures = json!({"reason":err.to_string()});
                }
            }
        }
    }
    Ok(())
}

pub fn windows(e: &MarketCalendarEntry, c: &Contract) -> Result<Vec<Window>> {
    if !admitted_at(e, Utc::now()) {
        bail!("import date unverified")
    }
    let p = &e.proof.official.as_ref().context("proof")?.entry;
    if e.proof.kind == FROZEN {
        if p["resolved_windows"].is_null() {
            bail!("frozen_schedule_unverified")
        }
        return arr(&p["resolved_windows"])
            .iter()
            .map(|w| {
                Ok(Window {
                    code: text(&w["code"]).into(),
                    start: w["start"].as_i64().context("frozen start")?,
                    end: w["end"].as_i64().context("frozen end")?,
                    emission: text(&w["emission"]).into(),
                })
            })
            .collect::<Result<Vec<_>>>()
            .and_then(|w| {
                if e.state.is_open() && w.is_empty() {
                    bail!("frozen_schedule_unverified")
                } else {
                    Ok(w)
                }
            });
    }
    let row = &p["projection"];
    if !e.state.is_open() {
        return Ok(vec![]);
    }
    if arr(&row["windows"]).is_empty() {
        bail!("import_schedule_unverified");
    }
    let defaults = c.date_windows(if e.market == "us" { "us" } else { &e.venue }, &e.date)?;
    if row["special"] == false {
        return Ok(defaults.to_vec());
    }
    let mut out = vec![];
    for w in arr(&row["windows"]) {
        let d = defaults
            .iter()
            .find(|d| d.code == text(&w["window_code"]))
            .context("import slot declaration")?;
        let start = calendar_contract::clock_seconds(text(&w["start"]))?;
        let end = calendar_contract::clock_seconds(text(&w["end"]))?;
        let (start, end) = if d.emission == "SinglePrintAtBoundary" {
            (end, end + 1)
        } else {
            (start, end)
        };
        out.push(Window {
            code: d.code.clone(),
            start,
            end,
            emission: d.emission.clone(),
        });
    }
    Ok(out)
}
pub fn close(e: &MarketCalendarEntry, regular_only: bool) -> Result<i64> {
    if !admitted_at(e, Utc::now()) {
        bail!("import date unverified")
    }
    if e.proof.kind == FROZEN {
        return e.proof.official.as_ref().context("proof")?.entry["resolved_close"]
            .as_i64()
            .context("frozen_schedule_unverified");
    }
    windows(e, &Contract::load()?)?
        .iter()
        .filter(|w| {
            (w.emission != "None" || (e.venue == "krx" && w.code == "krx_aftermarket"))
                && (!regular_only || w.code == "regular")
        })
        .map(|w| {
            if w.emission == "SinglePrintAtBoundary" {
                w.start
            } else {
                w.end
            }
        })
        .max()
        .context("import_schedule_unverified")
}
pub fn health(e: &MarketCalendarEntry, now: DateTime<Utc>) -> Value {
    let p = e.proof.official.as_ref();
    let at = p.and_then(|p| timestamp(&p.entry["last_valid_checked_at"]).ok());
    let age = at.map(|at| (now - at).num_seconds());
    json!({"kind":e.proof.kind,"date_admissible":admitted_at(e,now),"stale":at.is_some_and(|at| !past_covered(&e.market, &e.date, now, at) && (now-at).num_seconds()>48*3600),
        "age_seconds":age,"as_of":at,"failures":p.map(|p|&p.health_failures)})
}

fn load_frozen(root: &Path) -> Result<Value> {
    let mut doc = json_file(root.join(FREEZE))?;
    let id = doc
        .as_object_mut()
        .context("frozen object")?
        .remove("content_sha256")
        .context("frozen identity")?;
    if id != sha(&doc)
        || doc["kind"] != FROZEN
        || doc["cutoff"] != "20260101"
        || timestamp(&doc["migrated_at"])? > Utc::now()
        || !is_hash(text(&doc["original_binding_sha256"]))
    {
        bail!("frozen integrity")
    }
    if hash(text(&doc["original_binding_raw"]).as_bytes()) != text(&doc["original_binding_sha256"])
        || doc["slot_contract_sha256"] != Contract::load()?.sha256
    {
        bail!("frozen binding/contract")
    }
    let mut keys = BTreeSet::new();
    for r in doc["entries"].as_array().context("frozen entries")? {
        let row = &r["projection"];
        date(text(&row["date"]))?;
        if text(&row["date"]) >= "20260101"
            || r["kind"] != FROZEN
            || !keys.insert((
                row["market"].to_string(),
                row["venue"].to_string(),
                row["date"].to_string(),
            ))
        {
            bail!("frozen range/duplicate")
        }
    }
    doc["content_sha256"] = id;
    Ok(doc)
}
/// Read current authoritative replay; emit an isolated archive and candidate
/// ledger. Never create or overwrite anything beneath the input DATA_ROOT.
pub fn freeze(root: &Path, out: &Path) -> Result<usize> {
    let root = root.canonicalize()?;
    let parent = out.parent().context("output parent")?.canonicalize()?;
    if parent.starts_with(&root) || out.exists() {
        bail!("freeze output must be new and outside DATA_ROOT")
    }
    let original_binding = read(root.join("shared/market-calendar/nxt-cutover.json"))?;
    binding(&root)?;
    let mut l = ledger::load_market_calendar(root.to_str().context("root encoding")?)?;
    let original_ledger = serde_json::to_value(&l)?;
    let c = Contract::load()?;
    let mut records = vec![];
    for e in l
        .entries
        .iter()
        .filter(|e| e.date.as_str() < "20260101" && super::tagged(e) && !tagged(e))
    {
        if e.state != CalendarState::Unverified && !super::admitted(e) {
            bail!("historical date not verified: {}/{}", e.venue, e.date)
        }
        let resolved = super::windows(e, &c).ok().map(|ws| {
            ws.into_iter()
                .map(|w| json!({"code":w.code,"start":w.start,"end":w.end,"emission":w.emission}))
                .collect::<Vec<_>>()
        });
        records.push(json!({"kind":FROZEN,"projection":{"market":e.market,"venue":e.venue,"date":e.date,"state":e.state},
            "original_entry":e,"resolved_windows":resolved,"resolved_close":super::close(e).ok()}));
    }
    if records.is_empty() {
        bail!("no verified historical official rows")
    }
    let mut doc = json!({"kind":FROZEN,"cutoff":"20260101","migrated_at":Utc::now().to_rfc3339(),
        "original_binding_sha256":hash(&original_binding),"original_binding_raw":String::from_utf8(original_binding)?,
        "slot_contract_sha256":c.sha256,"source_ledger_sha256":sha(&original_ledger),"entries":records});
    doc["content_sha256"] = json!(sha(&doc));
    for e in &mut l.entries {
        if let Some(r) = arr(&doc["entries"]).iter().find(|r| {
            r["projection"]["market"] == e.market
                && r["projection"]["venue"] == e.venue
                && r["projection"]["date"] == e.date
        }) {
            *e = make_entry(r.clone(), text(&doc["content_sha256"]))?;
        }
    }
    // Fail if a producer changed the verified input while the archive was built.
    if hash(&read(root.join("shared/market-calendar/nxt-cutover.json"))?)
        != text(&doc["original_binding_sha256"])
        || serde_json::to_value(ledger::load_market_calendar(
            root.to_str().context("root encoding")?,
        )?)? != original_ledger
    {
        bail!("freeze inputs changed; retry with a stable read-only snapshot")
    }
    std::fs::create_dir(out)?;
    std::fs::write(
        out.join("frozen-history.json"),
        serde_json::to_vec_pretty(&doc)?,
    )?;
    std::fs::write(
        out.join("market-calendar-ledger.json"),
        serde_json::to_vec_pretty(&l)?,
    )?;
    Ok(arr(&doc["entries"]).len())
}

#[cfg(test)]
mod tests;
