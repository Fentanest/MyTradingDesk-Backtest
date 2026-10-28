"""P4b contract tests for the LEAN candle-store provider."""

from __future__ import annotations

import json
from datetime import UTC, date, datetime
from pathlib import Path

import httpx
import pytest

from lean_backend.historical_store import (
    CandleStoreRangeError,
    HistoricalCandleStore,
    map_index_symbol,
)


def _write(root: Path, relative: str, rows: list[str]) -> None:
    path = root / "candle-store" / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(rows) + "\n", encoding="utf-8")


@pytest.mark.asyncio
async def test_headerless_ohlcv_maps_epoch_to_daily_and_kst_wall_clock(tmp_path: Path) -> None:
    daily_ts = int(datetime(2024, 5, 2, tzinfo=UTC).timestamp())
    minute_ts = int(datetime(2024, 5, 2, 0, 0, tzinfo=UTC).timestamp())
    _write(tmp_path, "krx/D/005930.csv", [f"{daily_ts},1,3,0.5,2,9"])
    _write(tmp_path, "krx/1m/005930.csv", [f"{minute_ts},10,13,9,12,99"])
    store = HistoricalCandleStore(tmp_path, "http://core.test")

    daily = await store.fetch_equity(
        market="krx",
        symbol="A005930",
        timeframe="1d",
        start_date=date(2024, 5, 2),
        end_date=date(2024, 5, 2),
    )
    minute = await store.fetch_equity(
        market="krx",
        symbol="005930",
        timeframe="1m",
        start_date=date(2024, 5, 2),
        end_date=date(2024, 5, 2),
    )

    assert daily[0].time.tzinfo is None
    assert daily[0].time.timetuple()[:6] == (2024, 5, 2, 0, 0, 0)
    assert (daily[0].open, daily[0].high, daily[0].low, daily[0].close, daily[0].volume) == (
        1.0,
        3.0,
        0.5,
        2.0,
        9.0,
    )
    assert minute[0].time.tzinfo is None
    assert minute[0].time.timetuple()[:6] == (2024, 5, 2, 9, 0, 0)


@pytest.mark.asyncio
async def test_us_intraday_uses_eastern_wall_clock_and_index_symbols_map(tmp_path: Path) -> None:
    ts = int(datetime(2024, 7, 1, 13, 30, tzinfo=UTC).timestamp())
    _write(tmp_path, "us/1m/BRK.B.csv", [f"{ts},1,1,1,1,1"])
    store = HistoricalCandleStore(tmp_path, "http://core.test")

    bars = await store.fetch_equity(
        market="us",
        symbol="brk.b",
        timeframe="1m",
        start_date=date(2024, 7, 1),
        end_date=date(2024, 7, 1),
    )

    assert bars[0].time.tzinfo is None
    assert bars[0].time.timetuple()[:6] == (2024, 7, 1, 9, 30, 0)
    assert map_index_symbol("krx", "0001") == "001"
    assert map_index_symbol("us", "spx") == "SPI@SPX"


@pytest.mark.asyncio
async def test_range_miss_posts_typed_request_and_raises_with_idempotency(tmp_path: Path) -> None:
    captured: dict[str, object] = {}

    def handler(request: httpx.Request) -> httpx.Response:
        captured.update(json.loads(request.content))
        return httpx.Response(
            202,
            json={
                "status": "requested",
                "request": {"idempotency_key": "equity_us:us:MISSING:D"},
            },
        )

    store = HistoricalCandleStore(
        tmp_path,
        "http://core.test",
        transport=httpx.MockTransport(handler),
    )
    with pytest.raises(CandleStoreRangeError) as raised:
        await store.fetch_equity(
            market="us",
            symbol="MISSING",
            timeframe="D",
            start_date=date(2020, 1, 1),
            end_date=date(2024, 1, 1),
        )

    assert raised.value.request_id == "equity_us:us:MISSING:D"
    assert captured["key"] == {
        "asset": "equity_us",
        "market": "us",
        "symbol": "MISSING",
        "timeframe": "D",
    }
    assert captured["required_start_ts"] == 1577836800
    assert captured["required_end_ts"] == 1704067200


