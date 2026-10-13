#!/usr/bin/env bash
# Phase-3 S1: the NXT owner publishes an atomic, sanitized diagnostics overlay.
set -euo pipefail

repo_root=$(cd "$(dirname "$0")/../.." && pwd)
tmp_root=$(mktemp -d)
trap 'rm -rf "$tmp_root"' EXIT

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
PY
