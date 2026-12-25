#!/usr/bin/env bash
# 이미지 목록을 다시 적지 않는다. deploy-compose.sh가 Compose 정본을 해석한 결과만
# push하며, namespace/tag 변경은 이 스크립트의 명시적 CLI 인자로만 받는다.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -f "${SCRIPT_DIR}/lib/common.sh" ]]; then
  # shellcheck source=lib/common.sh
  source "${SCRIPT_DIR}/lib/common.sh"
  ROOT_DIR="$(mtd_repo_root)"
else
  ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
  mtd_sanitize_git_env() { unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE GIT_PREFIX; }
fi
if [[ -f "${SCRIPT_DIR}/lib/docker-images.sh" ]]; then
  # shellcheck source=lib/docker-images.sh
  source "${SCRIPT_DIR}/lib/docker-images.sh"
else
  mtd_count_source_images() { awk -F'\t' '$3 == "build" { count++ } END { print count + 0 }' "${1}"; }
  mtd_verify_image_revisions() { local expected="$1"; shift; local image label; for image in "$@"; do label="$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "${image}")"; if [[ "${label}" != "${expected}" ]]; then echo "source image revision 불일치: ${image}: ${label:-<empty>} != ${expected}" >&2; return 1; fi; done; }
  mtd_validate_push_with_latest() { if [[ "${1}" == "1" && ( -z "${2}" || "${2}" == "latest" || "${2}" == "dev" ) ]]; then echo "--with-latest는 버전 --tag(latest·dev 제외)와 함께만 쓸 수 있습니다" >&2; return 2; fi; }
fi
declare -a LIST_ARGS=(--list-images)
WITH_LATEST=0
TAG_GIVEN=""

while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --namespace|--tag)
      [[ "$#" -ge 2 ]] || { echo "사용법: $0 [--namespace NAME] [--tag TAG|--dev] [--with-latest]" >&2; exit 2; }
      LIST_ARGS+=("$1" "$2")
      [[ "$1" != "--tag" ]] || TAG_GIVEN="$2"
      shift 2
      ;;
    --dev)
      LIST_ARGS+=(--dev)
      TAG_GIVEN="dev"
      shift
      ;;
    --with-latest)
      WITH_LATEST=1
      shift
      ;;
    *)
      echo "사용법: $0 [--namespace NAME] [--tag TAG|--dev] [--with-latest]" >&2
      exit 2
      ;;
  esac
done

mtd_validate_push_with_latest "${WITH_LATEST}" "${TAG_GIVEN}" || exit 2

# 호출 환경의 저장소 지정 변수는 cwd/-C 를 무시한다 — 아래 git 판정이 이 저장소만 보게 한다.
mtd_sanitize_git_env
EXPECTED_REVISION="$(git -C "${ROOT_DIR}" rev-parse --verify HEAD)"
# source-build-images.tsv 의 build 행 수(deploy-compose.sh 의 고유 source image 목록)와 같아야 한다.
EXPECTED_IMAGE_COUNT="$(mtd_count_source_images "${ROOT_DIR}/scripts/source-build-images.tsv")"
# 목록 명령의 실패를 놓치지 않도록 프로세스 치환 대신 명령 치환으로 받는다.
image_list="$("${ROOT_DIR}/scripts/deploy-compose.sh" "${LIST_ARGS[@]}")"
mapfile -t images <<<"${image_list}"
if [[ -z "${image_list}" || "${#images[@]}" -ne "${EXPECTED_IMAGE_COUNT}" ]]; then
  echo "push할 source image 수가 계약과 다릅니다: ${#images[@]} != ${EXPECTED_IMAGE_COUNT}" >&2
  exit 2
fi

# 하나라도 revision이 다르면 아무것도 push하지 않도록 전부 먼저 확인한다.
mtd_verify_image_revisions "${EXPECTED_REVISION}" "${images[@]}" || exit 1

pushed=0
for image in "${images[@]}"; do
  echo "==> ${image}"
  if ! docker push "${image}"; then
    echo "이미지 푸시 실패: ${image} (완료 ${pushed}/${#images[@]})" >&2
    exit 1
  fi
  if [[ "${WITH_LATEST}" == "1" ]]; then
    latest_image="${image%:*}:latest"
    if ! docker tag "${image}" "${latest_image}" || ! docker push "${latest_image}"; then
      echo "latest 푸시 실패: ${latest_image} (완료 ${pushed}/${#images[@]})" >&2
      exit 1
    fi
  fi
  pushed=$((pushed + 1))
done

echo "이미지 푸시 완료: revision=${EXPECTED_REVISION} images=${pushed}"
