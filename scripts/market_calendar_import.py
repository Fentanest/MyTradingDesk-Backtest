#!/usr/bin/env python3
"""CALIMP-P1 shadow importer for the external market calendar (plan v0.3 §2·§3·§5).

Shadow only. `fetch` writes a verified bundle under --store; `convert` and
`shadow-compare` read it. Nothing in the core loader, ledger projection, NXT
binding, admission or ingestion scheduler reads this output (P2/P3). The
production calendar is read with GET /api/market-calendar only.
"""
import argparse
import datetime as dt
import hashlib
import json
import os
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.utils import atomic_write_bytes  # noqa: E402

import re
import tempfile
import urllib.parse
import urllib.request
from zoneinfo import ZoneInfo

BASE_URL = "https://raw.githubusercontent.com/Fentanest/WorklazyTools/market-calendar-data/public/v2/"
CONVERTER_VERSION = "calimp-p1-v1"
# §7-4: warn after the existing 48h stale threshold; scope unverified after 7 days.
WARN_AFTER = dt.timedelta(hours=48)
EXPIRE_AFTER = dt.timedelta(days=7)
CONTRACT_DIR = Path(__file__).resolve().parents[1] / "apps/open-trading-api/contracts"
YEAR_FILE = re.compile(r"calendar-(\d{4})\.json")
# Sessions the external calendar guarantees, in this repository's contract names.
REQUIRED = {"krx": ("opening_auction", "regular", "closing_auction"),
            "nxt": ("pre", "main", "after_execution")}
CODE_MAP = {("nxt", "after"): "after_execution"}
US_ZONE, KR_ZONE = "America/New_York", "Asia/Seoul"
KST = dt.timezone(dt.timedelta(hours=9))
# Daily settlement times (candle_store::venue_settle_hhmm); compose defaults
# CANDLE_UPDATE_AT_KRX 20:10 (after the KRX 16:00~20:00 after-market, KR_DAILY_SETTLE_FLOOR)
# / CANDLE_UPDATE_AT_NXT 20:30.
SETTLE = {"krx": 20 * 3600 + 10 * 60, "nxt": 20 * 3600 + 30 * 60}


class BundleError(Exception):
    pass


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def iso(at):
    return at.astimezone(dt.timezone.utc).isoformat()


def parse_at(text):
    return dt.datetime.fromisoformat(text.replace("Z", "+00:00"))


def utc_now():
    return dt.datetime.now(dt.timezone.utc)


def http_get(url, timeout=30):
    with urllib.request.urlopen(url, timeout=timeout) as response:
        return response.read()


def write_atomic(path, raw):
    atomic_write_bytes(path, raw)



def load_state(store):
    try:
        return json.loads((Path(store) / "state.json").read_text())
    except FileNotFoundError:
        return {"schema_version": 1, "current": None, "last_success_download_at": None,
                "scope_success": {}, "latest_manifest": None, "bundle_scopes": {},
                "pending_downgrades": {}, "last_attempt": None}


def save_state(store, state):
    write_atomic(Path(store) / "state.json", json.dumps(state, indent=1, sort_keys=True).encode())


def scope_key(venue, year):
    return f"{venue}-{year}"


def parse_manifest(raw):
    manifest = json.loads(raw)
    if type(manifest.get("schema_version")) is not int or manifest.get("schema_version") not in (1, 2) \
            or not isinstance(manifest.get("files"), list) \
            or not isinstance(manifest.get("scopes"), list) or not manifest.get("generation_id"):
        raise BundleError("manifest schema")
    for item in manifest["files"]:
        match = YEAR_FILE.fullmatch(str(item.get("path", "")))
        if not match or int(match.group(1)) != item.get("year") or len(str(item.get("sha256", ""))) != 64:
            raise BundleError(f"manifest file entry: {item.get('path')!r}")
    return manifest


def scope_view(manifest):
    return {scope_key(s["venue"], s["year"]): {k: s.get(k) for k in ("included", "validity", "reason", "last_checked_at",
                                                               "unpublished", "unpublished_evidence")}
            for s in manifest["scopes"]}


def scope_ok(scope):
    return bool(scope) and scope.get("validity") == "valid" and bool(scope.get("included"))


def effective_scopes(state):
    """Installed bundle's scopes, lowered by any held/stale seen since that bundle.

    A downgrade applies as soon as a manifest shows it; it is released only when
    a later bundle (manifest + every file) verifies and is installed.
    """
    scopes = {k: dict(v) for k, v in (state.get("bundle_scopes") or {}).items()}
    for key, scope in (state.get("pending_downgrades") or {}).items():
        scopes[key] = dict(scope)
    return scopes


