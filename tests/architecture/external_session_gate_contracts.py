from __future__ import annotations

import importlib.util
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def _observer_module():
    path = ROOT / "scripts/observe-ls-live-gates.py"
    spec = importlib.util.spec_from_file_location("observe_ls_live_gates", path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_nqes_observer_preserves_direct_and_gateway_error_shapes():
    observer = _observer_module()

    assert observer.response_error({"error": "direct failure"}) == "direct failure"
    assert (
        observer.response_error({"status": "error", "message": "gateway failure"})
        == "gateway failure"
    )
    assert observer.response_error(["unexpected"]) == "non_object_response"


def test_nqes_observer_bounds_diagnostic_error_text():
    observer = _observer_module()

    assert observer.response_error({"message": "x" * 1001}) == "x" * 1000


def test_retired_nqes_timer_is_network_free_but_manual_diagnostic_is_preserved():
    observer = _observer_module()

    assert observer.retired_nqes_timer(object()) == 75
    source = (ROOT / "scripts/observe-ls-live-gates.py").read_text(encoding="utf-8")
    main = source.split("def main()", 1)[1]
    assert '"nqes": retired_nqes_timer' in main
    assert '"nqes-diagnostic": observe_nqes' in main


def test_nasdaq_observer_uses_checked_in_trade_event_and_manifest_intersection():
    observer = _observer_module()
    contract = json.loads(observer.MARKET_EVENT_CONTRACT.read_text(encoding="utf-8"))
    main = [
        {"symbol": symbol} for symbol in ["AAPL", "IBM", "NVDA", "SPY", "VOO", "BRK.B"]
    ]
    shadow = {
        "symbols": [
            {"symbol": symbol}
            for symbol in ["AAPL", "IBM", "NVDA", "SPY", "VOO", "IEXG"]
        ]
    }

    targets, missing = observer.nasdaq_targets(contract, main, shadow)

    assert contract["events"]["trade"]["kind"] == "trade"
    assert targets == ["AAPL", "IBM", "NVDA", "SPY", "VOO"]
    assert missing == []
    assert "BRK.B" not in targets
    assert "IEXG" not in targets


def test_nasdaq_terminal_evidence_requires_capture_or_explicit_reject():
    observer = _observer_module()

    ack = {"kind": "subscription_ack", "response_code": "00000"}
    reject = {"kind": "subscription_reject", "response_code": "99999"}

    assert not observer.explicit_reject(ack, "subscription_reject")
    assert observer.explicit_reject(reject, "subscription_reject")
    assert not observer.explicit_reject(
        {"kind": "subscription_reject", "response_code": ""}, "subscription_reject"
    )
    assert not observer.explicit_reject(
        {"kind": "subscription_reject", "response_code": "00000"},
        "subscription_reject",
    )


def test_nqes_account_identity_accepts_success_and_standard_error_envelopes():
    observer = _observer_module()
    account = {
        "present": True,
        "length": 11,
        "suffix4": "8901",
        "redacted_characters": 7,
    }

    assert (
        observer.account_identity_from_response(
            {"credential_identity": {"account_identifier": account}}
        )
        == account
    )
    assert (
        observer.account_identity_from_response(
            {"details": {"credential_identity": {"account_identifier": account}}}
        )
        == account
    )
    assert observer.account_identity_from_response({"error": "unavailable"}) is None
