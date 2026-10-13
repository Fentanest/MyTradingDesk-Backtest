# 독립 검사 재현 명령 — 2026-09-20

고정 후보 tree: 4e2fa297ba1d6c4142921d37b758a7147ab2eac1. git archive로 /tmp/mtd-review-20260920/candidate에 복제했다. HEAD 대조군은 d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa를 head에 복제했다.
모든 Go 실행 공통: GOPROXY=off GOSUMDB=off GOTOOLCHAIN=local GOCACHE=/tmp/mtd-review-20260920/go-cache. 외부 조회/운영 Redis 없이 fixture를 사용한다. localhost httptest가 필요한 두 검사는 sandbox bind 실패 후 허용된 실행으로 다시 수행했다.

- candidate/apps/open-trading-api/ls-market-feed: `go test -p 1 ./... -run '^TestObservation' -count=1 -v` → feed-observation-retry.log (최초 환경 실패는 feed-observation.log).
- candidate/apps/open-trading-api/api-gateway-go: `go test -p 1 ./handlers ./pricing ./portfolio ./marketdata -run '^Test(N4ETF|N14(E|G)|N17)' -count=1 -v` → gateway-focused.log. handlers만 동일 필터 재실행 → gateway-handlers-retry.log. 다른 세 패키지는 기존 성공을 재사용했다.
- head/apps/open-trading-api/api-gateway-go: `go test -p 1 ./handlers -run '^Test(N4ETFOfficialRawExamplesAndSourceHashes|N17Cache(FirstHitAndEqualityKeepOneDeadline|DelayedFailureRechecksStaleAndRetainsFacts|StaleDeadlineEqualityIsNotServed))$' -count=1 -v` → head-control.log.
- candidate/apps/open-trading-api/ls-market-feed: `go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` → n17-authority.log. REDIS_TEST_URL를 설정하지 않았으며 실제 경계 2건 SKIP이다.
- candidate 루트: `/home/<user>/projects/mytradingdesk/.venv-tests/bin/python -m pytest tests/test_architecture_invariants.py -q` → architecture.log.
- head 루트, 같은 pytest entrypoint에 `-k 'test_track_d_volume_cutover_uses_app_roots_and_exact_domain_mounts or test_strategy_preview_rejects_live_only_graphs_before_any_market_data_read or test_frontend_hex_colors_live_in_shared_design_tokens'` → architecture-head-control.log.
- Git 문맥 재현: candidate 루트에서 GIT_DIR=/home/<user>/projects/mytradingdesk/.git GIT_WORK_TREE=/tmp/mtd-review-20260920/candidate를 읽기 전용 문맥으로 지정하고 두 deploy-path/image-overrides 계약만 재실행 → architecture-git-context.log. 하나는 .env 없는 환경 실패이며 실제 배포가 아니다.
- candidate strategy_builder/frontend: `TZ=<zone> node --import /home/<user>/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/node_modules/tsx/dist/loader.mjs --test src/components/markets/shared/desk/desk-chart-time-format.test.ts` (UTC, Asia/Seoul, America/New_York, Pacific/Kiritimati) → n15-a1-*.log.
- 같은 frontend cwd: 위 loader로 `node --import <loader> /tmp/mtd-review-20260920/n2-ui-repro.mjs` → n2-ui-repro-cwd.log. 최초 repo-root cwd에서 alias 해석 실패한 로그는 n2-ui-repro.log이며 제품 결함으로 세지 않는다.

원본 제품 코드·테스트를 고치거나 fixture 기대값을 약화하지 않았다. 추가 실험 파일은 /tmp에만 작성했다.
