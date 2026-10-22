#!/usr/bin/env python3
"""Bounded, restart-safe observers for the remaining LS live-session gates.

The investor and Nasdaq modes only consume Redis pub/sub emitted by the already
running feed.  They do not register an extra LS subscription or make REST
requests.  The old scheduled ``nqes`` mode is retired and always exits before
network access. The preserved LS observer is available only through the
explicit ``nqes-diagnostic`` mode; its proxy remains behind the coordinator.

P1 Track B conclusions: Nasdaq events follow the checked-in ``kind="trade"``
contract and the five-symbol manifest intersection; the old ``trade_tick`` plus
IEX/BRK.B category gate is rejected. o3101 keeps the reserved empty ``gubun``
because the LS field spec publishes no enumerated value, and records response
shape plus non-secret credential identity on the next scheduled call.
"""

from __future__ import annotations

import argparse
import json
import os
import select
import socket
import tempfile
import time
import urllib.error
import urllib.request
from collections import Counter, defaultdict
from datetime import UTC, datetime
from pathlib import Path
from typing import Any
from zoneinfo import ZoneInfo

# 캔들 저장소 호스트 게시 포트(.env.example 기본값). 환경 변수로 바꾼다.
REDIS_PORT = int(os.environ.get("REDIS_PORT", "6380"))
LS_COORDINATOR_PORT = int(os.environ.get("LS_COORDINATOR_PORT", "3096"))
API_GATEWAY_PORT = int(os.environ.get("API_GATEWAY_PORT", "3097"))

ROOT = Path(__file__).resolve().parents[1]
DIAGNOSTICS = ROOT / "data/diagnostics/operations"
MARKET_EVENT_CONTRACT = (
    ROOT / "apps/open-trading-api/contracts/ls-market-event-contract.json"
)
KST = ZoneInfo("Asia/Seoul")


