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

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    for target in TARGETS:
        if args.check:
            if not target.is_file() or target.read_bytes() != SOURCE.read_bytes():
                raise SystemExit(f'schema mirror differs: {target.relative_to(ROOT)}')
        else:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(SOURCE.read_bytes())
