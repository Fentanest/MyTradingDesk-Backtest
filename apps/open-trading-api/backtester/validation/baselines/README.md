# Intraday Validation Baselines

이 디렉터리는 `run_intraday_validation_suite.py --execute`로 생성된 실제 smoke 결과 중
승인된 기준 결과를 커밋 가능한 JSON snapshot으로 보관하는 곳입니다.

운영 흐름:

1. `validation/reports/<timestamp>/` 아래에 실행 결과를 생성합니다.
2. `promote_intraday_validation_baseline.py`로 해당 report를 baseline snapshot JSON으로 승격합니다.
3. 승격된 JSON을 이 디렉터리에 저장하고 커밋합니다.
4. 이후 새로운 smoke 결과는 `check_intraday_validation_against_baseline.py`로 최신 baseline과 비교합니다.

권장 규칙:

- 파일명은 UTC report 이름을 그대로 쓰는 편이 안전합니다.
  - 예: `20260605T030000Z.json`
- baseline snapshot은 `overall_status == passed`인 executed report만 승격합니다.
- 새로운 baseline을 승격할 때는 비교 결과 JSON도 함께 남겨 왜 baseline을 갱신했는지 추적합니다.
- 이 디렉터리는 committed source of truth이고, `validation/reports/`는 gitignored 실행 산출물입니다.
- 현재 기준선 목록과 최신 baseline 상태는 `DASHBOARD.md`에서 빠르게 확인합니다.
