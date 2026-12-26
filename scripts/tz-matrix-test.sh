#!/usr/bin/env bash
# 시간대 계약 검사 — **컨테이너 `TZ` 를 바꿔도 결과가 같아야 한다.**
#
# ## 계약
#
# 이 저장소의 시간대 규약은 "존을 코드에 명시한다" 이다. `TZ` 환경변수는 **로그 표시
# 전용**이고 저장값·판정·비교에는 영향을 주지 않는다. 이 스크립트는 그 계약을 기계가
# 검사하게 만든다 — 여러 `TZ` 로 같은 테스트를 돌려 **전부 같은 결과**가 나와야 한다.
#
# ## 왜 필요한가 (사람 grep 은 실제로 틀렸다)
#
# 2026-08-19 감사에서 나는 `time.Local` 만 grep 하고 api-gateway 를 "시간대 무관" 으로
# 분류했는데 틀렸다. `time.Now().Format("20060102")` 같은 코드는 **grep 에 안 걸린다** —
# `time.Now()` 가 돌려주는 Time 이 `time.Local` 을 품기 때문에 달력값을 뽑는 순간
# TZ 에 의존하는데, 소스에는 `Local` 이라는 글자가 없다. 실제로 그 서비스에는 브로커
# 주문·조회에 쓰는 거래일 생성이 7곳 있었다.
#
# 그래서 판정을 사람 눈에서 **테스트로 옮긴다.**
#
# ## 타임존 선택 근거
#
#   UTC                  기준선(운영 컨테이너 다수가 이 값)
#   Asia/Seoul           운영 기본값. 이것만 통과하는 것은 증거가 아니다
#   America/New_York     미장 축. DST 가 있어 고정 오프셋 가정을 깬다
#   Pacific/Kiritimati   UTC+14. **KST/UTC 만 보면 부호가 같은 오류를 놓친다** —
#                        KST(+9) 와 UTC(0) 사이에서만 재면 "+ 방향으로 밀리는 버그" 를
#                        발견해도 크기를 오판하고, KST 를 넘어서는 오차는 아예 못 본다
#
# ## 쓰는 법
#
#     scripts/tz-matrix-test.sh              # 기본(빠른 것: go 3종)
#     scripts/tz-matrix-test.sh gateway         # 특정 스위트만
#     scripts/tz-matrix-test.sh all          # rust/python 포함(느림)
#     scripts/tz-matrix-test.sh all --strict # 미실행·균일 실패·flaky도 실패
#
# 기본 판정은 기존 계약대로 TZ별 차이만 nonzero다. `--strict`는 최종 게이트용으로,
# 시간대 결함뿐 아니라 flaky·균일 실패·미실행도 검증 미완료로 보고 nonzero를 반환한다.
# 실패하면 그 스위트를 그 `TZ` 로 직접 돌려 어느 테스트인지 본다.

set -uo pipefail

# 저장소 루트를 **경로가 아니라 git 으로** 잡는다.
#
# 종전에는 `cd "$(dirname "$0")/.."` 였는데, 스크립트를 다른 곳으로 복사해 돌리면
# 그 복사본의 상위를 루트로 잡아 **모든 스위트가 조용히 실패**한다(실측으로 밟았다 —
# 실행 중인 스크립트를 편집하면 bash 가 깨지므로 사본을 만들어 돌렸다가, 이번엔
# 루트가 어긋나 "네 존 전부 실패" 라는 가짜 결과를 얻었다). 두 오염 다 측정이 아니라
# 나를 잰 것이다.
# 사본을 돌릴 일이 있다(실행 중 편집 금지 때문에). 그때는 루트를 명시한다.
ROOT="${TZ_MATRIX_ROOT:-}"
[ -n "$ROOT" ] || ROOT=$(git -C "$(dirname "$0")" rev-parse --show-toplevel 2>/dev/null) || ROOT=""
if [ -z "$ROOT" ] || [ ! -d "$ROOT/apps" ]; then
	ROOT=$(cd "$(dirname "$0")/.." && pwd)
fi
if [ ! -d "$ROOT/apps" ]; then
	echo "저장소 루트를 못 찾았다: ROOT=$ROOT" >&2
	exit 2
fi
cd "$ROOT"

# 한 러너로 통일한다. 예전에는 nxt-calendar 만 시스템 python3 를 불러, 검증용
# 가상환경(MTD_TEST_PYTHON)이 빠진 채 통과할 수 있었다.
TEST_PYTHON="${MTD_TEST_PYTHON:-$ROOT/.venv-tests/bin/python}"
if [ ! -x "$TEST_PYTHON" ]; then
	TEST_PYTHON=python3
fi

ZONES=(UTC Asia/Seoul America/New_York Pacific/Kiritimati)
# A changed TZ can make Go request build-cache entries that were not present
# during the preceding zone. Codex's workspace-write sandbox exposes the host
# default cache read-only, so use an explicit writable cache instead of
# misclassifying a cache write error as a timezone-dependent test failure.
TZ_MATRIX_GO_CACHE="${TZ_MATRIX_GO_CACHE:-${TMPDIR:-/tmp}/mytradingdesk-tz-matrix-go-cache}"
mkdir -p "$TZ_MATRIX_GO_CACHE"

