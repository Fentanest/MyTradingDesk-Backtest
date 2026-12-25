"""Focused tests for WTS-aligned internal LEAN shared helpers."""

from __future__ import annotations

import importlib
import json
import stat
import sys
from datetime import UTC, date, datetime
from pathlib import Path

import pytest
from lean_backend import atomic_io, candle_store_common, market_clock
from validation import _common, run_intraday_smoke_manifest


def test_candle_store_common_normalizes_timeframes_and_components() -> None:
    assert candle_store_common.normalize_timeframe("1d") == "D"
    assert candle_store_common.normalize_timeframe(" 1mo ") == "M"
    assert candle_store_common.normalize_timeframe("60m") == "60m"
    assert candle_store_common.safe_component("SPI@SPX") == "SPI@SPX"
    with pytest.raises(candle_store_common.CandleStoreDataError):
        candle_store_common.safe_component("../bad")
    assert issubclass(
        candle_store_common.CandleStoreDataError,
        candle_store_common.CandleStoreError,
    )
    assert "D" in candle_store_common.DAILY_TIMEFRAMES


def test_candle_store_common_coerces_dates() -> None:
    expected = date(2026, 8, 28)
    assert candle_store_common.coerce_date("2026-08-28") == expected
    assert candle_store_common.coerce_date(expected) == expected
    assert (
        candle_store_common.coerce_date(datetime(2026, 8, 28, 9, 30))
        == expected
    )
    with pytest.raises(ValueError):
        candle_store_common.coerce_date("not-a-date")


def test_market_clock_zones_and_iso() -> None:
    assert market_clock.market_zone("us") is market_clock.ET
    assert market_clock.market_zone("kr") is market_clock.KST
    assert market_clock.market_zone("unknown") is market_clock.KST
    assert market_clock.utc_now().tzinfo is UTC
    aware = datetime(2026, 8, 28, 9, 30, 15, 123456, tzinfo=UTC)
    assert market_clock.iso_utc(aware) == "2026-08-28T09:30:15Z"
    assert (
        market_clock.iso_utc(aware, drop_microseconds=False)
        == "2026-08-28T09:30:15.123456Z"
    )
    assert market_clock.iso_utc(datetime(2026, 8, 28, 9, 30)) == (
        "2026-08-28T09:30:00Z"
    )
    with pytest.raises(ValueError):
        market_clock.iso_utc(datetime(2026, 8, 28, 9, 30), require_aware=True)


def test_atomic_io_writes_json_without_leaving_temp_files(tmp_path: Path) -> None:
    target = tmp_path / "nested" / "payload.json"
    atomic_io.write_json_atomic(target, {"k": "값"}, ensure_ascii=False, indent=2)
    assert json.loads(target.read_text(encoding="utf-8")) == {"k": "값"}
    assert list(target.parent.glob("*.tmp")) == []
    assert list(target.parent.glob(".*.tmp")) == []


def test_validation_common_exports_shared_smoke_helpers(tmp_path: Path) -> None:
    manifest = tmp_path / "manifest.json"
    manifest.write_text(json.dumps({"version": "v1"}), encoding="utf-8")
    assert _common.load_manifest(manifest) == {"version": "v1"}
    assert _common.normalize_base_url("http://host/") == "http://host"
    assert _common.build_curl_command(
        "http://host/api", {"a": 1}
    ) == "curl -sS -X POST 'http://host/api' -H 'Content-Type: application/json' --data '{\"a\": 1}'"
    assert run_intraday_smoke_manifest.load_manifest is _common.load_manifest
    assert (
        run_intraday_smoke_manifest.normalize_base_url
        is _common.normalize_base_url
    )
    assert (
        run_intraday_smoke_manifest.build_curl_command
        is _common.build_curl_command
    )


def test_kis_auth_writes_token_atomically_with_owner_only_modes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    token_dir = tmp_path / "tokens"
    monkeypatch.setenv("KIS_TOKEN_DIR", str(token_dir))
    sys.modules.pop("kis_auth", None)
    module = importlib.import_module("kis_auth")
    assert not token_dir.exists()
    module.save_token("tok", "2099-01-01 00:00:00")
    assert stat.S_IMODE(token_dir.stat().st_mode) == 0o700
    token_path = Path(module.token_tmp)
    assert token_path.is_file()
    assert stat.S_IMODE(token_path.stat().st_mode) == 0o600
    assert list(token_dir.glob("*.tmp")) == []
    assert module.read_token() == "tok"
