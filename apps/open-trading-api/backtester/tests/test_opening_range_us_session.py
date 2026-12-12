"""opening_range in generated LEAN code counts only bars inside the selected US session."""
import math
import textwrap
from datetime import datetime, timedelta
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader

SPEC = {'version': '1.1', 'metadata': {'name': 'orb'}, 'strategy': {
    'id': 'orb',
    'indicators': [{'id': 'opening_range', 'alias': 'orb', 'params': {'opening_bars': 3}}],
    'entry': {'logic': 'AND', 'conditions': [{'indicator': 'orb', 'output': 'high', 'operator': 'greater_than', 'value': 0}]},
    'exit': {'logic': 'AND', 'conditions': [{'indicator': 'orb', 'output': 'low', 'operator': 'less_than', 'value': 0}]}}}
NAN = {'high': math.nan, 'low': math.nan, 'mid': math.nan, 'range_pct': math.nan}


def generated(market, session, interval='5m'):
    schema = StrategyFileLoader.load_schema_from_string(yaml.safe_dump(SPEC))
    source = LeanCodeGenerator(schema, CodeGenConfig(market=market, session=session, interval=interval)) \
        .generate(['fixture'], '2024-07-01', '2024-07-03')
    start = source.index('# opening_range 세션')
    end = source.index("self.prev_values[symbol]['__custom_price_None'] = price", start)
    return source, textwrap.dedent(' ' * 12 + source[start:end])


def runner(market, session, interval='5m'):
    _, snippet = generated(market, session, interval)
    code = compile(snippet, '<opening_range>', 'exec')
    stub = SimpleNamespace(indicators={'s': {'orb__session': None, 'orb__count': 0, 'orb__range_high': math.nan,
                                              'orb__range_low': math.nan, 'orb': dict(NAN)}})
    def feed(visible, high, low):
        scope = {'self': stub, 'symbol': 's', 'ZoneInfo': ZoneInfo, 'timedelta': timedelta,
                 'bar': SimpleNamespace(Time=visible, High=high, Low=low)}
        exec(code, scope)
        return stub.indicators['s']['orb']
    return feed


def at(day, hour, minute, step=5):
    """Visible time (start + step) of the bar starting at ET ``day`` hour:minute."""
    return datetime(2024, 7, day, hour, minute) + timedelta(minutes=step)


def isnan(value):
    return all(math.isnan(v) for v in value.values())


def test_regular_ignores_premarket_and_starts_at_0930():
    feed = runner('us', 'regular')
    for hour, minute in [(4, 0), (8, 55), (9, 25)]:
        assert isnan(feed(at(1, hour, minute), 999.0, 1.0))      # premarket never counts
    assert isnan(feed(at(1, 9, 30), 12.0, 10.0))
    assert isnan(feed(at(1, 9, 35), 13.0, 11.0))
    frozen = feed(at(1, 9, 40), 12.5, 9.5)
    assert (frozen['high'], frozen['low']) == (13.0, 9.5)        # 09:30~09:40 only
    assert feed(at(1, 9, 45), 50.0, 0.5)['high'] == 13.0         # frozen after the opening bars
    assert isnan(feed(at(1, 16, 0), 999.0, 1.0))                 # after-hours bar leaves the window
    assert isnan(feed(at(2, 8, 0), 999.0, 1.0))                  # next day's premarket
    for minute, high in [(30, 20.0), (35, 21.0), (40, 19.0)]:
        out = feed(at(2, 9, minute), high, high - 1)
    assert (out['high'], out['low']) == (21.0, 18.0)


def test_premarket_opens_at_0400():
    feed = runner('us', 'premarket')
    assert isnan(feed(at(1, 3, 55), 999.0, 1.0))                 # daytime bar is outside premarket
    feed(at(1, 4, 0), 10.0, 9.0)
    feed(at(1, 4, 5), 11.0, 9.5)
    out = feed(at(1, 4, 10), 10.5, 8.5)
    assert (out['high'], out['low']) == (11.0, 8.5)
    assert isnan(feed(at(1, 9, 30), 999.0, 1.0))                 # regular bar is outside premarket


def test_daytime_starts_at_2000_and_survives_midnight():
    feed = runner('us', 'daytime')
    assert isnan(feed(at(1, 19, 55), 999.0, 1.0))                # after-hours bar is outside daytime
    feed(at(1, 23, 55), 10.0, 9.0)
    feed(at(2, 0, 0), 12.0, 9.5)                                  # crosses ET midnight, same trading date
    out = feed(at(2, 0, 5), 11.0, 8.0)
    assert (out['high'], out['low']) == (12.0, 8.0)
    out = feed(at(2, 0, 10), 99.0, 0.1)
    assert (out['high'], out['low']) == (12.0, 8.0)
    feed(at(2, 20, 0), 30.0, 29.0)                                # 20:00 starts the next trading date
    feed(at(2, 20, 5), 31.0, 28.0)
    out = feed(at(2, 20, 10), 30.5, 27.0)
    assert (out['high'], out['low']) == (31.0, 27.0)


def test_kr_and_daily_codegen_unchanged():
    for market, session, interval in [('krx', 'J', '5m'), ('us', 'regular', '1d')]:
        source, snippet = generated(market, session, interval)
        assert "session_key = bar.Time.strftime('%Y-%m-%d')" in snippet
        assert 'inside' not in snippet and 'stamp' not in snippet
    feed = runner('krx', 'J')
    feed(datetime(2024, 7, 1, 9, 5), 10.0, 9.0)
    feed(datetime(2024, 7, 1, 9, 10), 11.0, 9.5)
    out = feed(datetime(2024, 7, 1, 9, 15), 10.5, 8.5)
    assert (out['high'], out['low']) == (11.0, 8.5)
