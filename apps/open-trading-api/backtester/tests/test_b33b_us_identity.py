"""B#33(b) LEAN US identity: by-id coordinates, attribution and fail-closed map."""

from __future__ import annotations

import json
import re
from datetime import UTC, date, datetime
from pathlib import Path
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import pytest
from lean_backend import us_identity
from lean_backend.forming import prepare_forming
from lean_backend.historical_store import CandleStoreDataError, HistoricalCandleStore
from lean_backend.preroll import current as preroll_current
from lean_backend.us_identity import (
    LAYOUT_CORRUPT,
    MAP_UNAVAILABLE,
    QUARANTINE_BOUNDARY_STRADDLING_PERIOD_BAR,
    QUARANTINE_PRIOR_LIFECYCLE_UNREGISTERED,
    QUARANTINE_SYNTHETIC_FLAT_ZERO_VOLUME,
    QUARANTINE_SYNTHETIC_NON_TRADING_PERIOD_LABEL,
    WARNING_DELISTED_BEFORE_END_DATE,
    WARNING_HISTORICAL_LIFECYCLE_SELECTED,
    WARNING_LIFECYCLE_CLIPPED,
    WARNING_PROVISIONAL_UNVERIFIED,
    ResolveError,
    UsSecurityKey,
    classify_row_for_record,
    collect_identity_warnings,
    load_identity_map,
    resolve_us_coordinate,
)

ET = ZoneInfo("America/New_York")
FINAL_BASES = {"registry_override", "sec_filing_proven", "same_company_verified"}


def _life(
    symbol,
    exchange,
    generation,
    *,
    valid_from=None,
    valid_to=None,
    basis="registry_override",
    conflict="none",
    status="reuse_confirmed",
    evidence=("https://example.test/filing",),
    aliases=(),
    rules=(),
    quarantine_from=None,
    quarantine_to=None,
    cik=None,
    series_id=None,
    class_id=None,
    valid_to_basis=None,
    prior_delisted_through=None,
):
    record = {
        "security_key": UsSecurityKey.issue(
            symbol, exchange, cik, series_id, class_id, generation
        ).as_str(),
        "symbol": symbol,
        "exchange": exchange,
        "cik": cik,
        "series_id": series_id,
        "class_id": class_id,
        "valid_from": None if valid_from is None else valid_from.isoformat(),
        "valid_to": None if valid_to is None else valid_to.isoformat(),
        "validity_basis": basis,
        "grade": "final_proven" if basis in FINAL_BASES else "provisional_unverified",
        "conflict_state": conflict,
        "observed_exchange": None,
        "first_observed_at": None,
        "last_observed_at": None,
        "quarantine_from": None if quarantine_from is None else quarantine_from.isoformat(),
        "quarantine_to": None if quarantine_to is None else quarantine_to.isoformat(),
        "rules": list(rules),
        "registry_status": status,
        "evidence_urls": list(evidence),
        "aliases": list(aliases),
    }
    if valid_to_basis is not None:
        record["valid_to_basis"] = valid_to_basis
    if prior_delisted_through is not None:
        record["prior_delisted_through"] = (
            prior_delisted_through.isoformat()
            if isinstance(prior_delisted_through, date)
            else prior_delisted_through
        )
    return record


def _alias(symbol, exchange, valid_from, valid_to):
    return {
        "symbol": symbol,
        "exchange": exchange,
        "valid_from": valid_from.isoformat(),
        "valid_to": valid_to.isoformat(),
        "evidence": {
            "basis": "sec_filing_proven",
            "form": "8-K",
            "url": "https://example.test/8-K",
        },
    }


def _write_map(root: Path, records, revision=1):
    path = root / "shared" / "us-identity" / "identity-map.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "revision": revision,
                "registry_revision": "test-registry",
                "records": records,
            }
        ),
        encoding="utf-8",
    )
    return path


def _write_marker(root: Path, generation="generation-1", extra=None):
    path = root / "candle-store" / "us" / ".layout-marker.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "schema_version": 1,
        "layout_marker": "us_by_id_v1",
        "active_generation": generation,
    }
    payload.update(extra or {})
    path.write_text(json.dumps(payload), encoding="utf-8")
    return path


def _daily_ts(day: date) -> int:
    return int(datetime(day.year, day.month, day.day, tzinfo=UTC).timestamp())


def _minute_ts(day: date, hour=9, minute=30) -> int:
    return int(datetime(day.year, day.month, day.day, hour, minute, tzinfo=ET).timestamp())


def _write_rows(root: Path, period: str, key: str, rows) -> None:
    path = root / "candle-store" / "us" / "by-id" / period / f"{key}.csv"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(rows) + "\n", encoding="utf-8")


def _daily_rows(days, *, volume=100.0):
    return [f"{_daily_ts(day)},10,11,9,10.5,{volume}" for day in days]


def _write_calendar(root: Path, days) -> None:
    path = root / "shared" / "market-calendar" / "market-ledger.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "generated_at": "fixture",
                "entries": [
                    {"market": "us", "venue": "regular", "date": day, "state": state}
                    for day, state in days
                ],
            }
        ),
        encoding="utf-8",
    )


