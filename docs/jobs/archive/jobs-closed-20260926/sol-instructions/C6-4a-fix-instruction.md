너는 gpt-6-sol 구현 담당(Sol)이다. 먼저 /home/better0101/projects/mytradingdesk/PROJECT_RULES.md 구현 절을 읽어라. 실주문·비밀값(.env, data/secrets)·docker·네트워크·운영 데이터 쓰기 금지. 지정 worktree 안에서만: /home/better0101/projects/mytradingdesk/.worktrees/w-c6-rust2 (브랜치 w-c6-rust2, HEAD b5afbece = 네 C6-4a 커밋). git 인덱스 쓰기가 막히면 커밋 대신 「커밋 불가」 보고. 로그는 .sol-logs/ 아래만. 로그 없는 통과 주장 불인정. cargo --offline, CARGO_TARGET_DIR=<worktree>/.sol-logs/target, GOCACHE=<worktree>/.sol-logs/go-cache.

작업 ID: C6-4a-fix — Astra 정식 검수 C6B 차단 C6B-R1 수리. 검수 원문: .sol-logs/C6B-astra-review-result.json(같은 worktree). 정본: docs/jobs/todo/ops-c6-plan-20260926.md §2 C6-4a(:28~:32).
결함: 만료 회귀 freshness_ttl_boundary_starts_exactly_one_new_worker(ingestion_observability.rs:1922~, 특히 :1936-1941) 가 최초 summary_handler 완료와 workers_started==1 만 보고 freshness 를 TTL 까지 진행한다. 그러나 ensure 의 blocking 워커는 _permit 을 쥔 채 notify_waiters() 를 부르고 클로저 종료 때 잠금을 푼다(:1056-1059, :1108-1111). 그 사이 TTL 진행 → 만료 GET 의 try_lock_owned() 실패 → 새 워커 없음 → :1941 done.await 를 깨울 알림 없음 → 무기한 대기. Astra 실측: 8 병렬 1000회 중 23회 watchdog 초과.
요구:
1. 테스트에서 최초 워커의 refresh 잠금이 **실제로 해제됐음을 동기화한 뒤** TTL 시각을 진행하라(예: 최초 GET 뒤 cache.refresh 잠금을 await 로 획득·해제해 확인, 또는 테스트 전용 완료 신호). watchdog 추가·예산 확대만으로 대체 금지.
2. 단언 유지: TTL 1ns 전 워커 1개, 정확히 TTL 에서 새 워커 완료 뒤 2개, 추가 GET 8회에도 2개. warm 테스트(timeout_singleflight_and_warm_gets_do_not_start_new_reads)는 건드리지 말 것(필요 시 같은 경합이 없는지만 원문으로 확인해 보고).
3. 제품 TTL(REFRESH 5초)·singleflight 의미·비테스트 빌드 동작 불변. 변경은 테스트 모듈과 이미 있는 cfg(test) seam 안으로 한정.
4. 검사: 수정한 만료 테스트를 **8 병렬 프로세스 × 1000회 이상** 경합 반복(테스트 바이너리를 직접 --exact 로 반복 실행, 각 실행 30초 watchdog, 통과·타임아웃 수 집계) — 타임아웃 0 이어야 한다. 수리 전 코드로 같은 방식 200회를 먼저 돌려 재현(타임아웃>0)을 기록하면 좋다(판별 실험). ingestion_observability 모듈 전체 TZ=Asia/Seoul 3회 + 4TZ 1회. cargo fmt, clippy 변경 줄 경고 0.
5. CHANGELOG.md 의 기존 C6-4a 줄은 그대로 두고 앞에 1줄 추가. 커밋.
보고서: .sol-logs/C6-4a-fix-report.md — 원인 확인(원문 줄), 변경, 판별 실험(수리 전/후 경합 반복 수치), 명령·exit·선택 건수·로그, 커밋 SHA, 미확인.
