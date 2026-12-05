"""Offline integration test of the real WTS adapter and the Rust SEC gate.

Usage: python3 loopback_test.py WTS_CONTEXT_SERVICE CORE_ENGINE_TEST_BINARY SCRATCH
SCRATCH must be a new directory. Install requests and beautifulsoup4 for Python.
"""

import fcntl
import json
import os
import queue
import socket
import subprocess
import sys
import threading
import time
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

EXCHANGE = "/company_tickers_exchange.json"
FUNDS = "/company_tickers_mf.json"
WORKER = "us_ticker_identity::sec_sync::tests::loopback_worker"
EXCHANGE_FIELDS = ["cik", "ticker", "exchange"]
FUNDS_FIELDS = ["cik", "seriesId", "classId", "symbol"]
WTS_REQUEST = """
import sys
from service.providers.adapters import us_sec
send = us_sec.requests.Session().get

def loopback_get(url, **kwargs):
    assert url == us_sec._SEC_COMPANY_TICKERS_URL
    return send(sys.argv[1] + "/wts", **kwargs)

us_sec.requests.get = loopback_get
print("wts entering _request", flush=True)
try:
    us_sec._request(us_sec._SEC_COMPANY_TICKERS_URL)
    print("wts http_ok")
except us_sec.SecRateLimitError as error:
    print("wts rate blocked:", type(error).__name__)
"""


class Mock:
    def __init__(self):
        self.results = {}
        self.counts = {}
        self.rows = {}
        self.requests = queue.Queue()
        self.release = threading.Event()


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        mock = self.server.mock
        mock.requests.put(self.path)
        status, slow, retry_after = mock.results.get(self.path, (200, False, None))
        if slow:
            assert mock.release.wait(15), "test did not release slow request"
        if status is None:
            self.connection.shutdown(socket.SHUT_RDWR)
            return
        if self.path == FUNDS:
            fields, data = FUNDS_FIELDS, [[1, "S000000001", "C000000001", "MOCK"]]
        else:
            count = mock.counts.get(self.path, 5_000)
            fields = EXCHANGE_FIELDS
            data = mock.rows.get(self.path) or [
                [index + 1, f"MOCK{index:05d}", "Nasdaq"] for index in range(count)
            ]
        body = json.dumps({"fields": fields, "data": data}).encode()
        self.send_response(status)
        if retry_after:
            self.send_header("Retry-After", retry_after)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        try:
            self.wfile.write(body)
        except BrokenPipeError:
            pass  # Deliberate process death during one response.

    def log_message(self, *_):
        pass


class Scenario:
    def __init__(self, server, root, wts, rust):
        self.mock = server.mock = Mock()
        self.url = f"http://127.0.0.1:{server.server_port}"
        self.wts = wts
        self.rust = rust
        self.root = root
        self.diagnostics = root / "diagnostics"
        self.diagnostics.mkdir(parents=True)
        self.state = self.diagnostics / "sec-egress-rate-state.json"
        self.lock = self.diagnostics / ".sec-egress-rate.lock"
        self.snapshot = root / "sec-ticker-snapshot.json"
        self.env = {
            **{key: os.environ[key] for key in ("PATH", "PYTHONPATH") if key in os.environ},
            "PYTHONDONTWRITEBYTECODE": "1",
            "CONTEXT_SERVICE_DATA_ROOT": str(root),
            "SEC_EGRESS_DIAGNOSTICS_ROOT": str(self.diagnostics),
            "SEC_API_USER_AGENT": "BT loopback test loopback@example.invalid",
            "SEC_REQUEST_MIN_INTERVAL_SECONDS": "1.0",
            "B33B_TEST_ROOT": str(root),
            "B33B_TEST_URL": self.url + "/",
        }
        self.children = []

    def start(self, *, wts=False, ua=True):
        env = self.env.copy()
        if not ua:
            del env["SEC_API_USER_AGENT"]
        command = (
            [sys.executable, "-c", WTS_REQUEST, self.url]
            if wts else [self.rust, "--ignored", "--exact", WORKER, "--nocapture"]
        )
        proc = subprocess.Popen(
            command, cwd=self.wts if wts else self.root, env=env,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        )
        self.children.append(proc)
        return proc

    def finish(self, proc, expected):
        output, _ = proc.communicate(timeout=15)
        print(output.strip(), flush=True)
        assert proc.returncode == 0 and expected in output, output

    def get(self, *paths):
        for path in paths:
            actual = self.mock.requests.get(timeout=10)
            print(f"loopback GET {actual}", flush=True)
            assert actual == path

    def no_get(self, wait=0.0):
        try:
            received = self.mock.requests.get(timeout=wait)
        except queue.Empty:
            return
        raise AssertionError(f"unexpected loopback send {received}")

    def write_state(self, **fields):
        self.state.write_text(json.dumps({"schema_version": 1, **fields}))

    def assert_completion(self, kind, status, streak, seconds, result):
        state = json.loads(self.state.read_bytes())
        assert (state["last_failure_class"], state["last_status_code"]) == (kind, status)
        assert (state["failure_streak"], state["last_result"]) == (streak, result)
        assert state["inflight_until_utc"] is None
        if seconds:
            duration = (datetime.fromisoformat(state["backoff_until_utc"])
                        - datetime.fromisoformat(state["last_completed_at_utc"]))
            assert duration.total_seconds() == seconds
        else:
            assert state["backoff_until_utc"] is None
        return state

    def close(self):
        self.mock.release.set()
        for proc in self.children:
            if proc.poll() is None:
                proc.kill()
                proc.communicate(timeout=5)


