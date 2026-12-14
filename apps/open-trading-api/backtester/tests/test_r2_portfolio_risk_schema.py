"""BT #81 / WTS #140 R2: 포트폴리오 위험 한도·atr_risk 사이징 — 검증과 LEAN 거부(실행은 R3/R5a)."""
from __future__ import annotations

import pytest

from kis_backtest.core.risk_policy import lean_protect_ledger_path
from kis_backtest.file import normalization as n
from kis_backtest.file.schema import KisStrategyFile

ENTRY = {"logic": "AND", "conditions": [{"indicator": "close", "operator": "greater_than", "value": 1}]}
VOL = {"enabled": True, "target_annual_pct": 15, "lookback_bars": 20, "max_scale": 1}
ATR_RISK = {"basis": "atr_risk", "value": 1, "atr_period": 14, "atr_multiplier": 2}


def doc(risk=None, sizing=None):
    strategy = {"id": "r2", "entry": ENTRY, "exit": ENTRY}
    if sizing is not None:
        strategy["position_sizing"] = sizing
    out = {"version": "1.2", "metadata": {"name": "r2"}, "strategy": strategy}
    if risk is not None:
        out["risk"] = risk
    return out


def check(document) -> None:
    n.normalize_document(document)
    KisStrategyFile.model_validate(document)


def test_r2_valid_forms_are_accepted() -> None:
    check(doc(risk={"max_open_positions": 3, "daily_loss_limit_pct": 2.5, "max_drawdown_limit_pct": 100,
                    "min_cash_reserve_pct": 0, "volatility_target": VOL}, sizing=ATR_RISK))
    check(doc(risk={"volatility_target": {"enabled": False}}))


@pytest.mark.parametrize("risk,path", [
    ({"max_open_positions": 0}, "max_open_positions"),
    ({"max_open_positions": 1.5}, "max_open_positions"),
    ({"daily_loss_limit_pct": 0}, "daily_loss_limit_pct"),
    ({"daily_loss_limit_pct": 101}, "daily_loss_limit_pct"),
    ({"max_drawdown_limit_pct": float("nan")}, "max_drawdown_limit_pct"),
    ({"min_cash_reserve_pct": 100}, "min_cash_reserve_pct"),
    ({"min_cash_reserve_pct": -1}, "min_cash_reserve_pct"),
    ({"volatility_target": {"enabled": True, "lookback_bars": 20, "max_scale": 1}}, "volatility_target.target_annual_pct"),
    ({"volatility_target": {"enabled": True, "target_annual_pct": 15, "max_scale": 1}}, "volatility_target.lookback_bars"),
    ({"volatility_target": {"enabled": True, "target_annual_pct": 15, "lookback_bars": 20}}, "volatility_target.max_scale"),
    ({"volatility_target": {"enabled": False, "lookback_bars": 2}}, "volatility_target.lookback_bars"),
    ({"volatility_target": {"enabled": False, "max_scale": float("inf")}}, "volatility_target.max_scale"),
])
def test_r2_invalid_risk_is_rejected(risk, path) -> None:
    with pytest.raises(ValueError, match="RISK_FIELD_INVALID: risk." + path.replace(".", r"\.")):
        check(doc(risk=risk))


@pytest.mark.parametrize("sizing,field", [
    ({"basis": "atr_risk", "value": 1, "atr_multiplier": 2}, "atr_period"),
    ({"basis": "atr_risk", "value": 1, "atr_period": 14}, "atr_multiplier"),
    ({"basis": "atr_risk", "value": 1, "atr_period": 0, "atr_multiplier": 2}, "atr_period"),
    ({"basis": "atr_risk", "value": 1, "atr_period": 14, "atr_multiplier": 0}, "atr_multiplier"),
    ({"basis": "atr_risk", "value": 101, "atr_period": 14, "atr_multiplier": 2}, "value"),
    ({**ATR_RISK, "fixed_cash": 1000}, "fixed_cash"),
    ({"basis": "equity_pct", "value": 10, "atr_period": 14}, "atr_period"),
    ({"basis": "equity_pct", "value": 10, "atr_multiplier": 2}, "atr_multiplier"),
    ({"fixed_cash": 1000, "atr_period": 14}, "atr_period"),
])
def test_r2_invalid_atr_risk_sizing_is_rejected(sizing, field) -> None:
    with pytest.raises(ValueError, match=r"POSITION_SIZING_INVALID: strategy\.position_sizing\." + field):
        check(doc(sizing=sizing))


@pytest.mark.parametrize("risk,sizing,path", [
    ({"max_open_positions": 2}, None, "risk.max_open_positions"),
    ({"daily_loss_limit_pct": 2}, None, "risk.daily_loss_limit_pct"),
    ({"max_drawdown_limit_pct": 10}, None, "risk.max_drawdown_limit_pct"),
    ({"min_cash_reserve_pct": 5}, None, "risk.min_cash_reserve_pct"),
    ({"volatility_target": VOL}, None, "risk.volatility_target"),
    ({}, ATR_RISK, "strategy.position_sizing.basis"),
])
def test_r2_features_are_refused_by_lean(risk, sizing, path) -> None:
    assert lean_protect_ledger_path(risk, {"position_sizing": sizing} if sizing else None) == path


def test_r2_disabled_features_are_not_refused_by_lean() -> None:
    assert lean_protect_ledger_path({"volatility_target": {"enabled": False}}, {"position_sizing": {"basis": "equity_pct", "value": 5}}) is None


def test_parity_fixture_is_self_consistent_and_in_the_manifest() -> None:
    """공용 정합 고정자료(R3·R5a 가 읽는다)의 핵심 손 계산 값이 파일 안에서 서로 맞고 manifest 해시와 같다."""
    import hashlib
    import json
    import math
    from pathlib import Path

    root = next(p for p in Path(__file__).resolve().parents if (p / "contracts/strategy/manifest.json").exists())
    path = root / "contracts/strategy/fixtures/portfolio-risk-parity-v1.json"
    manifest = json.loads((root / "contracts/strategy/manifest.json").read_text())
    assert manifest["files"]["fixtures/portfolio-risk-parity-v1.json"] == hashlib.sha256(path.read_bytes()).hexdigest()
    fx = json.loads(path.read_text())

    for row in fx["annualization_bars_per_year"]["cases"]:
        if row["interval"] == "1m":
            assert row["bars_per_year"] == row["stream_minutes_per_day"] * 252
    atr = fx["atr_risk_and_volatility_target"]
    assert atr["expected"]["base_qty"] == math.floor(atr["equity"] * atr["value_pct"] / 100 / atr["expected"]["risk_per_share"])
    vt = atr["volatility_target"]
    logret = [math.log(b / a) for a, b in zip(vt["closes"], vt["closes"][1:])]
    mean = sum(logret) / len(logret)
    variance = sum((x - mean) ** 2 for x in logret) / (len(logret) - 1)
    realised = math.sqrt(variance) * math.sqrt(vt["bars_per_year"]) * 100
    assert realised == pytest.approx(vt["expected"]["realised_annual_pct"], abs=fx["abs_tol"])
    assert vt["expected"]["final_qty"] == math.floor(atr["expected"]["base_qty"] * min(vt["target_annual_pct"] / realised, vt["max_scale"]))
    reserve = fx["min_cash_reserve_pct"]
    cycle = reserve["multi_symbol_same_cycle"]
    assert cycle["final_cash"] - cycle["available_cash"] + reserve["single_symbol"]["spendable_cash"] == cycle["order"][-1]["planned_cash_balance_after"]
    assert cycle["final_cash_not_below_reserve"] is True
