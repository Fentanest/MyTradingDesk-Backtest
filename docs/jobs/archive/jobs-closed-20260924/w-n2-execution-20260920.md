# W-N2 실행 지시 — 워치봇 폼의 세션 필수 조건 정합화 · 2026-09-20

- 정본: `docs/jobs/todo/three-week-remediation-plan-20260920.md` v1.3 §3.3 T-N2·§4 W-N2, N2 정본 §9(`docs/jobs/todo/n2-session-engine-plan-20260904.md`). 구현 허가 있음. 실행자 Sol(`gpt-5.6-sol`), 검수 Astra, 판정 Claude. 착수 조건: W-R01 커밋 뒤 clean 작업트리(기준 HEAD를 보고에 기록).
- 문제: 서버는 모든 신규·수정·실행 잡에 `market_session`을 요구한다(`watch_bot/market.rs:98-121`, 호출자 `control.rs:57`·`manager_api.rs:870`·`evaluation.rs:342`·`decision.rs:252`). UI는 quote_tick 트리거일 때만 차단·필수 라벨(`lib/watch-bot/runtime-events.ts:138`, `components/board/watch-bot/WatchBotJobForm.tsx:800`, `useWatchBotJobFormState.ts` 검증). 재현: `docs/reviews/three-week-review-20260920/n2-ui-repro.mjs`(빈 세션 bar_close/session_open/session_close → reasons=[]).

## 바꿀 것
1. `runtime-events.ts`의 세션 검사를 트리거 종류와 무관하게 적용(빈 `marketSession`이면 차단 사유 추가, 허용 어휘 검사는 기존 `watchBotSessionOptions(market)` 유지).
2. `WatchBotJobForm.tsx:800` 필수 라벨을 항상 "(필수)"로, `useWatchBotJobFormState.ts` 검증에 같은 조건 반영(생성·수정·시작 경로 모두).
3. legacy 잡(빈/미상 세션)은 수정 요구 안내 문구를 보여주고 저장·시작을 막는다(서버 422와 같은 문구 계열). market 불일치·기존 차단 사유 보존.


4. **통합 회귀(W-R01 full에서 발견, 범위 이관)**: Python 계약 `apps/open-trading-api/backtester/tests/test_intraday_document_time_window_guard_execution_surface.py::test_document_time_window_guard_execution_surface`(:86)가 `watch_bot/evaluation.rs`에 `is_new_entry_window_open(` 호출을 기대하지만, N2 §1~10 통합 뒤 평가 경로는 `helpers.rs:124/131`의 두 함수 중 `is_new_entry_window_open_at_minutes(`(:1831)만 호출하고 그 결과로 신규 진입을 `Blocked`(:1954)한다. **guard 의미는 보존됐는지 코드로 확인**(신규 진입만 막고 청산은 계속, 세션 컨텍스트 기반)한 뒤, 계약 검사를 현행 호출 이름과 "guard가 주문 결정보다 선행"하는 검사로 갱신한다. guard가 실제로 약해졌다면 계약을 낮추지 말고 복원한다. 근거·판단을 보고에 적는다.

## 바꾸지 말 것
서버 검증·세션 어휘(J/NX/UN·daytime/premarket/regular/after)·legacy migration·payload 형식(`job-payload.ts:188` 항상 전송)·다른 묶음 파일.

## 검증
- 반례 3종(`n2-ui-repro.mjs` 재실행: 빈 세션 bar_close/session_open/session_close → reasons 비어 있지 않음) + quote_tick 기존 동작 유지 + 유효 세션 통과.
- 폼 단위 테스트(기존 + 신설) PASS, `tsc --noEmit`, ESLint 오류 0.
- E2E: 폼 생성/수정/시작에서 세션 미선택 차단 desktop 1440 + mobile 390(기존 격리 Playwright, 실제 열람 캡처 저장 경로 기록).

## 완료·보고·커밋
보고 `docs/jobs/todo/w-n2-implementation-report-20260920.md`. 이 묶음의 **제품·테스트·설정 파일만** 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지).
