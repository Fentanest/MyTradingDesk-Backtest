"""N14-R2 cohort promotion seam: removed in P1 (2026-10-22).

The operator-only promotion/reduction gate in minute_cohort.rs had no runtime
caller (program reachability list, P1) and was deleted. The runtime still reads
and resolves existing immutable manifests; this test keeps the seam from
returning as a runtime caller.
"""

from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
COHORT_SOURCE = "apps/open-trading-api/core-engine-rust/src/us_candle_store/minute_cohort.rs"


def test_n14_r2_promotion_seam_is_absent_and_has_no_runtime_caller() -> None:
    source_path = ROOT / COHORT_SOURCE
    source = source_path.read_text(encoding="utf-8")
    for removed in ("struct PromotionGateInput", "struct StageReductionApproval", "fn check_promotion(", "fn check_reduction(", "pub(crate) fn create("):
        assert removed not in source, removed
    assert "pub(crate) fn resolve(" in source
    assert "pub(crate) fn load(" in source
    runtime = ROOT / "apps/open-trading-api/core-engine-rust/src"
    callers = [
        path.relative_to(ROOT).as_posix()
        for path in runtime.rglob("*.rs")
        if "minute_cohort::create(" in path.read_text(encoding="utf-8")
    ]
    assert callers == [], callers
