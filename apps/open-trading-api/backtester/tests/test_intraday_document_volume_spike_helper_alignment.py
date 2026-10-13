from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = REPO_ROOT / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
CONSTANTS_PATH = REPO_ROOT / "apps/open-trading-api/strategy_builder/frontend/src/lib/builder/constants.ts"
INDICATORS_PATH = REPO_ROOT / "apps/open-trading-api/core-engine-rust/src/indicators.rs"
DSL_PATH = REPO_ROOT / "apps/open-trading-api/core-engine-rust/src/dsl.rs"
STRATEGY_PATH = REPO_ROOT / "apps/open-trading-api/core-engine-rust/src/indicator_map.rs"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_volume_spike_helper_alignment() -> None:
    doc_text = _read(DOC_PATH)
    constants_text = _read(CONSTANTS_PATH)
    indicators_text = _read(INDICATORS_PATH)
    dsl_text = _read(DSL_PATH)
    strategy_text = _read(STRATEGY_PATH)

    assert "### C. `volume_spike`" in doc_text
    assert "Builder에서도 `volume_spike`를 직접 노출하고 있고" in doc_text
    assert "`strategy_builder/frontend/src/lib/builder/constants.ts`" in doc_text
    assert "`core-engine-rust/src/indicators.rs`" in doc_text
    assert "`core-engine-rust/src/dsl.rs`" in doc_text
    assert "`core-engine-rust/src/strategy.rs`" in doc_text
    assert "`test_intraday_document_volume_spike_helper_alignment.py`" in doc_text

    assert 'id: "volume_spike"' in constants_text
    assert 'nameKo: "거래량 스파이크"' in constants_text

    assert (
        "pub fn volume_spike(volume: &[f64], period: usize, threshold_ratio: f64) -> Vec<f64>"
        in indicators_text
    )
    assert '"volume_spike" => indicators::volume_spike(&volume, p(0), pf(1)),' in dsl_text
    assert '"volume_spike" => ResolvedIndicator::new(' in strategy_text
    assert 'param(params, "threshold_ratio", 2.0)' in strategy_text
