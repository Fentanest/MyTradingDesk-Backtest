# W-N7S9 2단계 구현 보고 — 2026-09-21

## 대상과 source manifest

- 작업: `w-n7s9-2`, 브랜치 `w-n7s9-2`, 단독 작성자 Codex Sol
- 기준 HEAD: `38362763fa0fb6ec3c76e6b7cba9c14774921bb8` (`w-d` 최종)
- 최종 미커밋 후보 tree: `c616fe00331216bef4a2027431e44929ff9b2a3b`
- 후보 tree는 임시 검증 index `/tmp/w-n7s9-2-validation.index`에 아래 24개 파일만 올려 산출했다. 실제 worktree index에는 반영하지 않았다.
- 정본 실행 계약과 2단계 지시서는 수정하지 않았다. `docs/jobs/**`는 커밋 대상에 넣지 않았다.
- 지정된 주 저장소 보고 경로는 샌드박스가 project 밖 쓰기로 거부하여, 이 worktree의 동일 상대 경로에 보존했다. 주 저장소 복사는 미수행이다.

## 수리 목록 행별 결과

| 행 | W-D 최종 대조·재사용 | 이번 구현 | 결과 |
|---|---|---|---|
| 1. retry persist-before-publish·저장 실패 | W-D-f/g의 일부 persist-before-publish를 유지했다. | admit/next/settle을 후보 복사본에 적용하고 원자 저장 성공 뒤에만 메모리에 공개하도록 통일했다. rename 뒤 parent fsync 실패도 이전 파일로 rollback하고, create/write/file-fsync/rename/parent-fsync 단계별 실패 주입과 조회·중복·dispatcher·재시작 검사를 추가했다. 외부 응답은 경로를 숨긴 `503/storage_unavailable`로 정제했다. | 구현·검사 통과 |
| 2. native crash 복구 | W-D-f/g의 `queued_for_next_window`, durable 재등록, 종료 retry ID 분리를 그대로 유지하고 관련 검사를 재사용했다. | native intent 전에는 재대기하고 이후에는 이미 소비한 attempt와 남은 물리 예산으로 이어가도록 KR/US checkpoint 복구를 바꿨다. 모든 running을 `outcome_unknown`으로 일괄 종결하던 경로를 제거했다. | 구현·검사 통과 |
| 3. LS 24/KIS 3/합계 27 영속 예산 | W-D의 Y LS 1회 예산과 기존 물리 송신 상한을 유지하고 관련 검사를 재사용했다. | 명령 journal에 LS/KIS/합계 잔여 예산을 결속했다. LS logical attempt 전 최대 8페이지분, KIS 송신 전 1회를 예약해 pagination·429·empty·재시작·재POST로 예산이 다시 충전되지 않게 했다. | 구현·검사 통과 |
| 4. snapshot boot nonce·절대 만료·cursor | W-D의 admission·전역 선두·격리·eligibility 계약은 변경하지 않았다. | snapshot ID를 boot nonce와 sequence에 결속하고 절대 만료 시 cache와 scope 예산을 회수했다. cursor는 조회 전에 HMAC와 query 결속을 검증하며 변경 query는 400으로 반환한다. | 구현·검사 통과 |
| 5. L boundary·unavailable·evidence 예산 | 기존 창·calendar·closed-bucket 계약을 유지했다. | store 부재, ledger 밖, no-trade 자료 부재를 incomplete로 합성하지 않고 typed unavailable로 구분했다. CSV+WAL+proof+raw 전체에 L 전용 누적 예산을 적용하고 proof/raw도 verifier read 전에 과금했다. L/H GET의 무부수효과를 검사했다. | 구현·검사 통과 |
| 6. schema nullable/type/enum/cap | 기존 future version/extras 보존 계약을 유지했다. | Rust→Go→TS 공용 fixture를 추가하고 필수 nullable, 타입, enum, 양의 cap, null hash/range, 비어 있는 positive segments를 세 계층에서 동일하게 검증했다. 필수 필드 결손을 certified positive로 받지 않는다. | 구현·검사 통과 |
| 7. today H identity·차트 transport | 기존 KR D/W/M/Y·과거 minute·US chart route를 유지했다. | today route identity를 실제 `3m`과 일치시키고 `empty/not_applicable`을 보존했다. 네 chart 소비 경로의 H 상세 전달과 화면 연결을 보완했다. | 구현·검사 통과 |
| 8. L/R UI·단일 challenge | 기존 L/R client 함수를 재사용했다. | 전체 기대 좌표와 예외 상태를 분리하고 filter, 메모리 token, 좌표 정확 결속 WebCrypto challenge, 단일 retry, waiting/rejected polling, 410·통신 실패·15초 stale 처리를 연결했다. 차트 H 상세도 desktop/mobile 소비자에 전달했다. | 구현·격리 Playwright 통과 |
| 9. §7.3 누락 검사 | W-D의 종료 ID·재등록·Y 예산 검사를 재사용했다. | Rust/Go/TS 계약 검사와 공용 fixture, UI E2E를 추가·보강했다. 모든 실행 로그에 대상 SHA/tree, 명령, 선택 수, exit를 기록했다. | 보완 완료; 아래 기존 실패·미실행 게이트 별도 기재 |

## 변경 파일

### Retry·native execution·L/H

- `apps/open-trading-api/core-engine-rust/src/coordinate_retry.rs`
- `apps/open-trading-api/core-engine-rust/src/candle_store.rs`
- `apps/open-trading-api/core-engine-rust/src/us_candle_store.rs`
- `apps/open-trading-api/core-engine-rust/src/ls_rest.rs`
- `apps/open-trading-api/core-engine-rust/src/us_candle_update.rs`
- `apps/open-trading-api/core-engine-rust/src/ingestion_coordinates.rs`
- `apps/open-trading-api/core-engine-rust/src/ingestion_observability.rs`
- `apps/open-trading-api/core-engine-rust/src/persistence_coverage.rs`

### Contract·gateway

- `apps/open-trading-api/contracts/fixtures/persistence-coverage-v1.json` (신규)
- `apps/open-trading-api/contracts/n7s9-coordinate-evidence-v1.schema.json`
- `apps/open-trading-api/contracts/persistence-coverage-v1.schema.json`
- `apps/open-trading-api/api-gateway-go/handlers/persistence_coverage.go`
- `apps/open-trading-api/api-gateway-go/handlers/n7s9_lrh_test.go`

### Frontend·E2E

