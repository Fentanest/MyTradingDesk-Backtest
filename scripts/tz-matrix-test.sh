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

# 실패 발췌 — 존·대조군 공통. Rust panic 메시지 본문은 위 `head -8` 에서 잘리고, 그
# 안에 들어 있는 자식 Go 시험 실패 위치(`_test.go:NN: …`)도 따로 남긴다(#47). 대조군만
# 실패했을 때 어느 시험이 깨졌는지 로그에서 사라지던 문제(#90)도 같은 이유다.
print_failure_excerpt() {
	echo "$1" | grep -E "^(---|\s+---) FAIL|^FAIL|panicked at|^E   |assert" | head -8 | sed 's/^/        /'
	echo "$1" | grep -E "_test\.go:[0-9]+:" | head -20 | sed 's/^/        /'
}

# 존별 결과 비교용 실패 시그니처. Go 하위 테스트 실패는 `    --- FAIL: TestX/sub`
# 처럼 들여쓰여 출력되므로 줄 머리 앵커만으로는 잡히지 않았다(#100).
failure_signature() {
	echo "$1" | grep -E "^FAILED|^[[:space:]]*--- FAIL:" | sort | tr '\n' ';'
}

# 실행된 테스트가 0건인데 종료 코드만 0인 경우를 통과로 읽지 않는다. 러너가
# 명시적으로 남기는 0건 마커만 거부하고(지연 기록만 출력하는 목과 구분), Go 의
# `running 0 tests` 는 실제 실행 표시(`test result: ok. N`)가 없을 때만 0건이다.
zero_test_run() {
	if echo "$1" | grep -qE "\[no tests to run\]|collected 0 items|Ran 0 tests"; then
		return 0
	fi
	if echo "$1" | grep -q "running 0 tests" && ! echo "$1" | grep -qE "test result: ok\. [1-9]"; then
		return 0
	fi
	return 1
}

STRICT=0
REQUESTED=()
for arg in "$@"; do
	case "$arg" in
	--strict) STRICT=1 ;;
	--help|-h)
		echo "사용법: scripts/tz-matrix-test.sh [all|SUITE ...] [--strict]"
		exit 0
		;;
	--*)
		echo "알 수 없는 옵션: $arg" >&2
		exit 2
		;;
	*) REQUESTED+=("$arg") ;;
	esac
done

case "${REQUESTED[0]:-}" in
"")    SUITES=("${FAST[@]}") ;;
all)   SUITES=("${FAST[@]}" "${SLOW[@]}") ;;
*)     SUITES=("${REQUESTED[@]}") ;;
esac

echo "타임존 계약 검사 — TZ 를 바꿔도 결과가 같아야 한다"
echo "  대상: ${SUITES[*]}"
echo "  존:   ${ZONES[*]}"
echo

