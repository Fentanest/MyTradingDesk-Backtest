"""LEAN adapter for the core's offline strategy preparation and row selection."""
import json
import math
import os
import subprocess
from contextvars import ContextVar
from datetime import UTC, datetime, time
from pathlib import Path
from zoneinfo import ZoneInfo

current = ContextVar("preroll", default=None)
DAILY = {"1d", "1w", "1mo", "1y"}


def _prepare(**request):
    configured = os.getenv("CORE_ENGINE_PREPARE_BIN")
    target = Path(__file__).resolve().parents[2] / "core-engine-rust" / "target"
    paths = ([Path(configured)] if configured else []) + [
        target / profile / "core-engine-rust" for profile in ("release", "debug")
    ]
    binary = next((path for path in paths if path.is_file() and os.access(path, os.X_OK)), None)
    if binary is None:
        raise RuntimeError("preroll preparation binary unavailable: " + ", ".join(map(str, paths)))
    try:
        timeout = float(os.getenv("CORE_ENGINE_PREPARE_TIMEOUT", "60"))
    except ValueError:
        timeout = 0.0
    if not math.isfinite(timeout) or timeout <= 0:
        raise RuntimeError("CORE_ENGINE_PREPARE_TIMEOUT must be a positive number")
    try:
        result = subprocess.run(
            [str(binary), "--prepare-preroll"], input=json.dumps(request), text=True,
            capture_output=True, timeout=timeout,
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(f"preroll preparation timed out after {timeout:g}s") from exc
    if result.returncode:
        raise RuntimeError(result.stderr.strip() or f"preroll preparation failed (exit {result.returncode})")
    return json.loads(result.stdout)


def strategy_requirements(strategy_yaml, param_overrides, timeframe, market):
    return _prepare(operation="requirements", strategy_yaml=strategy_yaml,
                    param_overrides=param_overrides or {}, timeframe=timeframe, market=market)


def market_clock(market, timeframe):
    return UTC if timeframe in DAILY else ZoneInfo("America/New_York" if market == "us" else "Asia/Seoul")


class Preparation:
    def __init__(self, requirements, start, end, market, timeframe, session, as_of):
        self.series = self._by_coordinate(requirements["series"])
        self.benchmarks = self._by_coordinate(requirements["benchmarks"])
        self.clock = market_clock(market, timeframe)
        self.start = int(datetime.combine(start, time.min, self.clock).timestamp())
        self.end = int(datetime.combine(end, time(23, 59, 59), self.clock).timestamp())
        self.as_of = int(as_of.timestamp())
        self.data_start = start
        self.session = session
        self.diagnostics = []
        # (SYMBOL, target, timeframe) -> 실제 확정 선택 행 수(프리롤 포함, 달력 기대값 아님)
        self.available_bars: dict[tuple[str, str, str], int] = {}

    @staticmethod
    def _by_coordinate(items):
        return {(item["target"], item["timeframe"]): item["required_bars"] for item in items}

    def record_available(self, symbol, target, timeframe, count):
        self.available_bars[(symbol.upper(), target.lower(), timeframe)] = count

    def available_bars_for_symbol(self, symbol):
        """종목 하나가 보는 (target, timeframe) -> 확보 봉 수."""
        found = {}
        for (coord_symbol, target, timeframe), count in self.available_bars.items():
            if (target == "self" and coord_symbol == symbol.upper()) or (
                    target != "self" and coord_symbol == target.upper()):
                found[(target, timeframe)] = count
        return found

    def select(self, bars, market, symbol, timeframe, target, *, minute_end_label=False,
               benchmark_targets=()):
        zone = market_clock(market, timeframe)
        labels = [int(bar.time.replace(tzinfo=zone).timestamp()) for bar in bars]
        if benchmark_targets:
            required = max(self.benchmarks.get((name, timeframe), 0) for name in benchmark_targets)
        else:
            required = self.series.get((target.lower(), timeframe), 0)
        result = _prepare(
            operation="select", labels=labels, minute_end_label=minute_end_label,
            start=self.start, end=self.end, as_of=self.as_of, required_bars=required,
            coordinate=dict(market=market, symbol=symbol, timeframe=timeframe, target=target,
                            session="J" if market == "krx" else "regular" if timeframe in DAILY else self.session),
        )
        diag = result["diagnostic"]
        self.diagnostics.append(diag)
        selected = result["range"]
        available = result["available"]
        self.record_available(symbol, target, timeframe, len(available))
        if available:
            self.data_start = min(self.data_start, datetime.fromtimestamp(available[0], self.clock).date())
        return list(zip(bars[selected["start"]:selected["end"]], available, strict=True))
