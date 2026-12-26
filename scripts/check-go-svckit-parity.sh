#!/usr/bin/env bash
# Permanent Go svckit/shared-file parity gate between the WTS and BT repos.
#
# Usage: bash scripts/check-go-svckit-parity.sh <sibling-root> [--ref <git-ref>]
#
# Verifies every file under apps/open-trading-api/pkg/svckit plus the shared
# Go files. In --ref mode only `git -C <sibling-root> ls-tree`
# and `git -C <sibling-root> show` are used (never `git archive`, R2-OBJ-03).
# A sibling mirror that has no pkg/svckit exits 0 with guidance.
set -euo pipefail

usage() {
  echo "usage: bash scripts/check-go-svckit-parity.sh <sibling-root> [--ref <git-ref>]" >&2
  exit 2
}

if [ "$#" -lt 1 ]; then
  usage
fi
sibling_root=$1
shift
sibling_ref=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --ref)
      if [ "$#" -lt 2 ] || [ -n "$sibling_ref" ]; then
        usage
      fi
      sibling_ref=$2
      if [ -z "$sibling_ref" ]; then
        usage
      fi
      shift 2
      ;;
    *)
      usage
      ;;
  esac
done
if [ -z "$sibling_root" ]; then
  usage
fi

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd "$script_dir/.." && pwd)
svckit_rel="apps/open-trading-api/pkg/svckit"
shared_rels=(
  "apps/open-trading-api/api-gateway-go/handlers/strategy_compat.go"
  "apps/open-trading-api/api-gateway-go/handlers/market_calendar_kr_exact.go"
  "apps/open-trading-api/api-gateway-go/auth/collection_recovery.go"
  "apps/open-trading-api/ls-coordinator/response_spacing.go"
  "apps/open-trading-api/api-gateway-go/internal/brokerauth/observer.go"
)

guidance() {
  echo "check-go-svckit-parity: sibling '$sibling_root' has no '$svckit_rel' (independent public mirror clone?); skipping parity check." >&2
}

if [ ! -d "$sibling_root" ]; then
  guidance
  exit 0
fi
if [ ! -d "$repo_root/$svckit_rel" ]; then
  echo "check-go-svckit-parity: local '$svckit_rel' is missing" >&2
  exit 1
fi

fail=0
fail_msg() {
  echo "check-go-svckit-parity: DRIFT: $*" >&2
  fail=1
}

local_list=$(cd "$repo_root" && find "$svckit_rel" -type f -print | LC_ALL=C sort)

if [ -z "$sibling_ref" ]; then
  if [ ! -d "$sibling_root/$svckit_rel" ]; then
    guidance
    exit 0
  fi
  sibling_list=$(cd "$sibling_root" && find "$svckit_rel" -type f -print | LC_ALL=C sort)
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if [ ! -f "$sibling_root/$rel" ]; then
      fail_msg "sibling missing '$rel'"
      continue
    fi
    if ! cmp -s "$repo_root/$rel" "$sibling_root/$rel"; then
      fail_msg "byte mismatch '$rel'"
    fi
  done <<< "$local_list"
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if [ ! -f "$repo_root/$rel" ]; then
      fail_msg "sibling has extra '$rel'"
    fi
  done <<< "$sibling_list"
  for rel in "${shared_rels[@]}"; do
    if [ ! -f "$repo_root/$rel" ]; then
      fail_msg "local shared file missing '$rel'"
      continue
    fi
    if [ ! -f "$sibling_root/$rel" ]; then
      fail_msg "sibling missing shared file '$rel'"
      continue
    fi
    if ! cmp -s "$repo_root/$rel" "$sibling_root/$rel"; then
      fail_msg "byte mismatch '$rel'"
    fi
  done
  svckit_count=$(printf '%s\n' "$local_list" | grep -c . || true)
  shared_count=${#shared_rels[@]}
else
  tree_listing=$(git -C "$sibling_root" ls-tree -r --name-only "$sibling_ref" -- "$svckit_rel" 2>/dev/null || true)
  if [ -z "$tree_listing" ]; then
    guidance
    exit 0
  fi
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/go-svckit-parity.XXXXXX")
  trap 'rm -rf "$tmp"' EXIT

  declare -A sibling_files=()
  sibling_list=$(
    while IFS= read -r path; do
      [ -n "$path" ] || continue
      if [[ "$path" == "$svckit_rel/"* ]]; then
        printf '%s\n' "$path"
      fi
    done <<< "$tree_listing" | LC_ALL=C sort
  )
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    sibling_files["$rel"]=1
  done <<< "$sibling_list"

  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if [ -z "${sibling_files[$rel]:-}" ]; then
      fail_msg "sibling ref '$sibling_ref' missing '$rel'"
      continue
    fi
    if ! git -C "$sibling_root" show "${sibling_ref}:${rel}" >"$tmp/sibling" 2>/dev/null; then
      fail_msg "sibling ref '$sibling_ref' cannot show '$rel'"
      continue
    fi
    if ! cmp -s "$repo_root/$rel" "$tmp/sibling"; then
      fail_msg "byte mismatch '$rel' (ref '$sibling_ref')"
    fi
  done <<< "$local_list"
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if [ ! -f "$repo_root/$rel" ]; then
      fail_msg "sibling ref '$sibling_ref' has extra '$rel'"
    fi
  done <<< "$sibling_list"

  for rel in "${shared_rels[@]}"; do
    if [ ! -f "$repo_root/$rel" ]; then
      fail_msg "local shared file missing '$rel'"
      continue
    fi
    if [ -z "$(git -C "$sibling_root" ls-tree -r --name-only "$sibling_ref" -- "$rel" 2>/dev/null || true)" ]; then
      fail_msg "sibling ref '$sibling_ref' missing shared file '$rel'"
      continue
    fi
    if ! git -C "$sibling_root" show "${sibling_ref}:${rel}" >"$tmp/sibling" 2>/dev/null; then
      fail_msg "sibling ref '$sibling_ref' cannot show shared file '$rel'"
      continue
    fi
    if ! cmp -s "$repo_root/$rel" "$tmp/sibling"; then
      fail_msg "byte mismatch '$rel' (ref '$sibling_ref')"
    fi
  done
  svckit_count=$(printf '%s\n' "$local_list" | grep -c . || true)
  shared_count=${#shared_rels[@]}
fi

if [ "$fail" -ne 0 ]; then
  echo "check-go-svckit-parity: FAILED (sibling=$sibling_root${sibling_ref:+, ref=$sibling_ref})" >&2
  exit 1
fi

echo "check-go-svckit-parity: OK ($svckit_count pkg/svckit files, $shared_count shared Go files; sibling=$sibling_root${sibling_ref:+, ref=$sibling_ref})"
