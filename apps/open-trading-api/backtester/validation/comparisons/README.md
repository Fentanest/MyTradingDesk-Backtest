# Intraday Validation Comparisons

이 디렉터리는 committed baseline snapshot과 새로운 validation suite 결과를 비교한
JSON 산출물을 보관하는 용도입니다.

권장 naming:

- 현재 결과 report 이름이 `20260605T040000Z`
- 비교 기준 baseline 이름이 `20260605T030000Z`

이면 비교 파일은 아래처럼 저장합니다.

- `20260605T040000Z__vs__20260605T030000Z.json`

운영 흐름:

1. `run_intraday_validation_suite.py --execute`로 `validation/reports/<timestamp>/` 생성
2. `publish_intraday_validation_artifacts.py`로
   - baseline snapshot 승격
   - baseline 대비 comparison JSON 생성
3. 필요 시 comparison JSON도 함께 커밋해 baseline 변경 또는 회귀 판정 근거를 남김

- 최근 comparison 결과와 회귀 개수는 `DASHBOARD.md`에서 빠르게 확인합니다.