def atomic_json(path: Path, payload: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, raw = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(
                payload, handle, ensure_ascii=False, sort_keys=True, allow_nan=False
            )
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(raw, path)
    finally:
        if os.path.exists(raw):
            os.unlink(raw)


def read_json(path: Path, default: Any) -> Any:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return default


def resp_command(parts: list[str]) -> bytes:
    encoded = [part.encode() for part in parts]
    return f"*{len(encoded)}\r\n".encode() + b"".join(
        f"${len(part)}\r\n".encode() + part + b"\r\n" for part in encoded
    )


def parse_resp(buffer: bytes, offset: int = 0) -> tuple[Any, int] | None:
    if offset >= len(buffer):
        return None
    prefix = buffer[offset : offset + 1]
    line_end = buffer.find(b"\r\n", offset + 1)
    if line_end < 0:
        return None
    header = buffer[offset + 1 : line_end]
    cursor = line_end + 2
    if prefix in {b"+", b"-"}:
        return header.decode(errors="replace"), cursor
    if prefix == b":":
        return int(header), cursor
    if prefix == b"$":
        size = int(header)
        if size < 0:
            return None, cursor
        if len(buffer) < cursor + size + 2:
            return None
        return buffer[cursor : cursor + size].decode(
            errors="replace"
        ), cursor + size + 2
    if prefix == b"*":
        count = int(header)
        values: list[Any] = []
        for _ in range(count):
            parsed = parse_resp(buffer, cursor)
            if parsed is None:
                return None
            value, cursor = parsed
            values.append(value)
        return values, cursor
    raise ValueError(f"unsupported RESP prefix {prefix!r}")


def redis_mget_json(keys: list[str]) -> tuple[dict[str, dict[str, Any]], str | None]:
    if not keys:
        return {}, None
    try:
        with socket.create_connection(("127.0.0.1", REDIS_PORT), timeout=5) as conn:
            conn.sendall(resp_command(["MGET", *keys]))
            conn.settimeout(5)
            buffer = b""
            while True:
                parsed = parse_resp(buffer)
                if parsed is not None:
                    values, _ = parsed
                    break
                chunk = conn.recv(1024 * 1024)
                if not chunk:
                    return {}, "redis_connection_closed"
                buffer += chunk
    except (OSError, ValueError) as error:
        return {}, type(error).__name__
    if not isinstance(values, list) or len(values) != len(keys):
        return {}, "unexpected_redis_response"
    decoded: dict[str, dict[str, Any]] = {}
    for key, raw in zip(keys, values, strict=True):
        if not isinstance(raw, str):
            continue
        try:
            event = json.loads(raw)
        except json.JSONDecodeError:
            continue
        if isinstance(event, dict):
            decoded[key] = event
    return decoded, None


def subscribe(channels: list[str], duration_seconds: int):
    with socket.create_connection(("127.0.0.1", REDIS_PORT), timeout=5) as conn:
        conn.sendall(resp_command(["SUBSCRIBE", *channels]))
        conn.setblocking(False)
        deadline = time.monotonic() + duration_seconds
        buffer = b""
        while time.monotonic() < deadline:
            ready, _, _ = select.select(
                [conn], [], [], min(1.0, deadline - time.monotonic())
            )
            if ready:
                chunk = conn.recv(1024 * 1024)
                if not chunk:
                    break
                buffer += chunk
            while buffer:
                parsed = parse_resp(buffer)
                if parsed is None:
                    break
                value, used = parsed
                buffer = buffer[used:]
                if (
                    isinstance(value, list)
                    and len(value) == 3
                    and value[0] == "message"
                ):
                    yield str(value[1]), str(value[2])


def observe_investor(args: argparse.Namespace) -> int:
    output = DIAGNOSTICS / "ls-investor-u3-observation.json"
    now = datetime.now(KST)
    if not args.force and (now.weekday() >= 5 or not 8 <= now.hour < 20):
        print("investor observer skipped outside a normal KST market window")
        return 75
    started = datetime.now(UTC)
    rows: list[dict[str, Any]] = []
    for _, payload in subscribe(["md:investor:raw-stream"], args.duration):
        try:
            event = json.loads(payload)
            body = event.get("raw") or {}
            raw_time = str(body.get("tjjtime", "")).strip()
            if len(raw_time) < 8 or not raw_time[:8].isdigit():
                continue
            rows.append(
                {
                    "target": str(event.get("target", "")),
                    "tr_cd": str(event.get("tr_cd", "")),
                    "tjjtime": raw_time,
                    "received_at": str(event.get("received_at", "")),
                }
            )
        except (TypeError, ValueError, json.JSONDecodeError):
            continue
    suffixes: Counter[str] = Counter()
    second_groups: dict[str, list[str]] = defaultdict(list)
    target_counts: Counter[str] = Counter()
    for row in rows:
        raw_time = row["tjjtime"]
        suffixes[raw_time[6:8]] += 1
        second_groups[f"{row['target']}:{raw_time[:6]}"].append(raw_time[6:8])
        target_counts[row["target"]] += 1
    repeated = {key: values for key, values in second_groups.items() if len(values) > 1}
    conclusion = "undetermined_use_first_six_digits"
    if repeated and any(len(set(values)) > 1 for values in repeated.values()):
        conclusion = "varying_suffix_observed_but_unit_still_unproven"
    result = {
        "schema_version": 1,
        "gate": "OPS-LSINV-1/U3",
        "started_at": started.isoformat(),
        "finished_at": datetime.now(UTC).isoformat(),
        "external_requests": 0,
        "extra_ls_subscriptions": 0,
        "frame_count": len(rows),
        "target_counts": dict(sorted(target_counts.items())),
        "suffix_counts": dict(sorted(suffixes.items())),
        "same_target_second_groups": repeated,
        "conclusion": conclusion,
        "contract": "Only HHMMSS is semantically consumed unless an independent LS specification proves the final two digits.",
        "samples": rows[:200],
        "status": "observed" if rows else "no_frames_retry_next_session",
    }
    atomic_json(output, result)
    print(
        json.dumps(
            {key: result[key] for key in ("status", "frame_count", "conclusion")},
            ensure_ascii=False,
        )
    )
    return 0 if rows else 75


def fetch_json(url: str, timeout: int = 90) -> tuple[int, Any]:
    request = urllib.request.Request(url, headers={"Accept": "application/json"})
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            raw = response.read()
            return response.status, json.loads(raw)
    except urllib.error.HTTPError as error:
        raw = error.read()
        try:
            payload = json.loads(raw)
        except json.JSONDecodeError:
            payload = {"error": raw.decode(errors="replace")[:1000]}
        return error.code, payload


def response_error(payload: Any) -> str | None:
    """Preserve the bounded error text used by both direct and Gateway routes."""
    if not isinstance(payload, dict):
        return "non_object_response"
    for key in ("error", "message"):
        value = payload.get(key)
        if value is None:
            continue
        if isinstance(value, str):
            rendered = value.strip()
        else:
            rendered = json.dumps(
                value, ensure_ascii=False, sort_keys=True, default=str
            )
        if rendered:
            return rendered[:1000]
    return None


def account_identity_from_response(payload: Any) -> dict[str, Any] | None:
    if not isinstance(payload, dict):
        return None
    identity = payload.get("credential_identity")
    if not isinstance(identity, dict):
        details = payload.get("details")
        identity = (
            details.get("credential_identity") if isinstance(details, dict) else None
        )
    account = identity.get("account_identifier") if isinstance(identity, dict) else None
    return account if isinstance(account, dict) else None


def coordinator_credential_identity() -> tuple[dict[str, Any], str | None]:
    url = f"http://127.0.0.1:{LS_COORDINATOR_PORT}/diagnostics/credential-identity"
    try:
        status, payload = fetch_json(url, timeout=5)
    except (OSError, TimeoutError, json.JSONDecodeError) as error:
        return {}, type(error).__name__
    if status != 200 or not isinstance(payload, dict):
        return {}, f"coordinator_identity_http_{status}"
    app_key = payload.get("app_key")
    if not isinstance(app_key, dict):
        return {}, "coordinator_identity_missing_app_key"
    return {"app_key": app_key}, None


def observe_nqes(args: argparse.Namespace) -> int:
    output = DIAGNOSTICS / "ls-nqes-live-verification.json"
    previous = read_json(output, {})
    if (
        previous.get("schema_version") == 2
        and previous.get("status") == "complete"
        and not args.force
    ):
        print("NQ/ES live verification already complete")
        return 0
    attempts = int(previous.get("attempts", 0))
    if attempts >= 5 and not args.force:
        print("NQ/ES live verification reached the bounded five-session attempt cap")
        return 75
    credential_identity, credential_identity_error = coordinator_credential_identity()
    account_identity: dict[str, Any] | None = None
    products: dict[str, Any] = {}
    for product in ("NQ", "ES"):
        url = f"http://127.0.0.1:{API_GATEWAY_PORT}/api/overseas-fo/quote/ls-proxy/{product}"
        try:
            status, payload = fetch_json(url)
        except (OSError, TimeoutError, json.JSONDecodeError) as error:
            status, payload = 0, {"error": type(error).__name__}
        account_identity = account_identity or account_identity_from_response(payload)
        products[product] = {
            "http_status": status,
            "product": payload.get("product") if isinstance(payload, dict) else None,
            "contract": payload.get("contract") if isinstance(payload, dict) else None,
            "master_tr": payload.get("master_tr")
            if isinstance(payload, dict)
            else None,
            "quote_tr": payload.get("quote_tr") if isinstance(payload, dict) else None,
            "orderbook_tr": payload.get("orderbook_tr")
            if isinstance(payload, dict)
            else None,
            "has_quote": bool(isinstance(payload, dict) and payload.get("quote")),
            "has_orderbook": bool(
                isinstance(payload, dict) and payload.get("orderbook")
            ),
            "o3101_diagnostic": payload.get("o3101_diagnostic")
            if isinstance(payload, dict)
            else None,
            "error": response_error(payload),
        }
    complete = all(
        item["http_status"] == 200
        and item["product"] == product
        and item["master_tr"] == "o3101"
        and item["quote_tr"] == "o3105"
        and item["orderbook_tr"] == "o3106"
        and item["has_quote"]
        and item["has_orderbook"]
        for product, item in products.items()
    )
    result = {
        "schema_version": 2,
        "gate": "EXT-LSNQES-1",
        "observed_at": datetime.now(UTC).isoformat(),
        "attempts": attempts + 1,
        "bounded_attempt_cap": 5,
        "internal_diagnostic_requests": 1,
        "broker_proxy_requests": 2,
        "credential_identity": {
            **credential_identity,
            "account_identifier": account_identity,
            "diagnostic_error": credential_identity_error,
        },
        "gubun_validation": {
            "sent_value": "",
            "spec_meaning": "입력구분(예비)",
            "spec_enumerated_values": [],
            "decision": "preserve_reserved_empty_value_and_validate_scheduled_response_summary",
        },
        "products": products,
        "status": "complete" if complete else "retry_next_valid_session",
    }
    atomic_json(output, result)
    print(json.dumps(result, ensure_ascii=False))
    return 0 if complete else 75


def retired_nqes_timer(_args: argparse.Namespace) -> int:
    """Fail closed for stale host timer units that still invoke ``nqes``."""

    print("NQ/ES scheduled live gate retired; no broker or diagnostic request sent")
    return 75


def manifest_symbols(payload: Any) -> set[str]:
    rows = payload.get("symbols", []) if isinstance(payload, dict) else payload
    if not isinstance(rows, list):
        return set()
    return {
        str(row.get("symbol") or row.get("shcode") or "").strip().upper()
        for row in rows
        if isinstance(row, dict)
        and str(row.get("symbol") or row.get("shcode") or "").strip()
    }


def nasdaq_targets(
    contract: dict[str, Any], main_manifest: Any, shadow_manifest: Any
) -> tuple[list[str], list[str]]:
    configured = [
        str(symbol).strip().upper()
        for symbol in contract["nasdaq_observer"]["expected_symbols"]
    ]
    intersection = manifest_symbols(main_manifest) & manifest_symbols(shadow_manifest)
    targets = [symbol for symbol in configured if symbol in intersection]
    missing = [symbol for symbol in configured if symbol not in intersection]
    return targets, missing


def subscription_event_for_symbol(
    event: Any, expected: set[str], trade_tr: str, kinds: set[str]
) -> tuple[str, dict[str, Any]] | None:
    if not isinstance(event, dict):
        return None
    symbol = str(event.get("symbol", "")).strip().upper()
    if (
        symbol not in expected
        or event.get("tr_cd") != trade_tr
        or event.get("kind") not in kinds
    ):
        return None
    if not str(event.get("response_code", "")).strip():
        return None
    return symbol, event


def explicit_reject(event: Any, reject_kind: str) -> bool:
    response_code = (
        str(event.get("response_code", "")).strip() if isinstance(event, dict) else ""
    )
    return bool(
        isinstance(event, dict)
        and event.get("kind") == reject_kind
        and response_code
        and response_code != "00000"
    )


def observe_nasdaq(args: argparse.Namespace) -> int:
    output = DIAGNOSTICS / "nasdaq-ls-live-tick-verification.json"
    previous = read_json(output, {})
    contract = read_json(MARKET_EVENT_CONTRACT, {})
    observer_contract = (
        contract.get("nasdaq_observer") if isinstance(contract, dict) else None
    )
    events = contract.get("events") if isinstance(contract, dict) else None
    if not isinstance(observer_contract, dict) or not isinstance(events, dict):
        print("checked-in LS market event contract is unavailable")
        return 75
    configured = [
        str(symbol).strip().upper() for symbol in observer_contract["expected_symbols"]
    ]
    if (
        previous.get("schema_version") == 2
        and previous.get("contract_version") == contract.get("version")
        and previous.get("expected_symbols") == configured
        and previous.get("status") == "complete"
        and not args.force
    ):
        print("Nasdaq shadow live-tick verification already complete")
        return 0
    main_path = ROOT / observer_contract["main_manifest"]
    shadow_path = ROOT / observer_contract["shadow_manifest"]
    main_manifest = read_json(main_path, [])
    shadow_manifest = read_json(shadow_path, {})
    targets, manifest_missing = nasdaq_targets(contract, main_manifest, shadow_manifest)
    target_set = set(targets)
    trade_tr = str(observer_contract["trade_tr"])
    trade_kind = str(events["trade"]["kind"])
    symbol_field = str(events["trade"]["symbol_field"])
    ack_kind = str(events["subscription_ack"]["kind"])
    reject_kind = str(events["subscription_reject"]["kind"])
    status_kinds = {ack_kind, reject_kind}

    reusable_previous = (
        previous.get("schema_version") == 2
        and previous.get("contract_version") == contract.get("version")
        and previous.get("expected_symbols") == configured
    )
    previous_captured = previous.get("captured") if reusable_previous else {}
    captured: dict[str, Any] = {
        symbol: value
        for symbol, value in dict(previous_captured or {}).items()
        if symbol in target_set and isinstance(value, dict)
    }
    status_key_pattern = str(contract["redis"]["subscription_status_key_pattern"])
    status_keys = {
        symbol: status_key_pattern.format(tr_cd=trade_tr, symbol=symbol)
        for symbol in targets
    }
    persisted, redis_status_error = redis_mget_json(list(status_keys.values()))
    subscriptions: dict[str, dict[str, Any]] = {}
    for symbol, key in status_keys.items():
        parsed = subscription_event_for_symbol(
            persisted.get(key), target_set, trade_tr, status_kinds
        )
        if parsed is not None:
            subscriptions[parsed[0]] = parsed[1]

    def terminal(symbol: str) -> bool:
        return symbol in captured or explicit_reject(
            subscriptions.get(symbol), reject_kind
        )

    channels = [
        str(contract["redis"]["trade_channel_pattern"]).format(symbol=symbol)
        for symbol in targets
        if symbol not in captured
    ]
    channels.append(str(contract["redis"]["subscription_status_channel"]))
    if target_set and not all(terminal(symbol) for symbol in targets):
        for channel, payload in subscribe(channels, args.duration):
            try:
                event = json.loads(payload)
            except json.JSONDecodeError:
                continue
            if channel == contract["redis"]["subscription_status_channel"]:
                parsed = subscription_event_for_symbol(
                    event, target_set, trade_tr, status_kinds
                )
                if parsed is not None:
                    subscriptions[parsed[0]] = parsed[1]
            else:
                symbol = channel.rsplit(":", 1)[-1]
                if (
                    event.get("kind") != trade_kind
                    or str(event.get(symbol_field, "")).upper() != symbol
                ):
                    continue
                captured[symbol] = {
                    "observed_at": datetime.now(UTC).isoformat(),
                    "market": event.get("market"),
                    "exchange": event.get("exchange"),
                    "price": event.get("price"),
                    "session_code": event.get("session_code"),
                }
            if all(terminal(symbol) for symbol in targets):
                break

    main_symbols = manifest_symbols(main_manifest)
    shadow_symbols = manifest_symbols(shadow_manifest)
    symbol_diagnostics: dict[str, Any] = {}
    for symbol in configured:
        subscription = subscriptions.get(symbol)
        capture = captured.get(symbol)
        disposition = "pending"
        if capture is not None:
            disposition = "captured"
        elif explicit_reject(subscription, reject_kind):
            disposition = "explicit_reject"
        symbol_diagnostics[symbol] = {
            "in_main_manifest": symbol in main_symbols,
            "in_shadow_manifest": symbol in shadow_symbols,
            "subscription": subscription,
            "capture": capture,
            "disposition": disposition,
        }
    acknowledged = sorted(
        symbol
        for symbol, event in subscriptions.items()
        if event.get("kind") == ack_kind
    )
    rejected = sorted(
        symbol
        for symbol, event in subscriptions.items()
        if explicit_reject(event, reject_kind)
    )
    captured_symbols = sorted(captured)
    pending = sorted(
        symbol
        for symbol in configured
        if symbol in manifest_missing
        or symbol_diagnostics[symbol]["disposition"] == "pending"
    )
    complete = not manifest_missing and bool(targets) and not pending
    result = {
        "schema_version": 2,
        "gate": "EXT-NASDAQ-1/live_tick_shadow",
        "contract_version": contract.get("version"),
        "observed_at": datetime.now(UTC).isoformat(),
        "extra_ls_subscriptions": 0,
        "external_requests": 0,
        "expected_symbols": configured,
        "manifest_intersection": targets,
        "manifest_missing_symbols": manifest_missing,
        "acknowledged_symbols": acknowledged,
        "rejected_symbols": rejected,
        "captured_symbols": captured_symbols,
        "pending_symbols": pending,
        "subscription_status_read_error": redis_status_error,
        "symbols": symbol_diagnostics,
        "captured": captured,
        "status": "complete" if complete else "retry_next_us_session",
    }
    atomic_json(output, result)
    print(
        json.dumps(
            {
                "status": result["status"],
                "expected_symbols": configured,
                "acknowledged_symbols": acknowledged,
                "rejected_symbols": rejected,
                "captured_symbols": captured_symbols,
                "pending_symbols": pending,
            },
            ensure_ascii=False,
        )
    )
    return 0 if complete else 75


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "mode", choices=("investor", "nqes", "nqes-diagnostic", "nasdaq")
    )
    parser.add_argument("--duration", type=int, default=900)
    parser.add_argument("--force", action="store_true")
    args = parser.parse_args()
    if not 1 <= args.duration <= 1800:
        parser.error("--duration must be between 1 and 1800 seconds")
    return {
        "investor": observe_investor,
        "nqes": retired_nqes_timer,
        "nqes-diagnostic": observe_nqes,
        "nasdaq": observe_nasdaq,
    }[args.mode](args)


if __name__ == "__main__":
    raise SystemExit(main())
