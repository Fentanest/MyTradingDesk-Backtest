# Intraday Validation Overview

## Recommended Read Order
- `validation/OVERVIEW.md` -> 전체 현재 상태 확인
- `validation/reports/README.md` -> 최근 run 흐름 확인
- 최신 report markdown -> `/work/validation/reports/20260606T_doc_core_execute_r2/report.md`
- `validation/baselines/DASHBOARD.md` -> committed 기준선 확인
- `validation/comparisons/DASHBOARD.md` -> baseline 대비 회귀 이력 확인

## Current Snapshot
- **Validation dir**: `/work/validation`
- **Latest report**: `20260606T_doc_core_execute_r2`
- **Latest executed report**: `20260606T_doc_core_execute_r2`
- **Latest baseline**: `20260606T_doc_core_execute_r2`
- **Latest comparison**: `20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute`

## Counts
- **Reports**: `2`
- **Baselines**: `2`
- **Comparisons**: `1`
- **Passing comparisons**: `1`
- **Failing comparisons**: `0`
- **Report status counts**:
  - `failed`: `1`
  - `passed`: `1`
- **Baseline status counts**:
  - `failed`: `1`
  - `passed`: `1`

## Dashboards
- **Reports root**: `validation/reports/README.md`
- **Baselines**: `validation/baselines/DASHBOARD.md`
- **Comparisons**: `validation/comparisons/DASHBOARD.md`

## Quick Links
- **Latest report markdown**: `/work/validation/reports/20260606T_doc_core_execute_r2/report.md`
- **Reports root dashboard**: `validation/reports/README.md`
- **Baselines dashboard**: `validation/baselines/DASHBOARD.md`
- **Comparisons dashboard**: `validation/comparisons/DASHBOARD.md`

## Common Commands
```bash
python apps/open-trading-api/backtester/validation/run_intraday_validation_pipeline.py \
  --start-date 2026-05-01 \
  --end-date 2026-05-31 \
  --pretty
```
```bash
python apps/open-trading-api/backtester/validation/check_intraday_validation_against_baseline.py --current /work/validation/reports/20260606T_doc_core_execute_r2 --baseline /work/validation/baselines/20260606T_doc_core_execute.json --pretty
```
```bash
python apps/open-trading-api/backtester/validation/publish_intraday_validation_artifacts.py --report-dir /work/validation/reports/20260606T_doc_core_execute_r2 --baselines-dir /work/validation/baselines --comparisons-dir /work/validation/comparisons --promote-baseline --pretty
```

## Latest Artifact Paths
- **Reports index**: `/work/validation/reports/index.json`
- **Latest baseline snapshot**: `/work/validation/baselines/20260606T_doc_core_execute_r2.json`
- **Latest comparison artifact**: `/work/validation/comparisons/20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute.json`

## Recent Top-Level Items

| Kind | Name | Status | Detail |
| --- | --- | --- | --- |
| Report | 20260606T_doc_core_execute_r2 | PASS | latest report dir |
| Baseline | 20260606T_doc_core_execute_r2 | PASS | latest committed baseline |
| Comparison | 20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute | PASS | latest committed comparison |
