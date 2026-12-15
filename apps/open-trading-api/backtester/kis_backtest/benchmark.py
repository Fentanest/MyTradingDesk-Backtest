"""Result benchmarks; coordinates/identity match Rust ResultBenchmark."""

INTRADAY_TIMEFRAMES = ("1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m")

# target id -> (store code, label, store market dir, market, currency, session)
_TARGETS = {
    "kospi": ("001", "KOSPI", "krx", "kr", "KRW", "J"),
    "kospi200": ("101", "KOSPI 200", "krx", "kr", "KRW", "J"),
    "kosdaq": ("301", "KOSDAQ", "krx", "kr", "KRW", "J"),
    "spx": ("SPI@SPX", "S&P 500", "us", "us", "USD", "regular"),
    "comp": ("NAS@IXIC", "NASDAQ Composite", "us", "us", "USD", "regular"),
}
_ALLOWED = {"krx": ("kospi", "kospi200", "kosdaq"), "us": ("spx", "comp")}


def _identity(target: str, timeframe: str) -> dict:
    code, label, store, market, currency, session = _TARGETS[target]
    return dict(market=market, id=target, label=label, currency=currency, session=session,
                source=f"candle-store/index/{store}/{timeframe}/{code}.csv")


RESULT_BENCHMARKS = {
    "krx": _identity("kospi", "D"),
    "kosdaq": _identity("kosdaq", "D"),
    "us": _identity("spx", "D"),
}


def normalize_benchmark_target(raw: str | None) -> str | None:
    """`None`/``""``/`auto` mean 'pick by market' (not recorded), like Rust."""
    value = (raw or "").strip().lower()
    return None if value in ("", "auto") else value


def interval_timeframe(interval: str) -> str | None:
    """Store timeframe of a backtest interval: `D`, one of the nine minute frames, or None."""
    normalized = (interval or "1d").strip().lower()
    if normalized in ("", "1d", "d", "day", "daily"):
        return "D"
    if normalized == "1h":
        return "60m"
    return normalized if normalized in INTRADAY_TIMEFRAMES else None


def resolve_result_benchmark(
    market: str,
    symbols: list[str],
    symbol_markets: dict[str, str] | None,
    interval: str = "1d",
    benchmark_target: str | None = None,
) -> dict | None:
    """Same rule as Rust `ResultBenchmark::resolve`.

    기본: 미장 SPX · 요청 종목 전부 KOSDAQ 이면 KOSDAQ · 그 외 국장 KOSPI.
    명시 `benchmark_target` 이 그 시장의 지수가 아니면 ValueError(BENCHMARK_TARGET_INVALID).
    미장 S&P 500 분봉은 미제공이라 None 이며 NASDAQ Composite 로 대신하지 않는다.
    """
    store = "us" if market == "us" else "krx"
    timeframe = interval_timeframe(interval)
    if timeframe is None:
        return None
    explicit = normalize_benchmark_target(benchmark_target)
    if explicit is not None:
        if explicit not in _ALLOWED[store]:
            raise ValueError(
                f"BENCHMARK_TARGET_INVALID: {'미장' if store == 'us' else '국장'} 시장의 비교 지수로 "
                f"쓸 수 없는 값입니다: {explicit} (가능: auto, {', '.join(_ALLOWED[store])})")
        target = explicit
    elif store == "us":
        target = "spx"
    else:
        markets = symbol_markets or {}
        all_kosdaq = bool(symbols) and all(
            markets.get(symbol.strip().upper(), "").upper() == "KOSDAQ" for symbol in symbols)
        target = "kosdaq" if all_kosdaq else "kospi"
    if store == "us" and target == "spx" and timeframe != "D":
        return None
    return _identity(target, timeframe)


def result_benchmark_by_id(benchmark_id: str) -> dict | None:
    return next((item for item in RESULT_BENCHMARKS.values() if item["id"] == benchmark_id), None)