@pytest.mark.asyncio
async def test_range_miss_outside_collection_targets_carries_the_refusal(tmp_path: Path) -> None:
    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(409, json={"status": "not_collected", "reason": "수집 대상 아님"})

    store = HistoricalCandleStore(tmp_path, "http://core.test", transport=httpx.MockTransport(handler))
    with pytest.raises(CandleStoreRangeError) as raised:
        await store.fetch_equity(
            market="us",
            symbol="TSLA",
            timeframe="D",
            start_date=date(2020, 1, 1),
            end_date=date(2024, 1, 1),
        )

    assert raised.value.request_id is None
    assert raised.value.not_collected == "수집 대상 아님"
    assert "not_collected=수집 대상 아님" in str(raised.value)


def _v2(line: str) -> str:
    import hashlib
    content = line + ",ls,adjusted"
    proof_id = "1" * 64
    content_hash = hashlib.sha256(content.encode()).hexdigest()
    row_hash = hashlib.sha256((content_hash + proof_id).encode()).hexdigest()
    return f"{content},{proof_id},{row_hash}"


@pytest.mark.asyncio
@pytest.mark.parametrize(("state", "error_class", "expected"), [
    ("failed", "basis_mismatch", "가격 기준 차이로 중단"),
    ("failed", "ingestion_failed", "기존 보충 수집이 실패"),
    ("new", None, "요청이 대기 중"),
    ("running", None, "수집이 진행 중"),
    ("paused", None, "일시정지 상태"),
    ("completed", None, "요청 기간의 저장 데이터가 부족"),
])
async def test_store_miss_guidance_uses_persisted_request_state(tmp_path, state, error_class, expected):
    from lean_backend.service import candle_store_guidance

    calls = []

    def handler(request):
        calls.append(request)
        return httpx.Response(202, json={
            "status": "requested",
            "request": {"idempotency_key": "equity_kr:krx:005930:D"},
            "ingestion": {"request_id": "ing-existing", "state": state,
                          "error_class": error_class, "resumable": False},
        })

    store = HistoricalCandleStore(tmp_path, "http://core.test", transport=httpx.MockTransport(handler))
    with pytest.raises(CandleStoreRangeError) as raised:
        await store.fetch_equity(market="krx", symbol="005930", timeframe="D",
                                 start_date=date(2026, 9, 1), end_date=date(2026, 10, 23))
    message = candle_store_guidance(raised.value, "005930", "국내 주식 일봉")
    assert expected in message
    assert "보충 수집을 요청했습니다" not in message
    assert len(calls) == 1
    assert calls[0].url.path == "/internal/candles/ingestion/store-misses"
    if state == "failed":
        assert "자동으로 재수집되지 않습니다" in message


@pytest.mark.asyncio
async def test_v2_us_minute_keeps_the_true_epoch_and_et_label(tmp_path):
    ts = int(datetime(2024, 7, 1, 13, 30, tzinfo=UTC).timestamp())
    _write(tmp_path, "us/1m/AAPL.csv", [_v2(f"{ts},100,101,99,100,10")])
    bars = await HistoricalCandleStore(tmp_path, "http://core.test").fetch_equity(
        market="us", symbol="AAPL", timeframe="1m", start_date=date(2024, 7, 1), end_date=date(2024, 7, 1)
    )
    assert bars[0].time.timetuple()[:6] == (2024, 7, 1, 9, 30, 0)


