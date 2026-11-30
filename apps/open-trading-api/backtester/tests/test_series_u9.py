"""F13/F14: executable generated expressions and the canonical consumption reader."""
import ast
import copy
import hashlib
import json
import math
import os
import textwrap
from collections import deque
from datetime import UTC, datetime
from pathlib import Path
from types import SimpleNamespace

import httpx
import pytest
import yaml
from kis_backtest.codegen.generator import (
    CodeGenConfig,
    LeanCodeGenerator,
    resolve_runtime_benchmark_targets,
)
from kis_backtest.file.loader import StrategyFileLoader
from lean_backend.auxiliary import availability, prepare, visible_rows
from lean_backend.historical_store import HistoricalCandleStore
from lean_backend.index_year import years_from_months

ROOT = Path(__file__).resolve().parents[4]
F13 = json.loads((ROOT / 'contracts/strategy/fixtures/F13-series.json').read_text())
F14 = json.loads((ROOT / 'contracts/strategy/fixtures/F14-index-year.json').read_text())


def save_trace(name, data):
    if folder := os.environ.get('P6_U9_TRACE_DIR'):
        Path(folder, name).write_text(json.dumps(data, indent=2, allow_nan=False))


def schema(document):
    return StrategyFileLoader.load_schema_from_string(yaml.safe_dump(document))


def test_u9_f13_generated_source_values_offsets_and_boundaries():
    traces = []
    for case in F13['cases']:
        document = copy.deepcopy(F13['strategy'])
        for stage in ('entry', 'exit'):
            condition = document['strategy'][stage]['conditions'][0]
            condition.update(series_target=case['target'], series_timeframe=case['timeframe'])
        gen = LeanCodeGenerator(schema(document), CodeGenConfig(interval='15m'))
        gen.generate(['005930'], '2025-01-01', '2026-02-01')
        key = gen._series_key(case['target'], case['timeframe'])
        stub = SimpleNamespace(symbols=['s'], indicators={'s': {}}, prev_values={'s': {}},
                               series_symbols={'s': {key: 'aux'}}, series_px={'s': {}}, value_history={'s': {}})
        scope = {'self': stub, 'symbol': 's', 'math': math, 'deque': deque}
        exec(textwrap.dedent(gen._generate_indicator_init()[0]), scope)
        # Class-indented helper source is extracted by dedenting first.
        for node in ast.parse(textwrap.dedent(gen._generate_history_helper())).body:
            exec(compile(ast.Module(body=[node], type_ignores=[]), '<generated history>', 'exec'), scope)
            setattr(stub, node.name, lambda *args, _fn=scope[node.name]: _fn(stub, *args))
        bars = []
        for row in case['bars']:
            bar = SimpleNamespace(time=datetime.fromtimestamp(row['ts'], UTC).replace(tzinfo=None))
            assert availability(bar, case['target'], case['timeframe'], '15m') == row['visible_at']
            bars.append(SimpleNamespace(Time=row['visible_at'], **dict(zip(('Open','High','Low','Close','Volume'), row['ohlcv']))))
        trace, cursor = [], 0
        for stamp, expected in zip(case['probes'], case['expected']):
            while cursor < len(bars) and bars[cursor].Time <= stamp:
                data = {'aux': bars[cursor]}
                class Slice(dict):
                    def ContainsKey(self, k): return k in self
                scope['data'] = Slice(data)
                exec(textwrap.dedent(gen._generate_series_blocks()), scope)
                cursor += 1
            scope.update(bar=SimpleNamespace(Close=999), price=999)
            exec(textwrap.dedent(gen._generate_indicator_values()), scope)
            signals = [False, False]
            if cursor:
                for i, condition in enumerate((gen.schema.entry, gen.schema.exit)):
                    exec(textwrap.dedent(gen._generate_single_condition(condition, 'signal')), scope)
                    signals[i] = bool(scope['signal_signal'])
            value = scope['aux_volume']
            actual = {'source_ts': bars[cursor-1].Time if cursor else None,
                      'value': value if math.isfinite(value) else None, 'signals': signals}
            assert actual == expected
            trace.append(actual)
        traces.append({'id': case['id'], 'trace': trace})
    save_trace('lean-f13.json', traces)


