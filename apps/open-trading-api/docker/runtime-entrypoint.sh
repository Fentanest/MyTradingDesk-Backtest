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

staging_witness_matches() {
  case "$2" in
    */*|*\\*|*[[:space:]]*|*.kis.yaml) return 1 ;;
    ".default-templates-staged.$1."?*) ;;
    *) return 1 ;;
  esac
  witness="${templates_dir}/$2"
  [ ! -L "${witness}" ] && [ -f "${witness}" ] &&
    [ "$(file_identity "${witness}")" = "$3" ] &&
    [ "$(file_sha256 "${witness}")" = "$4" ]
}

settle_pending() {
  [ -s "${pending}" ] || return 0
  while IFS= read -r entry || [ -n "${entry}" ]; do
    name=${entry#*"  "}
    case "${name}" in
      */*|*\\*|"${entry}") continue ;;
      *.kis.yaml) ;;
      *) continue ;;
    esac
    IFS=' ' read -r new_sha old_id new_id staged_base extra <<EOF
${entry%%"  "*}
EOF
    staged_verified=false
    if [ -z "${extra}" ] && staging_witness_matches "${name}" "${staged_base}" "${new_id}" "${new_sha}"; then
      staged_verified=true
    fi

    target="${templates_dir}/${name}"
    if [ -L "${target}" ] || { [ -e "${target}" ] && [ ! -f "${target}" ]; }; then
      printf 'USER_MODIFIED  %s\n' "${name}" >> "${manifest_tmp}"
    elif [ ! -e "${target}" ]; then
      printf 'DELETED  %s\n' "${name}" >> "${manifest_tmp}"
    elif ! disk_old_id=$(previous_file_identity "${target}") || ! disk_sha=$(file_sha256 "${target}"); then
      # Keep the evidence when the file cannot yet be inspected.
      if [ -z "${unsettled_tmp}" ]; then
        unsettled_tmp=$(mktemp "${templates_dir}/.tmp.default-templates-unsettled.$$.XXXXXX")
      fi
      printf '%s\n' "${entry}" >> "${unsettled_tmp}"
      continue
    else
      disk_id=${disk_old_id%:*}
      managed_row=$(manifest_row "${name}" "${managed}")
      disk_row="${disk_sha}  ${name}"
      if [ -z "${extra}" ] && [ "${disk_id}" = "${new_id}" ] && [ "${disk_sha}" = "${new_sha}" ]; then
        printf '%s\n' "${disk_row}" >> "${manifest_tmp}"
      elif [ "${disk_old_id}" = "${old_id}" ] && [ "${staged_verified}" = true ] &&
           { [ "${disk_row}" = "${managed_row}" ] ||
             { [ -z "${managed_row}" ] && manifest_contains "${disk_row}" "${DEFAULT_TEMPLATES_LEGACY_MANIFEST}"; }; }; then
        : # The rename source is still present. Keep the prior management state.
      else
        printf 'USER_MODIFIED  %s\n' "${name}" >> "${manifest_tmp}"
      fi
    fi
    if [ "${staged_verified}" = true ]; then
      if [ -z "${retired_tmp}" ]; then
        retired_tmp=$(mktemp "${templates_dir}/.tmp.default-templates-retired.$$.XXXXXX")
      fi
      printf '%s\n' "${staged_base}" >> "${retired_tmp}"
    fi
  done < "${pending}"

  # Checkpoint settlement before replacing its intent or removing a witness.
  if [ -s "${manifest_tmp}" ]; then
    replace_manifest "${manifest_tmp}" "${managed}"
    : > "${manifest_tmp}"
  fi
  pending_tmp=$(mktemp "${templates_dir}/.tmp.default-templates-settled.$$.XXXXXX")
  if [ -n "${unsettled_tmp}" ]; then
    cat -- "${unsettled_tmp}" > "${pending_tmp}"
  fi
  chmod 0644 "${pending_tmp}"
  mv -fT -- "${pending_tmp}" "${pending}"
  pending_tmp=''
  # No surviving intent can interpret the following unlink as a rename.
  if [ -n "${retired_tmp}" ]; then
    while IFS= read -r retired_base; do
      rm -f -- "${templates_dir}/${retired_base}"
    done < "${retired_tmp}"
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
  staged_entry=''
  pending_tmp=''
  merged_tmp=''
  unsettled_tmp=''
  retired_tmp=''
  trap '
    # A signal can arrive after publishing the intent and before disarming cleanup.
    if [ -n "${template_tmp}" ] &&
       { [ -z "${staged_entry}" ] || ! manifest_contains "${staged_entry}" "${pending}"; }; then
      rm -f -- "${template_tmp}"
    fi
    for temp in "${manifest_tmp}" "${pending_tmp}" "${merged_tmp}" "${unsettled_tmp}" "${retired_tmp}"; do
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

    staged_entry=''
    template_tmp=$(mktemp "${templates_dir}/.default-templates-staged.${name}.$$.XXXXXX")
    cp -- "${template}" "${template_tmp}"
    chmod 0644 "${template_tmp}"
    old_id=NONE
    if [ -f "${target}" ]; then
      old_id=$(previous_file_identity "${target}")
    fi
    staged="${template_tmp}"
    new_id=$(file_identity "${staged}")
    staged_entry="${image_sha} ${old_id} ${new_id} ${staged##*/}  ${name}"
    pending_tmp=$(mktemp "${templates_dir}/.tmp.default-templates-intent.$$.XXXXXX")
    printf '%s\n' "${staged_entry}" > "${pending_tmp}"
    replace_manifest "${pending_tmp}" "${pending}"
    template_tmp=''
    mv -fT -- "${staged}" "${target}"
    printf '%s INSTALLED %s NONE  %s\n' "${image_sha}" "${new_id}" "${name}" > "${pending_tmp}"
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
