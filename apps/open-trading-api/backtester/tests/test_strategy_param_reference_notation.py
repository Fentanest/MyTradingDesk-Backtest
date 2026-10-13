from kis_backtest.core.param_resolver import ParamResolver
from kis_mcp.strategy_runtime import _iter_param_refs


def test_param_resolver_accepts_params_dot_notation():
    params = {
        "period": {"default": 14},
        "threshold": {"default": 2.5},
    }

    assert ParamResolver.resolve("$params.period", params) == 14
    assert ParamResolver.resolve({"period": "$params.period"}, params) == {"period": 14}
    assert ParamResolver.extract_param_refs({"period": "$params.period"}) == ["period"]


def test_strategy_runtime_collects_params_dot_notation_refs():
    refs = _iter_param_refs(
        {
            "indicators": [
                {"params": {"period": "$params.period", "threshold": "$threshold"}},
            ]
        }
    )

    assert refs == {"period", "threshold"}
