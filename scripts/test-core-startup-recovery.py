#!/usr/bin/env python3
"""P0 regression: count actual read-only CSV opens, not mocked recovery calls.

The Rust test child only runs WAL recovery; a separate actual server checks the
main startup path on temporary data and loopback. No broker is contacted.
Fixture construction happens outside strace so it cannot mask a full-store read.
Readiness follows the candle core's series-ledger admission contract; U27
removed the WTS temporary order policy consumer.
"""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
import urllib.error


ROOT = Path(__file__).resolve().parents[1]
RUST = ROOT / "apps/open-trading-api/core-engine-rust"
RECOVERY_TEST = "candle_wal::tests::startup_recovery_child"
AUTO_PROMOTE_DISABLED = "candle ingestion consumer auto-promotion disabled"


def successful_readonly_opens(trace):
    """Join strace -f openat fragments by PID before checking the return FD."""
    pending = {}
    for line in trace.splitlines():
        match = re.match(r"(\d+)\s+(.*)", line)
        if not match:
            continue
        pid, call = match.groups()
        if call.startswith("openat(") and call.endswith("<unfinished ...>"):
            pending[pid] = call.removesuffix("<unfinished ...>")
            continue
        if call.startswith("<... openat resumed>"):
            start = pending.pop(pid, None)
            if start is None:
                continue
            call = start + call.removeprefix("<... openat resumed>")
        if (call.startswith("openat(") and "O_RDONLY" in call
                and re.search(r"\)\s+=\s+\d+", call)):
            yield call



def preserve_evidence(name, source):
    destination = os.environ.get("P0_EVIDENCE_DIR")
    if not destination:
        return
    destination = Path(destination)
    assert destination.is_relative_to(Path(tempfile.gettempdir())), destination
    destination.mkdir(parents=True, exist_ok=True)
    (destination / name).write_bytes(Path(source).read_bytes())

def select_test_binary(build_output):
    candidates = {
        item["executable"] for line in build_output.splitlines()
        if (item := json.loads(line)).get("executable")
        and item.get("profile", {}).get("test")
        and item.get("target", {}).get("name") == "core-engine-rust"
    }
    assert len(candidates) == 1, f"expected one core test binary, got {len(candidates)}"
    return candidates.pop()


def assert_test_selected(binary, test_name=RECOVERY_TEST):
    listed = subprocess.run(
        [binary, "--list", "--exact", test_name],
        text=True, stdout=subprocess.PIPE, check=True,
    ).stdout
    selected = [line for line in listed.splitlines() if line.endswith(": test")]
    assert selected == [f"{test_name}: test"], (test_name, selected, listed)
    print(f"recovery_test_selected={len(selected)} name={test_name}")


def server_env(root, port, offline_proxy):
    # The promoter can open candle files after its wall-clock schedules fire.
    # Keep it out of the startup traces while exercising normal boot recovery.
    return {"PATH": os.environ["PATH"], "DATA_ROOT": str(root),
            "TMPDIR": tempfile.gettempdir(), "PORT": str(port), "RUST_LOG": "info",
            "CANDLE_INGESTION_AUTO_PROMOTE": "0",
            "HTTPS_PROXY": offline_proxy, "HTTP_PROXY": offline_proxy}

