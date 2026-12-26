#!/usr/bin/env bash
# D577 R2-OBJ-03: unified cross-repo parity gate for WTS <-> BT.
#
# Usage: bash scripts/check-cross-repo-parity.sh <sibling-root> [--ref <git-ref>]
#
# Runs the Go svckit, Rust 0-diff and Rust semantic strategy parity gates, then
# verifies the byte-identical shared ops/Python scripts. In --ref mode sibling
# contents are read only through `git ls-tree` + `git show` (never `git archive`).
# A missing sibling root or unresolvable --ref is a graceful skip (exit 0).
set -euo pipefail

# Repository-selecting variables must not redirect git -C calls.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE GIT_PREFIX 2>/dev/null || true

usage() {
  echo "usage: bash scripts/check-cross-repo-parity.sh <sibling-root> [--ref <git-ref>]" >&2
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

guidance_missing_sibling() {
  echo "check-cross-repo-parity: sibling '$sibling_root' not found (independent repo checkout?); skipping parity check." >&2
}

if [ ! -d "$sibling_root" ]; then
  guidance_missing_sibling
  exit 0
fi

if [ -n "$sibling_ref" ]; then
  if ! git -C "$sibling_root" rev-parse --verify --quiet "${sibling_ref}^{commit}" >/dev/null 2>&1; then
    echo "check-cross-repo-parity: --ref '$sibling_ref' cannot be resolved in sibling '$sibling_root'; skipping parity check." >&2
    exit 0
  fi
fi

parity_args=("$sibling_root")
if [ -n "$sibling_ref" ]; then
  parity_args+=("--ref" "$sibling_ref")
fi

bash "${repo_root}/scripts/check-go-svckit-parity.sh" "${parity_args[@]}"
bash "${repo_root}/scripts/check-rust-0diff-parity.sh" "${parity_args[@]}"
python3 "${repo_root}/scripts/check-rust-strategy-parity.py" "${parity_args[@]}"

fail=0
fail_msg() {
  echo "check-cross-repo-parity: DRIFT: $*" >&2
  fail=1
}

tmp=$(mktemp -d "${TMPDIR:-/tmp}/cross-repo-parity.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

sibling_has() {
  local rel=$1
  if [ -n "$sibling_ref" ]; then
    [ -n "$(git -C "$sibling_root" ls-tree -r --name-only "$sibling_ref" -- "$rel" 2>/dev/null || true)" ]
  else
    [ -f "$sibling_root/$rel" ]
  fi
}

compare_file() {
  local rel=$1
  local local_path="$repo_root/$rel"
  if [ ! -f "$local_path" ]; then
    fail_msg "local file missing '$rel'"
    return
  fi
  if ! sibling_has "$rel"; then
    fail_msg "sibling missing '$rel'${sibling_ref:+ (ref '$sibling_ref')}"
    return
  fi
  if [ -n "$sibling_ref" ]; then
    if ! git -C "$sibling_root" show "${sibling_ref}:${rel}" >"$tmp/sibling" 2>/dev/null; then
      fail_msg "sibling ref '$sibling_ref' cannot show '$rel'"
      return
    fi
    if ! cmp -s "$local_path" "$tmp/sibling"; then
      fail_msg "byte mismatch '$rel' (ref '$sibling_ref')"
    fi
  else
    if ! cmp -s "$local_path" "$sibling_root/$rel"; then
      fail_msg "byte mismatch '$rel'"
    fi
  fi
}

# 1. Shared scripts/_mtd_common/*.py (dynamic both-direction inventory).
common_rel="scripts/_mtd_common"
if [ ! -d "$repo_root/$common_rel" ]; then
  fail_msg "local directory missing '$common_rel'"
else
  local_common=$(cd "$repo_root" && find "$common_rel" -maxdepth 1 -type f -name '*.py' -print | LC_ALL=C sort)
  if [ -n "$sibling_ref" ]; then
    sibling_common=$(git -C "$sibling_root" ls-tree -r --name-only "$sibling_ref" -- "$common_rel" 2>/dev/null | grep -E "^${common_rel}/[^/]+\.py$" | LC_ALL=C sort || true)
  elif [ -d "$sibling_root/$common_rel" ]; then
    sibling_common=$(cd "$sibling_root" && find "$common_rel" -maxdepth 1 -type f -name '*.py' -print | LC_ALL=C sort)
  else
    sibling_common=""
  fi
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if ! printf '%s\n' "$sibling_common" | grep -Fxq "$rel"; then
      fail_msg "sibling missing '$rel'${sibling_ref:+ (ref '$sibling_ref')}"
      continue
    fi
    compare_file "$rel"
  done <<< "$local_common"
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if ! printf '%s\n' "$local_common" | grep -Fxq "$rel"; then
      fail_msg "sibling has extra '$rel'${sibling_ref:+ (ref '$sibling_ref')}"
    fi
  done <<< "$sibling_common"
fi

# 1b. Shared scripts/lib/* (dynamic both-direction inventory, all regular files).
lib_rel="scripts/lib"
if [ ! -d "$repo_root/$lib_rel" ]; then
  fail_msg "local directory missing '$lib_rel'"
else
  local_lib=$(cd "$repo_root" && find "$lib_rel" -maxdepth 1 -type f -print | LC_ALL=C sort)
  if [ -n "$sibling_ref" ]; then
    sibling_lib=$(git -C "$sibling_root" ls-tree -r --name-only "$sibling_ref" -- "$lib_rel" 2>/dev/null | grep -E "^${lib_rel}/[^/]+$" | LC_ALL=C sort || true)
  elif [ -d "$sibling_root/$lib_rel" ]; then
    sibling_lib=$(cd "$sibling_root" && find "$lib_rel" -maxdepth 1 -type f -print | LC_ALL=C sort)
  else
    sibling_lib=""
  fi
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if ! printf '%s\n' "$sibling_lib" | grep -Fxq "$rel"; then
      fail_msg "sibling missing '$rel'${sibling_ref:+ (ref '$sibling_ref')}"
      continue
    fi
    compare_file "$rel"
  done <<< "$local_lib"
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if ! printf '%s\n' "$local_lib" | grep -Fxq "$rel"; then
      fail_msg "sibling has extra '$rel'${sibling_ref:+ (ref '$sibling_ref')}"
    fi
  done <<< "$sibling_lib"
fi

# 2. Parity wrapper scripts and shared Python/tooling scripts (0-diff).
fixed_files=(
  "scripts/check-cross-repo-parity.sh"
  "scripts/check-go-svckit-parity.sh"
  "scripts/check-rust-0diff-parity.sh"
  "scripts/check-rust-strategy-parity.py"
  "scripts/generate-official-calendar-html-entities.py"
  "scripts/n15-r1-t8452-wait-metrics.py"
  "apps/open-trading-api/backtester/validation/build_intraday_execution_manifest.py"
  "apps/open-trading-api/core-engine-rust/tools/normalize_candle_ts.py"
  "apps/open-trading-api/tools/capture_kis_fixtures.py"
  "apps/open-trading-api/tools/codegen/gen_intraday_evidence_bundle.py"
  "apps/open-trading-api/tools/n15-b1/run.py"
  "apps/open-trading-api/tools/n160a-preparation/build-fixtures.py"
  "apps/open-trading-api/tools/n160a-preparation/run.py"
  "apps/open-trading-api/tools/n160a-preparation/run-production.py"
  "apps/open-trading-api/tools/n160a-preparation/test_production_bundle.py"
  "apps/open-trading-api/tools/n17-cache/run-rust-cache.py"
  "scripts/tests/lib/test-assert.sh"
  "scripts/tests/test_check_public_push.py"
  "scripts/tests/test_mtd_common.py"
  "tests/architecture/_helpers.py"
  "tests/architecture/_public_package_helpers.py"
  "tests/agent_ops/test_agent_ops.py"
  "tests/e2e/support/n13-server-core.mjs"
)
for rel in "${fixed_files[@]}"; do
  compare_file "$rel"
done

# 3. .gitattributes export-ignore dev-tooling scripts. A public mirror clone has
# none of these local files; skip only in that case. Any locally present file
# must also exist and match in the sibling (ls-tree/show in --ref mode).
export_ignore_files=(
  "scripts/agent_ops.py"
  "scripts/codex_direct.py"
  "scripts/gemini_research.py"
)
local_export_present=()
for rel in "${export_ignore_files[@]}"; do
  if [ -f "$repo_root/$rel" ]; then
    local_export_present+=("$rel")
  fi
done
sibling_export_present=()
for rel in "${export_ignore_files[@]}"; do
  if sibling_has "$rel"; then
    sibling_export_present+=("$rel")
  fi
done
if [ "${#local_export_present[@]}" -eq 0 ]; then
  echo "check-cross-repo-parity: local export-ignore dev-tooling files absent (public mirror?); skipping those 3." >&2
elif [ "${#sibling_export_present[@]}" -eq 0 ]; then
  echo "check-cross-repo-parity: sibling export-ignore dev-tooling files absent (public mirror?); skipping those 3." >&2
else
  for rel in "${export_ignore_files[@]}"; do
    compare_file "$rel"
  done
fi

if [ "$fail" -ne 0 ]; then
  echo "check-cross-repo-parity: FAILED (sibling=$sibling_root${sibling_ref:+, ref=$sibling_ref})" >&2
  exit 1
fi

echo "check-cross-repo-parity: OK (shared _common, ops scripts, tools and export-ignore dev-tooling; sibling=$sibling_root${sibling_ref:+, ref=$sibling_ref})"