def _split_records():
    old = _life("SPLT", "NAS", 1, valid_from=date(2010, 1, 1), valid_to=date(2015, 1, 1))
    new = _life("SPLT", "NAS", 2, valid_from=date(2020, 1, 1))
    half_old = _life("HALF", "NAS", 1, valid_from=date(2010, 1, 1), valid_to=date(2015, 1, 1))
    half_new = _life("HALF", "NAS", 2, valid_from=date(2020, 1, 1))
    gone_old = _life("GONE", "NAS", 1, valid_from=date(2010, 1, 1), valid_to=date(2015, 1, 1))
    gone_new = _life("GONE", "NAS", 2, valid_from=date(2020, 1, 1))
    return old, new, half_old, half_new, gone_old, gone_new


def _store(root: Path) -> HistoricalCandleStore:
    return HistoricalCandleStore(root, "http://core.test")


@pytest.mark.asyncio
async def test_two_lives_are_isolated_without_any_legacy_csv(tmp_path: Path) -> None:
    old, new, half_old, half_new, gone_old, gone_new = _split_records()
    _write_marker(tmp_path)
    _write_map(tmp_path, [old, new, half_old, half_new, gone_old, gone_new])
    _write_rows(tmp_path, "D", old["security_key"], _daily_rows([date(2012, 1, 3), date(2012, 1, 4)]))
    _write_rows(tmp_path, "D", new["security_key"], _daily_rows([date(2021, 1, 4), date(2021, 1, 5)]))
    _write_rows(tmp_path, "D", half_new["security_key"], _daily_rows([date(2021, 1, 4)]))
    _write_rows(
        tmp_path,
        "1m",
        old["security_key"],
        [
            f"{_minute_ts(date(2009, 12, 1))},10,11,9,10.5,100",
            f"{_minute_ts(date(2012, 1, 3))},10,11,9,10.5,100",
        ],
    )
    _write_rows(
        tmp_path,
        "1m",
        new["security_key"],
        [f"{_minute_ts(date(2021, 1, 4))},10,11,9,10.5,100"],
    )
    store = _store(tmp_path)
    assert not (tmp_path / "candle-store" / "us" / "D" / "SPLT.csv").exists()

    legacy_life = await store.fetch_equity(
        market="us",
        symbol="SPLT",
        timeframe="D",
        start_date=date(2012, 1, 2),
        end_date=date(2012, 1, 6),
    )
    current_life = await store.fetch_equity(
        market="us",
        symbol="SPLT",
        timeframe="D",
        start_date=date(2021, 1, 4),
        end_date=date(2021, 1, 8),
    )
    assert [bar.time.date() for bar in legacy_life] == [date(2012, 1, 3), date(2012, 1, 4)]
    assert [bar.time.date() for bar in current_life] == [date(2021, 1, 4), date(2021, 1, 5)]

    clipped = await store.fetch_equity(
        market="us",
        symbol="SPLT",
        timeframe="D",
        start_date=date(2021, 1, 4),
        end_date=date(2021, 1, 8),
    )
    assert [bar.time.date() for bar in clipped] == [date(2021, 1, 4), date(2021, 1, 5)]
    resolved = resolve_us_coordinate(
        tmp_path, "SPLT", None, date(2014, 6, 1), date(2021, 1, 8)
    )
    assert resolved.security_key.as_str() == new["security_key"]
    assert resolved.effective_start == date(2020, 1, 1)
    assert WARNING_LIFECYCLE_CLIPPED in resolved.warnings
    assert resolved.prior_lifecycle_registered is True

    with collect_identity_warnings() as probe_warnings:
        assert store.has_equity_period(
            "us", "SPLT", "D", start_date=date(2012, 1, 2), end_date=date(2012, 1, 6)
        ) is True
    assert probe_warnings == []
    assert store.has_equity_period(
        "us", "HALF", "D", start_date=date(2012, 1, 2), end_date=date(2012, 1, 6)
    ) is False
    assert store.has_equity_period(
        "us", "HALF", "D", start_date=date(2021, 1, 4), end_date=date(2021, 1, 8)
    ) is True
    assert store.latest_confirmed_end_date(["SPLT"], "1d", "us", "us") == "2021-01-05"

    with collect_identity_warnings() as label_warnings:
        current_labels = await store.native_minute_labels("us", "SPLT", "1m")
    assert current_labels == [_minute_ts(date(2021, 1, 4))]
    assert label_warnings == []
    old_labels = await store.native_minute_labels(
        "us", "SPLT", "1m", start_date=date(2009, 1, 1), end_date=date(2012, 12, 31)
    )
    assert old_labels == [_minute_ts(date(2012, 1, 3))]

    with pytest.raises(CandleStoreDataError) as missing:
        await store.fetch_equity(
            market="us",
            symbol="GONE",
            timeframe="D",
            start_date=date(2012, 1, 2),
            end_date=date(2012, 1, 6),
        )
    assert "historical_data_unavailable: ticker_lifecycle_unproven" in str(missing.value)


