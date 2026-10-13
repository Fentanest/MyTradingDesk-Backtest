"""U5 pre-job guard, separate from the frozen U3 capability decision."""
import re

import yaml
from kis_backtest.core.param_resolver import resolve_document
from kis_backtest.file.loader import StrategyYamlLoader

from .strategy_support import _walk


def validate_historical_sources(strategy_yaml, param_overrides=None):
    raw = yaml.load(strategy_yaml, Loader=StrategyYamlLoader) or {}
    resolved, _ = resolve_document(raw, param_overrides)
    strategy = resolved.get('strategy', {})
    has_session = False
    for section in ('entry', 'trading', 'exit', 'graph'):
        for path, mapping in _walk(strategy.get(section), f'strategy.{section}'):
            for key, value in mapping.items():
                if not isinstance(value, str):
                    continue
                source = key in ('indicator', 'compare_to')
                operand = key in ('type', 'left_type', 'right_type')
                expression = key in ('expression', 'write_expression')
                if ((source and value.startswith('fund.'))
                        or (operand and value == 'fundamental')
                        or (expression and re.search(r'\bfund\.', value))):
                    raise ValueError(f'HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE: {path}.{key}')
                has_session |= source and value.startswith('session.')
    return has_session


def validate_session_source(request, has_session, market):
    # The existing LEAN service prepares KRX or US regular bars. Other axes are
    # routed to Rust; never evaluate an NX/daytime request using those bars.
    expected = 'regular' if market == 'us' else 'J'
    if has_session and (request.session != expected or (market != 'us' and request.venue != 'krx')):
        raise ValueError('SERIES_INPUT_UNAVAILABLE: LEAN session source must match ' + expected)
