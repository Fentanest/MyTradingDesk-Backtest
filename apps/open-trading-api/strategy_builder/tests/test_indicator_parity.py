"""Indicator parity guard — builder must use the same smoothing and seed as
the live Rust runtime (core-engine-rust/src/indicators.rs).

Before the R5 fix the builder used ewm(span=period) (alpha=2/(period+1)),
which made builder-preview RSI diverge from live execution by >10 points.
The later cross-runtime audit also found that pandas ``ewm(alpha=1/period)``
uses a first-value seed while Rust uses a period-SMA seed. These tests pin both
the Wilder alpha and the seed, then make Python and Rust read one golden fixture.

Run: .venv-tests/bin/python -m pytest apps/open-trading-api/strategy_builder/tests/test_indicator_parity.py
"""
from __future__ import annotations

import os
import sys
import json
from pathlib import Path

import numpy as np
import pandas as pd

sys.path.insert(0, os.path.abspath(os.path.join(os.path.dirname(__file__), "..")))

from core import indicators as ind  # noqa: E402

PARITY_FIXTURE = (
    Path(__file__).resolve().parents[2] / "tests" / "fixtures" / "indicator-parity"
)


def _make_df(n: int = 120, seed: int = 7) -> pd.DataFrame:
    rng = np.random.default_rng(seed)
    close = 100 + np.cumsum(rng.normal(0, 1, n))
    high = close + np.abs(rng.normal(0, 0.5, n))
    low = close - np.abs(rng.normal(0, 0.5, n))
    return pd.DataFrame(
        {
            "open": close,
            "high": high,
            "low": low,
            "close": close,
            "volume": rng.integers(1_000, 10_000, n).astype(float),
        }
    )


def _wilder_sma_seed(series: pd.Series, period: int) -> pd.Series:
    """Reference Rust Wilder recursion with a period-SMA seed."""
    values = series.to_numpy(dtype=float)
    out = np.full(values.size, np.nan)
    if period <= 0 or values.size < period:
        return pd.Series(out, index=series.index)
    out[period - 1] = values[:period].mean()
    for i in range(period, values.size):
        out[i] = (out[i - 1] * (period - 1) + values[i]) / period
    return pd.Series(out, index=series.index)


def test_rsi_uses_wilder_alpha() -> None:
    df = _make_df()
    period = 14
    delta = df["close"].diff()
    gain = delta.where(delta > 0, 0.0).iloc[1:]
    loss = (-delta).where(delta < 0, 0.0).iloc[1:]
    avg_gain = _wilder_sma_seed(gain, period).reindex(df.index)
    avg_loss = _wilder_sma_seed(loss, period).reindex(df.index)
    rs = avg_gain / avg_loss
    expected = 100 - (100 / (1 + rs))
    expected = expected.where(avg_loss != 0, 100.0)

    got = ind.calc_rsi(df, period)
    pd.testing.assert_series_equal(
        got.reset_index(drop=True),
        expected.reset_index(drop=True),
        check_names=False,
    )


def test_rsi_is_not_ema_span() -> None:
    """Guard: the old buggy ewm(span) RSI must differ materially, so a
    regression to span can never silently pass the Wilder test above."""
    df = _make_df()
    period = 14
    delta = df["close"].diff()
    gain = delta.where(delta > 0, 0.0)
    loss = (-delta).where(delta < 0, 0.0)
    span_rsi = 100 - (
        100
        / (
            1
            + gain.ewm(span=period, adjust=False).mean()
            / loss.ewm(span=period, adjust=False).mean()
        )
    )
    got = ind.calc_rsi(df, period)
    # steady-state divergence between Wilder and span must be large (>1 pt)
    max_diff = float(np.nanmax(np.abs(got.to_numpy()[60:] - span_rsi.to_numpy()[60:])))
    assert max_diff > 1.0, f"RSI no longer distinguishable from ewm(span); diff={max_diff}"


def test_atr_uses_wilder_alpha() -> None:
    df = _make_df()
    period = 14
    high, low, close = df["high"], df["low"], df["close"]
    tr = pd.concat(
        [high - low, (high - close.shift(1)).abs(), (low - close.shift(1)).abs()],
        axis=1,
    ).max(axis=1)
    expected = _wilder_sma_seed(tr, period)

    got = ind.calc_atr(df, period)
    pd.testing.assert_series_equal(
        got.reset_index(drop=True),
        expected.reset_index(drop=True),
        check_names=False,
    )


def test_adx_uses_wilder_alpha() -> None:
    df = _make_df()
    period = 14
    high, low = df["high"], df["low"]
    plus_dm = high.diff()
    minus_dm = -low.diff()
    plus_dm = plus_dm.where((plus_dm > minus_dm) & (plus_dm > 0), 0.0)
    minus_dm = minus_dm.where((minus_dm > plus_dm) & (minus_dm > 0), 0.0)
    tr = pd.concat(
        [high - low, (high - df["close"].shift(1)).abs(), (low - df["close"].shift(1)).abs()],
        axis=1,
    ).max(axis=1)
    tr_s = _wilder_sma_seed(tr.iloc[1:], period).reindex(df.index)
    plus_s = _wilder_sma_seed(plus_dm.iloc[1:], period).reindex(df.index)
    minus_s = _wilder_sma_seed(minus_dm.iloc[1:], period).reindex(df.index)
    plus_di = 100 * plus_s / tr_s
    minus_di = 100 * minus_s / tr_s
    dx = 100 * (plus_di - minus_di).abs() / (plus_di + minus_di)
    start = df.index.get_loc(dx.first_valid_index())
    expected = _wilder_sma_seed(dx.iloc[start:], period).reindex(df.index)

    got = ind.calc_adx(df, period)
    pd.testing.assert_series_equal(
        got.reset_index(drop=True),
        expected.reset_index(drop=True),
        check_names=False,
    )


