"""B#33(b) US security identity shared with the Rust core engine.

This module mirrors ``core-engine-rust/src/us_ticker_identity`` for the LEAN
read side: the on-disk layout marker, the validated ``identity-map.json``, the
``UsSecurityKey`` grammar, the §3-1 eight-case coordinate resolver and the row
attribution used by writes and reads. It never guesses: a missing or corrupt
map, a straddled lifecycle, an ambiguous same-symbol exchange or a pending
conflict all fail closed. Legacy layouts keep the previous store behaviour.
"""

from __future__ import annotations

import json
import re
from contextlib import contextmanager
from contextvars import ContextVar
from dataclasses import dataclass
from datetime import date, datetime, timedelta
from functools import lru_cache
from pathlib import Path
from urllib.parse import urlparse

LAYOUT_MARKER = "us_by_id_v1"
LAYOUT_MARKER_FILE = ".layout-marker.json"
IDENTITY_DIR = "shared/us-identity"
LAYOUT_CORRUPT = "us_identity_layout_corrupt"
MIGRATION_REQUIRED = "us_identity_migration_required"
MAP_UNAVAILABLE = "us_identity_map_unavailable"

VALID_EXCHANGES = frozenset({"NAS", "NYS", "AMS"})
VALID_BASES = frozenset(
    {
        "registry_override",
        "sec_filing_proven",
        "same_company_verified",
        "fallback_uncontested",
        "sec_listed_uncontested",
    }
)
FINAL_BASES = frozenset({"registry_override", "sec_filing_proven", "same_company_verified"})
VALID_CONFLICTS = frozenset(
    {
        "none",
        "pending_boundary_verification",
        "overlapping_alias_conflict",
        "same_cik_security_ambiguous",
    }
)
VALID_STATUSES = frozenset(
    {
        "reuse_confirmed",
        "same_company_synthetic_rows",
        "same_company_verified",
        "identity_unverified",
    }
)
VALID_FILING_FORMS = frozenset({"8-K", "25", "25-NSE", "CERT", "8-A12B", "S-4"})
VALID_VALID_TO_BASES = frozenset({"form25_rule_10d"})

WARNING_PROVISIONAL_UNVERIFIED = "us_identity_provisional_unverified"
WARNING_LIFECYCLE_CLIPPED = "us_ticker_lifecycle_clipped"
WARNING_HISTORICAL_LIFECYCLE_SELECTED = "us_historical_ticker_lifecycle_selected"
WARNING_DELISTED_BEFORE_END_DATE = "us_ticker_delisted_before_end_date"

QUARANTINE_OUTSIDE_PROVEN_LIFECYCLE = "outside_proven_lifecycle"
QUARANTINE_PRIOR_LIFECYCLE_UNREGISTERED = "prior_lifecycle_unregistered_quarantined"
QUARANTINE_POST_DELISTING_GAP = "post_delisting_gap"
QUARANTINE_BOUNDARY_STRADDLING_PERIOD_BAR = "boundary_straddling_period_bar"
QUARANTINE_SYNTHETIC_FLAT_ZERO_VOLUME = "synthetic_flat_zero_volume"
QUARANTINE_SYNTHETIC_NON_TRADING_PERIOD_LABEL = "non_trading_period_label"
QUARANTINE_CONFLICT_PENDING = "conflict_pending_quarantined"

PERIOD_BARS = frozenset({"W", "M", "Y"})

_KEY_CHARS = re.compile(r"[A-Za-z0-9_-]+\Z")


def _data_error(message: str) -> Exception:
    # Imported lazily: historical_store imports this module at module load.
    from .historical_store import CandleStoreDataError

    return CandleStoreDataError(message)


def _layout_error(detail: str) -> Exception:
    return _data_error(f"{LAYOUT_CORRUPT}: {detail}")


def _map_error(detail: str) -> Exception:
    return _data_error(f"{MAP_UNAVAILABLE}: {detail}")


def normalize_symbol(raw: str) -> str | None:
    """Rust ``us_candle_store::normalize_symbol``: trim, uppercase, ``[A-Z0-9.-]``."""
    if not isinstance(raw, str):
        return None
    value = raw.strip().upper()
    if not value or len(value) > 16:
        return None
    if all(char.isascii() and (char.isalnum() or char in ".-") for char in value) and ".." not in value:
        return value
    return None


def _digits(raw: str, count: int) -> bool:
    return len(raw) == count and raw.isascii() and raw.isdigit()


def _enc_symbol(symbol: str) -> str | None:
    if normalize_symbol(symbol) != symbol:
        return None
    return symbol.replace(".", "_d_").replace("-", "_h_")


