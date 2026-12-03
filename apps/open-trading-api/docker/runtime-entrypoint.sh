#!/bin/sh
# Track D: create only the private root and exact mounted domains. Recreating the
# former flat layout or probing old paths would repopulate the retired host root.
set -eu

DATA_ROOT="${DATA_ROOT:-/app/data}"
DEFAULT_TEMPLATES_DIR="${DEFAULT_TEMPLATES_DIR:-/opt/mytradingdesk/default-templates}"
DEFAULT_TEMPLATES_LEGACY_MANIFEST="${DEFAULT_TEMPLATES_LEGACY_MANIFEST:-/opt/mytradingdesk/default-templates-legacy.sha256}"
templates_dir="${DATA_ROOT}/backtester/templates"

mkdir -p \
  "${DATA_ROOT}" \
  "${DATA_ROOT}/backtest-cache" \
  "${DATA_ROOT}/shared/market-trends" \
  "${DATA_ROOT}/shared/strategies" \
  "${DATA_ROOT}/backtester/mcp/jobs" \
  "${DATA_ROOT}/backtester/mcp/reports" \
  "${DATA_ROOT}/backtester/templates" \
  "${DATA_ROOT}/backtester/workspace"

file_sha256() {
  # Hash stdin so filenames never affect sha256sum's output format.
  checksum=$(sha256sum < "$1") || return 1
  printf '%s\n' "${checksum%% *}"
}

manifest_contains() {
  [ ! -L "$2" ] && [ -f "$2" ] && grep -Fqx -- "$1" "$2"
}

sync_default_templates() (
  export LC_ALL=C
  # Both containers mount this directory. Lock its inode without a lockfile.
  flock -x 9
  managed="${templates_dir}/.default-templates-managed.sha256"
  if [ -L "${managed}" ] || { [ -e "${managed}" ] && [ ! -f "${managed}" ]; }; then
    printf '%s\n' "Skipping default template sync: invalid manifest at ${managed}" >&2
    exit 0
  fi

  manifest_tmp=''
  template_tmp=''
  trap 'test -z "${template_tmp}" || rm -f -- "${template_tmp}"; test -z "${manifest_tmp}" || rm -f -- "${manifest_tmp}"' EXIT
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

    image_sha=$(file_sha256 "${template}")
    if [ -f "${target}" ]; then
      disk_sha=$(file_sha256 "${target}")
      if [ "${disk_sha}" = "${image_sha}" ]; then
        printf '%s  %s\n' "${image_sha}" "${name}" >> "${manifest_tmp}"
        continue
      fi
      row="${disk_sha}  ${name}"
      if ! manifest_contains "${row}" "${managed}" &&
         ! manifest_contains "${row}" "${DEFAULT_TEMPLATES_LEGACY_MANIFEST}"; then
        continue
      fi
    fi

    template_tmp=$(mktemp "${templates_dir}/.tmp.${name}.$$.XXXXXX")
    cp -- "${template}" "${template_tmp}"
    chmod 0644 "${template_tmp}"
    mv -fT -- "${template_tmp}" "${target}"
    template_tmp=''
    printf '%s  %s\n' "${image_sha}" "${name}" >> "${manifest_tmp}"
  done

  chmod 0644 "${manifest_tmp}"
  mv -fT -- "${manifest_tmp}" "${managed}"
  manifest_tmp=''
) 9< "${templates_dir}"

if [ -d "${DEFAULT_TEMPLATES_DIR}" ] && [ -w "${templates_dir}" ]; then
  sync_default_templates
fi

exec "$@"
