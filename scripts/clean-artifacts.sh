#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

cd "$ROOT_DIR"

echo "Cleaning Python caches..."
find apps -type d -name "__pycache__" -prune -exec rm -rf {} +
find apps -type d -name ".pytest_cache" -prune -exec rm -rf {} +
find apps -type f -name "*.pyc" -delete

echo "Cleaning frontend build artifacts..."
find apps/open-trading-api -type d \( -name ".next" -o -name "dist" -o -name ".turbo" \) -prune -exec rm -rf {} +
find apps/open-trading-api -type f -name "tsconfig.tsbuildinfo" -delete

echo "Cleaning temporary test coverage artifacts..."
find . -maxdepth 3 -type f \( -name ".coverage" -o -name "coverage-final.json" \) -delete

echo "Done."