def fetch(store, get=http_get, now=None):
    """Download manifest + year files; install only when every manifest sha256 matches."""
    now = now or utc_now()
    store = Path(store)
    state = load_state(store)
    state["last_attempt"] = {"at": iso(now), "ok": False, "error": None}
    try:
        manifest_raw = get(BASE_URL + "manifest.json")
        manifest = parse_manifest(manifest_raw)
        view = scope_view(manifest)
        state["latest_manifest"] = {"sha256": sha(manifest_raw), "generation_id": manifest["generation_id"],
                                    "fetched_at": iso(now), "scopes": view}
        # Held/stale apply immediately, even if the bundle below fails: old valid
        # rows must not hide the latest validity. A valid scope here releases
        # nothing until the matching bundle verifies (below).
        state.setdefault("pending_downgrades", {}).update({k: v for k, v in view.items() if not scope_ok(v)})
        files = {}
        for item in manifest["files"]:
            raw = get(BASE_URL + item["path"])
            if sha(raw) != item["sha256"]:
                raise BundleError(f"sha256 mismatch: {item['path']}")
            if not isinstance(json.loads(raw), list):
                raise BundleError(f"year file is not a row list: {item['path']}")
            files[item["path"]] = raw
        bundle_id = sha(manifest_raw)
        final = store / "bundles" / bundle_id
        if not final.exists():
            (store / "bundles").mkdir(parents=True, exist_ok=True)
            tmp = Path(tempfile.mkdtemp(dir=store / "bundles", prefix=".incoming-"))
            (tmp / "manifest.json").write_bytes(manifest_raw)
            for name, raw in files.items():
                (tmp / name).write_bytes(raw)
            os.replace(tmp, final)
        for scope in manifest["scopes"]:
            # §2: only a valid scope's own last_checked_at counts as success.
            # held/stale, another year's publication or a re-download never extend it.
            if scope.get("validity") != "valid" or not scope.get("included"):
                continue
            key = scope_key(scope["venue"], scope["year"])
            checked = min(parse_at(scope["last_checked_at"]), now)
            previous = state["scope_success"].get(key)
            if previous is None or checked > parse_at(previous["last_valid_checked_at"]):
                state["scope_success"][key] = {"last_valid_checked_at": iso(checked),
                                               "evidence_generation": scope.get("evidence_generation"),
                                               "generation_id": manifest["generation_id"]}
        state["current"] = {"bundle": bundle_id, "generation_id": manifest["generation_id"],
                            "downloaded_at": (state.get("current") or {}).get("downloaded_at")
                            if (state.get("current") or {}).get("bundle") == bundle_id else iso(now),
                            "files": {item["path"]: item["sha256"] for item in manifest["files"]}}
        state["bundle_scopes"] = view
        for key, scope in view.items():
            if scope_ok(scope):
                state["pending_downgrades"].pop(key, None)
        state["last_success_download_at"] = iso(now)
        state["last_attempt"]["ok"] = True
    except (BundleError, OSError, ValueError, KeyError, TypeError) as error:
        state["last_attempt"]["error"] = f"{type(error).__name__}: {error}"
    save_state(store, state)
    return state


def scope_freshness(state, key, now):
    success = state.get("scope_success", {}).get(key)
    if not success:
        return "expired", None
    age = now - parse_at(success["last_valid_checked_at"])
    return ("expired" if age > EXPIRE_AFTER else "warn" if age > WARN_AFTER else "fresh"), age


def load_bundle(store, state):
    current = state.get("current")
    if not current:
        raise BundleError("no verified bundle")
    root = Path(store) / "bundles" / current["bundle"]
    manifest_raw = (root / "manifest.json").read_bytes()
    if sha(manifest_raw) != current["bundle"]:
        raise BundleError("stored manifest changed")
    files = {}
    for name, digest in current["files"].items():
        raw = (root / name).read_bytes()
        if sha(raw) != digest:
            raise BundleError(f"stored file changed: {name}")
        files[name] = raw
    return json.loads(manifest_raw), files


def secs(clock):
    if not isinstance(clock, str) or re.fullmatch(r"[0-9]{2}:[0-9]{2}:[0-9]{2}", clock) is None:
        raise ValueError("HH:MM:SS required")
    hours, minutes, seconds = (int(part) for part in clock.split(":"))
    if hours > 24 or minutes >= 60 or seconds >= 60 or (hours == 24 and (minutes or seconds)):
        raise ValueError("invalid clock")
    return hours * 3600 + minutes * 60 + seconds


def clock(seconds):
    return f"{seconds // 3600:02d}:{seconds % 3600 // 60:02d}:{seconds % 60:02d}"