def _dec_symbol(encoded: str) -> str | None:
    if not 1 <= len(encoded) <= 48:
        return None
    decoded = encoded.replace("_d_", ".").replace("_h_", "-")
    if normalize_symbol(decoded) != decoded or _enc_symbol(decoded) != encoded:
        return None
    return decoded


def _valid_symbol_generation(tail: str) -> bool:
    encoded, separator, generation = tail.rpartition("__g-")
    if not separator:
        return False
    return _digits(generation, 3) and _dec_symbol(encoded) is not None


def _valid_structure(raw: str) -> bool:
    if raw.startswith("fb__exch-"):
        exchange, separator, tail = raw[len("fb__exch-") :].partition("__sym-")
        return bool(separator) and exchange in VALID_EXCHANGES and _valid_symbol_generation(tail)
    if not raw.startswith("cik-"):
        return False
    cik, separator, tail = raw[len("cik-") :].partition("__")
    if not separator or not _digits(cik, 10):
        return False
    if tail.startswith("sym-"):
        return _valid_symbol_generation(tail[len("sym-") :])
    if not tail.startswith("s-S"):
        return False
    series, separator, tail = tail[len("s-S") :].partition("__")
    if not separator or not _digits(series, 9):
        return False
    if tail.startswith("c-C"):
        return _digits(tail[len("c-C") :], 9)
    if tail.startswith("u-"):
        return _valid_symbol_generation(tail[len("u-") :])
    return False


def _valid_security_key(raw: str) -> bool:
    return (
        8 <= len(raw) <= 96
        and bool(_KEY_CHARS.fullmatch(raw))
        and _valid_structure(raw)
    )


@dataclass(frozen=True)
class UsSecurityKey:
    """The persisted v1 key. It records issuance facts, not the current ticker."""

    value: str

    def __post_init__(self) -> None:
        if not _valid_security_key(self.value):
            raise ValueError("invalid US security key")

    def as_str(self) -> str:
        return self.value

    @classmethod
    def issue(
        cls,
        symbol: str,
        exchange: str,
        cik: str | None,
        series: str | None,
        class_id: str | None,
        generation: int,
    ) -> UsSecurityKey:
        encoded = _enc_symbol(symbol)
        if encoded is None:
            raise ValueError("symbol must be normalized before encoding")
        if cik is not None and series is not None and class_id is not None:
            raw = f"cik-{cik}__s-{series}__c-{class_id}"
        elif cik is not None and series is not None:
            raw = f"cik-{cik}__s-{series}__u-{encoded}__g-{generation:03d}"
        elif cik is not None:
            raw = f"cik-{cik}__sym-{encoded}__g-{generation:03d}"
        elif series is None and class_id is None:
            raw = f"fb__exch-{exchange}__sym-{encoded}__g-{generation:03d}"
        else:
            raise ValueError("incomplete SEC fund identity")
        return cls(raw)


@dataclass(frozen=True)
class UsStoreLayout:
    kind: str  # "empty" | "legacy" | "by_id"
    active_generation: str | None = None

    @property
    def by_id(self) -> bool:
        return self.kind == "by_id"


def _legacy_csv_exists(root: Path) -> bool:
    us = root / "candle-store" / "us"
    try:
        entries = list(us.iterdir())
    except FileNotFoundError:
        return False
    except OSError as exc:
        raise _layout_error(f"{us}: {exc}") from exc
    for entry in entries:
        if entry.name == "by-id" or entry.name.startswith("."):
            continue
        try:
            if not entry.is_dir():
                continue
            inner = list(entry.iterdir())
        except FileNotFoundError:
            continue
        except OSError as exc:
            raise _layout_error(f"{entry}: {exc}") from exc
        if any(file.suffix.lower() == ".csv" for file in inner):
            return True
    return False


def detect_layout(data_root: Path | str) -> UsStoreLayout:
    """Read the layout marker; a marker that cannot be trusted never degrades to legacy."""
    root = Path(data_root)
    marker = root / "candle-store" / "us" / LAYOUT_MARKER_FILE
    try:
        raw = marker.read_text(encoding="utf-8")
    except FileNotFoundError:
        return UsStoreLayout("legacy" if _legacy_csv_exists(root) else "empty")
    except (OSError, UnicodeDecodeError) as exc:
        raise _layout_error(f"{marker}: {exc}") from exc
    try:
        parsed = json.loads(raw)
    except ValueError as exc:
        raise _layout_error(f"{marker}: {exc}") from exc
    if (
        not isinstance(parsed, dict)
        or set(parsed) != {"schema_version", "layout_marker", "active_generation"}
        or type(parsed["schema_version"]) is not int
        or parsed["schema_version"] != 1
        or parsed["layout_marker"] != LAYOUT_MARKER
        or not isinstance(parsed["active_generation"], str)
        or not parsed["active_generation"].strip()
    ):
        raise _layout_error(f"{marker}: invalid marker")
    return UsStoreLayout("by_id", parsed["active_generation"])