def shared_lock_and_partial_failure(s):
    extra = {"other_wts_field": {"label": "한글", "sequence": [3, None]}}
    s.write_state(**extra)
    s.mock.results["/wts"] = (200, True, None)
    wts = s.start(wts=True)
    s.get("/wts")
    inode = s.lock.stat().st_ino
    reserved = json.loads(s.state.read_bytes())
    assert reserved["inflight_until_utc"]
    rust = s.start()
    with s.lock.open("r+") as fd:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            pass
        else:
            raise AssertionError("WTS released the shared inode during GET")
        s.no_get(wait=0.7)
        assert json.loads(s.state.read_bytes()) == reserved
    s.mock.release.set()
    s.finish(wts, "wts http_ok")
    s.get(EXCHANGE, FUNDS)
    s.finish(rust, "sec_cik_sync: updated")
    assert s.lock.stat().st_ino == inode
    state = s.assert_completion(None, 200, 0, 0, "http_ok")
    for key, value in extra.items():
        assert state[key] == value
    assert state["configured_min_interval_seconds"] == 1.0
    assert s.lock.stat().st_mode & 0o777 == s.state.stat().st_mode & 0o777 == 0o640
    print(f"shared flock inode {inode}, WTS reservation fields {sorted(reserved)}")
    print(f"Rust completion fields {sorted(state)}, WTS unknown field preserved")
    prior = s.snapshot.read_bytes()
    assert set(json.loads(prior)) == {EXCHANGE[1:], FUNDS[1:]}
    s.mock.results[FUNDS] = (429, False, "90001")
    s.finish(s.start(), "SEC listing HTTP 429")
    s.get(EXCHANGE, FUNDS)
    assert s.snapshot.read_bytes() == prior
    s.assert_completion("throttle", 429, 1, 90_001, "http_error")
    # A real 403/429 also raises the WTS isolated-recovery requirement. Clear it
    # the way WTS mark_sec_recovery_probe_succeeded does so the persistent rate
    # backoff itself is still verified below.
    recovery = json.loads((s.diagnostics / "sec-outbound-state.json").read_bytes())
    assert recovery["recovery_probe_required"] is True
    recovery["recovery_probe_required"] = False
    (s.diagnostics / "sec-outbound-state.json").write_text(json.dumps(recovery))
    s.finish(s.start(), "persistent egress backoff is active")
    s.finish(s.start(wts=True), "wts rate blocked: SecRateLimitError")
    s.no_get()
    print("second-file 429 retained snapshot bytes and blocked both clients")


def consecutive_failures_and_disabled(s):
    s.write_state(last_failure_class="server", failure_streak=32)
    s.mock.results[EXCHANGE] = (503, False, None)
    for count in range(2):
        s.finish(s.start(), "SEC listing HTTP 503")
        s.get(EXCHANGE)
        state = s.assert_completion("server", 503, 33, 300, "http_error")
        if count == 0:
            # Simulate persistence after 300 seconds, with the server streak intact.
            state["backoff_until_utc"] = "2000-01-01T00:00:00+00:00"
            s.write_state(**state)
    prior = s.state.read_bytes()
    s.finish(s.start(ua=False), "sec_cik_sync: disabled_no_user_agent")
    assert s.state.read_bytes() == prior
    assert not s.snapshot.exists()
    s.no_get()
    s.mock.results[EXCHANGE] = (None, False, None)
    s.write_state(last_failure_class="server", failure_streak=33)
    s.finish(s.start(), "transport_error:ConnectionError")
    s.get(EXCHANGE)
    s.assert_completion("transport", None, 1, 5, "transport_error:ConnectionError")
    s.state.write_text("{")
    s.finish(s.start(), "persistent rate state is unreadable")
    s.no_get()
    print("5xx clamp, transport class change, missing UA and corrupt state verified")


