#!/usr/bin/env python3
"""Build and inspect the isolated W-F2 NXT cutover fixture.

This helper has no production data default.  Every write target is supplied by
the caller, and the verification driver creates those targets below /tmp.
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
from pathlib import Path


def load_calendar(path: Path):
    spec = importlib.util.spec_from_file_location("w_f2_nxt_calendar", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load calendar module: {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def encode(value: object) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode() + b"\n"


def prepare(args: argparse.Namespace) -> None:
    calendar = load_calendar(args.calendar_script)
    archive = args.data_root / "nxt-archiver"
    archive.mkdir(parents=True, exist_ok=True)
    days = ["20250304", "20250305", "20250306", "20250307"]
    first = {"dailyInfoList": [{"aggDd": day} for day in days]}
    terminal = {"dailyInfoList": []}
    responses = iter([first, terminal])

    def fetch(_url: str, _body: bytes):
        payload = next(responses)
        return json.dumps(payload, sort_keys=True).encode(), payload

    manifest = calendar.walk(
        archive,
        "https://www.nextrade.co.kr/dailyInfo/dailyInfoList.do",
        fetch,
        2,
        lambda: None,
        days[0],
        days[-1],
    )
    evidence: dict[str, object] = {}
    result = calendar.candidate(
        archive, manifest, evidence, args.contract, persist=False
    )
    calendar.atomic(archive / "calendar-evidence.json", calendar.encode(evidence))
    calendar.atomic(archive / "calendar-candidate.json", calendar.encode(result))
    ledger = args.data_root / "shared/market-calendar/market-ledger.json"
    calendar.atomic(
        ledger,
        calendar.encode({"schema_version": 2, "entries": result["entries"]}),
    )
    print(
        json.dumps(
            {
                "walk_id": manifest["walk_id"],
                "watermark": days[-1],
                "entry_count": len(result["entries"]),
                "raw_set_sha256": raw_set_sha256(archive / "calendar-raw"),
            },
            sort_keys=True,
        )
    )


def readiness(args: argparse.Namespace) -> None:
    raw = args.contract.read_bytes()
    contract = json.loads(raw)
    contract_hash = hashlib.sha256(raw).hexdigest()
    compatibility = contract.get("boundary_proof_compatibility", {})
    write_hash = compatibility.get("write_sha256", contract_hash)
    read_hashes = compatibility.get("read_sha256", [contract_hash])
    if contract_hash not in read_hashes:
        read_hashes = [*read_hashes, contract_hash]
    reader = {
        "status": "healthy",
        "reader_revision": args.revision,
        "market_ledger_read_versions": [1, 2],
        "provider_cache_read_versions": [1, 2],
        "candle_slot_contract_sha256": contract_hash,
        "boundary_proof_write_sha256": write_hash,
        "boundary_proof_read_sha256": read_hashes,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(encode({"status": "healthy", "calendar_reader": reader}))
    print(
        json.dumps(
            {
                "revision": args.revision,
                "candle_slot_contract_sha256": contract_hash,
                "readiness": str(args.output),
            },
            sort_keys=True,
        )
    )


def inspect(args: argparse.Namespace) -> None:
    cutover = json.loads(args.cutover.read_bytes())
    expected_hash = args.contract_hash
    if cutover.get("schema_version") != args.schema:
        raise RuntimeError(
            f"cutover schema mismatch: {cutover.get('schema_version')} != {args.schema}"
        )
    if cutover.get("reader_revisions") != {
        "rust": args.revision,
        "go": args.revision,
    }:
        raise RuntimeError("cutover reader revision mismatch")
    actual_hash = cutover.get("candle_slot_contract_sha256")
    if expected_hash is not None and actual_hash != expected_hash:
        raise RuntimeError(f"cutover contract mismatch: {actual_hash} != {expected_hash}")
    if expected_hash is None and "candle_slot_contract_sha256" in cutover:
        raise RuntimeError("legacy cutover unexpectedly contains the schema 3 contract field")
    print(
        json.dumps(
            {
                "schema_version": cutover["schema_version"],
                "reader_revision": args.revision,
                "candle_slot_contract_sha256": actual_hash,
                "artifact_sha256": hashlib.sha256(args.cutover.read_bytes()).hexdigest(),
                "watermark": cutover["watermark"],
            },
            sort_keys=True,
        )
    )


def raw_set_sha256(root: Path) -> str:
    digest = hashlib.sha256()
    files = sorted(path for path in root.iterdir() if path.is_file())
    if not files:
        raise RuntimeError("raw fixture set is empty")
    for path in files:
        digest.update(path.name.encode())
        digest.update(b"\0")
        digest.update(path.read_bytes())
        digest.update(b"\0")
    return digest.hexdigest()


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    prepare_parser = subparsers.add_parser("prepare")
    prepare_parser.add_argument("--calendar-script", type=Path, required=True)
    prepare_parser.add_argument("--contract", type=Path, required=True)
    prepare_parser.add_argument("--data-root", type=Path, required=True)
    prepare_parser.set_defaults(run=prepare)

    readiness_parser = subparsers.add_parser("readiness")
    readiness_parser.add_argument("--contract", type=Path, required=True)
    readiness_parser.add_argument("--revision", required=True)
    readiness_parser.add_argument("--output", type=Path, required=True)
    readiness_parser.set_defaults(run=readiness)

    inspect_parser = subparsers.add_parser("inspect")
    inspect_parser.add_argument("--cutover", type=Path, required=True)
    inspect_parser.add_argument("--schema", type=int, required=True)
    inspect_parser.add_argument("--revision", required=True)
    inspect_parser.add_argument("--contract-hash")
    inspect_parser.set_defaults(run=inspect)

    return parser.parse_args()


def main() -> None:
    args = parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
