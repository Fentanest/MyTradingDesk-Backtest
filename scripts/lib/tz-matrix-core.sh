#!/usr/bin/env bash
# Shared TZ matrix engine: failure signature/census/classification, evidence
# logging, and zone-vs-control judgement.
# Keep this file byte-for-byte identical between WTS and BT.
# The calling tz-matrix-test.sh defines run_suite(), FAST/SLOW, ROOT, CALLER_PWD.

# 존별 결과 비교용 서명: **실패한 시험 이름 집합**만 남긴다.
#
# 실행 시간(`--- FAIL: TestX (0.01s)`, `FAIL<TAB>pkg<TAB>18.5s`)은 존마다 달라지므로
# 지운다 — 남기면 같은 실패가 "존마다 다르다" 로 읽힌다. 러너별 실패 행:
#   go       `--- FAIL: 이름 (시간)`(하위 시험은 들여쓰기), `FAIL<TAB>패키지 ...`
#   rust     `---- 모듈::이름 stdout ----`(-q 에서도 출력된다)
#   pytest   `FAILED 경로::이름[파라미터] - 메시지`, `ERROR ...`(파라미터는 공백이 있어도
#            첫 `]` 까지 보존, 메시지는 버린다)
#   unittest `FAIL: 이름 (모듈.클래스.이름)`, `ERROR: ...`
#   node     `not ok N - 이름`(비TTY TAP)
failure_signature() {
	sed -nE \
		-e 's/^[[:space:]]*--- FAIL: ([^[:space:]]+).*/go:\1/p' \
		-e 's/^FAIL[[:space:]]+([^[:space:]]+).*/go-pkg:\1/p' \
		-e 's/^---- (.+) std(out|err) ----$/rust:\1/p' \
		-e 's/^(FAILED|ERROR) ([^[:space:]]+::[^[:space:][]+(\[[^]]*\])?).*/pytest:\2/p' \
		-e 's/^(FAIL|ERROR): (.+)$/unittest:\2/p' \
		-e 's/^[[:space:]]*not ok [0-9]+ - (.+)$/node:\1/p' |
		sort -u | tr '\n' ';'
}

# Go `-v` 출력의 패키지별 집계. `go test` 는 패키지 출력을 묶어서 찍고 각 묶음은
# `ok|FAIL<TAB>패키지` 로 끝난다. 하위 시험이 있는 상위 시험은 하위가 전부 건너뛰어도
# `--- PASS` 이므로 **말단 시험의 PASS** 만 센다. 출력: `pass <말단 통과 수>` 한 줄과
# 시험은 있었으나 말단 통과·실패가 모두 0 인(전부 건너뛴) 패키지마다 `skip-only <패키지>`.
go_census() {
	awk '
	function flush(pkg,   i, k, passes, fails) {
		passes = 0; fails = 0
		for (i = 1; i <= cnt; i++) {
			if (st[i] == "PASS" && !(nm[i] in parent)) passes++
			if (st[i] == "FAIL") fails++
		}
		total += passes
		if (cnt > 0 && passes == 0 && fails == 0) print "skip-only " pkg
		for (k in parent) delete parent[k]
		cnt = 0
	}
	/^[[:space:]]*--- (PASS|SKIP|FAIL): / {
		line = $0
		sub(/^[[:space:]]*--- /, "", line)
		cnt++
		st[cnt] = substr(line, 1, 4)
		sub(/^[A-Z]+: /, "", line)
		sub(/ .*/, "", line)
		nm[cnt] = line
		while (sub(/\/[^\/]*$/, "", line)) parent[line] = 1
		next
	}
	/^(ok|FAIL)[[:space:]]+[^[:space:]]+/ { flush($2); next }
	END { print "pass " total + 0 }
	' <<<"$1"
}

