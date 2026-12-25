#!/usr/bin/env bash
# 공개 Git 미러 생성기. `.gitattributes` 의 export-ignore 가 적용된 `git archive` 결과로
# 새 Git 저장소(또는 기존 미러 위 커밋)를 만든다. push 는 하지 않는다.
#   scripts/package-public.sh <출력 디렉터리>                 # 새 저장소, 단일 커밋
#   scripts/package-public.sh --onto <기존 미러 경로>          # 기존 미러의 내용을 교체하고 그 위에 커밋
# 받은 사람은 미러를 클론·pull 하므로 deploy-compose.sh 의 HEAD/revision 검사가 그대로 성립한다.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -f "${SCRIPT_DIR}/lib/common.sh" ]]; then
  # shellcheck source=lib/common.sh
  source "${SCRIPT_DIR}/lib/common.sh"
else
  # 단일 파일 미러에서도 Git 환경 격리를 유지하는 최소 대체 구현.
  mtd_sanitize_git_env() { unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE GIT_PREFIX; }
fi
# 호출 환경의 저장소 지정 변수가 -C/경로 인자를 무시하고 다른 저장소에 쓰는 것을 막는다.
mtd_sanitize_git_env

SOURCE_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
MODE=new
if [[ "${1:-}" == "--onto" ]]; then MODE=onto; shift; fi
OUT="${1:-}"
if [[ -z "${OUT}" || $# -ne 1 ]]; then
  echo "사용법: $0 <출력 디렉터리> | $0 --onto <기존 미러 경로>" >&2
  exit 2
fi

SRC_REV="$(git -C "${SOURCE_ROOT}" rev-parse --verify HEAD)"
if [[ -n "$(git -C "${SOURCE_ROOT}" status --porcelain --untracked-files=no)" ]]; then
  echo "원본 작업트리에 커밋되지 않은 추적 파일 변경이 있습니다. 커밋 후 다시 실행하세요." >&2
  exit 1
fi

if [[ "${MODE}" == new ]]; then
  if [[ -e "${OUT}" ]] && [[ -n "$(ls -A "${OUT}" 2>/dev/null)" ]]; then
    echo "출력 디렉터리가 비어 있지 않습니다: ${OUT}" >&2
    exit 1
  fi
  mkdir -p "${OUT}"
  git -C "${OUT}" init -q -b main
else
  [[ -d "${OUT}/.git" ]] || { echo "기존 미러가 Git 저장소가 아닙니다: ${OUT}" >&2; exit 1; }
  # 추적 파일만 비운다(.git 보존). 삭제된 파일도 미러에서 사라지게 한다.
  git -C "${OUT}" rm -r -q --ignore-unmatch -- . >/dev/null
  find "${OUT}" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf -- {} +
fi

git -C "${SOURCE_ROOT}" archive --format=tar HEAD | tar -x -C "${OUT}"

git -C "${OUT}" add -A -f   # 미러 쪽 .gitignore 에 걸리는 파일도 archive 내용 그대로 포함
if git -C "${OUT}" diff --cached --quiet; then
  echo "변경 없음: 기존 미러와 같은 내용입니다."
else
  git -C "${OUT}" \
    -c user.name="${GIT_AUTHOR_NAME:-mytradingdesk-public}" \
    -c user.email="${GIT_AUTHOR_EMAIL:-public@invalid}" \
    commit -q -m "public package from ${SRC_REV}"
fi

echo "공개 미러: ${OUT}"
echo "원본 revision: ${SRC_REV}"
echo "미러 HEAD: $(git -C "${OUT}" rev-parse --verify HEAD)"
echo "파일 수: $(git -C "${OUT}" ls-files | wc -l)"
echo "push 는 하지 않았습니다. 확인 후 직접 게시하세요."