# suite 이름 → 실행 명령. 새 서비스를 추가할 때 여기에 한 줄 늘린다.
run_suite() {
	case "$1" in
	n17-rust-cache-r1) (cd "$ROOT" && python3 apps/open-trading-api/tools/n17-cache/run-rust-cache.py --r1) ;;
	n15-b1) (cd "$ROOT" && python3 apps/open-trading-api/tools/n15-b1/run.py) ;;
	n160a-production) (cd "$ROOT" && python3 apps/open-trading-api/tools/n160a-preparation/run-production.py) ;;
	gateway)   (cd "$ROOT/apps/open-trading-api/api-gateway-go"  && GOCACHE="$TZ_MATRIX_GO_CACHE" go test -count=1 ./... ) ;;
	engine)    (cd "$ROOT/apps/open-trading-api/core-engine-rust" && R_TEST_PYTHON="${R_TEST_PYTHON:-${MTD_TEST_PYTHON:-$ROOT/.venv-tests/bin/python}}" cargo test -q ) ;;
	# BT #72: the structural ingestion guards must produce identical results in
	# every zone. Only this module runs, so the matrix stays cheap.
	ingestion-guards) (cd "$ROOT/apps/open-trading-api/core-engine-rust" && cargo test --offline --locked --bin core-engine-rust -- ingestion_regression_guards_tests:: --test-threads=4 ) ;;
	# LEAN chart epoch labels must be rendered in the market zone, never the
	# host/container zone.  These tests cover KRX equity and per-symbol curves.
	backtester) (cd "$ROOT" && CORE_ENGINE_PREPARE_BIN="$backtester_prepare_bin" \
	    PYTHONPATH="$ROOT/apps/open-trading-api/backtester${PYTHONPATH:+:$PYTHONPATH}" \
	    "${MTD_TEST_PYTHON:-$ROOT/.venv-tests/bin/python}" -m pytest -q \
	    apps/open-trading-api/backtester/tests/test_lean_service_intraday_equity_curve.py \
	    apps/open-trading-api/backtester/tests/test_lean_service_intraday_symbol_curve.py ) ;;
	nxt-calendar) (cd "$ROOT" && "$TEST_PYTHON" -m unittest discover -s "$ROOT/scripts/tests" -p "test_nxt_calendar.py") ;;
	*) echo "unknown suite: $1" >&2; return 2 ;;
	esac
}

FAST=(gateway backtester nxt-calendar)
SLOW=(engine)

# 백테스트 LEAN 준비는 호스트 바이너리가 필요하다 — suite 시작 전 한 번만 빌드한다.
backtester_prepare_bin="${CORE_ENGINE_PREPARE_BIN:-}"
tz_matrix_before_suite() {
	if [ "$1" != backtester ] || [ -n "$backtester_prepare_bin" ]; then
		return 0
	fi
	core_dir="$ROOT/apps/open-trading-api/core-engine-rust"
	# Cargo test builds a test harness. LEAN preparation needs the host binary.
	if ! (cd "$core_dir" && cargo build --locked --bin core-engine-rust --target-dir "$core_dir/target"); then
		echo "   ⏭  미실행 — 백테스트 프리롤 바이너리 빌드 실패" >&2
		return 1
	fi
	# Use this build even if another profile has an older binary.
	backtester_prepare_bin="$core_dir/target/debug/core-engine-rust"
	return 0
}

TZ_MATRIX_REDIS_SUITES=""
TZ_MATRIX_SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/tz-matrix-core.sh
source "${TZ_MATRIX_SCRIPT_DIR}/lib/tz-matrix-core.sh"

tz_matrix_main "$@"

if [ $fail -ne 0 ]; then
	echo "❌ **시간대 결함**: 존마다 결과가 달라지는 스위트가 있다 — 존을 코드에 명시하지 않았다"
	echo "   재현: cd <서비스> && TZ=<존> <테스트 명령>"
elif [ $flaky -ne 0 ]; then
	echo "⚠️  **판정 불가**: 대조군(같은 존 재실행)도 흔들리는 스위트가 있다 — 그 스위트는"
	echo "   비결정적이라 시간대 결함 여부를 말할 수 없다. 먼저 그 비결정성을 없애야 한다."
elif [ $uniform -ne 0 ]; then
	echo "⚠️  시간대 계약은 유지된다(존마다 결과 동일). 다만 **네 존에서 똑같이 실패하는**"
	echo "   스위트가 있다 — 시간대와 무관한 별개 문제이므로 따로 본다."
elif [ $skip -ne 0 ]; then
	echo "⚠️  돌아간 스위트는 전부 통과했으나 **미실행이 있다** — 그 범위는 검사되지 않았다"
else
	echo "✅ 전 스위트가 모든 TZ 에서 동일하게 통과 — 계약 유지"
fi

if [ $STRICT -ne 0 ] && {
	[ $fail -ne 0 ] || [ $flaky -ne 0 ] || [ $uniform -ne 0 ] || [ $skip -ne 0 ];
}; then
	echo "❌ strict 판정: fail/flaky/uniform/skip 중 하나 이상이 있어 검증이 완결되지 않았다"
	exit 1
fi
exit $fail
