#!/usr/bin/env bash
# Safe .env key/value parser: never source/eval .env files, never execute values.
# Keep this file byte-for-byte identical between WTS and BT.

# Parse one .env line into MTD_ENV_KEY / MTD_ENV_VALUE.
# Returns 1 for blank, comment (unless include_commented=1), malformed or invalid key lines.
# Handles CRLF, leading whitespace, `export ` prefix and matching single/double quotes.
mtd_parse_env_line() {
  local line="${1:-}" inc="${2:-0}"
  MTD_ENV_KEY=""
  MTD_ENV_VALUE=""
  line="${line%$'\r'}"
  line="${line#"${line%%[![:space:]]*}"}"
  if [ "${line:0:1}" = "#" ]; then
    [ "${inc}" = "1" ] || return 1
    line="${line#\#}"
    line="${line#"${line%%[![:space:]]*}"}"
  fi
  [ -n "${line}" ] || return 1
  case "${line}" in
    export[[:space:]]*)
      line="${line#export}"
      line="${line#"${line%%[![:space:]]*}"}"
      ;;
  esac
  case "${line}" in
    *=*) ;;
    *) return 1 ;;
  esac
  local key="${line%%=*}" value="${line#*=}"
  [[ "${key}" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || return 1
  if [ "${#value}" -ge 2 ]; then
    case "${value}" in
      \"*\") value="${value:1:${#value}-2}" ;;
      \'*\') value="${value:1:${#value}-2}" ;;
    esac
  fi
  MTD_ENV_KEY="${key}"
  MTD_ENV_VALUE="${value}"
  return 0
}

# Read the last value for a key from a .env file without executing any code.
# Prints the value (possibly empty) and returns 0 when the key exists; returns 1 if absent.
mtd_read_env_value() {
  local file="$1" wanted="$2" line found=0 value=""
  [ -f "${file}" ] || return 1
  while IFS= read -r line || [ -n "${line}" ]; do
    mtd_parse_env_line "${line}" 0 || continue
    [ "${MTD_ENV_KEY}" = "${wanted}" ] || continue
    value="${MTD_ENV_VALUE}"
    found=1
  done < "${file}"
  [ "${found}" = "1" ] || return 1
  printf '%s' "${value}"
}

# Export every valid key/value from a .env file without sourcing it.
mtd_load_env_file() {
  local file="$1" line
  [ -f "${file}" ] || return 0
  while IFS= read -r line || [ -n "${line}" ]; do
    mtd_parse_env_line "${line}" 0 || continue
    export "${MTD_ENV_KEY}=${MTD_ENV_VALUE}"
  done < "${file}"
  return 0
}
