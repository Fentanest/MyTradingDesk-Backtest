#!/usr/bin/env python3
"""U10/U30 serial operator runner. Default dry run performs no HTTP requests.
Credentials are read by curl from an existing operator config, never arguments.
"""
import argparse
import datetime as dt
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import time
import uuid


PERMANENT_PAGE_FETCH_FAILED = "permanent_page_fetch_failed"
PAGE_FETCH_FAILURE_LIMIT = 3
BURST_WINDOW_SECONDS = 300
BURST_FAILURE_LIMIT = 5


class Stop(RuntimeError):
    pass


class ApplicationRecheck(Stop):
    def __init__(self, runs):
        super().__init__("application alarm requires bound settlement recheck")
        self.runs = runs


def encoded(value):
    # encoding/json.Marshal: UTF-8 + HTML escaping, including U+2028/U+2029.
    s = json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
    for a, b in [("&", r"\u0026"), ("<", r"\u003c"), (">", r"\u003e"), ("\u2028", r"\u2028"), ("\u2029", r"\u2029")]:
        s = s.replace(a, b)
    return s


def intent_binding(family, action, intent, key):
    ordered = {}
    if family == "period-reset" and intent.get("confirmed_unreceived"):
        ordered["confirmed_unreceived"] = intent["confirmed_unreceived"]
    ordered.update(run_id=intent.get("run_id", ""), artifact_sha256=intent.get("artifact_sha256", ""))
    if family == "reimport" and intent.get("reason"):
        ordered["reason"] = intent["reason"]
    coordinates = intent.get("coordinates", [])
    if family == "reimport":
        coordinates = [{k: c[k] for k in ("venue", "period", "code", "start", "target")} for c in coordinates]
    ordered["coordinates"] = coordinates
    if family == "period-reset" and intent.get("reason"):
        ordered["reason"] = intent["reason"]
    prefix = "reimport1:" if family == "reimport" else "reset1:"
    scope = prefix + hashlib.sha256(encoded(ordered).encode()).hexdigest()
    binding = dict(operation_class="ingestion_" + family.replace("-", "_") + "_" + action.replace("-", "_"),
                   scope={"request_id": scope}, idempotency_key=key)
    return ordered, binding


def plan(document, trial=False):
    family = document["family"]
    if family not in ("reimport", "period-reset"):
        raise Stop("invalid family")
    coordinates = document["coordinates"]
    if not coordinates or (trial and len(coordinates) not in (1, 2)):
        raise Stop("trial requires an explicit list of 1 or 2 coordinates")
    batches, batch, calls, seen = [], [], 0, set()
    required_ranges = {}
    # Leave 25% of lifetime cap for additional pages; never reset server budgets.
    budget = 49152
    for c in coordinates:
        if family == "reimport":
            index = c["venue"] == "index/krx" and c["code"] in ("001", "101", "301")
            equity = c["venue"] in ("krx", "nxt", "unified") and re.fullmatch(r"[A-Za-z0-9]{6}", c["code"])
            if c["period"] != "D" or not (index or equity):
                raise Stop("unsupported reimport coordinate")
            start, end = (dt.datetime.strptime(c[k], "%Y%m%d").date() for k in ("start", "target"))
            # D short suffixes need a prefix request too. Reserve one per
            # nominal window; repeated short suffixes can cost more and still
            # obey the unchanged server coordinate/execution caps.
            cost = 2 * math.ceil(((end - start).days + 1) / (49 if index else 90))
            if cost < 1 or cost >= 512:
                raise Stop("coordinate exceeds physical call budget or invalid range")
            identity = (c["venue"], c["period"], c["code"])
            limit = 512
        else:
            if isinstance(c, dict):
                coordinate = c["coordinate"]
                dates = [c[k] for k in ("start", "target")]
                if any(not re.fullmatch(r"[0-9]{8}", d) for d in dates):
                    raise Stop("reset range requires YYYYMMDD dates")
                start, end = [dt.datetime.strptime(d, "%Y%m%d").replace(tzinfo=dt.timezone.utc) for d in dates]
                if start > end or start.timestamp() <= 0:
                    raise Stop("invalid reset required range")
                required_ranges[coordinate] = dict(required_start_ts=int(start.timestamp()), required_end_ts=int(end.timestamp()))
                c = coordinate
            if not re.fullmatch(r"candle-store/(?:(?:krx|nxt|unified)/[WMY]/[A-Za-z0-9]{6}|index/krx/[WMY]/(?:001|101|301))\.csv", c):
                raise Stop("unsupported reset coordinate; preserve excluded source bytes")
            if c.endswith("/008500.csv"):
                raise Stop("excluded from normal ingestion; preserve original")
            identity, cost, limit = c, 0, 1000
        if identity in seen:
            raise Stop("duplicate coordinate")
        seen.add(identity)
        if batch and (len(batch) == limit or calls + cost > budget):
            batches.append(dict(coordinates=batch, estimated_calls=calls))
            batch, calls = [], 0
        batch.append(c)
        calls += cost
    batches.append(dict(coordinates=batch, estimated_calls=calls))
    result = dict(family=family, batches=batches, trial=trial)
    if family == "reimport" and "row_exception_approval" in document:
        expected = document["row_exception_approval"]
        if (not isinstance(expected, dict) or set(expected) != {"approval_file_sha256", "entry_count"}
                or not isinstance(expected["approval_file_sha256"], str)
                or not re.fullmatch(r"[a-f0-9]{64}", expected["approval_file_sha256"])
                or type(expected["entry_count"]) is not int or expected["entry_count"] < 0):
            raise Stop("invalid expected row exception approval")
        result["row_exception_approval"] = dict(expected)
    if required_ranges:
        result["required_ranges"] = required_ranges
    return result