# 실제로 시험이 1건 이상 **통과까지** 돌았다는 흔적. 통과(exit 0)인데 이것이 없으면
# 0건 실행이다. 건너뜀(skip)·todo 는 실행 증거가 아니다:
#   go       go_census 의 말단 PASS 수(N≥1). 패키지 하나라도 전부 건너뛰면 classify_run 이 0건
#   rust·pytest `N passed`(N≥1; `0 passed; 3 ignored`, `3 skipped` 는 제외)
#   node TAP `# pass N`(N≥1; `ok 1 - x # SKIP` 행은 셈하지 않는다)
#   unittest `Ran N tests` 이고 `OK (skipped=N)` 로 전부 건너뛴 경우가 아닐 때
# 출력은 파이프가 아니라 here-string 으로 넘긴다 — `pipefail` 아래에서 `grep -q` 가 일찍
# 끝나면 앞쪽 쓰기가 SIGPIPE(141)로 끝나 일치를 불일치로 읽을 수 있다.
ran_any_test() {
	local hits ran_n skipped_n go_pass
	hits=$(grep -cE $'(^|[^0-9])[1-9][0-9]* passed|^# pass [1-9]|^ok[[:space:]]*\t[^[:space:]]+' <<<"$1")
	go_pass=$(go_census "$1" | sed -n 's/^pass //p')
	[ "${go_pass:-0}" -gt 0 ] && hits=$((hits + 1))
	ran_n=$(sed -nE 's/^Ran ([0-9]+) tests? in .*/\1/p' <<<"$1" | tail -1)
	skipped_n=$(sed -nE 's/^OK \(skipped=([0-9]+)\)$/\1/p' <<<"$1" | tail -1)
	[ "${ran_n:-0}" -gt "${skipped_n:-0}" ] && hits=$((hits + 1))
	[ "${hits:-0}" -gt 0 ]
}

# 실행 불가(러너·의존 없음, 수집 실패)인지.
is_not_run() {
	grep -qE "No module named (pytest|cargo)|command not found|errors during collection" <<<"$1"
}

# 실패 발췌 — 존·대조군 공통. Go 시험 실패 위치(`x_test.go:NN: …`)는 위 `head -8`
# 에서 잘릴 수 있어 따로 남긴다. 대조군만 실패했을 때 어느 시험이 깨졌는지 로그에서
# 사라지던 문제(#90)와 같은 이유다.
print_failure_excerpt() {
	echo "$1" | grep -E "^(---|\s+---) FAIL|^FAIL|^---- .* stdout ----|panicked at|^E   |assert" | head -8 | sed 's/^/        /'
	echo "$1" | grep -E "_test\.go:[0-9]+:" | head -20 | sed 's/^/        /'
}

# 벽시계 지연 상한 초과는 **비차단 기록**이다(2026-11-04 사용자 결정 — BT #47 S1/S4).
# 통과한 존에서도 남겨 "왜 느렸는지" 가 출력·증거 로그에서 사라지지 않게 한다.
# grep 미매치의 exit 1 은 정상이다 — `set -e` 가 없어도 rc 가 깨지지 않게 항상 0 을 돌려준다.
print_latency_budget() {
	grep -F 'LATENCY-BUDGET-EXCEEDED' <<<"$1" | sed 's/^/        /'
	return 0
}

# 한 번 실행한 결과를 `skip` / `zero` / `<exit>:<서명>` 하나로 요약한다.
classify_run() {
	local out="$1" rc="$2"
	if is_not_run "$out"; then
		echo "skip"
	elif [ "$rc" -eq 0 ] && { ! ran_any_test "$out" || grep -q '^skip-only ' <<<"$(go_census "$out")" || grep -q '\[no tests to run\]' <<<"$out"; }; then
		echo "zero"
	else
		echo "${rc}:$(failure_signature <<<"$out")"
	fi
}

# Go 가 패키지 시간 초과로 죽으면 `--- FAIL` 없이 panic 뒤에 `running tests:` 목록만
# 찍는다. 그 출력은 실패 서명에 잡히지 않으므로 어느 시험이 한도를 다 썼는지 칸 요약에
# 이름으로 남긴다(#92). 목록 다음의 스택 덤프로 번지지 않게 연속된 시험 줄만 읽는다.
timeout_test_names() {
	awk '
	/^panic: test timed out after / { timedout = 1; next }
	timedout && /^[[:space:]]*running tests:[[:space:]]*$/ { collecting = 1; next }
	collecting {
		if ($0 ~ /^[[:space:]]+[^[:space:]]+ \([^)]*\)[[:space:]]*$/) {
			name = $0
			sub(/^[[:space:]]+/, "", name)
			sub(/ \([^)]*\)[[:space:]]*$/, "", name)
			print name
			next
		}
		collecting = 0
	}
	' <<<"$1"
}

