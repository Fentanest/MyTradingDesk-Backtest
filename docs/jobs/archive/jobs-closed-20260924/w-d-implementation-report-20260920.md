# W-D 구현 보고 — N14-D 주말 창 수송 연결 · 2026-09-20

## 제출

- 기준: `64a13de7` (`w-f1` HEAD)
- 작업 공간/브랜치: `.worktrees/w-d` / `w-d`
- 제출 커밋: `6d316069e9f3c5664caf03ef3e94287c2ff666e5` (`N14-D 주말 실행 창을 수송 경계에 연결한다`)
- 상태: worktree clean, push·통합·배포·운영 컨테이너/브로커 호출 없음. `.env` 미열람·미수정.
- `docs/jobs/**`는 커밋하지 않았고 이 보고서만 주 작업 공간에 작성했다.

## 창 정의와 capability

- 실행 창은 `America/New_York` 현지시각 금요일·토요일 각각 20:10부터이며, 종료는 현지시각 덧셈이 아니라 저장된 `start_utc + 18,000초`인 반개구간 `[start_utc, end_utc)`이다. DST fixture 네 창(2026-03-06/07, 2026-10-30/31)도 각각 정확히 18,000초다.
- Rust가 `GET /v2/capabilities`의 정확한 `signed_execution_window=v1`을 확인해야 durable W/M/Y queue를 연다. 404·오류·다른 값은 capability 없음으로 처리하며 true만 캐시한다.
- `start_utc/end_utc`는 Rust `/v2/execute` 서명 본문과 Go 중복 fingerprint/permit에 결합된다. 확정 background W/M/Y(`t8451` gubun 3/4/5, `g3204` gubun 3/4/5, `t3518` jgbn 1)는 창 필드가 없으면 거부한다. D/1m은 admission 전에 bypass한다.
- Go 최종 수송은 토큰 준비 전, permit 대기 뒤, 각 내부 재시도, `client.Do` 직전에 창을 다시 검사한다. 이탈 시 `queued_outside_window`, retryable, 실제 송신 0으로 반환한다. KIS 보충도 `.send()` 직전에 재검사한다.
- capability는 코드 계약과 mock 검사까지 확인했다. 배포 환경의 실제 coordinator capability 응답과 실제 주말 창 관측은 미확인이다.

## durable queue

- 기존 JSON queue를 런타임에 연결했다. 키는 시장·venue·symbol·period·logical bucket id이고 같은 `due_at`은 키 순서로 결정적으로 정렬한다.
- exact target/physical timestamp, calendar·eligibility snapshot, source·execution cursor, failure/retry, isolated, committed 상태를 분리 저장한다. 기존 snapshot에는 serde 기본값을 적용한다.
- 동일 키·동일 plan은 중복 등록 없이 cursor를 갱신하고, 상충 plan은 replan한다. retry는 `due_at`을 보존하고 `next_attempt_at`과 failure/retry 메타데이터만 전진시킨다. 송신/부분 cursor 실패는 queue에 남고 store/WAL merge 뒤에만 complete한다.

## 주말 gate로 옮긴 호출

| leg | admission/호출 위치 | 최종 송신·완료 규율 |
|---|---|---|
| 미장 W/M/Y 초기 backfill·증분 updater·동일 fetch 재시도 | `us_candle_store.rs:1693`, 공통 windowed `g3204` `:1714-1722`; backfill 진입 `:2734-2736`, updater 진입 `:3300-3310` | 부분 cursor는 `:2758-2763` retry, updater merge 뒤 `:3334-3336` complete |
| 미장 W/M KIS supplement/fallback | `us_candle_update.rs:687-701` | 물리 `.send()` 직전 재검사 `:725-732`; 기존 계약상 Y fallback unsupported 유지 |
| 국장 W/M/Y ingestion rebase/repair page (`t8451`) | `candle_ingestion_fetch.rs:626-637` | 공통 LS windowed page transport |
| 미장 W/M/Y ingestion rebase/repair page (`g3204`) | `candle_ingestion_fetch.rs:751-761` | 공통 LS windowed page transport |
| 미장 지수 W evidence/requery (`t3518`) | `candle_ingestion.rs:2356-2370`, `:2384-2392` | 같은 admission/window로 모든 continuation page 처리 |
| Rust LS 최종 위임 | `ls_rest.rs:256`, `:276-284` | capability 확인 뒤 windowed execute |
| Go LS 최종 물리 경계 | `ls-coordinator/egress.go:1019-1035` | `client.Do` 바로 전 재검사, 이탈 시 미송신 |

D/1m 경로는 기존 transport와 cursor를 그대로 사용하며 주말 queue/capability로 막지 않는다. 정기 due 정책, 주문 의미, `series_fetch.rs`는 변경하지 않았다.

## 검증

모든 최종 원로그 첫 줄은 제출 SHA다.

