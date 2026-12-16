from __future__ import annotations

import json
from pathlib import Path

import pytest

from lean_backend.basis_changes import BasisChangeInput, warning_text
from lean_service_backtest_completion_support import patch_successful_backtest
from lean_service_backtest_harness_support import build_backtest_service
from lean_service_domestic_request_support import build_domestic_daily_request


def _write_basis_checkpoint(root: Path, *, resolved: bool = False) -> str:
    detected_at = "2024-05-03T01:00:00Z"
    state = {
        "campaign_id": "c1",
        "asset": "equity",
        "market": "kr",
        "venue": "krx",
        "symbol": "005930",
        "timeframe": "D",
        "bucket_id": "D:2024-05-03",
        "execution_state": "settled",
        "coverage_state": "complete_kis" if resolved else "missing_retryable",
        "ls_attempts": 0,
        "kis_attempts": 1,
        "source": "kis",
        "first_seen_at": "2024-05-03T01:00:00Z",
        "last_seen_at": detected_at,
        "next_retry_at": None,
        "last_error_class": "" if resolved else "basis_mismatch",
        "last_error": "" if resolved else "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요",
        "proof_ids": [],
        "resolved_at": "2024-05-04T01:00:00Z" if resolved else None,
        "was_isolated": True,
        "basis_change": {
            "detected_at": detected_at,
            "reference_bucket": "2024-05-02",
            "ratio": 0.5,
            "issue_kind": "kis_scale_mismatch",
        } if not resolved else None,
    }
    path = root / "data" / "candle-store" / "_update.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    key = "c1:equity:kr:krx:005930:D:D:2024-05-03"
    path.write_text(json.dumps({"campaign_id": "c1", "coordinates": {key: state}}))
    return warning_text({
        "symbol": "005930", "period": "D", "detected_at": detected_at,
    })