def test_beta_alpha_runtime_fixture_matches_approved_contract() -> None:
    fixture = pd.read_csv(
        Path(__file__).resolve().parents[2] / "tests" / "fixtures" / "beta-alpha-runtime.csv",
        index_col="timestamp",
    )
    asset = pd.DataFrame({"close": fixture["asset_close"]}, index=fixture.index)
    benchmark = fixture["benchmark_close"].dropna()

    beta = ind.calc_beta(asset, benchmark, period=3)
    alpha = ind.calc_alpha(asset, benchmark, period=3)

    # Missing timestamp 300 and invalid price 600 are not forward-filled and do
    # not advance the valid return window. These constants are also asserted by
    # the Rust runtime from this same CSV fixture.
    assert np.isnan(beta.loc[300])
    assert np.isnan(beta.loc[600])
    assert abs(beta.loc[500] - (-0.6285714285714287)) < 1e-9
    assert abs(alpha.loc[500] - 8.42857142857143) < 1e-9
    assert abs(beta.loc[700] - (-0.3666666666666667)) < 1e-9
    assert abs(alpha.loc[700] - 8.166666666666666) < 1e-9


def _ref_ema_sma_seed(values: np.ndarray, period: int) -> np.ndarray:
    """Reference SMA-seeded EMA matching core-engine-rust indicators.rs::ema."""
    n = values.size
    out = np.full(n, np.nan)
    valid = np.where(~np.isnan(values))[0]
    if valid.size < period or period <= 0:
        return out
    start = int(valid[0])
    k = 2.0 / (period + 1.0)
    seed = start + period - 1
    out[seed] = values[start : start + period].mean()
    for i in range(seed + 1, n):
        out[i] = values[i] * k + out[i - 1] * (1.0 - k)
    return out


def test_ema_uses_sma_seed() -> None:
    df = _make_df()
    period = 12
    expected = _ref_ema_sma_seed(df["close"].to_numpy(dtype=float), period)
    got = ind.calc_ema(df, period).to_numpy(dtype=float)
    np.testing.assert_allclose(got, expected, atol=1e-9, equal_nan=True)


def test_macd_line_and_signal_match_runtime() -> None:
    df = _make_df()
    fast, slow, sig = 12, 26, 9
    close = df["close"].to_numpy(dtype=float)
    line_ref = _ref_ema_sma_seed(close, fast) - _ref_ema_sma_seed(close, slow)
    np.testing.assert_allclose(
        ind.calc_macd(df, fast, slow, sig).to_numpy(dtype=float),
        line_ref,
        atol=1e-9,
        equal_nan=True,
    )
    np.testing.assert_allclose(
        ind.calc_macd_signal(df, fast, slow, sig).to_numpy(dtype=float),
        _ref_ema_sma_seed(line_ref, sig),
        atol=1e-9,
        equal_nan=True,
    )


def test_bollinger_uses_population_std() -> None:
    df = _make_df()
    period = 20
    mid = df["close"].rolling(period).mean()
    pop_std = df["close"].rolling(period).std(ddof=0)
    pd.testing.assert_series_equal(
        ind.calc_bb_upper(df, period, 2.0).reset_index(drop=True),
        (mid + 2.0 * pop_std).reset_index(drop=True),
        check_names=False,
    )
    pd.testing.assert_series_equal(
        ind.calc_bb_lower(df, period, 2.0).reset_index(drop=True),
        (mid - 2.0 * pop_std).reset_index(drop=True),
        check_names=False,
    )


def test_stochastic_flat_range_is_50() -> None:
    flat = pd.DataFrame(
        {
            "open": [10.0] * 20,
            "high": [10.0] * 20,
            "low": [10.0] * 20,
            "close": [10.0] * 20,
            "volume": [1.0] * 20,
        }
    )
    k = ind.calc_stochastic_k(flat, 14)
    assert float(k.iloc[-1]) == 50.0


def test_python_indicators_match_shared_cross_runtime_golden_csv() -> None:
    """The Rust unit test reads these exact two files as the other half."""
    df = pd.read_csv(PARITY_FIXTURE / "ohlcv.csv")
    golden = json.loads((PARITY_FIXTURE / "expected.json").read_text(encoding="utf-8"))
    series = {
        "sma_10": ind.calc_ma(df, 10),
        "ema_10": ind.calc_ema(df, 10),
        "rsi_14": ind.calc_rsi(df, 14),
        "atr_14": ind.calc_atr(df, 14),
        "adx_14": ind.calc_adx(df, 14),
        "macd": ind.calc_macd(df),
        "macd_signal": ind.calc_macd_signal(df),
        "bb_upper_20": ind.calc_bb_upper(df, 20, 2.0),
        "bb_lower_20": ind.calc_bb_lower(df, 20, 2.0),
        "stoch_k_14": ind.calc_stochastic_k(df, 14),
        "roc_10": ind.calc_roc(df, 10),
    }
    indices = golden["indices"]
    for name, expected in golden["values"].items():
        actual = series[name].iloc[indices].to_numpy(dtype=float)
        wanted = np.array([np.nan if value is None else value for value in expected])
        np.testing.assert_allclose(actual, wanted, rtol=0, atol=1e-9, equal_nan=True)
