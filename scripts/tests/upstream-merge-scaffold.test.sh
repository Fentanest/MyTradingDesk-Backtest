#!/usr/bin/env bash
#
# scripts/upstream-merge-scaffold.sh 회귀 테스트.
#
# 합성 픽스처(업스트림 git 저장소 + 포크 트리)로 스캐폴드를 만들고 다음을 검증한다:
#   1) 포크가 삭제한 파일이 ours 에서 D 로 정확히 잡힌다 (overlay 회귀 가드)
#   2) 업스트림이 손대지 않은 삭제 파일이 병합 결과에서 되살아나지 않는다
#   3) 충돌이 상태코드별(UU/DU)로 보고된다
#   4) 업스트림 클론과 포크 트리를 건드리지 않는다 (비파괴)
#   5) --expect-deletions 불일치는 종료코드 3
#   6) git 이 아닌 평범한 디렉터리(파일시스템 스캔)도 처리한다
#   7) 작업 디렉터리가 실제 트리 안이면 거부한다 (종료코드 2)
#   8) 충돌이 없으면 종료코드 0 + 빈 conflicts.txt
#
# 실행: bash scripts/tests/upstream-merge-scaffold.test.sh
#
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCAFFOLD="${SCRIPT_DIR}/../upstream-merge-scaffold.sh"
[[ -x "$SCAFFOLD" ]] || { echo "스캐폴드 스크립트를 찾을 수 없습니다: ${SCAFFOLD}" >&2; exit 2; }

TMPROOT="$(mktemp -d "${TMPDIR:-/tmp}/upstream-merge-scaffold-test.XXXXXX")"
trap 'rm -rf "$TMPROOT"' EXIT

PASS=0
FAIL=0

