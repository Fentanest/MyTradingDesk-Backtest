#!/usr/bin/env bash
# Shared owner-file secret generator: creates a 0640 secret once, never prints values.
# Keep this file byte-for-byte identical between WTS and BT.

provision_hex_secret() {
  local target="$1"
  local generator="${2:-import secrets,sys; sys.stdout.write(secrets.token_hex(32))}"
  if [ -s "$target" ]; then
    chmod 0640 "$target"
    return 0
  fi
  install -d -m 0750 "$(dirname "$target")"
  local temporary
  temporary="$(mktemp "$(dirname "$target")/.runtime-secret.XXXXXX")"
  python3 -c "$generator" > "$temporary"
  chmod 0640 "$temporary"
  mv -n "$temporary" "$target" || true
  [ ! -e "$temporary" ] || rm -f "$temporary"
  chmod 0640 "$target"
}
