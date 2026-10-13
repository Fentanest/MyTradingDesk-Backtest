from __future__ import annotations

from pathlib import Path


TESTS_DIR = Path(__file__).resolve().parent

DOCUMENT_REQUIRED_SMOKE_IDS = {
    "bb_volume_breakout_3m",
    "opening_range_reclaim_3m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
}

SMOKE_ANCHOR_TEST_FILES = {
    "document_core": TESTS_DIR / "test_intraday_document_core_coverage.py",
    "recommended_bundle": TESTS_DIR / "test_intraday_document_recommended_bundle_coverage.py",
    "smoke_end_to_end": TESTS_DIR / "test_intraday_document_smoke_set_end_to_end.py",
    "smoke_manifest": TESTS_DIR / "test_intraday_document_smoke_manifest_coverage.py",
}


def test_document_required_smoke_bundle_is_anchored_across_document_regression_tests() -> None:
    failures: list[str] = []

    for anchor_name, path in SMOKE_ANCHOR_TEST_FILES.items():
        if not path.exists():
            failures.append(f"missing smoke anchor test file: {anchor_name} -> {path.name}")
            continue
        text = path.read_text(encoding="utf-8")
        for strategy_id in sorted(DOCUMENT_REQUIRED_SMOKE_IDS):
            if strategy_id not in text:
                failures.append(
                    f"{anchor_name}: missing document required smoke strategy {strategy_id}"
                )

    assert not failures, "\n".join(failures)
