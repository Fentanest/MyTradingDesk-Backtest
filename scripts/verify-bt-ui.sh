#!/usr/bin/env bash
# Read-only BT UI regression gate launcher.
#
# Locates a locally installed `playwright` module without hard-coded host paths,
# injects its node_modules directory through NODE_PATH, and runs the Playwright
# regression script against BT_UI_URL (default http://127.0.0.1:8081).
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/.." && pwd)"

node_modules_paths=()

add_candidate() {
  local dir="${1:-}"
  [[ -n "$dir" && -f "$dir/playwright/package.json" ]] || return 0
  local existing
  for existing in "${node_modules_paths[@]:-}"; do
    [[ -n "$existing" && "$existing" == "$dir" ]] && return 0
  done
  node_modules_paths+=("$dir")
}

# 1) Existing NODE_PATH entries.
if [[ -n "${NODE_PATH:-}" ]]; then
  IFS=':' read -r -a existing_entries <<< "$NODE_PATH"
  for entry in "${existing_entries[@]}"; do
    add_candidate "$entry"
  done
fi

# 2) Repository and main-worktree tests/e2e node_modules.
add_candidate "$repo_root/tests/e2e/node_modules"
if command -v git >/dev/null 2>&1; then
  if common_dir="$(git -C "$repo_root" rev-parse --git-common-dir 2>/dev/null)"; then
    case "$common_dir" in
      /*) ;;
      *) common_dir="$repo_root/$common_dir" ;;
    esac
    main_root="$(cd "$(dirname "$common_dir")" && pwd)"
    add_candidate "$main_root/tests/e2e/node_modules"
  fi
  while IFS= read -r worktree_dir; do
    [[ -n "$worktree_dir" ]] && add_candidate "$worktree_dir/tests/e2e/node_modules"
  done < <(git -C "$repo_root" worktree list --porcelain 2>/dev/null | awk '/^worktree / {print substr($0, 10)}')
fi

# 3) Global npm root.
if command -v npm >/dev/null 2>&1; then
  global_root="$(npm root -g 2>/dev/null || true)"
  add_candidate "$global_root"
fi

# 4) npx cache, newest playwright package first.
cache_root="${NPM_CONFIG_CACHE:-$HOME/.npm}"
npx_root="$cache_root/_npx"
if [[ -d "$npx_root" ]]; then
  while IFS= read -r package_json; do
    [[ -n "$package_json" ]] || continue
    node_modules_dir="$(dirname "$(dirname "$package_json")")"
    add_candidate "$node_modules_dir"
  done < <(find "$npx_root" -maxdepth 4 -path '*/node_modules/playwright/package.json' -printf '%T@ %p\n' 2>/dev/null | sort -nr | cut -d' ' -f2-)
fi

if [[ "${#node_modules_paths[@]}" -eq 0 ]]; then
  echo "verify-bt-ui: playwright module not found in NODE_PATH, tests/e2e, global npm root, or npx cache" >&2
  exit 2
fi

resolved_node_path="$(IFS=':'; echo "${node_modules_paths[*]}")"
if [[ -n "${NODE_PATH:-}" ]]; then
  export NODE_PATH="$resolved_node_path:$NODE_PATH"
else
  export NODE_PATH="$resolved_node_path"
fi

exec node "$script_dir/verify-bt-ui-playwright.mjs"
