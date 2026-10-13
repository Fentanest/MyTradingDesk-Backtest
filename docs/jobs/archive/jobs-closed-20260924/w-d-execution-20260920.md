# W-D 실행 지시 — N14-D 주말 창 수송 연결 · 2026-09-20

- 정본: 계획 v1.3 §3.2 T-D·§4 W-D(실행 창 정의: ET 금·토 20:10, 각 18,000초, 현지 날짜에서 시작·UTC+18,000초 저장), N14 정본 §5 항목 2·5(:302-311)·§12.3 D행, 반박 r1 [P1 D1]. 구현 허가 있음. 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: 선행 묶음 커밋 뒤 clean 작업트리(기준 HEAD 기록). 파일 소유: `ls_coordinator.rs`, `ls-coordinator/*.go`, `weekend_period_queue.rs`, `main.rs`(mod 활성만; W-F1의 preview allowlist 작업이 먼저 끝난 뒤가 아니면 `main.rs`는 mod 활성 한 줄만 건드린다), W/M/Y leg 파일(`us_candle_store.rs`, `ls_rest.rs`, `us_candle_update.rs`, `candle_ingestion.rs`, `candle_ingestion_fetch.rs`). `series_fetch.rs`는 만지지 않는다(W-E 소유).
- 경로 기준: 짧은 Rust 파일명은 `apps/open-trading-api/core-engine-rust/src/`(예: `candle_ingestion.rs`·`series_fetch.rs`·`main.rs`는 core-engine-rust의 main), `egress.go`는 `apps/open-trading-api/ls-coordinator/egress.go`.
- 현황: `main.rs:120-123` `#[allow(dead_code)] mod weekend_period_queue`, 파일 밖 호출 0; `ls_coordinator.rs:48-61 ExecuteRequest`·Go `coordinator.go:46-77 AcquireRequest/Permit`에 창 필드 없음; 송신 지점 `us_candle_store.rs:2685,3242`, `ls_rest.rs:982,1001`, `us_candle_update.rs:670,708,726-731`(KIS), `candle_ingestion.rs:2349-2353`, `candle_ingestion_fetch.rs:679-680`.

- **병렬 실행 공간(2026-09-21 지정)**: `main.rs`(preview allowlist)는 W-F1이 먼저 고정하므로 이 묶음은 **브랜치 `w-f1`의 최종 커밋에서 분기**한다: `git worktree add .worktrees/w-d -b w-d <w-f1 HEAD>`(경로는 `.git/info/exclude`로 무시됨). `CARGO_TARGET_DIR=/tmp/mtd-w-d-target CARGO_BUILD_JOBS=4`. 편집·테스트·커밋은 worktree·브랜치 `w-d`에서만, main 통합은 통합 담당. 공통 문서(CHANGELOG·review-notes·backlog)는 수정하지 않는다.

## 순서와 바꿀 것
1. **공유 계약 먼저**: Rust `ExecuteRequest`·Go `AcquireRequest/Permit`·`egress.go::Execute/executeOwned`에 실행 창(`start_utc/end_utc`, 서명, 중복 식별 결합)을 optional 필드로 도입. **확정 W/M/Y leg 요청에 창 필드가 없으면 거부**(optional이 우회 경로가 되지 않게), 구 transport(필드 미이해)에는 큐를 열지 않는다. 물리 송신·내부 재시도 직전과 KIS 보충(`us_candle_update.rs:726-731`) 송신 직전에 창 재검사(`now ∈ [start,end)`), 창 밖이면 `queued_outside_window`류 typed 결과로 미송신. LS 최종 경계는 `ls-coordinator`(N18 §3-2)이며 게이트웨이·Rust만 막지 않는다.
2. `weekend_period_queue.rs` 런타임 구성: capability(1번 계약 이해) 확인 뒤에만 활성. 큐 키 = 시장·venue·symbol·주기·logical bucket id; `due_at`·exact target/physical_ts·calendar/eligibility snapshot·원천/실행 cursor·failed/retry/isolated/committed 상태 분리; 동일 버킷 재등록·같은 due tie의 symbol 순서 결정적.
3. leg 연결: 위 송신 지점의 확정 국장·미장 W/M/Y 호출(updater·초기 backfill·retry/fallback·rebase/repair)을 같은 주말 admission으로 통과시키고 창 문맥을 전달. D/1m 경로는 비차단·같은 커서로 막지 않음. 어느 호출을 주말 gate로 옮겼는지 목록을 보고에.

