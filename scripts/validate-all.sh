#!/usr/bin/env bash
# 저장소 전체 검증의 단일 진입점. 테스트·린트 로직은 여기서 다시 구현하지 않고
# 각 언어 도구와 기존 정본 스크립트를 순서대로 호출한다.
#
# --baseline은 Phase 1용이라 FAST TZ 행렬과 호스트 계약 테스트만 실행한다. 컨테이너
# 전체 Python 스위트를 호스트 의존성으로 흉내 내는 방식은 환경 계약을 바꾸므로 기각했고,
# --full에서 현재 tz-matrix의 전체 스위트를 strict 판정으로 호출한다.
# Go/TypeScript 경로는 동적 탐색하지 않고 정본 모듈 허용목록으로 고정해 새 패키지가
# 검증 없이 조용히 편입되는 일을 막는다. Track 9 생성물은 baseline 대상이 아니며,
# 전체 재생성 뒤 파일 단위 명시 허용목록의 diff가 언제나 0이어야 한다. Track D는
# 완료 repair 집중 회귀 9종을 offline archive로 옮긴 뒤, Phase-3 NXT 상태
# 원자-write 계약을 더했다. 현역 shell 계약은 아래 이름 목록과 디렉터리를
# 대조하므로 시험을 추가하거나 제거할 때 목록도 함께 갱신한다.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
if [[ -f "${SCRIPT_DIR}/lib/validate-common.sh" ]]; then
  # shellcheck source=lib/validate-common.sh
  source "${SCRIPT_DIR}/lib/validate-common.sh"
else
  prune_old_tz_evidence() {
    local base="$1" entry name
    [[ -d "${base}" && ! -L "${base}" ]] || return 0
    while IFS= read -r entry; do
      name="${entry##*/}"
      [[ -d "${entry}" && ! -L "${entry}" ]] || continue
      [[ "${name}" =~ ^[0-9]{8}T[0-9]{6}Z$ ]] || continue
      rm -rf -- "${entry}"
    done < <(find "${base}" -mindepth 1 -maxdepth 1 -type d -mtime +14 -print 2>/dev/null)
  }
  mtd_validate_init_cache() {
    validation_tmp="$(mktemp -d "${TMPDIR:-/tmp}/validate-all.XXXXXX")"
    trap 'rm -rf "${validation_tmp}"' EXIT
    validation_go_cache="${MTD_GO_CACHE:-${validation_tmp}/go-build}"
    mkdir -p "${validation_go_cache}"
    export GOCACHE="${validation_go_cache}"
  }
  run_step() { local label="$1"; shift; echo; echo "════ ${label}"; "$@"; }
  run_in_dir() { local label="$1" directory="$2"; shift 2; echo; echo "════ ${label}"; (cd "${ROOT}/${directory}" && "$@"); }
fi
TEST_PYTHON="${MTD_TEST_PYTHON:-${ROOT}/.venv-tests/bin/python}"
BASELINE_MANIFEST="${ROOT}/scripts/validation-warning-baseline.json"

usage() {
  echo "사용법: scripts/validate-all.sh --baseline|--full"
  echo "  --baseline  FAST TZ + 호스트 계약 + 코드별 경고 기준선 (Phase 1)"
  echo "  --full      all --strict TZ + 호스트 계약 + 코드별 경고 기준선"
}

if [[ $# -ne 1 ]]; then
  usage >&2
  exit 2
fi
case "$1" in
  --baseline) validation_mode="baseline" ;;
  --full) validation_mode="full" ;;
  --help|-h) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac

if [[ ! -x "${TEST_PYTHON}" ]]; then
  echo "검증용 Python을 찾을 수 없습니다: ${TEST_PYTHON}" >&2
  exit 2
fi
for required_tool in cargo go npm; do
  if ! command -v "${required_tool}" >/dev/null 2>&1; then
    echo "필수 도구를 찾을 수 없습니다: ${required_tool}" >&2
    exit 2
  fi
done
if [[ "${validation_mode}" == "full" ]] && ! command -v docker >/dev/null 2>&1; then
  echo "--full에 필요한 docker를 찾을 수 없습니다" >&2
  exit 2
fi

mtd_validate_init_cache

run_step "저장소 계약 정본" env MTD_TEST_PYTHON="${TEST_PYTHON}" \
  "${ROOT}/scripts/verify-repository-contracts.sh"

run_step "N18 주문 전송 경계·이미지 정책" \
  "${TEST_PYTHON}" "${ROOT}/scripts/check-n18-order-boundaries.py"

run_step "브로커 API 명세 인덱스" \
  "${TEST_PYTHON}" "${ROOT}/scripts/verify-api-spec-index.py" --check

run_step "캔들스토어 무결성 (전 자산군 재귀)" \
  "${TEST_PYTHON}" "${ROOT}/scripts/scan-candle-integrity.py" \
  --root "${ROOT}/data/candle-store" --quiet

