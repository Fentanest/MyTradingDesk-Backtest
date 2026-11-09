#!/usr/bin/env bash
# 소스 이미지 이름/빌드 집합은 deploy-compose.sh가 Compose 정본과 TSV를 대조한다.
# 이 호환 진입점은 명시적 CLI override를 그대로 넘겨 빌드한 뒤 같은 집합을 푸시한다.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
declare -a DEPLOY_ARGS=(--build-only)
declare -a PUSH_ARGS=()
WITH_LATEST=0
MULTI_ARCH=0
USAGE="사용법: $0 [--namespace NAME] [--tag TAG|--dev] [--no-cache] [--with-latest] [--multi-arch]"

while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --namespace|--tag)
      [[ "$#" -ge 2 ]] || { echo "${USAGE}" >&2; exit 2; }
      DEPLOY_ARGS+=("$1" "$2")
      PUSH_ARGS+=("$1" "$2")
      shift 2
      ;;
    --dev)
      DEPLOY_ARGS+=(--dev)
      PUSH_ARGS+=(--dev)
      shift
      ;;
    --with-latest)
      WITH_LATEST=1
      PUSH_ARGS+=(--with-latest)
      shift
      ;;
    --multi-arch)
      MULTI_ARCH=1
      DEPLOY_ARGS+=(--multi-arch)
      shift
      ;;
    --no-cache)
      DEPLOY_ARGS+=(--no-cache)
      shift
      ;;
    *)
      echo "${USAGE}" >&2
      exit 2
      ;;
  esac
done

"${ROOT_DIR}/scripts/deploy-compose.sh" "${DEPLOY_ARGS[@]}"
if [[ "${MULTI_ARCH}" == "1" ]]; then
  # bake --push가 이미 게시했다. latest는 레지스트리 안에서 매니페스트를 복사한다.
  if [[ "${WITH_LATEST}" == "1" ]]; then
    LIST_ARGS=(--list-images)
    for ((i = 0; i < ${#PUSH_ARGS[@]}; i++)); do
      [[ "${PUSH_ARGS[i]}" == "--with-latest" ]] || LIST_ARGS+=("${PUSH_ARGS[i]}")
    done
    while IFS= read -r image; do
      docker buildx imagetools create -t "${image%:*}:latest" "${image}"
    done < <("${ROOT_DIR}/scripts/deploy-compose.sh" "${LIST_ARGS[@]}")
  fi
  exit 0
fi
"${ROOT_DIR}/scripts/push-images.sh" "${PUSH_ARGS[@]}"
