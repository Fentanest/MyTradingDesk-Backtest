from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TESTS_DIR = Path(__file__).resolve().parent

SECTION_52_REQUIREMENT_TEXTS = {
    "기존 `entry/exit/risk` 구조를 최대한 유지한다.",
    "새 필드는 optional로 추가한다.",
    "기존 전략 문서는 수정 없이 계속 동작해야 한다.",
}
SECTION_52_DOCUMENT_ANCHORS = {
    "test_intraday_document_builder_yaml_coverage.py",
    "extended_risk_round_trip",
    "preset_yaml_validation",
}
SECTION_53_DOCUMENT_ANCHORS = {
    "test_intraday_document_watchbot_execution_coverage.py",
    "completed bar only evaluation",
    "no duplicate same-bar order",
}


def test_document_sections_52_and_53_remain_mapped_to_proof_anchors() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    builder_yaml_test = (
        TESTS_DIR / "test_intraday_document_builder_yaml_coverage.py"
    ).read_text(encoding="utf-8")
    watchbot_execution_test = (
        TESTS_DIR / "test_intraday_document_watchbot_execution_coverage.py"
    ).read_text(encoding="utf-8")
    failures: list[str] = []

    for text in sorted(SECTION_52_REQUIREMENT_TEXTS):
        if text not in document_text:
            failures.append(f"document section 5.2 missing requirement text: {text}")

    for anchor in sorted(SECTION_52_DOCUMENT_ANCHORS):
        if anchor not in document_text:
            failures.append(f"document section 5.2 missing proof anchor: {anchor}")
        if anchor not in builder_yaml_test and anchor != "test_intraday_document_builder_yaml_coverage.py":
            failures.append(f"builder/yaml proof source missing anchor token: {anchor}")

    for anchor in sorted(SECTION_53_DOCUMENT_ANCHORS):
        if anchor not in document_text:
            failures.append(f"document section 5.3 missing proof anchor: {anchor}")
        if anchor not in watchbot_execution_test and anchor != "test_intraday_document_watchbot_execution_coverage.py":
            failures.append(f"watch-bot execution proof source missing anchor token: {anchor}")

    assert not failures, "\n".join(failures)
