"""N14-R2 owner and runtime boundary for the explicit cohort promotion input."""

from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
PROMOTION_INPUT_OWNER = {
    "apps/open-trading-api/core-engine-rust/src/us_candle_store/minute_cohort.rs":
        "N14-R2 operator measurement and immutable manifest owner (Codx)",
}


def test_n14_r2_promotion_input_has_one_owner_and_no_runtime_caller() -> None:
    assert len(PROMOTION_INPUT_OWNER) == 1
    source_path = ROOT / next(iter(PROMOTION_INPUT_OWNER))
    source = source_path.read_text(encoding="utf-8")
    assert "struct PromotionGateInput" in source
    assert "struct StageReductionApproval" in source
    assert "fn check_promotion(" in source
    assert "fn check_reduction(" in source
    assert "check_promotion(" in source[source.index("pub(crate) fn create("):]
    create = source[source.index("pub(crate) fn create("):source.index("#[cfg(test)]")]
    assert "stage_rank(stage) < stage_rank(&previous.stage)" in create
    assert "check_reduction(" in create
    assert "approval.current_manifest_ref != current_ref" in source
    assert "approval.reason.trim().is_empty()" in source
    runtime = ROOT / "apps/open-trading-api/core-engine-rust/src"
    callers = [
        path.relative_to(ROOT).as_posix()
        for path in runtime.rglob("*.rs")
        if path != source_path
        and "minute_cohort::create(" in path.read_text(encoding="utf-8")
    ]
    assert callers == [], callers
