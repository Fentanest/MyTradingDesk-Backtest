#!/usr/bin/env bash
#
# 업스트림 3-way 병합 스캐폴드 생성기 (upstream merge scaffold)
#
# 임시 git 저장소에 base / ours / theirs 세 커밋을 세우고 3-way merge 를 돌린다.
#   base   = 업스트림 <from> 태그 아카이브
#   ours   = base 를 지운 자리에 **실제 포크 트리를 그대로** 넣은 커밋 (1:1 동기화)
#   theirs = 업스트림 <to> 태그 아카이브
#
# 핵심은 ours 가 포크 트리와 1:1 이어야 한다는 것이다. base 위에 로컬 트리를
# 덮어쓰기(overlay)만 하면 **포크가 삭제한 파일이 base 사본으로 되살아나고**,
# git 은 그걸 "우리는 안 건드림"으로 보아 업스트림 버전을 무조건 채택한다.
# (v0.2.5 -> v0.3.1 병합 때 실제로 21개 파일이 이 경로로 되살아났다.)
#
# 이 스크립트는 **비파괴적**이다. 업스트림 클론과 로컬 포크 트리는 읽기만 하고,
# 모든 쓰기는 작업 디렉터리(기본 /tmp 하위) 안에서만 일어난다.
#
# 종료 코드:
#   0  스캐폴드 생성 + 검증 통과 (충돌은 정상 산출물이며 0 이다)
#   2  사용법/환경 오류
#   3  검증 실패 (삭제 목록 불일치 또는 --expect-deletions 불일치)
#   4  merge 가 충돌 이외의 이유로 실패
#
set -euo pipefail

SCRIPT_NAME="$(basename "${BASH_SOURCE[0]}")"

