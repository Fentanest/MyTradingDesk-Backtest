#!/usr/bin/env python3
"""Foreground GET-only U10/U30 observer; unknown evidence always blocks execution."""
import argparse
import datetime as dt
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import time
from urllib.parse import urlencode
from zoneinfo import ZoneInfo

PREFIX = "open_trading_api_kis_business_send_"
RESULTS = ("success", "transport_failure", "read_failure", "http_failure", "broker_failure", "schema_failure")
INTERVAL = 5


class Unavailable(Exception):
    pass


class ObservationUnavailable(Unavailable):
    def __init__(self, kind, *, http_status=None, timeout=False, elapsed_seconds=0):
        super().__init__(kind)
        self.details = dict(kind=kind, http_status=http_status, timeout=timeout,
                            elapsed_seconds=elapsed_seconds)


def observation_failure(sample, endpoint, error, alarm):
    # Only fixed endpoint labels and classified failures, never URLs/bodies/errors.
    details = (error.details if isinstance(error, ObservationUnavailable) else
               dict(kind="invalid_observation", http_status=None, timeout=False))
    sample["observation_failures"].append(dict(endpoint=endpoint, **details))
    transient = endpoint in ("calendar", "run") and (details["timeout"] or details["http_status"] == 503)
    target = sample.setdefault("calendar_diagnostics", []) if endpoint == "calendar" else sample["alarm"]
    target.append("observation_temporarily_unavailable" if transient else alarm)


def parse_metrics(raw):
    values = {}
    for line in raw.splitlines():
        if line.startswith(PREFIX):
            key, value = line[len(PREFIX):].split()
            if key in values:
                raise Unavailable("duplicate_metric")
            values[key] = value
    generations = [k for k in values if re.fullmatch(r'generation_info\{generation="[a-f0-9-]{36}"\}', k)]
    if len(generations) != 1 or values[generations[0]] != "1":
        raise Unavailable("generation_missing")
    result = {"generation": generations[0].split('"')[1]}
    result["uptime"] = float(values["uptime_seconds"])
    if not math.isfinite(result["uptime"]) or result["uptime"] < 0:
        raise Unavailable("invalid_uptime")
    for name in ("attempts_total", "inflight", "unbounded_attempts_total"):
        result[name] = int(values[name])
    for name in RESULTS:
        result[name] = int(values['results_total{result="' + name + '"}'])
    if any(result[k] < 0 for k in (*RESULTS, "attempts_total", "inflight", "unbounded_attempts_total")):
        raise Unavailable("negative_counter")
    if (result["attempts_total"] != result["inflight"] + sum(result[k] for k in RESULTS)
            or result["unbounded_attempts_total"] > result["attempts_total"]):
        raise Unavailable("inconsistent_counters")
    return result


def flow(previous, current):
    if previous is None:
        raise Unavailable("baseline_required")
    if previous["generation"] != current["generation"]:
        raise Unavailable("generation_changed")
    elapsed = current["uptime"] - previous["uptime"]
    if not 0 < elapsed <= 60:
        raise Unavailable("invalid_observation_interval")
    keys = (*RESULTS, "attempts_total", "unbounded_attempts_total")
    delta = {k: current[k] - previous[k] for k in keys}
    if any(v < 0 for v in delta.values()):
        raise Unavailable("counter_decreased")
    # The counter is lifetime history; total inflight cannot identify its scope.
    if delta["unbounded_attempts_total"] > 0:
        raise Unavailable("physical_send_scope_unverified")
    completed = sum(delta[k] for k in RESULTS)
    # Only reached after two complete, same-generation metrics observations.
    # No completed sample remains unknown, not a provider success observation.
    idle_observed = (delta["attempts_total"] == completed == 0
                     and previous["inflight"] == current["inflight"] == 0)
    return dict(rps=delta["attempts_total"] / elapsed,
                error_rate=(completed - delta["success"]) / completed if completed else -1,
                interval_seconds=elapsed, attempts_delta=delta["attempts_total"], completed_delta=completed,
                http_failure_delta=delta["http_failure"],
                idle_observed=idle_observed)


class HTTP:
    def __init__(self, base, config):
        self.base = base.rstrip("/")
        self.config = config
        if not re.fullmatch(r"https?://[^/?#@]+", self.base):
            raise Unavailable("invalid_gateway_origin")
        if config and Path(config).stat().st_mode & 0o077:
            raise Unavailable("auth_config_permissions")

    def get(self, path, deadline, authenticated=False):
        started = time.monotonic()
        remaining = deadline - started
        if remaining <= 0:
            raise Unavailable("cycle_deadline")
        cmd = ["curl", "--disable"]
        if authenticated:
            if not self.config:
                raise Unavailable("run_auth_missing")
            cmd += ["--config", self.config]
        cmd += ["--silent", "--max-time", str(min(3, remaining)), "--max-redirs", "0",
                "--retry", "0", "--request", "GET", "--header", "Cache-Control: no-cache",
                "--url", self.base + path, "--write-out", "\n%{http_code}"]
        try:
            response = subprocess.run(cmd, capture_output=True, text=True, timeout=remaining + 1)
        except subprocess.TimeoutExpired:
            raise ObservationUnavailable("timeout", timeout=True,
                                         elapsed_seconds=time.monotonic() - started) from None
        elapsed = time.monotonic() - started
        raw, separator, status = response.stdout.rpartition("\n")
        code = int(status) if separator and re.fullmatch(r"[1-5][0-9]{2}", status) else None
        if response.returncode:
            raise ObservationUnavailable("timeout" if response.returncode == 28 else "transport",
                                         http_status=code, timeout=response.returncode == 28,
                                         elapsed_seconds=elapsed)
        if code != 200:
            raise ObservationUnavailable("http_status", http_status=code, elapsed_seconds=elapsed)
        return raw


