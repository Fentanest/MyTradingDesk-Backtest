#!/usr/bin/env bash
# WTS #152: verify the frontend-shared drift checker compares every file, not a fixed list.
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
checker="$repo_root/apps/open-trading-api/scripts/check-frontend-shared-drift.sh"
fs_rel="apps/open-trading-api/frontend-shared"

tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/fs-drift.XXXXXX")"
trap 'rm -rf "$tmp_root"' EXIT

fail() { echo "$*" >&2; exit 1; }

# D574 이후 BT 도 WTS 전용 4개를 갖고 있으므로, 허용목록은 로컬 사본에서 그 4개를 뺀
# 뒤 형제에만 두는 형태로 재현한다.
local_root="$tmp_root/local"
mkdir -p "$local_root/apps/open-trading-api/scripts" \
         "$local_root/apps/open-trading-api/backtester/frontend" \
         "$local_root/$fs_rel"
cp -- "$repo_root/apps/open-trading-api/scripts/check-frontend-shared-drift.sh" \
      "$local_root/apps/open-trading-api/scripts/"
cp -R -- "$repo_root/$fs_rel/src" "$local_root/$fs_rel/src"
cp -- "$repo_root/$fs_rel/tsconfig.json" "$local_root/$fs_rel/tsconfig.json"
for f in cache/session-cache.ts nav/GlobalNavRail.tsx \
         nav/services.ts utils/technical-indicators.ts; do
  rm -- "$local_root/$fs_rel/src/$f"
done
checker="$local_root/apps/open-trading-api/scripts/check-frontend-shared-drift.sh"

# 시뮬레이션 형제 WTS: BT 공유 파일 + WTS 전용 4개
make_sibling() {
  local dest="$1"
  mkdir -p "$dest/$fs_rel"
  mkdir -p "$dest/apps/open-trading-api/backtester/templates"
  cp -R -- "$local_root/$fs_rel/src" "$dest/$fs_rel/src"
  cp -- "$local_root/$fs_rel/tsconfig.json" "$dest/$fs_rel/tsconfig.json"
  local f
  for f in cache/session-cache.ts nav/GlobalNavRail.tsx \
           nav/services.ts utils/technical-indicators.ts; do
    mkdir -p "$dest/$fs_rel/src/$(dirname "$f")"
    printf 'wts-only\n' > "$dest/$fs_rel/src/$f"
  done
}

run() { set +e; out="$(bash "$checker" "$@" 2>&1)"; rc=$?; set -e; }

# 1. 동일 + WTS 전용 허용 -> exit 0
make_sibling "$tmp_root/match"
run "$tmp_root/match"
[[ $rc -eq 0 && "$out" == *"byte-for-byte (4 WTS-only allowlisted)"* ]] || fail "match case failed rc=$rc: $out"

# 2. yamlSerializer.test.ts 1바이트 변조 -> exit 1 + drift
make_sibling "$tmp_root/drift"
printf ' ' >> "$tmp_root/drift/$fs_rel/src/strategy/yamlSerializer.test.ts"
run "$tmp_root/drift"
[[ $rc -eq 1 && "$out" == *"drift: strategy/yamlSerializer.test.ts"* ]] || fail "drift case failed rc=$rc: $out"

# 3. 비허용 파일 누락 -> exit 1 + missing
make_sibling "$tmp_root/missing"
rm -- "$tmp_root/missing/$fs_rel/src/strategy/importError.test.ts"
run "$tmp_root/missing"
[[ $rc -eq 1 && "$out" == *"missing in sibling: strategy/importError.test.ts"* ]] || fail "missing case failed rc=$rc: $out"

# 4. --ref 모드: 작업트리가 달라도 ref 일치면 exit 0, ref 변조면 exit 1
git_repo="$tmp_root/gitrepo"
make_sibling "$git_repo"
git -C "$git_repo" init -q -b main
git -C "$git_repo" -c user.email=t@example.invalid -c user.name=t add -A
git -C "$git_repo" -c user.email=t@example.invalid -c user.name=t commit -q -m base
printf ' ' >> "$git_repo/$fs_rel/src/strategy/yamlSerializer.test.ts"  # 작업트리만 변조
run "$git_repo" --ref main
[[ $rc -eq 0 && "$out" == *"byte-for-byte"* ]] || fail "ref match case failed rc=$rc: $out"
git -C "$git_repo" -c user.email=t@example.invalid -c user.name=t commit -q -am tampered
run "$git_repo" --ref main
[[ $rc -eq 1 && "$out" == *"drift: strategy/yamlSerializer.test.ts"* ]] || fail "ref drift case failed rc=$rc: $out"

# 5. 형제 부재 -> exit 0 + 건너뜀
run "$tmp_root/absent"
[[ $rc -eq 0 && "$out" == *"건너뜀"* ]] || fail "absent case failed rc=$rc: $out"

# 6. 인자 누락 -> exit 2
run
[[ $rc -eq 2 ]] || fail "usage case failed rc=$rc: $out"

echo "frontend-shared-drift.test.sh: all cases passed"
