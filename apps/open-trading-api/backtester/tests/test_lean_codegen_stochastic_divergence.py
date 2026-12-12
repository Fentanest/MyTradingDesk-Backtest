from __future__ import annotations

from pathlib import Path

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader


TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates_experimental"


def render_template(template_name: str) -> str:
    schema = StrategyFileLoader.load_schema_with_params(TEMPLATES_DIR / template_name)
    generator = LeanCodeGenerator(
        schema,
        config=CodeGenConfig(market="krx", interval="3m", currency="KRW"),
    )
    return generator.generate(["005930"], "2024-01-01", "2024-03-31", 100_000_000)


def test_lean_generator_renders_stochastic_divergence_buffers_and_logic() -> None:
    code = render_template("stoch_bull_divergence_adaptive_exit_3m.kis.yaml")

    # BT #108: the 3m series uses the fixed-window minute definition shared with Rust.
    assert "stochastic_divergence 분봉: 고정 창 재시드 정의" in code
    assert "stoch_div__closes" in code and "stoch_div__highs" in code and "stoch_div__lows" in code
    assert "mtd_stochastic_divergence(highs, lows, closes," in code
    assert "self.indicators[symbol]['stoch_div'] = {'bull': bull_signal, 'bear': bear_signal}" in code


def test_lean_generator_renders_mtf_stochastic_divergence_dependencies() -> None:
    code = render_template("higher_tf_stoch_bull_divergence_adaptive_exit_3m.kis.yaml")

    assert "stochastic_divergence 분봉: 고정 창 재시드 정의" in code
    assert "higher_regime" in code
    assert "higher_trend" in code
    assert "adaptive_guard" in code
    assert "time_window_guard" in code
