#!/usr/bin/env bash
# 결론: 실제 nxt-archiver 서비스의 3층 bind를 임시 root와 network=none에서 검증한다.
# 기각: 라이브 로스터/CSV에 테스트 파일을 만들거나 넥스트레이드에 접속하는 스모크.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
smoke_root="$(mktemp -d /tmp/mtd-nxt-archiver-mounts.XXXXXX)"
project_name="mtd-nxt-archiver-mounts-${BASHPID}"

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  case "${smoke_root}" in
    /tmp/mtd-nxt-archiver-mounts.*)
      docker run --rm --network none \
        --volume "${smoke_root}:/cleanup" \
        python:3.12-alpine \
        find /cleanup -mindepth 1 -depth -delete || status=1
      rmdir "${smoke_root}" || status=1
      ;;
    *)
      echo "unexpected smoke root; cleanup refused: ${smoke_root}" >&2
      status=1
      ;;
  esac
  exit "${status}"
}
trap cleanup EXIT INT TERM

install -d -m 0755 \
  "${smoke_root}/archiver" \
  "${smoke_root}/archiver/diagnostics/nxt-archiver" \
  "${smoke_root}/diagnostics/nxt-archiver" \
  "${smoke_root}/equity/nxt/1m" \
  "${smoke_root}/equity/nxt/D" \
  "${smoke_root}/equity/nxt/W" \
  "${smoke_root}/equity/nxt/M" \
  "${smoke_root}/equity/nxt/Y"

export CANDLE_STORE_DATA_DIR="${smoke_root}/equity"
export NXT_ARCHIVER_DATA_DIR="${smoke_root}/archiver"
export DIAGNOSTICS_DATA_DIR="${smoke_root}/diagnostics"

compose=(
  docker compose
  --project-directory "${REPO_ROOT}"
  --project-name "${project_name}"
  --file "${REPO_ROOT}/docker-compose.yml"
  --file "${REPO_ROOT}/tests/compose/nxt-archiver-mount-smoke.yml"
)

"${compose[@]}" config --quiet
"${compose[@]}" run --rm --no-deps -T \
  --user "$(id -u):$(id -g)" \
  --entrypoint /bin/sh \
  nxt-archiver -ec '
roster=/app/data/candle-store/nxt/_roster.json
temporary=${roster}.tmp
printf "%s\n" "{\"smoke\":true}" > "${temporary}"
mv "${temporary}" "${roster}"
test "$(cat "${roster}")" = "{\"smoke\":true}"
rm "${roster}"

if touch /app/data/candle-store/.must-stay-read-only; then
  echo "equity root unexpectedly writable" >&2
  exit 21
fi
for bucket in 1m D W M Y; do
  if touch "/app/data/candle-store/nxt/${bucket}/.must-stay-read-only"; then
    echo "NXT CSV bucket unexpectedly writable: ${bucket}" >&2
    exit 22
  fi
done
'

if find "${smoke_root}/equity" -type f -print -quit | grep -q .; then
  echo "mount smoke left an unexpected file behind" >&2
  exit 23
fi

echo "nxt-archiver mount smoke: roster atomic replace PASS, equity root RO PASS, NXT CSV buckets RO PASS, network none"