@pytest.mark.asyncio
async def test_registered_delisting_gap_and_case_three_selection(tmp_path: Path) -> None:
    old = _life("DLST", "NAS", 1, valid_from=date(2010, 1, 1), valid_to=date(2015, 1, 1))
    _write_marker(tmp_path)
    _write_map(tmp_path, [old])
    _write_rows(
        tmp_path,
        "D",
        old["security_key"],
        _daily_rows([date(2013, 1, 2), date(2015, 1, 1)]),
    )
    store = _store(tmp_path)

    bars = await store.fetch_equity(
        market="us",
        symbol="DLST",
        timeframe="D",
        start_date=date(2013, 1, 2),
        end_date=date(2018, 1, 1),
    )
    assert bars[-1].time.date() == date(2015, 1, 1)
    resolved = resolve_us_coordinate(
        tmp_path, "DLST", None, date(2013, 1, 2), date(2018, 1, 1)
    )
    assert resolved.effective_end == date(2015, 1, 1)
    assert resolved.warnings == (WARNING_DELISTED_BEFORE_END_DATE,)

    with pytest.raises(ResolveError) as gap:
        resolve_us_coordinate(tmp_path, "DLST", None, date(2017, 1, 1), date(2018, 1, 1))
    assert gap.value.code == "historical_data_unavailable: no_active_ticker_lifecycle"


@pytest.mark.asyncio
async def test_prior_lifecycle_unregistered_and_period_boundary(tmp_path: Path) -> None:
    gpro = _life("GPRO", "NAS", 1, valid_from=date(2014, 6, 26))
    acet = _life("ACET", "NAS", 1, valid_from=date(2020, 9, 16))
    boundary = _life("BND", "NAS", 1, valid_from=date(2020, 1, 8))
    _write_marker(tmp_path)
    _write_map(tmp_path, [gpro, acet, boundary])
    _write_rows(
        tmp_path,
        "D",
        gpro["security_key"],
        _daily_rows([date(2014, 6, 26), date(2014, 6, 27)]),
    )
    _write_rows(
        tmp_path,
        "1m",
        gpro["security_key"],
        [f"{_minute_ts(date(2021, 1, 4))},10,11,9,10.5,100"],
    )
    _write_rows(tmp_path, "W", boundary["security_key"], _daily_rows([date(2020, 1, 6), date(2020, 1, 13)]))
    store = _store(tmp_path)

    with pytest.raises(ResolveError) as listing_before:
        resolve_us_coordinate(tmp_path, "GPRO", None, date(2010, 1, 1), date(2012, 1, 1))
    assert listing_before.value.code == (
        "historical_data_unavailable: prior_ticker_lifecycle_unregistered"
    )
    with pytest.raises(ResolveError):
        resolve_us_coordinate(tmp_path, "ACET", None, date(2010, 1, 1), date(2012, 1, 1))

    clipped = resolve_us_coordinate(tmp_path, "GPRO", None, date(2012, 1, 1), date(2014, 6, 30))
    assert clipped.effective_start == date(2014, 6, 26)
    assert WARNING_LIFECYCLE_CLIPPED in clipped.warnings
    assert clipped.prior_lifecycle_registered is False
    bars = await store.fetch_equity(
        market="us",
        symbol="GPRO",
        timeframe="D",
        start_date=date(2012, 1, 1),
        end_date=date(2014, 6, 30),
    )
    assert [bar.time.date() for bar in bars] == [date(2014, 6, 26), date(2014, 6, 27)]
    with collect_identity_warnings() as gpro_labels:
        labels = await store.native_minute_labels("us", "GPRO", "1m")
        assert labels == [_minute_ts(date(2021, 1, 4))]
    assert gpro_labels == []

    weekly = await store.fetch_equity(
        market="us",
        symbol="BND",
        timeframe="W",
        start_date=date(2020, 1, 1),
        end_date=date(2020, 1, 20),
    )
    assert [bar.time.date() for bar in weekly] == [date(2020, 1, 13)]
    record = load_identity_map(tmp_path).records[2]
    bar = type("Bar", (), {})()
    bar.time = datetime(2020, 1, 6)
    bar.open = bar.high = bar.low = bar.close = 10.0
    bar.volume = 100.0
    assert (
        classify_row_for_record(tmp_path, record, "W", bar)
        == QUARANTINE_BOUNDARY_STRADDLING_PERIOD_BAR
    )


