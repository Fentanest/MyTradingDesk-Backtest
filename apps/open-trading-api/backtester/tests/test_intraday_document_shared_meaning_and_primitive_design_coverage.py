from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TESTS_DIR = Path(__file__).resolve().parent

SECTION_54_DOCUMENT_ANCHORS = {
    "test_intraday_document_smoke_set_end_to_end.py",
    "test_intraday_timeframe_consistency.py",
    "test_intraday_template_metadata_coverage.py",
}
SECTION_54_SOURCE_EXPECTATIONS = {
    "test_intraday_document_smoke_set_end_to_end.py": {
        "executed summary backtest missing document smoke strategy",
        "executed summary watch-bot missing document smoke strategy",
    },
    "test_intraday_timeframe_consistency.py": {
        "unsupported experimental signal timeframes",
        "matrix timeframes",
    },
    "test_intraday_template_metadata_coverage.py": {
        "watch_bot.time_window is required",
        "watch_bot.execution_costs is required",
    },
}
SECTION_6_DOCUMENT_ANCHORS = {
    "test_intraday_document_primitive_plan_coverage.py",
    "test_intraday_document_missing_feature_gap_coverage.py",
}
SECTION_6_SOURCE_EXPECTATIONS = {
    "test_intraday_document_primitive_plan_coverage.py": {
        "volume_ratio",
        "opening_range",
        "adaptive_exit",
        "supercycle_regime",
    },
    "test_intraday_document_missing_feature_gap_coverage.py": {
        "4.2_opening_range_and_time_window",
        "4.4_exit_override_and_regime_switch",
        "4.5_mtf_filter",
    },
}


def test_document_sections_54_and_6_remain_mapped_to_shared_meaning_and_primitive_proof_anchors() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    for anchor in sorted(SECTION_54_DOCUMENT_ANCHORS):
        if anchor not in document_text:
            failures.append(f"document section 5.4 missing proof anchor: {anchor}")

    for file_name, expected_strings in SECTION_54_SOURCE_EXPECTATIONS.items():
        path = TESTS_DIR / file_name
        source = path.read_text(encoding="utf-8")
        for expected in sorted(expected_strings):
            if expected not in source:
                failures.append(f"{file_name}: missing shared-meaning proof token: {expected}")

    for anchor in sorted(SECTION_6_DOCUMENT_ANCHORS):
        if anchor not in document_text:
            failures.append(f"document section 6 missing proof anchor: {anchor}")

    for file_name, expected_strings in SECTION_6_SOURCE_EXPECTATIONS.items():
        path = TESTS_DIR / file_name
        source = path.read_text(encoding="utf-8")
        for expected in sorted(expected_strings):
            if expected not in source:
                failures.append(f"{file_name}: missing primitive-design proof token: {expected}")

    assert not failures, "\n".join(failures)
