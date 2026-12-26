#!/usr/bin/env python3
"""Classify the exact 27 approved t3518 V1a/BL-3 rows.

The tool consumes only the five bounded LS evidence walks and the matching KIS
handler results. Multiple strict batches for one logical group are joined by
their exact target dates. It compares the original quarantine candle, current
LS raw row, legacy parser result, fixed parser result, and independent KIS OHLC.
W rows are matched to KIS's documented response shape by the containing week
because KIS labels a weekly bar with its first trading day while LS labels the
same bar with its final trading day.

Conclusion: a repair contract is emitted only for classification (a), and only
when the current LS raw parse still reproduces the quarantined candle and the
KIS row is internally valid. Guessing across a missing row, changed raw source,
or invalid independent row was rejected; those cases remain (d). SOXX is read
from the LS half but its KIS half is the explicit non-sending provider_no_data
result, so its open violation cannot become (c).
"""

from __future__ import annotations
import sys

import argparse
import datetime as dt
import hashlib
import json
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.utils import atomic_write_json  # noqa: E402

from typing import Any

ROOT = Path(__file__).resolve().parents[1]
OPERATIONS = ROOT / "data/operations"
QUARANTINE = ROOT / "data/candle-store/equity/_quarantine/rejected-writes"

GROUPS = {
    ("spx", "D"): (
        "SPI@SPX",
        ("1788271359162723230-0-index_us-us-D-SPI-SPX.json",),
        "v1a-ls-spx-d-20260903.json",
    ),
    ("nasdaq", "D"): (
        "NAS@IXIC",
        (
            "1788271372264404836-1-index_us-us-D-NAS-IXIC.json",
            "1788409109425064742-1-index_us-us-D-NAS-IXIC.json",
        ),
        "bl3-ls-nasdaq-d-20260903.json",
    ),
    ("nasdaq", "W"): (
        "NAS@IXIC",
        ("1788271374523826505-2-index_us-us-W-NAS-IXIC.json",),
        "v1a-ls-nasdaq-w-20260903.json",
    ),
    ("dji", "D"): (
        "DJI@DJI",
        ("1788271388791610068-3-index_us-us-D-DJI-DJI.json",),
        "v1a-ls-dji-d-20260903.json",
    ),
    ("soxx", "D"): (
        "USI@SOXX",
        ("1788410284620918784-5-index_us-us-D-USI-SOXX.json",),
        "bl3-ls-soxx-d-20260903.json",
    ),
}

BL3_TARGETS = {
    ("nasdaq", "D", target)
    for target in (
        "20121101",
        "20130102",
        "20130205",
        "20130225",
        "20130619",
        "20130819",
        "20140124",
        "20140326",
        "20140506",
    )
} | {("soxx", "D", "20130415")}

PRICE_KEYS = ("open", "high", "low", "close")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("--operations", type=Path, default=OPERATIONS)
    parser.add_argument("--quarantine", type=Path, default=QUARANTINE)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--contract", type=Path, required=True)
    return parser.parse_args()


