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

file_identity() {
  stat -c '%i:%s:%Y' -- "$1"
}

previous_file_identity() {
  stat -c '%i:%s:%Y:%h' -- "$1"
}

merge_manifest_rows() {
  # The first file contains replacements. DELETED is an in-memory tombstone.
  awk '
    (separator = index($0, "  ")) {
      name = substr($0, separator + 2)
      if (FILENAME == ARGV[1]) {
        updated[name] = 1
        if (substr($0, 1, separator - 1) != "DELETED") print
      } else if (!(name in updated)) {
        print
      }
    }
  ' "$@"
}

replace_manifest() {
  updates=$1
  destination=$2
  merged_tmp=$(mktemp "${templates_dir}/.tmp.${destination##*/}.$$.XXXXXX")
  if [ -f "${destination}" ]; then
    merge_manifest_rows "${updates}" "${destination}" > "${merged_tmp}"
  else
    merge_manifest_rows "${updates}" > "${merged_tmp}"
  fi
  sort -k2 -o "${merged_tmp}" "${merged_tmp}"
  chmod 0644 "${merged_tmp}"
  mv -fT -- "${merged_tmp}" "${destination}"
  merged_tmp=''
}

settle_pending() {
  [ -f "${pending}" ] || return 0
  while IFS= read -r entry || [ -n "${entry}" ]; do
    name=${entry#*"  "}
    case "${name}" in
      */*|*\\*|"${entry}") continue ;;
      *.kis.yaml) ;;
      *) continue ;;
    esac
    target="${templates_dir}/${name}"
    if [ -L "${target}" ] || { [ -e "${target}" ] && [ ! -f "${target}" ]; }; then
      printf 'USER_MODIFIED  %s\n' "${name}" >> "${manifest_tmp}"
      continue
    fi
    if [ ! -e "${target}" ]; then
      printf 'DELETED  %s\n' "${name}" >> "${manifest_tmp}"
      continue
    fi
    if ! disk_old_id=$(previous_file_identity "${target}") || ! disk_sha=$(file_sha256 "${target}"); then
      # Keep the evidence when the file cannot yet be inspected.
      if [ -z "${unsettled_tmp}" ]; then
        unsettled_tmp=$(mktemp "${templates_dir}/.tmp.default-templates-unsettled.$$.XXXXXX")
      fi
      printf '%s\n' "${entry}" >> "${unsettled_tmp}"
      continue
    fi

    disk_id=${disk_old_id%:*}
    new_sha=${entry%% *}
    identities=${entry#* }
    identities=${identities%%"  "*}
    old_id=${identities%% *}
    new_id=${identities#* }
    managed_row=$(manifest_row "${name}" "${managed}")
    disk_row="${disk_sha}  ${name}"
    if [ "${disk_id}" = "${new_id}" ] && [ "${disk_sha}" = "${new_sha}" ]; then
      printf '%s\n' "${disk_row}" >> "${manifest_tmp}"
    elif [ "${disk_old_id}" = "${old_id}" ] &&
         { [ "${disk_row}" = "${managed_row}" ] ||
           { [ -z "${managed_row}" ] && manifest_contains "${disk_row}" "${DEFAULT_TEMPLATES_LEGACY_MANIFEST}"; }; }; then
      : # Rename never occurred. Keep the prior management state.
    else
      printf 'USER_MODIFIED  %s\n' "${name}" >> "${manifest_tmp}"
    fi
  done < "${pending}"

  # Checkpoint settlement before a later replacement can supersede its intent.
  if [ -s "${manifest_tmp}" ]; then
    replace_manifest "${manifest_tmp}" "${managed}"
    : > "${manifest_tmp}"
  fi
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
  merged_tmp=''
  unsettled_tmp=''
  trap '
    for temp in "${template_tmp}" "${manifest_tmp}" "${pending_tmp}" "${merged_tmp}" "${unsettled_tmp}"; do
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
  settle_pending
  for template in "${DEFAULT_TEMPLATES_DIR}"/*.kis.yaml; do
    [ ! -L "${template}" ] && [ -f "${template}" ] || continue
    name=${template##*/}
    target="${templates_dir}/${name}"
    if [ -L "${target}" ] || { [ -e "${target}" ] && [ ! -f "${target}" ]; }; then
      continue
    fi

    [ -z "${unsettled_tmp}" ] || [ -z "$(manifest_row "${name}" "${unsettled_tmp}")" ] || continue
    managed_row=$(manifest_row "${name}" "${managed}")
    user_row="USER_MODIFIED  ${name}"

    image_sha=$(file_sha256 "${template}")
    if [ -f "${target}" ]; then
      [ "${managed_row}" != "${user_row}" ] || continue
      [ -r "${target}" ] && disk_sha=$(file_sha256 "${target}") || continue
      disk_row="${disk_sha}  ${name}"
      if [ -n "${managed_row}" ]; then
        if [ "${disk_row}" != "${managed_row}" ]; then
          printf '%s\n' "${user_row}" >> "${manifest_tmp}"
          continue
        fi
      elif [ "${disk_sha}" != "${image_sha}" ] &&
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
    old_id=NONE
    if [ -f "${target}" ]; then
      old_id=$(previous_file_identity "${target}")
    fi
    new_id=$(file_identity "${template_tmp}")
    pending_tmp=$(mktemp "${templates_dir}/.tmp.default-templates-intent.$$.XXXXXX")
    printf '%s %s %s  %s\n' "${image_sha}" "${old_id}" "${new_id}" "${name}" > "${pending_tmp}"
    replace_manifest "${pending_tmp}" "${pending}"
    mv -fT -- "${template_tmp}" "${target}"
    template_tmp=''
    printf '%s INSTALLED %s  %s\n' "${image_sha}" "${new_id}" "${name}" > "${pending_tmp}"
    replace_manifest "${pending_tmp}" "${pending}"
    rm -f -- "${pending_tmp}"
    pending_tmp=''
    printf '%s  %s\n' "${image_sha}" "${name}" >> "${manifest_tmp}"
  done

  replace_manifest "${manifest_tmp}" "${managed}"
  if [ -n "${unsettled_tmp}" ]; then
    chmod 0644 "${unsettled_tmp}"
    mv -fT -- "${unsettled_tmp}" "${pending}"
    unsettled_tmp=''
  else
    rm -f -- "${pending}"
  fi
) 9< "${templates_dir}"

if [ -d "${templates_dir}" ] && [ -w "${templates_dir}" ] &&
   { [ -d "${DEFAULT_TEMPLATES_DIR}" ] || [ -f "${templates_dir}/.default-templates-pending.sha256" ]; }; then
  sync_default_templates
fi

exec "$@"
