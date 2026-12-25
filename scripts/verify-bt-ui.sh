#!/usr/bin/env bash
# Read-only BT UI regression gate launcher.
#
# Locates a locally installed `playwright` module without hard-coded host paths,
# injects its node_modules directory through NODE_PATH, and runs the Playwright
# regression script against BT_UI_URL (default http://127.0.0.1:8081).
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/.." && pwd)"
# shellcheck source=lib/run-ui-playwright.sh
source "${script_dir}/lib/run-ui-playwright.sh"
mtd_run_ui_playwright "verify-bt-ui" "verify-bt-ui-playwright.mjs" "${script_dir}" "${repo_root}"
