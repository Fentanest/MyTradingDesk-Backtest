"""Default result benchmarks; coordinates/identity match Rust ResultBenchmark."""

RESULT_BENCHMARKS = {
    "krx": dict(market="kr", id="kospi", label="KOSPI", currency="KRW", session="J",
                source="candle-store/index/krx/D/001.csv"),
    "kosdaq": dict(market="kr", id="kosdaq", label="KOSDAQ", currency="KRW", session="J",
                   source="candle-store/index/krx/D/301.csv"),
    "us": dict(market="us", id="spx", label="S&P 500", currency="USD", session="regular",
               source="candle-store/index/us/D/SPI@SPX.csv"),
}


def resolve_result_benchmark(market: str, symbols: list[str], symbol_markets: dict[str, str] | None) -> dict:
    """미장 SPX · 요청 종목 전부 KOSDAQ 이면 KOSDAQ · 그 외 국장(KOSPI·혼합·미확인) KOSPI.

    Rust `ResultBenchmark::for_symbols` 와 같은 규칙이다.
    """
    if market == "us":
        return RESULT_BENCHMARKS["us"]
    markets = symbol_markets or {}
    if symbols and all(markets.get(symbol.strip().upper(), "").upper() == "KOSDAQ" for symbol in symbols):
        return RESULT_BENCHMARKS["kosdaq"]
    return RESULT_BENCHMARKS["krx"]


def result_benchmark_by_id(benchmark_id: str) -> dict | None:
    return next((item for item in RESULT_BENCHMARKS.values() if item["id"] == benchmark_id), None)
