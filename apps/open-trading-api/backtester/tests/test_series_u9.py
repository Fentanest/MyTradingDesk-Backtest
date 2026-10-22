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
from lean_backend.index_year import closed_years, visible_at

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
    years = closed_years(F14['months'], F14['as_of'])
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
        stamp = visible_at(row['ts'], '1y')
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


@pytest.mark.parametrize('case', F14['negative_cases'], ids=lambda c: c['id'])
def test_u9_year_rejections(case):
    rows, as_of = copy.deepcopy(F14['months'][:12]), F14['as_of']
    if case['id'] == 'eleven_months': rows.pop()
    elif case['id'] == 'duplicate_month': rows.append(rows[0])
    elif case['id'] == 'forming_year': as_of = rows[-1]['ts']
    else: rows[0]['source'] = 'legacy_unattributed'
    with pytest.raises(ValueError, match=case['error']): closed_years(rows, as_of)


def test_u9_target_and_forming_preflight():
    document = copy.deepcopy(F13['strategy'])
    document['strategy']['entry']['conditions'][0]['series_target'] = 'ndx'
    with pytest.raises(ValueError, match='SERIES_TARGET_UNSUPPORTED'):
        LeanCodeGenerator(schema(document), CodeGenConfig(interval='15m'))
    document = copy.deepcopy(F13['strategy'])
    document['strategy']['entry']['conditions'][0]['candle_reference'] = 'forming'
    with pytest.raises(ValueError, match='HISTORICAL_FORMING_UNSUPPORTED'):
        LeanCodeGenerator(schema(document), CodeGenConfig(interval='15m'))


@pytest.mark.asyncio
async def test_u9_canonical_year_reader_consumption_only(tmp_path):
    path = tmp_path / 'candle-store/index/us/M/SPI@SPX.csv'
    path.parent.mkdir(parents=True)
    root = tmp_path
    (root / 'shared/market-calendar').mkdir(parents=True)
    (root / 'shared/market-calendar/market-ledger.json').write_text('authority')
    content = [','.join(map(str, [r['ts'], *r['ohlcv'], r['source'], r['price_basis']])) for r in F14['months']]
    raw = b'{}'
    raw_hash = hashlib.sha256(raw).hexdigest()
    raw_ref = f'candle-ingestion/provider-raw/{raw_hash}.json'
    (root / raw_ref).parent.mkdir(parents=True)
    (root / raw_ref).write_bytes(raw)
    proof = {'coordinate': path.relative_to(root).as_posix(), 'source': 'ls', 'price_basis': 'adjusted',
             'row_content_hashes': [hashlib.sha256(c.encode()).hexdigest() for c in content],
             'provider_proofs': [{'provider': 'ls', 'endpoint_tr': 't3518', 'http_status': 200,
                                  'response_at': '2025-01-02T00:00:00Z', 'end_proof': {'kind': 'short_page', 'rows':36, 'requested':100},
                                  'raw_response_ref': raw_ref, 'response_hash': raw_hash}]}
    payload = json.dumps(proof, sort_keys=True, separators=(',', ':')).encode()
    proof_id = hashlib.sha256(payload).hexdigest()
    proof_path = root / 'candle-ingestion/row-proofs' / f'{proof_id}.json'
    proof_path.parent.mkdir(parents=True)
    proof_path.write_bytes(payload)
    lines = [c + ',' + proof_id + ',' + hashlib.sha256((hashlib.sha256(c.encode()).hexdigest() + proof_id).encode()).hexdigest() for c in content]
    path.write_text('\n'.join(lines))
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
        datetime.fromtimestamp(visible_at(row['ts'], '1y'), UTC).strftime('%Y%m%d %H:%M:%S') for row in F14['expected']]
    assert path.read_bytes() == before
    assert not (tmp_path / 'candle-store/index/us/Y').exists()

    # Existing u28c Rust settlement regression: 2026-09-07 week, Friday 20:10 KST (after the KRX after-market).
    label, settled = 1788739200, 1789125000
    def clock_response(request):
        assert request.url.path == '/internal/candles/auxiliary-visibility'
        assert json.loads(request.content)['labels'] == [label]
        return httpx.Response(200, json={'timestamps': {str(label): settled}})
    clock_store = HistoricalCandleStore(tmp_path, 'http://calendar', transport=httpx.MockTransport(clock_response))
    row = SimpleNamespace(time=datetime.fromtimestamp(label, UTC).replace(tzinfo=None))
    projected = await visible_rows(clock_store, [row], 'kospi', '1w', '1m',
                                   datetime(2026,9,7).date(), datetime(2026,9,11).date())
    assert projected == [(row, settled)]
