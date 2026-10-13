from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
RECOMMENDED_TRACEABILITY_GUARD = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/tests/test_intraday_document_recommended_bundle_traceability.py"
)
ROOT_TO_HIGHER_TF_GUARD = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/tests/test_intraday_document_representative_root_to_higher_tf_mapping.py"
)
HIGHER_TF_TRACEABILITY_GUARD = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/tests/test_intraday_document_higher_tf_anchor_traceability.py"
)

RECOMMENDED_ROOT_TO_HIGHER_TF = {
    "bb_volume_breakout_3m": "higher_tf_bb_volume_breakout_3m",
    "opening_range_reclaim_3m": "higher_tf_orb_reclaim_3m",
    "ma20_stoch_pullback_15m": "higher_tf_ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m": "higher_tf_orb_supercycle_trail_15m",
}


def test_document_recommended_bundle_presets_trace_to_higher_tf_representatives() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    recommended_guard_text = RECOMMENDED_TRACEABILITY_GUARD.read_text(encoding="utf-8")
    mapping_guard_text = ROOT_TO_HIGHER_TF_GUARD.read_text(encoding="utf-8")
    higher_tf_guard_text = HIGHER_TF_TRACEABILITY_GUARD.read_text(encoding="utf-8")
    failures: list[str] = []

    if "## 14. 최종 권장 구현 묶음" not in document_text:
        failures.append("document missing section 14 heading")
    if "### 13.4 상위 타임프레임 필터는 독립 전략 2회 계산 방식보다 indicator 참조형이 낫다" not in document_text:
        failures.append("document missing section 13.4 heading")

    for root_id, higher_tf_id in sorted(RECOMMENDED_ROOT_TO_HIGHER_TF.items()):
        if root_id not in document_text:
            failures.append(f"document missing recommended root preset id: {root_id}")
        if higher_tf_id not in document_text:
            failures.append(f"document missing mapped higher_tf preset id: {higher_tf_id}")
        if root_id not in recommended_guard_text:
            failures.append(f"recommended bundle traceability guard missing root preset id: {root_id}")
        if root_id not in mapping_guard_text:
            failures.append(f"root-to-higher_tf mapping guard missing root preset id: {root_id}")
        if higher_tf_id not in mapping_guard_text:
            failures.append(f"root-to-higher_tf mapping guard missing higher_tf preset id: {higher_tf_id}")
        if higher_tf_id not in higher_tf_guard_text:
            failures.append(f"higher_tf traceability guard missing higher_tf preset id: {higher_tf_id}")

    assert not failures, "\n".join(failures)