def by_id_store_ref(period: str, key: UsSecurityKey) -> str:
    return f"candle-store/us/by-id/{period}/{key.as_str()}.csv"


@dataclass(frozen=True)
class ProvenAlias:
    symbol: str
    exchange: str
    valid_from: date | None
    valid_to: date | None
    evidence: tuple[tuple[str, str], ...]


@dataclass(frozen=True)
class IdentityRecord:
    security_key: UsSecurityKey
    symbol: str
    exchange: str
    cik: str | None
    series_id: str | None
    class_id: str | None
    valid_from: date | None
    valid_to: date | None
    validity_basis: str
    grade: str
    conflict_state: str
    observed_exchange: str | None
    first_observed_at: str | None
    last_observed_at: str | None
    quarantine_from: date | None
    quarantine_to: date | None
    rules: tuple[dict, ...]
    registry_status: str | None
    evidence_urls: tuple[str, ...]
    aliases: tuple[ProvenAlias, ...]
    valid_to_basis: str | None = None
    prior_delisted_through: date | None = None

    def effective_lower_bound(self) -> date | None:
        prior_start: date | None = None
        if self.prior_delisted_through is not None and self.prior_delisted_through < date.max:
            prior_start = self.prior_delisted_through + timedelta(days=1)
        if self.valid_from is not None and prior_start is not None:
            return max(self.valid_from, prior_start)
        if self.valid_from is not None:
            return self.valid_from
        return prior_start


@dataclass(frozen=True)
class IdentityMap:
    revision: int
    records: tuple[IdentityRecord, ...]


@dataclass(frozen=True)
class ResolvedUsCoordinate:
    record: IdentityRecord
    requested_symbol: str
    identity_map_revision: int
    effective_start: date
    effective_end: date
    warnings: tuple[str, ...]
    prior_lifecycle_registered: bool

    @property
    def security_key(self) -> UsSecurityKey:
        return self.record.security_key


class ResolveError(Exception):
    """Fail-closed resolver error; ``code`` is the exact consumer-facing token."""

    def __init__(self, code: str) -> None:
        super().__init__(code)
        self.code = code


def _unavailable(kind: str) -> ResolveError:
    return ResolveError(f"historical_data_unavailable: {kind}")


class _MapError(ValueError):
    pass


def _optional_date(value: object) -> date | None:
    if value is None:
        return None
    if not isinstance(value, str):
        raise _MapError("invalid date")
    try:
        return date.fromisoformat(value)
    except ValueError as exc:
        raise _MapError("invalid date") from exc


def _optional_timestamp(value: object) -> str | None:
    if value is None:
        return None
    if not isinstance(value, str):
        raise _MapError("invalid observation timestamp")
    try:
        datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise _MapError("invalid observation timestamp") from exc
    return value


def _timestamps_ordered(first: str | None, second: str | None) -> bool:
    if first is None or second is None:
        return True
    return datetime.fromisoformat(first.replace("Z", "+00:00")) <= datetime.fromisoformat(
        second.replace("Z", "+00:00")
    )


def _ordered(from_value: date | None, to_value: date | None) -> bool:
    if from_value is None or to_value is None:
        return True
    return from_value <= to_value


def _valid_evidence_url(url: object) -> bool:
    if not isinstance(url, str):
        return False
    parsed = urlparse(url)
    return parsed.scheme == "https" and bool(parsed.hostname)


def _validate_symbol_exchange(symbol: object, exchange: object) -> None:
    if not isinstance(symbol, str) or normalize_symbol(symbol) != symbol:
        raise _MapError("invalid identity symbol or exchange")
    if exchange not in VALID_EXCHANGES:
        raise _MapError("invalid identity symbol or exchange")


