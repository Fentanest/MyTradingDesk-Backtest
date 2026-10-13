#!/usr/bin/env bash
# worktree 로컬 환경을 재사용하고 현재 backtester를 editable 설치한다.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
python3 -m venv "${REPO_ROOT}/.venv-tests"
"${REPO_ROOT}/.venv-tests/bin/python" -m pip install -e \
  "${REPO_ROOT}/apps/open-trading-api/backtester[dev]"
