"""S2-D: MCP 미지 지표 거절과 risk.* 점 표기 오버라이드."""
import pytest
import yaml

from kis_mcp import strategy_runtime
from kis_mcp.tools import backtest as backtest_tools


def test_unknown_metric_is_refused_instead_of_zero():
    result = {"metrics": {"risk": {"sharpe_ratio": 1.5}}}
    assert backtest_tools._extract_metric(result, "sharpe_ratio") == 1.5
    for bad in ("sharp_ratio", "", "alpha"):
        with pytest.raises(ValueError, match="unsupported metric"):
            backtest_tools._extract_metric(result, bad)
        with pytest.raises(ValueError, match="unsupported metric"):
            backtest_tools._extract_metric(None, bad)
    assert backtest_tools._extract_metric(None, "total_return") == 0.0


def test_risk_dot_overrides_render_into_the_risk_block_and_unknown_keys_fail():
    rendered = yaml.safe_load(
        strategy_runtime.render_preset_yaml(
            "sma_crossover",
            {
                "fast_period": 3,
                "risk.stop_loss_pct": 3.5,
                "risk.take_profit_pct": 9,
                "risk.max_daily_buys_per_symbol": 2,
                "risk.profit_protect.activation_profit_pct": 4,
                "risk.profit_protect.protect_profit_pct": 2,
            },
        )
    )
    risk = rendered["risk"]
    assert risk["stop_loss"] == {"enabled": True, "percent": 3.5}
    assert risk["take_profit"]["percent"] == 9 and risk["take_profit"]["enabled"] is True
    assert risk["max_daily_buys_per_symbol"] == 2
    assert risk["profit_protect"] == {"enabled": True, "activation_profit_pct": 4, "protect_profit_pct": 2}
    assert rendered["strategy"]["params"]["fast_period"]["default"] == 3
    for bad in ({"risk.leverage_pct": 1}, {"risk.stop_loss_pct": "x"}, {"risk.max_daily_buys_per_symbol": 1.5}):
        with pytest.raises(ValueError):
            strategy_runtime.render_preset_yaml("sma_crossover", bad)
