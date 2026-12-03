#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
entrypoint="$root/apps/open-trading-api/docker/runtime-entrypoint.sh"
legacy_manifest="$root/apps/open-trading-api/backtester/default-templates-legacy.sha256"
shell=( "$@" )
if (( ${#shell[@]} == 0 )); then
  shell=(sh)
fi
"${shell[@]}" -n "$entrypoint"

sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
export DATA_ROOT="$sandbox/data"
export DEFAULT_TEMPLATES_DIR="$sandbox/image"
export DEFAULT_TEMPLATES_LEGACY_MANIFEST="$legacy_manifest"
disk="$DATA_ROOT/backtester/templates"
managed="$disk/.default-templates-managed.sha256"
mkdir "$DEFAULT_TEMPLATES_DIR"

seed() {
  "${shell[@]}" "$entrypoint" sh -c 'test -d "$DATA_ROOT/backtester/templates"'
}

expected_row() {
  (cd "$DEFAULT_TEMPLATES_DIR" && sha256sum "$1")
}

assert_manifest() {
  diff -u <(for name in "$@"; do expected_row "$name"; done) "$managed"
}

printf 'version 1\n' > "$DEFAULT_TEMPLATES_DIR/default.kis.yaml"
printf 'untouched 1\n' > "$DEFAULT_TEMPLATES_DIR/second.kis.yaml"
seed
assert_manifest default.kis.yaml second.kis.yaml
cmp "$disk/default.kis.yaml" "$DEFAULT_TEMPLATES_DIR/default.kis.yaml"

# Identical shipped bytes should keep their inode even on repeated startup.
inode=$(ls -i "$disk/second.kis.yaml")
seed
test "$inode" = "$(ls -i "$disk/second.kis.yaml")"

# A one-byte edit loses management, and a custom template stays byte-identical.
printf 'version !\n' > "$disk/default.kis.yaml"
printf 'custom\n' > "$disk/xchk_custom.kis.yaml"
printf 'version 2\n' > "$DEFAULT_TEMPLATES_DIR/default.kis.yaml"
chmod 0444 "$disk/second.kis.yaml"
printf 'untouched 2\n' > "$DEFAULT_TEMPLATES_DIR/second.kis.yaml"
seed &
first=$!
seed &
second=$!
wait "$first"
wait "$second"
assert_manifest second.kis.yaml
cmp "$disk/second.kis.yaml" "$DEFAULT_TEMPLATES_DIR/second.kis.yaml"
cmp "$disk/default.kis.yaml" <(printf 'version !\n')
cmp "$disk/xchk_custom.kis.yaml" <(printf 'custom\n')

printf 'untouched 3\n' > "$DEFAULT_TEMPLATES_DIR/second.kis.yaml"
seed
assert_manifest second.kis.yaml
cmp "$disk/second.kis.yaml" "$DEFAULT_TEMPLATES_DIR/second.kis.yaml"
cmp "$disk/default.kis.yaml" <(printf 'version !\n')

# Exercise pre-manifest migration without requiring the archived Git objects.
legacy_name=kospi_daily_breakout_15m_scale_in.kis.yaml
grep -Fqx -- "ee5262f2baa275329f545b7cff96f8eaf8f4c25ad5dbee912dfb1fa18a29e022  $legacy_name" "$legacy_manifest"
printf 'legacy version\n' > "$disk/$legacy_name"
export DEFAULT_TEMPLATES_LEGACY_MANIFEST="$sandbox/legacy.sha256"
(cd "$disk" && sha256sum "$legacy_name") > "$DEFAULT_TEMPLATES_LEGACY_MANIFEST"
rm "$managed"
printf 'current version\n' > "$DEFAULT_TEMPLATES_DIR/$legacy_name"
seed
assert_manifest "$legacy_name" second.kis.yaml
cmp "$disk/$legacy_name" "$DEFAULT_TEMPLATES_DIR/$legacy_name"
cmp "$disk/default.kis.yaml" <(printf 'version !\n')

# Protect dangling symlinks, linked files, directories and FIFOs.
printf 'outside\n' > "$sandbox/outside"
ln -s "$sandbox/outside" "$disk/linked.kis.yaml"
ln -s "$sandbox/missing" "$disk/dangling.kis.yaml"
mkdir "$disk/directory.kis.yaml"
mkfifo "$disk/pipe.kis.yaml"
for name in linked dangling directory pipe; do
  printf 'image\n' > "$DEFAULT_TEMPLATES_DIR/$name.kis.yaml"
done
seed
assert_manifest "$legacy_name" second.kis.yaml
test -L "$disk/linked.kis.yaml"
test -L "$disk/dangling.kis.yaml"
test ! -e "$sandbox/missing"
test -d "$disk/directory.kis.yaml"
test -p "$disk/pipe.kis.yaml"
cmp "$sandbox/outside" <(printf 'outside\n')

# A non-regular manifest must never be followed or replaced.
rm "$managed"
ln -s "$sandbox/outside" "$managed"
seed
test -L "$managed"
cmp "$sandbox/outside" <(printf 'outside\n')
test -z "$(find "$disk" -name '.tmp.*' -print)"
printf 'runtime entrypoint template tests passed (%s)\n' "${shell[*]}"