def calendar_targets(document):
    """Only target-day probes, never an assertion about the entire date range."""
    targets = set()
    for coordinate in document["coordinates"]:
        if document["family"] == "reimport":
            venue, date, period = coordinate["venue"], coordinate["target"], "D"
        else:
            if isinstance(coordinate, dict):
                path, date = coordinate["coordinate"], coordinate["target"]
            else:
                path, date = coordinate, document.get("target")
            parts = path.split("/")
            venue, period = parts[-3], parts[-2]
            if period not in ("W", "M", "Y"):
                raise Unavailable("invalid_calendar_period")
            if date is None:
                continue
        dt.datetime.strptime(date, "%Y%m%d")
        if not re.fullmatch(r"[0-9]{8}", date):
            raise Unavailable("invalid_calendar_date")
        axes = ("krx", "nxt") if venue == "unified" else ("krx" if venue == "index/krx" else venue,)
        if any(axis not in ("krx", "nxt") for axis in axes):
            raise Unavailable("invalid_calendar_axis")
        targets.update((axis, date, period) for axis in axes)
    return sorted(targets)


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


def run_alarms(status, batch, family):
    reasons = []
    historical = family == "period-reset" and recovered_reset_application(status, batch)
    if (not batch["coordinates"] or status["run_id"] != batch["run_id"]
            or type(status["coordinate_count"]) is not int
            or status["coordinate_count"] != len(batch["coordinates"])):
        reasons.append("run_identity_mismatch")
    for key in (("unsettled_count", "failed_count") if family == "reimport" else ("unsettled_count",)):
        if type(status[key]) is not int or status[key] < 0:
            raise Unavailable("invalid_run_count")
        if status[key]:
            reasons.append(key)
    for phase in ("inspection", "application"):
        saved = status.get(phase + "_result") or {}
        if saved.get(phase) in ("failed", "interrupted") or saved.get("error"):
            if phase != "application" or not historical:
                reasons.append(phase + "_failed")
    artifact = status.get("artifact_sha256")
    if not isinstance(artifact, str) or not re.fullmatch(r"[a-f0-9]{64}", artifact):
        pending = (family == "reimport" and not reasons and artifact is None
                   and not batch.get("artifact_sha256") and status.get("inspecting") is True
                   and status.get("applying") is False
                   and (status.get("inspection_result") or {}).get("inspection") != "complete"
                   and not status.get("application_result"))
        reasons.append("artifact_pending" if pending else "artifact_unavailable")
    elif batch.get("artifact_sha256") and artifact != batch["artifact_sha256"]:
        reasons.append("artifact_changed")
    # Unsettled receipts are normal while the bound application is still live.
    # Keep them blocking for new actions; only GET polling may wait for settlement.
    if (reasons == ["unsettled_count"] and batch.get("artifact_sha256") == artifact
            and status.get("applying") is True
            and (status.get("application_result") or {}).get("application") == "applying"
            and (status.get("inspection_result") or {}).get("inspection") == "complete"):
        reasons = ["application_pending"]
    return reasons