def test_u9_f14_year_and_benchmark_generated_formula():
    years = years_from_months(F14['months'])
    assert years == F14['expected']
    document = copy.deepcopy(F13['strategy'])
    document['strategy']['indicators'] = [{'id': 'beta', 'alias': 'aux_volume', 'params': {'period': 2}}]
    for stage in ('entry', 'exit'):
        document['strategy'][stage]['conditions'][0].update(series_target='self', series_timeframe='context')
    gen = LeanCodeGenerator(schema(document), CodeGenConfig(market='us', interval='1y'))
    code = gen.generate(['AAPL'], '2022-01-01', '2026-01-01')
    algorithm = next(n for n in ast.parse(code).body if isinstance(n, ast.ClassDef) and n.name == 'Algorithm')
    method = next(n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name == '_update_benchmark_indicator')
    scope = {'math': math}
    exec(compile(ast.Module(body=[method], type_ignores=[]), '<generated beta>', 'exec'), scope)
    stub = SimpleNamespace(indicators={'s': {}}, benchmark_target_by_symbol={'AAPL': {'aux_volume': 'spx'}}, benchmark_latest={})
    init = {'self': stub, 'symbol': 's', 'symbol_str': 'AAPL', 'deque': deque}
    exec(textwrap.dedent(gen._generate_indicator_init()[0]), init)
    values = []
    for row, asset in zip(years, (110., 130., 150.)):
        stamp = availability(SimpleNamespace(time=datetime.fromtimestamp(row['ts'], UTC)), 'spx', '1y', '1m')
        stub.benchmark_latest['spx'] = (stamp, row['ohlcv'][3])
        scope['_update_benchmark_indicator'](stub, 's', 'aux_volume', stamp, asset, False)
        value = stub.indicators['s']['aux_volume']
        values.append(value if math.isfinite(value) else None)
    assert values[:2] == [None, None]
    assert values[2] == pytest.approx(F14['expected_beta'][2], rel=1e-9, abs=1e-9)
    save_trace('lean-f14.json', {'years': years, 'beta': values})
    # Same-timeframe non-self scope must still subscribe on the auxiliary clock.
    for stage in ('entry', 'exit'):
        document['strategy'][stage]['conditions'][0].update(series_target='comp', series_timeframe='1y')
    scoped = LeanCodeGenerator(schema(document), CodeGenConfig(market='us', interval='1y'))
    scoped_code = scoped.generate(['AAPL'], '2022-01-01', '2026-01-01')
    assert scoped._benchmark_targets[('AAPL', 'aux_volume')] == 'spx@1y'
    assert '.aux.csv' in scoped_code
    assert 'krx_properties' not in scoped_code
    ast.parse(scoped_code)


def test_year_from_months_checks_only_calculation_meaning():
    assert years_from_months([]) == []  # Actual absence; never invent an annual zero candle.
    rows = copy.deepcopy(F14['months'][:12])
    for case in F14['received_cases']:
        received = copy.deepcopy(F14['months'][:case['month_count']])
        for row in received:
            if 'year' in case:
                row['ts'] = int(datetime.fromtimestamp(row['ts'], UTC).replace(year=case['year']).timestamp())
            if 'source' in case:
                row['source'] = case['source']
        assert years_from_months(received) == [case['expected']], case['id']
    # Received months are used as they are: a missing month, an open year or an
    # unattributed source no longer rejects the year.
    assert years_from_months(rows[:11])[0]['ohlcv'][3] == rows[10]['ohlcv'][3]
    unattributed = copy.deepcopy(rows)
    unattributed[0]['source'] = 'legacy_unattributed'
    assert len(years_from_months(unattributed)) == 1
    with pytest.raises(ValueError, match='YEAR_MONTHS_DUPLICATE'):
        years_from_months(rows + [rows[0]])
    bad = copy.deepcopy(rows)
    bad[0]['ohlcv'][2] = -1
    with pytest.raises(ValueError, match='YEAR_PRICE_INVALID'):
        years_from_months(bad)


def test_c1_period_clock_matches_rust(tmp_path):
    from lean_backend.auxiliary import availability
    ts = lambda y, m, d: int(datetime(y, m, d, tzinfo=UTC).timestamp())
    bar = lambda y, m, d: SimpleNamespace(time=datetime(y, m, d))
    # US month 2026-11 (EST): nothing closed before ET 16:00 on 11-30, then the value.
    et_close = ts(2026, 11, 30) + 21 * 3600
    assert availability(bar(2026, 11, 1), 'spx', '1mo', '15m') == et_close
    # Domestic 11-30 daily on an intraday base: UTC 16:00 of the date; same for a week/month end.
    assert availability(bar(2026, 11, 30), 'self', '1d', '15m', 'krx') == ts(2026, 11, 30) + 16 * 3600
    assert availability(bar(2026, 9, 7), 'kospi', '1w', '1m') == ts(2026, 9, 13) + 16 * 3600  # Rust u28c settlement
    assert availability(bar(2026, 11, 1), 'kospi', '1mo', '1m') == ts(2026, 11, 30) + 16 * 3600
    # On a daily base the period is visible at its last date's own bar (no next-day delay).
    assert availability(bar(2026, 11, 1), 'spx', '1mo', '1d') == et_close
    assert availability(bar(2026, 1, 1), 'spx', '1y', '1d') == ts(2026, 12, 31) + 21 * 3600


