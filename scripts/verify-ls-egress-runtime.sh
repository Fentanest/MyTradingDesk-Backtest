#!/usr/bin/env bash
# P8 runtime gate: project-scoped owner mount metadata; never read secret values.
set -euo pipefail
PROJECT_ROOT="${LS_EGRESS_PROJECT_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
# shellcheck source=lib/docker-runtime-gate.sh
source "${PROJECT_ROOT}/scripts/lib/docker-runtime-gate.sh"
PROJECT_NAME="$(mtd_runtime_project_name "${PROJECT_ROOT}" "mtd-backtest")"
EXPECTED_REVISION="${1:-}"
cd "$PROJECT_ROOT"
coordinator_container="$(mtd_runtime_single_container "${PROJECT_NAME}" ls-coordinator)" || exit 5
coordinator_id="$(docker inspect -f '{{.Id}}' "$coordinator_container")"
if declare -F mtd_runtime_list_running_containers >/dev/null 2>&1; then
  mapfile -t running_containers < <(mtd_runtime_list_running_containers "${PROJECT_NAME}")
else
  mapfile -t running_containers < <(docker ps -q --filter label=com.docker.compose.project=mtd-backtest)
fi
owners=0
for container in "${running_containers[@]}"; do
  container_id="$(docker inspect -f '{{.Id}}' "$container")"
  mounts="$(docker inspect -f '{{json .Mounts}}' "$container")"
  owner_mounts="$(python3 -c '
import json, os, sys
container, owner, root = sys.argv[1:]
expected_source = os.path.normpath(os.path.join(root, "data/secrets/ls-coordinator/credentials"))
expected_destination = "/run/credentials/ls-coordinator"
def overlaps(left, right):
    return left == right or left.startswith(right + "/") or right.startswith(left.rstrip("/") + "/")
count = 0
for mount in json.load(sys.stdin):
    source = os.path.normpath(mount.get("Source", ""))
    destination = os.path.normpath(mount.get("Destination", ""))
    if not (overlaps(source, expected_source) or overlaps(destination, expected_destination)):
        continue
    if container != owner:
        sys.exit("runtime gate: LS credentials mounted by non-owner")
    if (source != expected_source or destination != expected_destination
            or mount.get("Type") != "bind" or mount.get("RW") is not False):
        sys.exit("runtime gate: LS owner requires exact credential source/destination read-only bind")
    count += 1
print(count)
' "$container_id" "$coordinator_id" "$PROJECT_ROOT" <<<"$mounts")" || exit 5
  owners=$((owners + owner_mounts))
done
[ "$owners" -eq 1 ] || { echo "runtime gate: expected one read-only LS owner mount" >&2; exit 5; }
if [ -n "$EXPECTED_REVISION" ]; then
  lean_container="$(docker compose -p mtd-backtest ps -q lean-backtester)"
  [ -n "$lean_container" ] && [ "$(wc -w <<<"$lean_container")" -eq 1 ] || exit 6
  revision="$(docker inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$lean_container")"
  [ "$revision" = "$EXPECTED_REVISION" ] || { echo "runtime gate: lean-backtester revision mismatch" >&2; exit 6; }
fi
echo "LS runtime owner mount gate OK (credential readiness is checked by coordinator)"
