#!/usr/bin/env bash
# 이미지 목록을 다시 적지 않는다. deploy-compose.sh가 Compose 정본을 해석한 결과만
# push하며, namespace/tag 변경은 이 스크립트의 명시적 CLI 인자로만 받는다.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
declare -a LIST_ARGS=(--list-images)
WITH_LATEST=0
USAGE="사용법: $0 [--namespace NAME] [--tag TAG|--dev] [--with-latest]"

while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --namespace|--tag)
      [[ "$#" -ge 2 ]] || { echo "${USAGE}" >&2; exit 2; }
      LIST_ARGS+=("$1" "$2")
      shift 2
      ;;
    --dev)
      LIST_ARGS+=(--dev)
      shift
      ;;
    --with-latest)
      WITH_LATEST=1
      shift
      ;;
    *)
      echo "${USAGE}" >&2
      exit 2
      ;;
  esac
done

EXPECTED_COUNT="$(grep -c . "${ROOT_DIR}/scripts/source-build-images.tsv")"
EXPECTED_REVISION="$(git -C "${ROOT_DIR}" rev-parse --verify HEAD)"
mapfile -t images < <("${ROOT_DIR}/scripts/deploy-compose.sh" "${LIST_ARGS[@]}")
if [[ "${#images[@]}" -ne "${EXPECTED_COUNT}" ]]; then
  echo "push할 source image 수가 계약(${EXPECTED_COUNT})과 다릅니다: ${#images[@]}" >&2
  exit 2
fi

for image in "${images[@]}"; do
  label="$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "${image}")"
  if [[ "${label}" != "${EXPECTED_REVISION}" ]]; then
    echo "source image revision 불일치: ${image}: ${label:-<empty>} != ${EXPECTED_REVISION}" >&2
    exit 1
  fi
  echo "==> ${image}"
  docker push "${image}"
  # 버전 태그 게시 때 같은 이미지를 latest로도 올린다(revision 대조는 위에서 끝남).
  if [[ "${WITH_LATEST}" == "1" ]]; then
    latest="${image%:*}:latest"
    if [[ "${latest}" != "${image}" ]]; then
      docker tag "${image}" "${latest}"
      docker push "${latest}"
    fi
  fi
done

echo "이미지 푸시 완료: revision=${EXPECTED_REVISION} images=${#images[@]}"