## 바꾸지 말 것
기존 durable queue 재작성 금지, 정기 실행 정책(N7-G due 판정) 유지, A0 주문 차단·`egress.go` 주문 의미 불변, `series_fetch.rs`.

## 검증
- Rust `n14_d_`: 창 직전/시작/종료, DST fixture 2026-03-06/07·10-30/31(네 창 모두 18,000초), 재기동 뒤 큐 복원, 중복/상충 manifest, `due_at` 보존·`next_attempt_at` 갱신, 대기 중 창 이탈 시 송신 0, D/1m 비차단, 창 필드 누락 요청 거부. 0건 선택은 실패.
- Go `ls-coordinator` `TestN14D`: 창 밖 송신 0, 서명 검증 실패 거부, 구 transport 큐 비활성.
- `cargo test` 관련 모듈·`go test ./...`(ls-coordinator) PASS, `git diff --check`.

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-d-implementation-report-20260920.md`(창 정의·capability 상태·leg 목록·검사 표). 이 묶음의 **제품·테스트·설정 파일만** 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지). 운영 관측(실제 주말)은 배포 뒤 별도.

## 추가 항목 W-D-b — 검수 차단 수리: lane 별칭 우회·KIS 최종 경계·큐 재개·국장 W/M/Y 신규 거부 (브랜치 `w-d`, 별도 커밋)

- 배경(Astra `task-mu9xww2x-fkcgzs`, Claude 3렌즈 → **차단 채택**): (1) `egress.go:429`가 lane 문자열이 정확히 `background-repair/backfill`일 때만 창을 요구하는데 `coordinator.go:27`은 `background`·`repair`·`backfill` 별칭도 같은 lane으로 허용 → 별칭으로 창 없이 통과(신규 계약 결함); KIS는 Rust→게이트웨이 요청 직전만 검사하고 `candle_ingestion.go:294`→`kis/client.go:247` 토큰 대기→`:284` 실제 송신 사이 재검사 없음(창 헤더 소비자 0). (3) 큐 재개: updater가 매 실행 오늘 날짜로 조회 범위를 만들어 manifest 해시(`us_candle_store.rs:3222`·`:1703`)가 달라져 토요일 재시도가 `ReplanNeeded`(`weekend_period_queue.rs:193`); LS는 `target_trading_date`, KIS는 `leg.bucket_id`로 키가 달라 원천 전환이 같은 항목에 연결되지 않음; 런타임이 요청 키만 선택(`:409`)해 전역 `due_at→symbol` 순서 미보장; ingestion 경로에 admission 뒤 `complete/retry` 연결 없음. (4) **신규 회귀**: 국장 `candle_store.rs:960` updater·`:1052` backfill·`:1942` rebase가 `ls_rest.rs:454`에 창 `None`으로 이어져 **창 안에서도 W/M/Y 거부**; 국장 KIS fallback(`candle_store.rs:2168`)은 admission 없음; 미장 지수 W ingestion(`candle_ingestion_fetch.rs:986`)의 `t3518` 창 없이 호출 → 거부. (6) 기존 실패 `budget_stops_before_starting_a_new_leg`의 기준 실행 로그 없음; Go `n14_d_test.go:35`는 처음부터 만료된 요청만 검사.
- 바꿀 것: (1) lane 정규화 뒤(별칭→canonical) 창 요구를 적용; KIS 게이트웨이의 실제 송신 직전(`kis/client.go` 토큰 대기 뒤)에 창 헤더를 소비해 재검사(만료 시 typed 미송신). (3) 큐 키·manifest를 **논리 bucket(시장·venue·symbol·주기·logical bucket id)** 기준으로 안정화(실행 날짜를 해시에 넣지 않음), LS/KIS 원천 전환이 같은 큐 항목에 연결되게 키 통일, 런타임 admission이 전역 `due_at→symbol` 순서로 선두를 선택, ingestion 경로에 `complete/retry/isolated` 상태 전이 연결. (4) 국장 updater·backfill·rebase·KIS fallback·미장 지수 W requery 전부를 같은 주말 admission으로 통과시켜 창 문맥을 전달(누락 호출 목록을 `rg`로 재작성해 보고). (6) 기준 커밋(64a13de7) archive 사본에서 `budget_stops…` 실행 로그 확보; Go 테스트에 「창 안 admission → permit/토큰 대기 중 만료 → 최종 송신 0」 반례와 lane 별칭 거부 반례 추가.
- 바꾸지 말 것: 기존 durable queue 재작성, N7-G due 판정, A0·주문 의미, `series_fetch.rs`.
- 검증: Rust `n14_d_`(신규 반례 포함)·관련 모듈, Go ls-coordinator `TestN14D`+gateway KIS 경계 테스트, 4 TZ, `git diff --check`. 원로그 `/tmp/w-d-b-*.log`(첫 줄 SHA).
- 보고·커밋: 보고서 「W-D-b」 절(호출 연결 전수 표), 브랜치 `w-d` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-D-c — 2차 검수 차단 3건 수리: 선두 실패 격리·E-DQ 재조회 창·기준 budget 로그 (브랜치 `w-d`, 별도 커밋)

- 배경(Astra 2차 `task-mu9zek0n-z890sz`, Claude 판정 **차단 채택**): (1)(lane·최종 경계) 해소. 남은 것: (2) **신규 회귀** — `weekend_period_queue.rs:262` 전역 선두 제한이 updater 실패 격리와 연결되지 않아, 미장 Y 조회 실패(`us_candle_store.rs:3335`)로 큐가 `Queued`에 남고 LS 재시도 소진 뒤 `us_candle_update.rs:286`이 원장에는 `FallbackUnsupported`로 격리하지만 **주말 큐를 격리/연기하지 않아** 다른 종목 W/M/Y가 `waiting_for_earlier_due_item`으로 계속 거부(규칙 17-2 fail-isolate 위반); (3) 국장 E-DQ `/internal/candle-ingestion/dq/kr/:symbol`(`candle_ingestion.rs:2259`)이 W/M/Y를 허용하지만 `fetch_daily_chart`→`ls_rest.rs:341` background lane 창 `None`으로 **창 안에서도 항상 거부**(전수 표 누락; route matrix 테스트는 공통 admission만 검사); (4) 기준 budget 로그(`/tmp/w-d-b-baseline-budget.log`)가 첫 줄 SHA와 달리 수리본 바이너리(assertion 6295행, 1,149건)로 실행됨 → 기준 실행 증거 무효. 권고: KIS 테스트가 고정 `errors.New` hook만 사용 — 실제 창 parser·토큰 대기·시계 전진·typed 만료 연결 반례.
- 바꿀 것: (2) updater의 terminal/deferred/isolated 전이를 주말 큐 항목 상태에 연결(실패 좌표는 `isolated`/`retry(next_attempt_at)`로 바꿔 선두에서 제외), 선두 실패 뒤 다음 종목 송신 성공 반례 테스트(barrier/mock 실패 주입). (3) E-DQ kr W/M/Y 재조회를 같은 주말 admission·창 전달로 연결(`fetch_daily_chart`에 창 인자 경유), 전수 표에 추가; route matrix 테스트를 실제 호출처 경유로 보강. (4) 별도 baseline `CARGO_TARGET_DIR`(예: `/tmp/mtd-w-d-baseline-target`)에서 `git archive 64a13de7` 사본으로 `budget_stops_before_starting_a_new_leg -- --nocapture` 재실행, 로그에 소스 SHA·바이너리 경로·assertion 행(6213)·exit 기록. (5) 권고: KIS 최종 경계 테스트를 실제 parser·토큰 대기·시계 전진으로 보강.
- 검증: Rust `n14_d_`(신규 반례 포함)·관련 모듈, Go ls-coordinator·gateway N14-D, 4 TZ, `git diff --check`. 원로그 `/tmp/w-d-c-*.log`(첫 줄 SHA).
- 보고·커밋: 보고서 「W-D-c」 절(전수 표 갱신), 브랜치 `w-d` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-D-d — 3차 검수 차단 3건 + Clippy `Admission` (브랜치 `w-d`, 별도 커밋)

- 배경(Astra 3차 `task-mua0d3pe-he97t1`, Claude 판정 **차단 채택**): 2차 차단 3건 해소(선두 격리·E-DQ 창·기준 로그·KIS 반례). 신규: (1) `us_candle_update.rs:353` 격리 항목을 7일 뒤 재시도할 때 `:690`이 updater 상태만 초기화하고 주말 큐는 `Isolated` 유지(`weekend_period_queue.rs:207`), admission은 `Queued`만 받음(:263) → 공급자 복구 뒤에도 같은 좌표 재송신 불가. (2) E-DQ 조회(`candle_ingestion.rs:2271`)가 저장 없이 조회 성공만으로 `Completed` 기록, 키가 국장 backfill/updater(`candle_store.rs:1007`)와 공유 → 같은 종목·주기·버킷의 후속 적재·반복 재조회 거부. (3) E-DQ의 `N` 요청이 `normalize_venue`(`candle_store.rs:202`)로 `krx` 큐 키가 됨 → 송신 거래소(N)와 큐 좌표 불일치. 추가: W-R05 잔여 Clippy `weekend_period_queue::Admission` large_enum_variant(4/3) — W-D 소유.
- 바꿀 것: (1) 명시적 재시도(7일 재시도·수동 재시도) 시 큐 항목을 `Isolated→Queued(next_attempt_at)`로 재개하는 연결 + 격리→다음 실행→복구 성공 반례. (2) E-DQ 조회는 적재 완료를 기록하지 않는다 — 조회용 admission을 별도 상태(`consumed_by_query`/조회 전용 키)로 두거나 완료 기록을 적재 경로에만 한정; E-DQ 반복 조회와 후속 적재가 거부되지 않는 반례. (3) 큐 키에 요청 거래소(K/N/U)를 그대로 유지(정규화 금지) — K/N 분리 반례·연속 조회 반례. (4) `Admission` 큰 variant를 `Box`로 감싸 large_enum_variant 해소(의미 불변). 
- 검증: Rust `n14_d_`(신규 반례 3+), 관련 모듈, LS/gateway Go N14-D, 4 TZ, clippy baseline에서 `Admission` 소멸 확인, `git diff --check`. 원로그 `/tmp/w-d-d-*.log`(첫 줄 SHA).
- 보고·커밋: 보고서 「W-D-d」 절, 브랜치 `w-d` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-D-e — 수동 격리 재개의 요청 입구 연결 (브랜치 `w-d`, 별도 커밋)

- 배경(Astra 4차 `task-mua1b4ac-bgf0t0`, Claude 판정 **차단 채택** — 요청된 수동 복구 기능 미완료): 7일 자동 재개·조회 분리·K/N·Box·Clippy(792→789, 신규 0)는 해소(비차단). 남은 1건: 공급자 실패 소진 → `Settled/MissingTerminal` 또는 `FallbackUnsupported` → 수동 재시도 요청이 `coordinate_retry.rs:273` eligibility에서 `non_retryable`(HTTP 409)로 거부되어 `us_candle_store.rs:4649` cycle reset·큐 재개에 도달하지 못함(기존 가드와 이번 수리의 연결 누락). 권고: 복구 테스트(`us_candle_update.rs:1298`)가 두 번째 실행 admission을 생략 — 재개→admission→복구 완료까지 연결.
- 바꿀 것: (1) eligibility가 주말 큐 `Isolated` 좌표(위 세 상태)에 대한 수동 재시도를 허용하되 N7S9 R 계약(단일 좌표·보호 POST·durable enqueue·`manual_retry_window` 7일 `not_before`·현재 target 제한·E-CTL 발명 금지)을 유지하도록 정합화; 실제 HTTP 요청 입구(`/…/coordinate-retry` POST)를 거치는 격리 재개 반례(409가 아니라 accepted→큐 `Queued`→admission→복구 완료). (2) 권고 반영: 복구 테스트를 재개→실제 admission→완료까지 연결. (3) `coordinate_retry.rs`는 W-N7S9-2 소유 파일이므로 **eligibility 분기 최소 변경**만 하고 변경 범위를 보고에 명시(통합 시 W-N7S9-2와 대조).
- 검증: Rust `n14_d_`+`n7s9_lrh_retry_*`(회귀 없음), Go 관련, 4 TZ. 원로그 `/tmp/w-d-e-*.log`(첫 줄 SHA).
- 보고·커밋: 보고서 「W-D-e」 절, 브랜치 `w-d` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-D-f — 수동 재시도 의미 확정: 즉시 실행이 아니라 다음 주말 창 재등록 (브랜치 `w-d`, 별도 커밋)

- 배경(Astra 5차 `task-mua1x685-nipmas`, Claude 판정 **차단 채택 + 설계 결정**): eligibility 확장은 적정(비차단). 남은 1건: 수동 실행 창(`us_candle_store.rs:4591`, KST 04:00–09:00)과 W/M/Y 주말 admission 창(ET 금·토 20:10+5h = KST 09:10–14:10/10:10–15:10)이 2026년 104개 창에서 교집합 0 → 수동 재시도 요청이 통과해도 즉시 실행이 창 밖이라 완료 불가; LS 3회 소진 Y는 `:4615`에서 `fallback_unsupported`→409. 실제 POST→preflight→Queued→admission→Completed 반례 부재.
- **Claude 설계 결정(2026-09-21)**: 격리된 W/M/Y 좌표의 수동 재시도는 **즉시 송신이 아니라 주말 큐 재등록**이다. 요청은 보호 POST→preflight 통과→큐 항목 `Isolated→Queued(next_attempt_at = 다음 주말 창 시작)`로 전이하고 HTTP `202 queued_for_next_window`(typed)로 응답; 실제 송신은 다음 창에서 자동 admission이 수행. 수동 창(04–09 KST)은 D/1m 등 즉시 실행 좌표에만 적용. LS 소진 Y의 `fallback_unsupported`는 수동 재시도 시 **다음 창 1회분 LS 예산을 재부여**(bounded, 계약 §5.5 물리 송신 예산 안에서)하고 KIS 보충은 기존 규칙. 이렇게 하면 창 충돌 없이 복구가 완결된다.
- 바꿀 것: (1) 수동 재시도 경로: eligibility 통과 뒤 즉시 실행 대신 큐 재등록+`next_attempt_at`, typed 202 응답, journal에 `queued_for_next_window` 기록(N7S9 R 상태표에 1행 추가 — W-N7S9-2와 대조). (2) LS 소진 Y 재시도 예산 재부여 규칙(다음 창 1회분). (3) 반례: **실제 Go HTTP 보호 POST(미장 W 격리 좌표 fixture)→Rust preflight→큐 Queued→(시계를 다음 창으로 전진)→admission→Completed**를 한 테스트에서 연결; LS 소진 Y 재시도→다음 창 LS 1회 재시도→성공/실패 격리. (4) 문서: N14 정본 §5·W-D 보고에 수동 재시도 의미 기록.
- 검증: Rust `n14_d_`·`n7s9_lrh_retry_*`, Go gateway HTTP, 4 TZ. 원로그 `/tmp/w-d-f-*.log`(첫 줄 SHA).
- 보고·커밋: 보고서 「W-D-f」 절, 브랜치 `w-d` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-D-g — 6차 검수 차단 3건 수리: Y LS 물리 송신 1회 강제·종료된 retry ID 가드·실경로 연결 검사 (브랜치 `w-d`, `4fb05b12` 위 별도 커밋)

- 배경(Astra 6차 `task-mua341tw-fs0u63`, Claude 3렌즈(공급자 송신 예산·durable 큐) **차단 채택**, 원본 확인: `us_candle_update.rs:307`, `us_candle_store.rs:4724`, `egress.go:952`(maxAttempts 3, order만 1), `coordinate_retry.rs:530/630-636`): 창 계산(strictly-future·DST 4TZ 8건)·재등록 경로·멱등·eligibility·계약 소비자·범위는 비차단. **차단**: (1) Y 재시도의 "LS 물리 송신 1회"가 executor 호출 횟수(`one_ls_attempt_only`)에만 적용되고 실제 송신 계층(`us_candle_store.rs:3310` 페이지·호출 예산, Go `egress.go:952` 조회 최대 3회, Rust `ls_rest.rs:1183` throttle 재시도)에는 전달되지 않음 — 첫 LS 응답 503이면 창 안에서 2번째 물리 송신 발생. 보고서의 "LS physical attempt intent 영속화 전 0으로 소비"와 구현이 불일치. (2) 실패 뒤 재격리가 `manual_retry_id`를 유지(`us_candle_update.rs:373`)하고 `us_candle_store.rs:4724` 가드가 "저장 ID ≠ 새 ID → already_running"이라 다음 창 새 요청 B가 실행 전 거부됨(실행 중 작업 없어도). (3) 연결 테스트 `coordinate_retry.rs:630-636`이 admission·`complete()`를 직접 호출하고 manifest에 필수 필드 없는 `{}` 계획을 넣어 dispatcher·native executor·공급자 응답·저장 결과 경로를 검증하지 못함.
- 바꿀 것: (1) Y 1회 예산을 **물리 송신 단위**로 강제: Rust 실행 요청에 physical-attempt cap(=1)을 실어 `ls_rest.rs` throttle 재시도와 페이지 예산이 이를 넘지 않게 하고, Go egress `Execute`에도 요청 필드(예: `max_physical_attempts`, 미지정=기존 3)로 전달해 `maxAttempts`를 1로 제한(공유 계약 변경은 Rust `ExecuteRequest`↔Go `AcquireRequest/Execute` 양쪽 동시·additive). 반례: 첫 LS 응답 503 → 창 안 2번째 송신 0(mock 카운터), 큐 `Isolated` 재격리. (2) 종료된 retry ID와 현재 실행 소유권 분리: 실패/완료 시 `manual_retry_id`를 terminal 기록(예: `last_manual_retry_id`)으로 옮기고 활성 소유권은 실제 실행 중일 때만 유지; 반례: 09-04 20:10 EDT 실패 → 20:11 새 요청 B → 09-05 20:10 창에서 실행 허용. (3) 연결 검사: 보호 POST → 실제 dispatcher/next-window worker → native executor → mock 공급자 응답(성공 1건·실패 1건) → 저장 결과 → 큐 `Completed`/`Isolated`. manifest는 실제 `UpdatePlan` 필수 필드를 갖춘 fixture. 실패 뒤 새 창 재등록도 같은 경로. 등록 시 외부 호출 0건 mock 카운터 assertion 추가. 동일 fixture의 schema→Go→TS 3계층 왕복 1건.
- 바꾸지 말 것: W-D-b~f에서 확정된 창·admission·전역 선두·격리·eligibility 의미, 주문 경로(`contract.Order`의 maxAttempts 1 유지).
- 검증: n14_d·n7s9 retry 4TZ, LS coordinator Go(egress 물리 송신 반례 포함), gateway HTTP, TS 계약, `git diff --check`. 원로그 `/tmp/w-d-g-*.log`(첫 줄 SHA·명령·선택 수·exit).
- 보고·커밋: 보고서 「W-D-g」 절, 브랜치 `w-d` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지, `.env` 금지.
