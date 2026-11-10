#!/usr/bin/env python3
"""Package the canonical document schema in the existing service build contexts."""
import argparse
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'contracts/strategy/kis-strategy.schema.json'
TARGETS = (
    ROOT / 'apps/open-trading-api/core-engine-rust/src/generated/strategy-schema.json',
    ROOT / 'apps/open-trading-api/backtester/lean_backend/generated_strategy_schema.json',
)

SESSION_SOURCE = ROOT / 'apps/open-trading-api/contracts/us-session-contract.json'
SESSION_TARGET = ROOT / 'apps/open-trading-api/backtester/lean_backend/generated_us_session_contract.json'

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    for source, target in [(SOURCE, target) for target in TARGETS] + [(SESSION_SOURCE, SESSION_TARGET)]:
        if args.check:
            if not target.is_file() or target.read_bytes() != source.read_bytes():
                raise SystemExit(f'schema mirror differs: {target.relative_to(ROOT)}')
        else:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(source.read_bytes())
