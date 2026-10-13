# STOP5 ⑤ — Ruff UP/I baseline 동결과 검사 편입 (정본 v1, 2026-09-24, Claude Fable 5.1)

- 모드: `plan-and-implement`(todo 종결 캠페인 §C-3, 사용자 「전부 시작」). 초안 `stop5-plan-drafts-20260923.md` ⑤ 의 권장안을 채택.
- 결정: **autofix 일괄 적용 안 함**, 현재 위반 5,060건(9/23 실측: context 398 · open-trading-api 4,099 · TradingAgents 563)은 baseline 으로 동결하고 **새 위반만 실패**. CI/validate 에서 실패로 막는다(경고 아님). TradingAgents 는 upstream 동기화 충돌 때문에 기존 F/B baseline 방식과 같게 둔다.
- 기준 소스: main `70de7484`.

## 요구사항
1. **기존 검사기 `scripts/check-validation-warning-baseline.py` + `scripts/validation-warning-baseline.json`(schema_version·captured_at_head·baselines) 을 확장**한다(새 스크립트 금지): 대상 3영역의 `ruff check --select UP,I --output-format json` 결과를 (파일, 규칙, 코드 문맥 해시) 키로 같은 manifest 의 새 도구 항목(예: `ruff-upi`, 영역별)과 대조해 **baseline 에 없는 위반만** 실패(exit 1). 줄 번호 이동에 견디게 줄 번호는 키에 넣지 않는다.
2. baseline 생성 명령(`--write-baseline`)과 검사 명령(`--check`) 분리. baseline 파일은 커밋한다.
3. 검사기 자체 테스트: 0건 경계(baseline 비었을 때 새 위반 1건 → 실패), 기존 위반은 통과, baseline 에 있는데 사라진 항목은 「stale」 로 보고(실패 아님, 정리 권고).
4. `scripts/validate-all.sh` 의 정적 검사 단계에 편입(baseline·full 모두). 기존 TradingAgents F/B 검사와 충돌 없이.
5. 문서: `docs/verification-guide.md` 항목 추가, CHANGELOG.

## 완료 기준
- 새 위반 1건을 임의로 넣으면 validate 정적 단계가 실패하고, 제거하면 통과(증거 로그).
- 현재 소스에서 `--check` exit 0, 선택 건수 = 5,060 부근(실측값 기록).
- 도구 단위 테스트 통과.

## 손댈 코드
- `scripts/check-validation-warning-baseline.py`(도구/영역 확장), `scripts/validation-warning-baseline.json`(UP/I 영역 3개 baseline 추가), 기존 검사기 테스트 위치(착수 조사에서 확인, 없으면 `tests/tooling/`).
- `scripts/validate-all.sh`(정적 단계), 기존 TradingAgents ruff baseline 검사기(경로는 착수 조사에서 확인).
