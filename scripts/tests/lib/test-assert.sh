#!/usr/bin/env bash
# Shared assertions for scripts/tests/*.sh.
# Keep this file byte-for-byte identical between WTS and BT.

PASS=0
FAIL=0

pass() { PASS=$((PASS + 1)); echo "  ok   - $1"; }
fail() { FAIL=$((FAIL + 1)); echo "  FAIL - $1"; [[ $# -gt 1 ]] && printf '         %s\n' "$2"; return 0; }

assert_eq() { # desc expected actual
  if [[ "$2" == "$3" ]]; then pass "$1"; else fail "$1" "기대=[$2] 실제=[$3]"; fi
}

assert_contains() { # desc haystack needle
  if [[ "$2" == *"$3"* ]]; then pass "$1"; else fail "$1" "다음을 포함해야 함: $3"; fi
}

assert_absent() { # desc path
  if [[ ! -e "$2" ]]; then pass "$1"; else fail "$1" "존재하면 안 되는 경로: $2"; fi
}

assert_exists() { # desc path
  if [[ -e "$2" ]]; then pass "$1"; else fail "$1" "없음: $2"; fi
}

assert_file_eq() { # desc path expected-content
  local actual
  actual="$(cat "$2" 2>/dev/null)"
  if [[ "$actual" == "$3" ]]; then pass "$1"; else fail "$1" "기대=[$3] 실제=[$actual]"; fi
}

assert_summary() {
  echo
  echo "통과 ${PASS} / 실패 ${FAIL}"
  (( FAIL == 0 )) || exit 1
}
