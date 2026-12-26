#!/usr/bin/env python3
"""Verify candle environment key names without reading operator values.

U7 replaces WTS provider/account inventories. The fixed public inventory is
checked against the example; an optional operator file is checked by names only.
"""
from __future__ import annotations
import argparse
import os
import re
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.utils import ContractError  # noqa: E402


REPO_ROOT = Path(__file__).resolve().parents[1]
ROOT_ENV = REPO_ROOT / ".env"
ROOT_EXAMPLE = REPO_ROOT / ".env.example"
BACKTESTER_EXAMPLE = REPO_ROOT / "apps/open-trading-api/backtester/.env.example"
EXPECTED_AUXILIARY_KEYS = {BACKTESTER_EXAMPLE: (
    "MCP_PORT", "MCP_HOST", "KIS_MCP_DATA_DIR", "KIS_API_TIMEOUT",
)}
# These standalone inputs are intentionally absent from the candle root env.
ALLOWED_FILE_ONLY_KEYS = {BACKTESTER_EXAMPLE: frozenset({
    "MCP_PORT", "MCP_HOST", "KIS_MCP_DATA_DIR",
})}
AUXILIARY_SOURCE_ROOTS = {BACKTESTER_EXAMPLE: BACKTESTER_EXAMPLE.parent}
TOKEN_RE = re.compile(r"\b[A-Z][A-Z0-9_]{2,}\b")
EXPECTED_KEYS = (
    # U7: all three KIS pairs are materialized to the gateway owner files.
    'KIS_PROD_APP_1',
    'KIS_PROD_SEC_1',
    'KIS_PROD_APP_2',
    'KIS_PROD_SEC_2',
    'KIS_PROD_APP_3',
    'KIS_PROD_SEC_3',
    'LS_PROD_APP_1',
    'LS_PROD_SEC_1',
    'LS_PROD_APP_2',
    'LS_PROD_SEC_2',
    'LS_PROD_APP_3',
    'LS_PROD_SEC_3',
    'FINNHUB_API_KEY',
    'API_GATEWAY_DATA_DIR',
    'API_GATEWAY_PORT',
    'API_GATEWAY_REQUIRED_CREDENTIAL_FILES',
    'APP_GID',
    'APP_UID',
    'BACKTESTER_DATA_DIR',
    'CANDLE_BONDS_DATA_DIR',
    'CANDLE_DERIVATIVES_DATA_DIR',
    'CANDLE_INDEX_CALENDAR_EVIDENCE_AT',
    'CANDLE_INDEX_DATA_DIR',
    'CANDLE_INGESTION_AUTO_PROMOTE',
    'CANDLE_INGESTION_RUN_REQUEST_CAP',
    'CANDLE_INGESTION_RUN_WALL_SECONDS',
    'CANDLE_INGESTION_SEED_ASSET',
    'CANDLE_INGESTION_SEED_ONCE',
    'CANDLE_INGESTION_SEED_SYMBOL',
    'CANDLE_MINUTE_PERIODS',
    'CANDLE_STORE_DATA_DIR',
    'CANDLE_UPDATE_AT',
    'CANDLE_UPDATE_AT_KRX',
    'CANDLE_UPDATE_AT_NXT',
    'CANDLE_UPDATE_ENABLED',
    'CANDLE_UPDATE_THROTTLE_MS',
    'CANDLE_UPDATE_VENUES',
    'CANDLE_UPDATE_WINDOW_DAYS_D',
    'CORE_ENGINE_DATA_DIR',
    'CORE_ENGINE_PORT',
    'DIAGNOSTICS_DATA_DIR',
    'DOCKER_GID',
    'IMAGE_TAG',
    'INVESTOR_FLOW_DATA_DIR',
    'KIS_API_TIMEOUT',
    'KIS_COLLECTION_RPS',
    'KIS_PRODUCT_CODE',
    'KIS_PROD_COLLECTION_PERCENT',
    'KIS_REIMPORT_DATA_DIR',
    'LEAN_BACKTEST_TIMEOUT_SECONDS',
    'LEAN_CONTAINER_CPUS',
    'LEAN_CONTAINER_MEMORY',
    'LEAN_CONTAINER_PIDS_LIMIT',
    'LEAN_ENGINE_IMAGE',
    'LEAN_IMAGE_PULL_TIMEOUT_SECONDS',
    'LEAN_MAX_CONCURRENT_RUNS',
    'LS_COORDINATOR_PORT',
    'LS_COORDINATOR_SECRETS_DIR',
    'LS_EGRESS_FIREWALL_STATE_REQUIRED',
    'LS_PROD_URL',
    'N1_RECONCILE_MAX_BYTES',
    'N1_RECONCILE_MAX_ENTRIES',
    'N1_RECONCILE_MAX_SERIES',
    'N1_RECONCILE_MAX_WALL_SECONDS',
    'NEXT_PUBLIC_WTS_URL',
    'NXT_ARCHIVER_DATA_DIR',
    # D547: optional NXT archiver User-Agent contact; empty means no contact.
    'NXT_ARCHIVE_CONTACT',
    'OPERATIONS_DATA_DIR',
    'RUST_LOG',
    'SEC_API_USER_AGENT',
    'SEC_EGRESS_DIAGNOSTICS_HOST_DIR',
    'SEC_RECOVERY_FILE_GID',
    'SEC_REQUEST_MIN_INTERVAL_SECONDS',
    'SHARED_DATA_DIR',
    'TZ',
    'US_CANDLE_DEEPEN_AT_KST',
    'US_CANDLE_DEEPEN_ENABLED',
    'US_CANDLE_UPDATE_AT_ET',
    'US_CANDLE_UPDATE_ENABLED',
    'US_MINUTE_EVICTION_RISK_THRESHOLD',
    'US_MINUTE_OVERHEAD_FACTOR',
    'WEB_GATEWAY_BIND',
    'WEB_GATEWAY_PORT',
)