def load(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def atomic_json(path: Path, payload: object) -> None:
    atomic_write_json(path, payload, indent=2, ensure_ascii=False, newline="\n")



def date_from_ts(timestamp: int) -> str:
    return dt.datetime.fromtimestamp(timestamp, tz=dt.timezone.utc).strftime("%Y%m%d")


def kis_ohlcv(row: dict[str, Any]) -> dict[str, float]:
    return {
        "open": float(row["ovrs_nmix_oprc"]),
        "high": float(row["ovrs_nmix_hgpr"]),
        "low": float(row["ovrs_nmix_lwpr"]),
        "close": float(row["ovrs_nmix_prpr"]),
        "volume": float(row.get("acml_vol", 0) or 0),
    }


def valid_ohlc(row: dict[str, float]) -> bool:
    return (
        min(row[key] for key in PRICE_KEYS) > 0
        and row["low"] <= min(row["open"], row["close"])
        and max(row["open"], row["close"]) <= row["high"]
        and row["volume"] >= 0
    )


def same_prices(left: dict[str, Any], right: dict[str, Any], places: int) -> bool:
    return all(round(float(left[key]), places) == round(float(right[key]), places) for key in PRICE_KEYS)


def find_kis_row(rows: list[dict[str, Any]], period: str, target: str) -> dict[str, Any] | None:
    if period == "D":
        return next((row for row in rows if row.get("stck_bsop_date") == target), None)
    target_date = dt.date.fromisoformat(f"{target[:4]}-{target[4:6]}-{target[6:8]}")
    for row in rows:
        value = row["stck_bsop_date"]
        row_date = dt.date.fromisoformat(f"{value[:4]}-{value[4:6]}-{value[6:8]}")
        if 0 <= (target_date - row_date).days <= 6:
            return row
    return None


def raw_hash(raw: dict[str, Any]) -> str:
    encoded = json.dumps(raw, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(encoded).hexdigest()


def kis_evidence_path(
    operations: Path, logical: str, period: str, target: str
) -> Path:
    prefix = "bl3" if (logical, period, target) in BL3_TARGETS else "v1a"
    return operations / f"{prefix}-kis-{logical}-{period}-{target}-20260903.json"


def classify(args: argparse.Namespace) -> tuple[dict[str, Any], dict[str, Any]]:
    records: list[dict[str, Any]] = []
    repairs: list[dict[str, Any]] = []
    close_deltas: list[tuple[str, float, float]] = []
    open_violations: list[str] = []

    for (logical, period), (ls_symbol, quarantine_names, ls_evidence_name) in GROUPS.items():
        original_by_date: dict[str, dict[str, Any]] = {}
        quarantine_by_date: dict[str, str] = {}
        for quarantine_name in quarantine_names:
            original = load(args.quarantine / quarantine_name)
            for item in original["violations"]:
                target = date_from_ts(int(item["row"]["ts"]))
                if target in original_by_date:
                    raise RuntimeError(f"duplicate quarantine target: {logical}/{period}/{target}")
                original_by_date[target] = item
                quarantine_by_date[target] = quarantine_name
        ls_payload = load(args.operations / ls_evidence_name)
        for evidence in ls_payload["evidence"]:
            target = evidence["target_date"]
            original_violation = original_by_date[target]
            original_row = original_violation["row"]
            fixed = evidence.get("fixed_parser")
            legacy = evidence.get("legacy_parser")
            raw = evidence.get("raw")
            kis_payload = load(kis_evidence_path(args.operations, logical, period, target))
            provider_no_data = kis_payload.get("disposition") == "provider_no_data"
            kis_response = kis_payload.get("response") or {}
            kis_row = find_kis_row(kis_response.get("output2", []), period, target)
            legacy_reproduced = (
                bool(legacy)
                and same_prices(original_row, legacy, 8)
                and int(original_row["ts"]) == int(legacy["ts"])
                and float(original_row["volume"]) == float(legacy["volume"])
            )
            fixed_reproduced = (
                bool(fixed)
                and same_prices(original_row, fixed, 8)
                and int(original_row["ts"]) == int(fixed["ts"])
                and float(original_row["volume"]) == float(fixed["volume"])
            )
            live_reproduced = legacy_reproduced or fixed_reproduced
            fixed_valid = bool(fixed) and valid_ohlc(fixed)
            legacy_valid = bool(legacy) and valid_ohlc(legacy)
            kis_values = kis_ohlcv(kis_row) if kis_row else None
            kis_valid = bool(kis_values) and valid_ohlc(kis_values)
            kis_same = bool(kis_values and fixed) and same_prices(kis_values, fixed, 2)
            fixed_open_valid = bool(fixed) and (
                float(fixed["low"]) <= float(fixed["open"]) <= float(fixed["high"])
            )
            fixed_close_invalid = bool(fixed) and not (
                float(fixed["low"]) <= float(fixed["close"]) <= float(fixed["high"])
            )

            if provider_no_data:
                classification = "d"
                reason = "KIS handler settled the approved tuple as provider_no_data without sending"
            elif not raw or not fixed or not live_reproduced:
                classification = "d"
                reason = "current LS target/raw is missing or no longer reproduces quarantine"
            elif not kis_row:
                classification = "d"
                reason = "independent KIS response does not contain the exact target date"
            elif legacy_valid and not fixed_valid:
                classification = "b"
                reason = "LS raw OHLC is valid but parser conversion made it invalid"
            elif not fixed_valid and kis_valid:
                classification = "a"
                reason = "current LS raw reproduces invalid OHLC; independent KIS OHLC is valid"
            elif (
                not fixed_valid
                and not kis_valid
                and kis_same
                and fixed_open_valid
                and fixed_close_invalid
            ):
                classification = "c"
                reason = "independent KIS reproduces the same close-only range departure"
            else:
                classification = "d"
                reason = "provider comparison does not satisfy a/b/c proof conditions"

            close_delta = 0.0
            if fixed:
                close_delta = max(
                    float(fixed["low"]) - float(fixed["close"]),
                    float(fixed["close"]) - float(fixed["high"]),
                    0.0,
                )
                open_invalid = not (
                    float(fixed["low"]) <= float(fixed["open"]) <= float(fixed["high"])
                )
                if open_invalid:
                    open_violations.append(target)
                elif close_delta > 0:
                    relative = close_delta / float(fixed["close"])
                    close_deltas.append((target, close_delta, relative))

            record = {
                "logical_symbol": logical,
                "ls_symbol": ls_symbol,
                "timeframe": period,
                "target_date": target,
                "classification": classification,
                "reason": reason,
                "disposition": {
                    "a": "replace_exact_row_with_kis",
                    "b": "repair_parser_and_reingest_ls",
                    "c": "accept_only_under_context_epsilon_contract",
                    "d": "provider_no_data_or_user_decision",
                }[classification],
                "quarantine": {
                    "file": quarantine_by_date[target],
                    "kind": original_violation["kind"],
                    "row": original_row,
                },
                "ls": {
                    "raw": raw,
                    "raw_sha256": raw_hash(raw) if raw else None,
                    "legacy_parser": legacy,
                    "fixed_parser": fixed,
                    "live_reproduced_quarantine": live_reproduced,
                    "reproduction_parser": (
                        "legacy" if legacy_reproduced else "fixed" if fixed_reproduced else None
                    ),
                },
                "kis": {
                    "request": kis_payload["request"],
                    "disposition": kis_payload.get("disposition"),
                    "rt_cd": kis_response.get("rt_cd"),
                    "msg_cd": kis_response.get("msg_cd"),
                    "returned_range": [
                        (kis_response.get("output2") or [{}])[-1].get("stck_bsop_date"),
                        (kis_response.get("output2") or [{}])[0].get("stck_bsop_date"),
                    ],
                    "target_present": kis_row is not None,
                    "row_date": kis_row.get("stck_bsop_date") if kis_row else None,
                    "weekly_label": "first_trading_day_of_containing_week" if period == "W" else "exact_date",
                    "row": kis_row,
                    "normalized_ohlcv": kis_values,
                    "valid_ohlc": kis_valid,
                },
                "close_departure_points": round(close_delta, 10),
            }
            records.append(record)
            if classification == "a":
                assert raw and fixed and kis_values
                evidence_prefix = (
                    "bl3" if (logical, period, target) in BL3_TARGETS else "v1a"
                )
                repairs.append(
                    {
                        "evidence_id": f"{evidence_prefix}-{ls_symbol}-{period}-{target}",
                        "asset": "index_us",
                        "source": "ls:t3518",
                        "kind": "S",
                        "symbol": ls_symbol,
                        "timeframe": period,
                        "target_date": target,
                        "timestamp": int(fixed["ts"]),
                        "classification": "a_ls_source_contamination",
                        "ls_raw_sha256": raw_hash(raw),
                        "ls_raw": raw,
                        "ls_raw_ohlcv": {
                            "open": raw.get("open"),
                            "high": raw.get("high"),
                            "low": raw.get("low"),
                            "close": raw.get("price"),
                            "volume": raw.get("volume"),
                        },
                        "kis_row_date": kis_row["stck_bsop_date"],
                        "replacement": kis_values,
                    }
                )

    counts = {key: sum(row["classification"] == key for row in records) for key in "abcd"}
    # `delta > max(0.05, close*0.0005)` is equivalent to exceeding both the
    # absolute floor and the relative ceiling; no date lookup is needed (some D
    # and W targets intentionally share the same calendar label).
    over_cap = [
        target
        for target, delta, relative in close_deltas
        if delta > 0.05 and relative > 0.0005
    ]
    report = {
        "schema_version": 1,
        "operation": "V1a/BL-3 t3518 27-row provider classification",
        "recorded_at": dt.datetime.now(tz=dt.timezone.utc).isoformat(),
        "official_symbol_evidence": {
            "master_url": "https://new.real.download.dws.co.kr/common/master/frgn_code.mst.zip",
            "master_zip_sha256": "562ed944f29261cf133ae2e732d418eb1cffb2d7198c9fad746f2c31a3594bd5",
            "SPX": "official frgn_code.mst line 65: S&P 500 INDEX",
            "COMP": "official frgn_code.mst line 47: NASDAQ Composite",
            ".DJI": "KIS v1_해외주식-012; docs/broker-apis/kis-open-trading-api-original-structure-and-functional-spec-ko.md §11",
            "SOXX": "no verified official KIS symbol; non-sending provider_no_data",
        },
        "comparison_precision_decimal_places": 2,
        "classification_counts": counts,
        "epsilon_contract": {
            "scope": "asset=index_us,source=ls:t3518,kind=S,timeframe=D|W|M,close_only,independent_kis_evidence",
            "absolute_floor_points": 0.05,
            "relative_fraction": 0.0005,
            "formula": "abs(departure) <= max(0.05, close*0.0005)",
            "measured_close_only_rows": len(close_deltas),
            "measured_min_points": min(delta for _, delta, _ in close_deltas),
            "measured_max_points": max(delta for _, delta, _ in close_deltas),
            "measured_min_relative": min(relative for _, _, relative in close_deltas),
            "measured_max_relative": max(relative for _, _, relative in close_deltas),
            "measured_over_cap_dates": over_cap,
            "open_violation_dates_excluded": open_violations,
        },
        "records": records,
    }
    contract = {
        "schema_version": 1,
        "owner": "V1a/BL-3 classified provider repair",
        "policy": {
            "apply_only_when_ls_raw_sha256_matches": True,
            "replacement_source": "KIS FHKST03030100",
            "classification": "a_ls_source_contamination",
            "unlisted_rows": "strict_integrity_validation",
        },
        "repairs": repairs,
    }
    if len(records) != 27 or sum(counts.values()) != 27:
        raise RuntimeError(f"classification scope changed: records={len(records)} counts={counts}")
    return report, contract


def main() -> int:
    args = parse_args()
    report, contract = classify(args)
    atomic_json(args.report, report)
    atomic_json(args.contract, contract)
    print(json.dumps({
        "records": len(report["records"]),
        "classifications": report["classification_counts"],
        "repairs": len(contract["repairs"]),
        "epsilon": report["epsilon_contract"],
    }, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
