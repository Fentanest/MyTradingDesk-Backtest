#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MTD_TEST_PYTHON="${MTD_TEST_PYTHON:-${REPO_ROOT}/.venv-tests/bin/python}"

if [[ ! -x "${MTD_TEST_PYTHON}" ]]; then
  echo "검증용 Python을 찾을 수 없습니다: ${MTD_TEST_PYTHON}" >&2
  echo "MTD_TEST_PYTHON으로 pytest가 설치된 Python 경로를 지정하세요." >&2
  exit 2
fi

cd "${REPO_ROOT}"
# 공용 venv의 editable 설치가 다른 체크아웃을 가리켜도 검사 대상 체크아웃의 backtester를 먼저 import한다.
BACKTESTER_DIR="${REPO_ROOT}/apps/open-trading-api/backtester"
export PYTHONPATH="${BACKTESTER_DIR}${PYTHONPATH:+:${PYTHONPATH}}"
"${MTD_TEST_PYTHON}" -m pytest tests/architecture -q

if [[ -z "${CORE_ENGINE_PREPARE_BIN:-}" ]]; then
  core_dir="${REPO_ROOT}/apps/open-trading-api/core-engine-rust"
  (cd "${core_dir}" && cargo build --locked --bin core-engine-rust --target-dir "${core_dir}/target")
  CORE_ENGINE_PREPARE_BIN="${core_dir}/target/debug/core-engine-rust"
fi
CORE_ENGINE_PREPARE_BIN="${CORE_ENGINE_PREPARE_BIN}" \
  "${MTD_TEST_PYTHON}" -m pytest apps/open-trading-api/backtester/tests -q