| 검사 | 명령 | 선택/결과 | exit | 원로그 |
|---|---|---:|---:|---|
| Rust N14-D | `CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n14_d_ -- --nocapture` | 11 passed, 0 failed (0건 아님) | 0 | `/tmp/w-d-rust-n14d.log` |
| Go N14-D | `GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -run TestN14D -count=1 -v` (`apps/open-trading-api/ls-coordinator`) | 4 passed, 0 failed | 0 | `/tmp/w-d-go-n14d.log` |
| Go ls-coordinator 전체 | `GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -count=1 -v` | 108 test/subtest RUN, package PASS | 0 | `/tmp/w-d-go-all.log` |
| 변경 영향 Rust 모듈 | `ls_coordinator::tests::`, `ls_rest::tests::`, `candle_ingestion_fetch::tests::`, `candle_ingestion::tests::`, `us_candle_store::incremental::tests::`, `us_candle_store::tests::`, `weekend_period_queue::tests::`를 직렬 실행; 아래 기존 실패 1건만 `--skip` | 161 passed, 0 failed, 기존 1건 제외 | 0 | `/tmp/w-d-rust-related.log` |
| 기존 실패 격리 | `cargo test ... us_candle_store::tests::budget_stops_before_starting_a_new_leg -- --nocapture` | 1 selected, 0 passed, 1 failed | 101 | `/tmp/w-d-debug-budget.log` |
| TZ matrix | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} cargo test ... n14_d_ -- --nocapture --test-threads=1` | 각 11 passed, 합계 44; 네 TZ 동일 | 0 | `/tmp/w-d-tz-matrix.log` |
| diff | `git diff --check HEAD^ HEAD` | 제출 diff 1건 검사 | 0 | `/tmp/w-d-diff-check.log` |

### 관련 Rust 기존 실패 판정

`us_candle_store::tests::budget_stops_before_starting_a_new_leg`는 격리해도 expected 2 / actual 3으로 실패한다. 제출 diff는 이 테스트가 참조하는 `RunBudget`, `minute_seed_pages`, `build_update_legs`와 테스트 본문을 바꾸지 않았고, 기준 커밋 `64a13de7`의 해당 본문·함수도 제출본과 동일하다. 오래된 주석은 첫 두 leg가 D+1m이라고 가정하지만 현재 leg 순서에서는 세 번째 leg를 시작한 뒤 예산이 소진된다. W-D 소유 범위 밖 기존 결함이므로 제품 동작이나 기대값을 임의 수정하지 않았고, 관련 모듈 표는 이 한 건을 명시적으로 제외해 실행했다.

## 미확인·후속

- 배포 뒤 실제 금/토 ET 20:10 창에서 capability 협상, queue drain, 창 종료 시 송신 0을 운영 관측해야 한다.
- 전체 Rust crate PASS는 주장하지 않는다. 확대 진단에서 위 기존 예산 테스트 외 기존 watch-bot 테스트 이상도 관찰되어, W-D 필수·영향 범위 원로그만 제출 근거로 사용했다.
- main 통합, push, 배포는 통합 담당 범위다.

## W-D-b — lane 별칭 우회·KIS 최종 경계·큐 재개·국장 W/M/Y 신규 거부 수리

### 제출

- 기준/선행 완료: `6d316069e9f3c5664caf03ef3e94287c2ff666e5`.
- 별도 구현 커밋: `a1e3157280069ef3ccadc228de570d18e06df534` (`N14-D 주말 큐 재개와 최종 송신 경계를 보강한다`).
- 브랜치/작업 공간: `w-d` / `.worktrees/w-d`; 구현 커밋 뒤 clean. push·main 통합·배포·운영 컨테이너·브로커·coordinator 요청 없음. `.env` 미열람·미수정.
- 이 보고서만 주 작업 공간에서 수정했으며 `docs/jobs/**`는 구현 커밋에 포함하지 않았다.

### 항목별 변경

1. `ls-coordinator/egress.go:420-431`은 `parseLane`이 정규화한 `LaneBackground`를 창 필수 판정에 사용한다. 따라서 canonical lane뿐 아니라 `background`·`repair`·`backfill` 별칭도 창 없는 확정 W/M/Y를 거부한다. `:945`, `:965`, `:1031-1044`에서 토큰/permit/정책 대기 뒤 실제 `client.Do` 직전까지 같은 창을 재검사한다. `api-gateway-go/kis/client.go:131-146`, `:301-306`은 토큰 준비 뒤 각 물리 business 송신 직전에 caller hook을 실행한다. gateway는 `handlers/candle_ingestion.go:65-112`에서 18,000초 Fri/Sat ET 20:10 헤더를 소비하고 국내 fallback `:292-299`, 미국 fallback `:364-369`에 연결한다. 만료는 typed `queuedOutsideWindowError`, 실제 business 송신 0이다.
2. durable queue는 `weekend_period_queue.rs:203-244`에서 같은 논리 plan의 실행 날짜·원천·cursor 관측값만 갱신하고 `due_at`/retry를 보존한다. `:360-377`의 W/M/Y logical bucket과 `:452-466`의 시장·venue·symbol·period·bucket 전용 manifest로 날짜/원천 전환을 plan identity에서 제외했다. `:255-287`은 호출자가 요청한 키가 아니라 전역 `due_at→key(symbol 포함)` 선두만 admission하며, 뒤 키의 우회를 `waiting_for_earlier_due_item`으로 거부한다. `:156-168`, `:296-349`과 ingestion `candle_ingestion.rs:3196-3197`, `:3224-3225`, `:3342-3346`을 연결해 transport/부분 page는 retry, 검증 거부는 proof 저장 뒤 isolated, WAL/store·proof 완료 뒤 complete한다.
3. LS/KIS 원천 전환 키를 통일했다. 미국 backfill은 `us_candle_store.rs:2734-2747`, updater는 `us_candle_update.rs:82-98`에서 `leg.bucket_id`를 공통 `fetch_daily`에 전달하며 KIS supplement의 기존 logical bucket과 일치한다. 국장 updater의 target date는 `candle_store.rs:2887-2921`, `:3360-3668`을 통해 LS/KIS 실행기 모두에 전달된다. 런타임 날짜·provider snapshot이 바뀌어도 같은 manifest를 유지하는 반례와 실제 plan 충돌만 `ReplanNeeded`가 되는 반례를 `weekend_period_queue.rs:766-824`에 고정했다.
4. 국장 updater·backfill·rebase·KIS fallback과 미장 지수 W requery를 모두 공통 admission 및 서명 창으로 연결했다. 창 밖에서는 transport 진입 전에 `queued_outside_window`, 창 안에서는 windowed transport까지 진행한다. route matrix 회귀는 `weekend_period_queue.rs:861-939`, LS 실제 permit/최종 경계는 `ls-coordinator/n14_d_test.go:73-130`, KIS 토큰 뒤 최종 경계는 `kis/client_test.go:16-49`에서 검증한다.
6. 기준 `64a13de7` archive 사본에서 `budget_stops_before_starting_a_new_leg`를 독립 실행했다. expected 2 / actual 3의 동일 기존 실패(exit 101)를 `/tmp/w-d-b-baseline-budget.log`에 보존했다.

### 호출 연결 전수 표

| 경로 | admission/논리 키 | 창 전달·최종 송신 | terminal 상태 |
|---|---|---|---|
| 국장 W/M/Y backfill | `candle_store.rs:982-1031` → `:1113-1126` | `:1129-1142` → `ls_rest.rs:348-365` | fetch/store 실패 retry `:1155-1167`, merge 뒤 complete `:1172` |
| 국장 W/M/Y updater | 실행기 target date `candle_store.rs:2887-2921` → `update_symbol_period_ls` `:2121`, admission `:2161-2173` | updater `:2174-2180` → `fetch_chart_candles_for_update` `:950-977` → `ls_rest.rs:431-448` | fetch/no-data/store retry `:2188-2196`, `:2278-2282`; merge 뒤 complete `:2287` |
| 국장 W/M/Y rebase | updater와 같은 admission `candle_store.rs:2161`; rebase 진입 `:2226-2233` | `fetch_full_history_for_rebase` `:2045-2074` → `ls_rest.rs:348-365` | 미허가/transport/부분/commit retry `:2221`, `:2238`, `:2248`, `:2259`; replace 뒤 complete `:2254` |
| 국장 W/M/Y KIS fallback | `candle_store.rs:2350-2385`, 같은 target logical bucket; gateway 서명 창 capability 명시 | Rust 헤더·사전 경계 `:2397-2402` → handler `candle_ingestion.go:292-299` → KIS token 뒤 hook `kis/client.go:301-306` → `httpClient.Do` `:306` | 전체 성공 complete `candle_store.rs:2519`, 오류 retry `:2525`; gateway 만료 typed 미송신 |
| 미장 W/M/Y LS backfill/updater | `us_candle_store.rs:1693-1708`; backfill logical bucket `:2734-2747`; updater `us_candle_update.rs:82-94`의 `leg.bucket_id` | windowed `g3204` `us_candle_store.rs:1714-1725` | transport retry `:1743`, cursor retry/complete `:2769-2771`, updater complete `:3346` |
| 미장 W/M KIS supplement | `us_candle_update.rs:688-706`, LS와 같은 `leg.bucket_id` | 헤더 `:720-721`, `.send()` 직전 재검사 `:725-732`, gateway handler `candle_ingestion.go:364-369`, KIS final hook `kis/client.go:301-306` | 창 이탈 retry `us_candle_update.rs:716`, `:729`; store/proof 뒤 complete `:752` |
| 국장 W/M/Y ingestion repair/rebase page | `candle_ingestion_fetch.rs:68-102` → `:654` | windowed `t8451` `:658-667` | transport retry `:682`; proof handle `:735` → 공통 complete/retry/isolated `candle_ingestion.rs:3196-3346` |
| 미장 W/M/Y ingestion repair/rebase page | `candle_ingestion_fetch.rs:68-102` → `:790` | windowed `g3204` `:794-803` | transport retry `:818`; proof handle `:882` → 공통 terminal 전이 |
| 미장 지수 W ingestion requery | `candle_ingestion_fetch.rs:1024-1039` | windowed `t3518` `:1043-1052` | transport retry `:1067`, proof handle `:1104-1118` → 공통 terminal 전이 |
| 미장 지수 W evidence walk | `candle_ingestion.rs:2364-2382` | 모든 continuation을 같은 window로 `:2393-2403` | transport retry `:2410-2412`; 완전 walk 뒤 complete `:2509-2511` |
| LS lane alias/최종 경계 | canonical lane 판정 `ls-coordinator/egress.go:420-448` | 검사 `:945`, permit 뒤 `:965`, 물리 송신 직전 `:1031`, `client.Do` `:1044` | `queuedOutsideWindow` retryable, broker send 0 |
| KIS gateway 최종 경계 | 헤더 parser `handlers/candle_ingestion.go:65-112` | 국내/미국 handler `:292-299`, `:364-369` → hook `kis/client.go:301-306` | typed `queuedOutsideWindowError`, business send 0 |

D/분봉은 admission helper에서 기존 경로로 bypass한다. N7-G due 판정, A0·주문 의미, durable queue 형식의 재작성, `series_fetch.rs`는 변경하지 않았다.

### 검증

아래 원로그 첫 줄은 해당 검사 소스 SHA다. 현재 제출 검사는 `a1e3157280069ef3ccadc228de570d18e06df534`, 비교 archive는 표의 기준 SHA다.

| 검사 | 명령 | 선택/결과 | exit | 원로그 |
|---|---|---:|---:|---|
| Rust N14-D | `CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test n14_d_ -- --nocapture` | 16 passed, 0 failed | 0 | `/tmp/w-d-b-rust-n14d.log` |
| 관련 Rust 모듈 | `ls_coordinator::tests::`, `ls_rest::tests::`, `candle_ingestion_fetch::tests::`, `candle_ingestion::tests::`, `us_candle_store::incremental::tests::`, `us_candle_store::tests::`, `weekend_period_queue::tests::` 직렬; known failure 1건 skip | 166 passed, 0 failed, 1 known 제외 | 0 | `/tmp/w-d-b-rust-related.log` |
| LS Go N14-D | `GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -run TestN14D -count=1 -v` | 6 selected, 6 passed | 0 | `/tmp/w-d-b-go-ls-n14d.log` |
| LS Go 전체 | `GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -count=1` | 60 top-level selected, package PASS | 0 | `/tmp/w-d-b-go-ls-all.log` |
| gateway Go N14-D/KIS 경계 | `GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -run TestN14D -count=1 -v` | 3 selected, 3 passed | 0 | `/tmp/w-d-b-go-gateway-n14d.log` |
| 4 TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} ... cargo test n14_d_ -- --nocapture --test-threads=1` | 각 16, 합계 64 passed | 0 | `/tmp/w-d-b-tz-matrix.log` |
| 제출 diff | `git diff --check HEAD^ HEAD` | 1 commit diff | 0 | `/tmp/w-d-b-diff-check.log` |
| 기준 budget 반례 | `64a13de7` archive에서 `cargo test ... budget_stops_before_starting_a_new_leg -- --nocapture` | 1 selected, 1 failed (expected 2 / actual 3) | 101 | `/tmp/w-d-b-baseline-budget.log` |
| gateway 확대 전체 | `GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -count=1` | 632 top-level selected; 범위 밖 기존 2 failed | 1 | `/tmp/w-d-b-go-gateway-all.log` |
| gateway 기존 실패 대조 | `6d316069` archive에서 위 실패 2건만 `-run` | 2 selected, 동일 2 failed | 1 | `/tmp/w-d-b-go-gateway-base-existing.log` |

gateway 확대 검사의 실패는 `TestN160aProductionR05USColdWarmStale`의 기존 cache fixture key 불일치와 `TestN13U11Retained3mResponsesShowDateAndLimitDefect`의 저장소에 없는 `docs/jobs/archive/.../000660-J-3m-130.json` 의존이다. 바로 앞 기준 `6d316069` archive에서도 두 건 모두 동일 재현되어 W-D-b 신규 결함으로 분류하지 않았다. 기대값·fixture를 약화하거나 범위 밖 파일을 수정하지 않았다.

### 미확인·후속

- mock·fixture 경계까지만 확인했다. 실제 운영 금/토 ET 20:10 창의 coordinator capability, KIS 토큰 대기 중 창 종료, durable queue drain은 운영 배포 뒤 관측이 필요하다.
- 전체 Rust crate PASS는 주장하지 않는다. 관련 모듈에서는 기준 archive로 확인한 budget known failure만 명시적으로 제외했다.
- push·main 통합·배포는 수행하지 않았다.

## W-D-c — 2차 검수 차단 3건 수리

### 제출

- 선행 완료 커밋: `6d316069e9f3c5664caf03ef3e94287c2ff666e5`, `a1e3157280069ef3ccadc228de570d18e06df534`.
- 별도 구현 커밋: `e9bc80dccbd41a0495d8dfaf2a90e9b426fe39cf` (`N14-D 실패 격리와 재조회 창을 연결한다`).
- 브랜치/작업 공간: `w-d` / `.worktrees/w-d`; 구현 커밋 뒤 clean. push·main 통합·배포·운영 요청 없음. `.env` 미열람·미수정.
- 제품 변경은 위 worktree의 네 파일에만 커밋했고, 이 보고서만 주 작업 공간에서 수정했다. `docs/jobs/**`는 커밋하지 않았다.

### 항목별 변경

2. updater의 실행 상태와 durable weekend queue 상태를 연결했다. `us_candle_update.rs:137-187`이 queue 항목의 retry/isolated/completed 전이를 공통 처리하고, budget/window defer는 `:324-343`, fallback 불가와 provider 시도 소진은 `:349-383`, 재시도 대기는 `:501-523`에서 각각 queue에 반영한다. `weekend_period_queue.rs:312-380`, `:542-585`는 등록된 W/M/Y 키에만 원자적으로 적용되는 `*_if_present` API를 제공한다. `us_candle_update.rs:1164-1210` 반례는 선두 C00이 실제 admission 뒤 terminal 실패로 isolated되고, retry 송신 없이 다음 C01이 같은 실제 전역 queue admission을 통과해 송신·complete됨을 고정한다. `:1214-1236`은 deferred 항목이 `next_attempt_at`을 전진시켜 선두에서 빠지는 것을 확인한다.
3. E-DQ 국장 재조회 W/M/Y를 공통 weekend admission과 창 전달에 연결했다. `candle_ingestion.rs:2231-2282`의 호출 공통부가 논리 bucket을 만들고 queue admission 뒤 success=complete, transport error=retry로 전이한다. 실제 handler는 `:2286-2353`에서 KST 종료일과 LS capability를 구하고 W/M/Y에 `fetch_daily_chart_windowed`를 호출한다. D는 admission 없이 기존 `fetch_daily_chart`를 유지한다. `:3615-3710` route matrix는 actual handler 공통 호출부를 경유해 W/M/Y 창 안 windowed 송신, D direct 송신, W 창 밖 미송신을 전수 확인한다.
4. 기준 budget 반례는 `git archive 64a13de7` 사본과 전용 `/tmp/mtd-w-d-baseline-target`으로 새로 빌드·실행했다. 원로그에 정확한 소스 SHA, archive 경로, 생성된 테스트 바이너리 `/tmp/mtd-w-d-baseline-target/debug/deps/core_engine_rust-12adbd3ad8f0a971`, assertion 6213행, expected 2 / actual 3, exit 101을 함께 보존했다.
5. KIS 최종 경계 반례를 `api-gateway-go/handlers/candle_ingestion_test.go:162-212`에 보강했다. 실제 ingestion 창 parser로 만든 창을 실제 KIS client 호출에 전달하고, 토큰 요청 중 clock을 반개구간 종료점으로 전진시킨 뒤 typed `queuedOutsideWindowError`와 business 송신 0을 확인한다.

### 호출 연결 전수 표 갱신

| 경로 | admission/논리 키 | 창 전달·최종 송신 | terminal 상태 |
|---|---|---|---|
| 국장 W/M/Y backfill | `candle_store.rs`의 `backfill_symbol_period` 공통 weekend admission | LS `fetch_daily_chart_windowed` | fetch/store 실패 retry, merge 뒤 complete |
| 국장 W/M/Y updater | `candle_store.rs`의 `update_symbol_period_ls`, target logical bucket | LS updater windowed chart | fetch/no-data/store 실패 retry, merge 뒤 complete |
| 국장 W/M/Y rebase | updater와 같은 admission/논리 키 | full-history windowed LS transport | 미허가/transport/부분/commit 실패 retry, replace 뒤 complete |
| 국장 W/M/Y KIS fallback | LS와 같은 target logical bucket | gateway 서명 창 → token 뒤 KIS before-send hook | 오류 retry, 전체 성공 complete, 창 만료 typed 미송신 |
| 미장 W/M/Y LS backfill | `us_candle_store.rs` 공통 admission/`leg.bucket_id` | windowed `g3204` | 부분 cursor retry, store/WAL merge 뒤 complete |
| 미장 W/M/Y updater | `us_candle_store.rs` admission, `us_candle_update.rs`의 같은 `leg.bucket_id` | updater executor의 실제 queue 창 | defer/retry-wait는 retry, terminal은 isolated, 성공은 complete (`us_candle_update.rs:137-187`, `:324-523`) |
| 미장 W/M KIS supplement | LS와 같은 `leg.bucket_id` | Rust 사전 경계 → gateway → token 뒤 KIS before-send hook | 창 이탈 retry, store/proof 뒤 complete; Y fallback unsupported는 isolated |
| 국장 W/M/Y ingestion repair/rebase page | `candle_ingestion_fetch.rs` 공통 admission | windowed `t8451` | transport retry, proof 결과에 따라 complete/retry/isolated |
| 미장 W/M/Y ingestion repair/rebase page | `candle_ingestion_fetch.rs` 공통 admission | windowed `g3204` | transport retry, proof 결과에 따라 complete/retry/isolated |
| 미장 지수 W ingestion requery | `candle_ingestion_fetch.rs` 공통 admission | windowed `t3518` | transport retry, proof 결과에 따라 complete/retry/isolated |
| 미장 지수 W evidence walk | `candle_ingestion.rs` evidence admission | 모든 continuation에 같은 window | transport retry, 완전 walk 뒤 complete |
| 국장 E-DQ W/M/Y requery | `candle_ingestion.rs:2231-2266`, `e-dq` logical bucket | actual handler `:2323-2343` → windowed LS chart | 성공 complete `:2269-2273`, 오류 retry `:2275-2278`; D bypass |
| LS lane alias/최종 경계 | canonical background lane과 caller-bound 창 | permit/policy 대기 뒤 `client.Do` 직전 재검사 | 이탈 시 retryable queued, broker 송신 0 |
| KIS gateway 최종 경계 | ingestion header parser가 caller 창 생성 | token 준비 뒤 실제 business 송신 직전 hook | typed `queuedOutsideWindowError`, business 송신 0 |

D/분봉은 기존 transport/cursor를 유지하고 weekend queue나 capability로 막지 않는다. N7-G due 정책, A0·주문 의미, queue 저장 형식, `series_fetch.rs`는 변경하지 않았다.

### 검증

제출 검사의 원로그 첫 줄은 `e9bc80dccbd41a0495d8dfaf2a90e9b426fe39cf`, 기준 반례 원로그 첫 줄은 `64a13de7e53b2dcfc24e651c7468bb488236316c`다.

| 검사 | 명령 | 선택/결과 | exit | 원로그 |
|---|---|---:|---:|---|
| Rust N14-D | `CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n14_d_ -- --nocapture` | 19 selected, 19 passed | 0 | `/tmp/w-d-c-rust-n14d.log` |
| 관련 Rust 모듈 | `ls_coordinator::tests::`, `ls_rest::tests::`, `candle_ingestion_fetch::tests::`, `candle_ingestion::tests::`, `us_candle_store::incremental::tests::`, `us_candle_store::tests::`, `weekend_period_queue::tests::` 직렬; 기준 known failure 1건 명시적 skip | 169 selected, 169 passed, known 1 제외 | 0 | `/tmp/w-d-c-rust-related.log` |
| LS Go N14-D | `(cd apps/open-trading-api/ls-coordinator && GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -run TestN14D -count=1 -v)` | 6 selected, 6 passed | 0 | `/tmp/w-d-c-go-ls-n14d.log` |
| gateway Go N14-D | `(cd apps/open-trading-api/api-gateway-go && GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -run TestN14D -count=1 -v)` | 4 selected, 4 passed | 0 | `/tmp/w-d-c-go-gateway-n14d.log` |
| 4 TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test ... n14_d_ -- --nocapture --test-threads=1` | 각 19, 합계 76 passed | 0 (각 TZ 0) | `/tmp/w-d-c-tz-matrix.log` |
| 제출 diff | `git diff --check HEAD^ HEAD` | 1 commit diff | 0 | `/tmp/w-d-c-diff-check.log` |
| 기준 budget 반례 | `64a13de7` archive에서 `CARGO_TARGET_DIR=/tmp/mtd-w-d-baseline-target CARGO_BUILD_JOBS=4 cargo test ... budget_stops_before_starting_a_new_leg -- --nocapture` | 1 selected, 1 failed (expected 2 / actual 3) | 101 | `/tmp/w-d-c-baseline-budget.log` |

### 미확인·후속

- mock/fixture 경계까지만 확인했다. 실제 운영 금/토 ET 20:10 창의 queue drain, LS capability, 토큰 대기 중 KIS 창 종료는 배포 뒤 관측이 필요하다.
- 전체 Rust crate와 Go 전체 회귀 PASS는 주장하지 않는다. 지시된 N14-D·관련 모듈만 실행했고, 기준 archive로 재현한 budget known failure 한 건은 관련 Rust 실행에서 명시적으로 제외했다.
- push·main 통합·배포는 수행하지 않았다.

## W-D-d — 3차 검수 차단 3건 + Clippy Admission 수리

### 제출

- 기준/선행 완료: `e9bc80dccbd41a0495d8dfaf2a90e9b426fe39cf`.
- 별도 구현 커밋: `6eee852278765525108ce0e44965c62da22f7fa7` (`N14-D 격리 재개와 조회 전용 입장을 분리한다`).
- 브랜치/작업 공간: `w-d` / `.worktrees/w-d`; 구현 커밋 뒤 clean. push·main 통합·배포·운영 요청 없음. `.env` 미열람·미수정.
- 제품 변경은 지정 worktree의 Rust 네 파일에만 커밋했고, 이 보고서만 주 작업 공간에서 수정했다. `docs/jobs/**`는 커밋하지 않았고 `git add -f`를 사용하지 않았다.

### 항목별 변경

1. 격리 재시도를 durable queue에 연결했다. `weekend_period_queue.rs:405-428`, `:674-684`가 명시 재시도에서 같은 키를 `Isolated→Queued(next_attempt_at)`로 되살리며 실패 횟수는 보존하고 격리 표지만 해제한다. `us_candle_update.rs:178-194`, `:320`은 7일 cold retry와 명시 재시도의 공통 cycle reset에서 provider 실행 전에 이 전이를 수행한다. `us_candle_store.rs:4649`의 수동 재시도도 cycle reset을 허용한다. `us_candle_update.rs:1265-1321`은 격리→다음 실행 직전 Queue 상태 확인→LS 복구 성공→Completed를 고정하고, queue 단위 반례는 `weekend_period_queue.rs:1163-1198`에 있다.
2. E-DQ 조회와 적재 원장을 분리했다. `weekend_period_queue.rs:135-151`, `:573-611`의 `QueryPeriodAdmission`은 동일 signed weekend window만 전달하고 durable 적재 큐를 enqueue/complete/retry하지 않는다. `candle_ingestion.rs:2234-2257`, `:2299-2334`가 이를 사용하므로 조회 성공이 적재 `Completed`를 선점하지 않는다. `:3596-3680` 반례는 K/N 각각 연속 2회 조회 뒤 적재 큐가 비어 있고, 같은 N 좌표의 후속 적재가 admission·complete되는지 확인한다.
3. 조회 admission 키와 실제 LS 송신 모두 요청 거래소 원문을 유지한다. `candle_ingestion.rs:2248-2255`는 `normalize_venue` 없이 K/N을 넘기고 `:2307-2334`는 admission의 venue를 windowed transport에 그대로 사용한다. `weekend_period_queue.rs:1201-1233`은 K/N/U 키가 서로 분리되고 원문 그대로인 반례다.
4. `weekend_period_queue.rs:104-107`, `:311-315`에서 `Admission::Admitted.item`만 `Box<PeriodQueueItem>`로 바꿔 의미를 유지하며 큰 enum variant를 제거했다. 최종 Clippy JSON에서 이 enum 진단은 0건이다.

### 검증

아래 원로그 첫 줄은 모두 제출 SHA `6eee852278765525108ce0e44965c62da22f7fa7`이다.

| 검사 | 명령 | 선택/결과 | exit | 원로그 |
|---|---|---:|---:|---|
| Rust N14-D | `CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n14_d_ -- --nocapture` | 22 selected, 22 passed | 0 | `/tmp/w-d-d-rust-n14d.log` |
| 관련 Rust 모듈 | `ls_coordinator::tests::`, `ls_rest::tests::`, `candle_ingestion_fetch::tests::`, `candle_ingestion::tests::`, `us_candle_store::incremental::tests::`, `us_candle_store::tests::`, `weekend_period_queue::tests::` 직렬; 기준 known failure `budget_stops_before_starting_a_new_leg`만 명시적 skip | 172 selected, 172 passed, known 1 제외 | 0 | `/tmp/w-d-d-rust-related.log` |
| LS Go N14-D | `(cd apps/open-trading-api/ls-coordinator && GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -run TestN14D -count=1 -v)` | 6 selected, 6 passed | 0 | `/tmp/w-d-d-go-ls-n14d.log` |
| gateway Go N14-D | `(cd apps/open-trading-api/api-gateway-go && GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -run TestN14D -count=1 -v)` | 4 selected, 4 passed | 0 | `/tmp/w-d-d-go-gateway-n14d.log` |
| 4 TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test ... n14_d_ -- --nocapture --test-threads=1` | 각 22, 합계 88 passed | 0 (각 TZ 0) | `/tmp/w-d-d-tz-matrix.log` |
| Clippy JSON·W-D 경고 | `(cd apps/open-trading-api/core-engine-rust && CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo clippy --message-format=json)` | cargo 0; 789 raw diagnostics; `Admission` large_enum_variant 0; 기준 `e9bc80dc` 대비 전체 792→789, 유일한 code 변동 `large_enum_variant -3` | 0 | `/tmp/w-d-d-clippy-baseline.log` (`/tmp/w-d-d-clippy.jsonl`) |
| 현 브랜치 Clippy baseline 판정 | `python3 scripts/check-validation-warning-baseline.py --manifest scripts/validation-warning-baseline.json --tool cargo-clippy --input /tmp/w-d-d-clippy.jsonl` | 789/181, 선행 W-R03/R05 미통합 경고 때문에 실패; W-D `Admission`은 0 | 1 | `/tmp/w-d-d-clippy-baseline.log` |
| 제출 diff | `git diff --check HEAD^ HEAD` | 1 commit diff | 0 | `/tmp/w-d-d-diff-check.log` |

### 미확인·후속

- Clippy 전체 baseline PASS는 주장하지 않는다. `w-d` 기준점에는 병렬 W-R03 경고 정리와 W-R05 중복 제거·dead_code 허용목록이 없어서 기준 커밋에서도 동일한 비-W-D 경고군이 판정을 실패시킨다. 같은 환경의 전/후 JSON 대조에서 W-D 변경의 유일한 경고 변동은 `large_enum_variant` 3건 감소이며 `Admission` 진단은 0건이다. 통합 담당은 W-R03/R05와 합친 후보에서 baseline을 다시 실행해야 한다.
- mock/fixture와 로컬 durable 파일 경계까지만 확인했다. 실제 운영 금/토 ET 창의 7일 재시도·수동 재시도와 E-DQ 연속 조회는 배포 뒤 관측 대상이다.
- 전체 Rust crate·Go 전체 회귀 PASS는 주장하지 않는다. 지시된 N14-D·관련 모듈·Go 경계·4 TZ만 실행했고, 기존 budget 실패 한 건은 관련 Rust 묶음에서 명시적으로 제외했다.
- push·main 통합·배포는 수행하지 않았다.

## W-D-e — 수동 격리 재개의 요청 입구 연결

### 제출

- 기준/선행 완료: `6eee852278765525108ce0e44965c62da22f7fa7`.
- 별도 구현 커밋: `3db961ba81c00f414edd6e24a83288b0fb563888` (`N14-D 수동 격리 재시도 입구를 연결한다`).
- 브랜치/작업 공간: `w-d` / `.worktrees/w-d`; 구현 커밋 뒤 clean. push·main 통합·배포·운영 요청 없음. `.env` 미열람·미수정.
- 제품·테스트 변경은 지정 worktree의 Rust 두 파일만 커밋했다. 이 절만 주 작업 공간 보고서에 추가했고 `docs/jobs/**`는 커밋하지 않았으며 `git add -f`를 사용하지 않았다.

### 변경과 계약 유지

1. `coordinate_retry.rs:272-280`의 eligibility 분기만 최소 변경했다. 기존 `missing_retryable + provider_transient`와 `kis_queued` 허용은 그대로 두고, `owner=us_incremental`, `timeframe=W|M|Y`, `execution_state=settled`, `coverage_state=missing_terminal|fallback_unsupported`가 모두 맞는 격리 확정 주기 좌표만 추가 허용한다. D, 국장 owner, 비terminal 상태, 완료/no-trade/not-expected 상태는 계속 거부한다. `post_handler`의 live snapshot descriptor·revision 재검증, 현재 native checkpoint 재조회, owner별 preflight, 단일 좌표 journal fsync-before-202 흐름은 바꾸지 않았다.
2. `coordinate_retry.rs:343-403`에 두 terminal 표현의 허용, D/국장/비terminal 거부, durable journal `queued` 저장과 재개방 뒤 보존을 고정했다. 공개 보호 POST의 실제 HTTP 입구와 202/재POST idempotency는 기존 `api-gateway-go/handlers/n7s9_lrh_test.go::TestN7S9LRHCoordinateRetryIsProtectedDurableAndIdempotent`를 같은 최종 SHA에서 다시 실행했다. 따라서 보호 HTTP POST → Rust 단일 좌표 payload → accepted/queued 계약을 기존 N7S9 R 경계와 함께 유지한다.
3. `us_candle_update.rs:1000-1032`, `:1040-1048`, `:1074-1095`, `:1277-1338`에서 복구 fixture 한 건에만 명시 미래 ET 주말 시각을 주입했다. 두 번째 실행은 더 이상 admission을 생략하지 않고, `Isolated→Queued`를 provider 실행 직전에 확인한 뒤 실제 `admit_confirmed_period_at`을 통과하고 LS 성공 후 durable queue `Completed`까지 확인한다. 공용 2026 fixture와 제품 시계·창 계산은 바꾸지 않았다.

`coordinate_retry.rs`는 W-N7S9-2 소유 파일과 통합 충돌 가능성이 있으므로, 통합 시 대조할 제품 변경 범위는 모듈 헤더 2줄과 `eligibility`의 `isolated_confirmed_period` 분기뿐이다. 나머지 변경은 같은 파일의 W-D-e 회귀 테스트다. endpoint body, journal schema, dispatcher, `manual_retry_window`, current-target 제한, 7일 `not_before`, provider cap, request binding/E-CTL 의미는 수정하지 않았다.

### 검증

아래 원로그 첫 줄은 모두 제출 SHA `3db961ba81c00f414edd6e24a83288b0fb563888`이다.

| 검사 | 명령 | 선택/결과 | exit | 원로그 |
|---|---|---:|---:|---|
| Rust N14-D | `CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n14_d_ -- --nocapture` | 23 selected, 23 passed | 0 | `/tmp/w-d-e-rust-n14d.log` |
| Rust N7S9 retry | `CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n7s9_lrh_retry_ -- --nocapture` | 3 selected, 3 passed | 0 | `/tmp/w-d-e-rust-n7s9-retry.log` |
| LS Go N14-D | `(cd apps/open-trading-api/ls-coordinator && GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -run TestN14D -count=1 -v)` | 6 selected, 6 passed | 0 | `/tmp/w-d-e-go-ls.log` |
| gateway Go N14-D/N7S9 HTTP | `(cd apps/open-trading-api/api-gateway-go && GOCACHE=/tmp/mtd-w-d-go-cache go test ./... -run 'TestN14D|TestN7S9LRHCoordinateRetry' -count=1 -v)` | 5 selected, 5 passed; 보호 coordinate-retry HTTP POST 포함 | 0 | `/tmp/w-d-e-go-gateway.log` |
| 4 TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati}` 각각에서 위 Rust `n14_d_`와 `n7s9_lrh_retry_` 실행 | TZ별 23+3, 합계 104 passed | 0 | `/tmp/w-d-e-tz-matrix.log` |
| 제출 diff | `git diff --check HEAD^ HEAD` | 1 commit diff | 0 | `/tmp/w-d-e-diff-check.log` |

### 미확인·후속

- 공개 HTTP 경계는 gateway의 실제 Fiber route와 mock Rust upstream, Rust eligibility/journal과 주말 admission/복구는 로컬 durable fixture로 각각 확인했다. 운영 gateway→Rust 프로세스 연결, 실제 공급자 호출, 실제 ET 주말 창 관측은 운영 요청 금지에 따라 수행하지 않았다.
- 전체 `validate-all --full`·배포 gate는 병렬 작업 통합 후보에서 통합 담당이 수행할 항목이며 이 브랜치 결과로 통합 후보 통과를 주장하지 않는다.
- push·main 통합·배포는 수행하지 않았다.

## W-D-f — 수동 재시도를 다음 주말 창에 재등록

### 제출

- 기준/선행 완료: `3db961ba81c00f414edd6e24a83288b0fb563888`.
- 별도 구현 커밋: `4fb05b12c569316b1885ad0c6da4fa78c810f55a` (`N14-D 수동 재시도를 다음 주말 창에 재등록한다`).
- 브랜치/작업 공간: `w-d` / `.worktrees/w-d`; 구현 커밋 뒤 clean. push·main 통합·배포·운영 요청 없음. `.env` 미열람·미수정.
- 제품·계약·테스트 변경 12파일만 지정 worktree에 커밋했다. 이 절만 주 작업 공간 보고서에 추가했고 `docs/jobs/**`는 커밋하지 않았으며 `git add -f`를 사용하지 않았다.

### 변경과 계약

1. `coordinate_retry.rs`에 typed 상태 `queued_for_next_window`와 `RetryPreflight`를 추가했다. 보호 POST는 live snapshot/current revision을 다시 확인하고 US 격리 W/M/Y preflight를 거친 뒤 journal을 fsync하며, 주말 큐를 `Isolated→Queued(next_attempt_at=다음 ET 금/토 20:10 창 시작)`로 바꾸고 HTTP 202를 반환한다. worker wake는 이 새 상태도 포함한다. 동일 principal+idempotency replay와 같은 좌표의 active command는 큐를 재변경하지 않고 기존 receipt를 HTTP 200으로 돌려 W-N7S9-2 멱등 계약을 유지한다.
2. `us_candle_store.rs`는 W/M/Y terminal 격리 좌표를 기존 KST 04:00–09:00 수동 창에서 분리하고, 현재 target·durable `Isolated` 큐 항목을 확인한 뒤 strictly-future 주말 창만 선택한다. D 등 기존 즉시 실행 좌표의 수동 창은 바꾸지 않았다. 다음 창 worker가 다시 깨면 기존 US 단일-leg executor가 같은 durable 큐 admission을 거쳐 실행한다.
3. `weekend_period_queue.rs`는 격리 항목의 다음 창 재등록, 동일 재등록의 멱등 유지, 격리 preflight, strictly-future 창 계산을 durable queue API로 고정했다. 요청 시점에는 provider 송신이 없고, 송신 경계는 기존 admission의 `[start_utc,end_utc)`와 transport capability 검사를 그대로 사용한다.
4. `UpdateCoordinateState.manual_retry_ls_budget`를 additive/default 필드로 추가했다. LS 소진 Y `fallback_unsupported`가 다음 창에 들어갈 때만 1로 설정되고, LS physical attempt intent를 영속화하기 전에 0으로 소비된다. 성공은 `Completed`, 실패는 추가 LS나 미지원 KIS 송신 없이 다시 `Isolated(fallback_unsupported)`가 되며 기존 `RunBudget(LS 24/KIS 3/합계 27)` 안에서만 실행한다.
5. 공개 계약 schema와 TypeScript decoder에 새 상태를 추가했다. 테스트 전용 LS auth/cache fixture는 `#[cfg(test)]`로 한정했다. 실제 Go 보호 Fiber POST→실제 Rust Axum preflight→durable queue→주입한 다음 창 시각의 admission→Completed를 한 Rust 테스트에서 연결했고, 동일 POST 재생 200도 함께 고정했다. 별도 Y fixture는 LS 1회 성공/실패 재격리를 모두 확인한다.

N7S9 R §5.4 상태표에 추가할 행은 다음 한 행이다.

| native/current조건 | POST/대기/dispatch |
|---|---|
| US W/M/Y, `settled + missing_terminal|fallback_unsupported`, 같은 좌표의 durable 주말 큐가 `Isolated` | provider 송신 없이 큐를 `Isolated→Queued(next_attempt_at=다음 ET 금/토 20:10 창 시작)`로 fsync하고 202 `queued_for_next_window`; 동일 요청은 200 deduplicated. 다음 창 worker가 자동 admission한다. LS 소진 Y는 그 창의 LS 1회만 재부여하고 성공 시 `Completed`, 실패 시 다시 `Isolated`. |

W-N7S9-2와 대조하면 endpoint/body, operator challenge·scope, payload/operation digest, 단일 current revision, journal fsync-before-202, request binding/E-CTL 비확장, 동일 command 재생은 그대로다. 통합 충돌 가능 hunk는 `coordinate_retry.rs`의 상태 enum·preflight/admit/post handler·테스트와 retry schema/TS enum이다. W-D-f가 더하는 계약은 위 상태 1개, terminal 격리 eligibility의 다음 창 의미, 다음 창 wake뿐이며 일반 `queued|waiting`과 D/KR dispatch 의미는 바꾸지 않는다.

### 검증

아래 원로그 첫 줄은 모두 제출 SHA `4fb05b12c569316b1885ad0c6da4fa78c810f55a`이다.

| 검사 | 명령 | 선택/결과 | exit | 원로그 |
|---|---|---:|---:|---|
| Rust N14-D, 4 TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n14_d_ -- --nocapture --test-threads=1` | TZ별 28, 합계 112 passed; 실제 Go 보호 POST→Rust→다음 창→Completed 포함 | 0 (각 TZ 0) | `/tmp/w-d-f-rust-4tz.log` |
| Rust N7S9 retry, 4 TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n7s9_lrh_retry_ -- --nocapture --test-threads=1` | TZ별 3, 합계 12 passed | 0 (각 TZ 0) | `/tmp/w-d-f-rust-4tz.log` |
| gateway Go HTTP | `(cd apps/open-trading-api/api-gateway-go && GOCACHE=/tmp/mtd-w-d-go-cache go test ./handlers -run 'TestN14D|TestN7S9LRHCoordinateRetry' -count=1 -v)` | 6 selected: 5 passed, 1 fixture-only skipped; skip된 cross-language entry는 위 Rust test가 각 TZ에서 실제 실행·통과 | 0 | `/tmp/w-d-f-go-gateway-http.log` |
| TS retry 계약 | `(cd frontend && node --import /home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/node_modules/tsx/dist/loader.mjs --test src/lib/api/n7s9-lrh.test.ts)` | 3 selected, 3 passed | 0 | `/tmp/w-d-f-ts-contract.log` |
| 제출 diff | `git diff --check 3db961ba81c00f414edd6e24a83288b0fb563888..HEAD` | 1 commit diff | 0 | `/tmp/w-d-f-diff-check.log` |

TS 검사는 worktree에 `tsx` 설치본이 없어 최초 로더 단계에서만 실패했다. 제품·테스트 실행 전 환경 실패로 판정하고, 설치나 네트워크 변경 없이 주 작업 공간의 기존 read-only `tsx` loader를 재사용해 위 3건 통과를 확인했다.

### 미확인·후속

- 운영 gateway/Rust/LS 요청, 실제 공급자 송신, 실제 ET 주말 창은 실행하지 않았다. 검증은 합성 checkpoint·durable queue와 로컬 HTTP fixture까지다.
- 지시서 (4)의 N14 정본 §5와 N7S9 실행 지시서 자체는 “주 작업 공간에서는 이 보고서 한 파일만 수정” 및 `docs/jobs/**` 커밋 금지 조건 때문에 직접 수정하지 않았다. 위 계약 문장과 상태표 한 행을 통합 담당이 정본에 반영해야 한다.
- 전체 `validate-all --full`·배포 gate는 통합 후보에서 수행할 항목이다. 이 브랜치 결과로 전체 회귀·배포 완료를 주장하지 않는다.
- push·main 통합·배포는 수행하지 않았다.

## W-D-g — Y 물리 송신 상한·retry 소유권·실경로 연결 검사

### 제출

- 기준 커밋 `4fb05b12c569316b1885ad0c6da4fa78c810f55a` 위에 `e62fb3d1202a0830460ef7c497a1e3ae1ae78cf7`, `2d0c9ecdaa30dfcade982dd5d2ec15ab9e1958a9`, 최종 `38362763fa0fb6ec3c76e6b7cba9c14774921bb8` (`W-D-g 수동 재시도 실경로 연결을 검증한다`)을 별도 커밋했다. 브랜치 `w-d`는 clean이며 push·main 통합·merge·rebase·배포는 하지 않았다. `.env`, 실제 broker, 실주문, 운영 Redis 6379는 읽거나 호출하지 않았다.
- 제품·테스트 변경만 커밋했다. 이 보고서 W-D-g 절은 주 작업 공간에서 원본 41,785 bytes(`sha256 7a931a895995ebc5a39fc44ef6b998360f32461abbe0ce5243c6eb3ac3092c83`)를 그대로 보존하고 EOF에 추가했으며 `docs/jobs/**`를 add/commit하지 않았다.

### 변경과 연결 증거

1. Y 수동 재시도의 `max_physical_attempts=1`을 Rust `ExecuteRequest`에서 Go `ExecuteRequest/AcquireRequest/Execute`까지 additive로 전달했다. 필드 미지정 조회의 기존 3회 상한과 주문 `maxAttempts=1`은 그대로 유지한다. Rust coordinator HTTP 재시도·g3204 페이지/throttle 슬롯과 Go egress의 broker loop가 모두 명시된 1을 상한으로 사용한다. LS coordinator Go 반례의 broker mock counter는 첫 503 뒤 실제 broker boundary 호출이 1건임을 고정한다. Rust 연결 fixture의 localhost coordinator counter는 coordinator `/v2/execute` 도달 횟수이며 broker counter로 부풀려 쓰지 않는다.
2. 종료 시 활성 `manual_retry_id`를 비우고 `last_manual_retry_id`로 옮긴다. 연결 fixture는 첫 실패 A와 최종 성공 B 각각에서 활성 ID가 null이고 terminal ID가 해당 요청 ID인지 확인한다. 따라서 실행이 끝난 A 때문에 다음 창 B가 `already_running`으로 막히지 않는다.
3. 기존 직접 `admission.complete()` 검사를 실제 경로로 교체했다. Go 보호 POST → Rust preflight/저널 → 실제 `spawn_dispatcher` → `manual_retry_one_at` → Production executor → localhost mock LS coordinator를 거친다. 유효 `UpdatePlan`의 `hot/retry/cold/boundary_cold/cold_total/rotation_days`와 typed leg 재직렬화 해시를 frozen manifest에 넣었다.
4. 고정 시계에서 등록 직후 coordinator 호출 0건, 2026-09-04 20:10 EDT(2026-09-05 00:10Z) 첫 창의 503 1건 뒤 queue `Isolated`, 20:11 EDT의 fresh descriptor/revision 요청 B 등록 뒤 호출 증가 0건, 2026-09-05 20:10 EDT(2026-09-06 00:10Z) 성공 뒤 실제 `candle-store/us/Y/N14DY.csv`, 비어 있지 않은 proof ID, queue `Completed`를 확인한다.
5. 동일한 `n7s9-coordinate-retry-next-window.json` fixture를 `n7s9-coordinate-retry-v1.schema.json`에 AJV로 검증하고, Go typed 구조로 역직렬화·재직렬화한 뒤 TypeScript `decodeCoordinateRetry`가 그 실제 Go 출력 파일을 소비한다. 기존 LS execute fixture의 Go·TS physical-cap 검사도 같은 최종 SHA에서 재실행했다.

### 검증

아래 원로그 첫 줄은 모두 최종 SHA, 실제 명령, 선택 결과, exit를 기록한다.

| 검사 | 실제 명령 | 선택/결과 | exit | 원로그 |
|---|---|---:|---:|---|
| Rust `n14_d_` | `CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n14_d_ -- --nocapture --test-threads=1` | 28 passed, 0 failed/ignored | 0 | `/tmp/w-d-g-rust-n14d.log` |
| Rust `n7s9_lrh_retry_` | `CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n7s9_lrh_retry_ -- --nocapture --test-threads=1` | 3 passed, 0 failed/ignored | 0 | `/tmp/w-d-g-rust-n7s9.log` |
| LS coordinator Go `^TestN14D` | `GOCACHE=/tmp/mtd-w-d-go-cache GOTOOLCHAIN=local go test ./... -run '^TestN14D' -count=1 -v` | 8 passed, 0 failed/skipped; 503 broker counter 포함 | 0 | `/tmp/w-d-g-go-ls.log` |
| gateway HTTP | `GOCACHE=/tmp/mtd-w-d-go-cache GOTOOLCHAIN=local go test ./handlers -run 'TestN14D\|TestN7S9LRHCoordinateRetry' -count=1 -v` | 6 passed, 1 skipped; skip은 Rust가 환경을 주입할 때만 실행되는 cross-language entry이고 Rust N14-D 검사에서 실제 2회 실행 | 0 | `/tmp/w-d-g-go-gateway.log` |
| retry receipt JSON Schema | `/tmp/w-d-g-schema.log` 첫 줄의 기존 AJV 설치본 `node --input-type=module -e ...` 명령 | shared fixture 1건 schema 유효 | 0 | `/tmp/w-d-g-schema.log` |
| TS LS execute + retry 계약 | `node --import /home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/node_modules/tsx/dist/loader.mjs --test src/lib/api/ls-execute-contract.test.ts src/lib/api/n7s9-lrh.test.ts` | 5 passed, 0 failed/skipped; schema 유효 fixture의 Go 재직렬화 출력 실제 소비 포함 | 0 | `/tmp/w-d-g-ts.log` |
| 4 TZ Rust 두 필터 | `/tmp/w-d-g-4tz.log` 첫 줄의 `for tz in UTC Asia/Seoul America/New_York Pacific/Kiritimati; ... n14_d_; ... n7s9_lrh_retry_; done` | 124 passed(각 TZ 28+3), 0 failed/ignored | 0 | `/tmp/w-d-g-4tz.log` |
| 제출 diff | `git diff --check 4fb05b12..HEAD` | W-D-g 3커밋 | 0 | `/tmp/w-d-g-diff-check.log` |

구현 중 첫 연결 실행은 기존 `{}` manifest 때문에 `coordinate_changed`, mock row 날짜가 target과 달라 `Isolated`, 요청 B가 동일 idempotency key라 409가 되는 실패를 각각 확인해 typed manifest·고정 target·B suffix로 고쳤다. 이 디버깅 실행의 tool 반환 원문은 세션에 남지만 당시 `/tmp` 원로그로 보존하지 못했으므로 최종 통과 증거로 사용하지 않는다.

### 이월·미실행

- 전체 `validate-all --full`과 배포 gate는 병렬 작업을 합친 통합 후보에서 통합 담당이 수행할 항목이다. 이 브랜치 결과로 전체 회귀나 운영 배포 완료를 주장하지 않는다.
- 검증은 합성 durable checkpoint/queue와 localhost HTTP mock까지다. 실제 운영 금·토 ET 창, 운영 gateway/Rust/LS 프로세스, 실제 broker는 실행하지 않았다.
