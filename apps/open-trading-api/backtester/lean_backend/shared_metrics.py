"""두 백테스트 엔진이 **같은 정의**로 성과 지표를 내게 하는 공통 계산기.

회계(진입·청산 시점, 체결가, 수량, 최종 자본)는 이미 맞췄지만 지표는 갈렸다.
LEAN 은 자체 통계를, Rust 는 `backtester/metrics.rs` 를 각각 쓰는데 연율화
기준과 표본 구간이 달라 같은 백테스트에서 `sharpe` 가 1.94 / 2.50, `annual_return`
이 60% / 114% 로 나왔다. 수치가 이러면 두 엔진 결과를 나란히 놓고 볼 수 없다.

여기서는 **Rust `metrics.rs` 의 정의를 그대로 옮긴다** — 어느 한쪽을 표준으로
정해야 비교가 성립하고, Rust 쪽이 이미 equity 곡선 기반이라 옮기기 쉽다.

  * 수익률 계열: 곡선의 인접 두 점 비율 − 1
  * 연율화: `(final/initial)^(1/years) − 1`, `years = 표본수 / periods_per_year`
  * 샤프: 평균 ÷ 표준편차 × √periods_per_year
  * 소르티노: MAR=0, 전체 표본 하방편차 √(Σmin(0,r)²/N) (Rust `sortino_ratio` 와 같다)
  * MDD: 고점 대비 최대 낙폭(%)
  * 낙폭 회복: 무낙폭 0, 최대 낙폭 저점에서 고점 복귀까지 봉 수, 미복구 None

`periods_per_year` 는 봉 주기와 **실제 equity 곡선에 적재되는 하루 봉 스트림 분 수**
(`stream_minutes_per_day`)가 정한다 — 일봉 252, 분봉은 `252 × (스트림분/봉분)`.
스트림 분 수는 Rust 와 같다: 국장 J 390 · NX/UN 720, 미장 시간순 입력
pre/regular/after 960 · 주간거래 포함 1440.
"""
from __future__ import annotations

import math
from datetime import UTC, date, datetime
from typing import Any
from zoneinfo import ZoneInfo

KR_STREAM_MINUTES = {"krx": 390.0, "nxt": 720.0, "unified": 720.0}
US_STREAM_MINUTES = 960.0
US_DAYTIME_STREAM_MINUTES = 1440.0


def stream_minutes_per_day(market: str = "krx", venue: str | None = None, order_window: str | None = None) -> float:
    """equity 곡선에 하루에 적재되는 분봉 스트림의 거래 분 수(Rust 와 같은 규칙)."""
    if market == "us":
        return US_DAYTIME_STREAM_MINUTES if order_window == "daytime" else US_STREAM_MINUTES
    return KR_STREAM_MINUTES.get((venue or "krx").strip().lower(), 390.0)


def _curve_key_epoch(key: str) -> float:
    """곡선 키의 epoch 초. 오프셋 포함 ISO-8601 은 정확히, 날짜·무오프셋 키는 UTC 로 본다.

    사전순 정렬은 11월 US 서머타임 종료일의 `01:30-04:00`/`01:30-05:00` 을 뒤집는다.
    """
    try:
        parsed = datetime.fromisoformat(key)
    except (TypeError, ValueError):
        return math.inf
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=UTC)
    return parsed.timestamp()


def sorted_curve_items(equity_curve: dict[str, float]) -> list[tuple[str, float]]:
    """epoch 오름차순(같으면 키 순). 해석 불가 키는 뒤로 보낸다."""
    return sorted(equity_curve.items(), key=lambda item: (_curve_key_epoch(item[0]), item[0]))


def _mean(values: list[float]) -> float:
    return sum(values) / len(values) if values else 0.0


def _stddev(values: list[float]) -> float:
    """모표준편차. Rust `stddev` 와 같은 정의여야 값이 맞는다."""
    if len(values) < 2:
        return 0.0
    avg = _mean(values)
    variance = sum((v - avg) ** 2 for v in values) / len(values)
    return math.sqrt(variance)