def interrupted_reservation(s):
    s.mock.results[EXCHANGE] = (200, True, None)
    rust = s.start()
    s.get(EXCHANGE)
    reserved = json.loads(s.state.read_bytes())
    rust.kill()
    assert rust.wait(timeout=5) < 0
    s.mock.release.set()
    s.finish(s.start(wts=True), "wts rate blocked: SecRateLimitError")
    s.finish(s.start(), "persistent egress backoff is active")
    s.no_get()
    assert json.loads(s.state.read_bytes()) == reserved
    expires = datetime.fromisoformat(reserved["inflight_until_utc"])
    time.sleep(max((expires - datetime.now(timezone.utc)).total_seconds(), 0))
    s.finish(s.start(wts=True), "wts http_ok")
    s.get("/wts")
    s.assert_completion(None, 200, 0, 0, "http_ok")
    print("killed Rust GET blocked both clients until the real persisted inflight deadline expired")


def recovery_probe_required_blocks_rust(s):
    # A real ticker-map 403 left this WTS anchor 25h ago: the 24h cooldown has
    # elapsed, so only the recovery requirement can stop the send.
    sent = (datetime.now(timezone.utc) - timedelta(hours=25)).isoformat()
    (s.diagnostics / "sec-outbound-state.json").write_text(json.dumps({
        "record_type": "sec_outbound_anchor",
        "eligible_for_cooldown": True,
        "last_sent_at_utc": sent,
        "recovery_probe_required": True,
        "active_probe_origin": None,
    }))
    s.finish(s.start(), "requires the isolated recovery probe")
    s.no_get()
    print("WTS recovery requirement kept Rust at zero SEC sends")


def rust_throttle_requires_recovery(s):
    s.mock.results[EXCHANGE] = (429, False, "90001")
    s.finish(s.start(), "SEC listing HTTP 429")
    s.get(EXCHANGE)
    recovery = json.loads((s.diagnostics / "sec-outbound-state.json").read_bytes())
    assert recovery["record_type"] == "sec_outbound_anchor"
    assert recovery["eligible_for_cooldown"] is True
    assert recovery["last_sent_at_utc"]
    assert recovery["status_code"] == 429 and recovery["result"] == "http_error"
    assert recovery["recovery_probe_required"] is True
    assert recovery["active_probe_origin"] is None
    s.finish(s.start(wts=True), "wts rate blocked: SecRecoveryBlocked")
    s.no_get()
    print("Rust 429 wrote the WTS recovery anchor and blocked WTS")


def incomplete_exchange_listing_keeps_snapshot(s):
    s.finish(s.start(), "sec_cik_sync: updated")
    s.get(EXCHANGE, FUNDS)
    prior = s.snapshot.read_bytes()
    assert len(json.loads(prior)[EXCHANGE[1:]]["data"]) == 5_000
    separators = ("\x1c", "\x1d", "\x1e", "\x1f")

    def info_suffix(index):
        digits = []
        for _ in range(7):
            digits.append(separators[index % 4])
            index //= 4
        return "".join(digits)

    # 5,000 rows whose tickers differ only by trailing ASCII information
    # separators: Python str.strip() collapses every one to "MOCK" (WTS sees a
    # single entry), while a trim that only follows Rust's Unicode whitespace
    # would keep them distinct and accept the partial response.
    s.mock.rows[EXCHANGE] = [
        [index + 1, "MOCK" + info_suffix(index), "Nasdaq"] for index in range(5_000)
    ]
    s.finish(s.start(), "SEC exchange listing is incomplete")
    s.get(EXCHANGE, FUNDS)
    assert s.snapshot.read_bytes() == prior
    print("info-separator duplicate-ticker listing was rejected and the snapshot survived")


def main():
    wts, rust, root = (Path(arg).resolve() for arg in sys.argv[1:])
    root.mkdir()
    tests = (
        shared_lock_and_partial_failure,
        consecutive_failures_and_disabled,
        interrupted_reservation,
        recovery_probe_required_blocks_rust,
        rust_throttle_requires_recovery,
        incomplete_exchange_listing_keeps_snapshot,
    )
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            for test in tests:
                scenario = Scenario(server, root / test.__name__, wts, rust)
                try:
                    test(scenario)
                finally:
                    scenario.close()
        finally:
            server.shutdown()
            thread.join()
    print(f"{len(tests)} passed")


if __name__ == "__main__":
    main()