class Contracts:
    """Required session windows from this repository's session contracts."""

    def __init__(self, directory=CONTRACT_DIR):
        self.kr = json.loads((Path(directory) / "domestic-session-contract.json").read_text())
        us = json.loads((Path(directory) / "us-session-contract.json").read_text())
        projection = json.loads((Path(directory) / "calendar-projection-contract.json").read_text())
        after = projection["us_early_close_after"]
        self.early_close_after = (secs(after["start"]), secs(after["end"]))
        self.krx_break_prefix = projection["krx_regular_break_note_prefix"]
        self.ignored_source_sessions = projection["ignored_source_sessions"]
        self.us = {w["code"]: (w["start_min"] * 60, w["end_min"] * 60) for w in us["windows"] if w["code"] != "daytime"}
        slot = json.loads((Path(directory) / "candle-slot-contract.json").read_text())["candle_slot_windows"]
        bounds = self.kr["boundaries"]
        # periods.rs ordinary close: SinglePrint → its boundary point, Continuous → end.
        self.kr_close = {axis: max(bounds[w["boundary"]] if w["emission"] == "SinglePrintAtBoundary"
                                   else bounds[w["end_boundary"]] for w in slot[axis] if w["emission"] != "None")
                         for axis in ("krx", "nxt")}
        # periods.rs: an official day with a KRX after-market window counts its lag from this end.
        self.krx_after_close = max(bounds[w["end_boundary"]] for w in slot["krx"] if w["code"] == "krx_aftermarket")
        selector = self.kr["effective_selector"]
        self.effective_from = selector["rules"][0]["effective_from"].replace("-", "")
        self.legacy_boundaries = selector["legacy_overrides"]["boundaries"]

    def kr_required(self, venue, date):
        # The date's own schedule: pre-2026-09-14 legacy boundaries stay in force.
        bounds = dict(self.kr["boundaries"])
        if date < self.effective_from:
            bounds.update(self.legacy_boundaries)
        windows = [(w["code"], bounds[w["start_boundary"]], bounds[w["end_boundary"]])
                   for w in self.kr["official_windows"][venue] if w["code"] in REQUIRED[venue]]
        return sorted(windows, key=lambda w: (w[1], w[2]))


def normalize_kr(venue, sessions, ignored=()):
    out = []
    for session in sessions:
        if session.get("tz") != KR_ZONE:
            raise ValueError("session timezone")
        if session["code"] in ignored:
            continue
        code = CODE_MAP.get((venue, session["code"]), session["code"])
        if code not in REQUIRED[venue]:
            raise ValueError(f"unsupported session code {session['code']}")
        out.append([code, secs(session["start"]), secs(session["end"])])
    auction = next((w for w in out if w[0] == "closing_auction"), None)
    for window in out:
        # KRX continuous trading ends where the closing auction begins (15:20 rule).
        if venue == "krx" and window[0] == "regular" and auction and window[2] > auction[1]:
            window[2] = auction[1]
    out.sort(key=lambda w: (w[1], w[2]))
    previous = None
    for code, start, end in out:
        if start >= end or (previous is not None and start < previous):
            raise ValueError("overlapping or empty sessions")
        previous = end
    # 새 세대 번들은 KRX 점심 휴장을 regular 2창으로 낸다. L7-D 와 같은 의미로
    # 정규장 외곽 하나와 장중 휴장 구간으로 접는다. 원천 창 밖의 보정은 하지 않는다.
    split_break = None
    regular = [w for w in out if w[0] == "regular"]
    if venue == "krx" and len(regular) > 1:
        if len(regular) != 2:
            raise ValueError("split regular sessions")
        first, second = regular
        if first[2] >= second[1]:
            raise ValueError("split regular overlap")
        merged = [w for w in out if w[0] != "regular"] + [["regular", first[1], second[2]]]
        merged.sort(key=lambda w: (w[1], w[2]))
        previous = None
        for _, start, end in merged:
            if start >= end or (previous is not None and start < previous):
                raise ValueError("split regular envelope")
            previous = end
        out = merged
        split_break = f"{clock(first[2])}/{clock(second[1])}"
    codes = [w[0] for w in out]
    if len(set(codes)) != len(codes):
        raise ValueError("duplicate window code")
    return [tuple(w) for w in out], split_break


def as_windows(windows):
    return [{"window_code": code, "start": clock(start), "end": clock(end)} for code, start, end in windows]