def periods_per_year(interval: str, stream_minutes: float = 390.0) -> float:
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
        # 하루 스트림 분 수(기본 국장 J 390분)는 Rust 와 **같은 규칙**이어야
        # 두 엔진의 연율화가 맞는다.
        bars_per_day = max(1.0, stream_minutes / max(1, minutes))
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


def _sortino(rets: list[float], ppy: float) -> float:
    """MAR=0, 전체 표본 하방편차 — Rust `sortino_ratio` 와 같은 식."""
    if not rets:
        return 0.0
    downside_dev = math.sqrt(sum(min(r, 0.0) ** 2 for r in rets) / len(rets))
    return _mean(rets) / downside_dev * math.sqrt(max(1.0, ppy)) if downside_dev > 1e-12 else 0.0


def drawdown_recovery(values: list[float]) -> float | None:
    """최대 낙폭 저점에서 직전 고점 복귀까지의 봉 수. 무낙폭 0.0, 미복구 None."""
    if len(values) < 2:
        return 0.0
    peak = values[0]
    target = 0.0
    trough = None
    worst = 0.0
    for index, value in enumerate(values):
        peak = max(peak, value)
        if peak <= 1e-12:
            continue
        drawdown = (value - peak) / peak
        if drawdown < worst:
            worst, target, trough = drawdown, peak, index
    if trough is None:
        return 0.0
    for offset in range(trough, len(values)):
        if values[offset] >= target:
            return float(offset - trough)
    return None


def compute(
    equity_curve: dict[str, float],
    initial_capital: float,
    interval: str,
    *,
    market: str = "krx",
    venue: str | None = None,
    order_window: str | None = None,
) -> dict[str, Any]:
    """equity 곡선 하나로 지표를 산출한다.

    입력이 곡선뿐이라 **두 엔진에 같은 함수를 적용할 수 있다** — 각자 계산한
    값을 비교하면 정의 차이인지 실제 성과 차이인지 구분할 수 없다.
    """
    values = [float(v) for _, v in sorted_curve_items(equity_curve)]
    if not values:
        return {}

    final_capital = values[-1]
    ppy = periods_per_year(interval, stream_minutes_per_day(market, venue, order_window))
    rets = _returns(values)
    std = _stddev(rets)
    mdd = _max_drawdown(values)

    if len(values) > 1 and initial_capital > 0 and final_capital > 0:
        years = len(values) / max(1.0, ppy)
        annual_return = ((final_capital / initial_capital) ** (1.0 / years) - 1.0) * 100.0 if years > 0 else 0.0
    else:
        annual_return = (final_capital / initial_capital - 1.0) * 100.0 if initial_capital else 0.0

    sharpe = (_mean(rets) / std * math.sqrt(max(1.0, ppy))) if std > 1e-12 else 0.0
    sortino = _sortino(rets, ppy)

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
        "other": {"drawdown_recovery": drawdown_recovery(values)},
        "samples": len(values),
    }


def _bucket_year_month(key: str, market: str) -> tuple[int, int] | None:
    """곡선 키의 시장 시간대 (연, 월). 일봉 `YYYY-MM-DD` 는 그 날짜 그대로(UTC 날짜 정본)."""
    try:
        if len(key) == 10:
            day = date.fromisoformat(key)
            return day.year, day.month
        parsed = datetime.fromisoformat(key)
    except (TypeError, ValueError):
        return None
    if parsed.tzinfo is not None:
        parsed = parsed.astimezone(ZoneInfo("America/New_York" if market == "us" else "Asia/Seoul"))
    return parsed.year, parsed.month


def _period_return_pct(prev_end: float, end: float) -> float:
    if not math.isfinite(prev_end) or not math.isfinite(end) or prev_end <= 0:
        return 0.0
    return round((end / prev_end - 1.0) * 100.0, 2)


