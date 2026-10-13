# N14 제품 completion 구현 보고 — 2026-09-20

- 작성: Codx (Sol 구현)
- 작업 공간: `/home/<user>/projects/mytradingdesk-worktrees/n14_chain-20260919`
- 기준 HEAD: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`
- 상속 staged tree: `520d126dc8c11be74cfc0976e5fa2266ccaf3950` (종료 확인에서도 동일)
- 상태: unstaged/untracked 제품 구현. commit·push·배포·실브로커·실주문·외부 호출 없음.

## 완료·연결한 제품 단계

### A3 — 유계 연속조회

- 현 제품 `market_calendar_kis_campaign.go`의 공식 예제 배선(`ctx_area_fk/nk` → 다음 `CTX_AREA_FK/NK`, `tr_cont=M|F` → 다음 헤더 `N`)과 send 10회·행 1,000개·wall 180초·요청 15초·물리 send 간격 1초 상한을 대조했다.
- 외부 호출 없는 sender fixture로 2쪽 연속조회, cursor loop, durable page 뒤 crash/resume, 구 claim revision 승계, 429/401 중단을 재실행해 통과했다.
- KIS 원응답으로 terminal 값을 확정할 근거는 여전히 없다. production terminal policy는 OFF이며 unknown terminal을 완료로 꾸미지 않는다.

### B — 축별 마지막 시세

- 이전 묶음의 feed-owned exact-axis journal/checkpoint, gateway bounded reader, `include_stale=true` snapshot DTO와 RO/RW narrow mount를 유지했다.
- `quoted_at` nullable, `price_date`, `observed_at`, `durable_at`을 분리하고 restore/request 시각을 가격 시각으로 대체하지 않는다. 기존 요청은 opt-in하지 않는다.

### C — 미장 1분 cohort

- `us_candle_store/minute_cohort.rs`에 content-addressed immutable manifest를 구현했다. stage, catalog/eligibility hash, policy revision, 정렬 canonical symbols를 보존하며 2 MiB/20,000 symbol을 넘기지 않는다.
- `UsProgress`와 `UsUpdateState`에 additive `minute_cohort_manifest_ref`를 연결했다. ref가 없는 구 상태만 active-only로 읽고, 명시 ref 유실·변조·상태 간 불일치는 `campaign_manifest_unavailable`로 fail closed한다.
- seed/deepen/daily update의 minute leg가 같은 동결 cohort를 쓴다. daily hot/cold와 W/M/Y 분모는 cohort로 넓히지 않았다. manifest 생성은 명시 tooling seam이며 runtime 자동 승격은 없다.

### D — W/M/Y 이월 큐

- `weekend_period_queue.rs`에 W/M/Y 전용 durable queue를 구현했다. key는 market/venue/symbol/period/bucket이며 target/calendar/eligibility hash를 동결한다.
- 동일 manifest는 dedupe하고 상충 manifest는 `replan_needed`로 분리한다. retry는 `next_attempt_at`만 전진시키고 원래 `due_at`을 보존한다. atomic snapshot, restart recovery, item/bytes cap을 둔다.
- ET 금·토 20:10 시작, UTC 절대 +18,000초 창을 사용한다. transport가 signed `start_utc/end_utc` capability를 제공하지 않으면 `blocked_transport_window_capability_unavailable`, 창 밖이면 `outside_weekend_window`이며 legacy 전송 fallback은 없다.

### E — batch 조회 제품 경계

- gateway에 `POST /api/markets/realtime/candles/batch`를 추가하고 Redis pipeline이 종목별 `LRANGE -(max_bars+1) -1`만 읽게 했다. 각 요청 code에 정확히 하나의 `ok|empty|invalid_code|axis_mismatch|redis_error|decode_error|limit_exceeded` 결과를 낸다.
- Content-Type, body bytes, JSON depth/duplicate key/unknown field, code count/length/duplicate/canonical form, venue/session/date/as-of/max bars를 검사한다. OHLCV 비정상값과 부분 decode는 typed failure다.
- session/trading-date/as-of를 exact filtering하고 source/session/capture coverage/finality/observed_at/newest_ts를 보존한다. 응답은 모든 code의 최소 결과 공간을 먼저 예약하고, cap을 넘는 code만 `limit_exceeded`로 바꾼다.
- `MARKET_CANDLE_BATCH_POLICY_JSON`은 revision과 모든 caps가 완전하고 유효할 때만 endpoint를 연다. E0 확정치가 없으면 `503 batch_capability_policy_unavailable`; 구 GET fallback은 호출하지 않는다.

### F — 상한

- 측정되지 않은 상향은 구현하지 않았다. E policy의 `max_codes`도 현 Go hard cap 200을 넘지 못한다. Rust/compose의 현 200/기본 50 계약은 유지한다.
- E0의 동일 fixture cold/warm 20+, p95/p99, CPU/RSS/bytes/hop/cycle 자료가 없으므로 cap promotion은 `blocked_measurement_unavailable`이다.

### G — HMAC key rotation 상태기계

- `portfolio/key_rotation.go`에 `Prepared → Copying → CatchingUp → Ready → Published → Retiring` 제품 상태기계를 구현했다.
- 프로세스 간 `flock` migration lock과 generation lease를 두었다. 요청은 generation lease 뒤 store callback을 실행하며 CatchingUp 진입은 admission을 닫고 기존 lease를 drain한다.
- Copying mutation은 단일 순번 WAL을 먼저 append+fsync한 뒤 old-store callback에 적용한다. candidate는 동일 WAL을 ref 변환해 replay하며 digest·연속 LSN을 검증한다. Ready는 양쪽 applied LSN 일치가 필수다.
- active generation은 generation id/key selector/fingerprint/source manifest hash/applied LSN을 file fsync → rename → parent fsync 순으로 공개한다. publish 후 rollback은 old pointer가 아니라 같은 LSN의 새 compatible generation만 전진 publish한다.
- mapping builder는 입력 identity를 메모리에서만 HMAC하고 결과에는 opaque refs와 broker만 둔다. source manifest mismatch/duplicate new alias를 거절하며 identity 미확인 orphan은 원래 물리 ref로 보존한다. broker Fetch 경로는 없다.

## 계약 부재로 typed blocked인 단계

### E consumer / F promotion

- Rust consumer의 `max_response_bytes`, chunk deadline, cycle deadline, concurrency를 정할 E0 수치가 없다. 이를 임의 기본값으로 활성화하면 정본 순서(H metadata → E0 → E → 재계측 → F)를 깨므로 gateway capability는 명시 policy 없이는 unavailable이고 Rust 전환은 `blocked_measurement_unavailable`로 남겼다.

### G store migration activation

- N13 영속 writer별 migration adapter, v1 원문 manifest reader, v2 conflict validator, automation/audit in-flight admission 참여가 하나의 확정 bundle로 아직 연결되지 않았다. 상태기계와 durable boundary는 제품 코드지만 실제 키·실데이터 이관 및 operator CLI는 `blocked_store_adapter_unavailable`이다.

### I — 세후 평가

- 다음 네 결정이 정본에 없으므로 추측하지 않았다: nullable `quoted_at`의 date basis, 제한된 valuation source와 generation 결합, holding snapshot과 feed/daily 값의 precedence, `next_revaluation_at` 소유 계산.
- 따라서 I는 `blocked_valuation_contract_unavailable`이다. 가격 시각에 restore 시각을 채우거나 임의 우선순위를 추가하지 않았다.

### J — 현재가 방향 DTO/UI

- 현재 portfolio adapter/holding DTO에는 전일 종가가 증명된 normalized daily direction이 없다. `CurrentPrice-AveragePrice`로 backend direction을 합성하면 J 계약을 위반하므로 `direction_unavailable`이 객관적 상태다.
- N13/N15와 같은 frontend 파일은 수정하지 않았다. 현재가 열 색·도움말·기존 UI 기대값 변경은 N13 lane 소유로 기록한다.

## focused 검사

- A3: `go test ./handlers -run '^TestN14AKISCampaignTwoPagesLoopCrashAndLegacyClaim$' -count=1 -v` — 상위 1건과 하위 6건 통과.
- C: `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1 cargo test --offline --locked n14_c_ -- --test-threads=1 --nocapture` — 6 passed, 0 failed, 1043 filtered. C0 digest `692b483bc93e4fc9ce37fa3ce830e08eaa1c239427777443135f90efafb9d0d4` 유지.
- D: 같은 명령의 `n14_d_` filter — 7 passed, 0 failed, 1044 filtered. D0 digest `21a126b97c21fc62716e4565de6bd6d0d4103a04494e634a2f415ce5e7290dbd` 유지.
- E/F/G: `go test ./handlers ./marketdata ./portfolio -run '^TestN14(E|F|G)' -count=1 -v` — handlers 3, marketdata 1, portfolio 6 통과. skip/외부 호출 없음.
- `git diff --check` 통과. 종료 시 `git write-tree`는 상속값 `520d126dc8c11be74cfc0976e5fa2266ccaf3950`와 동일하다.
- Rust의 기존 `src/store_routes/today_tests.rs:487` unused variable 경고는 이번 변경과 무관하다.

전체 검사, 브라우저/E2E, 실제 Redis 성능 계측, 외부 API, 실브로커, 주문, commit, push, 배포는 실행하지 않았다.
