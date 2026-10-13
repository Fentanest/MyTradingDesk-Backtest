# W-R01 검수 지시 — Astra · 2026-09-20

- 역할: Codex Astra(`gpt-6-astra`) 결과 검수. 읽기 전용(제품 수정·커밋 금지). 판정: Claude.
- 대상: 커밋 `01b678f76ae0df6e2fd2ade7ed2d49fd083bd841`(W-R01, 12파일). 작업 공간이 다음 묶음으로 바뀔 수 있으므로 **`git archive 01b678f7`를 `/tmp/w-r01-review/src`에 풀어 그 사본에서** diff·재현을 한다(`git show 01b678f7 --stat`, `git diff a386bf7d..01b678f7`). 구현 보고 `docs/jobs/todo/w-r01-implementation-report-20260920.md`, 지시서 `w-r01-execution-20260920.md`, 계획 §3.1·§4 W-R01.
- 확인 순서(AGENTS.md 결과 검수): (1) diff와 8개 지시 항목·제외 범위 일치, (2) 보고된 검사 로그(`/tmp/w-r01-*.log`) 존재와 대상 소스 일치, (3) 필수 검사 누락·0건 선택·잘못된 판정, (4) 고위험 표본 독립 재현 — 특히 T-R01-1/2 테스트 키가 제품 키와 정확히 같은 인자 순서인지, T-R01-3 golden이 실제 핸들러 출력인지(테스트 안에서 재생성 경로 확인), T-N1-a 신규 테스트가 entry·byte 초과에서 옛 원장 bytes 불변을 실제로 assert하는지, T-R01-5 mount 집합이 compose 실제와 exact 일치하는지, T-R01-6 preview 선행 검사가 약화되지 않았는지(`fetch_candles_for_session`·`read_for_timeframe`·심볼맵 선행 유지).
- 재현은 사본에서 `GOCACHE`·`CARGO_TARGET_DIR`를 `/tmp/w-r01-review/`로 분리해 실행한다. 운영 데이터·브로커·주문 없음.
- 출력(최종 메시지): 항목별 「차단/비차단/권고/미확인」+근거(파일:행·명령·exit). 범위 밖 실패(`test_intraday_document_time_window_guard_execution_surface`)는 W-N2로 이관됐음을 알고 차단으로 올리지 않되, guard 의미가 약해졌는지 코드로 의견을 낸다. 서명 Astra.