pass() { PASS=$((PASS + 1)); echo "  ok   - $1"; }
fail() { FAIL=$((FAIL + 1)); echo "  FAIL - $1"; [[ $# -gt 1 ]] && printf '         %s\n' "$2"; }

assert_eq() { # desc expected actual
  if [[ "$2" == "$3" ]]; then pass "$1"; else fail "$1" "기대=[$2] 실제=[$3]"; fi
}
assert_contains() { # desc haystack needle
  if [[ "$2" == *"$3"* ]]; then pass "$1"; else fail "$1" "다음을 포함해야 함: $3"; fi
}
assert_absent() { # desc path
  if [[ ! -e "$2" ]]; then pass "$1"; else fail "$1" "존재하면 안 되는 경로: $2"; fi
}
assert_file_eq() { # desc path expected-content
  local actual
  actual="$(cat "$2" 2>/dev/null)"
  if [[ "$actual" == "$3" ]]; then pass "$1"; else fail "$1" "기대=[$3] 실제=[$actual]"; fi
}

git_q() { git -c init.defaultBranch=main -c user.name=t -c user.email=t@t -c commit.gpgsign=false "$@"; }

tree_fingerprint() { # 디렉터리 내용 지문 (비파괴 검증용)
  ( cd "$1" && find . -type f | LC_ALL=C sort | xargs -r md5sum ) | md5sum
}

# ---------------------------------------------------------------------------
# 픽스처: 업스트림 저장소 (v1 -> v2)
# ---------------------------------------------------------------------------
UP="${TMPROOT}/upstream"
mkdir -p "${UP}/sub"
git_q init -q "$UP"
printf 'keep v1\n' > "${UP}/keep.txt"
printf 'line1\nline2\nline3\n' > "${UP}/both.txt"
printf 'gone v1\n' > "${UP}/gone.txt"
printf 'silent v1\n' > "${UP}/silently_gone.txt"
printf 'dep v1\n' > "${UP}/sub/dep.py"
git_q -C "$UP" add -A
git_q -C "$UP" commit -q -m v1
git_q -C "$UP" tag v1

printf 'line1\nline2-upstream\nline3\n' > "${UP}/both.txt"
printf 'gone v2\n' > "${UP}/gone.txt"
printf 'brand new\n' > "${UP}/new.txt"
git_q -C "$UP" add -A
git_q -C "$UP" commit -q -m v2
git_q -C "$UP" tag v2

# ---------------------------------------------------------------------------
# 픽스처: 포크 트리 (v1 기반 — 수정 1, 삭제 2, 추가 1)
# ---------------------------------------------------------------------------
make_fork() { # $1 = 대상 경로
  local dst="$1"
  mkdir -p "${dst}/sub"
  printf 'keep v1\n' > "${dst}/keep.txt"
  printf 'line1\nline2-fork\nline3\n' > "${dst}/both.txt"
  printf 'dep v1\n' > "${dst}/sub/dep.py"
  printf 'fork only\n' > "${dst}/local_only.txt"
  # gone.txt / silently_gone.txt 는 포크가 의도적으로 삭제한 파일이다.
}

FORK="${TMPROOT}/fork"
make_fork "$FORK"
FORK_FP_BEFORE="$(tree_fingerprint "$FORK")"
UP_HEAD_BEFORE="$(git -C "$UP" rev-parse HEAD)"
UP_STATUS_BEFORE="$(git -C "$UP" status --porcelain)"

# ===========================================================================
echo "[1] 기본 경로 — 삭제 감지 / 충돌 분류 / 비파괴"
# ===========================================================================
W1="${TMPROOT}/work1"
OUT1="$("$SCAFFOLD" --upstream "$UP" --local "$FORK" --from v1 --to v2 --work "$W1" --fs-scan 2>&1)"
RC1=$?

assert_eq "종료코드 0 (충돌은 정상 산출물)" "0" "$RC1"
assert_eq "포크 삭제 2건 감지" "$(printf 'gone.txt\nsilently_gone.txt\n')" "$(cat "${W1}/report/deletions-actual.txt")"
assert_eq "기대 삭제 목록과 git 감지 삭제 목록 일치" \
  "$(cat "${W1}/report/deletions-expected.txt")" "$(cat "${W1}/report/deletions-actual.txt")"
assert_contains "UU 충돌(both.txt) 보고" "$(cat "${W1}/report/conflicts.txt")" "UU both.txt"
assert_contains "DU 충돌(gone.txt: 우리가 삭제·업스트림 수정) 보고" "$(cat "${W1}/report/conflicts.txt")" "DU gone.txt"
assert_eq "충돌은 2건" "2" "$(wc -l < "${W1}/report/conflicts.txt" | tr -d ' ')"

# 핵심 회귀: overlay 스캐폴드였다면 silently_gone.txt 가 base 사본으로 남아
# "우리는 안 건드림"으로 오판되어 병합 결과에 되살아난다.
assert_absent "업스트림 미수정 삭제파일이 병합 결과에 되살아나지 않음" "${W1}/repo/silently_gone.txt"
assert_file_eq "포크 전용 파일이 병합 결과에 보존됨" "${W1}/repo/local_only.txt" "fork only"
assert_file_eq "업스트림 신규 파일이 클린 적용됨" "${W1}/repo/new.txt" "brand new"
assert_contains "업스트림 신규 목록에 new.txt" "$(cat "${W1}/report/upstream-new-files.txt")" "new.txt"
assert_contains "요약에 삭제 파일 기록" "$(cat "${W1}/report/summary.txt")" "silently_gone.txt"

assert_eq "포크 트리 무변경(비파괴)" "$FORK_FP_BEFORE" "$(tree_fingerprint "$FORK")"
assert_eq "업스트림 HEAD 무변경(비파괴)" "$UP_HEAD_BEFORE" "$(git -C "$UP" rev-parse HEAD)"
assert_eq "업스트림 working tree 무변경(비파괴)" "$UP_STATUS_BEFORE" "$(git -C "$UP" status --porcelain)"

# ===========================================================================
echo "[2] --expect-deletions 불일치는 종료코드 3"
# ===========================================================================
W2="${TMPROOT}/work2"
OUT2="$("$SCAFFOLD" --upstream "$UP" --local "$FORK" --from v1 --to v2 --work "$W2" --fs-scan --expect-deletions 5 2>&1)"
RC2=$?
assert_eq "종료코드 3" "3" "$RC2"
assert_contains "불일치 사유 출력" "$OUT2" "--expect-deletions 5"

W2b="${TMPROOT}/work2b"
"$SCAFFOLD" --upstream "$UP" --local "$FORK" --from v1 --to v2 --work "$W2b" --fs-scan --expect-deletions 2 --verify-only >/dev/null 2>&1
assert_eq "--expect-deletions 일치 + --verify-only 는 종료코드 0" "0" "$?"
assert_eq "--verify-only 면 merge 미수행(빈 conflicts.txt)" "0" "$(wc -l < "${W2b}/report/conflicts.txt" | tr -d ' ')"

# ===========================================================================
echo "[3] 포크가 git 저장소일 때 추적 파일 기준으로 목록 생성"
# ===========================================================================
FORKG="${TMPROOT}/fork-git"
make_fork "$FORKG"
git_q init -q "$FORKG"
git_q -C "$FORKG" add -A
git_q -C "$FORKG" commit -q -m fork
printf '*.log\n' > "${FORKG}/.gitignore"
printf 'noise\n' > "${FORKG}/debug.log"      # ignore 대상
printf 'scratch\n' > "${FORKG}/scratch.tmp"  # 미추적(ignore 아님)
git_q -C "$FORKG" add .gitignore
git_q -C "$FORKG" commit -q -m ignore

W3="${TMPROOT}/work3"
"$SCAFFOLD" --upstream "$UP" --local "$FORKG" --from v1 --to v2 --work "$W3" --verify-only >/dev/null 2>&1
assert_eq "git 모드 종료코드 0" "0" "$?"
LIST3="$(cat "${W3}/report/local-files.txt")"
assert_contains "추적 파일 포함" "$LIST3" "local_only.txt"
assert_eq "미추적 파일 제외(기본)" "0" "$(grep -c 'scratch.tmp' <<< "$LIST3")"
assert_eq "ignore 파일 제외" "0" "$(grep -c 'debug.log' <<< "$LIST3")"

W3b="${TMPROOT}/work3b"
"$SCAFFOLD" --upstream "$UP" --local "$FORKG" --from v1 --to v2 --work "$W3b" --include-untracked --verify-only >/dev/null 2>&1
assert_contains "--include-untracked 면 미추적 파일 포함" "$(cat "${W3b}/report/local-files.txt")" "scratch.tmp"

# ===========================================================================
echo "[4] --local-rev 로 과거 리비전 트리 재현"
# ===========================================================================
printf 'later addition\n' > "${FORKG}/added_later.txt"
git_q -C "$FORKG" add -A
git_q -C "$FORKG" commit -q -m later
W4="${TMPROOT}/work4"
"$SCAFFOLD" --upstream "$UP" --local "$FORKG" --local-rev HEAD~1 --from v1 --to v2 --work "$W4" --verify-only >/dev/null 2>&1
assert_eq "--local-rev 종료코드 0" "0" "$?"
assert_eq "이후 커밋 파일은 재현 트리에 없음" "0" "$(grep -c 'added_later.txt' "${W4}/report/local-files.txt")"

# ===========================================================================
echo "[5] 충돌 없는 병합"
# ===========================================================================
FORKC="${TMPROOT}/fork-clean"
mkdir -p "${FORKC}/sub"
printf 'keep v1\n' > "${FORKC}/keep.txt"
printf 'line1\nline2\nline3\n' > "${FORKC}/both.txt"
printf 'gone v1\n' > "${FORKC}/gone.txt"
printf 'silent v1\n' > "${FORKC}/silently_gone.txt"
printf 'dep v1\n' > "${FORKC}/sub/dep.py"
printf 'fork only\n' > "${FORKC}/local_only.txt"
W5="${TMPROOT}/work5"
OUT5="$("$SCAFFOLD" --upstream "$UP" --local "$FORKC" --from v1 --to v2 --work "$W5" --fs-scan 2>&1)"
RC5=$?
assert_eq "충돌 없는 병합은 종료코드 0" "0" "$RC5"
assert_contains "충돌 없음 메시지" "$OUT5" "충돌 없음"
assert_eq "삭제 0건" "0" "$(wc -l < "${W5}/report/deletions-actual.txt" | tr -d ' ')"

# ===========================================================================
echo "[6] 파괴적 작업 디렉터리 거부"
# ===========================================================================
OUT6="$("$SCAFFOLD" --upstream "$UP" --local "$FORK" --from v1 --to v2 --work "${FORK}/inside" --fs-scan 2>&1)"
RC6=$?
assert_eq "포크 트리 내부 작업경로는 종료코드 2" "2" "$RC6"
assert_contains "거부 사유 출력" "$OUT6" "파괴적"
assert_eq "거부 후 포크 트리 무변경" "$FORK_FP_BEFORE" "$(tree_fingerprint "$FORK")"

OUT6b="$("$SCAFFOLD" --upstream "$UP" --local "$FORK" --from v1 --to nope --work "${TMPROOT}/work6b" --fs-scan 2>&1)"
assert_eq "없는 리비전은 종료코드 2" "2" "$?"
assert_contains "리비전 부재 사유 출력" "$OUT6b" "--to 리비전이 없습니다"

OUT6c="$("$SCAFFOLD" --upstream "$UP" --local "$FORK" --from v1 --to v2 --work "$W1" --fs-scan 2>&1)"
assert_eq "비어있지 않은 작업경로는 --force 없이는 종료코드 2" "2" "$?"
assert_contains "--force 안내" "$OUT6c" "--force"

# ===========================================================================
echo
echo "통과 ${PASS} / 실패 ${FAIL}"
(( FAIL == 0 )) || exit 1
