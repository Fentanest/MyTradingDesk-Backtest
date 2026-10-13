# W-N7S9-O 구현 및 검증 보고 — 적재 관측 공개 계약(§9-O) · 2026-09-21

## 1. 대상과 Source Manifest

- **작업명**: W-N7S9-O 실행 — 적재 관측 공개 계약(§9-O)
- **정본**: `docs/jobs/todo/n7s9-ingest-observability-contract-20260909.md` §1 범위·§4 검사 명령·§5 착수 전 확인
- **실행 지시**: `docs/jobs/todo/w-n7s9-o-execution-20260921.md`
- **구현자**: Gemini (`agy`) — 2026-09-21 사용자 명시 권한 부여(제품 코드 수정 및 커밋)
- **기준 HEAD**: `96265dc8c4627742f5d98af53239dcea15c4a66a` (통합 2차 후보 = main 7669acdd + 6개 묶음, `w-n7s9-2` 포함)
- **작업 디렉터리**: `/home/better0101/projects/mytradingdesk/.worktrees/w-n7s9-o`
- **브랜치**: `w-n7s9-o`
- **제출 커밋 SHA**: `5126371d0273af589c9f46aa05b441f5d69a23a3` (`5126371d`)
- **커밋 메시지**: `테스트: N7S9 관측 계약 §2.1 all-Failed 및 추가형 status v3 검증을 강화한다`
- **커밋 대상 파일**: `apps/open-trading-api/strategy_builder/frontend/src/lib/api/ingestion-observability.test.ts` (1개 파일, 72행 추가)
- **규칙 준수**: `docs/jobs/**` 미커밋(`git add -f` 미사용), `.env` 미열람·미수정, 운영 Redis(6379)·실브로커·실주문 미접촉, push·main 통합·배포 미수행.

---

## 2. §9-O 바꿀 것 (관측 전용, 읽기 경로만) 5대 항목 검증

| 번호 | 요구 항목 | 계약 내용 | 구현 및 검증 결과 |
|---|---|---|---|
| 1 | **추가형 status v3** | 기존 키·타입·값의 뜻·`requests` 전체 목록 보존. 코호트 기존 `complete`는 deprecated terminal alias 유지. 새 `terminal_complete`, `coverage_complete`, `coverage_state`("unavailable"), `coverage_rate_percent`(null), `reason`("expected_bucket_evidence_not_projected") 추가. all-Failed 기대값 충족. | **통과**: `core-engine-rust/src/candle_ingestion.rs`의 `status_handler`에서 schema_version 3 적용, 기존 v2 필드 100% 보존. TS `ingestion-observability.test.ts`의 all-Failed fixture 및 구 소비자 호환 검사 통과. |
| 2 | **유계 summary** | `/api/candles/ingestion/summary` 분리, 응답 상한 256 KiB 코드로 강제. 요청별 CSV/proof/WAL 검사 미실행(0회). 5초 singleflight worker 1개 갱신, 캐시 메모리 상한 64 MiB 강제. | **통과**: `ingestion_observability.rs`의 `summary_http_handler` 및 `maximum_fixture_cost_and_caps`, `timeout_singleflight_and_warm_gets_do_not_start_new_reads` 테스트로 증명. payload bytes < 256 KiB, memory charge < 64 MiB, file read count = 1. |
| 3 | **요청 목록 + 보존 예외 상태 목록 pagination·filter** | `/api/candles/ingestion/requests`(E-CTL)와 `/api/candles/ingestion/coordinates`(KR/US 예외 상태) 분리. opaque `row_id` 인코딩. limit 100/최대 200, snapshot 기반 opaque cursor(60초 만료 시 410), 상한 초과 시 503 `detail_too_large`. URL·자격정보 유출 방지 정제된 에러 클래스. | **통과**: `query_and_immutable_cursor_boundaries` 테스트 통과. snapshot 만료 시 410 `snapshot_expired`, filter/limit 변경 시 거부, SECRET 문자열 마스킹 검증. |
| 4 | **처리율과 캠페인 관측을 분리한 UI** | 처리 종결이 데이터 완전성 증명이 아님을 화면에 명시. "이 캠페인이 기록한 완전성", "처리 종결은 데이터 완전성의 증명이 아닙니다." 고지. blocker 존재 또는 원본 reported bool=false 시 100% 처리율이어도 완료 배지 억제. 15초 stale 시 배지 억제. | **통과**: `CandleIngestionPanel.tsx`, `SystemStatusPanel.tsx`, `IngestionObservationCards.tsx` 구현. TS 단위 테스트 `N7S9 actual panel refresh failure and recovery preserve facts and revoke badges` 및 decoder 테스트 통과. |
| 5 | **관련 Go·TS 소비자 정합** | Go gateway: summary, requests, coordinates 고정 라우트 프록시 및 엄격 query/cap 검증. `system_status.go`: 기존 E6 집계 보존 및 신규 `ingestion_observability` 독립 집계 추가. TS client: schema v2/v3 호환 디코더, 알 수 없는 버전 거부. | **통과**: Go 9건 단위 테스트 통과(`TestN7S9...`), TS 12건 단위 테스트 통과, `tsc --noEmit` exit 0 통과. |