usage() {
  cat <<EOF
사용법: ${SCRIPT_NAME} --upstream <경로> --local <경로> --from <태그> --to <태그> [옵션]

필수 인자
  --upstream <경로>     업스트림 원본 클론 (읽기 전용으로만 접근)
  --local <경로>        우리 포크 트리 (읽기 전용으로만 접근)
  --from <태그|리비전>  현재 포크가 갈라져 나온 업스트림 지점 = 공통조상(base)
  --to <태그|리비전>    병합해 들어올 새 업스트림 지점(theirs)

선택 인자
  --work <경로>            작업 디렉터리 (기본: \${TMPDIR:-/tmp}/upstream-merge-scaffold/<이름>-<from>-to-<to>-<타임스탬프>)
  --local-rev <리비전>     로컬 트리를 디스크가 아니라 이 git 리비전에서 재현한다
                           (과거 병합 재현/드라이런용. --local 은 그 트리의 경로로 준다)
  --include-untracked      로컬이 git 저장소일 때 추적 파일 + (ignore 되지 않은) 미추적 파일까지 포함
  --fs-scan                로컬 파일 목록을 git 대신 파일시스템 스캔으로 만든다
                           (.git/__pycache__/.pytest_cache/*.egg-info/node_modules/.venv/*.pyc 제외)
  --expect-deletions <N>   포크가 삭제한 파일 수가 N 이 아니면 검증 실패로 종료
  --verify-only            검증까지만 하고 merge 는 돌리지 않는다
  --force                  작업 디렉터리가 비어있지 않으면 지우고 시작
  -h, --help               이 도움말

산출물 (작업 디렉터리 안)
  repo/                          스캐폴드 git 저장소 (base/ours/theirs 브랜치, merge 결과가 ours 에 있음)
  report/summary.txt             요약
  report/deletions-expected.txt  base 에 있는데 포크에 없는 파일 (스크립트가 직접 계산)
  report/deletions-actual.txt    git 이 base..ours 에서 D 로 잡은 파일
  report/conflicts.txt           충돌 파일 목록 (상태코드별)
  report/upstream-new-files.txt  업스트림이 새로 추가한 파일 (클린 적용 대상 검토용)
  report/base-to-ours.name-status.txt   포크 델타 전체 (A/M/D)
  report/merge-output.txt        git merge 원문 출력

EOF
}

die() {
  echo "오류: $*" >&2
  exit 2
}

UPSTREAM=""
LOCAL=""
FROM=""
TO=""
WORK=""
LOCAL_REV=""
INCLUDE_UNTRACKED=0
FS_SCAN=0
EXPECT_DELETIONS=""
VERIFY_ONLY=0
FORCE=0

need_value() {
  [[ $# -ge 2 && -n "${2:-}" ]] || die "${1} 에 값이 필요합니다."
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --upstream) need_value "$@"; UPSTREAM="$2"; shift 2 ;;
    --local) need_value "$@"; LOCAL="$2"; shift 2 ;;
    --from) need_value "$@"; FROM="$2"; shift 2 ;;
    --to) need_value "$@"; TO="$2"; shift 2 ;;
    --work) need_value "$@"; WORK="$2"; shift 2 ;;
    --local-rev) need_value "$@"; LOCAL_REV="$2"; shift 2 ;;
    --expect-deletions) need_value "$@"; EXPECT_DELETIONS="$2"; shift 2 ;;
    --include-untracked) INCLUDE_UNTRACKED=1; shift ;;
    --fs-scan) FS_SCAN=1; shift ;;
    --verify-only) VERIFY_ONLY=1; shift ;;
    --force) FORCE=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "지원하지 않는 인자입니다: $1" >&2; echo >&2; usage >&2; exit 2 ;;
  esac
done

[[ -n "$UPSTREAM" ]] || { usage >&2; die "--upstream 은 필수입니다."; }
[[ -n "$LOCAL" ]] || { usage >&2; die "--local 은 필수입니다."; }
[[ -n "$FROM" ]] || { usage >&2; die "--from 은 필수입니다."; }
[[ -n "$TO" ]] || { usage >&2; die "--to 는 필수입니다."; }
[[ -n "$EXPECT_DELETIONS" && ! "$EXPECT_DELETIONS" =~ ^[0-9]+$ ]] && die "--expect-deletions 는 정수여야 합니다: ${EXPECT_DELETIONS}"

command -v git >/dev/null 2>&1 || die "git 이 필요합니다."
command -v tar >/dev/null 2>&1 || die "tar 가 필요합니다."

[[ -d "$UPSTREAM" ]] || die "업스트림 경로가 없습니다: ${UPSTREAM}"
[[ -d "$LOCAL" ]] || die "로컬 포크 경로가 없습니다: ${LOCAL}"
UPSTREAM="$(cd "$UPSTREAM" && pwd -P)"
LOCAL="$(cd "$LOCAL" && pwd -P)"

git -C "$UPSTREAM" rev-parse --git-dir >/dev/null 2>&1 || die "업스트림이 git 저장소가 아닙니다: ${UPSTREAM}"
git -C "$UPSTREAM" rev-parse -q --verify "${FROM}^{commit}" >/dev/null || die "업스트림에 --from 리비전이 없습니다: ${FROM}"
git -C "$UPSTREAM" rev-parse -q --verify "${TO}^{commit}" >/dev/null || die "업스트림에 --to 리비전이 없습니다: ${TO}"

FROM_SHA="$(git -C "$UPSTREAM" rev-parse "${FROM}^{commit}")"
TO_SHA="$(git -C "$UPSTREAM" rev-parse "${TO}^{commit}")"

if [[ -z "$WORK" ]]; then
  WORK="${TMPDIR:-/tmp}/upstream-merge-scaffold/$(basename "$LOCAL")-${FROM//\//_}-to-${TO//\//_}-$(date +%Y%m%d-%H%M%S)"
fi
# 경로 절대화는 디렉터리를 만들지 않는 방식으로 한다. mkdir 을 가드보다 먼저 하면
# "파괴적" 이라 거부되는 경로에도 디렉터리가 생성돼 남는다(포크 트리 오염).
WORK="$(readlink -m "$WORK")"

# --- 비파괴 가드: 작업 디렉터리는 실제 트리 밖이어야 한다 -------------------
case "$WORK" in
  "/"|"$HOME") die "작업 디렉터리로 쓸 수 없는 경로입니다: ${WORK}" ;;
esac
case "${WORK}/" in
  "${LOCAL}/"*) die "작업 디렉터리가 로컬 포크 트리 안에 있습니다(파괴적): ${WORK}" ;;
  "${UPSTREAM}/"*) die "작업 디렉터리가 업스트림 클론 안에 있습니다(파괴적): ${WORK}" ;;
esac
case "${LOCAL}/" in
  "${WORK}/"*) die "로컬 포크 트리가 작업 디렉터리 안에 있습니다(파괴적): ${LOCAL}" ;;
esac
case "${UPSTREAM}/" in
  "${WORK}/"*) die "업스트림 클론이 작업 디렉터리 안에 있습니다(파괴적): ${UPSTREAM}" ;;
esac

# 가드를 모두 통과한 뒤에야 실제로 만든다.
mkdir -p "$WORK"

if [[ -n "$(ls -A "$WORK" 2>/dev/null)" ]]; then
  if (( FORCE )); then
    rm -rf "${WORK:?}"/*
    rm -rf "${WORK:?}"/.[!.]* 2>/dev/null || true
  else
    die "작업 디렉터리가 비어있지 않습니다(덮어쓰려면 --force): ${WORK}"
  fi
fi

REPO="${WORK}/repo"
REPORT="${WORK}/report"
mkdir -p "$REPO" "$REPORT"

GITC=(git -C "$REPO"
  -c user.name=upstream-sync
  -c user.email=upstream-sync@localhost
  -c commit.gpgsign=false
  -c core.autocrlf=false
  -c core.quotePath=false
  -c gc.auto=0)

echo "== 업스트림 3-way 병합 스캐폴드 =="
echo "  업스트림 : ${UPSTREAM}"
echo "  로컬포크 : ${LOCAL}${LOCAL_REV:+  (리비전 ${LOCAL_REV} 로 재현)}"
echo "  base     : ${FROM}  (커밋 ${FROM_SHA:0:12})"
echo "  theirs   : ${TO}  (커밋 ${TO_SHA:0:12})"
echo "  작업경로 : ${WORK}"
echo

# --- 로컬 포크 트리 확보 ----------------------------------------------------
SRC="$LOCAL"
if [[ -n "$LOCAL_REV" ]]; then
  git -C "$LOCAL" rev-parse --git-dir >/dev/null 2>&1 || die "--local-rev 를 쓰려면 --local 이 git 저장소 안이어야 합니다."
  git -C "$LOCAL" rev-parse -q --verify "${LOCAL_REV}^{commit}" >/dev/null || die "로컬 저장소에 리비전이 없습니다: ${LOCAL_REV}"
  LOCAL_ROOT="$(git -C "$LOCAL" rev-parse --show-toplevel)"
  LOCAL_PREFIX="$(git -C "$LOCAL" rev-parse --show-prefix)"
  SRC="${WORK}/local-snapshot"
  mkdir -p "$SRC"
  if [[ -n "$LOCAL_PREFIX" ]]; then
    ARCHIVE_SPEC="${LOCAL_REV}:${LOCAL_PREFIX%/}"
  else
    ARCHIVE_SPEC="$LOCAL_REV"
  fi
  git -C "$LOCAL_ROOT" archive --format=tar "$ARCHIVE_SPEC" | tar -x -C "$SRC"
  FS_SCAN=1
fi

LOCAL_LIST="${REPORT}/local-files.txt"
BASE_LIST="${REPORT}/base-files.txt"

list_local_files() {
  if (( FS_SCAN )) || ! git -C "$SRC" rev-parse --git-dir >/dev/null 2>&1; then
    ( cd "$SRC" && find . \
        \( -name .git -o -name __pycache__ -o -name .pytest_cache -o -name node_modules \
           -o -name '*.egg-info' -o -name .venv -o -name .mypy_cache -o -name .ruff_cache \) -prune -o \
        \( -type f -o -type l \) -print ) \
      | sed 's|^\./||' \
      | { grep -v -E '(^|/)\.DS_Store$|\.pyc$' || true; } \
      | LC_ALL=C sort
  elif (( INCLUDE_UNTRACKED )); then
    git -C "$SRC" -c core.quotePath=false ls-files --cached --others --exclude-standard -- . | LC_ALL=C sort -u
  else
    git -C "$SRC" -c core.quotePath=false ls-files --cached -- . | LC_ALL=C sort -u
  fi
}

list_local_files > "$LOCAL_LIST"
[[ -s "$LOCAL_LIST" ]] || die "로컬 포크 파일 목록이 비었습니다: ${SRC}"
if grep -q '"' "$LOCAL_LIST"; then
  die "따옴표가 포함된 경로가 있어 안전하게 처리할 수 없습니다. 목록: ${LOCAL_LIST}"
fi

git -C "$UPSTREAM" -c core.quotePath=false ls-tree -r --name-only "$FROM" | LC_ALL=C sort > "$BASE_LIST"

# --- 스캐폴드 저장소 --------------------------------------------------------
git init -q "$REPO"
git -C "$REPO" symbolic-ref HEAD refs/heads/base

wipe_worktree() {
  find "$REPO" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
}

commit_all() {
  "${GITC[@]}" add -A -f -- .
  "${GITC[@]}" commit -q --allow-empty -m "$1"
}

echo "[1/5] base 커밋 생성 (${FROM})"
wipe_worktree
git -C "$UPSTREAM" archive --format=tar "$FROM" | tar -x -C "$REPO"
commit_all "base: upstream ${FROM} (${FROM_SHA})"

echo "[2/5] ours 커밋 생성 (포크 트리와 1:1 동기화)"
"${GITC[@]}" checkout -q -b ours base
# 오버레이가 아니라 동기화: base 트리를 통째로 비우고 포크 트리만 넣는다.
# 그래야 포크가 '삭제한' 파일이 base 사본으로 남지 않고, git add -A 가 그 삭제를 스테이징한다.
wipe_worktree
tar -C "$SRC" -cf - --no-recursion -T "$LOCAL_LIST" | tar -x -C "$REPO"
commit_all "ours: fork tree${LOCAL_REV:+ @ ${LOCAL_REV}} (${LOCAL})"

echo "[3/5] theirs 커밋 생성 (${TO})"
"${GITC[@]}" checkout -q -b theirs base
wipe_worktree
git -C "$UPSTREAM" archive --format=tar "$TO" | tar -x -C "$REPO"
commit_all "theirs: upstream ${TO} (${TO_SHA})"

# --- 검증: ours 가 포크 트리와 1:1 인가 -------------------------------------
echo "[4/5] 검증 — 포크 델타(추가/수정/삭제) 대조"

"${GITC[@]}" diff --name-status --no-renames base ours > "${REPORT}/base-to-ours.name-status.txt"
awk '$1=="D" {sub(/^D[ \t]+/, ""); print}' "${REPORT}/base-to-ours.name-status.txt" \
  | LC_ALL=C sort > "${REPORT}/deletions-actual.txt"
LC_ALL=C comm -23 "$BASE_LIST" "$LOCAL_LIST" > "${REPORT}/deletions-expected.txt"

"${GITC[@]}" diff --name-status --no-renames base theirs \
  | awk '$1=="A" {sub(/^A[ \t]+/, ""); print}' | LC_ALL=C sort > "${REPORT}/upstream-new-files.txt"

N_ADDED=$(awk '$1=="A"' "${REPORT}/base-to-ours.name-status.txt" | wc -l | tr -d ' ')
N_MODIFIED=$(awk '$1=="M"' "${REPORT}/base-to-ours.name-status.txt" | wc -l | tr -d ' ')
N_DEL_ACTUAL=$(wc -l < "${REPORT}/deletions-actual.txt" | tr -d ' ')
N_DEL_EXPECTED=$(wc -l < "${REPORT}/deletions-expected.txt" | tr -d ' ')
N_BASE=$(wc -l < "$BASE_LIST" | tr -d ' ')
N_LOCAL=$(wc -l < "$LOCAL_LIST" | tr -d ' ')
N_UPSTREAM_NEW=$(wc -l < "${REPORT}/upstream-new-files.txt" | tr -d ' ')

VERIFY_FAILED=0
# 삭제 집합만 보면 "포크 전용 파일이 ours 에서 조용히 누락"되는 경로를 못 잡는다.
# ours 트리를 로컬 파일 목록과 **전수 대조**해야 추가/수정/삭제/유실이 모두 덮인다.
"${GITC[@]}" ls-tree -r --name-only ours | LC_ALL=C sort > "${REPORT}/ours-files.txt"
if ! diff -u "$LOCAL_LIST" "${REPORT}/ours-files.txt" > "${REPORT}/tree-diff.txt"; then
  echo "검증 실패: ours 트리가 로컬 포크 트리와 1:1 이 아닙니다." >&2
  echo "  (< 는 로컬에만, > 는 ours 에만 있는 파일)" >&2
  head -40 "${REPORT}/tree-diff.txt" >&2
  exit 3
fi

if ! diff -u "${REPORT}/deletions-expected.txt" "${REPORT}/deletions-actual.txt" > "${REPORT}/deletions-diff.txt"; then
  VERIFY_FAILED=1
fi

echo "  base 파일수      : ${N_BASE}"
echo "  포크 파일수      : ${N_LOCAL}"
echo "  포크 델타        : 추가 ${N_ADDED} / 수정 ${N_MODIFIED} / 삭제 ${N_DEL_ACTUAL}"
echo "  삭제 대조        : 기대 ${N_DEL_EXPECTED} vs git 감지 ${N_DEL_ACTUAL}"
if (( N_DEL_ACTUAL > 0 )); then
  echo "  --- 포크가 삭제한 파일 (ours 에서 D 로 잡힘) ---"
  sed 's/^/    D  /' "${REPORT}/deletions-actual.txt"
fi
echo "  업스트림 신규    : ${N_UPSTREAM_NEW} (base..theirs 의 A — 클린 적용 대상, 검토 필요)"

if (( VERIFY_FAILED )); then
  echo
  echo "검증 실패: ours 가 포크 트리와 1:1 이 아닙니다. 차이:" >&2
  cat "${REPORT}/deletions-diff.txt" >&2
fi

if [[ -n "$EXPECT_DELETIONS" && "$N_DEL_ACTUAL" != "$EXPECT_DELETIONS" ]]; then
  echo "검증 실패: --expect-deletions ${EXPECT_DELETIONS} 인데 실제 삭제는 ${N_DEL_ACTUAL} 건입니다." >&2
  VERIFY_FAILED=1
fi

if (( VERIFY_FAILED )); then
  exit 3
fi
echo "  ✔ ours 커밋이 포크 트리와 1:1 입니다."
echo

# --- 3-way merge ------------------------------------------------------------
MERGE_RC=0
if (( VERIFY_ONLY )); then
  echo "[5/5] --verify-only 라 merge 는 건너뜁니다."
  : > "${REPORT}/conflicts.txt"
  : > "${REPORT}/merge-output.txt"
else
  echo "[5/5] 3-way merge 실행 (ours <- theirs)"
  "${GITC[@]}" checkout -q ours
  set +e
  "${GITC[@]}" merge --no-edit --no-ff theirs > "${REPORT}/merge-output.txt" 2>&1
  MERGE_RC=$?
  set -e

  "${GITC[@]}" status --porcelain \
    | awk '$1 ~ /^(DD|AU|UD|UA|DU|AA|UU)$/ {code=$1; $1=""; sub(/^ /, ""); print code" "$0}' \
    | LC_ALL=C sort > "${REPORT}/conflicts.txt"

  N_CONFLICT=$(wc -l < "${REPORT}/conflicts.txt" | tr -d ' ')
  if (( MERGE_RC != 0 && N_CONFLICT == 0 )); then
    echo "merge 가 충돌 이외의 이유로 실패했습니다:" >&2
    cat "${REPORT}/merge-output.txt" >&2
    exit 4
  fi

  if (( N_CONFLICT == 0 )); then
    echo "  충돌 없음 — 자동 병합 완료."
  else
    echo "  충돌 ${N_CONFLICT} 건:"
    describe_code() {
      case "$1" in
        UU) echo "양쪽 수정" ;;
        AA) echo "양쪽 신규(add/add)" ;;
        UD) echo "업스트림이 삭제, 우리는 수정" ;;
        DU) echo "우리가 삭제, 업스트림이 수정" ;;
        AU) echo "우리만 추가" ;;
        UA) echo "업스트림만 추가" ;;
        DD) echo "양쪽 삭제" ;;
        *) echo "$1" ;;
      esac
    }
    for code in UU AA UD DU AU UA DD; do
      files=$(awk -v c="$code" '$1==c {sub(/^[A-Z][A-Z][ \t]+/, ""); print}' "${REPORT}/conflicts.txt")
      [[ -z "$files" ]] && continue
      count=$(printf '%s\n' "$files" | wc -l | tr -d ' ')
      echo "    [${code}] $(describe_code "$code") — ${count}건"
      printf '%s\n' "$files" | sed 's/^/        /'
    done
  fi
fi

# --- 요약 -------------------------------------------------------------------
{
  echo "업스트림 3-way 병합 스캐폴드 요약"
  echo "생성시각   : $(date -Is)"
  echo "업스트림   : ${UPSTREAM}"
  echo "로컬포크   : ${LOCAL}${LOCAL_REV:+  (리비전 ${LOCAL_REV})}"
  echo "base       : ${FROM} (커밋 ${FROM_SHA})"
  echo "theirs     : ${TO} (커밋 ${TO_SHA})"
  echo "  ※ 원장에 적힌 SHA 가 annotated tag 오브젝트 ID 라면 값이 다를 수 있다(같은 ref)."
  echo "스캐폴드   : ${REPO}"
  echo
  echo "base 파일수 ${N_BASE} / 포크 파일수 ${N_LOCAL}"
  echo "포크 델타  : 추가 ${N_ADDED} / 수정 ${N_MODIFIED} / 삭제 ${N_DEL_ACTUAL} (기대 ${N_DEL_EXPECTED})"
  echo "업스트림 신규(base..theirs A): ${N_UPSTREAM_NEW}"
  if (( VERIFY_ONLY )); then
    echo "merge      : 건너뜀 (--verify-only)"
  else
    echo "충돌       : $(wc -l < "${REPORT}/conflicts.txt" | tr -d ' ')건 (report/conflicts.txt)"
  fi
  echo
  echo "포크가 삭제한 파일:"
  if [[ -s "${REPORT}/deletions-actual.txt" ]]; then
    sed 's/^/  /' "${REPORT}/deletions-actual.txt"
  else
    echo "  (없음)"
  fi
} > "${REPORT}/summary.txt"

echo
echo "리포트: ${REPORT}"
echo "스캐폴드 저장소: ${REPO}   (충돌 해소 후 병합 트리를 포크로 복사)"
if (( ! VERIFY_ONLY )); then
  cat <<EOF

다음 단계
  1) cd ${REPO} && git status          # 충돌 확인
  2) 충돌 해소 후 git add / git commit
  3) 병합 트리를 포크로 반영하기 전에 report/deletions-actual.txt 를 다시 확인한다.
     그 목록의 파일이 병합 결과에 되살아나 있으면 **의도적으로 지운 것**이므로 복사에서 제외한다.
EOF
fi
