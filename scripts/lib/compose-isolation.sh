#!/usr/bin/env bash
# Shared isolated-Compose test helpers: ephemeral root cleanup and config contract.
# Keep this file byte-for-byte identical between WTS and BT.

mtd_isolation_mktemp() {
  local template="$1"
  mktemp -d "${template}"
}

mtd_isolation_trap() {
  trap "$1" EXIT INT TERM
}

# Remove an isolated root only when it matches the exact /tmp prefix pattern.
# Uses an empty-network container so root-owned files can be deleted safely.
mtd_remove_isolated_root() {
  local root="$1" pattern="$2" image="$3" refused_message="$4"
  local status=0
  case "${root}" in
    ${pattern})
      docker run --rm --network none \
        --volume "${root}:/cleanup" \
        "${image}" \
        find /cleanup -mindepth 1 -depth -delete || status=1
      rmdir "${root}" || status=1
      ;;
    *)
      echo "${refused_message} ${root}" >&2
      status=1
      ;;
  esac
  return "${status}"
}

# Assert the rendered Compose service set has no host ports and read-only rootfs.
mtd_compose_assert_services() {
  python3 - "$@" <<'PY'
import json
import sys

expected = set(sys.argv[1:])
config = json.load(sys.stdin)
services = config["services"]
assert set(services) == expected
for name, service in services.items():
    assert not service.get("ports"), f"{name}: host port publication is forbidden"
    assert service.get("read_only") is True, f"{name}: read_only rootfs is required"
PY
}

# Cleanup trap helper for isolated Compose runs: dump diagnostics on failure,
# tear down containers/volumes, remove the isolated root, and propagate exit code.
mtd_compose_isolation_cleanup() {
  local status="$1" root="$2" pattern="$3" image="$4" refused_message="$5"
  shift 5
  trap - EXIT INT TERM
  if (( status != 0 )); then
    "$@" ps || true
    "$@" logs --no-color --tail 200 || true
  fi
  "$@" down --volumes --remove-orphans || true
  mtd_remove_isolated_root "${root}" "${pattern}" "${image}" "${refused_message}" || status=1
  exit "${status}"
}
