#!/usr/bin/env bash
# Shared runtime-gate helpers: Compose project detection and container lookups.
# Keep this file byte-for-byte identical between WTS and BT.

# Prefer the Compose top-level `name:` and fall back to the repository hint.
mtd_runtime_project_name() {
  local root="$1" fallback="$2" name
  name="$(awk '/^name:/ {print $2; exit}' "${root}/docker-compose.yml" 2>/dev/null || true)"
  case "${name}" in
    "") printf '%s\n' "${fallback}" ;;
    *) printf '%s\n' "${name}" ;;
  esac
}

# Require exactly one container id for a Compose service.
mtd_runtime_single_container() {
  local project="$1" service="$2" container
  container="$(docker compose -p "${project}" ps -q "${service}")"
  [ -n "${container}" ] && [ "$(wc -w <<<"${container}")" -eq 1 ] || {
    echo "runtime gate: expected exactly one active ${service} container" >&2
    return 5
  }
  printf '%s\n' "${container}"
}

# List running container ids in the project.
mtd_runtime_list_running_containers() {
  local project="$1"
  docker ps -q --filter "label=com.docker.compose.project=${project}"
}
