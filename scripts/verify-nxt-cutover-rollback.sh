#!/usr/bin/env bash
# Reproduce schema 3 republish and the pinned 3d863803 rollback set offline.
set -euo pipefail

repo_root=$(git -C "$(dirname "$0")/.." rev-parse --show-toplevel)
current_revision=$(git -C "$repo_root" rev-parse HEAD)
old_revision=$(git -C "$repo_root" rev-parse '3d863803^{commit}')
helper="$repo_root/scripts/tests/nxt_cutover_fixture.py"
go_harness="$repo_root/scripts/tests/nxt_cutover_go_reader_test.go.in"
rust_harness="$repo_root/scripts/tests/nxt_cutover_rust_reader.rs"

export CARGO_TARGET_DIR=/tmp/mtd-w-f2-target
export GOCACHE=/tmp/mtd-w-f2-go-cache

work_root=$(mktemp -d /tmp/mtd-w-f2-cutover-rollback.XXXXXX)
case "$work_root" in
    /tmp/mtd-w-f2-cutover-rollback.*) ;;
    *) echo "refusing unexpected work root: $work_root" >&2; exit 2 ;;
esac
cleanup() {
    if [[ "${W_F2_KEEP_TMP:-0}" == "1" ]]; then
        echo "W_F2_ARTIFACT_ROOT=$work_root"
    else
        rm -rf -- "$work_root"
    fi
}
trap cleanup EXIT

current_repo="$work_root/current-revision"
old_repo="$work_root/rollback-3d863803"
data_root="$work_root/data"
mkdir -p "$current_repo" "$old_repo" "$data_root"

git -C "$repo_root" archive --format=tar "$current_revision" | tar -xf - -C "$current_repo"
git -C "$repo_root" archive --format=tar "$old_revision" | tar -xf - -C "$old_repo"

current_contract="$current_repo/apps/open-trading-api/contracts/candle-slot-contract.json"
old_contract="$old_repo/apps/open-trading-api/contracts/candle-slot-contract.json"
current_ready="$work_root/current-readiness.json"
old_ready="$work_root/old-readiness.json"
cutover="$data_root/shared/market-calendar/nxt-cutover.json"

python3 "$helper" prepare \
    --calendar-script "$current_repo/scripts/nxt_calendar.py" \
    --contract "$current_contract" \
    --data-root "$data_root"
python3 "$helper" readiness \
    --contract "$current_contract" \
    --revision "$current_revision" \
    --output "$current_ready"
current_hash=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["calendar_reader"]["candle_slot_contract_sha256"])' "$current_ready")

publisher_args=(
    --data-root "$data_root"
    --rust-readiness "$current_ready"
    --go-readiness "$current_ready"
    --watermark 20250307
    --contract "$current_contract"
)

python3 "$current_repo/scripts/nxt-calendar-cutover.py" "${publisher_args[@]}"
if [[ -e "$cutover" ]]; then
    echo "dry-run wrote nxt-cutover.json" >&2
    exit 1
fi
echo "W_F2_CHECK current_dry_run PASS"

python3 "$current_repo/scripts/nxt-calendar-cutover.py" "${publisher_args[@]}" --write
python3 "$helper" inspect \
    --cutover "$cutover" \
    --schema 3 \
    --revision "$current_revision" \
    --contract-hash "$current_hash"
schema3_artifact="$work_root/nxt-cutover-schema3.json"
cp "$cutover" "$schema3_artifact"
echo "W_F2_CHECK current_schema3_write PASS"

install_go_harness() {
    local archived_repo=$1
    cp "$go_harness" \
        "$archived_repo/apps/open-trading-api/api-gateway-go/handlers/w_f2_pinned_cutover_test.go"
}

install_rust_harness() {
    local archived_repo=$1
    local crate="$archived_repo/apps/open-trading-api/core-engine-rust"
    cp "$rust_harness" "$crate/src/w_f2_reader_harness.rs"
    printf '\n[[bin]]\nname = "w-f2-reader-harness"\npath = "src/w_f2_reader_harness.rs"\n' \
        >> "$crate/Cargo.toml"
}

# `go test -run` exits 0 with "[no tests to run]" when nothing matches; require
# that the pinned reader test really ran and passed.
assert_go_reader_ran() {
    local out=$1
    if grep -q '\[no tests to run\]' "$out" \
        || ! grep -Eq '^=== RUN[[:space:]]+TestWf2PinnedCutoverReader$' "$out" \
        || ! grep -Eq '^--- PASS:[[:space:]]+TestWf2PinnedCutoverReader([[:space:]]|$)' "$out"; then
        echo "W_F2_CHECK FAIL: go test did not run and pass TestWf2PinnedCutoverReader (0 tests or no PASS)" >&2
        return 1
    fi
}