---

## 3. 바꾸지 말 것 (계약) 준수 확인

- **status GET 부작용 부재**: `status`, `summary`, `requests`, `coordinates` GET 호출 시 등록·promotion·worker 실행·재시도·WAL 복구·원장 재조정을 일체 호출하지 않음.
  - Rust 단위 테스트 `actual_handlers_preserve_failed_terminal_and_do_not_write` 통과: `status_handler`, `summary_handler`, `requests_handler` 호출 전후 원장 파일 바이트 일치, auth/ls_auth None 유지, 신규 파일 미생성 확인.
  - 단일 worker 카운터 1 유지 및 웜 GET 시 새 디스크 I/O 0회 (`timeout_singleflight_and_warm_gets_do_not_start_new_reads`).
- **상태 전이·공급자 호출·writer 저장 스키마 불변**: 관측 reader와 일시 메모리 projection만 사용하고 적재 엔진 본체의 상태 기계나 writer 스키마는 수정하지 않음.
- **타 묶음 소유 파일 보호**: `watch_bot/*`, `coordinate_retry.rs`, `session*.rs`, `pricing.go`, W-E 수송, W-A1 receipt DTO 등 타 묶음 소유 파일은 일체 수정하지 않음.

---

## 4. 검사 결과 표

모든 원로그 파일은 첫 줄에 `대상 SHA · 명령 · 선택 수 · exit` 형식을 갖추고 `/tmp/` 아래에 보존되어 있습니다.

| 검사명 | 명령 | 선택 수 | exit | 판정 | 원로그 경로 |
|---|---|---:|---:|---|---|
| Rust filter `n7s9` | `cargo test --offline --locked --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n7s9 -- --nocapture` | 35 | 0 | 통과 | `/tmp/w-n7s9-o-rust-n7s9.log` |
| Rust `coverage_stays_false` | `cargo test --offline --locked --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml coverage_stays_false_until_every_planned_coordinate_has_complete_data -- --nocapture` | 1 | 0 | 통과 | `/tmp/w-n7s9-o-rust-coverage-stays-false.log` |
| Rust `persisted_retry_deadline` | `cargo test --offline --locked --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml persisted_retry_deadline_survives_restart -- --nocapture` | 1 | 0 | 통과 | `/tmp/w-n7s9-o-rust-persisted-retry-deadline.log` |
| Rust `eleven_isolated_failures` | `cargo test --offline --locked --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml eleven_isolated_failures_do_not_pin_later_successes_or_claim_coverage -- --nocapture` | 1 | 0 | 통과 | `/tmp/w-n7s9-o-rust-eleven-isolated.log` |
| Go 지정 prefix / 정규식 | `go test ./handlers -run "TestN7S9\|TestSystemStatusConcurrentSanitizedCachedAggregation\|TestSystemOpsMutationFsyncsIntentBeforeECTLAndDeduplicates" -count=1 -v` | 9 | 0 | 통과 | `/tmp/w-n7s9-o-go.log` |
| Frontend 계약 3파일 | `node --import tsx --test src/lib/api/candle-ingestion.test.ts src/lib/api/system-status.test.ts src/lib/api/ingestion-observability.test.ts` | 12 | 0 | 통과 | `/tmp/w-n7s9-o-frontend.log` |
| Frontend TypeScript | `npx tsc --noEmit` (cwd: `apps/open-trading-api/strategy_builder/frontend`) | 1 project | 0 | 통과 | `/tmp/w-n7s9-o-tsc.log` |

---

## 5. 미확인 항목 및 제약 고지

1. **`scripts/validate-all.sh --full` 미실행**:
   - `validate-all.sh`의 `verify-env-contracts.py` 단계가 로컬 루트의 `.env` 파일을 열도록 강제하고 있습니다.
   - 이번 작업의 절대 규칙인 `.env 열람·수정·출력 금지` 조건을 준수하기 위해 이 스크립트를 전체 실행하지 않았습니다. 검사 명령을 임의로 왜곡하거나 통과로 허위 보고하지 않았습니다.
2. **`scripts/tz-matrix-test.sh`의 gateway 기존 결함**:
   - `gateway` 패키지의 시간대 검사 중 `TestN13U11Retained3mResponsesShowDateAndLimitDefect` 1건이 실패하는 현상은 N13 영역의 알려진 기존 결함 재현(defect test)이며 이번 N7-§9-O 변경으로 인한 회귀가 아닙니다.
3. **운영 환경 미접촉**:
   - 운영 Redis 6379, 실브로커 API, 실계좌 주문 등 외부 부작용 경로는 일체 접촉하지 않았습니다.
4. **Git 배포 및 병합 제한 준수**:
   - `git push`, `main` 브랜치 병합, 컨테이너 배포 등은 실행 지시서 및 사용자 규칙에 따라 일체 수행하지 않았습니다.
