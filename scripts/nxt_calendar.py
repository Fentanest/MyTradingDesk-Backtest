"""N1 NXT evidence: immutable raw, replayable page walks, sparse exceptions.

The archiver owns transport; Rust alone writes market-ledger.json. Neither a
successful walk nor an absent date proves closure. Only the reviewed official
date-effective Article 4 rule_versions (and holiday raw for item 1) or a dated notice
may promote it. Item 5 never promotes absence. A shifted year-end closure needs
a dated notice: the previous trading day cannot be inferred from missing rows.
The 2026-09-14 repeal is represented by nonoverlapping effective ranges, never
a single current-PDF hash applied to history. KRX Article 5/annual holiday
raw is admitted independently by krx_calendar; neither axis borrows the other.
Interrupted walks leave immutable
orphan raw, never a completed manifest. Replays verify every
hash; content-addressing by request was rejected because responses evolve.
N14-A: basis follows Rust CalendarState::basis() on both projection paths.
Cutover compares an explicit NXT wire field set and diagnoses schema drift;
ignoring unknown fields was rejected because it could hide new evidence.
"""
from __future__ import annotations
import hashlib
import json
import os
from pathlib import Path
import tempfile
from datetime import datetime, timedelta, timezone
KST = timezone(timedelta(hours=9), name="Asia/Seoul")

# NXT subset of data_integrity_ledger.rs::MarketCalendarEntry. Rust remains
# the sole ledger writer; boundary overrides are sparse, never null-filled.
PROJECTION_REQUIRED_KEYS = frozenset({"market", "venue", "date", "state", "basis", "source", "proof"})
PROJECTION_OPTIONAL_KEYS = frozenset({"boundary_overrides"})
NXT_TRADE_FIELDS = tuple(f"{session}{field}" for session in ("pre", "main", "aft", "total")
                         for field in ("IsuCnt", "AccTrval", "AccTdQty")) + ("mktShr",)


def calendar_basis(state: str) -> str:
    """Wire mapping owned by Rust data_integrity_ledger::CalendarState::basis.

    N14-A r2 A2 fixes Unknown to state=unverified, basis=unverified. Explicit
    states reject new/invalid enums instead of guessing from a string prefix.
    The N14-A Rust regression compares all five states with this Python owner.
    """
    return {"confirmed_open": "confirmed", "confirmed_closed": "confirmed",
            "rule_projected_open": "rule_projected", "rule_projected_closed": "rule_projected",
            "unverified": "unverified"}[state]