@pytest.mark.asyncio
async def test_krx_f1_provisional_row_cannot_pass_range_slack_or_service(tmp_path: Path, caplog) -> None:
    import hashlib
    import re

    import yaml
    from lean_backend.historical_store import CandleStoreFinalityError
    from lean_backend.http_errors import user_error
    from lean_backend.service import candle_store_guidance

    # Materialize the checked-in deployment layout (no Docker or operational I/O).
    compose = yaml.safe_load((Path(__file__).resolve().parents[4] / "docker-compose.yml").read_text())
    service = compose["services"]["lean-backtester"]
    container_root = tmp_path / "container"
    for volume in service["volumes"]:
        resolved = re.sub(r"\$\{[^}:]+:-([^}]+)\}", r"\1", volume)
        host, target, *_ = resolved.split(":")
        if not host.startswith("./"):
            continue
        source = tmp_path / "host" / host.removeprefix("./")
        source.mkdir(parents=True, exist_ok=True)
        destination = container_root / target.lstrip("/")
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.symlink_to(source, target_is_directory=True)
    data_root = container_root / service["environment"]["DATA_ROOT"].lstrip("/")
    # Proof producer writes beneath core-engine, not the backtester's writable root.
    proof_root = tmp_path / "host/data/core-engine/candle-ingestion/row-proofs"
    assert (data_root / "candle-ingestion/row-proofs").resolve() == proof_root
    day = date(2026, 10, 23)
    ts = int(datetime(2026, 10, 23, tzinfo=UTC).timestamp())
    coordinate = "candle-store/krx/D/005930.csv"
    content_text = f"{ts},100,101,99,100,1000,kis,adjusted"
    content = hashlib.sha256(content_text.encode()).hexdigest()

    def write_verdict(final):
        proof = dict(schema_version=3, coordinate=coordinate, source="kis", price_basis="adjusted",
                     provider_proofs=[], row_content_hashes=[content])
        if final is not None:
            proof["krx_finality"] = {content: final}
        payload = json.dumps(proof, sort_keys=True).encode()
        proof_id = hashlib.sha256(payload).hexdigest()
        proof_path = proof_root / f"{proof_id}.json"
        proof_path.parent.mkdir(parents=True, exist_ok=True)
        proof_path.write_bytes(payload)
        row_hash = hashlib.sha256((content + proof_id).encode()).hexdigest()
        _write(data_root, "krx/D/005930.csv", [f"{content_text},{proof_id},{row_hash}"])

    store = HistoricalCandleStore(data_root, "http://core.test")
    write_verdict(False)
    with pytest.raises(CandleStoreFinalityError, match="KRX_FINALITY_PENDING") as pending:
        await store.fetch_equity(market="krx", symbol="005930", timeframe="D", start_date=day, end_date=day)
    assert "005930: 2026-10-23 봉은 다음 거래일 20:10 확정 대기" in user_error(candle_store_guidance(pending.value, "005930", "일봉"), "preflight")[1]
    # Service uses this exact reader; a later wall clock cannot promote the proof.
    from types import SimpleNamespace

    from lean_backend.service import LeanBacktestService
    with pytest.raises(CandleStoreFinalityError, match="KRX_FINALITY_PENDING") as pending:
        await LeanBacktestService._read_candle_store(SimpleNamespace(candle_store=store), "005930", "D", day, day)
    write_verdict(True)
    bars = await store.fetch_equity(market="krx", symbol="005930", timeframe="D", start_date=day, end_date=day)
    assert len(bars) == 1 and bars[0].close == 100
    columns = (data_root / coordinate).read_text().strip().split(",")
    proof_path = proof_root / f"{columns[8]}.json"
    saved = proof_path.read_bytes()
    for corrupt in (False, True):
        if corrupt:
            proof_path.write_bytes(b"broken proof")
        else:
            proof_path.unlink()
        with pytest.raises(CandleStoreFinalityError, match="KRX_PROOF_UNAVAILABLE") as unavailable:
            await store.fetch_equity(market="krx", symbol="005930", timeframe="D", start_date=day, end_date=day)
        message = user_error(candle_store_guidance(unavailable.value, "005930", "일봉"), "job")[1]
        assert "005930: 2026-10-23 봉은" in message and "운영자에게 증명 저장소" in message
    assert "FileNotFoundError" in caplog.text and "proof_hash_mismatch" in caplog.text
    proof_path.write_bytes(saved)
    write_verdict(None)
    assert store._krx_final((data_root / coordinate).read_text().strip().split(","), data_root / coordinate, {}) is None, "old KIS proof is not post-9/14 finality"
    # Old protected/unknown post-aftermarket rows need the explicit reimport.
    _write(data_root, "krx/D/005930.csv", [f"{ts},100,101,99,100,1000"])
    with pytest.raises(CandleStoreFinalityError, match="KRX_REIMPORT_REQUIRED") as reimport:
        await store.fetch_equity(market="krx", symbol="005930", timeframe="D", start_date=day, end_date=day)
    assert "005930: 2026-10-23 봉은 재적재 전이라 이 기간은 확정 근거가 없습니다" in user_error(candle_store_guidance(reimport.value, "005930", "일봉"), "preflight")[1]


