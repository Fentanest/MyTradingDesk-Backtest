#!/usr/bin/env bash
# Phase-3 S1: the NXT owner publishes an atomic, sanitized diagnostics overlay.
set -euo pipefail

repo_root=$(cd "$(dirname "$0")/../.." && pwd)
tmp_root=$(mktemp -d)
trap 'python3 -c "import shutil, sys; shutil.rmtree(sys.argv[1])" "$tmp_root"' EXIT

mkdir -p "$tmp_root/archive/raw" "$tmp_root/diagnostics"
printf '%s' '{"expected_latest_trading_day":"20260901","source_url":"https://forbidden.invalid/?key=secret","raw_error":"secret"}' > "$tmp_root/archive/_archive.json"
printf '%s' '{}' > "$tmp_root/archive/raw/bt_20260831.json"
printf '%s' '{}' > "$tmp_root/archive/raw/bt_20260901.json"

python3 - "$repo_root" "$tmp_root" <<'PY'
import importlib.util
import json
import os
from pathlib import Path
import sys
from unittest.mock import MagicMock, patch

repo = Path(sys.argv[1])
root = Path(sys.argv[2])
spec = importlib.util.spec_from_file_location(
    "nxt_archive_daily", repo / "scripts" / "nxt-archive-daily.py"
)
module = importlib.util.module_from_spec(spec)
assert spec.loader is not None
spec.loader.exec_module(module)

module.write_status(
    str(root / "diagnostics"),
    str(root / "archive"),
    "waiting",
    last_success_at="2026-09-01T11:40:00+00:00",
    next_run_at="2026-09-02T11:35:00+00:00",
    error_count=0,
)

path = root / "diagnostics" / "status.json"
payload = json.loads(path.read_text(encoding="utf-8"))
assert payload == {
    "schema_version": 1,
    "status": "waiting",
    "updated_at": payload["updated_at"],
    "expected_latest_trading_day": "20260901",
    "latest_archived_trading_day": "20260901",
    "error_count": 0,
    "last_success_at": "2026-09-01T11:40:00+00:00",
    "next_run_at": "2026-09-02T11:35:00+00:00",
}
assert path.stat().st_mode & 0o777 == 0o640
assert not path.with_suffix(".json.tmp").exists()
encoded = path.read_text(encoding="utf-8")
for forbidden in ("source_url", "forbidden.invalid", "raw_error", "secret"):
    assert forbidden not in encoded

# A child can exit before either signal is delivered. The daemon must still reap it.
child = MagicMock()
child.terminate.side_effect = ProcessLookupError
child.kill.side_effect = ProcessLookupError
with patch.object(module, "_child", child), patch.object(module, "_stopping", False):
    module._request_shutdown(module.signal.SIGTERM, None)
    child.terminate.assert_called_once_with()
child.reset_mock()

def enter_child():
    module._request_shutdown(module.signal.SIGTERM, None)
    return child

child.__enter__.side_effect = enter_child
child.wait.side_effect = [module.subprocess.TimeoutExpired("fixture", 5), 0]
with patch.object(module.subprocess, "Popen", return_value=child), \
     patch.object(module, "_run", side_effect=lambda: module.run_step(["fixture"])), \
     patch.object(module, "log") as log:
    assert module.main() == 0
    child.terminate.assert_called_once_with()
    child.kill.assert_called_once_with()
    assert child.wait.call_count == 2
    log.assert_called_with("종료 신호 처리 완료")
print("child exit races: SIGTERM, terminate and kill")
PY

python3 - "$repo_root" "$tmp_root" <<'PY'
import json
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import time

repo, root = map(Path, sys.argv[1:])
script = root / "nxt-archive-daily.py"
shutil.copy2(repo / "scripts" / script.name, script)
(root / "nxt-archive.py").write_text("""
from pathlib import Path
import os
import signal
import sys
import time

def stop(_signum, _frame):
    Path("child-stopped").write_text("SIGTERM")
    sys.exit(0)

signal.signal(signal.SIGTERM, stop)
Path("child-ready.tmp").write_text(str(os.getpid()))
Path("child-ready.tmp").replace("child-ready")
deadline = time.monotonic() + 7
while time.monotonic() < deadline:
    time.sleep(.05)
sys.exit(90)
""")
(root / "nxt-roster-build.py").write_text("""
from pathlib import Path
Path("roster-ran").touch()
""")
status = root / "diagnostics/status.json"
for mode, timeout in (("waiting", 2), ("running", 5)):
    status.unlink(missing_ok=True)
    cmd = [sys.executable, str(script), "--diagnostics-root", str(status.parent),
           "--archive-root", str(root / "archive"), "--candle-root", str(root / "candles")]
    if mode == "running":
        cmd.append("--once")
    with subprocess.Popen(cmd, cwd=root) as daemon:
        try:
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline and daemon.poll() is None:
                if status.exists() and json.loads(status.read_text())["status"] == mode:
                    if mode == "waiting" or (root / "child-ready").exists():
                        break
                time.sleep(.01)
            else:
                raise AssertionError(f"NXT fixture did not enter {mode}")
            start = time.monotonic()
            daemon.send_signal(signal.SIGTERM)
            assert daemon.wait(timeout=timeout) == 0
            print(f"SIGTERM {mode} exit=0 elapsed={time.monotonic() - start:.3f}s")
        finally:
            if daemon.poll() is None:
                daemon.kill()
                daemon.wait(timeout=5)
    assert json.loads(status.read_text())["status"] == mode
    assert not list(root.rglob("*.tmp"))
    if mode == "running":
        assert (root / "child-stopped").read_text() == "SIGTERM"
        assert not Path("/proc", (root / "child-ready").read_text()).exists()
        assert not (root / "roster-ran").exists()
PY
