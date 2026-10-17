"""Candle repair scripts' strict, origin-aware CSV row contract.

This module deliberately does not repair or coerce malformed market data.  A row
must be a six-column ``timestamp,open,high,low,close,volume`` record.  Prices and
volume are finite, prices are positive, volume is a non-negative integer, and
timestamps are unique and ordered in the normalized input presented to workers.
Callers choose the error class so local-store corruption is never mistaken for a
transient provider failure.
N7-D: Read both legacy six-column and v2 ten-column rows. Restrict numeric
parsing to OHLCV so provenance columns cannot hide valid history.
"""

from __future__ import annotations

import math
from collections.abc import Iterable
from dataclasses import dataclass
from decimal import Decimal, InvalidOperation
from typing import TypeVar


@dataclass(frozen=True)
class CandleRow:
    timestamp: int
    open: float
    high: float
    low: float
    close: float
    volume: int
    raw: str

    @property
    def values(self) -> tuple[int, float, float, float, float, int]:
        return (
            self.timestamp,
            self.open,
            self.high,
            self.low,
            self.close,
            self.volume,
        )


class CandleDataError(ValueError):
    """A classified candle row contract violation with its data origin intact."""

    def __init__(
        self,
        *,
        origin: str,
        detail: str,
        line_number: int | None = None,
        raw: str | None = None,
        work_key: str | None = None,
        payload_lines: Iterable[str] = (),
    ) -> None:
        self.origin = origin
        self.detail = detail
        self.line_number = line_number
        self.raw = raw
        self.work_key = work_key
        self.payload_lines = tuple(payload_lines)
        location = f" line={line_number}" if line_number is not None else ""
        key = f" work_key={work_key}" if work_key else ""
        super().__init__(f"{origin}{location}{key}: {detail}")

    def as_dict(self) -> dict[str, object]:
        return {
            "origin": self.origin,
            "detail": self.detail,
            "line_number": self.line_number,
            "work_key": self.work_key,
        }


class LocalStoreDataError(CandleDataError):
    """Persistent local CSV corruption; retrying a broker request cannot fix it."""


class ProviderPayloadError(CandleDataError):
    """A malformed broker payload; preserve the payload and retry only finitely."""


ErrorType = TypeVar("ErrorType", bound=CandleDataError)


def _raise(
    error_type: type[ErrorType],
    *,
    origin: str,
    detail: str,
    line_number: int | None,
    raw: str,
    work_key: str | None,
    payload_lines: Iterable[str],
) -> None:
    raise error_type(
        origin=origin,
        detail=detail,
        line_number=line_number,
        raw=raw,
        work_key=work_key,
        payload_lines=payload_lines,
    )


def timestamp_prefix(raw: str) -> int | None:
    """Return a strict integer first column without accepting ``123.0``."""

    try:
        token = raw.rstrip("\r\n").split(",", 1)[0]
        return int(token)
    except (ValueError, IndexError):
        return None


