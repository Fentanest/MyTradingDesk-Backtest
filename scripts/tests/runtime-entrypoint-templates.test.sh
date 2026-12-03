#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
entrypoint="$root/apps/open-trading-api/docker/runtime-entrypoint.sh"
legacy_manifest="$root/apps/open-trading-api/backtester/default-templates-legacy.sha256"
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT

# Run the mount and UID cases against a local Debian runtime image.
if [[ ${1:-} == --docker ]]; then
  mkdir -p "$sandbox/empty" "$sandbox/backtester/templates"
  docker run --rm --pull never --network none --entrypoint /bin/sh \
    --mount "type=bind,source=$entrypoint,target=/test/entrypoint.sh,readonly" \
    --mount "type=bind,source=$sandbox/empty,target=/test/empty,readonly" \
    --mount "type=bind,source=$sandbox/backtester,target=/tmp/partial/backtester,readonly" \
    "${2:?expected a local Debian runtime image}" -ec '
    export DEFAULT_TEMPLATES_DIR=/tmp/image
    export DEFAULT_TEMPLATES_LEGACY_MANIFEST=/tmp/legacy.sha256
    mkdir -p "$DEFAULT_TEMPLATES_DIR"
    printf "new\n" > "$DEFAULT_TEMPLATES_DIR/default.kis.yaml"
    DATA_ROOT=/test/empty /bin/sh /test/entrypoint.sh echo empty-readonly-exec
    DATA_ROOT=/tmp/partial /bin/sh /test/entrypoint.sh echo partial-readonly-exec
    test -z "$(ls -A /test/empty)"
    test -z "$(ls -A /tmp/partial/backtester/templates)"

    export DATA_ROOT=/tmp/permissions
    disk="$DATA_ROOT/backtester/templates"
    manifest="$disk/.default-templates-managed.sha256"
    mkdir -p "$disk"
    chown -R nobody:nogroup "$DATA_ROOT"
    printf "edited\n" > "$disk/default.kis.yaml"
    printf "old\n" > "$DEFAULT_TEMPLATES_DIR/old.kis.yaml"
    printf "shipped old\n" > "$disk/old.kis.yaml"
    chmod 0600 "$disk/default.kis.yaml"
    chmod 0444 "$disk/old.kis.yaml"
    (cd "$disk" && sha256sum default.kis.yaml) > "$manifest"
    (cd "$disk" && sha256sum old.kis.yaml) > "$DEFAULT_TEMPLATES_LEGACY_MANIFEST"
    su -s /bin/sh nobody -c "
      test ! -r \"$disk/default.kis.yaml\" &&
      /bin/sh /test/entrypoint.sh echo unprivileged-exec
    "
    test "$(stat -c %u:%a "$disk/default.kis.yaml")" = 0:600
    test "$(cat "$disk/default.kis.yaml")" = edited
    test "$(stat -c %u "$disk/old.kis.yaml")" = 65534
    cmp "$disk/old.kis.yaml" "$DEFAULT_TEMPLATES_DIR/old.kis.yaml"
    (cd "$disk" && sha256sum -c .default-templates-managed.sha256)
  '
  exit
fi

shell=( "$@" )
if (( ${#shell[@]} == 0 )); then
  shell=(sh)
fi
"${shell[@]}" -n "$entrypoint"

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
  diff -u <(for name in "$@"; do
    case "$name" in
      USER_MODIFIED*) printf '%s\n' "$name" ;;
      *) expected_row "$name" ;;
    esac
  done) "$managed"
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

# The first startup after the edit already ships identical B bytes.
printf 'version !\n' > "$disk/default.kis.yaml"
printf 'custom\n' > "$disk/xchk_custom.kis.yaml"
printf 'version !\n' > "$DEFAULT_TEMPLATES_DIR/default.kis.yaml"
chmod 0444 "$disk/second.kis.yaml"
printf 'untouched 2\n' > "$DEFAULT_TEMPLATES_DIR/second.kis.yaml"
seed &
first=$!
seed &
second=$!
wait "$first"
wait "$second"
assert_manifest "USER_MODIFIED  default.kis.yaml" second.kis.yaml
cmp "$disk/second.kis.yaml" "$DEFAULT_TEMPLATES_DIR/second.kis.yaml"
cmp "$disk/default.kis.yaml" <(printf 'version !\n')
cmp "$disk/xchk_custom.kis.yaml" <(printf 'custom\n')

printf 'untouched 3\n' > "$DEFAULT_TEMPLATES_DIR/second.kis.yaml"
seed
assert_manifest "USER_MODIFIED  default.kis.yaml" second.kis.yaml
cmp "$disk/second.kis.yaml" "$DEFAULT_TEMPLATES_DIR/second.kis.yaml"
cmp "$disk/default.kis.yaml" <(printf 'version !\n')

# Retain the edit marker through an image that drops B and then ships C.
mv "$DEFAULT_TEMPLATES_DIR/default.kis.yaml" "$sandbox/removed-template"
seed
assert_manifest "USER_MODIFIED  default.kis.yaml" second.kis.yaml
printf 'version C\n' > "$DEFAULT_TEMPLATES_DIR/default.kis.yaml"
seed
assert_manifest "USER_MODIFIED  default.kis.yaml" second.kis.yaml
cmp "$disk/default.kis.yaml" <(printf 'version !\n')

# Exercise pre-manifest migration without requiring the archived Git objects.
legacy_name=kospi_daily_breakout_15m_scale_in.kis.yaml
grep -Fqx -- "ee5262f2baa275329f545b7cff96f8eaf8f4c25ad5dbee912dfb1fa18a29e022  $legacy_name" "$legacy_manifest"
printf 'legacy version\n' > "$disk/$legacy_name"
export DEFAULT_TEMPLATES_LEGACY_MANIFEST="$sandbox/legacy.sha256"
(cd "$disk" && sha256sum "$legacy_name") > "$DEFAULT_TEMPLATES_LEGACY_MANIFEST"
printf 'current version\n' > "$DEFAULT_TEMPLATES_DIR/$legacy_name"
seed
assert_manifest "USER_MODIFIED  default.kis.yaml" "$legacy_name" second.kis.yaml
cmp "$disk/$legacy_name" "$DEFAULT_TEMPLATES_DIR/$legacy_name"
cmp "$disk/default.kis.yaml" <(printf 'version !\n')

# The same legacy bytes are now a manual restoration of a tracked file.
printf 'legacy version\n' > "$disk/$legacy_name"
seed
assert_manifest "USER_MODIFIED  default.kis.yaml" "USER_MODIFIED  $legacy_name" second.kis.yaml
cmp "$disk/$legacy_name" <(printf 'legacy version\n')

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
assert_manifest "USER_MODIFIED  default.kis.yaml" "USER_MODIFIED  $legacy_name" second.kis.yaml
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
