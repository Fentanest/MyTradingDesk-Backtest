"""BT #104: direct unit tests for shared metrics, canonical read/receipt and the HTML report."""
import hashlib
import json

import pytest
from kis_mcp.report_html import render_backtest_report
from lean_backend import shared_metrics
from lean_backend.canonical_read import read_canonical_text
from lean_backend.canonical_receipt import check_receipt


def sha(value):
    return hashlib.sha256(value if isinstance(value, bytes) else value.encode()).hexdigest()


def test_shared_metrics_return_drawdown_and_empty_boundaries():
    result = shared_metrics.compute({'2024-01-01': 100.0, '2024-01-02': 120.0, '2024-01-03': 90.0}, 100.0, '1d')
    assert result['basic']['total_return'] == -10.0
    assert result['basic']['max_drawdown'] == 25.0
    assert result['basic']['start_equity'] == 100.0 and result['basic']['end_equity'] == 90.0
    assert result['samples'] == 3
    assert shared_metrics.compute({}, 100.0, '1d') == {}


def test_shared_metrics_zero_capital_and_flat_curve_do_not_divide_by_zero():
    zero = shared_metrics.compute({'a': 0.0, 'b': 0.0}, 0.0, '1d')
    assert zero['basic']['total_return'] == 0.0 and zero['basic']['annual_return'] == 0.0
    assert zero['basic']['max_drawdown'] == 0.0
    flat = shared_metrics.compute({'a': 100.0, 'b': 100.0, 'c': 100.0}, 100.0, '1d')
    assert flat['risk'] == {'sharpe_ratio': 0.0, 'sortino_ratio': 0.0, 'calmar_ratio': 0.0}


def test_shared_metrics_periods_per_year_by_interval():
    assert shared_metrics.periods_per_year('1d') == 252.0
    assert shared_metrics.periods_per_year('1w') == 52.0
    assert shared_metrics.periods_per_year('30m') == 252.0 * 13
    assert shared_metrics.periods_per_year('xm') == 252.0
    assert shared_metrics.periods_per_year('') == 252.0


def test_canonical_read_plain_file_and_row_hash(tmp_path):
    cols = ['2024-01-02', '1', '2', '0', '1', '10', '0', '0']
    content = sha(','.join(cols))
    good = ','.join(cols + ['x', sha(content + 'x')])
    path = tmp_path / 'a.csv'
    path.write_text(good + '\n')
    assert read_canonical_text(path) == good + '\n'
    path.write_text(good.rsplit(',', 1)[0] + ',' + '0' * 64 + '\n')
    with pytest.raises(ValueError, match='row_hash'):
        read_canonical_text(path)


def test_canonical_read_torn_wal_tail_is_pending_not_accepted(tmp_path):
    store = tmp_path / 'candle-store'
    csv = store / 'kr' / 'x.csv'
    csv.parent.mkdir(parents=True)
    csv.write_text('a,b\n')
    coordinate = csv.relative_to(store.parent).as_posix()
    wal = tmp_path / 'candle-ingestion/wal' / (sha(coordinate) + '.wal')
    wal.parent.mkdir(parents=True)
    wal.write_bytes(b'NCW2short')
    with pytest.raises(ValueError, match='recovery_pending'):
        read_canonical_text(csv)


def test_canonical_read_without_wal_or_receipt_reads_body(tmp_path):
    store = tmp_path / 'candle-store'
    csv = store / 'kr' / 'x.csv'
    csv.parent.mkdir(parents=True)
    csv.write_text('a,b\n')
    assert read_canonical_text(csv) == 'a,b\n'


def test_receipt_absent_ledger_is_allowed_and_damaged_binding_is_rejected(tmp_path):
    check_receipt(tmp_path, 'candle-store/kr/x.csv', b'body')
    namespace = tmp_path / 'candle-ingestion/series-ledger-v2'
    namespace.mkdir(parents=True)
    (namespace / 'ACTIVE.json').write_text(json.dumps({'ledger_epoch': 'not-hex'}))
    with pytest.raises(ValueError, match='recovery_conflict'):
        check_receipt(tmp_path, 'candle-store/kr/x.csv', b'body')
    (namespace / 'ACTIVE.json').write_text('{"a":1,"a":2}')
    with pytest.raises(ValueError, match='recovery_conflict'):
        check_receipt(tmp_path, 'candle-store/kr/x.csv', b'body')


def test_report_html_escapes_text_and_formats_currency():
    data = {'metrics': {'basic': {}}, 'trades': [
        {'time': '2024-01-02', 'symbol': '<script>alert(1)</script>', 'direction': 'buy', 'quantity': 3,
         'price': 12345, 'profit': 500},
    ]}
    html = render_backtest_report('<b>t&t</b>', data)
    assert '<script>alert(1)</script>' not in html and '&lt;script&gt;' in html
    assert '<title>&lt;b&gt;t&amp;t&lt;/b&gt;</title>' in html
    assert '₩12,345' in html and '+₩500' in html
    us = render_backtest_report('t', {**data, 'currency': 'USD'})
    assert '$12,345.00' in us and '+$500.00' in us and '₩' not in us.split('<table', 1)[1]
    assert '거래 내역이 없습니다.' in render_backtest_report('t', {'trades': 'bad'})
