# W-N2 검수 지시 — Astra · 2026-09-20

- 역할: Codex Astra(`gpt-6-astra`) 결과 검수, 읽기 전용(제품 수정·커밋 금지). 판정 Claude.
- 대상: 커밋 `f51c3ff5bf6faa43f6c115cc77fc536f42139874`(W-N2, 10파일). 작업 공간이 다음 묶음으로 바뀔 수 있으므로 `git show f51c3ff5`·`git diff 01b678f7..f51c3ff5`로 고정 커밋을 읽고, 재현이 필요하면 `git worktree add`가 아니라 `git archive f51c3ff5 | tar -x -C <임시>`를 시도하되 샌드박스 쓰기 제한으로 불가하면 그 사실을 적고 정적 검토로 한정한다. 구현 보고 `docs/jobs/todo/w-n2-implementation-report-20260920.md`, 지시서 `w-n2-execution-20260920.md`, 계획 §3.3 T-N2·§4 W-N2, N2 정본 §9.
- 확인: (1) diff와 지시 항목 1~4·제외 범위 일치(서버 검증·세션 어휘·legacy migration·payload 형식 불변), (2) 반례 3종(빈 세션 bar_close/session_open/session_close 차단)과 quote_tick 기존 동작 유지, 유효 세션 통과, (3) 항목 4: `backtester/tests/test_intraday_document_time_window_guard_execution_surface.py` 계약 갱신이 guard 선행(`is_new_entry_window_open_at_minutes` → BUY만 `Blocked`, 청산 유지)을 실제로 검사하는지, 계약이 낮아지지 않았는지, (4) `tests/e2e/support/n13-server.mjs` 변경(query string `?*` 허용)이 다른 격리 E2E의 의미를 바꾸지 않는지, (5) 필수 검사 누락·0건 선택·잘못된 판정, E2E 캡처 실제 열람 증거 존재.
- 출력(최종 메시지): 항목별 「차단/비차단/권고/미확인」+근거(파일:행·명령·exit). 서명 Astra.