# 시간 초과 시험 이름 한 줄(존·대조군 공통). 없으면 아무것도 찍지 않는다.
print_timeout_tests() {
	local names
	names=$(timeout_test_names "$1" | awk 'NR > 1 { printf ", " } { printf "%s", $0 }')
	[ -n "$names" ] && printf "        ⏱ 시간 초과 시험: %s\n" "$names"
	return 0
}

tz_matrix_main() {
	ZONES=(UTC Asia/Seoul America/New_York Pacific/Kiritimati)
	TZ_MATRIX_GO_CACHE="${TZ_MATRIX_GO_CACHE:-${TMPDIR:-/tmp}/mytradingdesk-tz-matrix-go-cache}"
	mkdir -p "$TZ_MATRIX_GO_CACHE"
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
# 호출자가 지정한 증거 폴더. 칸별 원출력은 여기에만 쌓고, 지정이 없으면 남기지 않는다.
EVIDENCE_DIR="${TZ_MATRIX_EVIDENCE_DIR:-}"
if [ -n "$EVIDENCE_DIR" ]; then
	if ! mkdir -p "$EVIDENCE_DIR"; then
		echo "증거 폴더를 만들 수 없다: $EVIDENCE_DIR" >&2
		exit 2
	fi
	echo "  증거: $EVIDENCE_DIR"
fi
echo

# **판정은 "실패했는가" 가 아니라 "존마다 다른가" 다.**
#
# 네 존에서 **똑같이** 실패하는 스위트는 시간대 문제가 아니다(환경 누출·불안정
# 테스트 등). 종전 로직은 실패 개수만 세어 그런 경우까지 "TZ 에 따라 달라진다" 고
# 판정했다 — 실측으로 걸렸다: context-full 이 네 존 전부 같은 이유로 실패하는데
# 스크립트가 시간대 결함이라고 말했다. 그 오판은 없는 버그를 쫓게 만든다.
fail=0        # 존마다 결과가 갈린 스위트 (= 진짜 시간대 결함)
uniform=0     # 네 존에서 똑같이 실패한 스위트 (= 시간대 무관, 별개 문제)
flaky=0       # 대조군(같은 존 재실행)이 첫 실행과 다른 스위트 (= 비결정적, 시간대 판정 불가)
skip=0        # 미실행·0건 실행이 있는 스위트 (= 검사 안 됨)
for suite in "${SUITES[@]}"; do
	echo "════ $suite"
	# 존별 요약. **배열로 비교한다** — 서명에는 공백이 들어간다(`--- FAIL: X`). 종전에는
	# 문자열을 따옴표 없이 단어 분할해 비교해서, 네 존에서 똑같은 실패도 조각끼리
	# 달라 "시간대 결함" 이 됐다(2026-10-20 시험 Redis 6417 F2 fixture 실측).
	# strict 에서 feed·gateway 는 Redis 시험 환경이 필수다. 없으면 Redis 시험이 패키지
	# 안에서 t.Skip 되고(일반 시험과 섞여 있어 패키지는 통과) 검사되지 않은 채 남는다.
	no_redis=0
	if [ $STRICT -ne 0 ] && [ -z "${REDIS_TEST_URL:-}" ]; then
		case " ${TZ_MATRIX_REDIS_SUITES:-} " in
		*" $suite "*) no_redis=1 ;;
		esac
	fi
	# #92: handlers 의 TestIndexObservationV2RealRustCoreAndGatewayRelay 는 시험 안에서
	# core-engine-rust 를 cargo build 한다. 새 워크트리의 첫 존(UTC)은 그 콜드 빌드
	# 약 197s 까지 go test 시간에 넣어 기본 한도(600s)를 넘겼다. 시험 코드의 빌드는
	# 단독 실행 보호를 위해 MTD_CORE_BIN 이 비었을 때만 남기고, 존 루프 전에 한 번만
	# 빌드(또는 호출자가 넘긴 MTD_CORE_BIN 사용)해 그 경로를 MTD_CORE_BIN 으로 모든 존·대조군에 전달한다. 빌드 실패는 통과로 읽지 않는다.
	gateway_core_bin="${MTD_CORE_BIN:-}"
	if [ "$suite" = gateway ] && [ "${TZ_MATRIX_GATEWAY_CORE_PREBUILD:-0}" = "1" ] && [ $no_redis -eq 0 ]; then
		if [ -n "$gateway_core_bin" ]; then
			# 호출자가 넘긴 프리빌드. 잘못된 값은 건너뛰지 않고 미실행(strict 실패)이다.
			case "$gateway_core_bin" in
			/*) ;;
			*) gateway_core_bin="$CALLER_PWD/$gateway_core_bin" ;;
			esac
			if ! [ -f "$gateway_core_bin" ] || ! [ -x "$gateway_core_bin" ]; then
				echo "   ⏭  미실행 — MTD_CORE_BIN 이 유효한 실행 파일이 아닙니다: $gateway_core_bin" >&2
				skip=1
				continue
			fi
		else
			core_dir="$ROOT/apps/open-trading-api/core-engine-rust"
			if [ -f "$core_dir/Cargo.toml" ] && command -v cargo >/dev/null 2>&1; then
				core_target="${CARGO_TARGET_DIR:-target}"
				case "$core_target" in
				/*) ;;
				*) core_target="$core_dir/$core_target" ;;
				esac
				if ! (cd "$core_dir" && cargo build --offline --locked -j 4 --target-dir "$core_target" --bin core-engine-rust); then
					echo "   ⏭  미실행 — handlers 프리롤 core-engine-rust 빌드 실패" >&2
					skip=1
					continue
				fi
				gateway_core_bin="$core_target/debug/core-engine-rust"
				if ! [ -f "$gateway_core_bin" ] || ! [ -x "$gateway_core_bin" ]; then
					echo "   ⏭  미실행 — 프리롤 산출물이 없습니다: $gateway_core_bin" >&2
					skip=1
					continue
				fi
			fi
		fi
	fi
	if declare -F tz_matrix_before_suite >/dev/null 2>&1; then
		if ! tz_matrix_before_suite "$suite"; then
			skip=1
			continue
		fi
	fi
	zone_results=()
	for tz in "${ZONES[@]}"; do
		if [ $no_redis -eq 1 ]; then
			zone_results+=("skip")
			printf "   %-20s ⏭  미실행 — Redis 시험 환경 없음(REDIS_TEST_URL 미설정, 검사 안 됨)\n" "TZ=$tz"
			continue
		fi
		# TZ 는 호스트 프로세스와 컨테이너 양쪽에 걸어야 한다(docker 스위트용).
		out=$(TZ="$tz" TZ_MATRIX_ZONE="$tz" run_suite "$suite" 2>&1)
		rc=$?
		[ -n "$EVIDENCE_DIR" ] && printf '%s\n' "$out" > "$EVIDENCE_DIR/${suite}-${tz//\//_}.log"
		result=$(classify_run "$out" "$rc")
		zone_results+=("$result")
		# Go 의 건너뛴 시험 수(-v 의 `--- SKIP`). 통과·실패 줄 옆에 그대로 보인다.
		skipped=$(grep -cE '^[[:space:]]*--- SKIP: ' <<<"$out")
		skipped_note=""
		[ "${skipped:-0}" -gt 0 ] && skipped_note=" · 건너뜀 ${skipped}"
		# **실행 불가·0건을 통과로 읽지 않는다.** 아무 검사도 하지 않은 것인데, 침묵을
		# 성공으로 표시하면 "덮었다" 는 착각만 남는다.
		case "$result" in
		skip) printf "   %-20s ⏭  미실행 — 러너/의존 없음(검사 안 됨)\n" "TZ=$tz" ;;
		zero)
			printf "   %-20s ⏭  0건 실행 — 돌아간 시험이 없다(검사 안 됨)%s\n" "TZ=$tz" "$skipped_note"
			go_census "$out" | sed -n 's/^skip-only /        전부 건너뜀: /p' | head -5
			;;
		0:*)  printf "   %-20s ✅ 통과%s\n" "TZ=$tz" "$skipped_note" ;;
		*)
			printf "   %-20s ❌ 실패 (exit %d)%s\n" "TZ=$tz" "$rc" "$skipped_note"
			# 실패한 테스트 이름만 추려 보여준다 — 전문은 직접 돌려서 본다.
			print_failure_excerpt "$out"
			print_timeout_tests "$out"
			;;
		esac
		# 통과·실패와 무관하게 벽시계 상한 초과 기록을 남긴다.
		print_latency_budget "$out"
	done
	# **대조군: 첫 존을 한 번 더 돌린다.**
	#
	# 존마다 결과가 다르다고 바로 "시간대 결함" 이라 판정하면 안 된다 — 스위트 자체가
	# 비결정적이면 존과 무관하게 매 실행이 달라진다. 실측으로 밟았다: context-full 이
	# **같은 UTC 에서** 5 failed → 2 failed 로 갈렸다(망 지연에 흔들리는 budget/timeout
	# 테스트). 네 존이 같아도 대조군만 다르면(예: 네 존 통과 뒤 재실행 실패) 역시
	# 비결정적이다 — 통과로 읽지 않는다.
	control_tz="${ZONES[0]}"
	if [ $no_redis -eq 1 ]; then
		control_result="skip"
	else
		control_out=$(TZ="$control_tz" TZ_MATRIX_ZONE="$control_tz" run_suite "$suite" 2>&1)
		control_rc=$?
		[ -n "$EVIDENCE_DIR" ] && printf '%s\n' "$control_out" > "$EVIDENCE_DIR/${suite}-${control_tz//\//_}-control.log"
		control_result=$(classify_run "$control_out" "$control_rc")
	fi
	nondeterministic=0
	[ "$control_result" != "${zone_results[0]}" ] && nondeterministic=1

	# 대조군 결과가 실패이거나 첫 존과 다르면 그 출력의 실패 발췌도 남긴다 — #90:
	# 네 존 통과 뒤 대조군만 실패했을 때 「판정 불가」 만 남고 어느 시험이 깨졌는지
	# 로그에서 알 수 없었다.
	control_failed=0
	case "$control_result" in
	skip|zero|0:*) ;;
	*) control_failed=1 ;;
	esac
	if [ $control_failed -eq 1 ]; then
		printf "   대조군 TZ=%s ❌ 실패 (exit %d)\n" "$control_tz" "$control_rc"
		print_failure_excerpt "$control_out"
		print_timeout_tests "$control_out"
	elif [ "$control_result" != "${zone_results[0]}" ]; then
		printf "   대조군 TZ=%s 🔄 첫 존과 결과가 다름\n" "$control_tz"
		print_failure_excerpt "$control_out"
		print_timeout_tests "$control_out"
	fi
	# 대조군도 통과·실패와 무관하게 벽시계 상한 초과 기록을 남긴다.
	if [ $no_redis -eq 0 ]; then
		print_latency_budget "$control_out"
	fi

	# 실제로 돈 존끼리만 비교한다(미실행·0건은 비교 대상이 아니라 별도 미확인).
	first=""; differs=0; ran=0; not_run=0; not_run_zones=""
	for i in "${!zone_results[@]}"; do
		r="${zone_results[$i]}"
		case "$r" in
		skip|zero) not_run=1; not_run_zones="${not_run_zones:+$not_run_zones }${ZONES[$i]}"; continue ;;
		esac
		ran=$((ran + 1))
		[ -z "$first" ] && first="$r"
		[ "$r" != "$first" ] && differs=1
	done
	[ $not_run -eq 1 ] && skip=1

	if [ $nondeterministic -eq 1 ]; then
		flaky=1
		echo "   ⟹ **대조군(같은 존 재실행)이 첫 실행과 달랐다** — 스위트가 비결정적이라"
		echo "      시간대를 판정할 수 없다. 시간대 결함으로 읽지 말 것."
	elif [ $differs -eq 1 ]; then
		fail=1
		echo "   ⟹ **존마다 결과가 다르고 대조군은 동일하다 — 시간대 결함이다.**"
	elif [ $ran -eq 0 ]; then
		echo "   ⟹ 실행된 테스트가 없다 — 어느 존에서도 시험이 돌지 않았다(검사 안 됨)."
	elif [ "${first%%:*}" = "0" ]; then
		[ $not_run -eq 1 ] && echo "   ⟹ 실행된 ${ran}개 존은 통과, 미실행·0건 존(${not_run_zones})은 검사 안 됨."
	else
		uniform=1
		echo "   ⟹ 실행된 ${ran}개 존(${#ZONES[@]}개 중)에서 **똑같이** 실패 — 시간대 무관(환경·불안정 등 별개 문제)."
		[ $not_run -eq 1 ] && echo "      미실행·0건 존(${not_run_zones})은 검사 안 됨."
	fi
	echo
done

}
