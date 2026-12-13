#!/usr/bin/env bash
# BT #72 출고 게이트 — 실운영 모양 규모 계약과 신규 구조 가드를 한 번에 검증한다.
#
# 각 단계는 0건 실행을 통과로 읽지 않는다. 기존 규모 시험을 다시 쓰지 않고
# 이미 있는 시험 이름만 실행하며, 새 가드는 `ingestion_regression_guards_tests`
# 모듈 하나만 돌린다.
#
# 사용:
#   scripts/verify-ingestion-scale-guards.sh            # 전체(기본)
#   scripts/verify-ingestion-scale-guards.sh --quick    # 규모 6종 건너뛰기
#
# 환경: MTD_TEST_PYTHON (기본 <root>/.venv-tests/bin/python)
set -uo pipefail

ROOT=$(git -C "$(dirname "$0")" rev-parse --show-toplevel 2>/dev/null) || ROOT=""
if [ -z "$ROOT" ] || [ ! -d "$ROOT/apps" ]; then
	ROOT=$(cd "$(dirname "$0")/.." && pwd)
fi
if [ ! -d "$ROOT/apps" ]; then
	echo "저장소 루트를 못 찾았다: ROOT=$ROOT" >&2
	exit 2
fi
cd "$ROOT"

PYTHON="${MTD_TEST_PYTHON:-$ROOT/.venv-tests/bin/python}"
if [ ! -x "$PYTHON" ]; then
	PYTHON=python3
fi

QUICK=0
for arg in "$@"; do
	case "$arg" in
	--quick) QUICK=1 ;;
	--help|-h)
		echo "사용법: scripts/verify-ingestion-scale-guards.sh [--quick]"
		exit 0
		;;
	*)
		echo "알 수 없는 옵션: $arg" >&2
		exit 2
		;;
	esac
done

# 아키텍처 시험은 pytest 로 돈다. 시험용 Python 이 없으면 Rust 빌드·시험을
# 돌리기 전에 원인을 바로 보여 주고 실패한다(조용히 0건·통과로 뭉개지 않는다).
if ! "$PYTHON" -c "import pytest" >/dev/null 2>&1; then
	echo "❌ 시험용 Python 없음 — $PYTHON 에서 pytest 를 실행할 수 없다." >&2
	echo "   해결: MTD_TEST_PYTHON=$ROOT/.venv-tests/bin/python 지정 또는 $ROOT/.venv-tests 준비" >&2
	exit 1
fi

failures=0
declare -a results=()

record() { # name rc executed_count
	local name="$1" rc="$2" count="$3"
	if [ "$rc" -ne 0 ]; then
		results+=("❌ $name (exit $rc)")
		failures=1
	elif [ "$count" -eq 0 ]; then
		results+=("❌ $name (0건 실행 — 검사 안 됨)")
		failures=1
	else
		results+=("✅ $name (${count}건)")
	fi
}

passed_count() { # cargo output → executed test count
	awk '/^test result:/ {for (i=1;i<=NF;i++) if ($i ~ /^passed/) total+=$(i-1)} END {print total+0}'
}

echo "BT #72 수집 회귀 가드 게이트 — quick=$QUICK"
echo

# 1. 아키텍처 가드 (오류 클래스 단일 출처 · 체크포인트 투영 · main 배선)
out=$("$PYTHON" -m pytest -q tests/architecture/ingestion_regression_guards.py 2>&1)
rc=$?
echo "$out" | tail -20
count=$(echo "$out" | grep -oE '[0-9]+ passed' | tail -1 | awk '{print $1}')
record "architecture/ingestion_regression_guards.py" "$rc" "${count:-0}"
echo

# 2. 기존 실운영 규모 계약 시험 — 이름만 재사용한다.
if [ "$QUICK" -eq 0 ]; then
	for test_name in \
		bt60_n4_index_scale_12407_symbols_over_12305_records \
		twelve_thousand_retries_ledger_scales_and_stays_readable \
		bt110_live_scale_three_owners_warmup_and_stale_refresh_fit_under_cache_cap \
		bt28_2b_full_market_rows_are_compact_and_page_is_fast \
		l9_realistic_scale_us_summary_reuses_read_view_and_receipt_cache \
		l9_concurrent_us_kr_writes_and_summary_polling_zero_busy_errors; do
		out=$(cd "$ROOT/apps/open-trading-api/core-engine-rust" &&
			TZ=Asia/Seoul cargo test --offline --locked --bin core-engine-rust \
				-- "$test_name" --test-threads=4 2>&1)
		rc=$?
		echo "$out" | grep -E "^(running|test result:|error|warning: unused)" | head -5
		count=$(echo "$out" | passed_count)
		record "$test_name" "$rc" "$count"
	done
	echo
fi

# 3. 신규 BT #72 Rust 가드 (WF-1 메타페이지 · Tokio 하트비트 · 빈 스토어/일시정지 · TZ 경계)
out=$(cd "$ROOT/apps/open-trading-api/core-engine-rust" &&
	TZ=Asia/Seoul cargo test --offline --locked --bin core-engine-rust \
		-- ingestion_regression_guards_tests:: --test-threads=4 2>&1)
rc=$?
echo "$out" | grep -E "^(running|test result:|test .* FAILED|error)" | head -20
count=$(echo "$out" | passed_count)
record "ingestion_regression_guards_tests" "$rc" "$count"
echo

# 4. TZ 행렬 (4개 존에서 동일 결과, 미실행·flaky는 strict 실패)
out=$(bash "$ROOT/scripts/tz-matrix-test.sh" ingestion-guards --strict 2>&1)
rc=$?
echo "$out" | tail -15
count=$(echo "$out" | grep -c "✅ 통과")
record "tz-matrix ingestion-guards --strict" "$rc" "$count"
echo

echo "──── 결과"
printf '%s\n' "${results[@]}"
if [ "$failures" -ne 0 ]; then
	echo "❌ 출고 게이트 실패 — 위 항목을 확인한다."
	exit 1
fi
echo "✅ 출고 게이트 통과 — 모든 단계가 0건이 아니며 exit 0 이다."