def stop_server(server):
    try:
        os.killpg(server.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        server.wait(timeout=10)
        return
    except subprocess.TimeoutExpired:
        pass
    try:
        os.killpg(server.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    try:
        # SIGKILL cannot interrupt uninterruptible kernel I/O; allow the
        # process to leave D state before declaring cleanup failure.
        server.wait(timeout=30)
    except subprocess.TimeoutExpired:
        try:
            wchan = Path(f"/proc/{server.pid}/wchan").read_text().strip()
            stat = Path(f"/proc/{server.pid}/stat").read_text().strip()
        except OSError as error:
            wchan, stat = f"unreadable ({error})", "unreadable"
        print(
            f"stop_server: pid={server.pid} not reaped after SIGKILL; "
            f"wchan={wchan} stat={stat}",
            file=sys.stderr,
        )
        raise


STARTUP_BUDGET_MS = 10_000
STARTUP_DEADLOCK_MS = 60_000


def record_startup_latency(function, launched):
    measured_ms = int((time.monotonic() - launched) * 1000)
    if measured_ms > STARTUP_BUDGET_MS:
        print(
            f"LATENCY-BUDGET-EXCEEDED (non-blocking) "
            f"test=test-core-startup-recovery:{function} metric=startup_ready_ms "
            f"measured_ms={measured_ms} budget_ms={STARTUP_BUDGET_MS}",
            file=sys.stderr,
        )


def cleanup_server(server):
    if server.poll() is not None:
        return
    primary_failure = sys.exc_info()[0] is not None
    try:
        stop_server(server)
    except subprocess.TimeoutExpired:
        if not primary_failure:
            raise
        print(
            f"cleanup: server pid={server.pid} did not exit; "
            "preserving the primary test failure",
            file=sys.stderr,
        )


def check_sigterm(server_binary, root, offline_proxy):
    data = root / "sigterm"
    data.mkdir()
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    log_path = data / "core.log"
    launched = time.monotonic()
    with log_path.open("w") as log:
        server = subprocess.Popen(
            [str(server_binary)], cwd=data, env=server_env(data, port, offline_proxy),
            stdout=log, stderr=subprocess.STDOUT, start_new_session=True,
        )
        try:
            deadline = time.monotonic() + STARTUP_DEADLOCK_MS / 1000
            while time.monotonic() < deadline:
                assert server.poll() is None, log_path.read_text()
                try:
                    with urllib.request.urlopen(
                        f"http://127.0.0.1:{port}/health/live", timeout=.2,
                    ) as response:
                        if response.status == 200:
                            break
                except OSError:
                    time.sleep(.05)
            else:
                raise AssertionError(log_path.read_text())
            record_startup_latency("check_sigterm", launched)
            started = time.monotonic()
            server.send_signal(signal.SIGTERM)
            assert server.wait(timeout=26) == 0, log_path.read_text()
            logs = log_path.read_text()
            stages = [
                "received SIGTERM",
                "HTTP connections drained",
                'writer drain',
                "runtime shutdown complete",
            ]
            assert [logs.index(stage) for stage in stages] == sorted(
                logs.index(stage) for stage in stages
            ), logs
            plain = re.sub(r"\x1b\[[0-9;]*m", "", logs)
            assert re.search(r'\bphase="?complete"?\b', plain), logs
            assert not (data / "candle-ingestion/collectors-paused.json").exists()
            preserve_evidence("sigterm-core.log", log_path)
            print(f"actual_server_sigterm=0 elapsed_seconds={time.monotonic() - started:.3f}")
        finally:
            cleanup_server(server)


def check_owner_busy(server_binary, data, root, offline_proxy):
    """A second actual process keeps liveness while admission fails closed."""
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    log_path = root / "owner-busy.log"
    launched = time.monotonic()
    with log_path.open("w") as log:
        server = subprocess.Popen([str(server_binary)], cwd=data,
            env=server_env(data, port, offline_proxy), stdout=log,
            stderr=subprocess.STDOUT, start_new_session=True)
        try:
            deadline = time.monotonic() + STARTUP_DEADLOCK_MS / 1000
            while time.monotonic() < deadline:
                assert server.poll() is None, log_path.read_text()
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/health/ready", timeout=.2) as response:
                        raise AssertionError(f"busy owner returned {response.status}")
                except urllib.error.HTTPError as error:
                    payload = json.load(error)
                    (root / "owner-busy-response.json").write_text(json.dumps(payload, indent=2) + "\n")
                    preserve_evidence("owner-busy-response.json", root / "owner-busy-response.json")
                    assert error.code == 503, payload
                    assert payload["details"]["series_ledger"]["ready"] is False, payload
                    assert "OwnerBusy" in payload["details"]["series_ledger"]["reason"], payload
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/health/live", timeout=.2) as live:
                        assert live.status == 200
                    print("actual_server owner_busy readiness=503 liveness=200 incumbent_lock_preserved=true")
                    record_startup_latency("check_owner_busy", launched)
                    preserve_evidence("owner-busy.log", log_path)
                    break
                except OSError:
                    time.sleep(.05)
            else:
                raise AssertionError(log_path.read_text())
        finally:
            try:
                cleanup_server(server)
            finally:
                preserve_evidence("owner-busy.log", log_path)


def check_rejected_root(server_binary, root, offline_proxy):
    """Actual main must reject the link before creating the configured root."""
    outside = root / "rejected-outside"
    outside.mkdir()
    link = root / "rejected-link"
    link.symlink_to(outside, target_is_directory=True)
    attempted = link / "new-root"
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    log_path = root / "rejected-root.log"
    trace = root / "rejected-root.trace"
    launched = time.monotonic()
    with log_path.open("w") as log:
        server = subprocess.Popen(["strace", "-f", "-y", "-e",
            "trace=openat,mkdir,mkdirat,rename,renameat,unlink,unlinkat",
            "-o", str(trace), str(server_binary)], cwd=root,
            env=server_env(attempted, port, offline_proxy), stdout=log,
            stderr=subprocess.STDOUT, start_new_session=True)
        try:
            deadline = time.monotonic() + STARTUP_DEADLOCK_MS / 1000
            while time.monotonic() < deadline:
                assert server.poll() is None, log_path.read_text()
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/health/ready", timeout=.2) as response:
                        raise AssertionError(f"rejected root returned {response.status}")
                except urllib.error.HTTPError as error:
                    payload = json.load(error)
                    assert error.code == 503, payload
                    assert payload["details"]["series_ledger"]["ready"] is False, payload
                    assert "InvalidPath" in payload["details"]["series_ledger"]["reason"], payload
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/health/live", timeout=.2) as live:
                        assert live.status == 200
                    assert not (outside / "new-root").exists(), list(outside.iterdir())
                    print("actual_server rejected_root readiness=503 liveness=200 outside_new_root=false")
                    record_startup_latency("check_rejected_root", launched)
                    break
                except OSError:
                    time.sleep(.05)
            else:
                raise AssertionError(log_path.read_text())
        finally:
            try:
                cleanup_server(server)
            finally:
                preserve_evidence("rejected-root.log", log_path)
                preserve_evidence("rejected-root.trace", trace)


def check_new_namespace(test_binary, server_binary, root, offline_proxy):
    """Actual main reads ACTIVE/root only: no page/payload/CSV startup scan."""
    fixture_test = "series_ledger_store::tests::m2_caller_startup_fixture_child"
    assert_test_selected(test_binary, fixture_test)
    data = root / "new-reader-data"
    subprocess.run([test_binary, "--exact", fixture_test, "--nocapture"],
                   env={**os.environ, "M2_CALLER_STARTUP_FIXTURE": str(data)}, check=True)
    before = {str(p.relative_to(data)): hashlib.sha256(p.read_bytes()).hexdigest()
              for p in data.rglob("*") if p.is_file()}
    calendar_failure = data / "shared/market-calendar/import/state.json"
    assert not calendar_failure.exists(), "fixture must not preseed a startup failure"
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    runtime_cwd = data / "startup-cwd"
    runtime_cwd.mkdir()
    trace, log_path = root / "new-reader.trace", root / "new-reader.log"
    with log_path.open("w") as log:
        server = subprocess.Popen([
            "strace", "-f", "-y", "-e", "trace=openat", "-o", str(trace), str(server_binary),
        ], cwd=runtime_cwd, env=server_env(Path(".."), port, offline_proxy), stdout=log,
           stderr=subprocess.STDOUT, start_new_session=True)
        try:
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                assert server.poll() is None, log_path.read_text()
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/health/ready", timeout=.2) as response:
                        payload = json.load(response)
                        assert response.status == 200, payload
                        assert payload["series_ledger"] == {"ready": True, "selection": "New", "write": "new", "pending_count": 0, "pending_reasons": {}}, payload
                        break
                except OSError:
                    time.sleep(.05)
            else:
                raise AssertionError(log_path.read_text())
            # A valid New owner still starts the separate P3 calendar import.
            # The unavailable upstream must produce a durable failure and
            # preserve the prior ledger without publishing a current bundle.
            # Runtime-selected write admission also permits the bounded progress
            # split migration; it must publish exactly its four known files.
            deadline = time.monotonic() + 5
            calendar_state = {}
            while time.monotonic() < deadline:
                if calendar_failure.exists():
                    calendar_state = json.loads(calendar_failure.read_text())
                    if calendar_state.get("last_attempt", {}).get("error"):
                        break
                time.sleep(.02)
            assert calendar_failure.exists(), log_path.read_text()
            preserve_evidence("new-reader-calendar-failure.json", calendar_failure)
            assert calendar_state["schema_version"] == 1, calendar_state
            attempt = calendar_state["last_attempt"]
            assert attempt["ok"] is False and isinstance(attempt["error"], str) and attempt["error"].strip(), calendar_state
            assert attempt["at"], calendar_state
            assert calendar_state.get("current") is None, calendar_state
            assert calendar_state.get("last_success_download_at") is None, calendar_state
            downgrades = calendar_state.get("pending_downgrades", {})
            assert isinstance(downgrades, dict), calendar_state
            if "latest_manifest" in calendar_state:
                assert "pending_downgrades" in calendar_state, calendar_state
            for key, scope in downgrades.items():
                assert key == f"{scope['venue']}-{scope['year']}", calendar_state
                assert scope["validity"] != "valid" or scope["included"] is not True, calendar_state
            calendar_ledger = "shared/market-calendar/market-ledger.json"
            assert hashlib.sha256((data / calendar_ledger).read_bytes()).hexdigest() == before[calendar_ledger]
            preserve_evidence("new-reader-calendar-ledger.json", data / calendar_ledger)
            completion_root = data / "candle-store"
            completion_files = {path.name for path in completion_root.glob("_us_progress*")}
            assert completion_files == {
                "_us_progress.json",
                "_us_progress-completions.journal.jsonl",
                "_us_progress-completions.snapshot.backup.json",
                "_us_progress-completions.snapshot.json",
            }, list(completion_root.glob("*"))
            print(f"actual_server physical2 calendar_bootstrap=import_failed previous_bundle=none retained_ledger=true pending_downgrades={len(downgrades)} completion_migration=runtime-new")
            check_owner_busy(server_binary, data, root, offline_proxy)
            logs = log_path.read_text()
            assert AUTO_PROMOTE_DISABLED in logs, logs
            successful = list(successful_readonly_opens(trace.read_text()))
            roots = [line for line in successful if "/metadata/roots>" in line]
            pages = [line for line in successful if "/metadata/pages/" in line and re.search(r'"[^"/]+\.json"', line)]
            payloads = [line for line in successful if "/series/" in line and re.search(r'"[^"/]+\.json"', line)]
            csv = [line for line in successful if re.search(r'"[^" ]+\.csv"', line)]
            assert roots, trace.read_text()
            assert not pages and not payloads and not csv, (pages, payloads, csv)
            for relative, digest in before.items():
                assert hashlib.sha256((data / relative).read_bytes()).hexdigest() == digest, relative
            namespace = "candle-ingestion/series-ledger-v2/"
            after_namespace = {str(p.relative_to(data)): hashlib.sha256(p.read_bytes()).hexdigest()
                               for p in (data / namespace).rglob("*") if p.is_file()}
            assert after_namespace == {p: h for p, h in before.items() if p.startswith(namespace)}
            preserve_evidence("new-reader.trace", trace)
            preserve_evidence("new-reader.log", log_path)
            manifest = root / "new-reader-input-hashes.json"
            manifest.write_text(json.dumps(before, indent=2) + "\n")
            preserve_evidence(manifest.name, manifest)
            print(f"actual_server physical2 configured_root=.. root_opens={len(roots)} page_opens=0 payload_opens=0 csv_opens=0 readiness=200 inherited_bytes_unchanged={len(before)}")
        finally:
            try:
                stop_server(server)
            finally:
                preserve_evidence("new-reader.trace", trace)
                preserve_evidence("new-reader.log", log_path)

def frame(record):
    payload = json.dumps(record, separators=(",", ":")).encode()
    length = len(payload).to_bytes(4, "big")
    return b"NCW2" + length + hashlib.sha256(length + payload).digest() + payload


def main():
    if not shutil.which("strace"):
        raise SystemExit("startup recovery regression requires strace")
    build = subprocess.run(
        ["cargo", "test", "--offline", "--locked", "--no-run", "--message-format=json"],
        cwd=RUST, text=True, stdout=subprocess.PIPE, check=True,
    )
    binary = select_test_binary(build.stdout)
    assert_test_selected(binary)
    with tempfile.TemporaryDirectory(prefix="n7d-startup-regression-") as tmp, socket.socket() as proxy:
        # Hold a loopback port without listening so connects fail immediately.
        # The startup fixture must never depend on a live calendar download.
        proxy.bind(("127.0.0.1", 0))
        offline_proxy = f"http://127.0.0.1:{proxy.getsockname()[1]}"
        root = Path(tmp)
        series = root / "candle-store/krx/D"
        series.mkdir(parents=True)
        body = b"1788220800,100,101,99,100,100\n"
        for index in range(10_000):
            (series / f"{index:06}.csv").write_bytes(body)
        wal = root / "candle-ingestion/wal"
        wal.mkdir(parents=True)
        for referenced in (0, 1, 3):
            for index in range(referenced):
                coordinate = f"candle-store/krx/D/{index:06}.csv"
                name = hashlib.sha256(coordinate.encode()).hexdigest()
                (wal / f"{name}.coordinate").write_text(coordinate)
                (wal / f"{name}.wal").write_bytes(frame({
                    "kind": "PREPARE", "tx_id": f"fixture-{index}",
                    "coordinate": coordinate, "old_sha": None,
                    "new_sha": hashlib.sha256(body).hexdigest(),
                    "proof_ids": [], "temp_name": f"{index:06}.csv.fixture.tmp",
                }))
            trace = root / "trace.log"
            subprocess.run([
                "strace", "-f", "-e", "trace=openat", "-o", str(trace),
                binary, "--exact", RECOVERY_TEST,
            ], env={**os.environ, "N7D_STARTUP_FIXTURE": str(root)},
                stdout=subprocess.DEVNULL, check=True)
            opened = [
                match.group(1) for line in successful_readonly_opens(trace.read_text())
                if (match := re.search(r'"([^"]+\.csv)"', line))
            ]
            expected = {str(series / f"{index:06}.csv") for index in range(referenced)}
            preserve_evidence(f"wal-{referenced}.trace", trace)
            assert set(opened) == expected, (opened, expected)
            # SHA and row validation must use the same single canonical read.
            assert len(opened) == referenced, opened
            print(f"store_csv=10000 wal_coordinates={referenced} "
                  f"distinct_csv_opened={len(set(opened))} "
                  f"readonly_csv_opens={len(opened)} unrelated_csv_opens=0")

        # Exercise the actual main path too: testing recover_all alone would
        # miss a reintroduced timestamp-heal or series scan around that call.
        subprocess.run(["cargo", "build", "--offline", "--locked"], cwd=RUST, check=True)
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        server_trace = root / "server.trace"
        log_path = root / "server.log"
        # Use the artifact just built above, including an isolated validation
        # target directory; a stale default-target binary is not evidence.
        target = Path(os.environ.get("CARGO_TARGET_DIR", str(RUST / "target")))
        if not target.is_absolute():
            target = RUST / target
        server_binary = target / "debug/core-engine-rust"
        check_sigterm(server_binary, root, offline_proxy)
        check_rejected_root(server_binary, root, offline_proxy)
        check_new_namespace(binary, server_binary, root, offline_proxy)
        with log_path.open("w") as log:
            server = subprocess.Popen([
                "strace", "-f", "-e", "trace=openat", "-o", str(server_trace),
                str(server_binary),
            ], cwd=root, env=server_env(root, port, offline_proxy),
                stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
            started = time.monotonic()
            try:
                while time.monotonic() - started < 10:
                    assert server.poll() is None, log_path.read_text()
                    try:
                        with urllib.request.urlopen(
                            f"http://127.0.0.1:{port}/health/ready", timeout=.2,
                        ) as response:
                            ready = response.status == 200
                            payload = json.load(response)
                    except OSError:
                        ready = False
                    if ready and "startup full-store scan skipped" in log_path.read_text():
                        break
                    time.sleep(.05)
                else:
                    raise AssertionError(log_path.read_text())
                logs = log_path.read_text()
                assert AUTO_PROMOTE_DISABLED in logs, logs
                opened = {
                    match.group(1) for line in successful_readonly_opens(server_trace.read_text())
                    if (match := re.search(r'"([^"]+\.csv)"', line))
                }
                preserve_evidence("old-server.trace", server_trace)
                preserve_evidence("old-server.log", log_path)
                assert opened == expected, opened
                print(f"actual_server store_csv=10000 wal_coordinates=3 "
                      f"distinct_csv_opened={len(opened)} readiness=200 "
                      f"elapsed_seconds={time.monotonic() - started:.3f}")
            finally:
                stop_server(server)


if __name__ == "__main__":
    main()