def digest(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


def encode(value: object) -> bytes:
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n").encode()


def atomic(path: Path, raw: bytes, immutable: bool = False) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(prefix=".calendar-", suffix=".tmp", dir=path.parent)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(raw)
            stream.flush()
            os.fsync(stream.fileno())
        if immutable:
            try:
                os.link(name, path)
            except FileExistsError:
                if path.read_bytes() != raw:
                    raise RuntimeError(f"immutable calendar conflict: {path}")
        else:
            os.replace(name, path)
        directory = os.open(path.parent, os.O_RDONLY)
        try:
            os.fsync(directory)
        finally:
            os.close(directory)
    finally:
        if os.path.exists(name):
            os.unlink(name)


def save_raw(root: Path, raw: bytes) -> str:
    h = digest(raw)
    atomic(root / "calendar-raw" / (h + ".json"), raw, immutable=True)
    if read_raw(root, h) != raw:
        raise RuntimeError("calendar response hash conflict")
    return h


def read_raw(root: Path, h: str) -> bytes:
    if len(h) != 64 or any(c not in "0123456789abcdef" for c in h):
        raise ValueError("invalid response hash")
    raw = (root / "calendar-raw" / (h + ".json")).read_bytes()
    if digest(raw) != h:
        raise RuntimeError("calendar response hash conflict")
    return raw


def valid_date(day: str) -> str:
    if len(day) != 8 or datetime.strptime(day, "%Y%m%d").strftime("%Y%m%d") != day:
        raise ValueError("invalid calendar date")
    return day


def page_dates(rows: list[dict]) -> list[str]:
    """Allow only extra zero-trade rows within one response, never across pages.

    All 13 numeric fields must explicitly be zero; missing/null fields are not
    empty evidence. Apart from trade fields, only registDt may differ.
    """
    selected = {}
    for row in rows:
        day = valid_date(str(row["aggDd"]).strip())
        empty = all(type(row.get(field)) in (int, float) and row[field] == 0
                    for field in NXT_TRADE_FIELDS)
        if day in selected:
            previous, previous_empty = selected[day]
            metadata = {k: v for k, v in row.items() if k not in NXT_TRADE_FIELDS and k != "registDt"}
            previous_metadata = {k: v for k, v in previous.items() if k not in NXT_TRADE_FIELDS and k != "registDt"}
            if not (empty or previous_empty) or metadata != previous_metadata:
                raise RuntimeError("duplicate calendar date: conflicting NXT rows")
            if empty:
                continue
        selected[day] = (row, empty)
    if any(empty and sum(str(row["aggDd"]).strip() == day for row in rows) > 1
           for day, (_, empty) in selected.items()):
        raise RuntimeError("duplicate calendar date: conflicting NXT rows")
    return list(selected)


def walk(root: Path, source_url: str, fetch, page_unit: int, sleep, since: str, until: str) -> dict:
    valid_date(since)
    valid_date(until)
    if since > until:
        raise ValueError("inverted calendar range")
    pages, dates = [], set()
    rows_seen = 0
    end_kind = "last_page_empty"
    for page_index in range(1, 1001):
        body = {"pageIndex": page_index, "pageUnit": page_unit, "scBeginDe": since, "scEndDe": until}
        raw, payload = fetch(source_url, body)
        # Raw is retained even on schema failure. Never coerce missing/null to [].
        response_hash = save_raw(root, raw)
        if json.loads(raw) != payload:
            raise RuntimeError("raw/parsed calendar response mismatch")
        rows = payload.get("dailyInfoList")
        if not isinstance(rows, list):
            raise RuntimeError("dailyInfoList schema missing")
        current_dates = page_dates(rows)
        if dates.intersection(current_dates):
            raise RuntimeError("duplicate/stalled NXT calendar page")
        dates.update(current_dates)
        rows_seen += len(rows)
        pages.append({"page_index": page_index, "request_hash": digest(encode({"url": source_url, "body": body})),
                      "response_hash": response_hash, "row_count": len(rows), "request": body})
        if not rows:
            break
        # jqGrid explicitly maps total/records/page in the public page. Completion
        # requires all three and the cumulative count; merely short pages do not.
        if exhausted(payload, page_index, rows_seen):
            end_kind = "cursor_exhausted"
            break
        sleep()
    else:
        raise RuntimeError("NXT calendar page cap, no end proof")
    if not dates:
        raise RuntimeError("NXT calendar contains no dates")
    manifest = {"requested_range": {"start": since, "end": until}, "pages": pages,
                "end_proof": {"kind": end_kind, "evidence_response_hash": response_hash},
                "collected_at": datetime.now(timezone.utc).isoformat(), "source_url": source_url}
    manifest["walk_id"] = digest(encode(manifest))
    atomic(root / "calendar-proofs" / (manifest["walk_id"] + ".json"), encode(manifest), immutable=True)
    replay(root, manifest)
    return manifest


def exhausted(payload: dict, page_index: int, rows_seen: int) -> bool:
    return (all(type(payload.get(k)) is int for k in ["page", "total", "records"])
            and payload["page"] == page_index and payload["total"] == page_index
            and payload["records"] == rows_seen and rows_seen > 0)


def replay(root: Path, manifest: dict) -> dict[str, str]:
    content = dict(manifest)
    walk_id = content.pop("walk_id")
    if digest(encode(content)) != walk_id:
        raise RuntimeError("walk identity mismatch")
    if manifest["end_proof"]["kind"] not in ["last_page_empty", "cursor_exhausted"] or not manifest["pages"]:
        raise RuntimeError("missing walk end proof")
    dates = {}
    rows_seen = 0
    for i, page in enumerate(manifest["pages"], 1):
        if page["page_index"] != i or page["request"].get("pageIndex") != i:
            raise RuntimeError("page sequence mismatch")
        if digest(encode({"url": manifest["source_url"], "body": page["request"]})) != page["request_hash"]:
            raise RuntimeError("request hash mismatch")
        payload = json.loads(read_raw(root, page["response_hash"]))
        rows = payload["dailyInfoList"]
        if not isinstance(rows, list) or len(rows) != page["row_count"]:
            raise RuntimeError("row count mismatch")
        terminal = i == len(manifest["pages"])
        if not rows and not terminal:
            raise RuntimeError("empty page is not terminal")
        if terminal and manifest["end_proof"]["kind"] == "last_page_empty" and rows:
            raise RuntimeError("missing terminal empty response")
        rows_seen += len(rows)
        for day in page_dates(rows):
            if day in dates:
                raise RuntimeError("duplicate calendar date")
            dates[day] = page["response_hash"]
        if terminal and manifest["end_proof"]["kind"] == "cursor_exhausted" and not exhausted(payload, i, rows_seen):
            raise RuntimeError("cursor exhaustion lacks exact page/total/records")
    if manifest["pages"][-1]["response_hash"] != manifest["end_proof"]["evidence_response_hash"]:
        raise RuntimeError("terminal evidence mismatch")
    return dates


def boundary_id(market: str, venue: str, date: str, b: dict, pairs: list[tuple[str, str]]) -> str:
    windows = "".join(f"{w['window_code']}:{w['start']}-{w['end']};" for w in sorted(b["windows"], key=lambda w: (w["window_code"], w["start"], w["end"])))
    sources = "".join(f"{r}={h};" for r, h in sorted(pairs))
    suppressed = sorted(b.get("suppressed_windows", []))
    if suppressed:
        windows += "|suppressed:" + ",".join(suppressed)
    return digest("\0".join(["boundary-proof", "2" if suppressed else "1", market, venue, date, b["timezone"], b["candle_slot_contract_sha256"], windows, sources]).encode())


def boundary_proof_revisions(contract_path: Path) -> tuple[str, str, list[str]]:
    """Return the artifact hash plus the explicit boundary writer/read set.

    Projection-only additions may change the artifact bytes without changing
    the boundary proof vocabulary.  Keeping the prior proof revision on writes
    makes the previous reader a real rollback target during that transition.
    """
    raw = contract_path.read_bytes()
    current = digest(raw)
    compatibility = json.loads(raw).get("boundary_proof_compatibility", {})
    write = compatibility.get("write_sha256")
    reads = set(compatibility.get("read_sha256", []))
    reads.add(current)
    is_hash = lambda value: isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdefABCDEF" for c in value)
    if not is_hash(write) or write not in reads or any(not is_hash(value) for value in reads):
        raise RuntimeError("invalid boundary proof compatibility")
    return current, write, sorted(reads)


def proof(kind: str, hashes: list[str], walk_id: str, end_kind: str) -> dict:
    hashes = sorted(set(hashes))
    refs = [f"nxt-archiver/calendar-raw/{h}.json" for h in hashes]
    p = {"proof_id": "", "kind": kind, "provider_record_refs": [f"nxt-archiver/calendar-proofs/{walk_id}.json"],
         "raw_response_refs": refs, "request_hashes": [], "response_hashes": hashes,
         "end_proofs": [end_kind], "source_refs": refs, "source_row_hashes": hashes}
    p["proof_id"] = digest(encode(p))
    return p


def rule_for(day: str, evidence: dict, root: Path) -> dict | None:
    """Select exactly one reviewed, date-effective PDF; never infer a version."""
    valid_date(day)
    versions = []
    previous_end = ""
    for rule in sorted(evidence.get("rule_versions", []), key=lambda r: r["effective_start"]):
        start = valid_date(rule["effective_start"])
        end = rule.get("effective_end")
        if end is not None and valid_date(end) < start:
            raise RuntimeError("inverted rule effective range")
        if previous_end is None or start <= previous_end:
            raise RuntimeError("overlapping rule effective ranges")
        previous_end = end
        if any(type(rule.get(clause)) is not bool for clause in ["labor_day", "saturday", "year_end"]):
            raise RuntimeError("unreviewed rule clauses")
        if start <= day and (end is None or day <= end):
            versions.append(rule)
    if len(versions) > 1:
        raise RuntimeError("overlapping rule effective ranges")
    if not versions:
        return None
    rule = versions[0]
    if not read_raw(root, rule["response_hash"]).startswith(b"%PDF-"):
        raise RuntimeError("Article 4 evidence is not a PDF")
    return rule


def classify(day: str, observed_hash: str | None, evidence: dict, root: Path) -> tuple[str, str, list[str], list | None]:
    """Article 4 items 1–5, using the rule effective on the market date."""
    date = datetime.strptime(valid_date(day), "%Y%m%d").replace(tzinfo=KST)
    notices = [n for n in evidence.get("notices", []) if n["date"] == day]
    if len(notices) > 1:
        raise RuntimeError("conflicting dated NXT notices")
    notice = notices[0] if notices else None
    holiday = evidence.get("holidays", {}).get(day)
    # Never apply the amended PDF retroactively, or the old rule after repeal.
    rule = rule_for(day, evidence, root)
    hashes = []
    if notice:
        if notice["kind"] not in ["closed", "boundary"]:
            raise RuntimeError("unknown NXT notice kind")
        hashes = notice["response_hashes"]
        if not hashes or not notice.get("scNttNo") or not notice.get("url", "").startswith("https://www.nextrade.co.kr/"):
            raise RuntimeError("notice identity missing")
        for h in hashes:
            read_raw(root, h)
    rule_kind, rule_hashes = None, []
    if rule:
        rule_hash = rule["response_hash"]
        if holiday:  # Item 1 requires both independent source bytes and rule.
            read_raw(root, holiday)
            rule_kind, rule_hashes = "nxt_holiday_rule", [holiday, rule_hash]
        elif rule.get("labor_day") is True and day[4:] == "0501":  # Item 2.
            rule_kind, rule_hashes = "nxt_labour_day_rule", [rule_hash]
        elif rule.get("saturday") is True and date.weekday() == 5:  # Item 3.
            rule_kind, rule_hashes = "nxt_saturday_rule", [rule_hash]
        elif rule.get("year_end") is True and day[4:] == "1231" and date.weekday() != 6:
            # Item 4. Sunday is an item-1 holiday: without holiday raw we do
            # not relabel it as year-end, nor guess the preceding trading day.
            rule_kind, rule_hashes = "nxt_year_end_rule", [rule_hash]
    # Item 5 requires a notice. A successful page walk is never closure proof.
    closed = bool((notice and notice["kind"] == "closed") or rule_kind)
    if closed and (observed_hash or (notice and notice["kind"] == "boundary")):
        raise RuntimeError(f"open/closed conflict {day}")
    if notice and notice["kind"] == "boundary":
        return "confirmed_open", "nxt_boundary_notice", hashes, notice["windows"]
    if notice and notice["kind"] == "closed":
        return "confirmed_closed", "nxt_closure_notice", hashes, None
    if rule_kind:
        return "confirmed_closed", rule_kind, rule_hashes, None
    if observed_hash:
        return "confirmed_open", "nxt_daily_list", [observed_hash], None
    return "unverified", "nxt_absence_unverified", [], None


def candidate(root: Path, manifest: dict, evidence: dict, contract_path: Path, *, persist: bool = True) -> dict:
    dates = replay(root, manifest)
    _, contract_hash, _ = boundary_proof_revisions(contract_path)
    entries = []
    prior_path = root / "calendar-rule-projection.json"
    prior = json.loads(prior_path.read_bytes()) if prior_path.exists() else {}
    prior_days = {e["date"]: e for e in prior.get("entries", []) if e["venue"] == "nxt" and e["state"].startswith("rule_projected_")}
    start = datetime.strptime(manifest["requested_range"]["start"], "%Y%m%d").replace(tzinfo=timezone.utc)
    end = datetime.strptime(manifest["requested_range"]["end"], "%Y%m%d").replace(tzinfo=timezone.utc)
    if (end-start).days + 1 > 61660:
        raise RuntimeError("calendar candidate entry cap")
    current = start
    while current <= end:
        day = current.strftime("%Y%m%d")
        try:
            state, kind, hashes, windows = classify(day, dates.get(day), evidence, root)
        except RuntimeError as error:
            if str(error) != f"open/closed conflict {day}" or not dates.get(day) or day not in prior_days:
                raise
            alert = {"kind": "rule_projection_mismatch", "date": day, "projected": prior_days[day],
                     "confirmed_state": "confirmed_open", "walk_id": manifest["walk_id"], "response_hash": dates[day]}
            atomic(root / "rule-mismatches" / f"{digest(encode(alert))}.json", encode(alert), immutable=True)
            state, kind, hashes, windows = "confirmed_open", "nxt_daily_list", [dates[day]], None
        p = proof(kind, hashes, manifest["walk_id"], manifest["end_proof"]["kind"])
        e = {"market": "kr", "venue": "nxt", "date": day, "state": state, "basis": calendar_basis(state),
             "source": "nextrade:independent-calendar", "proof": p}
        if windows is not None:
            b = {"timezone": "Asia/Seoul", "windows": windows, "candle_slot_contract_sha256": contract_hash}
            b["boundary_proof_id"] = boundary_id("kr", "nxt", day, b, list(zip(p["source_refs"], p["source_row_hashes"])))
            e["boundary_overrides"] = b
        entries.append(e)
        current += timedelta(days=1)
    result = {"schema_version": 2, "walk_ids": [manifest["walk_id"]], "entries": entries}
    if persist:
        atomic(root / "calendar-candidate.json", encode(result))
        publish_rule_projection(root, manifest, evidence, contract_path)
    return result


def projection_evidence(root: Path, contract_path: Path) -> dict:
    """Upgrade reviewed coverage metadata without replacing operator notices.

    No HTTP here: packaged raw is already reviewed N1 evidence. Copying a new
    metadata catalog wholesale over newly acquired notices was rejected.
    """
    target = root / "calendar-evidence.json"
    existing = json.loads(target.read_bytes()) if target.exists() else {}
    fixtures = contract_path.parent / "fixtures/nxt-calendar"
    packaged = json.loads((fixtures / "calendar-evidence.json").read_bytes())
    if not existing:
        existing = packaged
    else:
        for key in ("holiday_coverage", "krx"):
            if key not in existing and key in packaged:
                existing[key] = packaged[key]
    # One-time admission of the reviewed KRX catalog upgrades the previous
    # explicit unavailable placeholder, preserving runtime operator notices.
    # A failed refresh or a newer catalog must never be reset from the package.
    incoming = packaged.get("krx", {})
    current = existing.get("krx", {})
    if incoming.get("catalog_revision") and not current.get("catalog_revision") and not current.get("rule_versions"):
        existing["krx"] = {**incoming, "notices": current.get("notices", incoming.get("notices", []))}
    for source in packaged.get("sources", []):
        raw = (fixtures / source["raw_ref"]).read_bytes()
        if digest(raw) != source["response_hash"]:
            raise RuntimeError("packaged rule source hash mismatch")
        save_raw(root, raw)
    for record in incoming.get("captures", []):
        raw = read_raw(root, record["manifest_hash"])
        atomic(root / "calendar-proofs" / (record["manifest_id"] + ".json"), raw, immutable=True)
    if not target.exists() or json.loads(target.read_bytes()) != existing:
        atomic(target, encode(existing))
    return existing


def holiday_coverage(day: str, evidence: dict, root: Path) -> list[str]:
    matches = []
    for coverage in evidence.get("holiday_coverage", []):
        start, end = valid_date(coverage["start"]), valid_date(coverage["end"])
        if start > end or not coverage.get("response_hashes"):
            raise RuntimeError("invalid holiday source coverage")
        if start <= day <= end:
            matches.append(coverage)
    if len(matches) > 1:
        raise RuntimeError("overlapping holiday coverage")
    if not matches:
        return []
    hashes = matches[0]["response_hashes"]
    for h in hashes:
        read_raw(root, h)
    return hashes


def project_rule_day(day: str, venue: str, evidence: dict, root: Path):
    """Future open is explicitly rule-derived, never a completed broker walk."""
    coverage = holiday_coverage(day, evidence, root)
    if not coverage:
        return "unverified", [], None
    if venue == "nxt":
        rule = rule_for(day, evidence, root)
        if rule is None:
            return "unverified", [], None
        state, _, hashes, windows = classify(day, None, evidence, root)
        # Rule-authorized ordinary weekdays may be projected open. The complete
        # holiday source, effective regulation and reviewed notice catalog bind
        # this absence decision; historical classify() stays unchanged.
        if state == "unverified":
            state = "confirmed_open"
        hashes = sorted(set(coverage + hashes + [rule["response_hash"]]))
    elif venue == "krx":
        import krx_calendar
        state, hashes, windows = krx_calendar.project(day, evidence, root)
        return state, sorted(set(coverage + hashes)), windows
    else:
        raise ValueError("unsupported rule projection venue")
    return state.replace("confirmed_", "rule_projected_"), hashes, windows


def rule_cutover_path(root: Path) -> Path:
    mounted = root / "shared/market-calendar/nxt-cutover.json"
    return mounted if mounted.exists() else root.parent / "shared/market-calendar/nxt-cutover.json"


def publish_rule_projection(root: Path, manifest: dict, evidence: dict, contract_path: Path) -> dict:
    coverage = evidence.get("holiday_coverage", [])
    cutoff = manifest["requested_range"]["end"]
    cutover = rule_cutover_path(root)
    if cutover.exists():
        binding = json.loads(cutover.read_bytes())
        # Official schema 4 binds readers/contracts, not a confirmed-through
        # date. Keep this legacy projection anchored to the completed walk.
        if binding.get("schema_version") != 4 or binding.get("mode") != "official":
            cutoff = valid_date(binding["watermark"])
    horizon = max((valid_date(c["end"]) for c in coverage), default=cutoff)
    if (datetime.strptime(horizon, "%Y%m%d") - datetime.strptime(cutoff, "%Y%m%d")).days > 3660:
        raise RuntimeError("rule horizon exceeds bounded calendar projection")
    catalog_hash = save_raw(root, encode(evidence))
    entries = []
    _, boundary_write_revision, _ = boundary_proof_revisions(contract_path)
    current = datetime.strptime(cutoff, "%Y%m%d").replace(tzinfo=KST) + timedelta(days=1)
    end = datetime.strptime(horizon, "%Y%m%d").replace(tzinfo=KST)
    while current <= end:
        day = current.strftime("%Y%m%d")
        for venue in ("nxt", "krx"):
            reason = None
            try:
                state, hashes, windows = project_rule_day(day, venue, evidence, root)
            except (OSError, RuntimeError, ValueError, KeyError, TypeError) as error:
                # A newly admitted but incomplete notice must close only its
                # affected axis, not keep serving a stale projected-open row.
                state, hashes, windows = "unverified", [], None
                reason = f"rule_evidence_unavailable:{type(error).__name__}"
            p = proof(f"{venue}_{state}", hashes + [catalog_hash], manifest["walk_id"], "rule_projection")
            if venue == "krx" and state.startswith("rule_projected_"):
                # Bind semantic request identities as well as response bytes.
                import krx_calendar
                manifests = [json.loads(read_raw(root, r["manifest_hash"]))
                             for r in krx_calendar.projection_records(day, evidence)]
                p["request_hashes"] = sorted({m["request_hash"] for m in manifests})
                p["provider_record_refs"] += sorted({f"nxt-archiver/calendar-proofs/{m['manifest_id']}.json"
                                                     for m in manifests})
                p["proof_id"] = ""
                p["proof_id"] = digest(encode(p))
            e = {"market": "kr", "venue": venue, "date": day, "state": state,
                 "basis": calendar_basis(state),
                 "source": f"{venue}:rule-projected", "proof": p}
            if reason:
                e["reason"] = reason
            if windows is not None:
                b = {"timezone": "Asia/Seoul", "windows": windows,
                     "candle_slot_contract_sha256": boundary_write_revision}
                notices = evidence.get("notices", []) if venue == "nxt" else evidence.get("krx", {}).get("notices", [])
                notice = next((n for n in notices if n["date"] == day), {})
                if notice.get("suppressed_windows"):
                    b["suppressed_windows"] = notice["suppressed_windows"]
                b["boundary_proof_id"] = boundary_id("kr", venue, day, b, list(zip(p["source_refs"], p["source_row_hashes"])))
                e["boundary_overrides"] = b
            entries.append(e)
        current += timedelta(days=1)
    result = {"schema_version": 1, "confirmed_through": cutoff, "horizon": horizon,
              "source_revision": catalog_hash, "entries": entries}
    result["projection_revision"] = digest(encode(result))
    atomic(root / "calendar-rule-projection.json", encode(result))
    return result


def refresh_rule_projection(root: Path, contract_path: Path) -> dict | None:
    path = root / "calendar-candidate.json"
    if not path.exists():
        return None
    candidate_data = json.loads(path.read_bytes())
    walk_id = candidate_data["walk_ids"][-1]
    manifest = json.loads((root / "calendar-proofs" / f"{walk_id}.json").read_bytes())
    replay(root, manifest)
    return publish_rule_projection(root, manifest, projection_evidence(root, contract_path), contract_path)


def cutover_payload(result: dict, manifest: dict, rust_ready: dict, go_ready: dict, watermark: str) -> dict:
    valid_date(watermark)
    if result.get("schema_version") != 2 or result.get("walk_ids") != [manifest["walk_id"]]:
        raise RuntimeError("cutover candidate/walk identity mismatch")
    if manifest["requested_range"]["start"] > "20250304":
        raise RuntimeError("walk does not cover NXT opening")
    revision = rust_ready.get("reader_revision")
    for ready in [rust_ready, go_ready]:
        if ready.get("status") != "healthy" or not revision or revision == "unversioned" or ready.get("reader_revision") != revision:
            raise RuntimeError("both current readers must be healthy")
        if ready.get("market_ledger_read_versions") != [1, 2] or ready.get("provider_cache_read_versions") != [1, 2]:
            raise RuntimeError("v2 readers not confirmed")
    if rust_ready["candle_slot_contract_sha256"] != go_ready["candle_slot_contract_sha256"]:
        raise RuntimeError("contract_mismatch")
    boundary_write_revision = rust_ready.get("boundary_proof_write_sha256")
    if not boundary_write_revision or boundary_write_revision != go_ready.get("boundary_proof_write_sha256"):
        raise RuntimeError("boundary proof writer mismatch")
    for ready in [rust_ready, go_ready]:
        if boundary_write_revision not in ready.get("boundary_proof_read_sha256", []):
            raise RuntimeError("boundary proof reader mismatch")
    if manifest["requested_range"]["end"] < watermark or manifest["end_proof"]["kind"] not in ["last_page_empty", "cursor_exhausted"]:
        raise RuntimeError("walk does not cover cutover")
    seen = {}
    for entry in result["entries"]:
        day = entry["date"]
        if entry["market"] != "kr" or entry["venue"] != "nxt":
            raise RuntimeError("invalid cutover axis")
        if day in seen:
            raise RuntimeError("duplicate cutover date")
        seen[day] = entry
    day = datetime(2025, 3, 4, tzinfo=timezone.utc)
    end = datetime.strptime(watermark, "%Y%m%d").replace(tzinfo=timezone.utc)
    if day > end:
        raise RuntimeError("cutover before NXT opening")
    while day <= end:
        entry = seen.get(day.strftime("%Y%m%d"))
        if not entry or entry["state"] not in ["confirmed_open", "confirmed_closed"] or not entry["proof"]["source_refs"] or not entry["proof"]["proof_id"]:
            raise RuntimeError(f"unverified cutover date {day:%Y%m%d}")
        if (b := entry.get("boundary_overrides")) and b["candle_slot_contract_sha256"] != boundary_write_revision:
            raise RuntimeError("contract_mismatch")
        day += timedelta(days=1)
    return {"watermark": watermark, "verified_at": datetime.now(timezone.utc).isoformat(), "walk_ids": result["walk_ids"],
            "schema_version": 3,
            "candle_slot_contract_sha256": rust_ready["candle_slot_contract_sha256"],
            "reader_revisions": {"rust": revision, "go": revision}}


def weekend_agreement(candidate: dict, canonical: dict) -> bool:
    """CAL-0a: accept exactly candidate + Rust weekend rule, never a cutoff bypass."""
    if candidate["state"] != "confirmed_closed" or canonical["state"] != "confirmed_closed":
        return False
    day = candidate["date"]
    if datetime.strptime(day, "%Y%m%d").weekday() < 5:
        return False
    proof = canonical["proof"]
    refs = [r for r in proof["source_refs"] if r.startswith("calendar-rule:weekend|")]
    if len(refs) != 1:
        return False
    parts = refs[0].split("|")
    if (len(parts) != 8 or parts[:5] != ["calendar-rule:weekend", "v1", "kr", "nxt", "Asia/Seoul"]
            or parts[7] != day):
        return False
    for value in parts[5:]:
        valid_date(value)
    if not parts[5] <= day <= parts[6]:
        return False
    # CalendarProof field order is Rust/Go's existing ordered JSON hash contract.
    fields = ["provider_record_refs", "raw_response_refs", "request_hashes", "response_hashes",
              "end_proofs", "source_refs", "source_row_hashes"]
    expected = {"proof_id": "", "kind": "calendar_evidence_agreement"}
    for field in fields:
        added = refs if field == "source_refs" else [digest(refs[0].encode())] if field == "source_row_hashes" else []
        expected[field] = sorted(set(candidate["proof"][field] + added))
    expected["proof_id"] = digest(json.dumps(expected, ensure_ascii=False, separators=(",", ":")).encode())
    row = dict(candidate, source="calendar-rule:weekend", proof=expected)
    return canonical == row


def verify_projection(result: dict, ledger: dict, watermark: str) -> None:
    # C2's v3 envelope can carry unchanged legacy NXT observations. It does
    # not turn official schedules into this raw-walk projection or relax its
    # exact row/proof comparison below. Old v2 projections stay readable.
    if ledger["schema_version"] not in (2, 3):
        raise RuntimeError("supported v2/v3 writer projection not published")
    if ledger["schema_version"] == 3 and ledger.get("writer_revision") != "n14-holiday-observation-writer-v1":
        raise RuntimeError("v3 writer revision mismatch")
    actual = {}
    for entry in ledger["entries"]:
        if entry["market"] == "kr" and entry["venue"] == "nxt":
            if entry["date"] in actual:
                raise RuntimeError("duplicate canonical NXT date")
            actual[entry["date"]] = entry
    for entry in result["entries"]:
        day = entry["date"]
        if day > watermark:
            continue
        canonical = actual.get(day)
        if canonical is None:
            raise RuntimeError(f"canonical NXT projection differs from verified candidate: date={day} missing canonical entry")
        proof = canonical.get("proof", {})
        if (proof.get("official") is not None or canonical.get("source", "").startswith("official:")
                or proof.get("kind", "").startswith("official_")):
            raise RuntimeError("official NXT evidence requires official cutover verification")
        for owner, row in (("candidate", entry), ("canonical", canonical)):
            missing = sorted(PROJECTION_REQUIRED_KEYS - row.keys())
            unknown = sorted(row.keys() - PROJECTION_REQUIRED_KEYS - PROJECTION_OPTIONAL_KEYS)
            if missing or unknown:
                raise RuntimeError(f"NXT projection field set differs: date={day} owner={owner} missing_keys={missing} unknown_keys={unknown}")
        fields = PROJECTION_REQUIRED_KEYS | PROJECTION_OPTIONAL_KEYS
        differing = sorted(key for key in fields
                           if (key in entry) != (key in canonical) or entry.get(key) != canonical.get(key))
        if differing and not weekend_agreement(entry, canonical):
            raise RuntimeError(f"canonical NXT projection differs from verified candidate: date={day} differing_keys={differing}")


def backfill_manifest(result: dict, manifest: dict, evidence: dict) -> dict:
    """Explicit coverage and unresolved dates; never fill absent boundaries."""
    entries = result["entries"]
    exceptions = [{"date": e["date"], "boundary_overrides": e["boundary_overrides"],
                   "source_refs": e["proof"]["source_refs"]}
                  for e in entries if e.get("boundary_overrides")]
    return {"schema_version": 2, "market": "kr", "venue": "nxt",
            "requested_range": manifest["requested_range"], "walk_ids": result["walk_ids"],
            "date_count": len(entries),
            "state_counts": {state: sum(e["state"] == state for e in entries)
                             for state in ["confirmed_open", "confirmed_closed", "unverified"]},
            "unverified_dates": [e["date"] for e in entries if e["state"] == "unverified"],
            "boundary_count": len(exceptions), "boundaries": exceptions,
            "sources": evidence.get("sources", []),
            "other_axes": [{"market": market, "venue": venue, "status": "unverified_boundary_history",
                            "reason": "Local v1 cache has no boundary evidence; authority outside permitted NXT/holiday sources",
                            "next_step": "Obtain dated exchange boundary history before N2 boundary consumption"}
                           for market, venue in [("kr", "krx"), ("us", "regular")]]}


def main() -> None:
    import argparse
    parser = argparse.ArgumentParser(description="Offline NXT replay, backfill and verified reader cutover")
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--walk-id", required=True)
    parser.add_argument("--contract", type=Path, required=True)
    parser.add_argument("--watermark")
    parser.add_argument("--rust-ready", type=Path)
    parser.add_argument("--go-ready", type=Path)
    parser.add_argument("--cutover-dir", type=Path)
    args = parser.parse_args()
    if len(args.walk_id) != 64 or any(c not in "0123456789abcdef" for c in args.walk_id):
        parser.error("invalid walk ID")
    manifest = json.loads((args.root / "calendar-proofs" / (args.walk_id + ".json")).read_bytes())
    evidence = json.loads((args.root / "calendar-evidence.json").read_bytes())
    result = candidate(args.root, manifest, evidence, args.contract)
    backfill = backfill_manifest(result, manifest, evidence)
    atomic(args.root / "calendar-backfill.json", encode(backfill))
    if args.cutover_dir:
        if not all([args.watermark, args.rust_ready, args.go_ready]):
            parser.error("cutover requires watermark and both current reader readiness files")
        # Reconstructed above from immutable raw; never trust a supplied candidate.
        ready = [json.loads(path.read_bytes()) for path in [args.rust_ready, args.go_ready]]
        if any(r.get("status") not in ["ok", "healthy", "ready"] for r in ready):
            raise RuntimeError("both services must be healthy")
        verify_projection(result, json.loads((args.cutover_dir / "market-ledger.json").read_bytes()), args.watermark)
        ready = [r.get("calendar_reader", r) for r in ready]
        payload = cutover_payload(result, manifest, *ready, args.watermark)
        atomic(args.cutover_dir / "nxt-cutover.json", encode(payload))
    print(json.dumps({"state_counts": backfill["state_counts"], "boundary_count": backfill["boundary_count"],
                      "unverified_dates": backfill["unverified_dates"], "watermark": args.watermark if args.cutover_dir else None}))


if __name__ == "__main__":
    main()
