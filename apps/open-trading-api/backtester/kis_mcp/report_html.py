"""Small HTML report renderer for MCP backtest results."""

from __future__ import annotations

from functools import partial
from html import escape
from typing import Any, Dict, List, Tuple


def render_backtest_report(title: str, result_data: Dict[str, Any]) -> str:
    metrics = result_data.get("metrics", {})
    basic = _ensure_mapping(metrics.get("basic"))
    risk = _ensure_mapping(metrics.get("risk"))
    trading = _ensure_mapping(metrics.get("trading"))
    other = _ensure_mapping(metrics.get("other"))
    equity_curve = _curve_points(result_data.get("equity_curve"))
    benchmark_curve = _curve_points(result_data.get("benchmark_curve"))
    trades = result_data.get("trades", [])
    if not isinstance(trades, list):
        trades = []

    currency = _detect_currency(result_data)
    money = partial(_money, currency=currency)

    return f"""<!doctype html>
<html lang="ko">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{escape(title)}</title>
  <style>
    :root {{
      --bg: #f5f4ef;
      --panel: #fffdf7;
      --ink: #1d261f;
      --muted: #5d685f;
      --line: #d9d3c5;
      --profit: #1b7f46;
      --loss: #b84033;
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      font-family: "IBM Plex Sans KR", "Noto Sans KR", sans-serif;
      background: radial-gradient(circle at top, #fcfbf6 0%, var(--bg) 70%);
      color: var(--ink);
    }}
    .wrap {{ max-width: 1100px; margin: 0 auto; padding: 32px 20px 48px; }}
    h1 {{ margin: 0 0 8px; font-size: 30px; }}
    h2 {{ margin: 0 0 16px; font-size: 20px; }}
    p {{ color: var(--muted); }}
    .grid {{
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
      gap: 12px;
      margin: 20px 0 28px;
    }}
    .card, .panel {{
      background: var(--panel);
      border: 1px solid var(--line);
      border-radius: 18px;
      box-shadow: 0 16px 40px rgba(29, 38, 31, 0.05);
    }}
    .card {{ padding: 16px; }}
    .label {{ font-size: 12px; color: var(--muted); text-transform: uppercase; letter-spacing: 0.04em; }}
    .value {{ margin-top: 6px; font-size: 26px; font-weight: 700; }}
    .profit {{ color: var(--profit); }}
    .loss {{ color: var(--loss); }}
    .panel {{ padding: 20px; margin-top: 16px; }}
    table {{ width: 100%; border-collapse: collapse; }}
    th, td {{ text-align: left; padding: 10px 0; border-bottom: 1px solid var(--line); font-size: 14px; }}
    th {{ color: var(--muted); font-weight: 600; }}
    .chart-legend {{ display: flex; gap: 16px; margin: 12px 0 0; color: var(--muted); font-size: 13px; }}
    .swatch {{ display: inline-block; width: 12px; height: 12px; border-radius: 999px; margin-right: 6px; vertical-align: middle; }}
    .mono {{ font-family: "IBM Plex Mono", monospace; }}
    .empty {{ color: var(--muted); font-style: italic; }}
  </style>
</head>
<body>
  <div class="wrap">
    <h1>{escape(title)}</h1>
    <p>{escape(str(result_data.get("start_date", "")))} ~ {escape(str(result_data.get("end_date", "")))} · {escape(", ".join(result_data.get("symbols", [])))}</p>

    <section class="grid">
      {_metric_card("초기 자본", money(result_data.get("initial_capital", 0)))}
      {_metric_card("최종 자본", money(result_data.get("final_capital", 0)))}
      {_metric_card("순이익", money(result_data.get("net_profit", 0)), signed=True)}
      {_metric_card("총 수익률", _pct(result_data.get("net_profit_percent", 0)), signed=True)}
      {_metric_card("샤프 비율", _num(risk.get("sharpe_ratio", 0), 4))}
      {_metric_card("최대 낙폭", _pct(basic.get("max_drawdown", 0)))}
    </section>

    <section class="panel">
      <h2>자산 곡선</h2>
      {_render_curve_svg(equity_curve, benchmark_curve)}
      <div class="chart-legend">
        <span><span class="swatch" style="background:#135d66"></span>전략</span>
        <span><span class="swatch" style="background:#d97706"></span>벤치마크</span>
      </div>
    </section>

    <section class="panel">
      <h2>핵심 지표</h2>
      <table>
        <tbody>
          <tr><th>연환산 수익률</th><td>{_pct(basic.get("annual_return", 0))}</td></tr>
          <tr><th>승률</th><td>{_pct(trading.get("win_rate", 0))}</td></tr>
          <tr><th>평균 이익</th><td>{money(trading.get("avg_win", 0), signed=True)}</td></tr>
          <tr><th>평균 손실</th><td>{money(trading.get("avg_loss", 0), signed=True)}</td></tr>
          <tr><th>손익비</th><td>{_num(trading.get("profit_loss_ratio", 0), 4)}</td></tr>
          <tr><th>기대값</th><td>{money(trading.get("expectancy", 0), signed=True)}</td></tr>
          <tr><th>총 수수료</th><td>{money(other.get("total_fees", 0))}</td></tr>
          <tr><th>포트폴리오 회전율</th><td>{_num(other.get("portfolio_turnover", 0), 4)}</td></tr>
        </tbody>
      </table>
    </section>

    <section class="panel">
      <h2>거래 내역</h2>
      {_render_trades(trades, currency)}
    </section>
  </div>
</body>
</html>
"""


