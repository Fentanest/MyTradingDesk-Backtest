# Intraday Validation Baselines Dashboard

- **Overview**: `validation/OVERVIEW.md`

## Current Snapshot
- **Baselines dir**: `/work/validation/baselines`
- **Total baselines**: `2`
- **Latest baseline**: `20260606T_doc_core_execute_r2`
- **Latest baseline status**: `PASS`
- **Latest report dir**: `/work/validation/reports/20260606T_doc_core_execute_r2`
- **Status counts**:
  - `failed`: `1`
  - `passed`: `1`

## Recent Baselines

| Baseline | Status | Promoted at | Strategy count | Report dir |
| --- | --- | --- | --- | --- |
| 20260606T_doc_core_execute_r2 | PASS | 2026-06-05T16:44:38.281652+00:00 | 104 | /work/validation/reports/20260606T_doc_core_execute_r2 |
| 20260606T_doc_core_execute | FAIL | 2026-06-05T16:34:43.938591+00:00 | 104 | /work/validation/reports/20260606T_doc_core_execute |

## Latest Baseline Artifact
- **Snapshot path**: `/work/validation/baselines/20260606T_doc_core_execute_r2.json`
- **Source report dir**: `/work/validation/reports/20260606T_doc_core_execute_r2`

## Common Commands
```bash
python apps/open-trading-api/backtester/validation/index_intraday_validation_baselines.py \
  --baselines-dir apps/open-trading-api/backtester/validation/baselines \
  --pretty
```
```bash
python apps/open-trading-api/backtester/validation/check_intraday_validation_against_baseline.py --current /abs/path/to/report_dir --baseline /work/validation/baselines/20260606T_doc_core_execute_r2.json --pretty
```
```bash
python apps/open-trading-api/backtester/validation/promote_intraday_validation_baseline.py \
  --report-dir /abs/path/to/report_dir \
  --baselines-dir apps/open-trading-api/backtester/validation/baselines \
  --pretty
```
