너는 gpt-6-sol 구현 담당(Sol)이다. 먼저 /home/better0101/projects/mytradingdesk/PROJECT_RULES.md 구현 절을 읽어라. 실주문·비밀값(.env, data/secrets)·docker·네트워크·운영 데이터 쓰기 금지. 지정 worktree 안에서만: /home/better0101/projects/mytradingdesk/.worktrees/w-c6-ta (HEAD 5aaa7621381fbc83a9e3b220efd9da641b13b453). git 인덱스 쓰기가 막히면 커밋 대신 「커밋 불가」 보고. 로그는 .sol-logs/ 아래만. 로그 없는 통과 주장 불인정.

정본: /home/better0101/projects/mytradingdesk/docs/jobs/todo/ops-c6-plan-20260926.md (정본 v4) — 전체를 읽고 §1 C6-3 행과 §2 C6-3 를 그대로 수행한다. Astra 계획 검토 소견 /home/better0101/projects/mytradingdesk/docs/jobs/todo/track-inventory-20260924/astra-ops-c6-r1.md·r2.md 의 해당 행도 읽어라.
작업 ID: C6-3 — C6-3 TA 상태 파일 누수 검증(영역 A). 환경: TA 전체 pytest 는 tests/ 에서 test_doc_sync_* 제외(scripts/tz-matrix-test.sh:108 규칙). 파이썬은 apps/tradingagents 의 기존 venv 또는 /home/better0101/projects/mytradingdesk/.venv-tests 중 실제로 TA 테스트가 도는 쪽을 원문으로 확인해 사용.
제품 코드 무변경(정본이 허용한 테스트·cfg(test) seam 만). CHANGELOG.md 앞 1줄. 커밋.
보고서: .sol-logs/C6-3-report.md — 정본 「미확인」 을 원문으로 확인한 결과(첫 절), 변경·측정 표, 명령·exit·선택 건수·로그, 커밋 SHA, 미확인.
