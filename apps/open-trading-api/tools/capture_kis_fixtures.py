#!/usr/bin/env python3
"""Capture raw KIS fixture responses through the API gateway.

The gateway now supports `?raw=1` on registry-backed GET routes so fixture
capture can store the underlying KIS JSON even for routes that normally return
normalized envelopes.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path
from typing import Any, Dict, List
from urllib.parse import urlencode

import requests

# WTS serves the gateway on fixed host port 2997; BT keeps its historical
# configurable host port (3097 default). Preserve both domain defaults.
_APP_ROOT = Path(__file__).resolve().parents[1]
_DEFAULT_PORT = (
    "2997"
    if (_APP_ROOT / "strategy_builder").is_dir()
    else os.environ.get("API_GATEWAY_PORT", "3097")
)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--base-url",
        default=f"http://127.0.0.1:{_DEFAULT_PORT}",
        help="API gateway base URL (default: %(default)s)",
    )
    parser.add_argument(
        "--manifest",
        default="tests/fixtures/kis/manifest.json",
        help="fixture manifest path (default: %(default)s)",
    )
    parser.add_argument(
        "--output-dir",
        default="tests/fixtures/kis",
        help="output directory for captured fixtures (default: %(default)s)",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=30.0,
        help="per-request timeout in seconds (default: %(default)s)",
    )
    parser.add_argument(
        "--pause",
        type=float,
        default=0.6,
        help="delay between captures in seconds to avoid rate limits (default: %(default)s)",
    )
    parser.add_argument(
        "--only-trid",
        action="append",
        default=[],
        help="capture only specific TR_ID values (repeatable)",
    )
    return parser.parse_args()


def load_manifest(path: Path) -> List[Dict[str, Any]]:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, list):
        raise ValueError("manifest must be a JSON array")
    return data


def build_url(base_url: str, entry: Dict[str, Any]) -> str:
    query: Dict[str, Any] = dict(entry.get("params") or {})
    query["raw"] = "1"
    encoded = urlencode(query, doseq=True)
    return f"{base_url.rstrip('/')}{entry['path']}?{encoded}" if encoded else f"{base_url.rstrip('/')}{entry['path']}"


def capture_entry(
    session: requests.Session,
    base_url: str,
    output_root: Path,
    timeout: float,
    pause: float,
    entry: Dict[str, Any],
) -> Path:
    tr_id = entry["tr_id"]
    scenario = entry["scenario"]
    url = build_url(base_url, entry)
    headers = {"X-Trade-Mode": entry.get("mode", "vps")}

    for attempt in range(1, 4):
        response = session.request(
            method=entry.get("method", "GET"),
            url=url,
            headers=headers,
            json=entry.get("json"),
            timeout=timeout,
        )
        body = response.text
        if response.ok:
            payload = response.json()
            break
        if attempt < 3 and ("EGW00201" in body or response.status_code in {429, 500, 502, 503}):
            time.sleep(pause * attempt)
            continue
        response.raise_for_status()
    else:  # pragma: no cover - loop exits via break or raise
        raise RuntimeError(f"capture failed without response: {tr_id}/{scenario}")

    output_path = output_root / tr_id / f"{scenario}.json"
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )
    return output_path


def main() -> int:
    args = parse_args()
    manifest = load_manifest(Path(args.manifest))
    output_root = Path(args.output_dir)
    requested_trids = set(args.only_trid)
    session = requests.Session()
    failures: List[str] = []

    for entry in manifest:
        tr_id = entry["tr_id"]
        if requested_trids and tr_id not in requested_trids:
            continue
        try:
            saved = capture_entry(
                session,
                args.base_url,
                output_root,
                args.timeout,
                args.pause,
                entry,
            )
            print(f"[ok] {tr_id} {entry['scenario']} -> {saved}")
            time.sleep(args.pause)
        except Exception as exc:  # pragma: no cover - exercised during live capture
            failures.append(f"{tr_id}/{entry['scenario']}: {exc}")
            print(f"[error] {tr_id} {entry['scenario']}: {exc}", file=sys.stderr)

    if failures:
        print("\nfixture capture failed:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