def _parse_rule(raw: object) -> dict:
    if not isinstance(raw, dict):
        raise _MapError("invalid rule")
    if raw.get("kind") == "flat_ohlc_zero_volume" and set(raw) == {"kind"}:
        return {"kind": "flat_ohlc_zero_volume"}
    if raw.get("kind") == "non_trading_period_label" and set(raw) == {
        "kind",
        "known_closed_dates",
    }:
        dates = raw["known_closed_dates"]
        if not isinstance(dates, list):
            raise _MapError("invalid rule")
        parsed = frozenset(_optional_date(value) for value in dates)
        if None in parsed:
            raise _MapError("invalid rule")
        return {"kind": "non_trading_period_label", "known_closed_dates": parsed}
    raise _MapError("invalid rule")


def _parse_alias(raw: object) -> ProvenAlias:
    if not isinstance(raw, dict) or set(raw) != {
        "symbol",
        "exchange",
        "valid_from",
        "valid_to",
        "evidence",
    }:
        raise _MapError("invalid alias")
    _validate_symbol_exchange(raw["symbol"], raw["exchange"])
    valid_from = _optional_date(raw["valid_from"])
    valid_to = _optional_date(raw["valid_to"])
    if not _ordered(valid_from, valid_to):
        raise _MapError("reversed alias range")
    evidence = raw["evidence"]
    if not isinstance(evidence, dict) or "basis" not in evidence:
        raise _MapError("alias continuity requires filing or registry evidence")
    basis = evidence["basis"]
    if basis == "sec_filing_proven":
        if set(evidence) != {"basis", "form", "url"}:
            raise _MapError("invalid alias evidence")
        if evidence["form"] not in VALID_FILING_FORMS or not _valid_evidence_url(evidence["url"]):
            raise _MapError("invalid alias evidence")
        pairs = (("form", evidence["form"]), ("url", evidence["url"]))
    elif basis == "registry_override":
        if set(evidence) != {"basis", "reference"}:
            raise _MapError("invalid alias evidence")
        reference = evidence["reference"]
        if not isinstance(reference, str) or not reference.strip():
            raise _MapError("invalid alias evidence")
        pairs = (("reference", reference),)
    else:
        raise _MapError("invalid alias evidence")
    return ProvenAlias(
        symbol=raw["symbol"],
        exchange=raw["exchange"],
        valid_from=valid_from,
        valid_to=valid_to,
        evidence=((("basis", basis),) + pairs),
    )


_RECORD_FIELDS = frozenset(
    {
        "security_key",
        "symbol",
        "exchange",
        "cik",
        "series_id",
        "class_id",
        "valid_from",
        "valid_to",
        "validity_basis",
        "grade",
        "conflict_state",
        "observed_exchange",
        "first_observed_at",
        "last_observed_at",
        "quarantine_from",
        "quarantine_to",
        "rules",
        "registry_status",
        "evidence_urls",
        "aliases",
    }
)
_OPTIONAL_RECORD_FIELDS = frozenset({"valid_to_basis", "prior_delisted_through"})


