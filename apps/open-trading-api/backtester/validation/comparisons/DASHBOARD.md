# Intraday Validation Comparisons Dashboard

- **Overview**: `validation/OVERVIEW.md`

## Current Snapshot
- **Comparisons dir**: `/work/validation/comparisons`
- **Total comparisons**: `1`
- **Passed**: `1`
- **Failed**: `0`
- **Latest comparison**: `20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute`

## Recent Comparisons

| Comparison | Passed | Regression count | Overall regressed | Baseline | Current |
| --- | --- | --- | --- | --- | --- |
| 20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute | PASS | 0 | NO | /work/validation/baselines/20260606T_doc_core_execute.json | /work/validation/reports/20260606T_doc_core_execute_r2 |

## Latest Comparison Artifact
- **Artifact path**: `/work/validation/comparisons/20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute.json`
- **Baseline path**: `/work/validation/baselines/20260606T_doc_core_execute.json`
- **Current path**: `/work/validation/reports/20260606T_doc_core_execute_r2`

## Common Commands
```bash
python apps/open-trading-api/backtester/validation/check_intraday_validation_against_baseline.py --current /work/validation/reports/20260606T_doc_core_execute_r2 --baseline /work/validation/baselines/20260606T_doc_core_execute.json --pretty
```
```bash
python apps/open-trading-api/backtester/validation/compare_intraday_validation_reports.py --baseline /work/validation/baselines/20260606T_doc_core_execute.json --current /work/validation/reports/20260606T_doc_core_execute_r2 --pretty
```
