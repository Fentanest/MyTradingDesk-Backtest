"""Explicit offline integration: RUN_REAL_LEAN_DEFAULTS=1 pytest this file.

Uses the installed LEAN image, current generated code, and synthetic inputs only.
It is deliberately outside default test_ discovery; no image download or service.
"""
import ast
import hashlib
import json
import math
import os
import subprocess
from datetime import datetime, timedelta
from pathlib import Path

import pytest
import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from lean_service_service_builder_support import build_test_service


def test_actual_lean_omitted_and_explicit_default_numeric_values(tmp_path):
    if os.environ.get('RUN_REAL_LEAN_DEFAULTS') != '1':
        pytest.skip('explicit offline LEAN integration opt-in')
    image = 'quantconnect/lean@sha256:a6dae7702a0762f3f6d7a9754c4e53e53b92f80a49db50161fed8e5dd94eaae4'  # = executor.DEFAULT_LEAN_IMAGE
    inspected = subprocess.run(['docker', 'image', 'inspect', image, '--format', '{{.Id}}'],
                               capture_output=True, text=True, check=True)
    image_id = inspected.stdout.strip()
    cases = json.loads((Path(__file__).parent / 'fixtures/indicator_defaults.json').read_text())
    assert len(cases) == 26
    aliases, indicators, conditions = {}, [], []
    for index, (indicator, params) in enumerate(cases.items()):
        aliases[indicator] = [f'default_{index}', f'explicit_{index}']
        for alias, values in zip(aliases[indicator], ({}, params)):
            indicators.append(dict(id=indicator, alias=alias, params=values))
            conditions.append(dict(indicator=alias, operator='greater_than', value=1e15))
    document = dict(version='1.2', metadata=dict(name='offline default numeric equivalence'),
                    strategy=dict(id='defaults_numeric', indicators=indicators,
                                  entry=dict(logic='AND', conditions=conditions)))
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), {})
    generator = LeanCodeGenerator(schema, CodeGenConfig(market='us', interval='1m', currency='USD'))
    code = generator.generate(['AAPL'], '2025-01-02', '2025-01-03')
    tree = ast.parse(code)
    algorithm = next(node for node in tree.body if isinstance(node, ast.ClassDef) and node.name == 'Algorithm')
    on_data = next(node for node in algorithm.body if isinstance(node, ast.FunctionDef) and node.name == 'OnData')
    on_end = next(node for node in algorithm.body if isinstance(node, ast.FunctionDef) and node.name == 'OnEndOfAlgorithm')
    export = '''
        import json
        def value(item):
            if isinstance(item, dict):
                return {key: value(part) for key, part in item.items()}
            if hasattr(item, 'Current'):
                return float(item.Current.Value) if item.IsReady else None
            return float(item)
        state = next(iter(self.indicators.values()))
        diagnostics = {key: {'ready': bool(getattr(item, 'IsReady', True)),
            'samples': int(getattr(item, 'Samples', -1))} for key, item in state.items()}
        with open('/Results/default-diagnostics.json', 'w') as stream:
            json.dump({'seen': getattr(self, '_probe_seen', 0), 'indicators': diagnostics,
                'last_primary_time': str(self._last_bar_time),
                'benchmark_times': {key: str(item[0]) for key, item in self.benchmark_latest.items()},
                'subscriptions': [{'symbol': config.Symbol.Value,
                    'data_zone': str(config.DataTimeZone), 'exchange_zone': str(config.ExchangeTimeZone)}
                    for config in self.SubscriptionManager.Subscriptions]}, stream)
        pairs = {name: [value(state[alias]) for alias in pair] for name, pair in ALIASES.items()}
        with open('/Results/default-values.json', 'w') as stream:
            json.dump({'seen': getattr(self, '_probe_seen', 0), 'pairs': pairs}, stream)
'''.replace('ALIASES', repr(aliases))
    lines = code.splitlines(keepends=True)
    # Insert into current generated methods without reformatting their source.
    for at, insertion in sorted([(on_end.end_lineno, export),
            (on_data.body[0].lineno-1, "        self._probe_seen = getattr(self, '_probe_seen', 0) + 1\n")], reverse=True):
        lines.insert(at, insertion)
    service = build_test_service(tmp_path, gateway=object())
    workspace = service._prepare_workspace('defaults-numeric')
    # Static LEAN metadata comes from this exact installed image, never host data.
    support_hashes = {}
    for relative in ('symbol-properties/symbol-properties-database.csv', 'market-hours/market-hours-database.json'):
        copied = subprocess.run(['docker', 'run', '--rm', '--network', 'none', '--read-only',
            '--cpus', '1', '--memory', '128m', '--pids-limit', '32', '--entrypoint', '/bin/cat',
            image_id, '/Lean/Data/' + relative], capture_output=True, timeout=30, check=True)
        target = workspace.data_dir / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(copied.stdout)
        support_hashes[relative] = hashlib.sha256(copied.stdout).hexdigest()
    algorithm_path = workspace.project_dir / 'main.py'
    algorithm_path.write_text(''.join(lines))
    starts = [datetime(2025, 1, day, 9, 30) for day in (2, 3)]
    primary, benchmark = [], []
    for index in range(780):
        stamp = starts[index//390] + timedelta(minutes=index%390)
        label = stamp.strftime('%Y%m%d %H:%M')
        close = 100 + index*.03 + math.sin(index*.1)*2
        primary.append(f'{label},{close-.1},{close+.7},{close-.9},{close},{100+index%31}')
        reference = 70 + index*.01 + math.cos(index*.07)
        benchmark.append(f'{label},{reference},{reference+.3},{reference-.2},{reference},300')
    for relative, rows in [('equity/usa/minute/aapl.csv', primary), ('index/us/1m/spx.csv', benchmark)]:
        path = workspace.data_dir / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text('\n'.join(rows)+'\n')
    config = {
        'algorithm-type-name': 'Algorithm', 'algorithm-language': 'Python',
        'algorithm-location': '/Algorithm/main.py', 'data-folder': '/Data',
        'results-destination-folder': '/Results', 'object-store-root': '/tmp/storage',
        'debugging': False, 'log-handler': 'ConsoleLogHandler',
        'messaging-handler': 'QuantConnect.Messaging.Messaging',
        'job-queue-handler': 'QuantConnect.Queues.JobQueue', 'api-handler': 'QuantConnect.Api.Api',
        'map-file-provider': 'QuantConnect.Data.Auxiliary.LocalDiskMapFileProvider',
        'factor-file-provider': 'QuantConnect.Data.Auxiliary.LocalDiskFactorFileProvider',
        'data-provider': 'QuantConnect.Lean.Engine.DataFeeds.DefaultDataProvider',
        'object-store': 'QuantConnect.Lean.Engine.Storage.LocalObjectStore',
        'data-aggregator': 'QuantConnect.Lean.Engine.DataFeeds.AggregationManager',
        'environments': {'backtesting': {
            'live-mode': False, 'setup-handler': 'QuantConnect.Lean.Engine.Setup.BacktestingSetupHandler',
            'result-handler': 'QuantConnect.Lean.Engine.Results.BacktestingResultHandler',
            'data-feed-handler': 'QuantConnect.Lean.Engine.DataFeeds.FileSystemDataFeed',
            'real-time-handler': 'QuantConnect.Lean.Engine.RealTime.BacktestingRealTimeHandler',
            'history-provider': 'QuantConnect.Lean.Engine.HistoricalData.SubscriptionDataReaderHistoryProvider',
            'transaction-handler': 'QuantConnect.Lean.Engine.TransactionHandlers.BacktestingTransactionHandler'}},
        'environment': 'backtesting'}
    config_path = workspace.project_dir / 'lean-config.json'
    config_path.write_text(json.dumps(config))
    name = f'bt-uncover-defaults-{os.getpid()}'
    command = ['docker', 'run', '--rm', '--name', name, '--network', 'none', '--read-only',
        '--cpus', '2', '--cpu-shares', '128', '--memory', '3g', '--pids-limit', '256',
        '--tmpfs', '/tmp:rw,exec,size=512m', '--tmpfs', '/Lean/Launcher/bin/Debug/storage:rw,size=32m',
        '-v', f'{workspace.project_dir}:/Algorithm:ro', '-v', f'{workspace.data_dir}:/Data:ro',
        '-v', f'{workspace.output_dir}:/Results',
        '-v', f'{config_path}:/Lean/Launcher/bin/Debug/config.json:ro',
        '--entrypoint', '/bin/sh', image_id, '-c',
        'exec nice -n 15 dotnet QuantConnect.Lean.Launcher.dll']
    try:
        result = subprocess.run(command, capture_output=True, text=True, timeout=180)
    except subprocess.TimeoutExpired:
        subprocess.run(['docker', 'rm', '-f', name], capture_output=True, timeout=30)
        raise
    log = workspace.output_dir / 'default-probe.log'
    log.write_text(result.stdout + result.stderr)
    print(f'actual_LEAN_artifacts={workspace.root}', flush=True)
    assert result.returncode == 0, log.read_text()[-8000:]
    output = workspace.output_dir / 'default-values.json'
    assert output.is_file(), log.read_text()[-8000:]
    observed = json.loads(output.read_text())
    assert observed['seen'] == len(primary), observed['seen']
    diagnostics = json.loads((workspace.output_dir / 'default-diagnostics.json').read_text())
    clocks = {(config['data_zone'], config['exchange_zone']) for config in diagnostics['subscriptions']}
    assert len(clocks) == 1, diagnostics['subscriptions']
    assert set(observed['pairs']) == set(cases)
    def compare(left, right):
        if isinstance(left, dict):
            assert set(left) == set(right)
            return sum(compare(left[key], right[key]) for key in left)
        assert left is not None and right is not None
        assert math.isfinite(left) and math.isfinite(right), (left, right)
        assert abs(left-right) <= 1e-12, (left, right)
        return 1
    counts = {indicator: compare(*pair) for indicator, pair in observed['pairs'].items()}
    assert all(count > 0 for count in counts.values())
    evidence = dict(image_id=image_id, generated_code_sha256=hashlib.sha256(algorithm_path.read_bytes()).hexdigest(),
                    artifact_root=str(workspace.root), support_hashes=support_hashes,
                    seen=observed['seen'], subscription_clocks=diagnostics['subscriptions'], finite_fields=counts,
                    pairs=observed['pairs'], argv=command, exit_code=result.returncode)
    target = os.environ.get('R_TEST_LEAN_DEFAULT_OUTPUT')
    if target:
        Path(target).write_text(json.dumps(evidence, indent=2)+'\n')
    print(f'actual_LEAN_default_pairs=26 finite_fields={sum(counts.values())}', flush=True)