def _parse_record(raw: object) -> IdentityRecord:
    if (
        not isinstance(raw, dict)
        or not _RECORD_FIELDS.issubset(raw)
        or not set(raw).issubset(_RECORD_FIELDS | _OPTIONAL_RECORD_FIELDS)
    ):
        raise _MapError("invalid identity record")
    _validate_symbol_exchange(raw["symbol"], raw["exchange"])
    observed_exchange = raw["observed_exchange"]
    if observed_exchange is not None and observed_exchange not in VALID_EXCHANGES:
        raise _MapError("invalid observed exchange")
    security_key_raw = raw["security_key"]
    if not isinstance(security_key_raw, str) or not _valid_security_key(security_key_raw):
        raise _MapError("invalid US security key")
    valid_from = _optional_date(raw["valid_from"])
    valid_to = _optional_date(raw["valid_to"])
    if not _ordered(valid_from, valid_to):
        raise _MapError("reversed validity range")
    prior_delisted_through = _optional_date(raw.get("prior_delisted_through"))
    if prior_delisted_through is not None:
        if prior_delisted_through >= date.max:
            raise _MapError("invalid prior_delisted_through")
        floor_next = prior_delisted_through + timedelta(days=1)
        if not _ordered(floor_next, valid_to):
            raise _MapError("reversed prior_delisted_through range")
        if valid_from is not None and valid_from <= prior_delisted_through:
            raise _MapError("valid_from must be after prior_delisted_through")
    valid_to_basis = raw.get("valid_to_basis")
    if valid_to_basis is not None:
        if not isinstance(valid_to_basis, str) or valid_to_basis not in VALID_VALID_TO_BASES:
            raise _MapError("invalid valid_to_basis")
        if valid_to is None:
            raise _MapError("valid_to_basis requires valid_to")
    basis = raw["validity_basis"]
    if basis not in VALID_BASES:
        raise _MapError("invalid validity basis")
    grade = "final_proven" if basis in FINAL_BASES else "provisional_unverified"
    if raw["grade"] != grade:
        raise _MapError("grade does not match validity evidence")
    if (valid_from is not None or valid_to is not None) and basis not in {
        "registry_override",
        "sec_filing_proven",
    }:
        raise _MapError("lifecycle boundaries require registry or filing evidence")
    evidence_urls = raw["evidence_urls"]
    if not isinstance(evidence_urls, list) or not all(
        _valid_evidence_url(url) for url in evidence_urls
    ):
        raise _MapError("invalid evidence URL")
    if grade == "final_proven" and not evidence_urls:
        raise _MapError("final attribution requires evidence")
    if not _timestamps_ordered(
        _optional_timestamp(raw["first_observed_at"]),
        _optional_timestamp(raw["last_observed_at"]),
    ):
        raise _MapError("reversed observation range")
    quarantine_from = _optional_date(raw["quarantine_from"])
    quarantine_to = _optional_date(raw["quarantine_to"])
    if not _ordered(quarantine_from, quarantine_to):
        raise _MapError("reversed quarantine range")
    cik = raw["cik"]
    series_id = raw["series_id"]
    class_id = raw["class_id"]
    if cik is not None and (
        not isinstance(cik, str) or not _digits(cik, 10) or cik == "0000000000"
    ):
        raise _MapError("invalid SEC identity metadata")
    if series_id is not None and (
        cik is None
        or not isinstance(series_id, str)
        or not series_id.startswith("S")
        or not _digits(series_id[1:], 9)
    ):
        raise _MapError("invalid SEC identity metadata")
    if class_id is not None and (
        series_id is None
        or not isinstance(class_id, str)
        or not class_id.startswith("C")
        or not _digits(class_id[1:], 9)
    ):
        raise _MapError("invalid SEC identity metadata")
    rules = raw["rules"]
    if not isinstance(rules, list):
        raise _MapError("invalid rule")
    parsed_rules = tuple(_parse_rule(rule) for rule in rules)
    registry_status = raw["registry_status"]
    if registry_status is not None and registry_status not in VALID_STATUSES:
        raise _MapError("invalid registry status")
    conflict_state = raw["conflict_state"]
    if conflict_state not in VALID_CONFLICTS:
        raise _MapError("invalid conflict state")
    aliases = raw["aliases"]
    if not isinstance(aliases, list):
        raise _MapError("invalid alias")
    return IdentityRecord(
        security_key=UsSecurityKey(security_key_raw),
        symbol=raw["symbol"],
        exchange=raw["exchange"],
        cik=cik,
        series_id=series_id,
        class_id=class_id,
        valid_from=valid_from,
        valid_to=valid_to,
        validity_basis=basis,
        valid_to_basis=valid_to_basis,
        prior_delisted_through=prior_delisted_through,
        grade=grade,
        conflict_state=conflict_state,
        observed_exchange=observed_exchange,
        first_observed_at=raw["first_observed_at"],
        last_observed_at=raw["last_observed_at"],
        quarantine_from=quarantine_from,
        quarantine_to=quarantine_to,
        rules=parsed_rules,
        registry_status=registry_status,
        evidence_urls=tuple(evidence_urls),
        aliases=tuple(_parse_alias(alias) for alias in aliases),
    )


def _parse_map(payload: object) -> IdentityMap:
    if not isinstance(payload, dict) or set(payload) != {
        "schema_version",
        "revision",
        "registry_revision",
        "records",
    }:
        raise _MapError("invalid identity map header")
    if type(payload["schema_version"]) is not int or payload["schema_version"] != 1:
        raise _MapError("invalid identity map header")
    revision = payload["revision"]
    if type(revision) is not int or revision <= 0:
        raise _MapError("invalid identity map header")
    registry_revision = payload["registry_revision"]
    if not isinstance(registry_revision, str) or not registry_revision:
        raise _MapError("invalid identity map header")
    raw_records = payload["records"]
    if not isinstance(raw_records, list) or not raw_records:
        raise _MapError("invalid identity map header")
    records = [_parse_record(raw) for raw in raw_records]
    seen: set[UsSecurityKey] = set()
    claims: dict[tuple[str, str], list[tuple[date | None, date | None, str, int]]] = {}
    for index, record in enumerate(records):
        if record.security_key in seen:
            raise _MapError("duplicate US security key")
        seen.add(record.security_key)
        pairs = [
            (record.symbol, record.exchange, record.effective_lower_bound(), record.valid_to)
        ]
        pairs.extend(
            (alias.symbol, alias.exchange, alias.valid_from, alias.valid_to)
            for alias in record.aliases
        )
        for symbol, exchange, valid_from, valid_to in pairs:
            group = claims.setdefault((symbol, exchange), [])
            for other_from, other_to, other_state, other_index in group:
                if _ordered(valid_from, other_to) and _ordered(other_from, valid_to):
                    if not (
                        index != other_index
                        and record.conflict_state == "overlapping_alias_conflict"
                        and other_state == "overlapping_alias_conflict"
                    ):
                        raise _MapError("overlapping US ticker aliases")
            group.append((valid_from, valid_to, record.conflict_state, index))
    return IdentityMap(revision=revision, records=tuple(records))