@pytest.mark.asyncio
async def test_sckt_synthetic_rows_and_alias_continuity(tmp_path: Path) -> None:
    sckt = _life(
        "SCKT",
        "NAS",
        1,
        basis="registry_override",
        status="same_company_synthetic_rows",
        quarantine_from=date(2011, 12, 1),
        quarantine_to=date(2016, 6, 21),
        rules=[
            {"kind": "flat_ohlc_zero_volume"},
            {
                "kind": "non_trading_period_label",
                "known_closed_dates": ["2011-12-26", "2012-02-20", "2012-04-06", "2012-09-03"],
            },
        ],
    )
    meta = _life(
        "META",
        "NAS",
        1,
        aliases=[_alias("FB", "NAS", date(2012, 5, 18), date(2022, 6, 9))],
    )
    _write_marker(tmp_path)
    _write_map(tmp_path, [sckt, meta])
    _write_calendar(tmp_path, [("20120604", "confirmed_open")])
    _write_rows(
        tmp_path,
        "D",
        sckt["security_key"],
        [
            f"{_daily_ts(date(2012, 6, 1))},10,10,10,10,0",
            f"{_daily_ts(date(2012, 6, 4))},10,11,9,10.5,100",
            f"{_daily_ts(date(2017, 6, 1))},10,10,10,10,0",
        ],
    )
    _write_rows(
        tmp_path,
        "W",
        sckt["security_key"],
        [
            f"{_daily_ts(date(2012, 6, 2))},10,11,9,10.5,100",
            f"{_daily_ts(date(2012, 6, 4))},10,11,9,10.5,100",
        ],
    )
    _write_rows(
        tmp_path,
        "1m",
        sckt["security_key"],
        [
            f"{_minute_ts(date(2012, 6, 1))},10,10,10,10,0",
            f"{_minute_ts(date(2012, 6, 4))},10,11,9,10.5,100",
        ],
    )
    _write_rows(
        tmp_path,
        "D",
        meta["security_key"],
        _daily_rows([date(2015, 1, 5), date(2015, 1, 6)]),
    )
    store = _store(tmp_path)

    quarantined = await store.fetch_equity(
        market="us",
        symbol="SCKT",
        timeframe="D",
        start_date=date(2012, 6, 1),
        end_date=date(2012, 6, 6),
    )
    assert [bar.time.date() for bar in quarantined] == [date(2012, 6, 4)]
    outside = await store.fetch_equity(
        market="us",
        symbol="SCKT",
        timeframe="D",
        start_date=date(2017, 6, 1),
        end_date=date(2017, 6, 5),
    )
    assert [bar.time.date() for bar in outside] == [date(2017, 6, 1)]
    weekly = await store.fetch_equity(
        market="us",
        symbol="SCKT",
        timeframe="W",
        start_date=date(2012, 6, 1),
        end_date=date(2012, 6, 10),
    )
    assert [bar.time.date() for bar in weekly] == [date(2012, 6, 4)]
    labels = await store.native_minute_labels(
        "us", "SCKT", "1m", start_date=date(2012, 6, 1), end_date=date(2012, 6, 30)
    )
    assert labels == [_minute_ts(date(2012, 6, 4))]

    record = next(
        record for record in load_identity_map(tmp_path).records if record.symbol == "SCKT"
    )
    flat = type("Bar", (), {})()
    flat.time = datetime(2012, 6, 1)
    flat.open = flat.high = flat.low = flat.close = 10.0
    flat.volume = 0.0
    assert (
        classify_row_for_record(tmp_path, record, "D", flat)
        == QUARANTINE_SYNTHETIC_FLAT_ZERO_VOLUME
    )
    weekend = type("Bar", (), {})()
    weekend.time = datetime(2012, 6, 2)
    weekend.open = 10.0
    weekend.high = 11.0
    weekend.low = 9.0
    weekend.close = 10.5
    weekend.volume = 100.0
    assert (
        classify_row_for_record(tmp_path, record, "W", weekend)
        == QUARANTINE_SYNTHETIC_NON_TRADING_PERIOD_LABEL
    )

    alias_bars = await store.fetch_equity(
        market="us",
        symbol="FB",
        timeframe="D",
        start_date=date(2015, 1, 5),
        end_date=date(2015, 1, 9),
    )
    assert [bar.time.date() for bar in alias_bars] == [date(2015, 1, 5), date(2015, 1, 6)]
    assert resolve_us_coordinate(
        tmp_path, "FB", None, date(2015, 1, 5), date(2015, 1, 9)
    ).security_key.as_str() == meta["security_key"]


@pytest.mark.asyncio
async def test_alias_exchange_ambiguity_fails_closed(tmp_path: Path) -> None:
    nas = _life("XYZ", "NAS", 1)
    nys = _life("XYZ", "NYS", 2)
    _write_marker(tmp_path)
    _write_map(tmp_path, [nas, nys])

    with pytest.raises(ResolveError) as ambiguous:
        resolve_us_coordinate(tmp_path, "XYZ", None, date(2021, 1, 1), date(2021, 12, 31))
    assert ambiguous.value.code == (
        "historical_data_unavailable: same_symbol_exchange_ambiguous"
    )
    resolved = resolve_us_coordinate(
        tmp_path, "XYZ", "NAS", date(2021, 1, 1), date(2021, 12, 31)
    )
    assert resolved.security_key.as_str() == nas["security_key"]
    store = _store(tmp_path)
    with pytest.raises(CandleStoreDataError) as probe:
        store.latest_confirmed_end_date(["XYZ"], "1d", "us", "us")
    assert "same_symbol_exchange_ambiguous" in str(probe.value)