def canonical(row):
    return json.dumps(row, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def unverified(market, venue, date, reason, **extra):
    return dict({"market": market, "venue": venue, "date": date, "state": "unverified",
                 "reason": reason, "special": None, "windows": [], "boundary_overrides": None}, **extra)


def unpublished_hold(scope):
    # §7-2 exception only for "annual evidence not yet published" holds.
    return bool(scope) and scope.get("validity") == "held" and scope.get("unpublished") is True \
        and isinstance(scope.get("unpublished_evidence"), list) and bool(scope["unpublished_evidence"])


def convert_bundle(manifest, files, state, now, contracts):
    """Project all covered years under the current bundle evidence."""
    scopes = effective_scopes(state)
    source_grades = {scope_key(s["venue"], s["year"]): s["basis"]
                     for s in manifest["scopes"] if s.get("basis")}
    current = state.get("current") or {}
    rows = {}
    duplicates = set()
    file_of = {}
    for name, raw in files.items():
        for row in json.loads(raw):
            key = (row.get("venue"), row.get("date"))
            if key in rows:
                duplicates.add(key)
            rows[key] = row
            file_of[key] = name

    def proof(used):
        out = {"kind": "market-calendar-import-v1", "generation_id": current.get("generation_id"),
                "file_sha256": sorted({current["files"][file_of[k]] for k in used}),
                "source_row_sha256": [sha(canonical(rows[k])) for k in used],
                "converter_version": CONVERTER_VERSION, "downloaded_at": current.get("downloaded_at")}
        grades = {venue: source_grades[key] for venue, date in used
                  if (key := scope_key(venue, int(date[:4]))) in source_grades}
        if grades:
            out["source_grades"] = grades
        return out

    def gate(venue, year, date):
        key = scope_key(venue, year)
        scope = scopes.get(key)
        if not scope_ok(scope):
            return f"scope_{(scope or {}).get('validity') or 'absent'}:{key}", None
        checked = min(parse_at(scope["last_checked_at"]), parse_at(current["downloaded_at"]))
        if checked > now:
            return f"scope_future:{key}", None
        zone = KR_ZONE if venue in ("krx", "nxt") else US_ZONE
        last_covered = checked.astimezone(ZoneInfo(zone)).date() + dt.timedelta(days=7)
        if date < now.astimezone(ZoneInfo(zone)).strftime("%Y%m%d") and date <= last_covered.strftime("%Y%m%d"):
            return None, "fresh"
        age = now - checked
        freshness = "expired" if age > EXPIRE_AFTER else "warn" if age > WARN_AFTER else "fresh"
        return (f"scope_expired:{key}", None) if freshness == "expired" else (None, freshness)

    entries = []
    dates = sorted({d for (_, d) in rows if d})
    for date in dates:
        year = int(date[:4])
        for venue in ("krx", "nxt"):
            key = (venue, date)
            if key not in rows:
                continue
            if venue == "nxt" and date < "20250304":
                entries.append(unverified("kr", venue, date, "nxt_not_launched"))
                continue
            if key in duplicates:
                entries.append(unverified("kr", venue, date, "duplicate_row"))
                continue
            row = rows[key]
            blocked, freshness = gate(venue, year, date)
            if blocked:
                entries.append(unverified("kr", venue, date, blocked))
                continue
            base = {"market": "kr", "venue": venue, "date": date, "freshness": freshness, "proof": proof([key])}
            breaks = [n.removeprefix(contracts.krx_break_prefix) for n in row.get("notes", [])
                      if n.startswith(contracts.krx_break_prefix)]
            if row["status"] == "closed" and breaks:
                entries.append(unverified("kr", venue, date, "closed_with_regular_break", proof=base["proof"]))
                continue
            if row["status"] == "closed" and not row["sessions"]:
                entries.append(dict(base, state="confirmed_closed", reason="external_closed", special=False,
                                    windows=[], boundary_overrides=None))
                continue
            if row["status"] != "open":
                entries.append(unverified("kr", venue, date, f"external_{row['status']}", proof=base["proof"]))
                continue
            try:
                windows, split_break = normalize_kr(venue, row["sessions"], contracts.ignored_source_sessions.get(venue, ()))
                if not windows:
                    raise ValueError("missing session windows")
                if split_break is not None:
                    # 메모와 2창이 함께 오면 어느 쪽이 정본인지 알 수 없으므로 그 날만 미확인.
                    if breaks:
                        raise ValueError("regular_break with split sessions")
                    base["regular_break"] = split_break
                elif venue == "krx" and breaks:
                    value, = breaks
                    start, end = value.split("/")
                    a, z = secs(start), secs(end)
                    if not any(code == "regular" and left < a < z < right for code, left, right in windows):
                        raise ValueError("invalid regular_break")
                    base["regular_break"] = value
            except (ValueError, KeyError) as error:
                entries.append(unverified("kr", venue, date, f"invalid_sessions:{error}", proof=base["proof"]))
                continue
            special = "regular_break" in base or windows != contracts.kr_required(venue, date)
            entries.append(dict(base, state="confirmed_open", reason="external_open", special=special,
                                windows=as_windows(windows),
                                # Ordinary days keep nil so the contract fills optional sessions;
                                # special days open only the externally published sessions.
                                boundary_overrides={"timezone": KR_ZONE, "windows": as_windows(windows)} if special else None))
        entries.extend(convert_us(date, year, rows, duplicates, scopes, gate, proof, contracts))
    return entries


def convert_us(date, year, rows, duplicates, scopes, gate, proof, contracts):
    present = [v for v in ("nyse", "nasdaq") if (v, date) in rows]
    if not present:
        return []
    used, held, freshness = [], [], "fresh"
    for venue in ("nyse", "nasdaq"):
        scope = scopes.get(scope_key(venue, year))
        if unpublished_hold(scope):
            held.append(venue)
            continue
        blocked, venue_freshness = gate(venue, year, date)
        if blocked:
            return [unverified("us", "regular", date, blocked)]
        if (venue, date) not in rows:
            return [unverified("us", "regular", date, f"row_missing:{venue}")]
        if (venue, date) in duplicates:
            return [unverified("us", "regular", date, "duplicate_row")]
        used.append(venue)
        freshness = "warn" if venue_freshness == "warn" else freshness
    if not used:
        return [unverified("us", "regular", date, "no_published_venue")]
    keys = [(v, date) for v in used]
    extra = {"freshness": freshness, "proof": proof(keys), "us_source": used, "us_unpublished": held}
    base = dict({"market": "us", "venue": "regular", "date": date}, **extra)
    candidates = []
    for key in keys:
        row = rows[key]
        try:
            if row["status"] == "closed" and any(
                n.startswith(contracts.krx_break_prefix) for n in row.get("notes", [])
            ):
                raise ValueError("closed with regular_break")
            if any(s.get("tz") != US_ZONE for s in row["sessions"]) or (row["status"] == "closed" and row["sessions"]):
                raise ValueError("unsupported US session")
            ignored = contracts.ignored_source_sessions.get(key[0], ())
            sessions = sorted((s["code"], secs(s["start"]), secs(s["end"])) for s in row["sessions"]
                              if s["code"] not in ignored)
            if any(code != "regular" for code, _, _ in sessions):
                raise ValueError("unsupported US session")
        except (ValueError, KeyError) as error:
            return [unverified("us", "regular", date, f"invalid_sessions:{error}", **extra)]
        candidates.append((row["status"], sessions))
    if any(candidate != candidates[0] for candidate in candidates):
        return [unverified("us", "regular", date, "us_venue_mismatch", **extra)]
    status, sessions = candidates[0]
    if status == "closed" and not sessions:
        return [dict(base, state="confirmed_closed", reason="external_closed", special=False,
                     windows=[], boundary_overrides=None)]
    if status != "open" or len(sessions) != 1 or sessions[0][1] >= sessions[0][2]:
        return [unverified("us", "regular", date, f"external_{status}", **extra)]
    regular = sessions[0]
    if (regular[1], regular[2]) == contracts.us["regular"]:
        return [dict(base, state="confirmed_open", reason="external_open", special=False,
                     windows=as_windows([regular]), boundary_overrides=None)]
    windows = [regular]
    unverified_windows = ["daytime_previous", "daytime_current"]
    early = regular[2] == contracts.early_close_after[0]
    if early and regular[1] == contracts.us["regular"][0]:
        windows.insert(0, ("premarket",) + contracts.us["premarket"])
    else:
        unverified_windows.append("premarket")
    if early:
        windows.append(("after",) + contracts.early_close_after)
    else:
        unverified_windows.insert(1, "after")
    return [dict(base, state="confirmed_open", reason="external_open", special=True, windows=as_windows(windows),
                 boundary_overrides={"timezone": US_ZONE, "windows": as_windows(windows)},
                 unverified_windows=unverified_windows)]


# ---------------------------------------------------------------- shadow compare

def prod_query(base, market, venue, date, get=http_get):
    params = {"market": market, "date": date}
    if market == "kr":
        params["venue"] = venue
    url = base.rstrip("/") + "/api/market-calendar?" + urllib.parse.urlencode(params)
    try:
        return json.loads(get(url, timeout=10))
    except Exception as error:  # read failure is recorded, never treated as a state
        return {"error": f"{type(error).__name__}: {error}"}


def prod_view(response, market, venue, date, contracts):
    """Production judgment from GET /api/market-calendar: date and session kept apart."""
    if "error" in response or "state" not in response:
        return {"effective": "read_failure", "basis": None, "session": None, "reason": response.get("error")}
    state = response["state"]
    proof = response.get("proof") or {}
    official = proof.get("official")
    health = response.get("official_schedule") or {}
    if official:
        admitted = health.get("date_admissible") is True
    else:
        admitted = state in ("confirmed_open", "confirmed_closed") and bool(proof.get("proof_id"))
    open_class = "open" if state.endswith("_open") else "closed" if state.endswith("_closed") else "unverified"
    view = {"effective": open_class if admitted else "unverified", "state": state,
            "basis": response.get("basis"), "reason": response.get("reason"), "session": None}
    observation = response.get("holiday_observation") or {}
    if observation.get("kind") == "early_close":
        view["observation"] = f"early_close:{observation.get('regular_close_local')}"
    if view["effective"] != "open":
        return view
    if not official:
        # Writers outside tests never attach boundary_overrides to non-official
        # rows, so minute consumers reject them (boundary_history_unverified).
        # A date-open row is not a verified session.
        view["session"] = "unverified:no_boundary_evidence"
        return view
    entry = official.get("entry") or {}
    windows = entry.get("windows") or []
    # official_calendar::close(): KRX regular/krx_aftermarket ends, NXT every end.
    ends = [secs(w["end"]) for w in windows
            if venue != "krx" or w["window_code"] in ("regular", "krx_aftermarket")]
    view["close"] = max(ends) if ends else None
    after = [secs(w["end"]) for w in windows if venue == "krx" and w["window_code"] == "krx_aftermarket"]
    view["after_close"] = after[0] if after else None
    if not windows or health.get("schedule_admissible") is not True:
        view["session"] = "unverified:" + str(entry.get("reason") or health.get("reason"))
    elif venue == "krx":
        regular = next((w for w in windows if w["window_code"] == "regular"), None)
        # This repository's reader admits KRX regular 09:00~15:30 as the ordinary contract day only.
        view["session"] = "ordinary" if regular and (regular["start"], regular["end"]) == ("09:00:00", "15:30:00") \
            else "special:" + json.dumps(windows, sort_keys=True)
    else:
        normalized = sorted(((w["window_code"], secs(w["start"]), secs(w["end"])) for w in windows),
                            key=lambda w: (w[1], w[2]))
        view["session"] = "ordinary" if normalized == contracts.kr_required(venue, date) \
            else "special:" + json.dumps(as_windows(normalized))
    return view


def ext_session(entry):
    if entry["state"] != "confirmed_open":
        return None
    return "special:" + json.dumps(entry["windows"]) if entry["special"] else "ordinary"


def known(session):
    return session is not None and not session.startswith("unverified")


def effective_of(entry):
    return {"confirmed_open": "open", "confirmed_closed": "closed"}.get(entry["state"], "unverified")


IMPACT = {
    "kr": {"date": ["boundary_wait(수집 스케줄러 market_date_entry)", "봉 기대치(D·분봉 슬롯)",
                    "U10 target_period_closed(해당 W/M/Y)"],
           "schedule": ["봉 기대치(분봉 슬롯·세션 경계)", "boundary_wait(세션 경계)", "W/M/Y 마지막 거래일 종료 경계"]},
    "us": {"date": ["boundary_wait(index_us 확정일·market_date_entry)", "봉 기대치(D·US 분봉 주말/결손 판정)"],
           "schedule": ["봉 기대치(분봉 슬롯·경계, boundary_history_unverified)", "조기폐장 경계"]},
}


def compare(entries, prod, contracts, today):
    """Date × venue. Date judgment first; for open dates the session judgment
    separately — missing session evidence on either side is never "equal".
    P1 changes no stored OHLCV; differences are judgment candidates."""
    diffs = []
    for entry in sorted(entries, key=lambda e: (e["market"], e["venue"], e["date"])):
        market, venue, date = entry["market"], entry["venue"], entry["date"]
        view = prod_view(prod.get(f"{market}/{venue}/{date}", {"error": "not_queried"}), market, venue, date, contracts)
        ext_effective, session = effective_of(entry), ext_session(entry)
        if view["effective"] == "read_failure":
            category = "read_failure"
        elif ext_effective != view["effective"]:
            category = "open_closed" if {ext_effective, view["effective"]} == {"open", "closed"} else "verification"
        elif ext_effective == "open" and not (known(session) and known(view["session"]) and session == view["session"]):
            category = "schedule"
        elif ext_effective != "unverified" and view["basis"] != "confirmed":
            category = "basis_only"
        else:
            continue
        judgment = [] if category == "basis_only" else \
            IMPACT[market]["schedule" if category == "schedule" else "date"]
        diffs.append({
            "market": market, "venue": venue, "date": date, "category": category,
            "prod": view, "ext": {"state": entry["state"], "reason": entry["reason"], "session": session,
                                  "us_source": entry.get("us_source")},
            "basis_differs": view.get("basis") not in (None, "confirmed") and ext_effective != "unverified",
            "past_date": date < today,
            "stored_ohlcv_change": False,
            "judgment_change": judgment,
            "cause": cause(market, venue, category, view, entry),
        })
    return diffs


def cause(market, venue, category, view, entry):
    def head(text):
        return (text or "-").split(":")[0] if not (text or "").startswith("unverified") else text
    return f"{market}/{venue}|{category}|prod={view['effective']}:{view.get('state')}:{view.get('reason')}" \
           f":{head(view.get('session'))}|ext={entry['state']}:{entry['reason']}:{head(ext_session(entry))}"


def period_keys(date):
    day = dt.date(int(date[:4]), int(date[4:6]), int(date[6:]))
    iso_year, week, _ = day.isocalendar()
    return {"W": f"{iso_year}-W{week:02d}", "M": date[:6], "Y": date[:4]}


def ext_close(entry, contracts):
    """Session end of a converted KR row as the non-official path would read it
    (candle_expectations effective_windows → periods.rs close)."""
    if entry["state"] != "confirmed_open":
        return None
    overrides = entry["boundary_overrides"]
    if overrides is None:
        if entry["venue"] == "krx" and entry["date"] >= contracts.effective_from:
            return contracts.krx_after_close
        return contracts.kr_close[entry["venue"]]
    return max(secs(w["end"]) for w in overrides["windows"])  # SinglePrint point is its end too


def settle_base(view, contracts):
    """Close to which the regular-close lag applies (periods.rs settlement): an official
    KRX day with an after-market window settles `SETTLE - krx_after_close` after it."""
    close, after = view.get("close"), view.get("after_close")
    if close is None or after is None:
        return close
    return after - (contracts.krx_after_close - contracts.kr_close["krx"])


def period_outcome(days, as_of, close_of, lag):
    """W/M/Y outcome in periods.rs order at instant `as_of`:
    1) a date on/before today that is unverified → unavailable (anywhere in the period);
    2) later non-closed dates → future_unsettled;
    3) no open date up to today → known_closed (all closed) or period_not_started;
    4) the last open date up to today needs a verified session end, else unavailable;
    5) forming while dates remain or before session end + settlement lag, else closed."""
    today = as_of.astimezone(KST).strftime("%Y%m%d")
    if any(effective not in ("open", "closed") and date <= today for date, effective in days):
        return "unavailable:calendar_incomplete"
    future_unsettled = any(date > today and effective != "closed" for date, effective in days)
    opens = [date for date, effective in days if date <= today and effective == "open"]
    if not opens:
        return "unavailable:period_not_started" if future_unsettled else "known_closed"
    last = opens[-1]
    close = close_of(last)
    if close is None:
        return "unavailable:settlement_unverified"
    day = dt.datetime.strptime(last, "%Y%m%d").replace(tzinfo=KST)
    settlement_at = day + dt.timedelta(seconds=close + lag)
    if future_unsettled or as_of < settlement_at:
        return f"forming:{last}"
    return f"closed:{last}"


def compare_periods(entries, prod, contracts, now):
    rows = []
    for venue in ("krx", "nxt"):
        ext, live, ext_closes, live_closes, periods = {}, {}, {}, {}, {}
        for e in entries:
            if e["market"] != "kr" or e["venue"] != venue:
                continue
            view = prod_view(prod.get(f"kr/{venue}/{e['date']}", {"error": "x"}), "kr", venue, e["date"], contracts)
            ext[e["date"]], live[e["date"]] = effective_of(e), view["effective"]
            ext_closes[e["date"]], live_closes[e["date"]] = ext_close(e, contracts), settle_base(view, contracts)
            for frame, label in period_keys(e["date"]).items():
                periods.setdefault((frame, label), []).append(e["date"])
        for (frame, label), dates in sorted(periods.items()):
            dates.sort()
            # "At end": just before midnight after the period's last date in the data.
            end = dt.datetime.strptime(dates[-1], "%Y%m%d").replace(tzinfo=KST) + dt.timedelta(hours=23, minutes=59)
            lag = max(SETTLE[venue] - contracts.kr_close[venue], 0)
            outcome = {}
            for side, judged, closes in (("prod", live, live_closes), ("ext", ext, ext_closes)):
                days = [(d, judged[d]) for d in dates]
                outcome[f"{side}_now"] = period_outcome(days, now, closes.get, lag)
                outcome[f"{side}_at_end"] = period_outcome(days, end, closes.get, lag)
            if outcome["prod_now"] != outcome["ext_now"] or outcome["prod_at_end"] != outcome["ext_at_end"]:
                rows.append(dict({"venue": venue, "timeframe": frame, "period": label,
                                  "judgment_change": ["U10 target_period_closed", "W/M/Y 확정 시점"],
                                  "stored_ohlcv_change": False}, **outcome))
    return rows


def group(diffs):
    groups = {}
    for d in diffs:
        g = groups.setdefault(d["cause"], {"cause": d["cause"], "category": d["category"], "count": 0,
                                           "years": {}, "dates": [], "past": 0, "judgment_change": d["judgment_change"]})
        g["count"] += 1
        g["years"][d["date"][:4]] = g["years"].get(d["date"][:4], 0) + 1
        g["past"] += d["past_date"]
        g["dates"].append(d["date"])
    for g in groups.values():
        g["representative"] = g["dates"][:3] + (["…", g["dates"][-1]] if len(g["dates"]) > 3 else [])
        del g["dates"]
    return sorted(groups.values(), key=lambda g: (-g["count"], g["cause"]))


def shadow_compare(store, core, out, snapshot=None, now=None, get=http_get, contracts=None):
    now = now or utc_now()
    contracts = contracts or Contracts()
    state = load_state(store)
    manifest, files = load_bundle(store, state)
    entries = convert_bundle(manifest, files, state, now, contracts)
    prod = None
    if snapshot and Path(snapshot).exists():
        prod = json.loads(Path(snapshot).read_text())
    if prod is None:
        prod = {}
        for e in entries:
            key = f"{e['market']}/{e['venue']}/{e['date']}"
            prod[key] = prod_query(core, e["market"], e["venue"], e["date"], get=get)
        if snapshot:
            write_atomic(Path(snapshot), json.dumps(prod, sort_keys=True).encode())
    today = now.astimezone(dt.timezone(dt.timedelta(hours=9))).strftime("%Y%m%d")
    diffs = compare(entries, prod, contracts, today)
    periods = compare_periods(entries, prod, contracts, now)
    counts = {}
    for d in diffs:
        bucket = counts.setdefault(d["date"][:4], {}).setdefault(f"{d['market']}/{d['venue']}", {})
        bucket[d["category"]] = bucket.get(d["category"], 0) + 1
    report = {
        "generated_at": iso(now), "converter_version": CONVERTER_VERSION, "core": core,
        "bundle": state["current"], "latest_manifest": state.get("latest_manifest"),
        "scope_freshness": {k: scope_freshness(state, k, now)[0] for k in sorted(state.get("scope_success", {}))},
        "entries": len(entries), "prod_reads": len(prod),
        "prod_read_failures": sum(1 for v in prod.values() if "error" in v),
        "counts": counts, "groups": group(diffs), "period_diffs": periods, "diffs": diffs,
        "notes": ["P1 그림자: 저장 OHLCV 변경 없음(stored_ohlcv_change=false). 차이는 판정 변경 후보이며 P2·P3 전에는 운영에 반영되지 않는다.",
                  "basis_only: 개폐·받아들임 판정은 같고 운영 근거 등급이 rule_projected 인 경우(판정 변경 없음).",
                  "schedule: 둘 다 개장인데 세션이 다르거나 어느 한쪽 세션 근거가 없는 경우(정보 부족은 같음으로 보지 않음).",
                  "period_diffs: *_now 는 평가 시점(KST 오늘), *_at_end 는 기간 마지막 날 기준. 기간 안 어디든 지난 미확인은 unavailable."],
    }
    write_atomic(Path(out), json.dumps(report, ensure_ascii=False, indent=1).encode())
    return report


def summary(report):
    lines = [f"외부 generation {report['bundle']['generation_id']} · 변환 {report['entries']}행 · 운영 GET {report['prod_reads']}건(실패 {report['prod_read_failures']})"]
    for year, axes in sorted(report["counts"].items()):
        lines.append(f"{year}: " + "; ".join(f"{axis} " + ", ".join(f"{k}={v}" for k, v in sorted(c.items()))
                                            for axis, c in sorted(axes.items())))
    lines.append("원인 묶음:")
    for g in report["groups"]:
        lines.append(f"- [{g['count']}] {g['cause']} (연도 {g['years']}, 과거 {g['past']}) 예: {', '.join(g['representative'])}")
    lines.append(f"기간 종료(W/M/Y) 차이: {len(report['period_diffs'])}건")
    for p in report["period_diffs"]:
        lines.append(f"- {p['venue']} {p['timeframe']} {p['period']}: 현재 운영 {p['prod_now']} / 외부 {p['ext_now']}"
                     f"; 기간 끝 기준 운영 {p['prod_at_end']} / 외부 {p['ext_at_end']}")
    return "\n".join(lines)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    f = sub.add_parser("fetch")
    f.add_argument("--store", required=True)
    c = sub.add_parser("convert")
    c.add_argument("--store", required=True)
    c.add_argument("--out", required=True)
    s = sub.add_parser("shadow-compare")
    s.add_argument("--store", required=True)
    s.add_argument("--core", default="http://127.0.0.1:3098")
    s.add_argument("--out", required=True)
    s.add_argument("--snapshot", help="reuse/save the production GET snapshot")
    args = parser.parse_args(argv)
    if args.command == "fetch":
        state = fetch(args.store)
        print(json.dumps(state["last_attempt"], ensure_ascii=False))
        return 0 if state["last_attempt"]["ok"] else 1
    if args.command == "convert":
        state = load_state(args.store)
        manifest, files = load_bundle(args.store, state)
        entries = convert_bundle(manifest, files, state, utc_now(), Contracts())
        write_atomic(Path(args.out), json.dumps(entries, ensure_ascii=False, indent=1).encode())
        print(f"{len(entries)} entries")
        return 0
    report = shadow_compare(args.store, args.core, args.out, args.snapshot)
    print(summary(report))
    return 0


if __name__ == "__main__":
    sys.exit(main())
