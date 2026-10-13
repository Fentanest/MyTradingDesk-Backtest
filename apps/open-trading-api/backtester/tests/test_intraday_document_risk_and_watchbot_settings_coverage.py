from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
OPEN_TRADING_API_ROOT = REPO_ROOT / "apps" / "open-trading-api"

PARSER_PATH = OPEN_TRADING_API_ROOT / "core-engine-rust" / "src" / "parser.rs"
BUILDER_TYPES_PATH = OPEN_TRADING_API_ROOT / "strategy_builder" / "frontend" / "src" / "types" / "builder.ts"

DOCUMENT_SECTION_33_RISK_FIELDS = {
    "stop_loss",
    "take_profit",
    "trailing_stop",
}


def test_document_section_33_risk_fields_exist_in_parser_and_builder_types() -> None:
    parser_text = PARSER_PATH.read_text(encoding="utf-8")
    builder_types_text = BUILDER_TYPES_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    for field_name in sorted(DOCUMENT_SECTION_33_RISK_FIELDS):
        if field_name not in parser_text:
            failures.append(f"parser.rs missing risk field {field_name}")
        if field_name not in builder_types_text:
            failures.append(f"builder.ts missing risk field {field_name}")

    assert not failures, "\n".join(failures)