def test_u9_target_and_forming_preflight():
    document = copy.deepcopy(F13['strategy'])
    document['strategy']['entry']['conditions'][0]['series_target'] = 'ndx'
    with pytest.raises(ValueError, match='SERIES_TARGET_UNSUPPORTED'):
        LeanCodeGenerator(schema(document), CodeGenConfig(interval='15m'))
    document = copy.deepcopy(F13['strategy'])
    document['strategy']['entry']['conditions'][0]['candle_reference'] = 'forming'
    gen = LeanCodeGenerator(schema(document), CodeGenConfig(interval='15m'))
    ast.parse(gen.generate(['005930'], '2025-01-01', '2025-02-01'))


@pytest.mark.asyncio
async def test_u9_canonical_year_reader_consumption_only(tmp_path):
    path = tmp_path / 'candle-store/index/us/M/SPI@SPX.csv'
    path.parent.mkdir(parents=True)
    # Received monthly rows only: no ledger, row proof or provider raw page exists.
    path.write_text('\n'.join(','.join(map(str, [r['ts'], *r['ohlcv'], r['source'], r['price_basis']])) for r in F14['months']))
    before = path.read_bytes()
    store = HistoricalCandleStore(tmp_path, 'http://unused')
    bars = await store.fetch_index(market='us', symbol='spx', timeframe='1y',
                                   start_date=datetime(2022,1,1).date(), end_date=datetime(2024,12,31).date())
    assert len(bars) == 3
    assert path.read_bytes() == before
    await prepare(store, SimpleNamespace(data_dir=tmp_path / 'workspace'), ['005930'],
                  [('spx', '1y')], '1d', datetime(2022,1,1).date(), datetime(2024,12,31).date())
    projected = (tmp_path / 'workspace/auxiliary' / LeanCodeGenerator._series_key('spx', '1y') / '005930.csv').read_text().splitlines()
    assert [line.split(',')[0] for line in projected] == [
        datetime.fromtimestamp(row['ts'], UTC).strftime('%Y') + '1231 21:00:00' for row in F14['expected']]
    assert path.read_bytes() == before
    assert not (tmp_path / 'candle-store/index/us/Y').exists()


@pytest.mark.asyncio
async def test_c_empty_monthly_year_is_absent_but_partial_year_retains_real_value(tmp_path):
    from datetime import date
    def reject(request):
        raise AssertionError(f'unexpected transport: {request.url}')
    path = tmp_path/'data/candle-store/index/us/M/SPI@SPX.csv'
    path.parent.mkdir(parents=True)
    path.write_text('')
    store = HistoricalCandleStore(tmp_path/'data','http://unused',transport=httpx.MockTransport(reject))
    kwargs = dict(market='us',symbol='spx',timeframe='1y',start_date=date(2025,1,1),end_date=date(2025,12,31))
    assert await store.fetch_index(**kwargs) == []
    workspace = SimpleNamespace(data_dir=tmp_path/'output')
    with pytest.raises(ValueError,match='SERIES_INPUT_UNAVAILABLE: spx@1y') as failure:
        await prepare(store,workspace,['AAPL'],[('spx','1y')],'1y',kwargs['start_date'],kwargs['end_date'],equity_market='us')
    from lean_backend.http_errors import user_error
    for error_path in ('preflight','job'):
        code, message = user_error(str(failure.value), error_path)
        assert code == 'SERIES_INPUT_UNAVAILABLE'
        assert '비교에 필요한 캔들이 부족합니다' in message
    assert not workspace.data_dir.exists()  # No fabricated auxiliary row.
    stamp = int(datetime(2025,3,1,tzinfo=UTC).timestamp())
    path.write_text(f'{stamp},10,12,9,11,7\n')
    bars = await store.fetch_index(**kwargs)
    assert [(b.time,b.open,b.high,b.low,b.close,b.volume) for b in bars] == [(datetime(2025,1,1),10,12,9,11,7)]
    await prepare(store,workspace,['AAPL'],[('spx','1y')],'1y',kwargs['start_date'],kwargs['end_date'],equity_market='us')
    output = workspace.data_dir/'auxiliary'/LeanCodeGenerator._series_key('spx','1y')/'aapl.csv'
    columns = output.read_text().strip().split(',')
    assert columns[0] == '20251231 21:00:00'
    assert tuple(map(float,columns[1:])) == (10.,12.,9.,11.,7.)
