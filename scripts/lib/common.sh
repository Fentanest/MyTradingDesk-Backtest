#!/usr/bin/env bash
# Shared shell helpers sourced by repository scripts.
# Keep this file byte-for-byte identical between WTS and BT.

# Resolve the repository root from the calling script's own path.
mtd_repo_root() {
  local source="${BASH_SOURCE[1]:-${BASH_SOURCE[0]}}"
  (cd "$(dirname "${source}")/.." && pwd)
}

# Caller-provided Git repository overrides must not redirect -C/cwd commands.
mtd_sanitize_git_env() {
  unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE GIT_PREFIX
}

# Require each command to exist; callers choose how to report the returned status.
mtd_require_cmds() {
  local name
  for name in "$@"; do
    command -v "${name}" >/dev/null 2>&1 || {
      echo "필수 명령을 찾을 수 없습니다: ${name}" >&2
      return 2
    }
  done
}

# Create a temporary directory (caller removes it or registers cleanup).
mtd_mktemp_dir() {
  local template="${1:-${TMPDIR:-/tmp}/mtd.XXXXXX}"
  mktemp -d "${template}"
}

# Register an EXIT cleanup callback.
mtd_register_cleanup() {
  trap "$1" EXIT
}
