"""Actual repair request bodies, with transport replaced before construction."""
import importlib.util
import json
import sys
from datetime import datetime
from pathlib import Path
from types import SimpleNamespace

import pytest

ROOT = Path(__file__).resolve().parents[2]


def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / 'scripts' / filename)
    result = importlib.util.module_from_spec(spec)
    sys.modules[name] = result
    spec.loader.exec_module(result)
    return result


@pytest.mark.parametrize('tr,exchange,selector,clock', [
    ('t8412', 'K', 'Y', '090100'),
    ('t8452', 'K', 'Y', '090100'),
    ('t8452', 'N', ' ', '080100'),
    ('t8452', 'U', ' ', '160100'),
])
def test_repair_minute_request_keeps_the_purpose_and_received_values(tr, exchange, selector, clock):
    common = module('uncover_d8_w2', 'repair-w2-minute-gaps.py')
    client = object.__new__(common.LSClient)  # No env, credentials or coordinator construction.
    bodies, completed = [], []
    client.coordinator = SimpleNamespace(complete=lambda *args: completed.append(args))

    def post(payload, continuation, tr='t8452'):
        bodies.append(json.loads(json.dumps(payload)))
        return {'rsp_cd': '00000', tr + 'OutBlock': {}, tr + 'OutBlock1': [{
            'date': '20260910', 'time': clock, 'open': 100, 'high': 103,
            'low': 99, 'close': 102, 'jdiff_vol': 5}]}

    client.post = post
    if exchange == 'N':
        f4 = module('uncover_d8_f4', 'repair-f4-nxt-minute-gaps.py')
        rows, volume = f4.fetch_target(client, {'code': '005930', 'day': '2026-09-10'})
        assert volume == 5
    else:
        rows = client.minute_day('005930', '2026-09-10', exchange=exchange, tr=tr)
    assert len(bodies) == 1
    block = bodies[0][tr + 'InBlock']
    assert block['krx_mmk_gubun'] == selector
    assert len(block['krx_mmk_gubun']) == 1
    if tr == 't8452':
        assert block['exchgubun'] == exchange
    else:
        assert 'exchgubun' not in block
    stamp = int(datetime.strptime('20260910' + clock, '%Y%m%d%H%M%S').replace(tzinfo=common.KST).timestamp())
    assert rows == [f'{stamp},100,103,99,102,5']
    assert completed == [(tr, 'background-repair/backfill', '005930:20260910:1m')]