@pytest.mark.asyncio
async def test_provisional_warning_then_revision_conflict_fails_closed(tmp_path: Path) -> None:
    provisional = _life(
        "PRVV",
        "NAS",
        1,
        basis="fallback_uncontested",
        status=None,
        evidence=(),
    )
    _write_marker(tmp_path)
    records = [provisional]
    _write_map(tmp_path, records)
    _write_rows(
        tmp_path,
        "D",
        provisional["security_key"],
        _daily_rows([date(2021, 1, 4), date(2021, 1, 5)]),
    )
    store = _store(tmp_path)

    with collect_identity_warnings() as warnings:
        bars = await store.fetch_equity(
            market="us",
            symbol="PRVV",
            timeframe="D",
            start_date=date(2021, 1, 4),
            end_date=date(2021, 1, 8),
        )
    assert len(bars) == 2
    assert warnings == [WARNING_PROVISIONAL_UNVERIFIED]
    with collect_identity_warnings() as empty:
        pass
    assert empty == []

    pending = dict(provisional, conflict_state="pending_boundary_verification")
    _write_map(tmp_path, [pending], revision=2)
    with pytest.raises(CandleStoreDataError) as conflict:
        await store.fetch_equity(
            market="us",
            symbol="PRVV",
            timeframe="D",
            start_date=date(2021, 1, 4),
            end_date=date(2021, 1, 8),
        )
    assert (
        str(conflict.value)
        == "historical_data_unavailable: pending_boundary_verification"
    )
    with pytest.raises(CandleStoreDataError) as probe_conflict:
        store.latest_confirmed_end_date(["PRVV"], "1d", "us", "us")
    assert "pending_boundary_verification" in str(probe_conflict.value)
    with pytest.raises(CandleStoreDataError) as presence_conflict:
        store.has_equity_period("us", "PRVV", "D")
    assert "pending_boundary_verification" in str(presence_conflict.value)


@pytest.mark.asyncio
async def test_corrupt_marker_and_map_fail_closed(tmp_path: Path) -> None:
    record = _life("PRVV", "NAS", 1, basis="fallback_uncontested", status=None, evidence=())
    marker = _write_marker(tmp_path)
    _write_map(tmp_path, [record])
    store = _store(tmp_path)

    marker.write_text("{not json", encoding="utf-8")
    with pytest.raises(CandleStoreDataError) as layout:
        await store.fetch_equity(
            market="us",
            symbol="PRVV",
            timeframe="D",
            start_date=date(2021, 1, 4),
            end_date=date(2021, 1, 8),
        )
    assert LAYOUT_CORRUPT in str(layout.value)

    _write_marker(tmp_path, extra={"unexpected": True})
    with pytest.raises(CandleStoreDataError) as strict:
        await store.fetch_equity(
            market="us",
            symbol="PRVV",
            timeframe="D",
            start_date=date(2021, 1, 4),
            end_date=date(2021, 1, 8),
        )
    assert LAYOUT_CORRUPT in str(strict.value)

    _write_marker(tmp_path)
    map_path = tmp_path / "shared" / "us-identity" / "identity-map.json"
    map_path.write_text("{broken", encoding="utf-8")
    with pytest.raises(CandleStoreDataError) as corrupt_map:
        await store.fetch_equity(
            market="us",
            symbol="PRVV",
            timeframe="D",
            start_date=date(2021, 1, 4),
            end_date=date(2021, 1, 8),
        )
    assert MAP_UNAVAILABLE in str(corrupt_map.value)

    _write_map(tmp_path, [record])
    payload = json.loads(map_path.read_text(encoding="utf-8"))
    payload["schema_version"] = 2
    map_path.write_text(json.dumps(payload), encoding="utf-8")
    with pytest.raises(CandleStoreDataError) as schema:
        resolve_us_coordinate(tmp_path, "PRVV", None, date(2021, 1, 4), date(2021, 1, 8))
    assert MAP_UNAVAILABLE in str(schema.value)


def test_map_and_key_validation_is_strict(tmp_path: Path) -> None:
    record = _life("PRVV", "NAS", 1, basis="fallback_uncontested", status=None, evidence=())
    _write_map(tmp_path, [record])
    assert load_identity_map(tmp_path).revision == 1

    bad = dict(record, security_key="not-a-key")
    _write_map(tmp_path, [bad])
    with pytest.raises(CandleStoreDataError) as invalid_key:
        load_identity_map(tmp_path)
    assert MAP_UNAVAILABLE in str(invalid_key.value)

    duplicate = dict(record)
    _write_map(tmp_path, [duplicate, duplicate])
    with pytest.raises(CandleStoreDataError) as duplicate_key:
        load_identity_map(tmp_path)
    assert MAP_UNAVAILABLE in str(duplicate_key.value)

    assert (
        UsSecurityKey.issue("A-", "NAS", None, None, None, 1).as_str()
        == "fb__exch-NAS__sym-A_h___g-001"
    )
    with pytest.raises(ValueError):
        UsSecurityKey.issue("A_x_", "NAS", None, None, None, 1)


@pytest.mark.asyncio
async def test_preroll_keeps_same_life_warmup_and_drops_older_rows(tmp_path: Path) -> None:
    life = _life("SPLT", "NAS", 2, valid_from=date(2019, 12, 1))
    _write_marker(tmp_path)
    _write_map(tmp_path, [life])
    _write_rows(
        tmp_path,
        "D",
        life["security_key"],
        _daily_rows(
            [date(2019, 6, 3), date(2019, 12, 30), date(2021, 1, 4), date(2021, 1, 5)]
        ),
    )
    store = _store(tmp_path)

    token = preroll_current.set(object())
    try:
        warm = await store.fetch_equity(
            market="us",
            symbol="SPLT",
            timeframe="D",
            start_date=date(2021, 1, 4),
            end_date=date(2021, 1, 8),
            execution=True,
        )
    finally:
        preroll_current.reset(token)
    assert [bar.time.date() for bar in warm] == [
        date(2019, 12, 30),
        date(2021, 1, 4),
        date(2021, 1, 5),
    ]

    bounded = await store.fetch_equity(
        market="us",
        symbol="SPLT",
        timeframe="D",
        start_date=date(2021, 1, 4),
        end_date=date(2021, 1, 8),
        execution=True,
    )
    assert [bar.time.date() for bar in bounded] == [date(2021, 1, 4), date(2021, 1, 5)]


