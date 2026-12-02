#!/usr/bin/env bash
# Usage: bash apps/open-trading-api/scripts/check-frontend-shared-drift.sh <WTS-worktree>
set -eu

if [[ $# -ne 1 ]]; then
  echo "Usage: $0 <WTS-worktree>" >&2
  exit 2
fi

bt_src="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../frontend-shared/src" && pwd)"
wts_src="$1/apps/open-trading-api/frontend-shared/src"
files=(api/client-core.ts design/primitives.css design/tokens.css utils/desk-format.ts)

status=0
for file in "${files[@]}"; do
  if ! cmp -s -- "$bt_src/$file" "$wts_src/$file"; then
    echo "frontend-shared drift: $file" >&2
    status=1
  fi
done
if [[ $status -eq 0 ]]; then
  echo "frontend-shared: ${#files[@]} files match byte-for-byte"
fi
exit "$status"
