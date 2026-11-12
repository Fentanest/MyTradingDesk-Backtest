#!/usr/bin/env bash
# Required BT-UNCOVER candidate gate: default regressions AND real offline LEAN.
set -euo pipefail
task_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$task_root"
task_python="${BT_UNCOVER_TEST_PYTHON:-$task_root/.venv-tests/bin/python}"
if [[ ! -x "$task_python" ]]; then
  echo 'worktree test Python is missing; run scripts/prepare-test-environment.sh' >&2
  exit 2
fi
task_artifacts="$(mktemp -d /tmp/bt-uncover-final.XXXXXX)"
echo "BT_UNCOVER_FINAL_ARTIFACTS=$task_artifacts"
export PYTHONPATH="$task_root/apps/open-trading-api/backtester${PYTHONPATH:+:$PYTHONPATH}"
PYTEST_ADDOPTS='' nice -n 15 "$task_python" -m pytest -q \
  apps/open-trading-api/backtester/tests --junitxml="$task_artifacts/python.xml"
RUN_REAL_LEAN_DEFAULTS=1 R_TEST_LEAN_DEFAULT_OUTPUT="$task_artifacts/lean-defaults.json" \
  PYTEST_ADDOPTS='' nice -n 15 "$task_python" -m pytest -q -s \
  apps/open-trading-api/backtester/tests/lean_defaults_numeric_probe.py \
  --junitxml="$task_artifacts/lean.xml"
"$task_python" - "$task_artifacts" <<'PY'
import json
from pathlib import Path
import sys
import xml.etree.ElementTree as ET
root = Path(sys.argv[1])
counts = {}
for stage in ('python', 'lean'):
    cases = list(ET.parse(root / f'{stage}.xml').getroot().iter('testcase'))
    assert cases, f'{stage}: no selected tests'
    assert all(case.find('failure') is None and case.find('error') is None for case in cases)
    assert all(case.find('skipped') is None for case in cases), f'{stage}: required tests skipped'
    counts[stage] = len(cases)
assert counts['lean'] == 1
assert (root / 'lean-defaults.json').is_file(), 'actual LEAN numeric evidence missing'
(root / 'required-tests.json').write_text(json.dumps(counts, indent=2) + '\n')
print(f"BT_UNCOVER_FINAL: {sum(counts.values())} passed across 2 required stages; skipped=0; {counts}")
PY