def load_identity_map(data_root: Path | str) -> IdentityMap:
    path = Path(data_root) / IDENTITY_DIR / "identity-map.json"
    try:
        raw = path.read_bytes()
    except OSError as exc:
        raise _map_error(f"{path}: {exc}") from exc
    try:
        payload = json.loads(raw)
    except (ValueError, UnicodeDecodeError) as exc:
        raise _map_error(f"{path}: {exc}") from exc
    try:
        return _parse_map(payload)
    except _MapError as exc:
        raise _map_error(f"{path}: {exc}") from exc


def _is_synthetic(record: IdentityRecord) -> bool:
    return bool(record.rules) or record.registry_status == "same_company_synthetic_rows"


def _record_matches(record: IdentityRecord, symbol: str, exchange_hint: str | None) -> bool:
    def exchange_ok(exchange: str) -> bool:
        return exchange_hint is None or exchange_hint == exchange

    if record.symbol == symbol and exchange_ok(record.exchange):
        return True
    return any(
        alias.symbol == symbol and exchange_ok(alias.exchange) for alias in record.aliases
    )


def _active_at_end(record: IdentityRecord, end: date) -> bool:
    lower = record.effective_lower_bound()
    return (lower is None or lower <= end) and (
        record.valid_to is None or record.valid_to >= end
    )


def _provisional(record: IdentityRecord) -> tuple[str, ...]:
    if _is_synthetic(record) or record.grade == "final_proven":
        return ()
    return (WARNING_PROVISIONAL_UNVERIFIED,)


def _resolved(
    record: IdentityRecord,
    symbol: str,
    revision: int,
    effective_start: date,
    effective_end: date,
    warnings: list[str],
    prior_lifecycle_registered: bool,
) -> ResolvedUsCoordinate:
    return ResolvedUsCoordinate(
        record=record,
        requested_symbol=symbol,
        identity_map_revision=revision,
        effective_start=effective_start,
        effective_end=effective_end,
        warnings=tuple(warnings),
        prior_lifecycle_registered=prior_lifecycle_registered,
    )


