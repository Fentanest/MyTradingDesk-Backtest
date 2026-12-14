"""U8 effective WTS job policy. Unbound WTS exits are explicit refusals."""
import math
from copy import deepcopy


def apply_request(document, request=None):
    document = deepcopy(document)
    request = request or {}
    if request.get("risk") is not None:
        risk = document.get("risk") or {}
        for key, value in request["risk"].items():
            if isinstance(risk.get(key), dict) and isinstance(value, dict):
                risk[key].update(deepcopy(value))
            else:
                risk[key] = deepcopy(value)
        document["risk"] = risk
    return document


def resolve_policy(document, request=None):
    request = request or {}
    document = apply_request(document, request)
    risk = document.get("risk") or {}
    window = (document.get("watch_bot") or {}).get("time_window") or {}
    entry = risk.get("entry_window") or {}
    entry = entry if entry.get("enabled") is True else {}
    stop = risk.get("time_stop") or {}
    stop = stop if stop.get("enabled") is True else {}
    out = dict(auto_sell=request.get("auto_sell", True),
               protective_stop_price=request.get("protective_stop_price"),
               protective_take_profit_price=request.get("protective_take_profit_price"), entry_after=None, entry_before=None, force_exit=None,
               allow_overnight=True, max_position_size=risk.get("max_position_size"),
               snapshot=deepcopy(risk), sources={f"risk.{key}": "risk" for key in risk}, unresolved=[])
    for key, value in risk.items():
        if isinstance(value, dict):
            out["sources"].update({f"risk.{key}.{field}": "risk" for field in value})
    for target, key, risk_key, block in [
        ("entry_after", "entry_allowed_after_hhmm", "allow_entry_after_hhmm", entry),
        ("entry_before", "entry_allowed_before_hhmm", "allow_entry_before_hhmm", entry),
        ("force_exit", "force_exit_at_hhmm", "force_exit_at_hhmm", stop),
        ("allow_overnight", "allow_overnight", "allow_overnight", entry),
    ]:
        a, b = block.get(risk_key), window.get(risk_key)
        if request.get(key) is not None:
            value, source = request[key], "request"
        elif a is not None and risk_key in ((request.get("risk") or {}).get("time_stop" if target == "force_exit" else "entry_window") or {}):
            value, source = a, "request"
        elif a is not None and b is not None and a != b:
            out["unresolved"].append(f"{key}: risk/watch_bot defaults conflict")
            continue
        else:
            value, source = (a, "risk") if a is not None else (b, "watch_bot")
        if value is None:
            continue
        out["sources"][key] = source
        if target == "allow_overnight":
            out[target] = value
            continue
        digits = str(value).strip().replace(":", "")
        if not digits:
            continue
        if len(digits) != 4 or not digits.isascii() or not digits.isdigit() or int(digits[:2]) >= 24 or int(digits[2:]) >= 60:
            out["unresolved"].append(f"invalid HHMM: {value}")
        else:
            out[target] = int(digits[:2]) * 60 + int(digits[2:])
    out["protect_ledger"] = lean_protect_ledger_path(risk, document.get("strategy"))
    for key, value in (request.get("risk") or {}).items():
        out["sources"][f"risk.{key}"] = "request_overlay" if isinstance(value, dict) else "request"
        if isinstance(value, dict):
            out["sources"].update({f"risk.{key}.{field}": "request" for field in value})
    return out


