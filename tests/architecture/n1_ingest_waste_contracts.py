"""Retained ingestion observations. Removed calendar/roster source inventories
are not executable boundaries; received-row behavior is verified by Rust tests.
"""

import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
KR_STORE = ROOT / "apps/open-trading-api/core-engine-rust/src/candle_store.rs"
US_STORE = ROOT / "apps/open-trading-api/core-engine-rust/src/us_candle_store.rs"
INGESTION = ROOT / "apps/open-trading-api/core-engine-rust/src/candle_ingestion.rs"
FETCH = ROOT / "apps/open-trading-api/core-engine-rust/src/candle_ingestion_fetch.rs"


def _function(source: str, name: str, next_marker: str = "\nfn ") -> str:
    tail = source.split(f"fn {name}", 1)[1]
    return tail.split(next_marker, 1)[0]


def test_us_duplicate_minute_and_zero_volume_guards_are_fail_closed():
    source = US_STORE.read_text(encoding="utf-8")
    update = _function(source, "update_symbol_period")
    zero = _function(source, "verified_daily_zero")
    duplicate = _function(source, "update_target_already_complete")

    # B#26 S3-B (Astra 차단 4·5): the minute walk is bounded by the frozen
    # target trading date and stops at its ET start floor (prior day 20:00),
    # not at a calendar-date string.
    assert "incremental_minute_bounds(target_trading_date)" in update
    assert "Some(floor)" in update
    # Backfill/deepen still pass a local-date floor; the wrapper now forwards
    # both floors (date and ET start epoch) to the LS walk unchanged.
    fetch = _function(source, "fetch_minute(", "\nasync fn ")
    walk = fetch.split("ls.walk_overseas_minute(", 1)[1]
    assert "stop_before_local_date," in walk
    assert "stop_before_start_ts," in walk
    # Callers that page backwards keep their local-date floor.
    backfill = _function(source, "backfill_symbol_period", "\nasync fn ")
    deepen = _function(source, "deepen_symbol", "\nasync fn ")
    assert re.search(r"fetch_minute\([^;]*?Some\(floor\)", backfill, re.S)
    assert re.search(r"fetch_minute\([^;]*?Some\(&sdate\)", deepen, re.S)
    assert "!fetch.truncated" in zero
    assert "fetch.end_signal.is_some()" in zero
    assert "target_rows.next().is_none()" in zero
    assert "target.volume == 0.0" in zero
    assert '"finished" | "target_already_complete"' in duplicate
    assert "previous_errors == 0" in duplicate
    assert "daily_no_trade_skips" in source


def test_index_refresh_restarts_latest_and_requires_exact_store_boundary():
    ingestion = INGESTION.read_text(encoding="utf-8")
    fetch = FETCH.read_text(encoding="utf-8")

    assert "existing.checkpoint.cursor.clear()" in ingestion
    assert "incremental_index_store_boundary" in ingestion
    assert "StoreBoundaryReached" in ingestion
    boundary = _function(fetch, "complete_at_incremental_store_boundary", "\nasync fn ")
    assert "matches_boundary(row.ts)" in boundary
    assert "proof.partial_resume_cursor.clear()" in boundary
    assert "EndProof::StoreBoundaryReached" in boundary


def test_five_hour_night_window_is_exactly_0400_inclusive_to_0900_exclusive():
    rust = US_STORE.read_text(encoding="utf-8")
    nightly = (ROOT / "scripts/run-nightly-candle-repairs.sh").read_text(
        encoding="utf-8"
    )
    workers = [
        (ROOT / "scripts/repair-f4-nxt-minute-gaps.py").read_text(encoding="utf-8"),
        (ROOT / "scripts/repair-w2-minute-gaps.py").read_text(encoding="utf-8"),
    ]

    # PLAN-v0.3 NB1: US automatic collection has no KST idle window any more
    # (domestic candles moved to KIS); the keepalive cron runner was retired.
    assert "DOMESTIC_IDLE_KST_MIN" not in rust
    assert "outside_domestic_idle_window" not in rust
    assert not (ROOT / "scripts/us-backfill-keepalive.sh").exists()
    assert '"$run_hour" -lt 4' in nightly
    assert '"$run_hour" -ge 9' in nightly
    assert "04:00~09:00" in nightly
    for worker in workers:
        assert "SAFE_HOURS = range(4, 9)" in worker
        assert "04:00~09:00" in worker