def parse_candle_row(
    raw: str,
    *,
    origin: str,
    error_type: type[ErrorType],
    line_number: int | None = None,
    work_key: str | None = None,
    payload_lines: Iterable[str] = (),
    expected_start: int | None = None,
    expected_end: int | None = None,
    daily_utc_midnight: bool = False,
) -> CandleRow:
    """Parse one row without lossy numeric coercion."""

    line = raw.rstrip("\r\n")
    all_lines = tuple(payload_lines)
    columns = line.split(",")
    if len(columns) not in (6, 10):
        _raise(
            error_type,
            origin=origin,
            detail="invalid_shape",
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )
    try:
        timestamp = int(columns[0])
    except ValueError:
        _raise(
            error_type,
            origin=origin,
            detail="unparseable_timestamp",
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )
    if expected_start is not None and timestamp < expected_start:
        _raise(
            error_type,
            origin=origin,
            detail="timestamp_outside_requested_day",
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )
    if expected_end is not None and timestamp >= expected_end:
        _raise(
            error_type,
            origin=origin,
            detail="timestamp_outside_requested_day",
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )
    if daily_utc_midnight and timestamp % 86400 != 0:
        _raise(
            error_type,
            origin=origin,
            detail="daily_timestamp_not_utc_midnight",
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )

    prices: list[float] = []
    price_names = ("open", "high", "low", "close")
    for name, token in zip(price_names, columns[1:5], strict=True):
        try:
            value = float(token)
        except ValueError:
            _raise(
                error_type,
                origin=origin,
                detail=f"unparseable_{name}",
                line_number=line_number,
                raw=line,
                work_key=work_key,
                payload_lines=all_lines,
            )
        if not math.isfinite(value):
            _raise(
                error_type,
                origin=origin,
                detail=f"nonfinite_{name}",
                line_number=line_number,
                raw=line,
                work_key=work_key,
                payload_lines=all_lines,
            )
        if value <= 0:
            _raise(
                error_type,
                origin=origin,
                detail=f"nonpositive_{name}",
                line_number=line_number,
                raw=line,
                work_key=work_key,
                payload_lines=all_lines,
            )
        prices.append(value)

    try:
        volume_decimal = Decimal(columns[5])
    except InvalidOperation:
        _raise(
            error_type,
            origin=origin,
            detail="unparseable_volume",
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )
    if not volume_decimal.is_finite():
        _raise(
            error_type,
            origin=origin,
            detail="nonfinite_volume",
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )
    if volume_decimal < 0:
        _raise(
            error_type,
            origin=origin,
            detail="negative_volume",
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )
    if volume_decimal != volume_decimal.to_integral_value():
        _raise(
            error_type,
            origin=origin,
            detail="fractional_volume",
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )

    open_value, high, low, close = prices
    if low > high:
        detail = "low_above_high"
    elif not low <= open_value <= high:
        detail = "open_outside_low_high"
    elif not low <= close <= high:
        detail = "close_outside_low_high"
    else:
        detail = ""
    if volume_decimal > 0 and detail:
        _raise(
            error_type,
            origin=origin,
            detail=detail,
            line_number=line_number,
            raw=line,
            work_key=work_key,
            payload_lines=all_lines,
        )

    return CandleRow(
        timestamp=timestamp,
        open=open_value,
        high=high,
        low=low,
        close=close,
        volume=int(volume_decimal),
        raw=line,
    )


def validate_candle_lines(
    lines: Iterable[str],
    *,
    origin: str,
    error_type: type[ErrorType],
    work_key: str | None = None,
    expected_start: int | None = None,
    expected_end: int | None = None,
    daily_utc_midnight: bool = False,
    require_ordered: bool = True,
) -> list[CandleRow]:
    """Validate a normalized row set and reject duplicate/order ambiguity."""

    payload = tuple(line.rstrip("\r\n") for line in lines)
    parsed: list[CandleRow] = []
    previous: int | None = None
    seen: dict[int, CandleRow] = {}
    for index, line in enumerate(payload, start=1):
        row = parse_candle_row(
            line,
            origin=origin,
            error_type=error_type,
            line_number=index,
            work_key=work_key,
            payload_lines=payload,
            expected_start=expected_start,
            expected_end=expected_end,
            daily_utc_midnight=daily_utc_midnight,
        )
        duplicate = seen.get(row.timestamp)
        if duplicate is not None:
            detail = (
                "duplicate_identical"
                if duplicate.values == row.values
                else "duplicate_conflict"
            )
            _raise(
                error_type,
                origin=origin,
                detail=detail,
                line_number=index,
                raw=line,
                work_key=work_key,
                payload_lines=payload,
            )
        if require_ordered and previous is not None and row.timestamp < previous:
            _raise(
                error_type,
                origin=origin,
                detail="timestamp_out_of_order",
                line_number=index,
                raw=line,
                work_key=work_key,
                payload_lines=payload,
            )
        seen[row.timestamp] = row
        previous = row.timestamp
        parsed.append(row)
    return parsed