@pytest.mark.asyncio
async def test_forming_requests_the_old_life_labels_with_dates(tmp_path: Path) -> None:
    old = _life("SPLT", "NAS", 1, valid_from=date(2010, 1, 1), valid_to=date(2015, 1, 1))
    new = _life("SPLT", "NAS", 2, valid_from=date(2020, 1, 1))
    _write_marker(tmp_path)
    _write_map(tmp_path, [old, new])
    _write_rows(
        tmp_path,
        "5m",
        old["security_key"],
        [f"{_minute_ts(date(2012, 1, 3))},10,11,9,10.5,100"],
    )
    _write_rows(
        tmp_path,
        "5m",
        new["security_key"],
        [f"{_minute_ts(date(2021, 1, 4))},10,11,9,10.5,100"],
    )
    store = _store(tmp_path)
    captured: dict[str, object] = {}

    real_has = store.has_equity_period

    def has_period(market, symbol, period, **kwargs):
        captured["has"] = kwargs
        return real_has(market, symbol, period, **kwargs)

    store.has_equity_period = has_period

    real_native = store.native_minute_labels

    async def native(market, symbol, timeframe, **kwargs):
        labels = await real_native(market, symbol, timeframe, **kwargs)
        captured["native"] = kwargs
        captured["labels"] = labels
        return labels

    store.native_minute_labels = native

    workspace = SimpleNamespace(data_dir=tmp_path / "workspace")
    primary = workspace.data_dir / "equity" / "usa" / "minute" / "splt.csv"
    primary.parent.mkdir(parents=True)
    primary.write_text("20120103 09:30:00,10,11,9,10.5,100\n", encoding="utf-8")

    async def equity_reader(*_args, **_kwargs):
        return []

    await prepare_forming(
        store,
        workspace,
        ["SPLT"],
        {("SPLT", "5m"): {"forming", "context"}},
        "1m",
        date(2012, 1, 3),
        date(2012, 1, 3),
        "us",
        equity_reader,
    )

    assert captured["has"] == {"start_date": date(2012, 1, 3), "end_date": date(2012, 1, 3)}
    assert captured["native"] == {"start_date": date(2012, 1, 3), "end_date": date(2012, 1, 3)}
    assert captured["labels"] == [_minute_ts(date(2012, 1, 3))]


def test_identity_map_accepts_valid_to_basis_and_rust_filing_forms(tmp_path: Path) -> None:
    form25 = _life(
        "FORM",
        "NAS",
        1,
        valid_from=date(2010, 1, 1),
        valid_to=date(2015, 1, 1),
        basis="sec_filing_proven",
        aliases=[
            {
                **_alias("FORMOLD", "NAS", date(2010, 1, 1), date(2015, 1, 1)),
                "evidence": {
                    "basis": "sec_filing_proven",
                    "form": "25-NSE",
                    "url": "https://example.test/25-NSE",
                },
            }
        ],
    )
    form25["valid_to_basis"] = "form25_rule_10d"
    legacy = _life(
        "LEGC",
        "NAS",
        2,
        valid_from=date(2018, 1, 1),
        basis="registry_override",
        aliases=[
            {
                **_alias("LEGOLD", "NAS", date(2018, 1, 1), date(2018, 12, 31)),
                "evidence": {
                    "basis": "sec_filing_proven",
                    "form": "8-A12B",
                    "url": "https://example.test/8-A12B",
                },
            }
        ],
    )
    _write_map(tmp_path, [form25, legacy])

    loaded = load_identity_map(tmp_path)
    by_symbol = {record.symbol: record for record in loaded.records}
    assert by_symbol["FORM"].valid_to_basis == "form25_rule_10d"
    assert by_symbol["LEGC"].valid_to_basis is None
    assert {
        dict(record.aliases[0].evidence)["form"] for record in loaded.records
    } == {"25-NSE", "8-A12B"}


def _strict_record():
    return _life(
        "STRC",
        "NAS",
        1,
        valid_from=date(2010, 1, 1),
        valid_to=date(2015, 1, 1),
        basis="sec_filing_proven",
    )


@pytest.mark.parametrize(
    ("recipient", "detail"),
    [
        (lambda record: record.update(unexpected_field=1), "invalid identity record"),
        (lambda record: record.update(valid_to_basis="guessed"), "invalid valid_to_basis"),
        (
            lambda record: record.update(valid_to=None, valid_to_basis="form25_rule_10d"),
            "valid_to_basis requires valid_to",
        ),
        (lambda record: record.pop("symbol"), "invalid identity record"),
    ],
)
def test_identity_map_rejects_unknown_and_invalid_fields(tmp_path: Path, recipient, detail) -> None:
    record = _strict_record()
    recipient(record)
    _write_map(tmp_path, [record])
    with pytest.raises(CandleStoreDataError) as rejected:
        load_identity_map(tmp_path)
    assert MAP_UNAVAILABLE in str(rejected.value)
    assert detail in str(rejected.value)


_RUST_IDENTITY_MAP = (
    Path(__file__).resolve().parents[2]
    / "core-engine-rust"
    / "src"
    / "us_ticker_identity"
    / "identity_map.rs"
)


