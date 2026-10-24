"""Read-only trash visibility shared by LEAN and ledger projections."""
from __future__ import annotations

import json
from pathlib import Path


def is_trashed(data_root: Path, market: str, symbol: str) -> bool:
    symbol = symbol.strip().upper()
    if market not in {'kr', 'us'} or not symbol or len(symbol) > (12 if market == 'kr' else 16) or '..' in symbol or any(not (c.isascii() and (c.isalnum() or c in '.-_')) for c in symbol):
        raise ValueError('휴지통 확인 불가')
    path = data_root / 'shared' / 'candle-trash' / f'{market}-{symbol}.json'
    try:
        record = json.loads(path.read_text(encoding='utf-8'))
    except FileNotFoundError:
        return False
    except (OSError, ValueError) as exc:
        raise ValueError('휴지통 확인 불가') from exc
    if not isinstance(record, dict) or record.get('market') != market or record.get('symbol') != symbol or record.get('state') not in {'trashed', 'deleting', 'deleted', 'restored'}:
        raise ValueError('휴지통 확인 불가')
    return record['state'] != 'restored'
