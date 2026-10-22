"""SPL contract 1.2 LEAN route: F15~F18 `lean` expectations before any job; 1.2 risk round trip."""
import copy
import json
import re
from pathlib import Path
from unittest.mock import AsyncMock, Mock

import pytest
import yaml
from kis_backtest.file.loader import StrategyFileLoader
from kis_backtest.file.saver import StrategyFileSaver
from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import LeanBacktestError
from lean_service_backtest_harness_support import build_backtest_service

FIXTURES = Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures'


def _cases():
    out = []
    for name in ('F15-protect-exit', 'F16-daily-buys', 'F17-bull-partial-sell'):
        for case in json.loads((FIXTURES / f'{name}.json').read_text())['cases']:
            out.append((case['id'], case['document'], case['lean']))
    documents = {c['id']: c['document'] for c in json.loads((FIXTURES / 'F18-scope-write-reject.json').read_text())['cases']}
    for case in json.loads((FIXTURES / 'F18-scope-write-reject.expected.json').read_text())['cases']:
        out.append((case['id'], documents[case['id']], case['expected']['lean']))
    return out


@pytest.mark.asyncio
@pytest.mark.parametrize('case_id,document,lean', _cases(), ids=[c[0] for c in _cases()])
async def test_spl_lean_route_before_job(case_id, document, lean, tmp_path):
    service = build_backtest_service(tmp_path)
    service.jobs.create = AsyncMock()
    service._run_job = AsyncMock()
    service._prepare_workspace = Mock(side_effect=AssertionError('must not prepare workspace'))
    request = BacktestRunRequest(yaml_content=yaml.safe_dump(document), symbols=['005930'],
                                 start_date='2026-07-01', end_date='2026-07-02', broker='kiwoom')
    if lean.get('result') == 'accepted_existing_semantics':
        await service.submit(request)
        service.jobs.create.assert_awaited_once()
        return
    with pytest.raises(LeanBacktestError) as error:
        await service.submit(request)
    expected = lean['code'] + (f": {lean['path']}" if 'path' in lean else '')
    # 경로 경계까지 비교(risk.trailing_stop 이 risk.trailing_stop.percent 에 맞지 않게), 「: 상세」 허용.
    assert re.search(re.escape(expected) + r'(?![\w.\[])', str(error.value)), (case_id, str(error.value))
    if lean['code'] == 'LEAN_PROTECT_LEDGER_UNSUPPORTED':
        assert '이 전략은 Rust 재생 엔진으로 실행' in str(error.value)
    service.jobs.create.assert_not_called()
    service._run_job.assert_not_called()


def test_spl_risk_fields_round_trip(tmp_path):
    for case_id, document, _ in [c for c in _cases() if not c[0].startswith('F18')]:  # valid 1.2 documents
        original = StrategyFileLoader.load_from_string(yaml.safe_dump(document))
        reloaded = StrategyFileLoader.load(StrategyFileSaver.save(original, tmp_path / f'{case_id}.kis.yaml'))
        assert reloaded.version == '1.2'
        assert reloaded.risk.model_dump(exclude_none=True) == document['risk'], case_id


def test_spl_first_error_order_and_integer_rule():
    """semantics.md 「검사 순서·첫 오류」: 옛 키 → 기존 구조 → RISK_FIELD_INVALID → STATE; 5.0 은 정수."""
    base = json.loads((FIXTURES / 'F15-protect-exit.json').read_text())['cases'][0]['document']

    def load(risk, **strategy):
        doc = json.loads(json.dumps(base))
        doc['risk'] = risk
        doc['strategy'].update(strategy)
        return StrategyFileLoader.load_from_string(yaml.safe_dump(doc))

    with pytest.raises(ValueError, match='RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit'):
        load({'adaptive_exit': {'enabled': False}, 'stop_loss': {'enabled': True, 'typo': 1}})
    with pytest.raises(ValueError, match=re.escape('RISK_FIELD_INVALID: risk.max_daily_buys_per_symbol')):
        load({'max_daily_buys_per_symbol': 2.5}, state={'scope': 'strategy'})
    regime = {'enabled': True, 'bull_floor': 40, 'regime_lookback': 5.0, 'rsi_period': 2, 'trend_period': 3}
    assert load({'regime_guard': regime, 'max_daily_buys_per_symbol': 2.0}).risk.regime_guard['regime_lookback'] == 5.0


@pytest.mark.asyncio
async def test_s7b_f04_lean_preflight(tmp_path):
    """SPL-S7b U11 F04: LEAN 생성 전 검사. 원문 F04 는 Rust 전용 부분으로 거부, 지표 참조 부분
    (indicators + entry; Rust 쪽 u2_tests/spl_tests 와 같은 도출)은 수용되어 작업이 만들어진다."""
    raw = yaml.safe_load((FIXTURES / 'F04-indicator-references.kis.yaml').read_text())
    derived = copy.deepcopy(raw)
    for key in ('builder_mode', 'graph', 'state', 'trading', 'exit'):
        derived['strategy'].pop(key)
    for key in ('risk', 'watch_bot', 'ui'):
        derived.pop(key)
    for document, accepted in ((raw, False), (derived, True)):
        service = build_backtest_service(tmp_path / str(accepted))
        service.jobs.create = AsyncMock()
        service._run_job = AsyncMock()
        service._prepare_workspace = Mock(side_effect=AssertionError('must not prepare workspace'))
        request = BacktestRunRequest(yaml_content=yaml.safe_dump(document, allow_unicode=True), symbols=['005930'],
                                     start_date='2026-07-01', end_date='2026-07-02', broker='kiwoom')
        if accepted:
            await service.submit(request)
            service.jobs.create.assert_awaited_once()
        else:
            with pytest.raises(LeanBacktestError, match=re.escape('LEAN_TRADING_UNSUPPORTED: strategy.trading')):
                await service.submit(request)
            service.jobs.create.assert_not_called()
