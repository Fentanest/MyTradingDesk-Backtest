"""Cross-language boundary for the approved index evidence ledger.

Conclusion: the Go KIS handler and Rust LS handler must expose the same 27
logical (symbol, period, date) keys. SOXX is still a ledger key, but the KIS
side must settle it locally as provider_no_data. A separate partial allowlist or
an empty/guessed KIS symbol was rejected because either would let the two
evidence halves investigate different rows.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
GO_HANDLER = (
    ROOT / "apps/open-trading-api/api-gateway-go/handlers/candle_ingestion.go"
)
RUST_HANDLER = (
    ROOT / "apps/open-trading-api/core-engine-rust/src/candle_ingestion.rs"
)


def _go_logical_keys(source: str) -> set[tuple[str, str, str]]:
    body = source.split("var overseasIndexEvidenceTuples", 1)[1].split("\n}\n", 1)[0]
    return {
        tuple(match.split(":"))  # type: ignore[misc]
        for match in re.findall(
            r'^\s*"([^\"]+:[DWM]:\d{8})"\s*:', body, re.MULTILINE
        )
    }


def _rust_logical_keys(source: str) -> set[tuple[str, str, str]]:
    body = source.split("fn approved_index_us_evidence_group", 1)[1].split(
        "fn evidence_num", 1
    )[0]
    groups = re.findall(
        r'\("([^\"]+)",\s*"([DWM])"\)\s*=>\s*Some\(\(\s*"[^\"]+",\s*&\[(.*?)\]\s*,?\s*\)\)',
        body,
        re.DOTALL,
    )
    return {
        (symbol, period, target)
        for symbol, period, targets in groups
        for target in re.findall(r'"(\d{8})"', targets)
    }


def test_go_and_rust_index_evidence_logical_keys_are_the_same_exact_27():
    go_source = GO_HANDLER.read_text(encoding="utf-8")
    rust_source = RUST_HANDLER.read_text(encoding="utf-8")
    go_keys = _go_logical_keys(go_source)
    rust_keys = _rust_logical_keys(rust_source)

    assert len(go_keys) == 27
    assert rust_keys == go_keys
    assert ("soxx", "D", "20130415") in go_keys
    assert {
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
    } <= go_keys


def test_soxx_kis_disposition_is_local_and_has_no_symbol_mapping():
    source = GO_HANDLER.read_text(encoding="utf-8")
    entry = re.search(
        r'^\s*"soxx:D:20130415"\s*:\s*\{([^\n]+)\}', source, re.MULTILINE
    )

    assert entry is not None
    assert "Disposition: evidenceProviderNoData" in entry.group(1)
    assert "KISSymbol" not in entry.group(1)
    assert "tuple.Disposition == evidenceProviderNoData" in source
    assert source.index("tuple.Disposition == evidenceProviderNoData") < source.index(
        "d.KIS == nil"
    )