run_go_reader() {
    local archived_repo=$1
    local revision=$2
    local contract=$3
    local expected_status=$4
    local expected_hash=$5
    local go_out
    go_out=$(mktemp "$work_root/go-reader.XXXXXX")
    if ! (
        cd "$archived_repo/apps/open-trading-api/api-gateway-go"
        CANDLE_SLOT_CONTRACT_DIR="$contract" \
        W_F2_DATA_ROOT="$data_root" \
        W_F2_IMAGE_REVISION="$revision" \
        W_F2_EXPECT_NXT_STATUS="$expected_status" \
        W_F2_EXPECT_CONTRACT_SHA256="$expected_hash" \
            go test ./handlers -run '^TestWf2PinnedCutoverReader$' -count=1 -v
    ) 2>&1 | tee "$go_out"; then
        rm -f "$go_out"
        return 1
    fi
    local rc=0
    assert_go_reader_ran "$go_out" || rc=$?
    rm -f "$go_out"
    return "$rc"
}

run_rust_reader() {
    local archived_repo=$1
    local revision=$2
    local contract=$3
    local expected_status=$4
    local expected_hash=$5
    (
        cd "$archived_repo/apps/open-trading-api/core-engine-rust"
        CANDLE_SLOT_CONTRACT_DIR="$contract" \
        DATA_ROOT="$data_root" \
        IMAGE_REVISION="$revision" \
        W_F2_EXPECT_NXT_STATUS="$expected_status" \
        W_F2_EXPECT_CONTRACT_SHA256="$expected_hash" \
            cargo run --quiet --bin w-f2-reader-harness
    )
}

install_go_harness "$current_repo"
install_rust_harness "$current_repo"
run_go_reader "$current_repo" "$current_revision" "$(dirname "$current_contract")" ready "$current_hash"
run_rust_reader "$current_repo" "$current_revision" "$(dirname "$current_contract")" ready "$current_hash"
echo "W_F2_CHECK current_readers_schema3_ready PASS"

python3 "$helper" readiness \
    --contract "$old_contract" \
    --revision "$old_revision" \
    --output "$old_ready"
old_hash=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["calendar_reader"]["candle_slot_contract_sha256"])' "$old_ready")
install_go_harness "$old_repo"
install_rust_harness "$old_repo"
run_go_reader "$old_repo" "$old_revision" "$(dirname "$old_contract")" unavailable "$old_hash"
run_rust_reader "$old_repo" "$old_revision" "$(dirname "$old_contract")" unavailable "$old_hash"
echo "W_F2_CHECK old_readers_reject_schema3 PASS"

python3 "$old_repo/scripts/nxt-calendar-cutover.py" \
    --data-root "$data_root" \
    --rust-readiness "$old_ready" \
    --go-readiness "$old_ready" \
    --watermark 20250307 \
    --contract "$old_contract" \
    --write
python3 "$helper" inspect \
    --cutover "$cutover" \
    --schema 2 \
    --revision "$old_revision"
schema2_artifact="$work_root/nxt-cutover-schema2-rollback.json"
cp "$cutover" "$schema2_artifact"
echo "W_F2_CHECK old_publisher_schema2_write PASS"

run_go_reader "$old_repo" "$old_revision" "$(dirname "$old_contract")" ready "$old_hash"
run_rust_reader "$old_repo" "$old_revision" "$(dirname "$old_contract")" ready "$old_hash"
echo "W_F2_CHECK old_readers_schema2_ready PASS"

archive_sha=$(git -C "$repo_root" archive --format=tar "$old_revision" | sha256sum | awk '{print $1}')
raw_sha=$(python3 -c '
import hashlib,pathlib,sys
root=pathlib.Path(sys.argv[1]); digest=hashlib.sha256()
for path in sorted(root.iterdir()):
    if path.is_file():
        digest.update(path.name.encode()); digest.update(b"\0"); digest.update(path.read_bytes()); digest.update(b"\0")
print(digest.hexdigest())
' "$data_root/nxt-archiver/calendar-raw")
schema3_sha=$(sha256sum "$schema3_artifact" | awk '{print $1}')
schema2_sha=$(sha256sum "$schema2_artifact" | awk '{print $1}')
old_publisher_sha=$(sha256sum "$old_repo/scripts/nxt-calendar-cutover.py" | awk '{print $1}')
old_rust_reader_sha=$(sha256sum "$old_repo/apps/open-trading-api/core-engine-rust/src/calendar_contract.rs" | awk '{print $1}')
old_go_reader_sha=$(sha256sum "$old_repo/apps/open-trading-api/api-gateway-go/handlers/calendar_contract.go" | awk '{print $1}')
printf 'W_F2_ROLLBACK_SET old_publisher_sha256=%s old_rust_reader_sha256=%s old_go_reader_sha256=%s old_contract_sha256=%s raw_set_sha256=%s\n' \
    "$old_publisher_sha" "$old_rust_reader_sha" "$old_go_reader_sha" "$old_hash" "$raw_sha"
printf 'W_F2_SUMMARY current_revision=%s old_revision=%s current_contract_sha256=%s rollback_archive_sha256=%s schema3_sha256=%s schema2_sha256=%s checks=6\n' \
    "$current_revision" "$old_revision" "$current_hash" "$archive_sha" "$schema3_sha" "$schema2_sha"
