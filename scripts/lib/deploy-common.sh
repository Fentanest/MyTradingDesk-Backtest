#!/usr/bin/env bash
# Shared deploy-compose.sh framework helpers.
# Keep this file byte-for-byte identical between WTS and BT.
# Callers set MODE/MODE_WAS_SET/OVERRIDE_FILE/EXPECTED_REVISION/UNIQUE_IMAGES/
# BUILD_SERVICES and provide usage()/compose().

mtd_deploy_set_mode() {
  if [[ "${MODE_WAS_SET:-0}" == "1" ]]; then
    echo "실행 모드는 하나만 지정할 수 있습니다" >&2
    usage
    exit 2
  fi
  MODE="$1"
  MODE_WAS_SET=1
}

mtd_deploy_cleanup_override_file() {
  if [[ -n "${OVERRIDE_FILE:-}" && -f "${OVERRIDE_FILE}" ]]; then
    rm -f -- "${OVERRIDE_FILE}"
  fi
}

mtd_deploy_verify_images() {
  local image
  for image in "${!UNIQUE_IMAGES[@]}"; do
    mtd_verify_image_revisions "${EXPECTED_REVISION}" "${image}" || exit 1
  done
}

mtd_deploy_verify_running_containers() {
  local service container_id label state
  for service in "${BUILD_SERVICES[@]}"; do
    container_id="$(compose ps --all --quiet "${service}")"
    if [[ -z "${container_id}" || "${container_id}" == *$'\n'* ]]; then
      echo "실행 source container를 하나로 확정할 수 없습니다: ${service}" >&2
      exit 1
    fi
    state="$(docker inspect --format '{{.State.Status}}' "${container_id}")"
    label="$(docker inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "${container_id}")"
    if [[ "${state}" != "running" || "${label}" != "${EXPECTED_REVISION}" ]]; then
      echo "실행 source container 검증 실패: ${service}: state=${state} revision=${label:-<empty>}" >&2
      exit 1
    fi
  done
}

mtd_deploy_wait_for_coordinator_ready() {
  local timeout="$1" ready_message="$2" exited_message="$3" timeout_message="$4"
  local container_id health deadline
  deadline=$((SECONDS + timeout))
  while (( SECONDS < deadline )); do
    container_id="$(compose ps --all --quiet ls-coordinator)"
    if [[ -n "${container_id}" && "${container_id}" != *$'\n'* ]]; then
      health="$(docker inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' "${container_id}")"
      if [[ "${health}" == "healthy" ]]; then
        printf '%s container=%s\n' "${ready_message}" "${container_id:0:12}"
        return 0
      fi
      if [[ "${health}" == "exited" || "${health}" == "dead" ]]; then
        printf '%s state=%s\n' "${exited_message}" "${health}" >&2
        return 1
      fi
    fi
    sleep 2
  done
  echo "${timeout_message}" >&2
  return 1
}
