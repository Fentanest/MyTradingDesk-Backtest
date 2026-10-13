from __future__ import annotations


def build_fake_intraday_statistics() -> dict[str, object]:
    return {
        "Start Equity": "100000000",
        "End Equity": "101500000",
        "Net Profit": "1.50%",
        "Compounding Annual Return": "8.25%",
        "Drawdown": "1.10%",
        "Sharpe Ratio": "0.85",
        "Sortino Ratio": "1.10",
        "Calmar Ratio": "0.70",
        "Total Orders": "2",
        "Win Rate": "100.00%",
        "Loss Rate": "0.00%",
        "Average Win": "1.50%",
        "Average Loss": "0.00%",
        "Profit-Loss Ratio": "0.0",
        "Profit Factor": "0.0",
        "Expectancy": "1.50%",
        "Total Fees": "$100",
        "Portfolio Turnover": "22.00%",
        "Estimated Strategy Capacity": "0",
        "Drawdown Recovery": "3",
    }