@pytest.mark.asyncio
async def test_lean_daily_result_carries_canonical_basis_warning(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    service = build_backtest_service(tmp_path)
    request = build_domestic_daily_request()
    patch_successful_backtest(service, monkeypatch)
    expected = _write_basis_checkpoint(tmp_path)

    result = await service._perform_backtest("job-basis-warning", request)

    assert result["data_warnings"].count(expected) == 1
    assert expected == (
        "005930 D: 소급 변경 감지 — 옛 배율 이력 포함 가능 (감지 2024-05-03T01:00:00Z). "
        "다시 받기 전까지 옛 배율 이력이 포함될 수 있습니다."
    )


@pytest.mark.asyncio
async def test_lean_daily_result_omits_warning_after_resolution(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    service = build_backtest_service(tmp_path)
    request = build_domestic_daily_request()
    patch_successful_backtest(service, monkeypatch)
    _write_basis_checkpoint(tmp_path, resolved=True)

    result = await service._perform_backtest("job-basis-resolved", request)

    expected = "005930 D: 소급 변경 감지 — 옛 배율 이력 포함 가능"
    assert expected not in " ".join(result.get("data_warnings", []))


def test_warning_text_matches_cross_engine_fixture() -> None:
    fixture_path = Path(__file__).resolve().parents[1].parent / "contracts" / "backtest-basis-change-warning-v1.fixture.json"
    fixture = json.loads(fixture_path.read_text())
    assert warning_text(fixture["item"]) == fixture["warning"]


def test_basis_input_matches_us_venue_and_period_normalization(tmp_path: Path) -> None:
    state = {
        "market": "us",
        "venue": "regular",
        "symbol": "aapl",
        "timeframe": "W",
        "coverage_state": "missing_retryable",
        "resolved_at": None,
        "was_isolated": True,
        "last_error_class": "period_reset_receiving",
        "last_error": "period_reset_receiving",
        "last_seen_at": "2026-12-15T01:00:00Z",
        "basis_change": {
            "detected_at": "2026-12-15T01:00:00Z",
            "reference_bucket": "2026-12-12",
            "ratio": 0.5,
            "issue_kind": "kis_scale_mismatch",
        },
    }
    path = tmp_path / "candle-store" / "_us_period_update.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"isolated": {"us:regular:AAPL:W:2026-12-15": {"state": state}}}))
    ctx = BasisChangeInput(tmp_path)
    assert ctx.changes[("us", "us", "AAPL", "W")]["detected_at"] == "2026-12-15T01:00:00Z"
    ctx.observe("us", "aapl", "1w")
    assert ctx.warnings() == [
        "AAPL W: 소급 변경 감지 — 옛 배율 이력 포함 가능 (감지 2026-12-15T01:00:00Z). "
        "다시 받기 전까지 옛 배율 이력이 포함될 수 있습니다."
    ]


def _write_backfill_progress_marker(root: Path, state: dict) -> None:
    path = root / "candle-store" / "_progress.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"basis_markers": {"krx:005930:D": state}}))


def test_basis_input_reads_backfill_progress_marker_like_rust(tmp_path: Path) -> None:
    fixture_path = Path(__file__).resolve().parents[1].parent / "contracts" / "backtest-basis-change-warning-v1.fixture.json"
    fixture = json.loads(fixture_path.read_text())
    detected_at = fixture["item"]["detected_at"]
    state = {
        "market": "kr",
        "venue": "krx",
        "symbol": fixture["item"]["symbol"],
        "timeframe": fixture["item"]["period"],
        "bucket_id": "D:2025-01-02",
        "coverage_state": "missing_retryable",
        "resolved_at": None,
        "was_isolated": True,
        "last_error_class": "basis_mismatch",
        "last_error": "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요",
        "last_seen_at": detected_at,
        "basis_change": {
            "detected_at": detected_at,
            "reference_bucket": "2025-01-02",
            "ratio": 0.5,
            "issue_kind": "kis_scale_mismatch",
        },
    }
    _write_backfill_progress_marker(tmp_path, state)
    ctx = BasisChangeInput(tmp_path)
    ctx.observe("kr", str(fixture["item"]["symbol"]), "1d")
    assert ctx.warnings() == [fixture["warning"]]


@pytest.mark.asyncio
async def test_lean_daily_result_carries_warning_from_backfill_progress_only(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    service = build_backtest_service(tmp_path)
    request = build_domestic_daily_request()
    patch_successful_backtest(service, monkeypatch)
    data_root = tmp_path / "data"
    state = {
        "market": "kr",
        "venue": "krx",
        "symbol": "005930",
        "timeframe": "D",
        "bucket_id": "D:2024-05-03",
        "coverage_state": "missing_retryable",
        "resolved_at": None,
        "was_isolated": True,
        "last_error_class": "basis_mismatch",
        "last_error": "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요",
        "last_seen_at": "2024-05-03T01:00:00Z",
        "basis_change": {
            "detected_at": "2024-05-03T01:00:00Z",
            "reference_bucket": "2024-05-02",
            "ratio": 0.5,
            "issue_kind": "kis_scale_mismatch",
        },
    }
    _write_backfill_progress_marker(data_root, state)
    result = await service._perform_backtest("job-bt160-backfill-warning", request)
    expected = warning_text(
        {"symbol": "005930", "period": "D", "detected_at": "2024-05-03T01:00:00Z"}
    )
    assert result["data_warnings"].count(expected) == 1


def test_basis_input_normalizes_empty_market_and_excludes_minute_like_rust(tmp_path: Path) -> None:
    (tmp_path / "candle-store").mkdir(parents=True)
    us_state = {
        "venue": "regular",
        "symbol": "aapl",
        "timeframe": "D",
        "coverage_state": "missing_retryable",
        "resolved_at": None,
        "was_isolated": True,
        "last_error_class": "basis_mismatch",
        "last_error": "basis_mismatch: LS",
        "last_seen_at": "2026-12-15T01:00:00Z",
        "basis_change": {"detected_at": "2026-12-15T01:00:00Z"},
    }
    minute_state = {
        "market": "kr",
        "venue": "krx",
        "symbol": "005930",
        "timeframe": "1m",
        "coverage_state": "missing_retryable",
        "resolved_at": None,
        "was_isolated": True,
        "last_error_class": "basis_mismatch",
        "last_error": "basis_mismatch",
        "basis_change": {"detected_at": "2026-12-15T01:00:00Z"},
    }
    marker_state = {
        "market": "",
        "venue": "krx",
        "symbol": "000001",
        "timeframe": "D",
        "coverage_state": "missing_retryable",
        "resolved_at": None,
        "was_isolated": True,
        "last_error_class": "period_reset_receiving",
        "last_error": "",
        "basis_change": {"detected_at": "2026-12-15T01:00:00Z"},
    }
    (tmp_path / "candle-store" / "_us_update.json").write_text(
        json.dumps({"isolated": {"u": {"state": us_state}}})
    )
    (tmp_path / "candle-store" / "_update.json").write_text(
        json.dumps({
            "coordinates": {"minute": minute_state},
            "basis_markers": {"krx:000001:D": marker_state},
        })
    )
    ctx = BasisChangeInput(tmp_path)
    assert set(ctx.changes) == {("us", "us", "AAPL", "D"), ("kr", "krx", "000001", "D")}
    ctx.observe("us", "AAPL", "1d")
    assert ctx.warnings() == [
        "AAPL D: 소급 변경 감지 — 옛 배율 이력 포함 가능 (감지 2026-12-15T01:00:00Z). "
        "다시 받기 전까지 옛 배율 이력이 포함될 수 있습니다."
    ]
