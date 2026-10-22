"""N1 E ingestion-call elimination boundaries.

Conclusion: scheduled work is limited by closed period buckets, current roster,
canonical calendar state, exact store boundaries, and verified daily no-trade
proof. Reusing historical membership/cursors or inferring no-trade from an
unfinished walk was rejected because each can hide a real missing series.
N7-G replaces weekday scheduling with N2 due states and frozen worksets.
N7-C strengthens the roster gate: unavailable/stale NXT evidence becomes an
explicit NXT-only scope block while KRX tasks remain runnable. Looking only for
the removed Option-returning helper was rejected because it missed that proof.
"""

from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
KR_STORE = ROOT / "apps/open-trading-api/core-engine-rust/src/candle_store.rs"
US_STORE = ROOT / "apps/open-trading-api/core-engine-rust/src/us_candle_store.rs"
INGESTION = ROOT / "apps/open-trading-api/core-engine-rust/src/candle_ingestion.rs"
FETCH = ROOT / "apps/open-trading-api/core-engine-rust/src/candle_ingestion_fetch.rs"


def _function(source: str, name: str, next_marker: str = "\nfn ") -> str:
    tail = source.split(f"fn {name}", 1)[1]
    return tail.split(next_marker, 1)[0]


def test_domestic_period_and_nxt_worksets_are_bounded_before_transport():
    source = KR_STORE.read_text(encoding="utf-8")
    due = (KR_STORE.parent / "candle_due.rs").read_text(encoding="utf-8")
    # KR-FIRE-LOSS moved the admitted update body behind the executor wrapper.
    update = _function(source, "run_update_admitted", "\nasync fn ")
    tasks = _function(source, "update_tasks_at")

    assert "engine.expected_periods" in due
    assert "RemainingDatesUnverified" in due
    assert "BoundaryWaitCalendar" in due
    assert "BoundaryPlan::load" in update
    assert "b.due(&task.period)" in update
    assert "periods_for_date" not in source
    assert "current_nxt_roster_for_update(data_root, today)" in tasks
    assert 'scope: "venue:nxt".to_string()' in tasks
    assert 'reason: "roster_unavailable".to_string()' in tasks
    assert 'if normalized == "nxt" && nxt_current.is_none()' in tasks
    assert "codes.contains(&symbol.code)" in tasks
    assert "series_file_state" not in tasks


def test_us_duplicate_minute_and_zero_volume_guards_are_fail_closed():
    source = US_STORE.read_text(encoding="utf-8")
    update = _function(source, "update_symbol_period")
    zero = _function(source, "verified_daily_zero")
    duplicate = _function(source, "update_target_already_complete")

    assert "incremental_minute_bounds(&edate, target_trading_date)" in update
    assert "Some(stop_before_local_date)" in source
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
