"""Default result benchmarks; coordinates/identity match Rust ResultBenchmark."""

RESULT_BENCHMARKS = {
    "krx": dict(market="kr", id="kospi", label="KOSPI", currency="KRW", session="J",
                source="candle-store/index/krx/D/001.csv"),
    "us": dict(market="us", id="spx", label="S&P 500", currency="USD", session="regular",
               source="candle-store/index/us/D/SPI@SPX.csv"),
}
