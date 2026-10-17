#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/store/krx/D"
mkdir -p "$work/store/krx/1m"
printf '%s\n' \
  '1,10,11,9,10,100' \
  '2,10,11,9,10,100' > "$work/store/krx/D/good.csv"
python3 "$repo_root/scripts/monitor-candle-store-quality.py" \
  --store "$work/store" --output "$work/out.json" --journal "$work/audit.jsonl" --fail-on-alert
jq -e '.status == "healthy" and .counts.files == 1 and .counts.rows == 2' "$work/out.json" >/dev/null

printf '%s\n' \
  '1,10,11,9,10,100' \
  '1,10,11,9,10,100' \
  '2,NaN,11,9,10,100' \
  '3,-1,1,-1,-1,100' \
  '4,1,1,1,1,-1' > "$work/store/krx/D/bad.csv"
printf '%s\n' \
  '60,10,11,9,10,100' \
  '240,10,11,9,10,100' > "$work/store/krx/1m/gap.csv"
if python3 "$repo_root/scripts/monitor-candle-store-quality.py" \
  --store "$work/store" --output "$work/out.json" --journal "$work/audit.jsonl" --fail-on-alert; then
  echo 'expected structural quality failure' >&2
  exit 1
fi
jq -e '.status == "unhealthy" and .counts.duplicate_timestamp == 1 and .counts.non_finite == 1 and .counts.negative_price == 1 and .counts.negative_volume == 1 and .counts.unexpected_intraday_gap == 1' "$work/out.json" >/dev/null
test "$(wc -l < "$work/audit.jsonl")" -eq 2

rm "$work/store/krx/D/bad.csv"
printf '%s\n' \
  '3,0,0,0,0,0' \
  '4,10,10,10,11,1' > "$work/store/krx/D/date-review.csv"
python3 "$repo_root/scripts/monitor-candle-store-quality.py" \
  --store "$work/store" --output "$work/out.json" --journal "$work/audit.jsonl" --fail-on-alert
jq -e '.status == "review" and .structural_alerts == 0 and .coverage_gap_candidates == 1 and .counts.date_bar_zero_price_candidate == 1 and .counts.date_bar_ohlc_envelope_candidate == 1 and .coverage_candidates_are_not_automatic_corruption == true' "$work/out.json" >/dev/null