def _rust_block(source: str, header: str) -> str:
    start = source.index("{", source.index(header))
    depth = 0
    for position in range(start, len(source)):
        if source[position] == "{":
            depth += 1
        elif source[position] == "}":
            depth -= 1
            if depth == 0:
                return source[start + 1 : position]
    raise AssertionError(f"unclosed Rust block: {header}")


def _rust_record_fields(source: str) -> set[str]:
    fields = set()
    for line in _rust_block(source, "struct IdentityRecord {").splitlines():
        stripped = line.split("//", 1)[0].strip()
        match = re.match(r"^(?:pub(?:\([^)]*\))?\s+)?([a-z_][a-z0-9_]*)\s*:", stripped)
        if match:
            fields.add(match.group(1))
    return fields


def _rust_optional_record_fields(source: str) -> set[str]:
    fields = set()
    pending_attributes: list[str] = []
    for line in _rust_block(source, "struct IdentityRecord {").splitlines():
        stripped = line.split("//", 1)[0].strip()
        if not stripped:
            continue
        if stripped.startswith("#["):
            pending_attributes.append(stripped)
            continue
        match = re.match(
            r"^(?:pub(?:\([^)]*\))?\s+)?([a-z_][a-z0-9_]*)\s*:", stripped
        )
        if match:
            attribute_text = " ".join(pending_attributes)
            if 'skip_serializing_if = "Option::is_none"' in attribute_text:
                fields.add(match.group(1))
            pending_attributes = []
    return fields


def _rust_enum_serde_values(source: str, enum_name: str) -> set[str]:
    marker = f"enum {enum_name} {{"
    marker_index = source.index(marker)
    before = source[: marker_index].splitlines()
    attributes = []
    for line in reversed(before):
        stripped = line.strip()
        if not stripped or stripped.startswith("//"):
            continue
        if stripped.startswith("#["):
            attributes.append(stripped)
            continue
        break
    rename_all = None
    for attribute in attributes:
        matched = re.search(r'rename_all\s*=\s*"([^"]+)"', attribute)
        if matched:
            rename_all = matched.group(1)
    values = set()
    pending_rename = None
    for line in _rust_block(source, marker).splitlines():
        stripped = line.split("//", 1)[0].strip()
        if not stripped:
            continue
        if stripped.startswith("#["):
            matched = re.search(r'rename\s*=\s*"([^"]+)"', stripped)
            if matched:
                pending_rename = matched.group(1)
            continue
        matched = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s*(?:\([^)]*\))?\s*,?$", stripped)
        if not matched:
            continue
        variant = matched.group(1)
        if pending_rename is not None:
            values.add(pending_rename)
            pending_rename = None
        elif rename_all == "snake_case":
            values.add(re.sub(r"(?<!^)(?=[A-Z])", "_", variant).lower())
        else:
            values.add(variant)
    return values


def test_rust_python_identity_schema_matches_exactly() -> None:
    source = _RUST_IDENTITY_MAP.read_text(encoding="utf-8")
    rust_fields = _rust_record_fields(source)
    python_fields = us_identity._RECORD_FIELDS | us_identity._OPTIONAL_RECORD_FIELDS
    assert rust_fields == python_fields
    rust_optional = _rust_optional_record_fields(source)
    assert rust_optional == us_identity._OPTIONAL_RECORD_FIELDS
    assert rust_optional == {"valid_to_basis", "prior_delisted_through"}
    assert not (us_identity._RECORD_FIELDS & us_identity._OPTIONAL_RECORD_FIELDS)
    assert _rust_enum_serde_values(source, "ValidToBasis") == us_identity.VALID_VALID_TO_BASES
    assert _rust_enum_serde_values(source, "FilingForm") == us_identity.VALID_FILING_FORMS


def _prior_delisted_pair(
    symbol: str = "REUS",
    prior_exchange: str = "NAS",
    new_exchange: str = "NAS",
):
    prior = _life(
        symbol,
        prior_exchange,
        1,
        valid_to=date(2025, 6, 10),
        basis="sec_filing_proven",
        cik="0005000031",
        valid_to_basis="form25_rule_10d",
    )
    successor = _life(
        symbol,
        new_exchange,
        1,
        basis="sec_listed_uncontested",
        status=None,
        evidence=(),
        cik="0005000032",
        prior_delisted_through=date(2025, 6, 10),
    )
    return prior, successor


