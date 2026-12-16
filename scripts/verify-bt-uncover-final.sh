#!/usr/bin/env bash
# Required BT-UNCOVER gate: backend, operational scripts, and real offline LEAN.
set -euo pipefail
task_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$task_root"
task_python="${BT_UNCOVER_TEST_PYTHON:-$task_root/.venv-tests/bin/python}"
if [[ ! -x "$task_python" ]]; then
  echo 'worktree test Python is missing; run scripts/prepare-test-environment.sh' >&2
  exit 2
fi
task_artifacts="$(mktemp -d /tmp/bt-uncover-final.XXXXXX)"
if [[ "${BT_UNCOVER_KEEP_ARTIFACTS:-0}" != "1" ]]; then
  trap 'rm -rf -- "$task_artifacts"' EXIT
fi
echo "BT_UNCOVER_FINAL_ARTIFACTS=$task_artifacts"
export PYTHONPATH="$task_root/apps/open-trading-api/backtester${PYTHONPATH:+:$PYTHONPATH}"
PYTEST_ADDOPTS='' nice -n 15 "$task_python" -m pytest -q \
  apps/open-trading-api/backtester/tests --junitxml="$task_artifacts/python.xml"
PYTEST_ADDOPTS='' nice -n 15 "$task_python" -m pytest -q \
  scripts/tests --junitxml="$task_artifacts/scripts.xml"
RUN_REAL_LEAN_DEFAULTS=1 R_TEST_LEAN_DEFAULT_OUTPUT="$task_artifacts/lean-defaults.json" \
  PYTEST_ADDOPTS='' nice -n 15 "$task_python" -m pytest -q -s \
  apps/open-trading-api/backtester/tests/lean_defaults_numeric_probe.py \
  --junitxml="$task_artifacts/lean.xml"
RUN_REAL_LEAN_E2E=1 \
  PYTEST_ADDOPTS='' nice -n 15 "$task_python" -m pytest -q -s \
  apps/open-trading-api/backtester/tests/lean_real_run_krus_probe.py \
  --junitxml="$task_artifacts/lean-e2e.xml"
"$task_python" - "$task_artifacts" <<'PY'
import json
import math
from pathlib import Path
import sys
import xml.etree.ElementTree as ET
root = Path(sys.argv[1])
counts = {}
for stage in ('python', 'scripts', 'lean', 'lean-e2e'):
    cases = list(ET.parse(root / f'{stage}.xml').getroot().iter('testcase'))
    assert cases, f'{stage}: no selected tests'
    assert all(case.find('failure') is None and case.find('error') is None for case in cases)
    assert all(case.find('skipped') is None for case in cases), f'{stage}: required tests skipped'
    counts[stage] = len(cases)
assert counts['lean'] == 1 and counts['lean-e2e'] == 1
evidence_path = root / 'lean-defaults.json'
assert evidence_path.is_file(), 'actual LEAN numeric evidence missing'
evidence = json.loads(evidence_path.read_text())
expected = json.loads(Path('apps/open-trading-api/backtester/tests/fixtures/indicator_defaults.json').read_text())
assert len(expected) == len(evidence['pairs']) == 26, 'default pair count'
assert set(evidence['pairs']) == set(expected), 'default indicator set'
assert evidence['exit_code'] == 0 and evidence['seen'] == 780, 'actual LEAN input/result incomplete'
def finite_pair(left, right):
    if isinstance(left, dict) or isinstance(right, dict):
        assert isinstance(left, dict) and isinstance(right, dict) and set(left) == set(right), 'numeric output shape'
        return sum(finite_pair(left[key], right[key]) for key in left)
    assert isinstance(left, (int, float)) and not isinstance(left, bool), 'non-numeric default'
    assert isinstance(right, (int, float)) and not isinstance(right, bool), 'non-numeric explicit'
    assert math.isfinite(left) and math.isfinite(right), 'non-finite output'
    assert abs(left-right) <= 1e-12, 'default/explicit numeric mismatch'
    return 1
observed = {}
for indicator, pair in evidence['pairs'].items():
    assert isinstance(pair, list) and len(pair) == 2, 'numeric pair shape'
    observed[indicator] = finite_pair(*pair)
    assert observed[indicator] > 0, 'empty numeric output'
assert observed == evidence['finite_fields'], 'finite field metadata mismatch'
assert sum(observed.values()) == 38, 'finite field count'

(root / 'required-tests.json').write_text(json.dumps(counts, indent=2) + '\n')
print(f"BT_UNCOVER_FINAL: {sum(counts.values())} passed across 4 required stages; skipped=0; {counts}")
PY
