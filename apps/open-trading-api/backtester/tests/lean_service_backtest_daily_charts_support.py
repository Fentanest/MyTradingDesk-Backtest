from __future__ import annotations


def build_fake_daily_charts() -> dict[str, object]:
    return {
        "Strategy Equity": {
            "series": {
                "Equity": {
                    "values": [
                        [1714521600, 100000000, 0, 0, 100000000],
                        [1714608000, 101000000, 0, 0, 101000000],
                        [1714694400, 112000000, 0, 0, 112000000],
                    ]
                }
            }
        }
    }
