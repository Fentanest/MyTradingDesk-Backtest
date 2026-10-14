#!/usr/bin/env python3
"""Rebuild packaged native parity wire from the reviewed catalog and raw assets.

Case expectations remain authored inputs. This generator only refreshes the
wire and read metadata; it asserts the declared entry fields before writing.
"""
import json
import tempfile
from pathlib import Path
from datetime import datetime
import official_calendar as official
import nxt_calendar as calendar

contract=Path(__file__).resolve().parents[1]/'apps/open-trading-api/contracts/candle-slot-contract.json'
path=contract.parent/'fixtures/official-calendar/parity.json'
parity=json.loads(path.read_bytes())
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    generation=official.bootstrap(root,contract)
    official.validate(generation,root,contract)
    index={(e['venue'],e['date']):e for e in generation['entries']}
    for case in parity['cases']:
        actual=index[case['venue'],case['date']]
        assert all(actual[k]==v for k,v in case['expected'].items()),case
    parity['wire']=generation
    for case in parity['read_cases']:
        case['expected']=official.decision(generation,case['venue'],case['date'],datetime.fromisoformat(case['now']))
    path.write_bytes(calendar.encode(parity))
