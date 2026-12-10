#!/usr/bin/env bash
# Usage: bash apps/open-trading-api/scripts/check-ls-coordinator-contract-drift.sh <sibling-repo-root>
set -eu

if [[ $# -ne 1 ]]; then
  echo "Usage: $0 <sibling-repo-root>" >&2
  exit 2
fi

rel="apps/open-trading-api/contracts/ls-coordinator-shared-contract.json"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../.." && pwd)"
local_file="$repo_root/$rel"
sibling_file="$1/$rel"

if [[ ! -f "$local_file" ]]; then
  echo "ls-coordinator shared contract missing: $local_file" >&2
  exit 1
fi
if [[ ! -f "$sibling_file" ]]; then
  echo "⏭️ ls-coordinator-shared-contract cross-repo drift: 형제 계약 파일 없음($sibling_file) — 건너뜀"
  exit 0
fi
if ! cmp -s -- "$local_file" "$sibling_file"; then
  echo "ls-coordinator-shared-contract drift: $local_file != $sibling_file" >&2
  exit 1
fi
echo "ls-coordinator-shared-contract: byte-for-byte match"
