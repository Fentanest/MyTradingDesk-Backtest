# W-R01 실행 지시 — 통합 회귀 해소 (게이트) · 2026-09-20

- 정본: `docs/jobs/todo/three-week-remediation-plan-20260920.md` v1.3 §3.1(T-R01-1~7, T-N1-a, T-N1-b, T-ENV)·§4 W-R01·§6. 요청 모드 plan-and-implement, 구현 허가 있음(사용자 2026-09-20 "todo에 남은 것들 다 진행시켜").
- 실행자: Codex Sol(`gpt-5.6-sol`), 검수: Astra(별도 단계), 감사·판정: Claude. 저장소 /home/better0101/projects/mytradingdesk, 기준 HEAD = 현재 `main`(문서 커밋 직후; `git rev-parse HEAD`로 기록). 작업트리는 clean이어야 한다(`git status --short`에 추적 변경 0 확인 후 착수; untracked `docs/jobs/**`·`docs/broker-apis/attachments/**`는 무관).
- 먼저 `PROJECT_RULES.md`, `AGENTS.md`, `docs/verification-guide.md`를 읽고, 계획 §3.1·§4 W-R01을 전문 읽는다. 공통 규칙의 구현 결정 범위 안에서 국소 선택은 직접 한다.

## 바꿀 것 (계획 §3.1 처리 열 그대로)

1. **T-R01-1/2** `api-gateway-go/handlers/market_overseas_chart_absolute_test.go:88,99-101`: 테스트 키 조립을 제품 `market_overseas_chart.go:965-968`의 `marketCacheKey(..., daysKey, limit, to, view, includeToday)`와 같은 인자로 갱신. 제품 키·만료 의미 불변. `now >= deadline` 만료·경계 시각 반례 유지.
2. **T-R01-3** golden `handlers/testdata/n17-expired-overseas.json`을 **실제 핸들러 출력으로 재생성**하고 `persistence_coverage`·`provider_finality`·`provider_captured_at`의 값·null 규약을 Go 테스트와 프런트 `overseas-market-cache-authority.test.ts`(같은 파일을 읽음) 양쪽 assert에 추가. 필드 제거 금지.
3. **T-R01-4** `handlers/testdata/n4etf/official-responses.json`의 `source_sha256`을 현행 `docs/broker-apis/ls-sec-openapi-tr-field-spec.json`(`85c55d858626…`)로 갱신하고 `location`(`$[11].trs[0].resExample`) 재검증, t1901 예시 동일성을 fixture 주석·보고에 남김. `ls-market-feed/testdata/observation/ls-frames.json:3`의 옛 해시 문자열도 갱신. `docs/broker-apis/sor-routing-delta-briefing-20260904-ko.md`는 **옛 해시를 보존**하고 9/19 변경(새 SHA)을 추가 문장으로. 명세 롤백·해시만 교체 금지.
4. **T-R01-5** `tests/architecture/compose_contracts.py:457-498` 기대 집합에 실제 compose의 세 mount를 정확한 경로·RO/RW로 추가: api-gateway `…/data/shared/last-known-quotes:/app/data/shared/last-known-quotes:ro`(:457), ls-market-feed `…/last-known-quotes:rw`(:791)·`${LS_FEED_AUTHORITY_DATA_DIR:-./data/ls-feed-authority}:/app/data/authority:rw`(:792). compose 자체는 불변. 광역 권한 부여 금지.
5. **T-R01-6** `tests/architecture/backtester_contracts.py:36-50`: `fetch_feed_minute_candles` 기대 제거(통합에서 preview 경로에서 제거됨), `preview_unsupported_reason` 선행 검사는 `load_symbol_name_map`·`candle_store::read_for_timeframe`·`fetch_candles_for_session`에 대해 유지. 검사 삭제 금지.
6. **T-R01-7** `strategy_builder/frontend/src/components/markets/shared/desk/DeskFeaturePanels.tsx:243,257`의 `var(--ds-warning, #d97706)` → `var(--ds-warning)` (fallback 리터럴 제거, 디자인 변경 없음).
7. **T-N1-a** `tests/architecture/n1_data_ledger_contracts.py:62-78`: 사라진 문자열 `write_json_durable(&series_ledger_path(root), &ledger)` 앵커를 현행 `DurableReplace::new(&series_ledger_path(root))`·`publication.commit()` 앵커로 교체하고, **cap 검사(`reconcile entry cap exceeded`, :2152/:2822)가 commit(:2186)보다 앞선다**는 정적 계약을 유지. 추가로 Rust 단위 테스트(`data_integrity_ledger` 안, 고정 fixture로 entry 초과·byte 초과 각각 유도 → `Err` + 기존 원장 bytes 불변, 대체본 임시 파일 잔존 여부 기록)를 신설. 문자열만 바꾸지 않는다.
8. **T-N1-b** `n1_data_ledger_contracts.py:175-192` `M2_RAW_ACCESS_OWNERS`에 `scripts/test-m2-ledger-gates.py`를 목적("격리 gate 하네스의 복사/내보내기 목적지, 제품 원장 미접근")·소유자(M2)와 함께 추가(`len == 15`). wildcard 금지.

## 바꾸지 말 것

제품 캐시 키·만료 의미, `DurableReplace` 경로, docker-compose.yml, LS 명세 현행본, 검사 삭제, 디자인 토큰 값, 다른 묶음 파일(`PortfolioPanel.tsx` 등).

## 검증 (새 실행, 선택 건수·exit 기록)

- `apps/open-trading-api/api-gateway-go`: `go test -p 1 ./handlers -run '^Test(N4ETFOfficialRawExamplesAndSourceHashes|N17Cache(FirstHitAndEqualityKeepOneDeadline|DelayedFailureRechecksStaleAndRetainsFacts|StaleDeadlineEqualityIsNotServed))$' -count=1 -v` → 4/4 PASS.
- `apps/open-trading-api/strategy_builder/frontend`: `overseas-market-cache-authority.test.ts` 포함 관련 단위 테스트 PASS, `tsc --noEmit` PASS.
- `apps/open-trading-api/ls-market-feed`: `go test -p 1 ./... -run '^TestObservation' -count=1 -v`(ls-frames.json 변경 영향) PASS.
- `apps/open-trading-api/core-engine-rust`: 신설 T-N1-a 테스트 PASS(0건 선택 아님).
- 저장소 루트(primary, `.env` 존재): `.venv-tests/bin/python -m pytest tests/test_architecture_invariants.py -q` → 이전 6개 실패 전부 해소(T-ENV 포함), 새 실패 0.
- 마지막으로 `bash scripts/validate-all.sh --full`을 **한 번** 실행해 저장소 계약 단계를 넘어 언어·브라우저 discovery 단계까지 결과를 기록한다(full은 `tz-matrix all --strict` 포함). 실패가 있으면 이 묶음 범위(위 8항)에 속하는 것만 수리하고, 범위 밖 실패는 원문 그대로 보고에 남긴다.

## 완료·보고·커밋

- 보고: `docs/jobs/todo/w-r01-implementation-report-20260920.md`에 변경 목록·파일별 근거·검사별 명령/선택 수/exit/로그 위치·범위 밖 실패·잔여를 적는다.
- 커밋: 위 검증 통과 뒤 **이 묶음 파일만** 한국어 메시지로 커밋한다(다른 미커밋 변경을 섞지 않는다). push는 하지 않는다(Astra 검수·Claude 판정 뒤 지시). 배포 없음.
