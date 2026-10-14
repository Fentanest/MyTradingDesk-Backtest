#!/usr/bin/env python3
"""Freeze the HTML5 named-character table used by C1's Python html.unescape.

Reader implementation data, not an exchange authority or wire-schema change.
Unicode entity mappings are derived from the Python standard library (PSF).
"""
import argparse
from html.entities import html5
import json
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__)
p.add_argument('--check',action='store_true')
a=p.parse_args()
path=Path(__file__).resolve().parents[1]/'apps/open-trading-api/core-engine-rust/src/official_calendar_html_entities.json'
raw=(json.dumps(html5,sort_keys=True,ensure_ascii=False,separators=(',',':'))+'\n').encode()
if a.check:
    if path.read_bytes()!=raw:raise SystemExit('official HTML5 entity table drift')
else:path.write_bytes(raw)