def test_prior_delisted_through_parses_validates_and_rejects_true_overlap(
    tmp_path: Path,
) -> None:
    prior, successor = _prior_delisted_pair()
    _write_map(tmp_path, [prior, successor])
    loaded = load_identity_map(tmp_path)
    by_cik = {record.cik: record for record in loaded.records}
    restored = by_cik["0005000032"]
    assert restored.prior_delisted_through == date(2025, 6, 10)
    assert restored.valid_from is None
    assert restored.effective_lower_bound() == date(2025, 6, 11)

    true_overlap = dict(
        successor,
        prior_delisted_through="2025-06-09",
    )
    _write_map(tmp_path, [prior, true_overlap])
    with pytest.raises(CandleStoreDataError) as overlap:
        load_identity_map(tmp_path)
    assert "overlapping US ticker aliases" in str(overlap.value)

    early_valid_from = _life(
        "REUS",
        "NAS",
        1,
        valid_from=date(2025, 6, 10),
        basis="sec_filing_proven",
        cik="0005000033",
        prior_delisted_through=date(2025, 6, 10),
    )
    _write_map(tmp_path, [prior, early_valid_from])
    with pytest.raises(CandleStoreDataError) as bad_from:
        load_identity_map(tmp_path)
    assert "valid_from must be after prior_delisted_through" in str(bad_from.value)

    reversed_floor = _life(
        "REUS",
        "NAS",
        1,
        valid_to=date(2025, 6, 10),
        basis="sec_filing_proven",
        cik="0005000034",
        prior_delisted_through=date(2025, 6, 10),
    )
    _write_map(tmp_path, [reversed_floor])
    with pytest.raises(CandleStoreDataError) as reversed_range:
        load_identity_map(tmp_path)
    assert "reversed prior_delisted_through range" in str(reversed_range.value)


def test_prior_delisted_through_resolver_and_row_classification_parity(
    tmp_path: Path,
) -> None:
    prior, successor = _prior_delisted_pair()
    _write_marker(tmp_path)
    _write_map(tmp_path, [prior, successor])

    past = resolve_us_coordinate(
        tmp_path, "REUS", None, date(2025, 5, 1), date(2025, 6, 10)
    )
    assert past.security_key.as_str() == prior["security_key"]
    assert past.warnings == (WARNING_HISTORICAL_LIFECYCLE_SELECTED,)

    current = resolve_us_coordinate(
        tmp_path, "REUS", None, date(2025, 11, 1), date(2025, 12, 15)
    )
    assert current.security_key.as_str() == successor["security_key"]
    assert (current.effective_start, current.effective_end) == (
        date(2025, 11, 1),
        date(2025, 12, 15),
    )
    assert current.warnings == (WARNING_PROVISIONAL_UNVERIFIED,)
    assert current.prior_lifecycle_registered is False

    clipped = resolve_us_coordinate(
        tmp_path, "REUS", None, date(2025, 5, 1), date(2025, 12, 15)
    )
    assert clipped.security_key.as_str() == successor["security_key"]
    assert (clipped.effective_start, clipped.effective_end) == (
        date(2025, 6, 11),
        date(2025, 12, 15),
    )
    assert clipped.warnings == (
        WARNING_LIFECYCLE_CLIPPED,
        WARNING_PROVISIONAL_UNVERIFIED,
    )
    assert clipped.prior_lifecycle_registered is True

    cross_root = tmp_path / "cross"
    prior_cross, successor_cross = _prior_delisted_pair("XREU", "NYS", "NAS")
    _write_map(cross_root, [prior_cross, successor_cross])
    resolved_cross = resolve_us_coordinate(
        cross_root, "XREU", None, date(2025, 12, 1), date(2025, 12, 20)
    )
    assert resolved_cross.security_key.as_str() == successor_cross["security_key"]
    assert resolved_cross.record.exchange == "NAS"
    assert resolved_cross.warnings == (WARNING_PROVISIONAL_UNVERIFIED,)
    assert resolved_cross.prior_lifecycle_registered is False

    record = next(
        item
        for item in load_identity_map(tmp_path).records
        if item.cik == "0005000032"
    )
    bar = lambda moment, volume=100.0: SimpleNamespace(  # noqa: E731
        time=moment, open=10.0, high=11.0, low=9.0, close=10.5, volume=volume
    )
    assert (
        classify_row_for_record(tmp_path, record, "D", bar(datetime(2025, 6, 10)))
        == QUARANTINE_PRIOR_LIFECYCLE_UNREGISTERED
    )
    assert (
        classify_row_for_record(tmp_path, record, "D", bar(datetime(2025, 6, 11)))
        is None
    )
    assert (
        classify_row_for_record(
            tmp_path,
            record,
            "1m",
            bar(datetime(2025, 6, 10, 9, 30, tzinfo=ET)),
        )
        == QUARANTINE_PRIOR_LIFECYCLE_UNREGISTERED
    )
    assert (
        classify_row_for_record(tmp_path, record, "W", bar(datetime(2025, 6, 9)))
        == QUARANTINE_BOUNDARY_STRADDLING_PERIOD_BAR
    )
    assert (
        classify_row_for_record(tmp_path, record, "W", bar(datetime(2025, 6, 16)))
        is None
    )


@pytest.mark.asyncio
async def test_prior_delisted_through_fetch_excludes_prior_company_bars(
    tmp_path: Path,
) -> None:
    prior, successor = _prior_delisted_pair()
    _write_marker(tmp_path)
    _write_map(tmp_path, [prior, successor])
    _write_rows(
        tmp_path,
        "D",
        successor["security_key"],
        _daily_rows(
            [date(2025, 6, 10), date(2025, 6, 11), date(2025, 12, 1)]
        ),
    )
    store = _store(tmp_path)
    bars = await store.fetch_equity(
        market="us",
        symbol="REUS",
        timeframe="D",
        start_date=date(2025, 5, 1),
        end_date=date(2025, 12, 5),
    )
    assert [bar.time.date() for bar in bars] == [
        date(2025, 6, 11),
        date(2025, 12, 1),
    ]