def observe(http, previous, input_path, state_path):
    sample = dict(observed_unix=time.time(), rps=-1, error_rate=-1, calendar_ready=False,
                  alarm=[], observation_failures=[], calendar_diagnostics=[],
                  flow_scope="gateway_kis_business_http_do", calendars=[], runs=[])
    deadline = time.monotonic() + 10
    current = None
    try:
        current = parse_metrics(http.get("/metrics", deadline))
        sample["counters"] = current
        try:
            sample.update(flow(previous, current))
            if sample["error_rate"] < 0:
                sample["alarm"].append("no_completed_requests")
        except Unavailable as error:
            sample["alarm"].append(str(error))
    except (Unavailable, KeyError, ValueError, OSError, TypeError) as error:
        observation_failure(sample, "metrics", error, "metrics_unavailable")
    endpoint = "input"
    try:
        raw = Path(input_path).read_bytes()
        document = json.loads(raw)
        if document["family"] not in ("reimport", "period-reset") or not document["coordinates"]:
            raise Unavailable("invalid_input")
        sample["input_sha256"] = hashlib.sha256(raw).hexdigest()
        targets = calendar_targets(document)
        if not targets:
            sample["calendar_diagnostics"].append("calendar_target_missing")
        # D follows reimport/operator.rs::closed. W/M/Y uses the server's
        # BoundaryPlan, identical to DATEPIN registration (including label checks).
        # A period-first-day label may be a confirmed holiday, not an open day.
        today = dt.datetime.fromtimestamp(sample["observed_unix"], ZoneInfo("Asia/Seoul")).strftime("%Y%m%d")
        for venue, date, period in targets:
            try:
                query = dict(market="kr", venue=venue, date=date)
                if period != "D":
                    query["timeframe"] = period
                endpoint = "calendar"
                status = json.loads(http.get("/api/market-calendar?" + urlencode(query), deadline))
                state = status["state"]
                official = status.get("official_schedule") or {}
                confirmed = state == "confirmed_open" or (
                    state == "rule_projected_open" and official.get("date_admissible") is True
                    and official.get("evidence_scope") == "published_schedule")
                closed = date < today if period == "D" else status.get("target_period_closed") is True
                sample["calendars"].append(dict(venue=venue, date=date, period=period, confirmed=confirmed, closed=closed))
                if period == "D" and not confirmed:
                    sample["calendar_diagnostics"].append("calendar_target_not_confirmed_open")
                if not closed:
                    sample["calendar_diagnostics"].append("calendar_target_not_closed")
            except (Unavailable, KeyError, ValueError, OSError, TypeError, AttributeError, IndexError) as error:
                observation_failure(sample, "calendar", error, "calendar_observation_unavailable")
        sample["calendar_ready"] = bool(targets) and len(sample["calendars"]) == len(targets) and all(
            c["closed"] and (c["period"] != "D" or c["confirmed"]) for c in sample["calendars"])
        endpoint = "state"
        state = json.loads(Path(state_path).read_text())
        batches = state["batches"]
        # The state is a run inventory, not evidence of current binding validity.
        if not batches:
            raise Unavailable("empty_state")
        for batch in batches:
            if not batch.get("run_id"):
                # Planned batches have no server run to observe yet.
                continue
            if not re.fullmatch(r"[A-Za-z0-9_-]{1,128}", batch["run_id"]):
                raise Unavailable("invalid_run_id")
            endpoint = "run"
            status = json.loads(http.get("/api/system/ops/candle-ingestion/" + document["family"] + "/" + batch["run_id"], deadline, True))
            reasons = run_alarms(status, batch, document["family"])
            observation = dict(run_id=batch["run_id"], alarms=reasons)
            if document["family"] == "period-reset" and recovered_reset_application(status, batch):
                observation["historical_application_result"] = dict(status["application_result"])
            sample["runs"].append(observation)
            sample["alarm"].extend(reasons)
    except (Unavailable, KeyError, ValueError, OSError, TypeError, AttributeError, IndexError) as error:
        observation_failure(sample, endpoint, error, "calendar_or_run_observation_unavailable")
    return sample, current


def save(path, sample):
    path = Path(path)
    fd, temporary = tempfile.mkstemp(prefix=path.name + ".", dir=path.parent)
    try:
        with os.fdopen(fd, "w") as stream:
            json.dump(sample, stream, allow_nan=False, indent=2)
            stream.write("\n")
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
        directory = os.open(path.parent, os.O_DIRECTORY)
        try:
            os.fsync(directory)
        finally:
            os.close(directory)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gateway", required=True)
    parser.add_argument("--auth-config")
    parser.add_argument("--input", required=True)
    parser.add_argument("--state", required=True)
    parser.add_argument("--health-file", required=True)
    parser.add_argument("--once", action="store_true", help="write one blocked baseline sample and exit")
    args = parser.parse_args()
    # Do not replace the runner's input/state or operator-managed config.
    output = Path(args.health_file).resolve()
    if output in {Path(p).resolve() for p in (args.input, args.state, args.auth_config) if p}:
        raise Unavailable("output_is_input")
    with output.with_suffix(output.suffix + ".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        save(output, dict(observed_unix=time.time(), rps=-1, error_rate=-1,
                          calendar_ready=False, alarm=["sampler_starting"]))
        http = HTTP(args.gateway, args.auth_config)
        previous = None
        def stop(_signal, _frame):
            raise KeyboardInterrupt
        signal.signal(signal.SIGTERM, stop)
        try:
            while True:
                started = time.monotonic()
                sample, previous = observe(http, previous, args.input, args.state)
                save(output, sample)
                print("health updated; calendar_ready=" + str(sample["calendar_ready"]).lower()
                      + "; alarms=" + ",".join(sorted(set(sample["alarm"]))), flush=True)
                if args.once:
                    return
                time.sleep(max(0, INTERVAL - (time.monotonic() - started)))
        except KeyboardInterrupt:
            save(output, dict(observed_unix=time.time(), rps=-1, error_rate=-1,
                              calendar_ready=False, alarm=["sampler_stopped"]))


if __name__ == "__main__":
    try:
        main()
    except (Unavailable, OSError, ValueError):
        # No response bodies, raw exceptions, URLs or credential contents.
        print("STOP: sampler configuration or output unavailable", flush=True)
        raise SystemExit(1)