def resolve_in_map(
    identity_map: IdentityMap,
    symbol: str,
    exchange_hint: str | None,
    start_date: date,
    end_date: date,
) -> ResolvedUsCoordinate:
    """The §3-1 complete eight-case table over an already validated map."""
    if start_date > end_date:
        raise ResolveError("historical_data_unavailable: invalid_date_range")
    normalized = normalize_symbol(symbol)
    if normalized is None:
        raise _unavailable("invalid_symbol")
    candidates = [
        record
        for record in identity_map.records
        if _record_matches(record, normalized, exchange_hint)
    ]
    if not candidates:
        raise _unavailable("no_active_ticker_lifecycle")
    for record in candidates:
        if record.conflict_state != "none":
            raise _unavailable(record.conflict_state)
    spans = [
        (
            record.effective_lower_bound() or date.min,
            record.valid_to or date.max,
            record.security_key,
        )
        for record in candidates
    ]
    for index, left in enumerate(spans):
        for right in spans[index + 1 :]:
            if left[2] == right[2]:
                continue
            low = max(left[0], right[0], start_date)
            high = min(left[1], right[1], end_date)
            if low <= high:
                raise _unavailable("same_symbol_exchange_ambiguous")

    revision = identity_map.revision
    active = next(
        (record for record in candidates if _active_at_end(record, end_date)), None
    )
    if active is not None:
        successor = any(
            record.effective_lower_bound() is not None
            and active.valid_to is not None
            and record.effective_lower_bound() > active.valid_to
            for record in candidates
        )
        closed_history = active.valid_to is not None and successor
        if active.valid_from is None:
            floor_next = active.effective_lower_bound()
            if floor_next is not None:
                if start_date >= floor_next:
                    warnings = (
                        [WARNING_HISTORICAL_LIFECYCLE_SELECTED]
                        if closed_history
                        else list(_provisional(active))
                    )
                    return _resolved(
                        active,
                        normalized,
                        revision,
                        start_date,
                        end_date,
                        warnings,
                        False,
                    )
                warnings = [WARNING_LIFECYCLE_CLIPPED, *_provisional(active)]
                if closed_history:
                    warnings.append(WARNING_HISTORICAL_LIFECYCLE_SELECTED)
                return _resolved(
                    active,
                    normalized,
                    revision,
                    floor_next,
                    end_date,
                    warnings,
                    True,
                )
            if closed_history:
                return _resolved(
                    active,
                    normalized,
                    revision,
                    start_date,
                    end_date,
                    [WARNING_HISTORICAL_LIFECYCLE_SELECTED],
                    False,
                )
            return _resolved(
                active, normalized, revision, start_date, end_date, list(_provisional(active)), False
            )
        if start_date >= active.valid_from:
            if closed_history:
                return _resolved(
                    active,
                    normalized,
                    revision,
                    max(start_date, active.valid_from),
                    end_date,
                    [WARNING_HISTORICAL_LIFECYCLE_SELECTED],
                    False,
                )
            return _resolved(active, normalized, revision, start_date, end_date, [], False)
        prior_registered = any(
            (
                record.effective_lower_bound() is None
                or record.effective_lower_bound() < active.valid_from
            )
            and record.valid_to is not None
            and start_date <= record.valid_to < active.valid_from
            for record in candidates
        )
        warnings = [WARNING_LIFECYCLE_CLIPPED]
        if closed_history:
            warnings.append(WARNING_HISTORICAL_LIFECYCLE_SELECTED)
        return _resolved(
            active,
            normalized,
            revision,
            active.valid_from,
            end_date,
            warnings,
            prior_registered,
        )

    if all(
        record.effective_lower_bound() is not None
        and record.effective_lower_bound() > end_date
        for record in candidates
    ):
        raise _unavailable("prior_ticker_lifecycle_unregistered")
    eligible = [
        record
        for record in candidates
        if record.effective_lower_bound() is None
        or record.effective_lower_bound() <= end_date
    ]
    if not eligible:
        raise _unavailable("no_active_ticker_lifecycle")
    old = max(
        eligible,
        key=lambda record: (
            (record.valid_to is not None, record.valid_to or date.min),
            (
                record.effective_lower_bound() is not None,
                record.effective_lower_bound() or date.min,
            ),
        ),
    )
    if old.valid_to is None:
        raise _unavailable("no_active_ticker_lifecycle")
    effective_start = max(
        start_date, old.effective_lower_bound() or date.min
    )
    if start_date <= old.valid_to:
        warnings = [WARNING_DELISTED_BEFORE_END_DATE, *_provisional(old)]
        return _resolved(
            old, normalized, revision, effective_start, old.valid_to, warnings, False
        )
    raise _unavailable("no_active_ticker_lifecycle")


def resolve_us_coordinate(
    data_root: Path | str,
    symbol: str,
    exchange_hint: str | None,
    start_date: date,
    end_date: date,
) -> ResolvedUsCoordinate:
    if start_date > end_date:
        raise ResolveError("historical_data_unavailable: invalid_date_range")
    identity_map = load_identity_map(data_root)
    return resolve_in_map(identity_map, symbol, exchange_hint, start_date, end_date)


def _period_bucket(period: str, day: date) -> tuple[date, date]:
    if period == "W":
        monday = day - timedelta(days=day.weekday())
        return monday, monday + timedelta(days=6)
    if period == "M":
        first = day.replace(day=1)
        if day.month == 12:
            next_first = date(day.year + 1, 1, 1)
        else:
            next_first = date(day.year, day.month + 1, 1)
        return first, next_first - timedelta(days=1)
    if period == "Y":
        return date(day.year, 1, 1), date(day.year, 12, 31)
    return day, day


def _rule_matches(record: IdentityRecord, bar) -> bool:
    flat = any(rule["kind"] == "flat_ohlc_zero_volume" for rule in record.rules)
    return (
        flat
        and bar.volume == 0.0
        and bar.open == bar.high
        and bar.high == bar.low
        and bar.low == bar.close
    )


