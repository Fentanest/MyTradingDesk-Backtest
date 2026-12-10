#!/usr/bin/env bash
# CM-17 / C3: verify cross-repo ls-coordinator-shared-contract drift checker behavior.
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
checker="$repo_root/apps/open-trading-api/scripts/check-ls-coordinator-contract-drift.sh"
rel="apps/open-trading-api/contracts/ls-coordinator-shared-contract.json"
local_contract="$repo_root/$rel"

tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/ls-contract-drift.XXXXXX")"
trap 'rm -rf "$tmp_root"' EXIT

# 1. Byte-identical sibling contract -> exit 0 + "byte-for-byte match"
match_root="$tmp_root/match"
mkdir -p "$match_root/$(dirname "$rel")"
cp -- "$local_contract" "$match_root/$rel"
out="$(bash "$checker" "$match_root")"
if [[ "$out" != *"byte-for-byte match"* ]]; then
  echo "expected byte-for-byte match output, got: $out" >&2
  exit 1
fi

# 2. 1-byte mutated sibling contract -> exit 1 + "drift" message on stderr
drift_root="$tmp_root/drift"
mkdir -p "$drift_root/$(dirname "$rel")"
cp -- "$local_contract" "$drift_root/$rel"
printf ' ' >> "$drift_root/$rel"
set +e
err_out="$(bash "$checker" "$drift_root" 2>&1)"
rc=$?
set -e
if [[ $rc -ne 1 ]]; then
  echo "expected exit 1 on drifted sibling contract, got exit $rc ($err_out)" >&2
  exit 1
fi
if [[ "$err_out" != *"drift"* ]]; then
  echo "expected drift message on drifted sibling contract, got: $err_out" >&2
  exit 1
fi

# 3. Missing sibling contract (standalone fork / absent path) -> exit 0 + skip notice
missing_root="$tmp_root/standalone-fork"
mkdir -p "$missing_root"
skip_out="$(bash "$checker" "$missing_root")"
if [[ "$skip_out" != *"건너뜀"* ]]; then
  echo "expected skip notice when sibling contract is missing, got: $skip_out" >&2
  exit 1
fi
absent_out="$(bash "$checker" "$tmp_root/nonexistent-sibling")"
if [[ "$absent_out" != *"건너뜀"* ]]; then
  echo "expected skip notice when sibling root is absent, got: $absent_out" >&2
  exit 1
fi

# 4. Missing or extra arguments -> exit 2
set +e
usage_out="$(bash "$checker" 2>&1)"
rc_none=$?
bash "$checker" "$match_root" extra >/dev/null 2>&1
rc_extra=$?
set -e
if [[ $rc_none -ne 2 ]]; then
  echo "expected exit 2 with no arguments, got $rc_none ($usage_out)" >&2
  exit 1
fi
if [[ $rc_extra -ne 2 ]]; then
  echo "expected exit 2 with extra arguments, got $rc_extra" >&2
  exit 1
fi

echo "ls-coordinator-contract-drift.test.sh: all 4 cases passed"
