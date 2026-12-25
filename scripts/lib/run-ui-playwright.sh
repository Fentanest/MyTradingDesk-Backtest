#!/usr/bin/env bash
# Shared Playwright UI launcher: discovers an installed playwright module
# without hard-coded host paths, injects NODE_PATH and runs the repo's gate.
# Keep this file byte-for-byte identical between WTS and BT.

add_candidate() {
  local dir="${1:-}"
  [[ -n "${dir}" && -f "${dir}/playwright/package.json" ]] || return 0
  local existing
  for existing in "${node_modules_paths[@]:-}"; do
    [[ -n "${existing}" && "${existing}" == "${dir}" ]] && return 0
  done
  node_modules_paths+=("${dir}")
}

mtd_run_ui_playwright() {
  local label="$1" script_name="$2" script_dir="$3" repo_root="$4"
  node_modules_paths=()

  # 1) Existing NODE_PATH entries.
  if [[ -n "${NODE_PATH:-}" ]]; then
    IFS=':' read -r -a existing_entries <<< "${NODE_PATH}"
    for entry in "${existing_entries[@]}"; do
      add_candidate "${entry}"
    done
  fi

  # 2) Repository and main-worktree tests/e2e node_modules.
  add_candidate "${repo_root}/tests/e2e/node_modules"
  if command -v git >/dev/null 2>&1; then
    if common_dir="$(git -C "${repo_root}" rev-parse --git-common-dir 2>/dev/null)"; then
      case "${common_dir}" in
        /*) ;;
        *) common_dir="${repo_root}/${common_dir}" ;;
      esac
      main_root="$(cd "$(dirname "${common_dir}")" && pwd)"
      add_candidate "${main_root}/tests/e2e/node_modules"
    fi
    while IFS= read -r worktree_dir; do
      [[ -n "${worktree_dir}" ]] && add_candidate "${worktree_dir}/tests/e2e/node_modules"
    done < <(git -C "${repo_root}" worktree list --porcelain 2>/dev/null | awk '/^worktree / {print substr($0, 10)}')
  fi

  # 3) Global npm root.
  if command -v npm >/dev/null 2>&1; then
    global_root="$(npm root -g 2>/dev/null || true)"
    add_candidate "${global_root}"
  fi

  # 4) npx cache, newest playwright package first.
  cache_root="${NPM_CONFIG_CACHE:-${HOME}/.npm}"
  npx_root="${cache_root}/_npx"
  if [[ -d "${npx_root}" ]]; then
    while IFS= read -r package_json; do
      [[ -n "${package_json}" ]] || continue
      node_modules_dir="$(dirname "$(dirname "${package_json}")")"
      add_candidate "${node_modules_dir}"
    done < <(find "${npx_root}" -maxdepth 4 -path '*/node_modules/playwright/package.json' -printf '%T@ %p\n' 2>/dev/null | sort -nr | cut -d' ' -f2-)
  fi

  if [[ "${#node_modules_paths[@]}" -eq 0 ]]; then
    echo "${label}: playwright module not found in NODE_PATH, tests/e2e, global npm root, or npx cache" >&2
    exit 2
  fi

  resolved_node_path="$(IFS=':'; echo "${node_modules_paths[*]}")"
  if [[ -n "${NODE_PATH:-}" ]]; then
    export NODE_PATH="${resolved_node_path}:${NODE_PATH}"
  else
    export NODE_PATH="${resolved_node_path}"
  fi

  exec node "${script_dir}/${script_name}"
}