def load_keys(path: Path) -> tuple[str, ...]:
    keys = []
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        match = re.match(r"^([A-Z][A-Z0-9_]*)=", line)
        if not match:
            raise ContractError(f"{path.name}:{number} invalid assignment")
        key = match.group(1)
        if key in keys:
            raise ContractError(f"{path.name} duplicate key: {key}")
        keys.append(key)
    return tuple(keys)


def scoped_reference_tokens(source_root: Path) -> set[str]:
    tokens = set()
    for directory, dirs, files in os.walk(source_root):
        dirs[:] = [name for name in dirs if name not in {
            "node_modules", ".next", "__pycache__", ".pytest_cache", "data", ".git", "tests",
        }]
        for name in files:
            path = Path(directory) / name
            if name.startswith(".env") or path.suffix.lower() == ".md":
                continue
            data = path.read_bytes()
            if b"\0" not in data:
                tokens.update(TOKEN_RE.findall(data.decode("utf-8", errors="ignore")))
    return tokens


def verify_auxiliary_references() -> None:
    for example, expected in EXPECTED_AUXILIARY_KEYS.items():
        keys = load_keys(example)
        if keys != expected:
            raise ContractError("backtester example key inventory/order differs from standalone contract")
        if set(keys) - set(EXPECTED_KEYS) != ALLOWED_FILE_ONLY_KEYS[example]:
            raise ContractError("backtester standalone-only key exception differs from candle contract")
        missing = sorted(set(keys) - scoped_reference_tokens(AUXILIARY_SOURCE_ROOTS[example]))
        if missing:
            raise ContractError(f"backtester example has unreferenced keys: {missing}")


def check(*, examples_only: bool = False) -> None:
    if load_keys(ROOT_EXAMPLE) != EXPECTED_KEYS:
        raise ContractError(".env.example key inventory/order differs from candle contract")
    verify_auxiliary_references()
    if not examples_only and ROOT_ENV.exists():
        # Only names are compared; no value is parsed, compared or printed.
        unknown = sorted(set(load_keys(ROOT_ENV)) - set(EXPECTED_KEYS))
        if unknown:
            raise ContractError(f"operator env contains unsupported keys: {unknown}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="compare environment contracts")
    parser.add_argument("--examples-only", action="store_true")
    args = parser.parse_args()
    if not args.check:
        parser.error("--check is required")
    try:
        check(examples_only=args.examples_only)
    except (OSError, ContractError) as exc:
        print(str(exc), file=sys.stderr)
        return 1
    print(f"candle environment key contract OK: {len(EXPECTED_KEYS)} example keys (values suppressed)")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
