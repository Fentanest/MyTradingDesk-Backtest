#!/usr/bin/env bash
#
# apps/open-trading-api/scripts/check-ls-coordinator-contract-drift.sh 의
# 동작 계약 시험. 두 저장소(WTS·BT)의 계약 JSON 이 바이트 단위로 같아야
# 한다는 2-2 교차 계약 드리프트 검사의 통과·불일치·건너뜀·사용법 오류를
# mktemp 격리 디렉터리 안에서만 확인한다.
#
# 실행: bash scripts/tests/ls-coordinator-contract-drift.test.sh
#
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# shellcheck source=lib/test-assert.sh
source "${REPO_ROOT}/scripts/tests/lib/test-assert.sh"
SCRIPT="${REPO_ROOT}/apps/open-trading-api/scripts/check-ls-coordinator-contract-drift.sh"
LOCAL_CONTRACT="${REPO_ROOT}/apps/open-trading-api/contracts/ls-coordinator-shared-contract.json"

if [[ ! -f "$SCRIPT" ]]; then
  echo "check-ls-coordinator-contract-drift.sh 를 찾을 수 없습니다: ${SCRIPT}" >&2
  exit 2
fi
if [[ ! -f "$LOCAL_CONTRACT" ]]; then
  echo "정본 계약 JSON 을 찾을 수 없습니다: ${LOCAL_CONTRACT}" >&2
  exit 2
fi

TMPROOT="$(mktemp -d "${TMPDIR:-/tmp}/ls-contract-drift.XXXXXX")"
trap 'rm -rf "$TMPROOT"' EXIT

run_script() {
  local out rc
  if out="$(bash "$SCRIPT" "$@" 2>&1)"; then rc=0; else rc=$?; fi
  RUN_OUT="$out"
  RUN_RC="$rc"
}

sibling_rel="apps/open-trading-api/contracts/ls-coordinator-shared-contract.json"

# 1. 동일 내용 형제 파일 → 통과.
same="${TMPROOT}/same"
mkdir -p "${same}/$(dirname "$sibling_rel")"
cp "$LOCAL_CONTRACT" "${same}/${sibling_rel}"
run_script "$same"
if [[ "$RUN_RC" -eq 0 && "$RUN_OUT" == *"byte-for-byte match"* ]]; then
  pass "동일 계약은 byte-for-byte match 로 통과"
else
  fail "동일 계약이 통과하지 않음" "rc=${RUN_RC} out=${RUN_OUT}"
fi

# 2. 1바이트 변조 형제 파일 → 드리프트 실패.
corrupt="${TMPROOT}/corrupt"
mkdir -p "${corrupt}/$(dirname "$sibling_rel")"
cp "$LOCAL_CONTRACT" "${corrupt}/${sibling_rel}"
printf 'x' | dd of="${corrupt}/${sibling_rel}" bs=1 seek=10 conv=notrunc status=none
run_script "$corrupt"
if [[ "$RUN_RC" -eq 1 && "$RUN_OUT" == *"drift"* ]]; then
  pass "1바이트 변조는 drift(exit 1)로 실패"
else
  fail "1바이트 변조가 drift 로 실패하지 않음" "rc=${RUN_RC} out=${RUN_OUT}"
fi

# 3. 형제 계약 파일 부재(단독 포크) → 건너뜀 통과.
absent="${TMPROOT}/absent"
mkdir -p "$absent"
run_script "$absent"
if [[ "$RUN_RC" -eq 0 && "$RUN_OUT" == *"건너뜀"* ]]; then
  pass "형제 계약 파일 부재는 건너뜀(exit 0)"
else
  fail "형제 계약 파일 부재를 건너뛰지 않음" "rc=${RUN_RC} out=${RUN_OUT}"
fi

# 3b. 형제 저장소 경로 자체가 없음(단독 포크) → 건너뜀 통과.
run_script "${TMPROOT}/nonexistent-sibling"
if [[ "$RUN_RC" -eq 0 && "$RUN_OUT" == *"건너뜀"* ]]; then
  pass "형제 저장소 경로 부재도 건너뜀(exit 0)"
else
  fail "형제 저장소 경로 부재를 건너뛰지 않음" "rc=${RUN_RC} out=${RUN_OUT}"
fi

# 4. 인자 누락/초과 → 사용법 오류(exit 2).
run_script
if [[ "$RUN_RC" -eq 2 ]]; then
  pass "인자 누락은 사용법 오류(exit 2)"
else
  fail "인자 누락이 exit 2 가 아님" "rc=${RUN_RC} out=${RUN_OUT}"
fi
run_script "$same" extra
if [[ "$RUN_RC" -eq 2 ]]; then
  pass "인자 초과는 사용법 오류(exit 2)"
else
  fail "인자 초과가 exit 2 가 아님" "rc=${RUN_RC} out=${RUN_OUT}"
fi

assert_summary
