"""두 백테스트 엔진이 **같은 정의**로 성과 지표를 내게 하는 공통 계산기.

회계(진입·청산 시점, 체결가, 수량, 최종 자본)는 이미 맞췄지만 지표는 갈렸다.
LEAN 은 자체 통계를, Rust 는 `backtester/metrics.rs` 를 각각 쓰는데 연율화
기준과 표본 구간이 달라 같은 백테스트에서 `sharpe` 가 1.94 / 2.50, `annual_return`
이 60% / 114% 로 나왔다. 수치가 이러면 두 엔진 결과를 나란히 놓고 볼 수 없다.

여기서는 **Rust `metrics.rs` 의 정의를 그대로 옮긴다** — 어느 한쪽을 표준으로
정해야 비교가 성립하고, Rust 쪽이 이미 equity 곡선 기반이라 옮기기 쉽다.

  * 수익률 계열: 곡선의 인접 두 점 비율 − 1
  * 연율화: `(final/initial)^(1/years) − 1`, `years = 표본수 / periods_per_year`
  * 샤프/소르티노: 평균 ÷ 표준편차 × √periods_per_year (소르티노는 하방편차)
  * MDD: 고점 대비 최대 낙폭(%)

`periods_per_year` 는 봉 주기가 정한다 — 일봉 252, 분봉은 하루 390분(09:00~15:30)
기준으로 Rust `CandleInterval::periods_per_year` 와 같은 상수를 쓴다.
"""
from __future__ import annotations

import math
from typing import Any


def _mean(values: list[float]) -> float:
    return sum(values) / len(values) if values else 0.0


def _stddev(values: list[float]) -> float:
    """모표준편차. Rust `stddev` 와 같은 정의여야 값이 맞는다."""
    if len(values) < 2:
        return 0.0
    avg = _mean(values)
    variance = sum((v - avg) ** 2 for v in values) / len(values)
    return math.sqrt(variance)


def periods_per_year(interval: str) -> float:
    """봉 주기별 연간 표본 수. 일봉 252 거래일이 기준이다."""
    normalized = (interval or "1d").strip().lower()
    daily_map = {"1d": 252.0, "1w": 52.0, "1mo": 12.0, "1y": 1.0}
    if normalized in daily_map:
        return daily_map[normalized]
    if normalized.endswith("m"):
        try:
            minutes = int(normalized[:-1])
        except ValueError:
            return 252.0
        # 국장 정규장 09:00~15:30 = 390분. Rust `CandleInterval::periods_per_year`
        # 와 **같은 상수**여야 두 엔진의 연율화가 맞는다.
        bars_per_day = max(1.0, 390.0 / max(1, minutes))
        return 252.0 * bars_per_day
    return 252.0


def _returns(values: list[float]) -> list[float]:
    out: list[float] = []
    for prev, cur in zip(values, values[1:]):
        if abs(prev) <= 1e-12:
            continue
        out.append(cur / prev - 1.0)
    return out


def _max_drawdown(values: list[float]) -> float:
    peak = float("-inf")
    worst = 0.0
    for v in values:
        peak = max(peak, v)
        if peak > 0:
            dd = (v - peak) / peak * 100.0
            worst = min(worst, dd)
    return abs(worst)


def compute(
    equity_curve: dict[str, float],
    initial_capital: float,
    interval: str,
) -> dict[str, Any]:
    """equity 곡선 하나로 지표를 산출한다.

    입력이 곡선뿐이라 **두 엔진에 같은 함수를 적용할 수 있다** — 각자 계산한
    값을 비교하면 정의 차이인지 실제 성과 차이인지 구분할 수 없다.
    """
    values = [float(v) for _, v in sorted(equity_curve.items())]
    if not values:
        return {}

    final_capital = values[-1]
    ppy = periods_per_year(interval)
    rets = _returns(values)
    std = _stddev(rets)
    downside = [r for r in rets if r < 0]
    downside_std = _stddev(downside)
    mdd = _max_drawdown(values)

    if len(values) > 1 and initial_capital > 0 and final_capital > 0:
        years = len(values) / max(1.0, ppy)
        annual_return = ((final_capital / initial_capital) ** (1.0 / years) - 1.0) * 100.0 if years > 0 else 0.0
    else:
        annual_return = (final_capital / initial_capital - 1.0) * 100.0 if initial_capital else 0.0

    sharpe = (_mean(rets) / std * math.sqrt(max(1.0, ppy))) if std > 1e-12 else 0.0
    sortino = (_mean(rets) / downside_std * math.sqrt(max(1.0, ppy))) if downside_std > 1e-12 else 0.0

    return {
        "basic": {
            "total_return": round((final_capital / initial_capital - 1.0) * 100.0, 2) if initial_capital else 0.0,
            "annual_return": round(annual_return, 2),
            "max_drawdown": round(mdd, 2),
            "start_equity": round(initial_capital, 2),
            "end_equity": round(final_capital, 2),
        },
        "risk": {
            "sharpe_ratio": round(sharpe, 4),
            "sortino_ratio": round(sortino, 4),
            "calmar_ratio": round(annual_return / mdd, 4) if mdd > 1e-12 else 0.0,
        },
        "volatility": {
            "annual_std_dev": round(std * math.sqrt(max(1.0, ppy)), 4),
            "annual_variance": round(std * std * ppy, 4),
        },
        "samples": len(values),
    }