def save(path, value):
    path = Path(path)
    temporary = path.with_suffix(".tmp")
    with temporary.open("w") as stream:
        json.dump(value, stream, ensure_ascii=False, indent=2)
        stream.flush()
        os.fsync(stream.fileno())
    temporary.replace(path)
    fd = os.open(path.parent, os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


class HTTP:
    def __init__(self, base, config):
        self.base, self.config = base.rstrip("/"), config
        if not re.fullmatch(r"https?://[^/?#@]+", self.base):
            raise Stop("base URL must be an origin without credentials")
        if config and (Path(config).stat().st_mode & 0o077):
            raise Stop("operator config must not be group/world readable")

    def request(self, method, path, body=None, *, deadline=None, guard=None):
        cmd = ["curl", "--disable"]
        if self.config:
            cmd += ["--config", self.config]
        cmd += ["--silent", "--max-time", "45", "--max-redirs", "0", "--request", method,
                "--url", self.base + path, "--write-out", "\n%{http_code}"]
        if body is not None:
            cmd += ["--header", "Content-Type: application/json", "--data-binary", "@-"]
        # Only bounded read observations may retry. POST delivery and its
        # pending/idempotency reconciliation remain single-attempt.
        while True:
            if method == "GET" and deadline is not None:
                if guard is not None:
                    guard()
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise Stop("poll deadline; task may still be running, no cancellation asserted")
                cmd[cmd.index("--max-time") + 1] = str(min(45, remaining))
            result = subprocess.run(cmd, input=encoded(body) if body is not None else None, text=True, capture_output=True)
            raw, status = ("", "000") if result.returncode else result.stdout.rsplit("\n", 1)
            transient = result.returncode == 28 or (not result.returncode and status == "503")
            if method == "GET" and deadline is not None and transient:
                time.sleep(min(10, max(0, deadline - time.monotonic())))
                continue
            if result.returncode:
                raise Stop("HTTP transport outcome unknown; preserve pending action and replay same identity")
            if not 200 <= int(status) < 300:
                raise Stop("HTTP status " + status + "; next action blocked")
            if method == "GET" and deadline is not None and time.monotonic() >= deadline:
                raise Stop("poll deadline; task may still be running, no cancellation asserted")
            break
        try:
            return json.loads(raw)
        except ValueError:
            raise Stop("invalid HTTP JSON; outcome unknown") from None


def health(path, disk, minimum, max_rps, max_error_rate, waiting=False, page_fetch_wait=False):
    sample = json.loads(Path(path).read_text())
    age = time.time() - sample["observed_unix"]
    if not 0 <= age <= 60:
        raise Stop("health evidence stale")
    if not math.isfinite(sample["rps"]) or sample["rps"] < 0 or sample["rps"] > max_rps:
        raise Stop("provider flow threshold exceeded")
    # Calendar availability is diagnostic (2026-11-09 user decision). Keep the
    # source sample intact; only calendar-specific reasons leave admission.
    failures = sample.get("observation_failures", [])
    calendar_only = bool(failures) and all(f.get("endpoint") == "calendar" for f in failures)
    calendar_alarms = {"calendar_target_missing", "calendar_target_not_confirmed_open", "calendar_target_not_closed"}
    alarms = [a for a in sample.get("alarm", []) if a not in calendar_alarms]
    if calendar_only:
        alarms = [a for a in alarms if a not in {"observation_temporarily_unavailable", "calendar_or_run_observation_unavailable", "calendar_observation_unavailable"}]
    # Trusted sampler output only: rps=0/error_rate=-1 alone is not idle proof.
    # Preserve the unknown error rate and exempt only its no-completion alarm.
    idle = (sample.get("idle_observed") is True
            and sample.get("flow_scope") == "gateway_kis_business_http_do"
            and sample["rps"] == 0 and sample["error_rate"] == -1
            and sample.get("attempts_delta") == sample.get("completed_delta") == 0
            and 0 < sample.get("interval_seconds", 0) <= 60
            and sample.get("counters", {}).get("inflight") == 0
            and alarms == ["no_completed_requests"])
    application_recheck = (waiting and "application_failed" in alarms
                           and set(alarms) <= {"application_failed", "unsettled_count", "no_completed_requests"})
    failures = [f for f in failures if f.get("endpoint") != "calendar"]
    observation_wait = (waiting and "observation_temporarily_unavailable" in alarms
                        and bool(failures) and all(
                            f.get("endpoint") in ("calendar", "run")
                            and (f.get("timeout") is True or f.get("http_status") == 503)
                            for f in failures))
    # Only GET polling may wait on these verified, still-unknown observations.
    pending = (waiting and bool(alarms)
               and set(alarms) <= ({"no_completed_requests", "artifact_pending", "application_pending"}
                                   | ({"application_failed", "unsettled_count"} if application_recheck else set())
                                   | ({"observation_temporarily_unavailable"} if observation_wait else set()))
               and sample.get("flow_scope") == "gateway_kis_business_http_do"
               and 0 < sample.get("interval_seconds", 0) <= 60
               and type(sample.get("attempts_delta")) is int and sample["attempts_delta"] >= 0
               and (0 <= sample["error_rate"] <= max_error_rate
                    or (sample["error_rate"] == -1 and sample.get("completed_delta") == 0
                        and "no_completed_requests" in alarms)))
    # A single measured HTTP failure may wait for a healthy sample, never send.
    # Other failures, alarms and the configured error-rate limit stay blocking.
    http_wait = (waiting and page_fetch_wait and not alarms
                 and sample.get("flow_scope") == "gateway_kis_business_http_do"
                 and 0 < sample.get("interval_seconds", 0) <= 60
                 and sample.get("http_failure_delta") == 1
                 and type(sample.get("completed_delta")) is int and sample["completed_delta"] > 0
                 and sample["error_rate"] == 1 / sample["completed_delta"])
    if not 0 <= sample["error_rate"] <= max_error_rate and not idle and not pending and not http_wait:
        if sample["error_rate"] == -1:
            raise Stop("provider error rate unavailable: no completed request sample")
        raise Stop("provider error-rate threshold exceeded")
    if alarms and not idle and not pending:
        raise Stop("provider/binding/calendar alarm")
    if shutil.disk_usage(disk).free < minimum:
        raise Stop("disk reserve exhausted")
    if application_recheck:
        raise ApplicationRecheck(sample.get("runs", []))
    return (idle or not pending) and not http_wait


def recovered_reset_application(status, batch):
    """Only bound current receipts can classify a reset failure as history.

    Kept identical in the two standalone operator scripts; neither imports a
    deployed copy of the other. This never changes the server failure result.
    """
    coordinates = batch.get("coordinates")
    artifact = batch.get("artifact_sha256")
    inspection = status.get("inspection_result") or {}
    application = status.get("application_result") or {}
    return (isinstance(coordinates, list) and len(coordinates) > 0
            and all(isinstance(c, str) and c for c in coordinates)
            and len(set(coordinates)) == len(coordinates)
            and isinstance(batch.get("run_id"), str) and bool(batch["run_id"])
            and status.get("run_id") == batch["run_id"]
            and isinstance(artifact, str) and re.fullmatch(r"[a-f0-9]{64}", artifact) is not None
            and status.get("artifact_sha256") == artifact
            and all(type(status.get(k)) is int for k in ("coordinate_count", "settled_count", "unsettled_count"))
            and status["coordinate_count"] == status["settled_count"] == len(coordinates)
            and status["unsettled_count"] == 0 and status.get("failed_count", 0) == 0
            and status.get("unsettled") == [] and status.get("unsettled_omitted") is False
            and status.get("applying") is False
            and inspection.get("inspection") == "complete" and not inspection.get("error")
            and application.get("application") in ("failed", "interrupted"))


class Runner:
    def __init__(self, path, planned, gateway, guard, poll=5, timeout=900, action_interval=10.1):
        self.path, self.gateway, self.guard = Path(path), gateway, guard
        self.poll, self.timeout, self.action_interval = poll, timeout, action_interval
        digest = hashlib.sha256(encoded(planned).encode()).hexdigest()
        existing = self.path.exists()
        self.state = json.loads(self.path.read_text()) if existing else dict(
            plan_sha256=digest, bundle_id="u10-" + uuid.uuid4().hex, batches=json.loads(json.dumps(planned["batches"])), events=[], pending=None)
        if self.state["plan_sha256"] != digest:
            raise Stop("fixed plan changed; use original state and input")
        if "required_ranges" in planned:
            self.state["required_ranges"] = planned["required_ranges"]
        self.family = planned["family"]
        if existing and self.state.get("row_exception_approval") != planned.get("row_exception_approval"):
            raise Stop("fixed row exception approval state changed")
        if not existing and "row_exception_approval" in planned:
            self.state["row_exception_approval"] = dict(planned["row_exception_approval"])
        self.persist()

    def persist(self):
        save(self.path, self.state)

    def event(self, name, **values):
        self.state["events"].append(dict(at=dt.datetime.now(dt.timezone.utc).isoformat(), event=name, **values))
        self.persist()

    def drained(self):
        status = self.gateway.request("GET", "/api/system/ops/candle-ingestion/collectors/status",
                                      deadline=time.monotonic() + self.timeout, guard=self.guard)
        if status.get("paused") is not True or status.get("drained") is not True:
            raise Stop("collectors not drained")

    def collector(self, action):
        self.guard()
        pending = self.state.get("collector_pending")
        if pending and pending["action"] != action:
            raise Stop("unresolved collector action; resume original phase")
        if not pending:
            pending = dict(action=action, binding=dict(operation_class="ingestion_collectors_" + action,
                scope={"request_id":"collectors"}, idempotency_key="u10-" + uuid.uuid4().hex))
            self.state["collector_pending"] = pending
            self.persist()
        self.guard()
        challenge = self.gateway.request("POST", "/api/system/ops/challenges", pending["binding"])
        pending["challenge_id"] = challenge["challenge_id"]
        self.persist()
        binding = pending["binding"]
        self.guard()
        response = self.gateway.request("POST", "/api/system/ops/candle-ingestion/collectors/" + action,
            dict(scope=binding["scope"], idempotency_key=binding["idempotency_key"], challenge_id=pending["challenge_id"]))
        if response.get("paused") is not (action == "drain"):
            raise Stop("collector state does not match requested action")
        self.state["collector_pending"] = None
        self.event("collectors_" + action, status=response)
        return response

    def check_run_approval(self, value):
        if self.family != "reimport":
            return
        if not isinstance(value, dict):
            raise Stop("invalid run approval response")
        expected = self.state.get("row_exception_approval")
        wanted = expected["approval_file_sha256"] if expected and (expected["entry_count"] or self.state.get("current_approval_source") == "operational") else None
        if ((expected and "approval_file_sha256" not in value)
                or value.get("approval_file_sha256") != wanted):
            raise Stop("run approval snapshot mismatch")

    def check_current_approval(self):
        expected = self.state.get("row_exception_approval")
        if not expected:
            raise Stop("new reimport requires expected row exception approval SHA/count")
        status = self.gateway.request("GET", "/api/system/ops/candle-ingestion/reimport/status",
                                      deadline=time.monotonic() + self.timeout, guard=self.guard)
        if (not isinstance(status, dict)
                or status.get("current_approval_source") != "operational"
                or status.get("badrow_policy_version") != 1
                or type(status.get("current_approval_revision")) is not int
                or status.get("current_approval_file_sha256") != expected["approval_file_sha256"]
                or type(status.get("current_approval_entry_count")) is not int
                or status["current_approval_entry_count"] != expected["entry_count"]
                or not isinstance(status.get("runs"), list)
                or any(not isinstance(v, dict) for v in status["runs"])):
            raise Stop("current row exception approval SHA/count mismatch")
        self.state["current_approval_source"] = "operational"
        self.state["current_approval_revision"] = status["current_approval_revision"]
        self.state["badrow_policy_version"] = 1
        save(self.path, self.state)

    def get(self, batch, deadline=None, guard=None):
        value = self.gateway.request("GET", "/api/system/ops/candle-ingestion/" + self.family + "/" + batch["run_id"],
                                    deadline=time.monotonic() + self.timeout if deadline is None else deadline,
                                    guard=guard if guard is not None else lambda: self.guard(waiting=True))
        self.check_run_approval(value)
        return value

    def exception_records(self, batch, artifact, details):
        records = []
        for j, detail in enumerate(details):
            self.check_run_approval(detail)
            if (detail.get("run_id") != batch["run_id"] or detail.get("index") != j
                    or detail.get("coordinate") != batch["coordinates"][j]
                    or detail.get("artifact_sha256") != artifact):
                raise Stop("row exception coordinate artifact mismatch")
            if self.state.get("row_exception_approval") and "row_exceptions_applied" not in detail:
                raise Stop("missing row exception details")
            rows = detail.get("row_exceptions_applied", [])
            if not isinstance(rows, list):
                raise Stop("invalid row exception details")
            seen = set()
            for row in rows:
                if (not isinstance(row, dict)
                        or not isinstance(row.get("date"), str) or not re.fullmatch(r"[0-9]{8}", row["date"]) or row["date"] in seen
                        or row.get("violation_kind") not in ("ohlc_outside_range", "nonpositive_price")
                        or not isinstance(row.get("raw_row_sha256"), str)
                        or not re.fullmatch(r"[a-f0-9]{64}", row["raw_row_sha256"])
                        or not isinstance(row.get("approval_ref"), str) or not row["approval_ref"].strip()
                        or not isinstance(row.get("page_evidence"), list) or not row["page_evidence"]
                        or not detail.get("approval_file_sha256")):
                    raise Stop("invalid row exception details")
                seen.add(row["date"])
                for page in row["page_evidence"]:
                    if (not isinstance(page, dict) or type(page.get("page_index")) is not int or page["page_index"] < 0
                            or not isinstance(page.get("raw_response_ref"), str)
                            or any(not isinstance(page.get(k), str) or not re.fullmatch(r"[a-f0-9]{64}", page[k])
                                   for k in ("response_sha256", "provider_document_id"))
                            or page["raw_response_ref"] != "candle-ingestion/provider-raw/" + page["response_sha256"] + ".json"):
                        raise Stop("invalid row exception page evidence")
            if rows:
                records.append(dict(index=j, coordinate=detail["coordinate"], run_id=batch["run_id"],
                                    artifact_sha256=artifact, approval_file_sha256=detail["approval_file_sha256"],
                                    row_exceptions_applied=rows))
        return records

    def resume(self):
        # Resolve an interrupted drain delivery before opening the latch. Run
        # completion is independent: core still rejects active maintenance/writers.
        if (self.state.get("collector_pending") or {}).get("action") == "drain":
            self.collector("drain")
        return self.collector("resume")

    def action(self, i, action, intent):
        if self.family == "reimport" and action == "inspect" and not intent.get("run_id"):
            if not self.state.get("row_exception_approval"):
                raise Stop("new reimport requires expected row exception approval SHA/count; preserve legacy pending inspect for GET diagnosis")
            if not self.state.get("pending"):
                self.check_current_approval()
        self.guard()
        if action in ("inspect", "apply") and not self.state.get("pending"):
            self.drained()
        ordered, binding = intent_binding(self.family, action, intent, "u10-" + uuid.uuid4().hex)
        pending = self.state.get("pending")
        if pending:
            if (pending["batch"], pending["action"], pending["intent"]) != (i, action, ordered):
                raise Stop("unresolved pending action; resume original phase")
        else:
            pending = dict(batch=i, action=action, intent=ordered, binding=binding)
            self.state["pending"] = pending
            self.persist()  # before challenge and before delivery
        # A resumed delivery may outlive the 60s challenge. A fresh challenge
        # binds the SAME immutable intent/idempotency key; ledger deduplicates.
        prior = [e for e in self.state["events"] if e["event"] == action]
        if prior:
            delay = self.action_interval - (dt.datetime.now(dt.timezone.utc) - dt.datetime.fromisoformat(prior[-1]["at"])).total_seconds()
            if delay > 0: time.sleep(delay)
        self.guard()
        response = self.gateway.request("POST", "/api/system/ops/challenges", pending["binding"])
        pending["challenge_id"] = response["challenge_id"]
        self.persist()
        body = dict(intent=ordered, challenge_id=pending["challenge_id"], idempotency_key=pending["binding"]["idempotency_key"])
        self.guard()
        response = self.gateway.request("POST", "/api/system/ops/candle-ingestion/" + self.family + "/" + action, body)
        batch = self.state["batches"][i]
        if not isinstance(response.get("run_id"), str) or not re.fullmatch(r"[A-Za-z0-9_-]{1,128}", response["run_id"]):
            raise Stop("missing/invalid returned run identity; pending action preserved")
        if response.get("run_id"):
            if batch.get("run_id") and batch["run_id"] != response["run_id"]:
                raise Stop("run identity changed")
            batch["run_id"] = response["run_id"]
        self.state["pending"] = None
        self.event(action, batch=i, run_id=batch.get("run_id"), idempotency_key=body["idempotency_key"])
        return response

    def wait(self, batch, phase):
        deadline = time.monotonic() + self.timeout
        previous = None
        recheck = False

        def guard():
            nonlocal recheck
            try:
                return self.guard(waiting=True)
            except ApplicationRecheck as error:
                if (phase != "application" or self.family != "reimport"
                        or not batch.get("artifact_sha256")
                        or {r.get("run_id") for r in error.runs if r.get("alarms")} != {batch["run_id"]}):
                    raise
                recheck = True
                return True  # Read permission only; completion requires recheck below.

        while time.monotonic() < deadline:
            guard()
            status = self.get(batch, deadline, guard)
            ready = guard()
            if time.monotonic() >= deadline:
                break
            if status.get("run_id") != batch["run_id"]:
                raise Stop("run identity changed")
            calls = status.get("calls")
            self.event("observation", run_id=batch["run_id"], calls=calls,
                       delta_calls=None if previous is None or calls is None else calls - previous,
                       phase=phase, settled=status.get("settled_count"), observed=status.get("observed_at"))
            previous = calls
            if (phase == "application" and self.family == "reimport"
                    and (recheck or status.get("application_result", {}).get("application") == "interrupted")):
                return self.recheck_application(batch, deadline, guard)
            if status.get("failed_count", 0) or status.get("unsettled_count", 0) and phase == "inspection":
                raise Stop("failed or unsettled run")
            value = status.get(phase + "_result", {}).get(phase)
            if value in ("failed", "interrupted"):
                raise Stop(phase + " failed/interrupted; acknowledgement requires separate diagnosis")
            live = status.get("inspecting", False) if phase == "inspection" else status.get("applying", False)
            if value == "complete" and not live:
                if not re.fullmatch(r"[a-f0-9]{64}", status.get("artifact_sha256") or ""):
                    raise Stop("missing artifact hash")
                if ready is not False:
                    return status
            time.sleep(min(self.poll, max(0, deadline - time.monotonic())))
        raise Stop("poll deadline; task may still be running, no cancellation asserted")

    def recheck_application(self, batch, deadline, guard):
        # A torn result/lock snapshot is not completion evidence. Read again,
        # then require the same pinned apply's counts AND coordinate receipts.
        status = self.get(batch, deadline, guard)
        if (status.get("application_result", {}).get("error")
                or status.get("inspection_result", {}).get("error")
                or status.get("inspection_result", {}).get("inspection") != "complete"):
            raise Stop("application recheck retains failure")
        self.verify_settlement(batch, status, record=False)
        excluded = self.exclusions(batch)
        for j, coordinate in enumerate(batch["coordinates"]):
            detail = self.gateway.request("GET", "/api/system/ops/candle-ingestion/reimport/" + batch["run_id"]
                                          + "?coordinate_index=" + str(j), deadline=deadline, guard=guard)
            receipt, settlement = detail.get("receipt") or {}, detail.get("settlement") or {}
            exclusion = excluded.get(j)
            if exclusion and exclusion["reason"] == PERMANENT_PAGE_FETCH_FAILED:
                matches_exclusion = detail.get("candidate", {}).get("termination") == exclusion["termination"]
            else:
                matches_exclusion = detail.get("failure_summary") == ["candidate_integrity_or_proof_failed"]
            if (detail.get("run_id") != batch["run_id"] or detail.get("index") != j
                    or detail.get("coordinate") != coordinate
                    or detail.get("artifact_sha256") != batch["artifact_sha256"]
                    or receipt.get("error") or settlement.get("error")
                    or detail.get("application", {}).get("reason")
                    or (j not in excluded and (receipt.get("projection") != "applied"
                        or receipt.get("run_id") != batch["run_id"]
                        or receipt.get("coordinate") != coordinate
                        or receipt.get("manifest_sha256") != batch["artifact_sha256"]
                        or settlement.get("result") not in ("settled", "unchanged_revision_or_already_settled")
                        or settlement.get("manifest_sha256") != batch["artifact_sha256"]))
                    or (j in excluded and (receipt or settlement or detail.get("eligible") is not False
                        or not matches_exclusion))):
                raise Stop("application coordinate settlement mismatch")
        if guard() is False:
            raise Stop("application recheck observation still unavailable")
        if time.monotonic() >= deadline:
            raise Stop("poll deadline; task may still be running, no cancellation asserted")
        return status

    def run(self):
        stopped_at = self.state.get("page_fetch_burst_stopped_at")
        if stopped_at is not None and time.time() <= stopped_at + BURST_WINDOW_SECONDS:
            raise Stop("page_fetch_failed short-window consecutive burst limit reached")
        # An uncertain delivery is replayed with exactly its prior binding/key.
        if self.state.get("pending"):
            p = self.state["pending"]
            self.action(p["batch"], p["action"], p["intent"])
        for i, batch in enumerate(self.state["batches"]):
            if batch.get("settled") or batch.get("processed"):
                self.guard()
                self.verify_settlement(batch, self.get(batch))
                continue
            if (self.family == "reimport" and batch.get("artifact_sha256")
                    and any(e["event"] == "apply" and e.get("run_id") == batch.get("run_id")
                            for e in self.state["events"])):
                self.verify_settlement(batch, self.wait(batch, "application"))
                continue
            if "run_id" not in batch:
                run_id = "" if self.family == "reimport" else self.state["bundle_id"] + "-" + str(i)
                self.action(i, "inspect", dict(run_id=run_id, artifact_sha256="", coordinates=batch["coordinates"]))
            current = self.get(batch)
            if current.get("application_result", {}).get("application") in ("failed", "interrupted"):
                raise Stop("apply failed/interrupted; diagnose before acknowledgement")
            if current.get("application_result", {}).get("application") in ("applying", "complete"):
                self.verify_settlement(batch, self.wait(batch, "application"))
                continue
            prior_inspect_calls = None
            while True:
                status = self.wait(batch, "inspection")
                if prior_inspect_calls is not None and status.get("calls", 0) <= prior_inspect_calls:
                    raise Stop("inspection resume made no physical progress")
                prior_inspect_calls = status.get("calls")
                if status["coordinate_count"] != len(batch["coordinates"]):
                    raise Stop("coordinate count mismatch")
                if self.family == "period-reset":
                    break
                deadline = time.monotonic() + self.timeout
                snapshot = self.gateway.request("GET", "/api/system/ops/candle-ingestion/reimport/" + batch["run_id"] + "?coordinates=true",
                                                deadline=deadline, guard=lambda: self.guard(waiting=True))
                self.check_run_approval(snapshot)
                details = snapshot.get("coordinates", [])
                if (snapshot.get("run_id") != batch["run_id"]
                        or snapshot.get("artifact_sha256") != status.get("artifact_sha256")
                        or len(details) != len(batch["coordinates"])):
                    raise Stop("coordinate snapshot binding mismatch")
                if any(d.get("candidate", {}).get("termination") not in (
                        "range_complete", "runtime_window_elapsed", "page_fetch_failed", PERMANENT_PAGE_FETCH_FAILED)
                       for d in details):
                    raise Stop("ineligible/unsupported/cap/no-progress/provider contract failure")
                records = self.exception_records(batch, status["artifact_sha256"], details)
                self.page_fetch_failures(batch, status, details)
                excluded = []
                for j, detail in enumerate(details):
                    if detail.get("candidate", {}).get("termination") == "range_complete" and not detail.get("eligible"):
                        if detail.get("failure_summary") != ["candidate_integrity_or_proof_failed"]:
                            raise Stop("existing/target dates missing or integrity failure")
                        if (detail.get("run_id") != batch["run_id"] or detail.get("index") != j
                                or detail.get("coordinate") != batch["coordinates"][j]
                                or detail.get("artifact_sha256") != status.get("artifact_sha256")):
                            raise Stop("excluded coordinate artifact mismatch")
                        excluded.append(dict(index=j, coordinate=detail["coordinate"],
                                             reason=detail["failure_summary"][0], run_id=batch["run_id"],
                                             artifact_sha256=detail["artifact_sha256"]))
                batch["row_exceptions"] = records
                batch["excluded_provider_integrity"] = excluded
                self.persist()
                excluded_indices = self.exclusions(batch)
                if all(j in excluded_indices or d["candidate"]["termination"] == "range_complete"
                       for j, d in enumerate(details)):
                    break
                if not status.get("remaining_calls"):
                    raise Stop("lifetime call cap exhausted")
                self.action(i, "inspect", dict(run_id=batch["run_id"], artifact_sha256="", coordinates=[]))
            artifact = status["artifact_sha256"]
            if not re.fullmatch(r"[0-9a-f]{64}", artifact):
                raise Stop("missing artifact hash")
            # Same GET hash immediately before apply; no weakening or auto-ack.
            if self.get(batch)["artifact_sha256"] != artifact:
                raise Stop("artifact changed")
            batch["artifact_sha256"] = artifact
            self.persist()
            if (self.family == "reimport" and batch.get("excluded_permanent_failures")
                    and len(self.exclusions(batch)) == len(batch["coordinates"])):
                batch["processed_without_apply"] = True
                self.verify_settlement(batch, status)
                continue
            self.action(i, "apply", dict(run_id=batch["run_id"], artifact_sha256=artifact, coordinates=[]))
            self.verify_settlement(batch, self.wait(batch, "application"))
        permanent = [e for b in self.state["batches"] for e in b.get("excluded_permanent_failures", [])]
        self.state["summary"] = dict(
            applied_count=sum(b.get("applied_count", 0) for b in self.state["batches"]),
            incomplete_count=sum(len(self.exclusions(b)) for b in self.state["batches"]),
            row_exception_candidates=[r for b in self.state["batches"] for r in b.get("row_exceptions", [])],
            row_exception_applied=[r for b in self.state["batches"] if b.get("processed") for r in b.get("row_exceptions", [])
                                  if r["index"] not in self.exclusions(b)])
        if permanent:
            self.state["summary"].update(permanent_failure_count=len(permanent), permanent_failures=permanent)
        if not self.state["summary"]["row_exception_candidates"]:
            self.state["summary"].pop("row_exception_candidates")
            self.state["summary"].pop("row_exception_applied")
        self.persist()

    def page_fetch_failures(self, batch, status, details):
        failures = batch.setdefault("page_fetch_failures", {})
        progress = batch.setdefault("page_fetch_progress", {})
        burst = self.state.setdefault("burst_page_fetch_failures", [])
        burst_stopped_at = None
        excluded = []
        # The engine visits coordinates in manifest order. Within one coordinate,
        # a committed page precedes the failure that ended its inspection round.
        for j, detail in enumerate(details):
            candidate = detail.get("candidate", {})
            key = str(j)
            if (detail.get("run_id") != batch["run_id"] or detail.get("index") != j
                    or detail.get("coordinate") != batch["coordinates"][j]
                    or detail.get("artifact_sha256") != status["artifact_sha256"]):
                raise Stop("page_fetch_failed recovery binding mismatch")
            termination = candidate.get("termination")
            success_call = candidate.get("last_successful_call", 0)
            complete = termination == "range_complete"
            previous_success = progress.get(key, {})
            if (success_call > previous_success.get("call", 0)
                    or complete and not previous_success.get("complete")):
                burst.clear()
                progress[key] = dict(call=success_call, complete=complete)
            prior = failures.get(key, {})
            if prior and (complete or success_call > prior["calls"]):
                prior["consecutive"] = 0
            if termination not in ("page_fetch_failed", PERMANENT_PAGE_FETCH_FAILED):
                continue
            if (candidate.get("pending", True) is not None
                    or not isinstance(candidate.get("cursor"), dict)
                    or candidate["cursor"].get("termination", True) is not None
                    or type(candidate.get("calls")) is not int or candidate["calls"] <= 0
                    or status.get("applying") is not False or status.get("application_result")
                    or status.get("applied_count") or status.get("settled_count")):
                raise Stop("page_fetch_failed resume binding/budget mismatch")
            calls = candidate["calls"]
            new_failure = calls != prior.get("calls")
            consecutive = max(prior.get("consecutive", 0) + int(new_failure),
                              candidate.get("consecutive_page_fetch_failures", 0))
            permanent = termination == PERMANENT_PAGE_FETCH_FAILED or consecutive >= PAGE_FETCH_FAILURE_LIMIT
            if not permanent and not candidate.get("remaining_calls"):
                raise Stop("page_fetch_failed resume binding/budget mismatch")
            observed_at = candidate.get("last_page_failure_at")
            if new_failure:
                self.state["page_fetch_failure_count"] = self.state.get("page_fetch_failure_count", 0) + 1
                if observed_at is None:
                    observed = time.time()
                    observed_at = dt.datetime.fromtimestamp(observed, dt.timezone.utc).isoformat()
                else:
                    observed = dt.datetime.fromisoformat(observed_at).timestamp()
                burst.append(observed)
                latest_observed = max(burst)
                burst[:] = [t for t in burst if latest_observed - t <= BURST_WINDOW_SECONDS]
                if len(burst) >= BURST_FAILURE_LIMIT:
                    burst_stopped_at = latest_observed
            failures[key] = dict(calls=calls, consecutive=consecutive)
            if permanent:
                if detail.get("eligible") is not False:
                    raise Stop("permanent page fetch failure must be ineligible")
                observed_at = observed_at or prior.get("observed_at") or dt.datetime.now(dt.timezone.utc).isoformat()
                failures[key]["observed_at"] = observed_at
                excluded.append(dict(index=j, coordinate=detail["coordinate"],
                                     reason=PERMANENT_PAGE_FETCH_FAILED, termination=termination,
                                     run_id=batch["run_id"], artifact_sha256=status["artifact_sha256"],
                                     failure_class=candidate.get("last_page_failure_class"),
                                     observed_at=observed_at))
        batch["excluded_permanent_failures"] = excluded
        # Persist a reached limit even when a later coordinate succeeded in the
        # same snapshot, so restart cannot submit a write after the alarm.
        if burst_stopped_at is not None:
            self.state["page_fetch_burst_stopped_at"] = burst_stopped_at
        self.persist()
        if burst_stopped_at is not None:
            raise Stop("page_fetch_failed short-window consecutive burst limit reached")

    @staticmethod
    def exclusions(batch):
        return {e["index"]: e for key in ("excluded_provider_integrity", "excluded_permanent_failures")
                for e in batch.get(key, [])}

    def verify_settlement(self, batch, status, record=True):
        self.check_run_approval(status)
        count = len(batch["coordinates"])
        excluded = self.exclusions(batch) if self.family == "reimport" else {}
        applied_count = count - len(excluded)
        skipped = (self.family == "reimport" and batch.get("processed_without_apply")
                   and count == len(excluded) and batch.get("excluded_permanent_failures")
                   and status.get("inspection_result", {}).get("inspection") == "complete"
                   and not status.get("inspecting") and not status.get("application_result"))
        historical = self.family == "period-reset" and recovered_reset_application(status, batch)
        if (count == 0 or not batch.get("run_id") or status.get("run_id") != batch["run_id"]
                or any(type(status.get(k)) is not int for k in ("coordinate_count", "settled_count", "unsettled_count"))
                or status.get("coordinate_count") != count or status.get("settled_count") != applied_count
                or status.get("unsettled_count") != 0 or status.get("failed_count", 0) != 0
                or (status.get("application_result", {}).get("application") != "complete" and not (historical or skipped))
                or status.get("applying") is not False):
            raise Stop("application not fully settled")
        if self.family == "reimport" and status.get("applied_count") != applied_count:
            raise Stop("reimport skipped or unapplied coordinates")
        artifact = batch.get("artifact_sha256")
        if (not isinstance(artifact, str) or not re.fullmatch(r"[a-f0-9]{64}", artifact)
                or status.get("artifact_sha256") != artifact
                or any(e["artifact_sha256"] != artifact or e["run_id"] != batch["run_id"] for e in excluded.values())):
            raise Stop("settlement artifact mismatch")
        for saved in batch.get("row_exceptions", []):
            j = saved["index"]
            if j in excluded:
                continue
            detail = self.gateway.request("GET", "/api/system/ops/candle-ingestion/reimport/" + batch["run_id"]
                                          + "?coordinate_index=" + str(j))
            self.check_run_approval(detail)
            receipt, settlement = detail.get("receipt") or {}, detail.get("settlement") or {}
            if (detail.get("run_id") != batch["run_id"] or detail.get("index") != j
                    or detail.get("artifact_sha256") != artifact or detail.get("coordinate") != saved["coordinate"]
                    or detail.get("row_exceptions_applied") != saved["row_exceptions_applied"]
                    or receipt.get("manifest_sha256") != artifact or receipt.get("run_id") != batch["run_id"]
                    or receipt.get("coordinate") != saved["coordinate"] or receipt.get("projection") != "applied"
                    or receipt.get("error") or settlement.get("error")
                    or settlement.get("manifest_sha256") != artifact
                    or settlement.get("result") not in ("settled", "unchanged_revision_or_already_settled")):
                raise Stop("row exception receipt/settlement mismatch")
            if record:
                saved.update(receipt_manifest_sha256=receipt["manifest_sha256"], settlement_result=settlement["result"])
        if not record:
            return
        batch.update(settled=not excluded, processed=True, applied_count=status.get("applied_count", 0),
                     artifact_sha256=status["artifact_sha256"])
        history = dict(historical_application_result=dict(status["application_result"])) if historical else {}
        self.event("incomplete" if excluded else "settled", run_id=batch["run_id"],
                   count=applied_count, incomplete_count=len(excluded), **history)

    def receive(self):
        if self.family != "period-reset":
            raise Stop("receive is for reset only")
        ranges = self.state.get("required_ranges", {})
        if any(c not in ranges for b in self.state["batches"] for c in b["coordinates"]):
            raise Stop("receive requires approved start/target for every coordinate")
        for batch in self.state["batches"]:
            self.verify_settlement(batch, self.get(batch))
        self.guard()
        self.collector("resume")
        # Explicit coordinates also cover retired catalogue codes; no catalogue
        # shortcut, duplicate backfill campaign or implicit D/minute registration.
        for batch in self.state["batches"]:
            for coordinate in batch["coordinates"]:
                if coordinate in batch.setdefault("registrations", {}):
                    continue
                self.guard()
                parts = coordinate.split("/")
                index = parts[1] == "index"
                market, period, symbol = parts[-3:]
                body = dict(asset="index_kr" if index else "equity_kr", market=market, timeframe=period, symbol=symbol[:-4])
                body.update(ranges[coordinate])
                response = self.gateway.request("POST", "/api/candles/ingestion/registrations", body)
                batch["registrations"][coordinate] = response
                self.event("registration", coordinate=coordinate)
        self.event("receiving_started_not_coverage_complete")

    def release(self, cleanup=False):
        if self.family != "period-reset":
            raise Stop("only reset has release/cleanup")
        for batch in self.state["batches"]:
            status = self.get(batch)
            self.verify_settlement(batch, status)
            if status.get("unreceived_count") != 0:
                raise Stop("unreceived coordinates; explicit external disposition required")
            if cleanup and status.get("release_confirmation", {}).get("release_confirmed") is not True:
                raise Stop("release confirmation missing")
        for i, batch in enumerate(self.state["batches"]):
            action = "cleanup" if cleanup else "confirm-release"
            self.action(i, action, dict(run_id=batch["run_id"], artifact_sha256=batch["artifact_sha256"], coordinates=[]))
            after = self.get(batch)
            field, flag = ("cleanup_result", "cleaned") if cleanup else ("release_confirmation", "release_confirmed")
            if after.get(field, {}).get(flag) is not True:
                raise Stop("release/cleanup not confirmed by GET")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("phase", choices=["plan", "drain", "run", "resume", "receive", "release", "cleanup"])
    p.add_argument("--input", required=True)
    p.add_argument("--state", required=True)
    p.add_argument("--gateway")
    p.add_argument("--auth-config")
    p.add_argument("--execute", action="store_true")
    p.add_argument("--trial", action="store_true")
    p.add_argument("--health-file")
    p.add_argument("--disk-path")
    p.add_argument("--min-free-bytes", type=int)
    p.add_argument("--max-rps", type=float)
    p.add_argument("--max-error-rate", type=float, default=0)
    p.add_argument("--release-reviewed", action="store_true")
    args = p.parse_args()
    planned = plan(json.loads(Path(args.input).read_text()), args.trial)
    if not args.execute or args.phase == "plan":
        print(json.dumps(planned, ensure_ascii=False, indent=2))
        return
    if not all([args.gateway, args.auth_config, args.health_file, args.disk_path,
                args.min_free_bytes and args.min_free_bytes > 0, args.max_rps and args.max_rps > 0]):
        raise Stop("execute requires URLs, existing auth config, fresh health evidence and disk/flow thresholds")
    if args.phase in ("release", "cleanup") and not args.release_reviewed:
        raise Stop("release requires completed external shipping review")
    state = Path(args.state)
    state.parent.mkdir(parents=True, exist_ok=True)
    with state.with_suffix(".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        gateway = HTTP(args.gateway, args.auth_config)
        guard = lambda waiting=False: health(args.health_file, args.disk_path, args.min_free_bytes, args.max_rps, args.max_error_rate,
                                            waiting=waiting, page_fetch_wait=args.phase == "run" and planned["family"] == "reimport")
        runner = Runner(state, planned, gateway, guard)
        if args.phase != "run": guard()
        if args.phase == "run":
            runner.run()
            print(json.dumps(runner.state["summary"]))
        elif args.phase == "receive": runner.receive()
        elif args.phase in ("release", "cleanup"): runner.release(args.phase == "cleanup")
        else:
            result = runner.resume() if args.phase == "resume" else runner.collector(args.phase)
            runner.event(args.phase, status=result)
            if args.phase == "drain":
                deadline = time.monotonic() + 900
                while not result.get("drained") and time.monotonic() < deadline:
                    guard()
                    time.sleep(5)
                    result = gateway.request("GET", "/api/system/ops/candle-ingestion/collectors/status",
                                             deadline=deadline, guard=guard)
                if not result.get("drained"): raise Stop("drain deadline; latch remains closed")
                runner.event("drained", status=result)


if __name__ == "__main__":
    try:
        main()
    except (Stop, OSError, KeyError, ValueError) as error:
        # No HTTP bodies, subprocess stderr or authorization config in logs.
        print("STOP:", str(error) if isinstance(error, Stop) else type(error).__name__)
        raise SystemExit(1)