def _metric_card(label: str, value: str, signed: bool = False) -> str:
    klass = ""
    if signed:
        stripped = value.lstrip()
        if stripped.startswith("-"):
            klass = "loss"
        elif stripped.startswith("+"):
            klass = "profit"
    return (
        f'<article class="card"><div class="label">{escape(label)}</div>'
        f'<div class="value {klass}">{escape(value)}</div></article>'
    )


def _render_curve_svg(
    equity_curve: List[Tuple[str, float]],
    benchmark_curve: List[Tuple[str, float]],
) -> str:
    width = 980
    height = 260
    padding = 18
    curves = [curve for curve in (equity_curve, benchmark_curve) if curve]
    if not curves:
        return '<p class="empty">표시할 자산 곡선이 없습니다.</p>'

    values = [value for curve in curves for _, value in curve]
    min_value = min(values)
    max_value = max(values)
    if max_value - min_value < 1e-9:
        max_value = min_value + 1.0

    def project(curve: List[Tuple[str, float]]) -> str:
        count = max(len(curve) - 1, 1)
        points: List[str] = []
        for index, (_, value) in enumerate(curve):
            x = padding + ((width - padding * 2) * index / count)
            y = height - padding - ((value - min_value) / (max_value - min_value) * (height - padding * 2))
            points.append(f"{x:.2f},{y:.2f}")
        return " ".join(points)

    svg = [
        f'<svg viewBox="0 0 {width} {height}" width="100%" height="260" role="img" aria-label="Equity curve chart">',
        f'<rect x="0" y="0" width="{width}" height="{height}" rx="16" fill="#fbfaf5" />',
        f'<polyline fill="none" stroke="#135d66" stroke-width="3" points="{project(equity_curve)}" />',
    ]
    if benchmark_curve:
        svg.append(
            f'<polyline fill="none" stroke="#d97706" stroke-width="2.5" stroke-dasharray="6 6" points="{project(benchmark_curve)}" />'
        )
    svg.append("</svg>")
    return "".join(svg)


def _render_trades(trades: list[Any], currency: str = "KRW") -> str:
    if not trades:
        return '<p class="empty">거래 내역이 없습니다.</p>'

    rows: List[str] = []
    for trade in trades:
        if not isinstance(trade, dict):
            continue
        profit = trade.get("profit")
        profit_text = "-" if profit is None else _money(profit, signed=True, currency=currency)
        rows.append(
            "<tr>"
            f"<td class=\"mono\">{escape(str(trade.get('time', '')))}</td>"
            f"<td>{escape(str(trade.get('symbol', '')))}</td>"
            f"<td>{escape(str(trade.get('direction', '')))}</td>"
            f"<td>{escape(str(trade.get('quantity', '')))}</td>"
            f"<td>{escape(_money(trade.get('price', 0), currency=currency))}</td>"
            f"<td>{escape(profit_text)}</td>"
            "</tr>"
        )

    if not rows:
        return '<p class="empty">거래 내역이 없습니다.</p>'

    return (
        "<table><thead><tr><th>시간</th><th>종목</th><th>방향</th><th>수량</th><th>가격</th><th>손익</th>"
        "</tr></thead><tbody>"
        + "".join(rows)
        + "</tbody></table>"
    )


def _curve_points(curve: Any) -> List[Tuple[str, float]]:
    if not isinstance(curve, dict):
        return []
    points: List[Tuple[str, float]] = []
    for date, value in sorted(curve.items()):
        try:
            points.append((str(date), float(value)))
        except (TypeError, ValueError):
            continue
    return points


def _ensure_mapping(value: Any) -> Dict[str, Any]:
    return value if isinstance(value, dict) else {}


def _detect_currency(result_data: dict[str, Any]) -> str:
    """결과 payload 에서 통화 판별: USD(미장) 또는 KRW(기본)."""
    assumptions = _ensure_mapping(result_data.get("assumptions"))
    input_settings = _ensure_mapping(result_data.get("input_settings"))
    currency = assumptions.get("currency") or result_data.get("currency")
    if str(currency or "").upper() == "USD":
        return "USD"
    for source in (assumptions, result_data, input_settings):
        if str(source.get("market") or "").lower() in ("us", "usa", "nasdaq", "nyse"):
            return "USD"
    return "KRW"


def _money(value: Any, signed: bool = False, currency: str = "KRW") -> str:
    number = _float(value)
    symbol = "$" if currency == "USD" else "₩"
    if currency == "USD" or abs(number) < 100:
        text = f"{symbol}{abs(number):,.2f}"
    else:
        text = f"{symbol}{abs(number):,.0f}"
    if signed and number > 0:
        return f"+{text}"
    if signed and number < 0:
        return f"-{text}"
    return text if number >= 0 else f"-{text}"


def _pct(value: Any) -> str:
    number = _float(value)
    sign = "+" if number > 0 else ""
    return f"{sign}{number:.2f}%"


def _num(value: Any, digits: int) -> str:
    return f"{_float(value):.{digits}f}"


def _float(value: Any) -> float:
    try:
        return float(value)
    except (TypeError, ValueError):
        return 0.0