- `apps/open-trading-api/strategy_builder/frontend/src/lib/api/n7s9-lrh.ts`
- `apps/open-trading-api/strategy_builder/frontend/src/lib/api/n7s9-lrh.test.ts`
- `apps/open-trading-api/strategy_builder/frontend/src/lib/api/system-status.ts`
- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/CandleIngestionPanel.tsx`
- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/DeskChartPanel.tsx`
- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/DeskPage.tsx`
- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/kr.ts`
- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/us.ts`
- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/types.ts`
- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/mobile/DeskMobileSymbol.tsx`
- `tests/e2e/specs/n7s9-coordinate-retry.spec.ts` (신규)

`ingestion_observability.rs`의 변경은 startup schema 2→3 migration 뒤를 baseline으로 잡도록 기존 GET 무쓰기 검사의 기준 시점을 바로잡은 것이다. GET handler의 무쓰기 계약은 완화하지 않았다.

## 검사 결과

모든 통과 로그는 HEAD `38362763fa0fb6ec3c76e6b7cba9c14774921bb8`와 후보 tree `c616fe00331216bef4a2027431e44929ff9b2a3b`를 첫 줄에 기록한다.

| 검사 | 선택 수 | exit | 원로그 | 판정 |
|---|---:|---:|---|---|
| Rust `n7s9_lrh_` | 8 | 0 | `/tmp/w-n7s9-2-rust-lrh.log` | 통과 |
| Rust `n7s9` | 22 | 0 | `/tmp/w-n7s9-2-rust-n7s9.log` | 통과 |
| Rust persisted retry deadline restart | 1 | 0 | `/tmp/w-n7s9-2-rust-restart-deadline.log` | 통과 |
| Rust LS attempt-limit restart | 1 | 0 | `/tmp/w-n7s9-2-rust-restart-ls-limit.log` | 통과 |
| Go 지정 정규식 | 8 | 0 | `/tmp/w-n7s9-2-go.log` | 통과 |
| TS 지정 3파일 | 13 | 0 | `/tmp/w-n7s9-2-ts.log` | 통과 |
| TypeScript `tsc --noEmit` | 1 project | 0 | `/tmp/w-n7s9-2-tsc.log` | 통과 |
| boundary/DST 4TZ: UTC·Asia/Seoul·America/New_York·Pacific/Kiritimati | TZ별 1, 합계 4 | 0 | `/tmp/w-n7s9-2-four-tz.log` | 통과 |
| 격리 Playwright desktop Chromium | 2 | 0 | `/tmp/w-n7s9-2-playwright.log` | 통과 |
| 변경 frontend ESLint | 10 files | 0 | `/tmp/w-n7s9-2-eslint.log` | 오류 0, 기존 `kr.ts` 미사용 함수 warning 1 |
| JSON·diff-check·gofmt 정적 검사 | JSON 3 + 전체 diff + Go 2 | 0 | `/tmp/w-n7s9-2-static.log` | 통과 |
| `tz-matrix-test.sh n160a-production --strict` | 4 TZ | 1 | `/tmp/w-n7s9-2-tz-n160a.log` | 실패, 기존 결함 재현 |
| 기준 HEAD archive의 `TestN160aProductionR05USColdWarmStale` | 1 | 1 | `/tmp/w-n7s9-2-n160a-baseline.log` | 동일 실패로 기존 결함 확인 |

`n160a-production`은 네 TZ 모두 기존 Go 검사 `TestN160aProductionR05USColdWarmStale`에서 exact cache key `ls-overseas-chart|v9n15dfix|auto|AAPL|1m|all|1|19421|` 부재로 동일하게 실패했다. 기준 HEAD archive에서도 같은 검사가 같은 위치와 메시지로 실패했으므로 이번 변경에서 생긴 회귀는 아니지만, 필수 matrix gate는 통과하지 않은 것으로 보고한다.

최종 `scripts/validate-all.sh --full`은 실행하지 않았다. 스크립트가 환경 계약 검사에서 금지된 로컬 비밀 파일을 반드시 여는 구조라 이 작업의 절대 금지 조건과 충돌한다. 검사 명령을 우회하거나 통과로 기록하지 않았다.

Playwright는 후보 workspace를 실제 build한 뒤 `127.0.0.1:18080`에서 띄우고, API를 전부 mock/차단하는 `/trading` prefix proxy를 `127.0.0.1:18081`에 두어 실행했다. 단일 challenge의 waiting→rejected·stale 및 410·network 경로를 확인했다. 전체 N13 multi-flavor server는 backtester 전용 의존성 `recharts`가 설치돼 있지 않아 시작하지 못했으며 설치나 lockfile 변경은 하지 않았다. workspace build 원로그는 `/tmp/n13-step1-artifacts/w-n7s9-2/workspace-build.log`, multi-flavor 실패 원로그는 `/tmp/n13-step1-artifacts/w-n7s9-2/server-error.log`에 있다. 임시 node_modules symlink와 서버는 모두 제거·종료했다.

## Capability·미확인 경계

| 항목 | 결과 |
|---|---|
| retry 내구성·재시작·예산 | mock/fixture와 실패 주입으로 확인 |
| L/R/H schema·fixture parity | Rust→Go→TS 동일 fixture로 확인 |
| UI 계약 | 후보 build의 격리 Chromium에서 확인 |
| 시각·세션 판정 | 지정 4TZ에서 확인 |
| 운영 positive data·실브로커·실주문 | 미실행·미증명. 금지 조건을 준수 |
| E-CTL mapping·legacy online auth | 계약 §8의 비차단 보류 범위. 추가 구현 없음 |
| no-trade/not-expected immutable evidence | 자료가 없으면 positive를 발명하지 않고 typed unavailable 유지 |
| N160a production matrix | 기존 exact cache key fixture 실패가 남아 미통과 |
| 전체 validate | 금지 조건과 runner 동작 충돌로 미실행 |

운영 Redis 6379, 실브로커, 실주문에는 접근하지 않았다. push·main 통합·배포도 수행하지 않았다.

## 커밋 상태

한국어 메시지 `N7S9 L/R/H 복구 계약과 운영 UI를 완성한다`로 제품·계약·테스트 24개 파일만 add/commit하려 했으나, Git 관리 경로 `/home/better0101/projects/mytradingdesk/.git/worktrees/w-n7s9-2/index.lock` 생성이 읽기 전용 파일 시스템 오류로 거부됐다. 따라서 커밋 SHA는 없고 worktree 변경은 미커밋 상태로 보존돼 있다. 임시 검증 index와 실제 worktree 내용은 최종 대조에서 일치했고 candidate tree는 `c616fe00331216bef4a2027431e44929ff9b2a3b`다.

커밋 SHA 목록: 없음(파일시스템 권한으로 커밋 불가).

## 2단계-b 커밋

- 2026-09-21 신규 Codex Sol 작업에서 주 저장소를 companion cwd로 고정하고, worktree는 `git -C /home/better0101/projects/mytradingdesk/.worktrees/w-n7s9-2` 및 검사별 하위 cwd로만 사용했다.
- 커밋 직전 HEAD는 `38362763fa0fb6ec3c76e6b7cba9c14774921bb8`이고, 명시적 24개 경로만 담은 임시 index와 실제 staged index에서 `git write-tree`한 결과는 모두 `c616fe00331216bef4a2027431e44929ff9b2a3b`였다. `git diff --check`도 exit 0이었다.
- 정본 보고서의 9개 수리 행과 변경 경로를 `git status`/`git diff`의 hunk로 다시 대조했다. 보고서 목록 밖의 제품·계약·테스트 변경은 없었고, 행별 설명과 반대되는 코드 변경도 발견하지 못했다.
- 대조 불일치: 이번 인계 문구는 “24파일 수정 + 신규 2”라고 했으나, 실제 status는 **수정 22 + 신규 2 = 총 24파일**이다. 기존 정본 보고서의 “24개 파일”과 개별 목록은 실제와 일치하므로 제품 누락으로 판정하지 않았다.

### 커밋 SHA

- `41ba8e01346d7c6ff66fb1c88d74f93df1fddb94` — `N7S9 L/R/H 복구 계약과 운영 UI를 완성한다`: retry 저장/복구/예산, L/R/H 계약·schema·공용 fixture, 프런트 API/UI·차트 소비자, E2E/계약 검사를 검증된 하나의 cross-language 후보 tree로 커밋했다. `docs/jobs/**`는 커밋에 포함하지 않았다.

### 2단계-b 새 실행 검사

| 검사명 | 명령 | 선택 건수 | exit | 로그 |
|---|---|---:|---:|---|
| Rust `n7s9` | `CARGO_TARGET_DIR=/tmp/mtd-w-n7s9-2-target cargo test --offline --locked --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n7s9 -- --nocapture` | 22 | 0 | `/tmp/w-n7s9-2b-rust-n7s9.log` |
| Rust `n7s9_lrh_` | `CARGO_TARGET_DIR=/tmp/mtd-w-n7s9-2-target cargo test --offline --locked --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n7s9_lrh_ -- --nocapture --test-threads=1` | 8 | 0 | `/tmp/w-n7s9-2b-rust-lrh.log` |
| Go 지정 정규식 | `cd apps/open-trading-api/api-gateway-go && GOCACHE=/tmp/mtd-w-n7s9-2-go-cache go test ./handlers -run 'TestN7S9LRH\|TestN7S9\|TestSystemOpsMutationFsyncsIntentBeforeECTLAndDeduplicates' -count=1 -v` | 8 | 0 | `/tmp/w-n7s9-2b-go.log` |
| TS 지정 3파일 | `cd apps/open-trading-api/strategy_builder/frontend && node --import tsx --test src/lib/api/n7s9-lrh.test.ts src/lib/api/ingestion-observability.test.ts src/lib/api/candle-ingestion.test.ts` | 13 | 0 | `/tmp/w-n7s9-2b-ts.log` |
| TypeScript | `cd apps/open-trading-api/strategy_builder/frontend && npx tsc --noEmit` | 1 project | 0 | `/tmp/w-n7s9-2b-tsc.log` |
| 시각 판정 4TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} CARGO_TARGET_DIR=/tmp/mtd-w-n7s9-2-target cargo test --offline --locked --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n14_d_window_boundaries_and_dst_fixtures_are_exact -- --nocapture --test-threads=1` | 4(TZ별 1) | 0 | `/tmp/w-n7s9-2b-four-tz.log` |

위 로그는 모두 첫 줄에 대상 HEAD/tree, 실행 명령, 선택 건수, exit code를 기록한다. 검사 후 source tree에 변화가 없음을 확인하고 같은 tree를 커밋했다.

### 기존 알려진 실패·미확인

- N16-0a production matrix의 실제 suite 이름은 `n160a-production`이다. 이번 2단계-b 지정 재실행 대상에는 포함되지 않아 새로 실행하지 않았고, 기존 원로그 `/tmp/w-n7s9-2-tz-n160a.log`를 재확인했다. `bash scripts/tz-matrix-test.sh n160a-production --strict`는 4 TZ 모두 `TestN160aProductionR05USColdWarmStale`의 exact cache key `ls-overseas-chart|v9n15dfix|auto|AAPL|1m|all|1|19421|` 부재로 exit 1이었다.
- 기준 HEAD archive에서도 동일 Go 검사 1건이 동일 메시지로 exit 1임을 `/tmp/w-n7s9-2-n160a-baseline.log`에서 재확인했다. 따라서 이번 tree에서 새로 발생한 회귀로 분류하지 않지만, strict gate가 통과한 것으로도 적지 않는다.
- `bash scripts/validate-all.sh --full`은 기존 보고와 동일하게 runner가 금지된 로컬 비밀 파일을 열도록 된 구조와 이번 작의 `.env` 절대 열람 금지가 충돌하므로 실행하지 않았다. 우회하거나 통과로 기록하지 않았다.
- 운영 Redis 6379, 실브로커, 실주문, push, main 통합, 배포는 모두 미실행·미확인이다. `.env`는 열거나 수정하지 않았다.

## 2단계-c

검수 원문 `task-muacac2a-nvqeqv`의 차단 결함 6건만 수리했다. 구현 기준 HEAD는 `41ba8e01346d7c6ff66fb1c88d74f93df1fddb94`, 검증한 후보 tree는 `72d190124f2c12be1be47aaf8a1a11f7b91d2266`이며, 제품·테스트 변경은 worktree 브랜치 `w-n7s9-2`의 커밋 `d945b1779bd021a7afa262384204b06aa49f1f7c`에만 들어 있다.

### 6건별 수리·반례

| 결함 설명 | 수리 내용(파일·함수) | 반례·검증 방법 | 통과 여부 |
|---|---|---|---|
| a. 물리 송신 예산이 실제 transport에 결속되지 않고 Y가 1회 상한을 넘을 수 있음 | `ls_coordinator.rs::Client::execute_capped`, `ls_rest.rs::{send_coordinated,fetch_daily_chart_bounded,fetch_overseas_daily_chart_capped}`에서 페이지 간 실제 송신 횟수를 차감하고 transport cap을 전달했다. `us_candle_store.rs`의 no-window D 경로도 capped 호출을 사용하고, `us_candle_update.rs`의 Y cap은 `min(1)`로 고정했다. | 실제 mock HTTP가 503을 반환하도록 해 T8451 다중 페이지/내부 retry가 예약 8회 안에서 `8→5→2`로 줄고 총 3회만 송신하는 `n7s9_physical_cap_binds_all_t8451_pages_and_internal_retries`; Y retry가 `Some(1)`만 받는 `n14_d_manual_y_retry_grants_one_ls_send_then_succeeds_or_reisolates`; Rust 4TZ 필터 실행. | 통과 |
| b. waiting/deferred가 retry ID를 종료시키고 crash 복구를 terminal로 오판함 | `coordinate_retry.rs::RetryCommand`에 persisted `native_intent_recovered`를 추가하고 Active journal 복구에서만 설정했다. dispatcher는 reason 문자열 대신 이 상태로 복구 경로를 선택한다. `candle_store.rs`와 `us_candle_store.rs`는 disposition이 terminal일 때만 `manual_retry_id`를 종료 ID로 이동한다. | Active crash journal 재시작 뒤 native dispatch, waiting settle 뒤 active ID 유지/재개, deadline/restart 및 deferred 재등록 반례를 `n7s9`/`n7s9_lrh_` 필터로 실행했다. | 통과 |
| c. L 누적 예산이 선택 bucket만 계산하지만 verifier는 전체 CSV를 읽음 | `ingestion_coordinates.rs::charge_verifier_proofs`를 분리하고 선택 row가 아니라 `all_rows`의 proof ID 전체를 누적 예산에 포함했다. 만료 snapshot의 charge 해제도 유지했다. | 다른 날짜 row의 8MiB 초과 raw proof를 같은 verifier 입력에 넣어 선택 bucket만 세면 통과하지만 전체 입력 계산은 `evidence_too_large`가 되는 `n7s9_lrh_verifier_budget_charges_other_bucket_raw_inputs`; 만료 snapshot charge 해제 및 outside/unproved boundary typed-unavailable 반례 실행. | 통과 |
| d. TS decoder의 필수 필드 결손 허용 및 Go nullable segment parity 불일치 | `n7s9-lrh.ts`에서 page/row campaign, expected, bucket kind, ledger enum/필수 키, evidence/source mix/tx scope를 엄격 검증했다. `api-gateway-go/handlers/persistence_coverage.go`는 nullable 값이더라도 segment key 자체가 없는 입력을 거부한다. | TS fixture에서 각 필수 필드와 ledger enum을 하나씩 제거해 모두 decode 거부; Go 공용 fixture에서 `ledger_epoch`/`metadata_generation` 키 결손을 거부하고 nullable positive fixture round-trip을 확인했다. | 통과 |
| e. UI stale/실패 상태가 이전 성공 표시를 유지하고 요청 역전·poll 실패 뒤 재예약이 없음 | `CandleIngestionPanel.tsx`에 request sequence guard, 실패/15초 stale 시 expected 인증 폐기, 실패 후 backoff 재예약 polling을 넣고 stale/read-failed 행의 retry 버튼을 비활성화했다. `n7s9-lrh.ts`의 `expectedSnapshotUntrusted`, `expectedRequestIsCurrent`, `retryPollDelayMs`로 판정 규칙을 고정했다. | TS에서 실패→회복, 15초 stale, 요청 순서 역전, polling backoff 반례 15건 중 관련 사례를 실행했다. Playwright 2건은 direct URL에 잘못 붙인 `/trading` prefix로 404가 나 제품 UI에 도달하지 못했다. | 단위/정적 통과, E2E 미확인 |
| f. persist 실제 실패 경로, L/snapshot/H route, E2E 캡처, 4TZ 반례가 부족함 | `coordinate_retry.rs::persist_candidate`의 실제 create/write/fsync/rename/parent-fsync 경로 안에 단계별 failpoint를 두고 별도 가짜 함수는 제거했다. `persistence_coverage.rs`에 KR D/W/M/Y·minute·today 3m·US D의 H identity/unavailable 반례, L 전체 입력·snapshot 해제 반례, decoder parity와 E2E 단언을 추가했다. | `n7s9_stage2_persist_failures_never_publish_or_replay_unwritten_command`가 실제 `persist_candidate` 단계마다 실패를 주입해 503 `storage_unavailable`, 미게시·미재생을 확인했다. Rust 세 필터를 UTC/New_York/Seoul/Honolulu에서 합계 276건 실행했다. E2E는 2건 선택했으나 잘못된 direct URL로 404, exit 1이라 성공 캡처는 생성되지 않았다. | 4TZ·persist·L/snapshot/H 통과, E2E 캡처 미확인 |

### 검사 결과

각 원로그의 첫 줄에는 후보 tree SHA, 명령, 선택(실행) 건수, exit code가 기록돼 있다.

| 명령 | 대상 | 선택(실행) 건수 | exit code | 로그 경로 |
|---|---|---:|---:|---|
| `TZ={UTC,America/New_York,Asia/Seoul,Pacific/Honolulu} CARGO_TARGET_DIR=/tmp/mtd-w-n7s9-2-target cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml {n7s9,n7s9_lrh_,n14_d_} -- --nocapture` | Rust retry/물리 cap/L·snapshot/H 및 N14-D, 4TZ | 276 | 0 | `/tmp/w-n7s9-2c-rust-4tz.log` |
| `(cd api-gateway-go && GOCACHE=/tmp/mtd-w-n7s9-2-go-cache go test ./handlers -run 'Test(N7S9\|N14D)' -count=1 -v)`, `(cd ls-coordinator && ... go test . -run TestN14D -count=1 -v)` | Go decoder/fixture/transport parity | 20 통과(추가 1 skip) | 0 | `/tmp/w-n7s9-2c-go-parity.log` |
| `node --import tsx --test n7s9-lrh.test.ts ingestion-observability.test.ts candle-ingestion.test.ts` | TS decoder/UI helper 반례 | 15 | 0 | `/tmp/w-n7s9-2c-ts-unit.log` |
| `npx tsc --noEmit` | frontend TypeScript project | 1 project | 0 | `/tmp/w-n7s9-2c-tsc.log` |
| `npx eslint CandleIngestionPanel.tsx n7s9-lrh.ts n7s9-lrh.test.ts` | 변경 frontend 3파일 | 3 files | 0 | `/tmp/w-n7s9-2c-eslint.log` |
| `WORKSPACE_DIRECT_URL=http://127.0.0.1:13029/trading N7S9_CAPTURE_PATH=/tmp/w-n7s9-2c-e2e-stale.png npm test -- specs/n7s9-coordinate-retry.spec.ts --project=desktop-chromium` | stale/실패/재시도 E2E | 2 | 1 | `/tmp/w-n7s9-2c-e2e.log` |

### E2E 캡처

- 의도한 성공 캡처 `/tmp/w-n7s9-2c-e2e-stale.png`는 테스트가 제품 화면에 도달하기 전에 실패해 생성되지 않았다.
- 실제 실패 캡처: `/home/better0101/projects/mytradingdesk/.worktrees/w-n7s9-2/tests/e2e/test-results/n7s9-coordinate-retry-N7S9-5b708-ected로-표시하고-15초-stale을-고지한다-desktop-chromium/test-failed-1.png`.
- Codex가 위 실패 캡처를 실제 열람했으며 Next 404 화면임을 확인했다. 서버 원출력도 `GET /trading/markets/candle-store 404`였다. direct server URL에는 `/trading` gateway prefix를 붙이지 않아야 했지만, “E2E 1회만” 제약 때문에 재실행하지 않았다.

### 커밋 SHA

- `d945b1779bd021a7afa262384204b06aa49f1f7c` — `fix: close W-N7S9 stage2c blockers` (`w-n7s9-2`, 제품·테스트 14파일, `docs/jobs/**` 제외)

### 미확인 항목

- UI stale/실패 E2E 동작과 성공 캡처: 2건이 선택됐지만 잘못 지정한 direct URL의 `/trading` prefix 때문에 모두 404에서 실패했다. E2E 1회 제한을 지키기 위해 반복하지 않았다. 단위 반례, tsc, ESLint는 통과했다.
- 운영 Redis 6379, 실브로커, 실주문, push, main 통합, 배포는 금지 범위라 실행하지 않았다. `.env`는 열거나 수정·출력하지 않았다.

## 2단계-d

### 수정·커밋

- 커밋 메시지만 한국어로 amend했다. 이전 `d945b1779bd021a7afa262384204b06aa49f1f7c`는 `b01dab84c3ab865f0c52dbd4e164e6e14afb50f6` (`W-N7S9 2단계-c 차단 사항을 해소한다`)로 바뀌었다. `git diff --exit-code d945b177 b01dab84`는 exit 0이고 출력이 없어 내용 diff는 0이다.
- `tests/e2e/specs/n7s9-coordinate-retry.spec.ts`는 다른 N13 spec과 같이 `WEB_GATEWAY_URL` 기준 `/trading/markets/candle-store`로 진입하도록 고쳤다. 모바일 skip을 제거하고 desktop/mobile 캡처 이름을 프로젝트별로 분리했다.
- 위 E2E spec 수정은 별도 커밋 `7ef871f602b8743085e326d57bafa487a842987f` (`N7S9 E2E 경로와 모바일 검증을 바로잡는다`)에만 담았다. `docs/jobs/**`는 커밋하지 않았다.

### E2E 1회 실행·캡처 열람

| 검사 | 선택 수 | exit | 원로그 | 판정 |
|---|---:|---:|---|---|
| `WEB_GATEWAY_URL=http://127.0.0.1:13029 N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts/w-n7s9-2d npm test -- specs/n7s9-coordinate-retry.spec.ts --project=desktop-chromium --project=mobile-chromium` | 4(desktop 2 + mobile 2) | 1 | `/tmp/w-n7s9-2d-e2e.log` | 실패·현행 후보 E2E 미확인 |

- URL 404는 해소되어 desktop/mobile 모두 캔들스토어 화면과 재시도 상호작용에 도달했다. 그러나 재사용한 `/tmp/n13-step1-artifacts/w-n7s9-2/candidate/workspace` build가 2단계-c 전의 오래된 source snapshot이었다. 그 snapshot의 `CandleIngestionPanel.tsx`에는 `15초 초과—새 snapshot 필요`만 있고, 현행 소스의 `expectedSnapshotUntrusted`·`인증 미확인—새 snapshot 필요`·`snapshot stale 또는 조회 실패`가 없다. 따라서 4건 모두 새 stale/read-failed 단언에서 실패했다.
- 의도한 성공 캡처 `/tmp/n13-step1-artifacts/w-n7s9-2d/desktop-chromium-n7s9-stale-retry.png`와 `/tmp/n13-step1-artifacts/w-n7s9-2d/mobile-chromium-n7s9-stale-retry.png`는 단언 전 실패로 생성되지 않았다.
- 실제 열람한 실패 캡처:
  - desktop stale: `/home/better0101/projects/mytradingdesk/.worktrees/w-n7s9-2/tests/e2e/test-results/n7s9-coordinate-retry-N7S9-5b708-ected로-표시하고-15초-stale을-고지한다-desktop-chromium/test-failed-1.png`
  - mobile stale: `/home/better0101/projects/mytradingdesk/.worktrees/w-n7s9-2/tests/e2e/test-results/n7s9-coordinate-retry-N7S9-5b708-ected로-표시하고-15초-stale을-고지한다-mobile-chromium/test-failed-1.png`
  - desktop read-failed: `/home/better0101/projects/mytradingdesk/.worktrees/w-n7s9-2/tests/e2e/test-results/n7s9-coordinate-retry-N7S9-8fc74-ot으로-복구하고-네트워크-실패는-표-안에-남긴다-desktop-chromium/test-failed-1.png`
- 열람 결과 desktop stale 화면은 구 문구와 활성 재시도 버튼을, mobile stale 화면은 같은 구 상태의 표를, desktop read-failed 화면은 `Failed to fetch`와 갱신되지 않은 구 증거 행을 보여 source mismatch와 일치했다. 캡처에서 계좌·키·실브로커 정보 노출은 보지 못했다.
- 사용자 지정 E2E 1회 제한을 지켜 추가 실행하지 않았다. 따라서 현행 `7ef871f6` 후보의 성공 E2E와 성공 캡처는 미확인이다.

### 제한 준수·남은 미확인

- 운영 Redis 6379, 실브로커, 실주문, push, main 통합은 실행하지 않았다. `.env`는 열람·수정·출력하지 않았다.
- 미확인: 현행 2단계-c 제품 소스로 새로 만든 격리 build에서 desktop/mobile 4건 통과 및 두 성공 캡처 생성·열람.

## 2단계-e

### 격리 build 소스 증명

- 대상 worktree `/home/better0101/projects/mytradingdesk/.worktrees/w-n7s9-2`는 실행 전후 브랜치 `w-n7s9-2`, HEAD `7ef871f602b8743085e326d57bafa487a842987f`, clean이었다.
- `N13_SOURCE_PHASE=staged`, `N13_EXPECTED_HEAD=7ef871f602b8743085e326d57bafa487a842987f`, `N13_EXPECTED_TREE=f8ac154cfcafa12ba7da6306c0c8a8b1f16fe674`로 고정했다. 실행 전 source proof와 최종 `candidate-manifest.json` 모두 verified HEAD/tree가 기대값과 일치했다.
- 새 격리 산출물 `/tmp/n13-step1-artifacts/w-n7s9-2e`에서 workspace/backtester/watch-live를 현행 tree로 다시 build했다. build ID는 각각 `nuEQoHRtEQFtisxmiwCHe`, `ftuka1fr2gIX52dhtWLCO`, `ECAaNdaPPh6ZKbNdBeCpk`다.
- source proof 원로그는 `/tmp/w-n7s9-2e-source-proof.log`, 4건 선택 확인 원로그는 `/tmp/w-n7s9-2e-list.log`, 최종 manifest/proof는 `/tmp/n13-step1-artifacts/w-n7s9-2e/candidate-manifest.json`과 `/tmp/n13-step1-artifacts/w-n7s9-2e/candidate-source-proof.json`에 있다.

### E2E 실행 결과

| 실행 | desktop 선택·통과 | mobile 선택·통과 | exit | 원로그 | 판정 |
|---|---:|---:|---:|---|---|
| 첫 webServer 기동 | 2·0(테스트 미진입) | 2·0(테스트 미진입) | 1 | `/tmp/w-n7s9-2e-e2e-attempt1.log` | 테스트 환경 실패 |
| 의존성 준비 후 최종 실행 | 2·2 | 2·2 | 0 | `/tmp/w-n7s9-2e-e2e.log` | 통과 |

- 첫 기동은 workspace build 성공 뒤 지정 worktree의 backtester `node_modules`가 없어 `candidate/.../node_modules/.bin/next ENOENT`로 종료됐다. 제품 단언 실패가 아닌 격리 테스트 환경 누락으로 분류했다. 실패 산출물은 `/tmp/n13-step1-artifacts/w-n7s9-2e-attempt1`에 보존했다.
- 새 설치·lockfile 변경 없이 주 작업 공간에 이미 설치된 backtester 의존성(Next `16.1.6`, Recharts `3.7.0`)을 임시 symlink로 읽어 최종 실행했고, 종료 뒤 symlink를 제거했다. 주 작업 공간의 제품 파일과 지정 worktree는 수정하지 않았다.
- 최종 실행은 `tests/e2e/specs/n7s9-coordinate-retry.spec.ts` 4건을 worker 1로 실행해 desktop 2/2, mobile 2/2, 합계 4/4가 통과했다. N13 네트워크 카운터는 API forward, unexpected, external, broker, order send가 모두 0이었다.

### 성공 캡처 열람

- desktop: `/tmp/n13-step1-artifacts/w-n7s9-2e/desktop-chromium-n7s9-stale-retry.png` — 직접 열람했다. `인증 미확인—새 snapshot 필요`, `미확인 · snapshot stale 또는 조회 실패`, `rejected · attempts_exhausted`, 비활성 재시도 버튼을 확인했다.
- mobile: `/tmp/n13-step1-artifacts/w-n7s9-2e/mobile-chromium-n7s9-stale-retry.png` — 직접 열람했다. 좁은 viewport의 가로로 잘린 표 안에서 동일 stale/read-failed 상태와 rejected 결과 행을 확인했다. 이 레이아웃 관찰은 이번 E2E 완주 범위에서 제품 수정으로 확대하지 않았다.
- 두 캡처에서 계좌·키·실브로커 정보 노출은 보지 못했다.

### 커밋·제한·미확인

- 제품 결함이 재현되지 않아 제품·테스트 수정 및 신규 커밋은 없다. 신규 커밋 SHA: 없음(현행 HEAD `7ef871f602b8743085e326d57bafa487a842987f` 유지).
- 이 `docs/jobs/**` 보고서만 주 작업 공간에서 갱신했고 gitignore 대상이라 add/commit하지 않았다. push, main 통합, 배포는 수행하지 않았다.
- `.env`는 열람·수정·출력하지 않았고 운영 Redis 6379, 운영 컨테이너, 실브로커, 실주문에는 접근하지 않았다.
- 미확인: 운영 환경 동작과 실데이터 연결은 금지 범위라 확인하지 않았다. 지정 desktop/mobile 합성 E2E에는 남은 실패가 없다.

## 2단계-f

### 구현·커밋

- 기준 HEAD `7ef871f602b8743085e326d57bafa487a842987f`에서 추가 항목 W-N7S9-2f의 (a)~(f)만 구현·검증했다.
- worktree 커밋: `c0736073e8ca4a0b81f6b3ab6f3693089e239a88` — `W-N7S9 2단계-f 검증 공백을 보완한다` (tree `4157468c9d0d01ea34e1be39bb56d88c8fef8437`). 검사 종료 뒤 worktree는 clean이다.
- Go egress mock server의 OAuth 요청과 실제 broker endpoint 요청을 분리 계수해 KR 8-send 예약이 `3+3+2` 물리 송신으로 끝나고 cap=1의 첫 503이 재송신되지 않음을 고정했다.
- deferred 검사는 첫 프로세스의 HTTP 서버와 `EngineState`를 종료한 뒤 같은 durable journal로 `CandleIngestionService`를 새로 열어 `queued_for_next_window` 복원과 다음 dispatch의 CSV/proof/완료 상태를 확인한다.
- L은 개별 raw가 모두 8MiB 이하이면서 다른 bucket 합산이 64MiB를 넘는 반례, 실제 pinned `ReadView`의 창 밖 경계, calendar proof 불일치, no-trade typed unavailable, 실제 GET handler 전후 파일·여섯 worker flag·broker 호출 불변을 추가했다.
- H는 KR D/W/M/Y·과거 1m·today 3m와 US D의 실제 라우트 함수를 호출해 `persistence_coverage` identity/status/reason을 검사한다.
- 모바일 E2E는 재시도 버튼에 `scrollIntoViewIfNeeded`와 `toBeInViewport`를 적용한 뒤 disabled assertion 및 캡처를 수행한다.

### 항목별 실행 결과

모든 원로그 첫 줄에 대상 SHA, 실행 명령, 선택 건수, exit code가 있다. (a)의 로그 본문에는 네 존 이름을 각 실행 앞에 기록했고 `Pacific/Honolulu`는 사용하지 않았다.

| 항목 | 명령 | 선택 건수 | exit code | 결과 | 로그 경로 |
|---|---|---:|---:|---|---|
| (a) 4TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} CARGO_TARGET_DIR=/tmp/mtd-w-n7s9-2-target GOCACHE=/tmp/mtd-w-n7s9-2-go-cache cargo test --offline --locked {n7s9,n7s9_lrh_,n14_d_} -- --nocapture --test-threads=1` | 300 (TZ별 35+13+27) | 0 | 통과 | `/tmp/w-n7s9-2f-rust-4tz.log` |
| (b) Go 물리 송신 카운터 | `GOCACHE=/tmp/mtd-w-n7s9-2-go-cache go test . -run '^TestN7S92FKRPageCapCountsPhysicalEgressSends$' -count=1 -v` | 1 | 0 | 통과 | `/tmp/w-n7s9-2f-go-egress.log` |
| (c) deferred 저장→재시작→완료 | `CARGO_TARGET_DIR=/tmp/mtd-w-n7s9-2-target GOCACHE=/tmp/mtd-w-n7s9-2-go-cache cargo test --offline --locked n7s9_2f_deferred_persists_restart_and_next_dispatch_completes -- --nocapture --test-threads=1` | 1 | 0 | 통과 | `/tmp/w-n7s9-2f-deferred-restart.log` |
| (d) 다른 bucket 누적 64MiB 초과 | `CARGO_TARGET_DIR=/tmp/mtd-w-n7s9-2-target GOCACHE=/tmp/mtd-w-n7s9-2-go-cache cargo test --offline --locked n7s9_2f_other_buckets_exceed_cumulative_budget_with_individually_allowed_files -- --nocapture --test-threads=1` | 1 | 0 | 통과 | `/tmp/w-n7s9-2f-cumulative-budget.log` |
| (e) H/L 실제 경로·반례 | `CARGO_TARGET_DIR=/tmp/mtd-w-n7s9-2-target GOCACHE=/tmp/mtd-w-n7s9-2-go-cache cargo test --offline --locked {n7s9_2f_h_,n7s9_2f_l_} -- --nocapture --test-threads=1` | 5 (H 2 + L 3) | 0 | 통과 | `/tmp/w-n7s9-2f-hl-routes-counterexamples.log` |
| (f) 모바일 E2E | `N13_SOURCE_PHASE=commit N13_EXPECTED_HEAD=c0736073e8ca4a0b81f6b3ab6f3693089e239a88 N13_EXPECTED_TREE=4157468c9d0d01ea34e1be39bb56d88c8fef8437 N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts/w-n7s9-2f WEB_GATEWAY_URL=http://127.0.0.1:18080 npm test -- --config=playwright.n13.config.ts specs/n7s9-coordinate-retry.spec.ts --project=mobile-chromium` | 2 | 0 | 통과 | `/tmp/w-n7s9-2f-mobile-e2e.log` |

### 모바일 캡처·격리 확인

- 캡처: `/tmp/n13-step1-artifacts/w-n7s9-2f/mobile-chromium-n7s9-stale-retry.png` (94,582 bytes). Codex가 원본 해상도로 실제 열람했고, 가로 스크롤된 표 안에 회색 비활성 `이 좌표 재시도` 버튼과 `rejected · attempts_exhausted · LS 2/KIS 1` 상태가 보임을 확인했다.
- source proof는 commit SHA/tree가 위 후보와 일치한다: `/tmp/n13-step1-artifacts/w-n7s9-2f/candidate-source-proof.json`, `/tmp/n13-step1-artifacts/w-n7s9-2f/candidate-manifest.json`.
- `/tmp/n13-step1-artifacts/w-n7s9-2f/network-counters.json`의 API forward, unexpected, external, broker request, order send가 모두 0이다.
- N13 build에 필요한 backtester `node_modules`는 주 작업 공간의 설치본을 임시 symlink로 읽었고 실행 뒤 제거했다. 제품 파일·lockfile에는 변화가 없다.

### 미확인·제한 준수

- Astra 잡 `task-muae7lky-tk39sf`의 result 원문은 이 세션에 조회 가능한 잡/파일 경로로 노출되지 않아 직접 대조하지 못했다. 지시서 마지막 절의 W-N7S9-2f 검수 요약과 실제 소스를 기준으로 (a)~(f)를 구현했다.
- 운영 Redis 6379, 운영 컨테이너, 실브로커, 실주문, push, main 통합, 배포는 실행하지 않았다. `.env`는 열람·수정·출력하지 않았다.
- 지정 합성 검사 (a)~(f)에는 미확인 또는 실패가 남지 않았다. 운영 환경·실데이터 연결은 금지 범위이므로 미확인이다.

## 2단계-g

### 구현·커밋

- 기준 HEAD `c0736073e8ca4a0b81f6b3ab6f3693089e239a88`에서 추가 항목 W-N7S9-2g의 네 반례만 실제 경로로 고쳤다.
- 제품 로직은 바꾸지 않았다. 변경은 `ingestion_coordinates.rs`, `store_routes.rs`, `ls_overseas_chart.rs`의 `#[cfg(test)]` fixture·검사에만 있다.
- worktree 커밋: `43b9d9989516b65a6e9fa9ea3cbbbca18b2da23e` — `W-N7S9 2단계-g 실제 경로 반례를 보강한다` (tree `0aacd328cadff85a12ef5e7242a52e088b14071c`). 커밋 뒤 worktree는 clean이다.

### 반례 4종과 되돌림 관찰

| 반례 | 실제 경로·assert | 결과·원로그 | “되돌리면 실패” 관찰 |
|---|---|---|---|
| 다른 bucket 누적 64MiB | physical-v2 store, WAL, canonical CSV와 날짜별 실제 proof/raw를 만들었다. 선택 bucket `2026-09-18`은 작은 raw이고 다른 bucket 9개는 각각 8MiB 이하이나 합계는 64MiB를 넘는다. `evidence()` 선택 조회 결과가 typed `unavailable/evidence_too_large`인지 확인했다. | 1/1 통과, exit 0, `/tmp/w-n7s9-2g-cumulative-budget.log` | 제품의 proof 과금 입력을 `all_rows`에서 선택 `rows`로 임시 되돌리자 결과가 `complete_ls`가 되어 검사 실패(exit 101). 즉시 복구. 로그 `/tmp/w-n7s9-2g-revert-budget.log`. |
| 원장 창 밖 bucket | 실제 `StoreSelection::New` pinned view와 projection receipt가 있는 store에서 원장 창 밖 `2026-10-01`을 조회했다. ledger와 evidence 모두 `bucket_not_in_ledger_window`, evidence는 `unavailable`인지 확인했다. | 1/1 통과, exit 0, `/tmp/w-n7s9-2g-ledger-window.log` | 제품의 `matching_dates.is_empty()` typed-unavailable 분기를 임시 제거하자 `incomplete/canonical_bucket_missing`으로 떨어져 검사 실패(exit 101). 즉시 복구. 로그 `/tmp/w-n7s9-2g-revert-window.log`. |
| calendar 불일치·no-trade | 실제 physical store/WAL/CSV/proof 위에서 `evidence()`를 두 번 호출해 불일치 calendar는 `calendar_proof_unlinked`, no-trade 원장 항목은 `no_trade_scope_unproven`이라는 정확한 typed unavailable인지 확인했다. 합성 응답을 만들지 않았다. | 1/1 통과, exit 0, `/tmp/w-n7s9-2g-calendar-no-trade.log` | calendar 연결 분기를 임시 제거하면 `complete_ls`, no-trade 분기를 임시 제거하면 `calendar_proof_unlinked`가 되어 각각 검사 실패(exit 101). 매번 즉시 복구. 로그 `/tmp/w-n7s9-2g-revert-calendar.log`, `/tmp/w-n7s9-2g-revert-no-trade.log`. |
| 네 H route GET 불변 | 실제 KR D/W/M/Y·과거 1m·today 3m handler와 US D handler 전후의 data-root 전체 파일 bytes, 여섯 worker flag, mock broker call 수를 비교해 모두 불변·0인지 확인했다. | Rust test 2개 안의 네 route class 통과, exit 0, `/tmp/w-n7s9-2g-h-route-invariants.log` | KR GET에 임시 파일 write 한 줄로 read-only 분기를 되돌리자 파일 bytes 불변 assertion이 실패(exit 101); US route는 그대로 통과해 실패 원인도 국소화됐다. 즉시 복구. 로그 `/tmp/w-n7s9-2g-revert-h-read-only.log`. |

모든 최종 통과 로그의 첫 줄은 후보 tree SHA, 명령, 선택 수, exit를 기록한다. 임시 되돌림 로그도 후보 tree SHA 뒤에 `temporary-revert-*`를 붙여 변형 대상을 구분했고, 실패 확인 뒤 해당 코드는 복구되어 커밋에 들어 있지 않다.

### 회귀·재사용

| 검사 | 처리 상태 | 선택 수 | exit·판정 | 근거·로그 |
|---|---|---:|---|---|
| 기존 Rust `n7s9_2f_*` | 새 실행 | 4 | 0·통과 | deferred 재시작 1, L GET 불변 1, H 실제 route 2. `/tmp/w-n7s9-2g-n7s9-2f-regression.log` |
| 4TZ UTC·Asia/Seoul·America/New_York·Pacific/Kiritimati | 2f 결과 재사용 | 300 | 0·통과(2f 대상) | 제품 시간·calendar·세션 판정 코드는 바뀌지 않고 이번 diff는 test fixture/assertion뿐이다. `/tmp/w-n7s9-2f-rust-4tz.log`의 대상은 `c0736073`; 이번 신규 2g 반례 자체는 위 단일 TZ 국소 실행으로 확인했으며 현 후보의 확장된 `n7s9` 필터 4TZ 재실행으로 확대하지 않았다. |
| 모바일 E2E | 2f 결과 재사용 | 2 | 0·기능 통과(2f 대상) | UI·E2E·frontend·route 제품 코드는 바뀌지 않았다. `/tmp/w-n7s9-2f-mobile-e2e.log`, source proof/manifest는 `/tmp/n13-step1-artifacts/w-n7s9-2f/`. |
| `validate-all --full` | 2f 상태 재사용 | 0 | 미실행·미확인 | 2f에도 통과 결과가 없다. runner가 금지된 `.env`를 읽는 기존 충돌과 이번 지시의 전체 스위트 재실행 금지 때문에 실행하지 않았고 통과로 쓰지 않는다. |

### 모바일 캡처 이전 보고 정정

- `/tmp/n13-step1-artifacts/w-n7s9-2f/mobile-chromium-n7s9-stale-retry.png`를 원본 해상도로 다시 열람했다.
- 2단계-f의 “`rejected · attempts_exhausted · LS 2/KIS 1` 상태가 보임”은 부정확하다. 가로 스크롤이 우측 재시도 버튼을 viewport 안에 둔 탓에 행 왼쪽의 **`rejected` 글자는 화면 밖으로 잘려 보이지 않는다**. `attempts_exhausted · LS 2/KIS 1`도 왼쪽 시작부가 경계에 걸려 있다.
- 회색 비활성 `이 좌표 재시도` 버튼은 viewport 안에서 보이고 E2E의 `toBeInViewport`·disabled assertion은 통과했다. 따라서 버튼 상태 기능 검사는 유효하지만, 캡처가 `rejected` 전체 문구의 시각 노출을 증명한다는 이전 문장만 철회한다.

### 미확인·제한 준수

- 전체 `validate-all --full`의 현 후보 결과, 운영 환경·실데이터 연결은 미확인이다.
- `.env`는 열람·수정·출력하지 않았다. 운영 Redis 6379, 운영 컨테이너, 실브로커, 실주문, push, main 통합, 배포는 실행하지 않았다.
- 보고서만 주 작업 공간에서 수정했으며 `docs/jobs/**`는 add/commit하지 않았다.