@lru_cache(maxsize=4)
def _calendar_entries(path: str, mtime_ns: int, size: int) -> tuple[tuple[str, str, str, str], ...]:
    del mtime_ns, size
    try:
        payload = json.loads(Path(path).read_bytes())
    except (OSError, ValueError) as exc:
        raise _data_error(f"market calendar unavailable: {path}: {exc}") from exc
    entries = payload.get("entries") if isinstance(payload, dict) else None
    if not isinstance(entries, list):
        raise _data_error(f"market calendar unavailable: {path}")
    return tuple(
        (entry.get("market"), entry.get("venue"), entry.get("date"), entry.get("state"))
        for entry in entries
        if isinstance(entry, dict)
    )


def _market_calendar(data_root: Path | str) -> tuple[tuple[str, str, str, str], ...]:
    path = Path(data_root) / "shared" / "market-calendar" / "market-ledger.json"
    try:
        metadata = path.stat()
    except OSError as exc:
        raise _data_error(f"market calendar unavailable: {path}: {exc}") from exc
    return _calendar_entries(str(path), metadata.st_mtime_ns, metadata.st_size)


def _nontrading_label(data_root: Path | str, record: IdentityRecord, day: date) -> bool | None:
    for rule in record.rules:
        if rule["kind"] != "non_trading_period_label":
            continue
        if day in rule["known_closed_dates"] or day.weekday() >= 5:
            return True
        label = day.strftime("%Y%m%d")
        axis = [entry for entry in _market_calendar(data_root) if entry[0] == "us" and entry[1] == "regular"]
        found = next((entry for entry in axis if entry[2] == label), None)
        if found is not None:
            if found[3] == "confirmed_closed":
                return True
            if found[3] == "confirmed_open":
                return False
            raise _data_error(f"ticker identity label calendar unverified: {label}")
        dates = [entry[2] for entry in axis]
        if dates and label < min(dates):
            return False
        raise _data_error(f"ticker identity label calendar absent: {label}")
    return None


def classify_row_for_record(
    data_root: Path | str,
    record: IdentityRecord,
    period: str,
    bar,
) -> str | None:
    """Write and read share this attribution; ``None`` keeps the row.

    Minute bars arrive with the ET wall clock from the store, daily and W/M/Y
    bars with the UTC label, so ``bar.time.date()`` is the contract date.
    """
    if record.conflict_state != "none":
        return QUARANTINE_CONFLICT_PENDING
    moment = bar.time
    if not isinstance(moment, datetime):
        return QUARANTINE_OUTSIDE_PROVEN_LIFECYCLE
    day = moment.date()
    bucket_start, bucket_end = _period_bucket(period, day)
    period_bar = period in PERIOD_BARS

    if _is_synthetic(record):
        inside = (
            record.quarantine_from is not None
            and day >= record.quarantine_from
            and record.quarantine_to is not None
            and day <= record.quarantine_to
        )
        if not inside:
            return None
        if _rule_matches(record, bar):
            return QUARANTINE_SYNTHETIC_FLAT_ZERO_VOLUME
        if period_bar and _nontrading_label(data_root, record, day) is True:
            return QUARANTINE_SYNTHETIC_NON_TRADING_PERIOD_LABEL
        return None

    lower = record.effective_lower_bound()
    if lower is not None:
        if period_bar:
            if bucket_end < lower:
                return (
                    QUARANTINE_PRIOR_LIFECYCLE_UNREGISTERED
                    if record.valid_to is None
                    else QUARANTINE_OUTSIDE_PROVEN_LIFECYCLE
                )
            if bucket_start < lower <= bucket_end:
                return QUARANTINE_BOUNDARY_STRADDLING_PERIOD_BAR
        elif day < lower:
            return (
                QUARANTINE_PRIOR_LIFECYCLE_UNREGISTERED
                if record.valid_to is None
                else QUARANTINE_OUTSIDE_PROVEN_LIFECYCLE
            )
    if record.valid_to is not None:
        if period_bar:
            if bucket_start > record.valid_to:
                return QUARANTINE_POST_DELISTING_GAP
            if bucket_start <= record.valid_to < bucket_end:
                return QUARANTINE_BOUNDARY_STRADDLING_PERIOD_BAR
        elif day > record.valid_to:
            return QUARANTINE_POST_DELISTING_GAP
    return None


_identity_warnings: ContextVar[list[str] | None] = ContextVar(
    "lean_us_identity_warnings", default=None
)


@contextmanager
def collect_identity_warnings():
    """Collect resolved US identity warning codes for the current request only."""
    sink: list[str] = []
    token = _identity_warnings.set(sink)
    try:
        yield sink
    finally:
        _identity_warnings.reset(token)


def record_identity_warnings(warnings: tuple[str, ...] | list[str]) -> None:
    sink = _identity_warnings.get()
    if sink is None:
        return
    for code in warnings:
        if code not in sink:
            sink.append(code)