run_step "Track 6 env 계약" \
  "${TEST_PYTHON}" "${ROOT}/scripts/verify-env-contracts.py" --check

run_step "Track 9 생성물 드리프트" \
  "${TEST_PYTHON}" "${ROOT}/scripts/check-generated-drift.py"

run_step "전략 schema 미러 드리프트" \
  "${TEST_PYTHON}" "${ROOT}/scripts/sync-strategy-schema.py" --check

# 호스트에서 도는 Python 스위트. scripts/tests/test_*.py 는 tz-matrix 의
# nxt-calendar 스위트가 이미 실행하는 test_nxt_calendar.py 를 포함하므로, 아래
# 명시 허용목록과 발견된 파일을 대조해 새 시험이 조용히 빠지지 않게 한다.
script_python_tests=(
  test_check_public_push.py
  test_core_startup_recovery.py
  test_ls_minute_request_inputs.py
  test_market_calendar_import.py
  test_mtd_common.py
  test_n14_r13_replay.py
  test_nxt_archive_ua.py
  test_official_calendar_c2.py
  test_u10_health_sampler.py
  test_u10_prep.py
  test_u10_tool_f1.py
  test_u10_tool_f2.py
  test_u10_tool_f3.py
  test_u10_tool_f4.py
  test_u10_tool_f5.py
)
tz_matrix_python_tests=(
  test_nxt_calendar.py
)
discovered_script_python_tests=("${ROOT}"/scripts/tests/test_*.py)
if ! diff -u --label "등록된 python test" --label "발견된 python test" \
  <(printf '%s\n' "${script_python_tests[@]}" "${tz_matrix_python_tests[@]}" | LC_ALL=C sort) \
  <(printf '%s\n' "${discovered_script_python_tests[@]##*/}" | LC_ALL=C sort) >&2; then
  echo "python test 정본과 scripts/tests의 파일 목록이 다릅니다" >&2
  exit 2
fi
for script_python_test in "${script_python_tests[@]}"; do
  # test_official_calendar_c2.py(약 52초)는 --full 에서 반드시 실행한다.
  if [[ "${validation_mode}" == "full" || "${script_python_test}" != test_official_calendar_c2.py ]]; then
    run_step "python test: scripts/tests/${script_python_test}" \
      "${TEST_PYTHON}" -m pytest -q "${ROOT}/scripts/tests/${script_python_test}"
  fi
done

host_python_tests=(
  tests/test_egress_bootstrap_no_docker.py
  tests/test_egress_policy_order.py
  tests/agent_ops/test_agent_ops.py
  scripts/m1-ledger-bench/test_m1_bench.py
)
for host_python_test in "${host_python_tests[@]}"; do
  run_step "python test: ${host_python_test}" \
    "${TEST_PYTHON}" -m pytest -q "${ROOT}/${host_python_test}"
done

WTS_ROOT="${MTD_WTS_ROOT:-}"
wts_drift_args=()
if [[ -z "${WTS_ROOT}" ]]; then
  # 연결된 worktree에서도 BT 본저장소 옆의 WTS를 찾는다.
  git_common_dir="$(git -C "${ROOT}" rev-parse --path-format=absolute --git-common-dir)"
  WTS_ROOT="${git_common_dir%/*}/../mytradingdesk"
  # 자동 탐색한 기본 폴더는 고정 HEAD일 수 있어 origin/main 기준으로 대조한다.
  if git -C "${WTS_ROOT}" rev-parse --verify origin/main >/dev/null 2>&1; then
    wts_drift_args=(--ref origin/main)
  fi
fi
if [[ -d "${WTS_ROOT}/apps/open-trading-api/frontend-shared" ]]; then
  run_step "frontend-shared cross-repo drift" \
    bash "${ROOT}/apps/open-trading-api/scripts/check-frontend-shared-drift.sh" "${WTS_ROOT}" ${wts_drift_args[@]+"${wts_drift_args[@]}"}
else
  echo "⏭️ frontend-shared cross-repo drift: 형제 WTS 경로 없음 — 건너뜀"
fi
if [[ -f "${WTS_ROOT}/apps/open-trading-api/contracts/ls-coordinator-shared-contract.json" ]]; then
  run_step "ls-coordinator-shared-contract cross-repo drift" \
    bash "${ROOT}/apps/open-trading-api/scripts/check-ls-coordinator-contract-drift.sh" "${WTS_ROOT}"
else
  echo "⏭️ ls-coordinator-shared-contract cross-repo drift: 형제 WTS 계약 파일 없음 — 건너뜀"
fi
if [[ -d "${WTS_ROOT}" ]]; then
  run_step "cross-repo parity (svckit/Rust/shared scripts)" \
    bash "${ROOT}/scripts/check-cross-repo-parity.sh" "${WTS_ROOT}" ${wts_drift_args[@]+"${wts_drift_args[@]}"}
else
  echo "⏭️ cross-repo parity: 형제 WTS 경로 없음 — 건너뜀"
fi