def compute_period_returns(
    equity_curve: dict[str, float], initial_capital: float, market: str = "krx"
) -> dict[str, list[dict[str, Any]]]:
    """월별·연별 수익률. 기간 말 자본 / 직전 기간 말 자본(첫 기간은 초기자본) − 1 (Rust 와 같은 정의)."""
    month_end: dict[tuple[int, int], float] = {}
    for key, value in sorted_curve_items(equity_curve):
        bucket = _bucket_year_month(key, market)
        if bucket is None or not math.isfinite(float(value)):
            continue
        month_end[bucket] = float(value)  # epoch 순 순회라 마지막 값이 기간 말
    monthly: list[dict[str, Any]] = []
    yearly: list[dict[str, Any]] = []
    prev = float(initial_capital)
    year_prev = float(initial_capital)
    year_end: dict[int, float] = {}
    for (year, month), end in sorted(month_end.items()):
        monthly.append({
            "year": year, "month": month, "return_pct": _period_return_pct(prev, end),
            "start_equity": round(prev, 2), "end_equity": round(end, 2),
        })
        prev = end
        year_end[year] = end
    for year, end in sorted(year_end.items()):
        yearly.append({
            "year": year, "return_pct": _period_return_pct(year_prev, end),
            "start_equity": round(year_prev, 2), "end_equity": round(end, 2),
        })
        year_prev = end
    return {"monthly_returns": monthly, "yearly_returns": yearly}


def compute_holding_metrics(trades: list[dict[str, Any]]) -> dict[str, float | None]:
    """청산 거래의 평균 보유 봉 수·일수. 해당 값이 있는 거래가 없으면 null (0.0 으로 꾸미지 않는다)."""
    def _average(field: str) -> float | None:
        values = [
            float(trade[field]) for trade in trades
            if isinstance(trade, dict) and trade.get(field) is not None and math.isfinite(float(trade[field]))
        ]
        return round(sum(values) / len(values), 2) if values else None

    return {
        "avg_holding_bars": _average("holding_bars"),
        "avg_holding_days": _average("holding_days"),
    }


def compute_benchmark_metrics(
    equity_curve: dict[str, float],
    benchmark_curve: dict[str, float] | None,
    initial_capital: float,
    interval: str,
    *,
    market: str = "krx",
    venue: str | None = None,
    order_window: str | None = None,
) -> dict[str, dict[str, float]] | None:
    """Rust `metrics::benchmark_statistics` 와 같은 수식(알파·베타·IR·TE·Treynor).

    비교 곡선(시작 대비 %)을 initial_capital 기준 값으로 바꿔 **같은 시각**의 equity
    점만 짝지어 수익률을 만든다. 겹치는 시각이 모자라면 None(0 으로 꾸미지 않는다).
    """
    if not benchmark_curve:
        return None
    by_epoch = {_curve_key_epoch(key): pct for key, pct in benchmark_curve.items()}
    strategy_values, benchmark_values = [], []
    for key, value in sorted_curve_items(equity_curve):
        pct = by_epoch.get(_curve_key_epoch(key))
        if pct is not None:
            strategy_values.append(float(value))
            benchmark_values.append(initial_capital * (1.0 + pct / 100.0))
    if len(strategy_values) < 2:
        return None
    strategy, bench = _returns(strategy_values), _returns(benchmark_values)
    if len(strategy) < 2 or len(strategy) != len(bench):
        return None
    ppy = periods_per_year(interval, stream_minutes_per_day(market, venue, order_window))
    eps = 2.220446049250313e-16
    s_mean, b_mean = _mean(strategy), _mean(bench)
    variance = _stddev(bench) ** 2
    covariance = sum((s - s_mean) * (b - b_mean) for s, b in zip(strategy, bench)) / len(strategy)
    beta = covariance / variance if variance > eps else 0.0
    active = [s - b for s, b in zip(strategy, bench)]
    active_std = _stddev(active)
    tracking_error = active_std * math.sqrt(ppy) * 100.0
    information_ratio = _mean(active) / active_std * math.sqrt(ppy) if active_std > eps else 0.0
    treynor = s_mean * ppy / beta if abs(beta) > eps else 0.0
    alpha = (s_mean - beta * b_mean) * ppy
    return {
        "greeks": {"alpha": round(alpha, 4), "beta": round(beta, 4)},
        "benchmark": {
            "information_ratio": round(information_ratio, 4),
            "tracking_error": round(tracking_error, 4),
            "treynor_ratio": round(treynor, 4),
        },
    }
