"""Read-only checks: no job store, workspace, candles or broker access."""
import json
from pathlib import Path

import yaml
from jsonschema import Draft202012Validator
from kis_backtest.core.param_resolver import resolve_document
from kis_backtest.file.loader import StrategyYamlLoader
from kis_backtest.file.normalization import normalize_document
from kis_backtest.file.schema import KisStrategyFile
from pydantic import ValidationError

from .schemas import BacktestRunRequest
from .service import LeanBacktestError, normalize_interval, prepare_lean_strategy

SCHEMA = json.loads(Path(__file__).with_name('generated_strategy_schema.json').read_text())


def check_error(exc):
    text = str(exc)
    if isinstance(exc, ValidationError):
        error = exc.errors()[0]
        path = '.'.join(str(part) for part in error['loc'])
        text = str(error.get('ctx', {}).get('error', error['msg']))
    else:
        path = 'document'
    head, separator, detail = text.partition(': ')
    if separator and head.replace('_', '').isalnum() and head.upper() == head:
        code = head
        path = detail.split(':', 1)[0].split('=', 1)[0]
    else:
        code = 'DOCUMENT_INVALID'
    return {'code': code, 'path': path, 'message': text}


def validate_document(source):
    raw = yaml.load(source, Loader=StrategyYamlLoader)
    # Existing ordered normalization precedes structural schema validation.
    normalized = normalize_document(raw)
    error = next((error for error in Draft202012Validator(SCHEMA).iter_errors(normalized)
                  if not (list(error.absolute_path)[:1] == ['risk']
                          or list(error.absolute_path)[-1:] in (['scope'], ['write_mode']))), None)
    if error is not None:
        path = '.'.join(str(part) for part in error.absolute_path) or 'document'
        raise ValueError(f'DOCUMENT_SCHEMA_INVALID: {path}: {error.message}')
    KisStrategyFile.model_validate(normalized)
    resolve_document(normalized, {})
    error = next(Draft202012Validator(SCHEMA).iter_errors(normalized), None)
    if error is not None:
        path = '.'.join(str(part) for part in error.absolute_path) or 'document'
        raise ValueError(f'DOCUMENT_SCHEMA_INVALID: {path}: {error.message}')


def check_strategy(body):
    source = body.get('yaml', '')
    try:
        validate_document(source)
    except (yaml.YAMLError, ValueError, TypeError, AttributeError) as exc:
        return {'document': {'valid': False, 'first_error': check_error(exc)}}
    result = {'document': {'valid': True}}
    if body.get('validation_mode') != 'execution':
        return result
    context = body.get('context') or {}
    execution = {'target': 'lean', 'status': 'needs_context'}
    result['execution'] = execution
    if any(not context.get(key) for key in ('symbols', 'start_date', 'end_date', 'interval', 'market', 'venue')):
        return result
    us_minutes = (str(context['market']).strip().lower() == 'us'
                  and normalize_interval(str(context['interval'])).endswith('m'))
    if not context.get('session') and not (us_minutes and context.get('session') is None):
        return result
    try:
        fields = {**context, 'yaml_content': source,
                  'param_overrides': context.get('params', context.get('param_overrides', {}))}
        request = BacktestRunRequest.model_validate(fields)
        prepare_lean_strategy(source, request)
        execution['status'] = 'supported'
    except (yaml.YAMLError, ValueError, LeanBacktestError) as exc:
        execution.update(status='unsupported', first_error=check_error(exc))
    return result