if [[ "${validation_mode}" == "baseline" ]]; then
  run_step "시간대 행렬 (FAST, 기존 기본 판정)" \
    env MTD_TEST_PYTHON="${TEST_PYTHON}" R_TEST_PYTHON="${TEST_PYTHON}" \
    bash "${ROOT}/scripts/tz-matrix-test.sh"
else
  run_step "시간대 행렬 (전체 strict)" \
    env MTD_TEST_PYTHON="${TEST_PYTHON}" R_TEST_PYTHON="${TEST_PYTHON}" \
    bash "${ROOT}/scripts/tz-matrix-test.sh" all --strict
fi

shell_tests=(
  frontend-shared-drift.test.sh
  ls-coordinator-contract-drift.test.sh
  monitor-candle-store-quality.test.sh
  nxt-archive-status.test.sh
  runtime-entrypoint-templates.test.sh
)
discovered_shell_tests=("${ROOT}"/scripts/tests/*.test.sh)
if ! diff -u --label "등록된 shell test" --label "발견된 shell test" \
  <(printf '%s\n' "${shell_tests[@]}" | LC_ALL=C sort) \
  <(printf '%s\n' "${discovered_shell_tests[@]##*/}" | LC_ALL=C sort) >&2; then
  echo "shell test 정본과 scripts/tests의 파일 목록이 다릅니다" >&2
  exit 2
fi
for shell_test in "${shell_tests[@]}"; do
  run_step "shell test: ${shell_test}" bash "${ROOT}/scripts/tests/${shell_test}"
done

run_in_dir "Rust tests" apps/open-trading-api/core-engine-rust \
  env R_TEST_PYTHON="${TEST_PYTHON}" cargo test
run_step "P0 startup O(WAL) actual CSV opens" \
  "${TEST_PYTHON}" "${ROOT}/scripts/test-core-startup-recovery.py"
echo
echo "════ Rust clippy warning baseline"
if ! (cd "${ROOT}/apps/open-trading-api/core-engine-rust" && \
  cargo clippy --message-format=json > "${validation_tmp}/cargo-clippy.jsonl"); then
  echo "cargo clippy 실행 실패" >&2
  exit 1
fi
"${TEST_PYTHON}" "${ROOT}/scripts/check-validation-warning-baseline.py" \
  --manifest "${BASELINE_MANIFEST}" --tool cargo-clippy \
  --input "${validation_tmp}/cargo-clippy.jsonl"

go_modules=(
  apps/open-trading-api/api-gateway-go
  apps/open-trading-api/ls-coordinator
)
for go_module in "${go_modules[@]}"; do
  run_in_dir "Go tests: ${go_module}" "${go_module}" go test ./...
done

ruff_upi_packages=(
  apps/open-trading-api
)
for ruff_upi_package in "${ruff_upi_packages[@]}"; do
  echo
  echo "════ Ruff UP/I violation baseline: ${ruff_upi_package}"
  ruff_upi_output="${validation_tmp}/ruff-upi-${ruff_upi_package//\//_}.json"
  set +e
  (cd "${ROOT}/${ruff_upi_package}" && \
    "${TEST_PYTHON}" -m ruff check . --select UP,I --output-format=json \
      > "${ruff_upi_output}")
  ruff_upi_status=$?
  set -e
  if [[ ${ruff_upi_status} -gt 1 ]]; then
    echo "ruff --select UP,I 실행 실패 (${ruff_upi_package}): exit ${ruff_upi_status}" >&2
    exit "${ruff_upi_status}"
  fi
  "${TEST_PYTHON}" "${ROOT}/scripts/check-validation-warning-baseline.py" \
    --manifest "${BASELINE_MANIFEST}" --tool ruff-upi \
    --package "${ruff_upi_package}" --source-root "${ROOT}/${ruff_upi_package}" \
    --input "${ruff_upi_output}" --check
done

typescript_packages=(
  apps/open-trading-api/backtester/frontend
  apps/open-trading-api/frontend-shared
)
for typescript_package in "${typescript_packages[@]}"; do
  typescript_bin="${ROOT}/${typescript_package}/node_modules/.bin/tsc"
  if [[ ! -x "${typescript_bin}" ]]; then
    echo "TypeScript compiler가 없습니다: ${typescript_bin} (해당 패키지에서 npm ci 필요)" >&2
    exit 2
  fi
  run_in_dir "TypeScript: ${typescript_package}" "${typescript_package}" \
    "${typescript_bin}" --noEmit
done

playwright_bin="${ROOT}/tests/e2e/node_modules/.bin/playwright"
if [[ ! -x "${playwright_bin}" ]]; then
  echo "Playwright runner가 없습니다: ${playwright_bin} (tests/e2e에서 npm ci 필요)" >&2
  exit 2
fi
run_in_dir "TypeScript: tests/e2e test discovery" tests/e2e npm run test -- --list
run_in_dir "backtester frontend tests" \
  apps/open-trading-api/backtester/frontend npm run test

echo
echo "✅ validate-all ${validation_mode}: 모든 검증 통과"
