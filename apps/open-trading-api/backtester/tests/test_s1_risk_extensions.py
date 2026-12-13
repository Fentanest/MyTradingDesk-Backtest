"""BT #80 S1: ATR·R배수·보유 한도·재진입 대기·추가매수 한도 — 검증과 LEAN 거부(실행은 S2)."""
from __future__ import annotations

import pytest

from kis_backtest.core.risk_policy import lean_protect_ledger_path
from kis_backtest.file import normalization as n
from kis_backtest.file.schema import KisStrategyFile

ENTRY = {"logic": "AND", "conditions": [{"indicator": "close", "operator": "greater_than", "value": 1}]}


def doc(risk=None) -> dict:
    out = {"version": "1.2", "metadata": {"name": "t"}, "strategy": {"id": "t", "entry": ENTRY}}
    if risk is not None:
        out["risk"] = risk
    return out


ATR_STOP = {"enabled": True, "basis": "atr", "atr_period": 14, "atr_multiplier": 2}


def test_s1_valid_forms_pass() -> None:
    risk = {
        "stop_loss": ATR_STOP,
        "take_profit": {"enabled": True, "basis": "r_multiple", "r_multiple": 2},
        "trailing_stop": {"enabled": True, "basis": "atr", "atr_period": 10, "atr_multiplier": 3},
        "time_stop": {"enabled": False, "max_bars": 20, "max_days": 3},
        "reentry_cooldown": {"enabled": True, "bars": 4, "after": "loss_exit"},
        "max_scale_in_count": 2,
    }
    n.normalize_document(doc(risk=risk))
    KisStrategyFile.model_validate(doc(risk=risk))


@pytest.mark.parametrize("risk,code", [
    ({"stop_loss": {"enabled": True, "basis": "atr", "atr_multiplier": 2}}, "risk.stop_loss.atr_period"),
    ({"stop_loss": {"enabled": True, "basis": "atr", "atr_period": 14, "atr_multiplier": 0}}, "risk.stop_loss.atr_multiplier"),
    ({"stop_loss": {"enabled": False}, "take_profit": {"enabled": True, "basis": "r_multiple", "r_multiple": 2}}, "risk.take_profit.r_multiple"),
    ({"break_even": {"enabled": True, "basis": "atr", "percent": 1}}, "risk.break_even.basis"),
    ({"time_stop": {"enabled": False, "max_bars": 0}}, "risk.time_stop.max_bars"),
    ({"reentry_cooldown": {"enabled": True}}, "risk.reentry_cooldown.bars"),
    ({"reentry_cooldown": {"enabled": True, "bars": 2, "after": "sometimes"}}, "risk.reentry_cooldown.after"),
    ({"max_scale_in_count": 0}, "risk.max_scale_in_count"),
])
def test_s1_invalid_forms_are_rejected(risk, code) -> None:
    with pytest.raises(ValueError, match="RISK_FIELD_INVALID: " + code.replace(".", r"\.")):
        n.normalize_document(doc(risk=risk))
        KisStrategyFile.model_validate(doc(risk=risk))  # 수 범위 검사(validate_risk_fields)는 모델 검증 단계


@pytest.mark.parametrize("risk,path", [
    ({"stop_loss": ATR_STOP}, "risk.stop_loss.basis"),
    ({"time_stop": {"enabled": False, "max_days": 2}}, "risk.time_stop.max_days"),
    ({"reentry_cooldown": {"enabled": True, "bars": 1}}, "risk.reentry_cooldown"),
    ({"max_scale_in_count": 3}, "risk.max_scale_in_count"),
])
def test_s1_features_are_refused_by_lean(risk, path) -> None:
    assert lean_protect_ledger_path(risk) == path


def test_plain_percent_risk_stays_lean_capable() -> None:
    assert lean_protect_ledger_path({"stop_loss": {"enabled": True, "percent": 3}, "reentry_cooldown": {"enabled": False}}) is None


def test_json_schema_itself_rejects_r_multiple_without_enabled_stop_loss() -> None:
    import json
    from pathlib import Path

    from jsonschema import Draft202012Validator

    schema = json.loads((Path(__file__).resolve().parents[4] / "contracts" / "strategy" / "kis-strategy.schema.json").read_text("utf-8"))
    validator = Draft202012Validator(schema)
    take = {"enabled": True, "basis": "r_multiple", "r_multiple": 2}
    assert not validator.is_valid(doc(risk={"take_profit": take}))
    assert not validator.is_valid(doc(risk={"stop_loss": {"enabled": False}, "take_profit": take}))
    assert validator.is_valid(doc(risk={"stop_loss": {"enabled": True, "percent": 3}, "take_profit": take}))