# **판정은 "실패했는가" 가 아니라 "존마다 다른가" 다.**
#
# 네 존에서 **똑같이** 실패하는 스위트는 시간대 문제가 아니다(환경 누출·불안정
# 테스트 등). 종전 로직은 실패 개수만 세어 그런 경우까지 "TZ 에 따라 달라진다" 고
# 판정했다 — 실측으로 걸렸다: context-full 이 네 존 전부 같은 이유로 실패하는데
# 스크립트가 시간대 결함이라고 말했다. 그 오판은 없는 버그를 쫓게 만든다.
fail=0        # 존마다 결과가 갈린 스위트 (= 진짜 시간대 결함)
uniform=0     # 네 존에서 똑같이 실패한 스위트 (= 시간대 무관, 별개 문제)
flaky=0       # 대조군도 흔들린 스위트 (= 비결정적, 시간대 판정 불가)
skip=0
backtester_prepare_bin="${CORE_ENGINE_PREPARE_BIN:-}"
for suite in "${SUITES[@]}"; do
	echo "════ $suite"
	if [ "$suite" = backtester ] && [ -z "$backtester_prepare_bin" ]; then
		core_dir="$ROOT/apps/open-trading-api/core-engine-rust"
		# Cargo test builds a test harness. LEAN preparation needs the host binary.
		if ! (cd "$core_dir" && cargo build --locked --bin core-engine-rust --target-dir "$core_dir/target"); then
			echo "   ⏭  미실행 — 백테스트 프리롤 바이너리 빌드 실패" >&2
			skip=1
			continue
		fi
		# Use this build even if another profile has an older binary.
		backtester_prepare_bin="$core_dir/target/debug/core-engine-rust"
	fi
	suite_results=""
	for tz in "${ZONES[@]}"; do
		# TZ 는 호스트 프로세스와 컨테이너 양쪽에 걸어야 한다(docker 스위트용).
		out=$(TZ="$tz" TZ_MATRIX_ZONE="$tz" run_suite "$suite" 2>&1)
		rc=$?
		# 지연 상한 초과는 비차단 기록이다(사용자 결정 2026-11-04). 통과·실패와
		# 무관하게 그 줄을 그대로 남긴다 — 기록이 검사 로그에서 사라지면 안 된다.
		echo "$out" | grep -F "LATENCY-BUDGET-EXCEEDED" | sed 's/^/        /'
		# **실행 불가를 통과로 읽지 않는다.** 러너가 없거나 수집이 깨지면 아무 검사도
		# 하지 않은 것인데, 침묵을 성공으로 표시하면 "덮었다" 는 착각만 남는다.
		if echo "$out" | grep -qE "No module named (pytest|cargo)|command not found|errors during collection"; then
			skip=1
			printf "   %-20s ⏭  미실행 — 러너/의존 없음(검사 안 됨)\n" "TZ=$tz"
			continue
		fi
		if zero_test_run "$out"; then
			skip=1
			printf "   %-20s ⏭  미실행 — 테스트 0건(검사 안 됨)\n" "TZ=$tz"
			continue
		fi
		# 존별 결과를 모은다 — 실패한 테스트 이름 집합으로 비교해야 "같은 실패" 를
		# 판별할 수 있다(개수만 보면 불안정 테스트에 흔들린다).
		signature=$(failure_signature "$out")
		suite_results="${suite_results}[${rc}:${signature}]"
		if [ $rc -eq 0 ]; then
			printf "   %-20s ✅ 통과\n" "TZ=$tz"
		else
			printf "   %-20s ❌ 실패 (exit %d)\n" "TZ=$tz" "$rc"
			# 실패한 테스트 이름만 추려 보여준다 — 전문은 직접 돌려서 본다.
			print_failure_excerpt "$out"
		fi
	done
	# 네 존 모두 실행 자체가 없었으면(러너 없음·0건) `suite_results` 가 비어 있다.
	# 이를 "네 존에서 똑같이 실패"(uniform)로 읽으면 미실행이 시간대 무관 실패로
	# 둔갑한다. 미실행은 skip 으로 남기고 대조군도 돌리지 않는다.
	if [ -z "$suite_results" ]; then
		echo "   ⟹ 실행된 테스트가 없다(미실행·0건) — 시간대 판정 대상이 아니다."
		echo
		continue
	fi
	# **대조군: 같은 존을 한 번 더 돌린다.**
	#
	# 존마다 결과가 다르다고 바로 "시간대 결함" 이라 판정하면 안 된다 — 스위트 자체가
	# 비결정적이면 존과 무관하게 매 실행이 달라진다. 실측으로 밟았다: context-full 이
	# **같은 UTC 에서** 5 failed → 2 failed 로 갈렸고(망 지연에 흔들리는 budget/timeout
	# 테스트), 그런데도 스크립트는 "시간대 결함" 이라고 말했다. 없는 버그를 쫓게 만든다.
	#
	# 그래서 첫 존을 한 번 더 돌려 **같은 결과가 나오는지** 먼저 본다. 대조군이 흔들리면
	# 그 스위트로는 시간대를 판정할 수 없다.
	control_tz="${ZONES[0]}"
	control_out=$(TZ="$control_tz" TZ_MATRIX_ZONE="$control_tz" run_suite "$suite" 2>&1)
	control_rc=$?
	# 대조군 실행의 기록 줄도 같은 이유로 남긴다.
	echo "$control_out" | grep -F "LATENCY-BUDGET-EXCEEDED" | sed 's/^/        /'
	control_zero=0
	if zero_test_run "$control_out"; then
		# 대조군이 0건이면 판정 근거가 없다 — 통과로도 실패로도 읽지 않는다.
		skip=1
		control_zero=1
		printf "   대조군 TZ=%s ⏭  미실행 — 테스트 0건(검사 안 됨)\n" "$control_tz"
	fi
	control_sig="[${control_rc}:$(failure_signature "$control_out")]"
	first_sig=$(echo "$suite_results" | grep -o '^\[[^]]*\]')
	nondeterministic=0
	if [ "$control_zero" -eq 0 ] && [ -n "$first_sig" ] && [ "$control_sig" != "$first_sig" ]; then
		nondeterministic=1
	fi

	# 대조군 결과가 실패이거나 첫 존 결과와 다르면 그 출력의 실패 발췌도 남긴다 —
	# #90·#47: 네 존 통과 뒤 대조군만 실패했을 때 판정만 남고 어느 시험이 깨졌는지
	# 로그에서 알 수 없었다. 실행 불가(러너·의존 없음)는 실패가 아니므로 제외한다.
	if [ "$control_zero" -eq 0 ] && ! echo "$control_out" | grep -qE "No module named (pytest|cargo)|command not found|errors during collection"; then
		if [ "$control_rc" -ne 0 ]; then
			printf "   대조군 TZ=%s ❌ 실패 (exit %d)\n" "$control_tz" "$control_rc"
			print_failure_excerpt "$control_out"
		elif [ -n "$first_sig" ] && [ "$control_sig" != "$first_sig" ]; then
			printf "   대조군 TZ=%s 🔄 첫 존과 결과가 다름\n" "$control_tz"
			print_failure_excerpt "$control_out"
		fi
	fi

	# 존별 결과가 전부 같은가?
	first=""; differs=0
	for r in $(echo "$suite_results" | grep -o '\[[^]]*\]'); do
		[ -z "$first" ] && first="$r"
		[ "$r" != "$first" ] && differs=1
	done
	case "$suite_results" in
	*"[0:"*) : ;;
	esac
	if [ $differs -eq 1 ] && [ $nondeterministic -eq 1 ]; then
		flaky=1
		echo "   ⟹ 존마다 다르지만 **대조군(같은 존 재실행)도 달랐다** — 스위트가"
		echo "      비결정적이라 시간대를 판정할 수 없다. 시간대 결함으로 읽지 말 것."
	elif [ $differs -eq 1 ]; then
		fail=1
		echo "   ⟹ **존마다 결과가 다르고 대조군은 동일하다 — 시간대 결함이다.**"
	elif echo "$suite_results" | grep -q "\[0:"; then
		: # 전부 통과
	else
		uniform=1
		echo "   ⟹ 네 존에서 **똑같이** 실패 — 시간대 무관(환경·불안정 등 별개 문제)."
	fi
	echo
done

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
