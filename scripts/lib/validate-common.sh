#!/usr/bin/env bash
# Shared validate-all.sh helpers.
# Keep this file byte-for-byte identical between WTS and BT.

# TZ 행렬 증거 폴더는 실행 시각(UTC, YYYYMMDDTHHMMSSZ) 이름으로 쌓인다. 시작할 때
# 14일 지난 실행 폴더만 지운다. 위치·이름 패턴이 맞는 실제 폴더만 대상으로 하고,
# 심볼릭 링크는 따라가지 않으며 그 밖 경로는 건드리지 않는다.
prune_old_tz_evidence() {
  local base="$1" entry name
  [[ -d "${base}" && ! -L "${base}" ]] || return 0
  while IFS= read -r entry; do
    name="${entry##*/}"
    [[ -d "${entry}" && ! -L "${entry}" ]] || continue
    [[ "${name}" =~ ^[0-9]{8}T[0-9]{6}Z$ ]] || continue
    rm -rf -- "${entry}"
  done < <(find "${base}" -mindepth 1 -maxdepth 1 -type d -mtime +14 -print 2>/dev/null)
}

# validation_tmp/GOCACHE isolation shared by both validation modes.
mtd_validate_init_cache() {
  validation_tmp="$(mktemp -d "${TMPDIR:-/tmp}/validate-all.XXXXXX")"
  trap 'rm -rf "${validation_tmp}"' EXIT
  validation_go_cache="${MTD_GO_CACHE:-${validation_tmp}/go-build}"
  mkdir -p "${validation_go_cache}"
  export GOCACHE="${validation_go_cache}"
}

run_step() {
  local label="$1"
  shift
  echo
  echo "════ ${label}"
  "$@"
}

run_in_dir() {
  local label="$1"
  local directory="$2"
  shift 2
  echo
  echo "════ ${label}"
  (cd "${ROOT}/${directory}" && "$@")
}
