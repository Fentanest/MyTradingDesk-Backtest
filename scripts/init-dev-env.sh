#!/usr/bin/env bash
# Track 8 결론: .env가 없을 때 example을 보존 복사하고, 모든 Compose 프로필의
# project-local bind source를 실측해 디렉터리를 준비한 뒤, 런타임 token 생성은
# 기존 정본 provision-runtime-secrets.sh에, owner credential 최초 이관은 별도
# allowlist materializer에 위임한다.
# 기각: volume 경로 명시 목록은 Compose와 드리프트하고, secret 로직 복제는 정본을
# 둘로 만들므로 두 방식 모두 사용하지 않는다.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -f "${SCRIPT_DIR}/lib/common.sh" ]]; then
  # shellcheck source=lib/common.sh
  source "${SCRIPT_DIR}/lib/common.sh"
  PROJECT_ROOT="$(mtd_repo_root)"
else
  PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
fi
# Resolve the Compose project name from the top-level `name:` when present
# (BT uses mtd-backtest); WTS keeps the default directory-derived project.
COMPOSE_PROJECT_NAME="${COMPOSE_PROJECT_NAME:-$(awk '/^name:/ {print $2; exit}' "${PROJECT_ROOT}/docker-compose.yml" 2>/dev/null || true)}"
COMPOSE_PROJECT_ARGS=()
[[ -z "${COMPOSE_PROJECT_NAME}" ]] || COMPOSE_PROJECT_ARGS=(-p "${COMPOSE_PROJECT_NAME}")

COMPOSE_CONFIG_JSON="$(mktemp "${TMPDIR:-/tmp}/mtd-compose.XXXXXX.json")"
trap 'rm -f -- "${COMPOSE_CONFIG_JSON}"' EXIT

command -v docker >/dev/null 2>&1 || {
  printf '%s\n' "docker 명령을 찾을 수 없습니다." >&2
  exit 2
}
command -v python3 >/dev/null 2>&1 || {
  printf '%s\n' "python3 명령을 찾을 수 없습니다." >&2
  exit 2
}

if [[ ! -e "${PROJECT_ROOT}/.env" ]]; then
  install -m 0640 "${PROJECT_ROOT}/.env.example" "${PROJECT_ROOT}/.env"
elif [[ ! -f "${PROJECT_ROOT}/.env" ]]; then
  printf '%s\n' ".env가 일반 파일이 아닙니다." >&2
  exit 2
fi

docker compose "${COMPOSE_PROJECT_ARGS[@]}" \
  --project-directory "${PROJECT_ROOT}" \
  --file "${PROJECT_ROOT}/docker-compose.yml" \
  --profile '*' \
  config --format json > "${COMPOSE_CONFIG_JSON}"

python3 - "${PROJECT_ROOT}" "${COMPOSE_CONFIG_JSON}" <<'PY'
from __future__ import annotations

import json
from pathlib import Path
import sys


project_root = Path(sys.argv[1]).resolve()
config = json.loads(Path(sys.argv[2]).read_text(encoding="utf-8"))
bind_sources: set[Path] = set()

for service in config.get("services", {}).values():
    for volume in service.get("volumes", []):
        if volume.get("type") != "bind" or not volume.get("source"):
            continue
        source = Path(volume["source"]).resolve(strict=False)
        try:
            source.relative_to(project_root)
        except ValueError:
            continue
        if source != project_root:
            bind_sources.add(source)

directory_count = 0
for source in sorted(bind_sources):
    if source.exists() and not source.is_dir():
        continue
    source.mkdir(parents=True, exist_ok=True)
    directory_count += 1

print(f"compose bind directories ready ({directory_count} paths)")
PY

(
  cd "${PROJECT_ROOT}"
  "${PROJECT_ROOT}/scripts/provision-runtime-secrets.sh"
  python3 "${PROJECT_ROOT}/scripts/materialize-owner-secret-files.py"
)

printf '%s\n' "development environment ready"
