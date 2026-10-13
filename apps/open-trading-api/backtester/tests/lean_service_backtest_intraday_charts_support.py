from __future__ import annotations


def build_fake_intraday_charts() -> dict[str, object]:
    return {
        "Strategy Equity": {
            "series": {
                "Equity": {
                    "values": [
                        [1714525200, 100000000, 0, 0, 100000000],
                        [1714525500, 100700000, 0, 0, 100700000],
                        [1714525800, 101500000, 0, 0, 101500000],
                    ]
                }
            }
        }
    }
