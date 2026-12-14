#!/usr/bin/env bash
# Usage: bash apps/open-trading-api/scripts/check-frontend-shared-drift.sh <sibling-root> [--ref <git-ref>]
set -eu

if [[ $# -ne 1 && ! ( $# -eq 3 && "$2" == "--ref" ) ]]; then
  echo "Usage: $0 <sibling-root> [--ref <git-ref>]" >&2
  exit 2
fi

local_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../.." && pwd)"
local_fs="$local_root/apps/open-trading-api/frontend-shared"
local_src="$local_fs/src"
sibling_root="$1"
sibling_ref="${3:-}"
fs_rel="apps/open-trading-api/frontend-shared"

# WTS 전용 파일 허용목록. BT 에는 없는 WTS 화면·캐시 파일이며, 그 밖의 모든
# 공유 파일은 양쪽이 바이트 동일해야 한다(구 4파일 하드코딩 목록이
# yamlSerializer.test.ts 누락을 놓친 원인의 재발 방지).
wts_only_allowed=(
  cache/session-cache.ts
  nav/GlobalNavRail.tsx
  nav/ServiceSwitcher.tsx
  nav/services.ts
  types/builder-shared.ts
  utils/technical-indicators.ts
)

# BT 판별은 backtester/frontend(백테스트 프런트) 존재 여부로 한다. WTS 도
# backtester/templates 를 공유하므로 디렉터리 이름만으로는 구분할 수 없다.
local_is_bt=0
if [[ -d "$local_root/apps/open-trading-api/backtester/frontend" ]]; then
  local_is_bt=1
fi
sibling_is_bt=0

if [[ -z "$sibling_ref" ]]; then
  sibling_fs="$sibling_root/$fs_rel"
  sibling_src="$sibling_fs/src"
  if [[ ! -d "$sibling_src" ]]; then
    echo "⏭️ frontend-shared cross-repo drift: 형제 디렉터리 없음($sibling_src) — 건너뜀"
    exit 0
  fi
  if [[ -d "$sibling_root/apps/open-trading-api/backtester/frontend" ]]; then
    sibling_is_bt=1
  fi
else
  if ! git -C "$sibling_root" rev-parse --verify "${sibling_ref}:$fs_rel/src" >/dev/null 2>&1; then
    echo "⏭️ frontend-shared cross-repo drift: 형제 ref 없음(${sibling_root}@${sibling_ref}) — 건너뜀"
    exit 0
  fi
  tmp_dir="$(mktemp -d)"
  trap 'rm -rf "$tmp_dir"' EXIT
  archive_paths=("$fs_rel/src")
  if git -C "$sibling_root" cat-file -e "${sibling_ref}:$fs_rel/tsconfig.json" 2>/dev/null; then
    archive_paths+=("$fs_rel/tsconfig.json")
  fi
  git -C "$sibling_root" archive "$sibling_ref" "${archive_paths[@]}" | tar -x -C "$tmp_dir"
  sibling_fs="$tmp_dir/$fs_rel"
  sibling_src="$sibling_fs/src"
  if git -C "$sibling_root" cat-file -e "${sibling_ref}:apps/open-trading-api/backtester/frontend/package.json" 2>/dev/null; then
    sibling_is_bt=1
  fi
fi

is_wts_only() {
  local item
  for item in "${wts_only_allowed[@]}"; do
    [[ "$item" == "$1" ]] && return 0
  done
  return 1
}

status=0
checked=0
allowed_only=0

while IFS= read -r rel; do
  [[ -n "$rel" ]] || continue
  if [[ -f "$local_src/$rel" && -f "$sibling_src/$rel" ]]; then
    if cmp -s -- "$local_src/$rel" "$sibling_src/$rel"; then
      checked=$((checked + 1))
    else
      echo "frontend-shared drift: $rel" >&2
      status=1
    fi
  elif [[ -f "$local_src/$rel" ]]; then
    if [[ $local_is_bt -eq 0 ]] && is_wts_only "$rel"; then
      allowed_only=$((allowed_only + 1))
    else
      echo "frontend-shared missing in sibling: $rel" >&2
      status=1
    fi
  else
    if [[ $sibling_is_bt -eq 0 ]] && is_wts_only "$rel"; then
      allowed_only=$((allowed_only + 1))
    else
      echo "frontend-shared missing locally: $rel" >&2
      status=1
    fi
  fi
done < <(
  {
    (cd "$local_src" && find . -type f)
    (cd "$sibling_src" && find . -type f)
  } | sed 's|^\./||' | LC_ALL=C sort -u
)

if [[ -f "$local_fs/tsconfig.json" && -f "$sibling_fs/tsconfig.json" ]]; then
  if cmp -s -- "$local_fs/tsconfig.json" "$sibling_fs/tsconfig.json"; then
    checked=$((checked + 1))
  else
    echo "frontend-shared drift: tsconfig.json" >&2
    status=1
  fi
fi

if [[ $status -eq 0 ]]; then
  echo "frontend-shared: ${checked} files match byte-for-byte (${allowed_only} WTS-only allowlisted)"
fi
exit "$status"