@pytest.mark.parametrize("period,old,crossing", [
    ("D", date(2015, 1, 2), date(2026, 9, 14)),
    ("W", date(2026, 9, 7), date(2026, 9, 14)),
    ("M", date(2026, 8, 1), date(2026, 9, 1)),
    ("Y", date(2015, 1, 1), date(2026, 1, 1)),
])
def test_krx_f2_archived_buckets_do_not_require_calendar_or_kis_proofs(tmp_path, period, old, crossing):
    store = HistoricalCandleStore(tmp_path, "http://core.test")
    path = tmp_path / "candle-store/krx" / period / "005930.csv"
    def columns(day):
        ts = int(datetime.combine(day, datetime.min.time(), UTC).timestamp())
        return f"{ts},100,101,99,100,1000,kis,adjusted,{'a'*64},{'b'*64}".split(",")
    assert store._krx_final(columns(old), path, {}) is True
    from lean_backend.historical_store import CandleStoreFinalityError
    with pytest.raises(CandleStoreFinalityError, match="KRX_PROOF_UNAVAILABLE"):
        store._krx_final(columns(crossing), path, {})


@pytest.mark.asyncio
async def test_audit_marker_blocks_historical_and_index_year(tmp_path: Path) -> None:
    """B's marker is a presence gate; no provider request or R release here."""
    from lean_backend.historical_store import CandleStoreDataError
    from lean_backend.index_year import read_years

    ts = int(datetime(2024, 5, 2, tzinfo=UTC).timestamp())
    _write(tmp_path, "us/D/AAPL.csv", [f"{ts},1,3,0.5,2,9"])
    path = tmp_path / "candle-store/us/D/AAPL.csv"
    marker = path.with_suffix(".csv.recovery-conflict")
    marker.write_text(json.dumps({"schema": "candle-audit-quarantine", "version": 1,
        "coordinate": "candle-store/us/D/AAPL.csv", "epoch": "e" * 64,
        "tx_id": "fixture", "expected_sha": "a" * 64,
        "error_class": "audit_evidence_conflict", "source_kind": "canonical_proof_raw",
        "observed_at": "2026-10-28T00:00:00Z", "cycle_id": "b1:fixture"}))

    def no_transport(request: httpx.Request) -> httpx.Response:
        raise AssertionError(f"unexpected transport: {request.method}")

    store = HistoricalCandleStore(tmp_path, "http://core.test", transport=httpx.MockTransport(no_transport))
    with pytest.raises(CandleStoreDataError, match="recovery_conflict"):
        await store.fetch_equity(market="us", symbol="AAPL", timeframe="1d",
            start_date=date(2024, 5, 2), end_date=date(2024, 5, 2))
    # The Y consumer checks the same marker before parsing its monthly source.
    with pytest.raises(ValueError, match="recovery_conflict"):
        read_years(path, ts)
    assert marker.exists()
