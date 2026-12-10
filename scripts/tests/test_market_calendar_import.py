"""CALIMP-P1 shadow importer: bundle, freshness clock, conversion, comparison. Offline."""
import datetime as dt
import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import market_calendar_import as m

NOW = dt.datetime(2026, 10, 19, 0, 0, tzinfo=dt.timezone.utc)
KST, ET = "Asia/Seoul", "America/New_York"
KRX_ORDINARY = [{"code": "closing_auction", "start": "15:20:00", "end": "15:30:00", "tz": KST},
                {"code": "opening_auction", "start": "08:30:00", "end": "09:00:00", "tz": KST},
                {"code": "regular", "start": "09:00:00", "end": "15:30:00", "tz": KST}]
NXT_ORDINARY = [{"code": "after", "start": "15:40:00", "end": "20:00:00", "tz": KST},
                {"code": "main", "start": "09:00:30", "end": "15:20:00", "tz": KST},
                {"code": "pre", "start": "08:00:00", "end": "08:50:00", "tz": KST}]


def row(date, venue, status="open", sessions=None, special=None):
    if sessions is None:
        sessions = {"krx": KRX_ORDINARY, "nxt": NXT_ORDINARY}.get(
            venue, [{"code": "regular", "start": "09:30:00", "end": "16:00:00", "tz": ET}])
    return {"date": date, "venue": venue, "status": status, "special": special, "reason": None, "notes": [],
            "sources": [], "sessions": sessions if status == "open" else []}


def scope(venue, year, checked="2026-10-18T11:00:00+00:00", validity="valid", included=True, reason=None, **extra):
    return {"venue": venue, "year": year, "included": included, "validity": validity, "reason": reason,
            "last_checked_at": checked, "evidence_generation": "e" * 64 if included else None, **extra}


def publication(rows_by_year, scopes, generation="G1", corrupt=None, schema_version=1):
    files = {f"calendar-{y}.json": json.dumps(rows).encode() for y, rows in rows_by_year.items()}
    manifest = {"schema_version": schema_version, "generation_id": generation, "created_at": NOW.isoformat(),
                "files": [{"path": n, "year": int(n[9:13]), "sha256": hashlib.sha256(raw).hexdigest()}
                          for n, raw in files.items()], "scopes": scopes}
    served = {m.BASE_URL + "manifest.json": json.dumps(manifest).encode()}
    served.update({m.BASE_URL + n: (b"tampered" if n == corrupt else raw) for n, raw in files.items()})
    return lambda url: served[url]


class ImportTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.store = Path(self.dir.name)
        self.contracts = m.Contracts()

    def tearDown(self):
        self.dir.cleanup()

    def convert(self, state=None, now=NOW):
        state = state or m.load_state(self.store)
        manifest, files = m.load_bundle(self.store, state)
        return {(e["market"], e["venue"], e["date"]): e
                for e in m.convert_bundle(manifest, files, state, now, self.contracts)}

    def test_failed_bundle_keeps_previous_bundle_but_reflects_new_hold(self):
        good = m.fetch(self.store, publication({2026: [row("20261020", "krx")]}, [scope("krx", 2026)]), now=NOW)
        self.assertTrue(good["last_attempt"]["ok"])
        held = [scope("krx", 2026, checked="2026-10-19T00:00:00+00:00", validity="held")]
        bad = m.fetch(self.store, publication({2026: [row("20261020", "krx", "closed")]}, held, "G2",
                                              corrupt="calendar-2026.json"), now=NOW)
        self.assertFalse(bad["last_attempt"]["ok"])
        self.assertIn("sha256 mismatch", bad["last_attempt"]["error"])
        self.assertEqual(bad["current"], good["current"])  # previous bundle retained
        self.assertEqual(bad["scope_success"], good["scope_success"])
        entry = self.convert(bad)[("kr", "krx", "20261020")]
        self.assertEqual((entry["state"], entry["reason"]), ("unverified", "scope_held:krx-2026"))
        # A newer valid manifest whose year file fails does not release the hold.
        closed = {2026: [row("20261020", "krx", "closed")]}
        retry = m.fetch(self.store, publication(closed, [scope("krx", 2026)], "G3", corrupt="calendar-2026.json"), now=NOW)
        self.assertFalse(retry["last_attempt"]["ok"])
        self.assertEqual(self.convert(retry)[("kr", "krx", "20261020")]["reason"], "scope_held:krx-2026")
        # Only a verified bundle releases it, and then its own rows apply.
        fixed = m.fetch(self.store, publication(closed, [scope("krx", 2026)], "G3"), now=NOW)
        self.assertEqual(self.convert(fixed)[("kr", "krx", "20261020")]["state"], "confirmed_closed")

    def test_success_clock_only_from_valid_scope_and_expires_after_seven_days(self):
        rows = {2026: [row("20261230", "krx")], 2027: [row("20270105", "krx")]}
        first = m.fetch(self.store, publication(rows, [scope("krx", 2026), scope("krx", 2027)]), now=NOW)
        clock = first["scope_success"]["krx-2026"]["last_valid_checked_at"]
        later = NOW + dt.timedelta(days=3)
        # Re-download, another year's newer check and a newer held attempt never extend 2026.
        again = m.fetch(self.store, publication(rows, [scope("krx", 2026), scope("krx", 2027)]), now=later)
        other = m.fetch(self.store, publication(rows, [scope("krx", 2026), scope("krx", 2027, checked=later.isoformat())], "G2"), now=later)
        self.assertEqual(again["current"], first["current"])  # C3: stable proof on re-download
        self.assertEqual(again["scope_success"]["krx-2026"]["last_valid_checked_at"], clock)
        self.assertEqual(other["scope_success"]["krx-2026"]["last_valid_checked_at"], clock)
        self.assertEqual(other["scope_success"]["krx-2027"]["last_valid_checked_at"], m.iso(later))
        self.assertEqual(other["last_success_download_at"], m.iso(later))
        self.assertEqual(m.scope_freshness(other, "krx-2026", NOW + dt.timedelta(days=3))[0], "warn")
        expired = self.convert(other, now=NOW + dt.timedelta(days=8))
        self.assertEqual(expired[("kr", "krx", "20261230")]["reason"], "scope_expired:krx-2026")
        self.assertEqual(expired[("kr", "krx", "20270105")]["state"], "confirmed_open")

    def test_f1_past_future_held_and_market_midnight(self):
        checked = "2026-12-31T06:00:00Z"
        now = m.parse_at("2027-01-08T00:00:00Z")
        rows = {2026: [row("20261230", "krx")], 2027: [row("20270110", "krx"),
                row("20270107", "krx"), row("20270107", "nyse"), row("20270107", "nasdaq")]}
        scopes = [scope("krx", 2026, checked=checked)] + [scope(v, 2027, checked=checked) for v in ("krx", "nyse", "nasdaq")]
        state = m.fetch(self.store, publication(rows, scopes), now=m.parse_at(checked))
        entries = self.convert(state, now)
        self.assertEqual(entries[("kr", "krx", "20261230")]["state"], "confirmed_open")
        self.assertEqual(entries[("kr", "krx", "20261230")]["freshness"], "fresh")
        self.assertEqual(entries[("kr", "krx", "20270110")]["state"], "unverified")
        before = self.convert(state, m.parse_at("2027-01-08T04:59:59Z"))
        after = self.convert(state, m.parse_at("2027-01-08T05:00:00Z"))
        self.assertEqual(before[("kr", "krx", "20270107")]["state"], "confirmed_open")
        self.assertEqual(before[("us", "regular", "20270107")]["state"], "unverified")
        self.assertEqual(after[("us", "regular", "20270107")]["state"], "confirmed_open")
        state["pending_downgrades"] = {"krx-2026": scope("krx", 2026, validity="held")}
        self.assertEqual(self.convert(state, now)[("kr", "krx", "20261230")]["state"], "unverified")

    def test_f2_stopped_scope_horizon(self):
        checked = "2026-10-18T11:00:00Z"
        m.fetch(self.store, publication({2026: [row("20261025", "krx"), row("20261026", "krx")]},
                [scope("krx", 2026, checked=checked)]), now=m.parse_at(checked))
        entries = self.convert(now=m.parse_at("2027-01-19T00:00:00Z"))
        self.assertEqual(entries[("kr", "krx", "20261025")]["state"], "confirmed_open")
        self.assertEqual(entries[("kr", "krx", "20261026")]["state"], "unverified")

    def test_kr_ordinary_day_normalizes_to_contract_and_keeps_nil_overrides(self):
        m.fetch(self.store, publication({2025: [row("20251230", "krx")], 2026: [row("20261020", "krx"), row("20261020", "nxt"),
                row("20260905", "krx", "closed"), row("20260910", "krx")]},
                [scope("krx", 2025), scope("krx", 2026), scope("nxt", 2026)]), now=NOW)
        entries = self.convert()
        self.assertEqual(entries[("kr", "krx", "20251230")]["state"], "confirmed_open")
        for key in [("kr", "krx", "20261020"), ("kr", "nxt", "20261020"), ("kr", "krx", "20260910")]:
            self.assertEqual((entries[key]["state"], entries[key]["special"], entries[key]["boundary_overrides"]),
                             ("confirmed_open", False, None), key)
        self.assertEqual(m.ext_close(entries[("kr", "krx", "20261020")], self.contracts), 20 * 3600)
        self.assertEqual(m.ext_close(entries[("kr", "krx", "20260910")], self.contracts), 15 * 3600 + 30 * 60)
        self.assertEqual([w["window_code"] for w in entries[("kr", "nxt", "20261020")]["windows"]],
                         ["pre", "main", "after_execution"])
        self.assertEqual(entries[("kr", "krx", "20261020")]["windows"][1], {"window_code": "regular", "start": "09:00:00", "end": "15:20:00"})
        self.assertEqual(entries[("kr", "krx", "20260905")]["state"], "confirmed_closed")
        self.assertEqual(entries[("kr", "krx", "20261020")]["proof"]["kind"], "market-calendar-import-v1")

    def test_manifest_accepts_v2_and_rejects_other_versions(self):
        base = {"generation_id": "G2", "files": [], "scopes": []}
        for version in (1, 2):
            self.assertEqual(m.parse_manifest(json.dumps(dict(base, schema_version=version)).encode())["schema_version"], version)
        # 3 is not an envelope this consumer knows; True is an int subclass trap.
        for version in (3, 0, True, 1.0, "2"):
            with self.subTest(version=version), self.assertRaises(m.BundleError):
                m.parse_manifest(json.dumps(dict(base, schema_version=version)).encode())

    def test_clock_parser_matches_consumer_boundaries(self):
        self.assertEqual(m.secs("23:59:59"), 86_399)
        self.assertEqual(m.secs("24:00:00"), 86_400)
        for clock in ("12:60:00", "12:00:60", "24:00:01", "12:0:00"):
            with self.subTest(clock=clock), self.assertRaises(ValueError):
                m.secs(clock)

    def test_kr_split_regular_sessions_collapse_to_break(self):
        split = [{"code": "regular", "start": "10:00:00", "end": "12:00:00", "tz": KST},
                 {"code": "regular", "start": "13:30:00", "end": "15:30:00", "tz": KST}]
        windows, regular_break = m.normalize_kr("krx", split)
        self.assertEqual(windows, [("regular", 10 * 3600, 15 * 3600 + 30 * 60)])
        self.assertEqual(regular_break, "12:00:00/13:30:00")
        close = split + [{"code": "closing_auction", "start": "15:20:00", "end": "15:30:00", "tz": KST}]
        windows, regular_break = m.normalize_kr("krx", close)
        self.assertEqual(windows, [("regular", 10 * 3600, 15 * 3600 + 20 * 60),
                                   ("closing_auction", 15 * 3600 + 20 * 60, 15 * 3600 + 30 * 60)])
        self.assertEqual(regular_break, "12:00:00/13:30:00")
        for bad in (
            split + [{"code": "regular", "start": "16:00:00", "end": "17:00:00", "tz": KST}],
            [{"code": "regular", "start": "10:00:00", "end": "13:30:00", "tz": KST},
             {"code": "regular", "start": "13:30:00", "end": "15:30:00", "tz": KST}],
            [{"code": "main", "start": "09:00:00", "end": "12:00:00", "tz": KST},
             {"code": "main", "start": "13:00:00", "end": "15:20:00", "tz": KST}],
        ):
            with self.assertRaises(ValueError):
                m.normalize_kr("krx" if bad[0]["code"] == "regular" else "nxt", bad)

    def test_historical_projection_contract(self):
        fixture = json.loads((m.CONTRACT_DIR / "fixtures/market-calendar/projection-history-test.json").read_text())
        now = m.parse_at(fixture["now"])
        state = m.fetch(self.store, lambda url: fixture["files"][url.removeprefix(m.BASE_URL)].encode(), now=now)
        self.assertTrue(state["last_attempt"]["ok"], state["last_attempt"])
        rows = self.convert(state, now=now)
        for expected in fixture["cases"]:
            key = tuple(expected[name] for name in ("market", "venue", "date"))
            with self.subTest(key=key):
                row = rows[key]
                self.assertEqual(row["state"], expected["state"])
                if row["state"] != "unverified":
                    self.assertEqual((row["boundary_overrides"] or {}).get("windows", []), expected["windows"])
                    self.assertEqual(row["proof"]["source_grades"], expected["source_grades"])
                    self.assertEqual(row.get("regular_break", ""), expected["regular_break"])
                if "unverified_windows" in expected:
                    self.assertEqual(row["unverified_windows"], expected["unverified_windows"])
                if key == ("us", "regular", "20261123"):
                    self.assertIn("invalid clock", row["reason"])
                    self.assertEqual(row["windows"], [])
                    self.assertIsNone(row["boundary_overrides"])

    def test_kr_special_day_opens_only_external_sessions_and_unknown_stays_unverified(self):
        year_open_krx = [{"code": "closing_auction", "start": "15:20:00", "end": "15:30:00", "tz": KST},
                         {"code": "opening_auction", "start": "09:30:00", "end": "10:00:00", "tz": KST},
                         {"code": "regular", "start": "10:00:00", "end": "15:30:00", "tz": KST}]
        year_open_nxt = [{"code": "after", "start": "15:40:00", "end": "20:00:00", "tz": KST},
                         {"code": "main", "start": "10:00:30", "end": "15:20:00", "tz": KST}]
        m.fetch(self.store, publication({2026: [row("20260102", "krx", sessions=year_open_krx, special="year_open"),
                                                row("20260102", "nxt", sessions=year_open_nxt, special="year_open"),
                                                row("20261119", "krx", "unknown")]},
                                        [scope("krx", 2026), scope("nxt", 2026)]), now=NOW)
        entries = self.convert()
        krx = entries[("kr", "krx", "20260102")]
        self.assertTrue(krx["special"])
        self.assertEqual(krx["boundary_overrides"]["windows"],
                         [{"window_code": "opening_auction", "start": "09:30:00", "end": "10:00:00"},
                          {"window_code": "regular", "start": "10:00:00", "end": "15:20:00"},
                          {"window_code": "closing_auction", "start": "15:20:00", "end": "15:30:00"}])
        nxt = entries[("kr", "nxt", "20260102")]
        self.assertEqual([w["window_code"] for w in nxt["boundary_overrides"]["windows"]], ["main", "after_execution"])
        self.assertEqual(entries[("kr", "krx", "20261119")]["state"], "unverified")

    def test_us_venues_agree_mismatch_or_use_published_side_when_other_unpublished(self):
        early = [{"code": "regular", "start": "09:30:00", "end": "13:00:00", "tz": ET}]
        rows = {2026: [row("20261020", "nyse"), row("20261020", "nasdaq"), row("20261021", "nyse"),
                       row("20261021", "nasdaq", "closed"), row("20261127", "nyse", sessions=early, special="early_close"),
                       row("20261127", "nasdaq", sessions=early, special="early_close")],
                2027: [row("20270105", "nyse")]}
        m.fetch(self.store, publication(rows, [scope("nyse", 2026), scope("nasdaq", 2026), scope("nyse", 2027),
                                               scope("nasdaq", 2027, validity="held", included=False, reason="nasdaq-2027-annual",
                                                     unpublished=True, unpublished_evidence=[{"source_id": "nasdaq-2027-annual",
                                                         "fetched_at": NOW.isoformat(), "raw_sha256": "a" * 64,
                                                         "rule": "annual_not_published"}])]), now=NOW)
        entries = self.convert()
        self.assertEqual((entries[("us", "regular", "20261020")]["state"], entries[("us", "regular", "20261020")]["boundary_overrides"]),
                         ("confirmed_open", None))
        self.assertEqual(entries[("us", "regular", "20261021")]["reason"], "us_venue_mismatch")
        early_entry = entries[("us", "regular", "20261127")]
        self.assertEqual(early_entry["boundary_overrides"]["windows"],
                         [{"window_code": "premarket", "start": "04:00:00", "end": "09:30:00"},
                          {"window_code": "regular", "start": "09:30:00", "end": "13:00:00"},
                          {"window_code": "after", "start": "13:00:00", "end": "17:00:00"}])
        self.assertEqual(early_entry["unverified_windows"], ["daytime_previous", "daytime_current"])
        published = entries[("us", "regular", "20270105")]
        self.assertEqual((published["state"], published["us_source"], published["us_unpublished"]),
                         ("confirmed_open", ["nyse"], ["nasdaq"]))

    def test_shadow_compare_separates_date_session_and_period_judgments(self):
        m.fetch(self.store, publication({2026: [row("20261229", "krx"), row("20261230", "krx", "unknown"), row("20261231", "krx", "closed"),
                                                row("20261020", "krx"), row("20261021", "krx", "closed"),
                                                row("20261118", "krx"), row("20261119", "krx", "unknown"), row("20261130", "krx"),
                                                row("20260102", "nyse"), row("20260102", "nasdaq")]},
                                        [scope("krx", 2026), scope("nyse", 2026), scope("nasdaq", 2026)]), now=NOW)

        def official(state, windows, schedule_ok=True):
            return {"state": state, "basis": "rule_projected" if state.startswith("rule") else "confirmed",
                    "reason": "annual_rule_projection",
                    "proof": {"proof_id": "p", "official": {"entry": {"windows": windows, "reason": "published_schedule"}}},
                    "official_schedule": {"date_admissible": True, "schedule_admissible": schedule_ok}}
        ordinary = [{"window_code": "regular", "start": "09:00:00", "end": "15:30:00"}]
        prod = {"kr/krx/20261229": official("confirmed_open", ordinary),
                "kr/krx/20261230": official("rule_projected_open", ordinary),
                "kr/krx/20261231": official("rule_projected_closed", []),
                "kr/krx/20261020": official("confirmed_open", [], schedule_ok=False),
                "kr/krx/20261021": official("confirmed_open", ordinary),
                "kr/krx/20261118": official("confirmed_open", ordinary),
                "kr/krx/20261119": official("confirmed_open", ordinary),
                "kr/krx/20261130": official("confirmed_open", ordinary),
                # Date-confirmed but no boundary evidence: not an equal session judgment.
                "us/regular/20260102": {"state": "confirmed_open", "basis": "confirmed", "reason": "calendar_evidence",
                                        "proof": {"proof_id": "p", "kind": "ls_us_spx_dji_intersection"}}}
        snapshot = self.store / "prod.json"
        snapshot.write_text(json.dumps(prod))
        report = m.shadow_compare(self.store, "unused", self.store / "out.json", snapshot, now=NOW, contracts=self.contracts)
        by_date = {d["date"]: d for d in report["diffs"]}
        self.assertEqual({d: by_date[d]["category"] for d in by_date},
                         {"20261020": "schedule", "20261021": "open_closed", "20261119": "verification",
                          "20261230": "verification", "20261231": "basis_only", "20260102": "schedule"})
        self.assertEqual(by_date["20260102"]["prod"]["session"], "unverified:no_boundary_evidence")
        self.assertTrue(all(not d["stored_ohlcv_change"] for d in report["diffs"]))
        self.assertEqual(by_date["20261231"]["judgment_change"], [])
        periods = {(p["timeframe"], p["period"]): p for p in report["period_diffs"]}
        # Mid-period unverified (11/19) makes November unavailable, not "closed on 11/30".
        self.assertEqual((periods[("M", "202611")]["prod_at_end"], periods[("M", "202611")]["ext_at_end"]),
                         ("closed:20261130", "unavailable:calendar_incomplete"))
        self.assertEqual(periods[("M", "202611")]["ext_now"], "unavailable:period_not_started")
        self.assertEqual(periods[("Y", "2026")]["ext_at_end"], "unavailable:calendar_incomplete")
        # October: prod's last open date (10/21) is open in prod but closed externally; 10/20 lacks prod session end.
        self.assertEqual((periods[("M", "202610")]["prod_at_end"], periods[("M", "202610")]["ext_at_end"]),
                         ("closed:20261021", "closed:20261020"))

    def test_period_checks_last_open_session_end_before_forming_and_waits_for_settlement(self):
        year_open = [{"code": "closing_auction", "start": "15:20:00", "end": "15:30:00", "tz": KST},
                     {"code": "opening_auction", "start": "09:30:00", "end": "10:00:00", "tz": KST},
                     {"code": "regular", "start": "10:00:00", "end": "15:30:00", "tz": KST}]
        m.fetch(self.store, publication({2026: [row("20260101", "krx", "closed"),
                                                row("20260102", "krx", sessions=year_open, special="year_open"),
                                                row("20260105", "krx")]}, [scope("krx", 2026, checked="2026-01-01T00:00:00Z")]),
                now=dt.datetime(2026, 1, 2, 0, 0, tzinfo=dt.timezone.utc))

        def official(state, windows):
            return {"state": state, "basis": "confirmed", "reason": "calendar_evidence",
                    "proof": {"proof_id": "p", "official": {"entry": {"windows": windows, "reason": "x"}}},
                    "official_schedule": {"date_admissible": True, "schedule_admissible": bool(windows)}}
        prod = {"kr/krx/20260101": official("confirmed_closed", []),
                "kr/krx/20260102": official("confirmed_open", []),  # year-open clock unverified
                "kr/krx/20260105": official("confirmed_open", [{"window_code": "regular", "start": "09:00:00", "end": "15:30:00"}])}
        snapshot = self.store / "prod.json"
        snapshot.write_text(json.dumps(prod))
        at = dt.datetime(2026, 1, 2, 12, 0, tzinfo=m.KST)  # Archived-input counterexample, evaluated 2026-01-02.
        report = m.shadow_compare(self.store, "unused", self.store / "out.json", snapshot, now=at, contracts=self.contracts)
        month = {(p["timeframe"], p["period"]): p for p in report["period_diffs"]}[("M", "202601")]
        # Future January dates do not hide the missing session end of the last open date so far.
        self.assertEqual((month["prod_now"], month["ext_now"]), ("unavailable:settlement_unverified", "forming:20260102"))
        # A date-only "closed" is not returned before session end + settlement lag (15:30 + 4h40m = 20:10).
        days = [("20260101", "closed"), ("20260102", "open")]
        close_of = {"20260102": 15 * 3600 + 30 * 60}.get
        lag = m.SETTLE["krx"] - self.contracts.kr_close["krx"]
        for hh, mm in ((16, 0), (16, 10), (20, 9)):
            self.assertEqual(m.period_outcome(days, dt.datetime(2026, 1, 2, hh, mm, tzinfo=m.KST), close_of, lag), "forming:20260102")
        self.assertEqual(m.period_outcome(days, dt.datetime(2026, 1, 2, 20, 10, tzinfo=m.KST), close_of, lag), "closed:20260102")
        # Official after-market day (close 20:00): same 20:10 settlement, not 20:00 + 4h40.
        base = m.settle_base({"close": 72000, "after_close": 72000}, self.contracts)
        self.assertEqual(base + lag, 20 * 3600 + 10 * 60)
        self.assertEqual(m.settle_base({"close": 55800, "after_close": None}, self.contracts) + lag, 20 * 3600 + 10 * 60)

    def test_f2_held_revoked_year_is_not_promoted_and_republish_recovers(self):
        year_open_krx = [{"code": "closing_auction", "start": "15:20:00", "end": "15:30:00", "tz": KST},
                         {"code": "opening_auction", "start": "09:30:00", "end": "10:00:00", "tz": KST},
                         {"code": "regular", "start": "10:00:00", "end": "15:30:00", "tz": KST}]
        rows = {2026: [row("20261012", "krx"), row("20261013", "krx", sessions=year_open_krx)]}
        scopes = [scope("krx", 2026, checked="2026-10-18T11:00:00+00:00", basis="library_rules")]
        first = m.fetch(self.store, publication(rows, scopes, "G1", schema_version=2), now=NOW)
        special = self.convert(first)[("kr", "krx", "20261013")]
        self.assertTrue(special["special"])
        self.assertEqual(special["proof"]["source_grades"], {"krx": "library_rules"})

        # The hold is published, then the next bundle omits 2026 entirely.
        held = [scope("krx", 2026, checked="2026-10-18T22:00:00+00:00", validity="held", basis="library_rules"),
                scope("krx", 2027, checked="2026-10-18T22:00:00+00:00", basis="library_rules")]
        omitted = m.fetch(self.store, publication({2027: [row("20270105", "krx")]}, held, "G2", schema_version=2), now=NOW)
        self.assertEqual(omitted["pending_downgrades"]["krx-2026"]["validity"], "held")
        self.assertEqual(m.effective_scopes(omitted)["krx-2026"]["validity"], "held")
        converted = self.convert(omitted)
        self.assertNotIn(("kr", "krx", "20261012"), converted)  # omission does not promote
        self.assertNotIn(("kr", "krx", "20261013"), converted)
        self.assertEqual(converted[("kr", "krx", "20270105")]["state"], "confirmed_open")

        # A verified re-publication releases the hold and restores the rows.
        recovered_scopes = [scope("krx", 2026, checked="2026-10-18T23:00:00+00:00", basis="library_rules"),
                            scope("krx", 2027, checked="2026-10-18T23:00:00+00:00", basis="library_rules")]
        rows3 = {2026: [row("20261012", "krx"), row("20261013", "krx", sessions=year_open_krx)],
                 2027: [row("20270105", "krx")]}
        recovered = m.fetch(self.store, publication(rows3, recovered_scopes, "G3", schema_version=2), now=NOW)
        self.assertNotIn("krx-2026", recovered["pending_downgrades"])
        entries = self.convert(recovered)
        for key in (("kr", "krx", "20261012"), ("kr", "krx", "20261013")):
            self.assertEqual(entries[key]["state"], "confirmed_open", key)
            self.assertEqual(entries[key]["proof"]["generation_id"], "G3", key)
            self.assertEqual(entries[key]["proof"]["source_grades"], {"krx": "library_rules"}, key)
        restored = entries[("kr", "krx", "20261013")]
        self.assertTrue(restored["special"])
        self.assertEqual([w["window_code"] for w in restored["boundary_overrides"]["windows"]],
                         ["opening_auction", "regular", "closing_auction"])
        self.assertEqual(restored["boundary_overrides"]["windows"][1],
                         {"window_code": "regular", "start": "10:00:00", "end": "15:20:00"})

    def test_f2_v2_projection_keeps_special_grades_and_clock_format(self):
        year_open_krx = [{"code": "closing_auction", "start": "15:20:00", "end": "15:30:00", "tz": KST},
                         {"code": "opening_auction", "start": "09:30:00", "end": "10:00:00", "tz": KST},
                         {"code": "regular", "start": "10:00:00", "end": "15:30:00", "tz": KST}]
        rows = {2026: [row("20261012", "krx"), row("20261013", "krx", sessions=year_open_krx)],
                2027: [row("20270105", "krx")]}
        scopes = [scope("krx", 2026, checked="2026-10-18T11:00:00+00:00", basis="library_rules"),
                  scope("krx", 2027, checked="2026-10-18T11:00:00+00:00", basis="library_rules")]
        state = m.fetch(self.store, publication(rows, scopes, "G1", schema_version=2), now=NOW)
        # A later bundle that omits 2026 must not alter the retained v2 conversion.
        m.fetch(self.store, publication({2027: [row("20270105", "krx")]},
                [scope("krx", 2027, checked="2026-10-18T12:00:00+00:00", basis="library_rules")], "G2", schema_version=2), now=NOW)
        retained = self.convert(state)[("kr", "krx", "20261013")]
        self.assertTrue(retained["special"])
        self.assertEqual(retained["proof"]["source_grades"], {"krx": "library_rules"})
        self.assertEqual([w["window_code"] for w in retained["boundary_overrides"]["windows"]],
                         ["opening_auction", "regular", "closing_auction"])
        # `Z` and `+00:00` denote the same instant; neither lowers the judgment.
        zulu = dict(state, current=dict(state["current"], downloaded_at="2026-10-19T00:00:00Z"))
        plus = dict(state, current=dict(state["current"], downloaded_at="2026-10-19T00:00:00+00:00"))
        for variant in (zulu, plus):
            got = self.convert(variant)[("kr", "krx", "20261013")]
            self.assertEqual((got["state"], got["special"], got["boundary_overrides"]["windows"]),
                             (retained["state"], retained["special"], retained["boundary_overrides"]["windows"]))
            self.assertEqual(got["proof"]["downloaded_at"], variant["current"]["downloaded_at"])

    def test_f2_excluded_past_year_is_not_promoted(self):
        # Python is a single-bundle shadow converter: an omitted year produces no
        # rows at all, so an unregistered <= 2025 year is never invented.
        state = m.fetch(self.store, publication({2026: [row("20261012", "krx")]},
                [scope("krx", 2026, checked="2026-10-18T11:00:00+00:00", basis="library_rules")],
                "G1", schema_version=2), now=NOW)
        entries = self.convert(state)
        self.assertFalse([e for e in entries.values() if e["date"] < "20260101"])


class ReaderVectorTest(unittest.TestCase):
    def test_shared_reader_vectors_match_python_converter(self):
        from generate_market_calendar_reader_fixture import generate, OUT
        self.assertEqual(json.loads(OUT.read_text()), generate())

if __name__ == "__main__":
    unittest.main()