def lean_protect_ledger_path(risk, strategy=None):
    """Contract 1.2 LEAN: first path using the new protect/ledger semantics, else None."""
    risk = risk if isinstance(risk, dict) else {}
    trailing = risk.get("trailing_stop") if isinstance(risk.get("trailing_stop"), dict) else {}
    for key in ("activation_profit_pct", "bull_percent"):
        if trailing.get("enabled") is True and trailing.get(key) is not None:
            return f"risk.trailing_stop.{key}"
    for name in ("profit_protect", "regime_guard"):
        if isinstance(risk.get(name), dict) and risk[name].get("enabled") is True:
            return f"risk.{name}"
    if risk.get("max_daily_buys_per_symbol") is not None:
        return "risk.max_daily_buys_per_symbol"
    # S1 확장(ATR·R배수·보유 한도·재진입 대기·추가매수 한도): 실행은 S2 라서 LEAN 은 거부한다.
    for name in ("stop_loss", "take_profit", "trailing_stop"):
        block = risk.get(name) if isinstance(risk.get(name), dict) else {}
        if block.get("enabled") is True and str(block.get("basis", "")).strip().lower() in ("atr", "r_multiple"):
            return f"risk.{name}.basis"
    time_stop = risk.get("time_stop") if isinstance(risk.get("time_stop"), dict) else {}
    for key in ("max_bars", "max_days"):
        if time_stop.get(key) is not None:
            return f"risk.time_stop.{key}"
    cooldown = risk.get("reentry_cooldown") if isinstance(risk.get("reentry_cooldown"), dict) else {}
    if cooldown.get("enabled") is True:
        return "risk.reentry_cooldown"
    if risk.get("max_scale_in_count") is not None:
        return "risk.max_scale_in_count"
    # R2 확장(포트폴리오 위험 한도·atr_risk 사이징): 실행은 Rust 공유 현금 원장(R3)뿐이라 LEAN 은 거부한다.
    for key in ("max_open_positions", "daily_loss_limit_pct", "max_drawdown_limit_pct", "min_cash_reserve_pct"):
        if risk.get(key) is not None:
            return f"risk.{key}"
    vol = risk.get("volatility_target") if isinstance(risk.get("volatility_target"), dict) else {}
    if vol.get("enabled") is True:
        return "risk.volatility_target"
    sizing = strategy.get("position_sizing") if isinstance(strategy, dict) else None
    if isinstance(sizing, dict) and str(sizing.get("basis", "")).strip().lower() == "atr_risk":
        return "strategy.position_sizing.basis"
    return None


# 공유 현금 원장이 있어야 지킬 수 있는 포트폴리오 위험 규칙(R3). LEAN 은 종목별 독립 슬리브라 같은 판단을 보장하지 못해
# 별도 정본 코드(LEAN_PORTFOLIO_RISK_UNSUPPORTED)로 거절한다.
PORTFOLIO_RISK_PATHS = frozenset({
    "risk.max_open_positions",
    "risk.daily_loss_limit_pct",
    "risk.max_drawdown_limit_pct",
    "risk.min_cash_reserve_pct",
    "risk.volatility_target",
    "strategy.position_sizing.basis",
    "request.portfolio_allocation",
})


def portfolio_risk_refusal(path):
    return (f"LEAN_PORTFOLIO_RISK_UNSUPPORTED: {path}; 포트폴리오 위험 한도·공유 현금 배분·ATR 위험 사이징은 "
            "LEAN 에서 같은 판단을 보장하지 못합니다. 이 전략은 Rust 재생 엔진으로 실행하세요.")


def protect_ledger_refusal(path):
    if path in PORTFOLIO_RISK_PATHS:
        return portfolio_risk_refusal(path)
    return (f"LEAN_PROTECT_LEDGER_UNSUPPORTED: {path}; 고점 추적 청산 확장·수익 보호·강세장 판정·"
            "종목별 하루 매수 횟수는 LEAN 에서 같은 수량·횟수를 보장하지 못합니다. "
            "이 전략은 Rust 재생 엔진으로 실행하세요.")


def validate_policy(policy, interval):
    if policy.get("protect_ledger"):
        raise ValueError(protect_ledger_refusal(policy["protect_ledger"]))
    reasons = list(policy.get("unresolved", []))
    cap = policy.get("max_position_size")
    if cap is not None and (not isinstance(cap, (int, float)) or not math.isfinite(cap) or not 0 <= cap <= 1):
        reasons.append("risk.max_position_size must be within 0..=1")
    if not policy.get("allow_overnight", True) and policy.get("force_exit") is None:
        reasons.append(
            "오버나이트 금지(allow_overnight=false)를 쓰려면 장 마감 전 강제 청산 시각(force_exit_at_hhmm)을 함께 지정해야 합니다 — force_exit_at_hhmm(예: 국장 15:20, 미장 15:50)을 설정하거나 allow_overnight를 true로 변경하세요"
        )
    if interval in ("1d", "1w", "1mo", "1y") and (any(policy.get(k) is not None for k in ("entry_after", "entry_before")) or (not policy.get("allow_overnight", True) and policy.get("force_exit") is not None)):
        reasons.append("time policy requires intraday market wall-clock bars")
    if reasons:
        raise ValueError("LEAN_RISK_POLICY_UNSUPPORTED: " + "; ".join(reasons)
                         + "; Rust 재생을 사용하세요. RISK_POLICY_UNRESOLVED 항목은 WTS 정책 확정 후 실행할 수 있습니다.")
