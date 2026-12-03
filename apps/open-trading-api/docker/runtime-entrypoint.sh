#!/bin/sh
# Track D: create only the private root and exact mounted domains. Recreating the
# former flat layout or probing old paths would repopulate the retired host root.
set -eu

DATA_ROOT="${DATA_ROOT:-/app/data}"
DEFAULT_TEMPLATES_DIR="${DEFAULT_TEMPLATES_DIR:-/opt/mytradingdesk/default-templates}"
DEFAULT_TEMPLATES_LEGACY_MANIFEST="${DEFAULT_TEMPLATES_LEGACY_MANIFEST:-/opt/mytradingdesk/default-templates-legacy.sha256}"
templates_dir="${DATA_ROOT}/backtester/templates"

for dir in \
  "${DATA_ROOT}" \
  "${DATA_ROOT}/backtest-cache" \
  "${DATA_ROOT}/shared/market-trends" \
  "${DATA_ROOT}/shared/strategies" \
  "${DATA_ROOT}/backtester/mcp/jobs" \
  "${DATA_ROOT}/backtester/mcp/reports" \
  "${templates_dir}" \
  "${DATA_ROOT}/backtester/workspace"; do
  [ -d "${dir}" ] || mkdir -p "${dir}" 2>/dev/null || true
done

file_sha256() {
  # Hash stdin so filenames never affect sha256sum's output format.
  checksum=$(sha256sum < "$1") || return 1
  printf '%s\n' "${checksum%% *}"
}

manifest_contains() {
  [ ! -L "$2" ] && [ -f "$2" ] && grep -Fqx -- "$1" "$2"
}

manifest_row() {
  [ -f "$2" ] || return 0
  TEMPLATE_NAME="$1" awk '
    (separator = index($0, "  ")) && substr($0, separator + 2) == ENVIRON["TEMPLATE_NAME"] {
      print
      exit
    }
  ' "$2"
}

sync_default_templates() (
  export LC_ALL=C
  # Both containers mount this directory. Lock its inode without a lockfile.
  flock -x 9
  managed="${templates_dir}/.default-templates-managed.sha256"
  pending="${templates_dir}/.default-templates-pending.sha256"
  for manifest in "${managed}" "${pending}"; do
    if [ -L "${manifest}" ] ||
       { [ -e "${manifest}" ] && { [ ! -f "${manifest}" ] || [ ! -r "${manifest}" ]; }; }; then
      printf '%s\n' "Skipping default template sync: invalid manifest at ${manifest}" >&2
      exit 0
    fi
  done

  manifest_tmp=''
  template_tmp=''
  pending_tmp=''
  trap '
    for temp in "${template_tmp}" "${manifest_tmp}" "${pending_tmp}"; do
      [ -z "${temp}" ] || rm -f -- "${temp}"
    done
  ' EXIT
  trap 'exit 1' HUP INT TERM
  # PIDs may be identical in different containers sharing these mounts.
  if ! manifest_tmp=$(mktemp "${templates_dir}/.tmp.default-templates-managed.$$.XXXXXX"); then
    # BusyBox test -w can succeed as root on a read-only bind mount.
    printf '%s\n' "Skipping default template sync: cannot create a temporary manifest in ${templates_dir}" >&2
    exit 0
  fi
  for template in "${DEFAULT_TEMPLATES_DIR}"/*.kis.yaml; do
    [ ! -L "${template}" ] && [ -f "${template}" ] || continue
    name=${template##*/}
    target="${templates_dir}/${name}"
    if [ -L "${target}" ] || { [ -e "${target}" ] && [ ! -f "${target}" ]; }; then
      continue
    fi

    managed_row=$(manifest_row "${name}" "${managed}")
    user_row="USER_MODIFIED  ${name}"

    image_sha=$(file_sha256 "${template}")
    if [ -f "${target}" ]; then
      [ "${managed_row}" != "${user_row}" ] || continue
      [ -r "${target}" ] && disk_sha=$(file_sha256 "${target}") || continue
      disk_row="${disk_sha}  ${name}"
      if [ -n "${managed_row}" ]; then
        if [ "${disk_row}" != "${managed_row}" ] &&
           ! manifest_contains "${disk_row}" "${pending}"; then
          printf '%s\n' "${user_row}" >> "${manifest_tmp}"
          continue
        fi
      elif [ "${disk_sha}" != "${image_sha}" ] &&
           ! manifest_contains "${disk_row}" "${pending}" &&
           ! manifest_contains "${disk_row}" "${DEFAULT_TEMPLATES_LEGACY_MANIFEST}"; then
        printf '%s\n' "${user_row}" >> "${manifest_tmp}"
        continue
      fi

      if [ "${disk_sha}" = "${image_sha}" ]; then
        printf '%s  %s\n' "${image_sha}" "${name}" >> "${manifest_tmp}"
        continue
      fi
    fi

    template_tmp=$(mktemp "${templates_dir}/.tmp.${name}.$$.XXXXXX")
    cp -- "${template}" "${template_tmp}"
    chmod 0644 "${template_tmp}"
    image_row="${image_sha}  ${name}"
    # Preserve earlier intents until the new managed manifest commits.
    if ! manifest_contains "${image_row}" "${pending}"; then
      pending_tmp=$(mktemp "${templates_dir}/.tmp.default-templates-pending.$$.XXXXXX")
      if [ -f "${pending}" ]; then
        cat -- "${pending}" > "${pending_tmp}"
      fi
      printf '%s\n' "${image_row}" >> "${pending_tmp}"
      chmod 0644 "${pending_tmp}"
      mv -fT -- "${pending_tmp}" "${pending}"
      pending_tmp=''
    fi
    mv -fT -- "${template_tmp}" "${target}"
    template_tmp=''
    printf '%s  %s\n' "${image_sha}" "${name}" >> "${manifest_tmp}"
  done

  # Keep prior rows for skipped files and defaults absent from this image.
  if [ -f "${managed}" ]; then
    awk '
      (separator = index($0, "  ")) {
        name = substr($0, separator + 2)
        if (FILENAME == ARGV[1]) {
          updated[name] = 1
        } else if (!(name in updated)) {
          print
        }
      }
    ' "${manifest_tmp}" "${managed}" >> "${manifest_tmp}"
  fi
  sort -k2 -o "${manifest_tmp}" "${manifest_tmp}"
  chmod 0644 "${manifest_tmp}"
  mv -fT -- "${manifest_tmp}" "${managed}"
  rm -f -- "${pending}"
  manifest_tmp=''
) 9< "${templates_dir}"

if [ -d "${DEFAULT_TEMPLATES_DIR}" ] && [ -d "${templates_dir}" ] && [ -w "${templates_dir}" ]; then
  sync_default_templates
fi

exec "$@"
