#!/usr/bin/env bash
# Shared image-revision and CLI validation helpers.
# Keep this file byte-for-byte identical between WTS and BT.

# Count `build` rows in source-build-images.tsv (one unique source image each).
mtd_count_source_images() {
  local tsv="$1"
  awk -F'\t' '$3 == "build" { count++ } END { print count + 0 }' "${tsv}"
}

# Verify every image's org.opencontainers.image.revision label matches the expected HEAD.
mtd_verify_image_revisions() {
  local expected="$1"
  shift
  local image label
  for image in "$@"; do
    label="$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "${image}")"
    if [[ "${label}" != "${expected}" ]]; then
      echo "source image revision 불일치: ${image}: ${label:-<empty>} != ${expected}" >&2
      return 1
    fi
  done
}

mtd_validate_image_namespace() {
  local namespace="$1"
  if [[ ! "${namespace}" =~ ^[A-Za-z0-9._/-]+$ || "${namespace}" == /* || "${namespace}" == */ || "${namespace}" == *//* ]]; then
    echo "잘못된 이미지 namespace입니다: ${namespace}" >&2
    return 2
  fi
}

mtd_validate_image_tag() {
  local tag="$1"
  if [[ -n "${tag}" && ! "${tag}" =~ ^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$ ]]; then
    echo "잘못된 이미지 tag입니다: ${tag}" >&2
    return 2
  fi
}

mtd_reject_legacy_image_envs() {
  local legacy_key
  for legacy_key in IMAGE_NAMESPACE IMAGE_TAG IMAGE_PULL_POLICY NO_CACHE; do
    if [[ -n "${!legacy_key:-}" ]]; then
      echo "${legacy_key} 환경변수 override는 지원하지 않습니다. 명시적 CLI 인자를 사용하세요." >&2
      return 2
    fi
  done
}

# Multi-arch bake --with-latest needs both multi-arch mode and a version tag.
mtd_validate_bake_with_latest() {
  local with_latest="$1" multi_arch="$2" tag="$3"
  if [[ "${with_latest}" == "1" ]]; then
    if [[ "${multi_arch}" != "1" || -z "${tag}" || "${tag}" == "latest" || "${tag}" == "dev" ]]; then
      echo "--with-latest는 --multi-arch와 버전 --tag(latest·dev 제외)가 함께 필요합니다" >&2
      return 2
    fi
  fi
}

# Push-only --with-latest guard (caller already resolved --dev to the tag).
mtd_validate_push_with_latest() {
  local with_latest="$1" tag="$2"
  if [[ "${with_latest}" == "1" && ( -z "${tag}" || "${tag}" == "latest" || "${tag}" == "dev" ) ]]; then
    echo "--with-latest는 버전 --tag(latest·dev 제외)와 함께만 쓸 수 있습니다" >&2
    return 2
  fi
}

mtd_latest_image_tag() {
  local image="$1"
  printf '%s\n' "${image%:*}:latest"
}
