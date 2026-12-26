#!/usr/bin/env python3
"""Import one bounded N1 B recollection batch into E-CTL.

Conclusion: imports are dry-run by default, capped at 500 series, and select
only records whose checked owner is ``b_ls_recollection``. The core endpoint
persists requests as ``new`` and never performs transport in the import call;
the KST 04:00–09:00 scheduler is the sole automatic dispatcher.

Rejected alternatives: bulk-loading the full plan would amplify E-CTL's durable
ledger writes, and accepting F/KIS/Toss records would cross canonical ownership
or the user's call allowlist.
"""

from __future__ import annotations
import sys

import argparse
import hashlib
import json
import os
import urllib.error
import urllib.request
from collections import Counter
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.utils import sha256_file  # noqa: E402

from typing import Any

MAX_BATCH = 500


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    parser.add_argument("--plan", type=Path, required=True)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument(
        "--endpoint",
        default=(
            f"http://127.0.0.1:{os.environ.get('CORE_ENGINE_PORT', '3098')}"
            "/internal/candles/ingestion/integrity-recollection"
        ),
    )
    parser.add_argument("--offset", type=int, default=0)
    parser.add_argument("--limit", type=int, default=100)
    parser.add_argument("--execute", action="store_true")
    return parser


def _sha256(path: Path) -> str:
    return sha256_file(path)



def _load_batch(args: argparse.Namespace) -> tuple[list[dict[str, Any]], str]:
    if args.offset < 0 or args.limit < 1 or args.limit > MAX_BATCH:
        raise ValueError(f"offset must be nonnegative and limit must be 1..{MAX_BATCH}")
    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    if manifest.get("kind") != "n1_b_recollection_plan":
        raise ValueError("manifest is not an N1 B recollection plan")
    if manifest.get("artifact", {}).get("sha256") != _sha256(args.plan):
        raise ValueError("recollection plan SHA-256 does not match its manifest")
    map_hash = str(manifest.get("source", {}).get("missing_map_sha256", ""))
    if len(map_hash) != 64:
        raise ValueError("recollection plan lacks the B-2 missing-map SHA-256")
    eligible: list[dict[str, Any]] = []
    with args.plan.open(encoding="utf-8") as handle:
        for raw_line in handle:
            record = json.loads(raw_line)
            if record.get("owner") != "b_ls_recollection":
                continue
            provider = str(record.get("provider", ""))
            kis_kr = (record.get("asset"), provider) in {
                ("equity_kr", "kis:FHKST03010100,FHKST03010230"),
                ("index_kr", "kis:FHKUP03500100,FHKUP03500200"),
            }
            if record.get("dispatchable") is not True or not (provider.startswith("ls:") or kis_kr):
                raise ValueError("B-owned plan record violates assigned-provider dispatch contract")
            if record.get("missing_map_sha256") != map_hash:
                raise ValueError("plan record missing-map hash mismatch")
            eligible.append(record)
    eligible.sort(
        key=lambda item: (
            int(item["observed_page_lower_bound"]),
            item["asset"],
            item["request_market"],
            item["timeframe"],
            item["symbol"],
        )
    )
    return eligible[args.offset : args.offset + args.limit], map_hash


def _post(endpoint: str, record: dict[str, Any], map_hash: str) -> dict[str, Any]:
    body = {
        "asset": record["asset"],
        "market": record["request_market"],
        "symbol": record["symbol"],
        "timeframe": record["timeframe"],
        "required_start_date": record["required_start_date"],
        "required_end_date": record["required_end_date"],
        "missing_map_sha256": map_hash,
    }
    request = urllib.request.Request(
        endpoint,
        data=json.dumps(body, separators=(",", ":")).encode(),
        headers={"content-type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            result = json.load(response)
            result["http_status"] = response.status
            return result
    except urllib.error.HTTPError as error:
        detail = error.read().decode(errors="replace")
        raise RuntimeError(
            f"recollection import HTTP {error.code}: {detail}"
        ) from error


def main() -> int:
    args = _parser().parse_args()
    batch, map_hash = _load_batch(args)
    result: dict[str, Any] = {
        "schema_version": 1,
        "mode": "execute" if args.execute else "dry_run",
        "offset": args.offset,
        "limit": args.limit,
        "selected": len(batch),
        "missing_map_sha256": map_hash,
        "transport_started_by_import": False,
        "dispatch_window": "Asia/Seoul 04:00 <= local < 09:00",
        "observed_page_lower_bound": sum(
            int(record["observed_page_lower_bound"]) for record in batch
        ),
        "by_axis": dict(
            sorted(
                Counter(
                    f"{record['asset']}/{record['request_market']}/{record['timeframe']}"
                    for record in batch
                ).items()
            )
        ),
        "series_plan_ids": [record["series_plan_id"] for record in batch],
    }
    if args.execute:
        responses = [_post(args.endpoint, record, map_hash) for record in batch]
        if any(
            response.get("transport_started") is not False for response in responses
        ):
            raise RuntimeError("core import endpoint unexpectedly started transport")
        result["responses"] = responses
        result["created"] = sum(
            not response.get("duplicate", False) for response in responses
        )
        result["duplicates"] = sum(
            bool(response.get("duplicate")) for response in responses
        )
    print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
