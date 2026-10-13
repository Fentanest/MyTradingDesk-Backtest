#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fixture_dir="$repo_root/apps/open-trading-api/backtester/fixtures/n10p_lean_ondata"
output_dir="${N10P_OUTPUT_DIR:-/tmp/mtd-w-n10p-lean}"
mkdir -p "$output_dir"
data_dir="$output_dir/data"
mkdir -p "$data_dir/symbol-properties" "$data_dir/market-hours"
rm -f "$output_dir/n10p_lean_stdout.log" "$output_dir/n10p_observations.csv" "$output_dir/n10p_digests.txt"
cp "$fixture_dir/n10p_primary.csv" "$fixture_dir/n10p_auxiliary.csv" "$data_dir/"
docker run --rm --pull=never --network none --entrypoint /bin/sh \
  -v "$data_dir:/out" \
  quantconnect/lean@sha256:fdfa19f8d2f4f2b0d0b5ba790533a0f2d54b482d942e12a228c10e8bbd94337e \
  -c 'cp /Lean/Data/symbol-properties/symbol-properties-database.csv /out/symbol-properties/ && cp /Lean/Data/market-hours/market-hours-database.json /out/market-hours/'

export N10P_FIXTURE_DIR="$fixture_dir" N10P_OUTPUT_DIR="$output_dir" N10P_DATA_DIR="$data_dir"
docker compose --env-file /dev/null -p w-n10p-lean -f "$fixture_dir/n10p_compose.yml" run --rm --no-deps n10p-lean-fixture \
  >"$output_dir/n10p_lean_stdout.log" 2>&1

python3 - "$output_dir/n10p_lean_stdout.log" "$output_dir/n10p_observations.csv" <<'PY'
import csv, pathlib, sys
source, target = map(pathlib.Path, sys.argv[1:])
rows=[]
for line in source.read_text(errors="replace").splitlines():
    marker="N10P_OBSERVATION|"
    if marker in line:
        fields=line.split(marker,1)[1].split("|")
        if len(fields)==11: rows.append(fields)
if len(rows) != 4:
    raise SystemExit(f"expected 4 real OnData observations, got {len(rows)}")
with target.open("w", newline="") as f:
    w=csv.writer(f); w.writerow(["role","original_label","time","end_time","slice_time","open","high","low","close","volume","algorithm_timezone_id"]); w.writerows(rows)
expected={("primary","20260904 09:00","101","109","97","103","1001"),("primary","20260904 09:05","201","211","193","207","2003"),("auxiliary","20260904 09:00","301","313","293","307","3001"),("auxiliary","20260904 09:05","401","419","397","409","4001")}
actual={(r[0],r[1],r[5],r[6],r[7],r[8],r[9]) for r in rows}
if actual != expected: raise SystemExit(f"OHLCV identity mismatch: {actual}")
if {r[10] for r in rows} != {"America/New_York"}:
    raise SystemExit(f"algorithm TimeZone.Id mismatch: {[r[10] for r in rows]}")
by_role_label={(r[0],r[1]):r for r in rows}
assert by_role_label[("primary","20260904 09:00")][2:5] == ["2026-09-04T09:00:00","2026-09-04T09:00:00","2026-09-04T05:00:00"]
assert by_role_label[("primary","20260904 09:05")][2:5] == ["2026-09-04T09:05:00","2026-09-04T09:05:00","2026-09-04T05:05:00"]
assert by_role_label[("auxiliary","20260904 09:00")][2:5] == ["2026-09-04T09:05:00","2026-09-04T09:05:00","2026-09-04T05:05:00"]
assert by_role_label[("auxiliary","20260904 09:05")][2:5] == ["2026-09-04T09:10:00","2026-09-04T09:10:00","2026-09-04T05:10:00"]
PY

docker image inspect quantconnect/lean@sha256:fdfa19f8d2f4f2b0d0b5ba790533a0f2d54b482d942e12a228c10e8bbd94337e --format 'image_id={{.Id}} image_digest={{index .RepoDigests 0}}' >"$output_dir/n10p_digests.txt"
sha256sum "$fixture_dir/n10p_primary.csv" "$fixture_dir/n10p_auxiliary.csv" "$fixture_dir/main.py" "$output_dir/n10p_observations.csv" >>"$output_dir/n10p_digests.txt"
printf '%s\n' 'algorithm_timezone_id=America/New_York (observed from LEAN TimeZone.Id)' 'subscription_exchange_timezone=UTC' 'label_semantics=primary bucket_start; auxiliary bucket_end' >>"$output_dir/n10p_digests.txt"
test "$(wc -l < "$output_dir/n10p_observations.csv")" -eq 5
cat "$output_dir/n10p_observations.csv"
cat "$output_dir/n10p_digests.txt"
