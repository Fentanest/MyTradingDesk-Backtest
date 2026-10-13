# N14 지정 묶음 구현 보고 — 2026-09-19

- 작성: Codx (Sol 구현)
- 작업 공간: `/home/<user>/projects/mytradingdesk-worktrees/n14_chain-20260919`
- 기준 HEAD: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`
- 상속 staged tree: `520d126dc8c11be74cfc0976e5fa2266ccaf3950` (구현 뒤에도 동일)
- 상태: 미커밋 unstaged/untracked 구현. commit·push·배포·외부/브로커 호출 없음.

## 구현 결과

### N14-A2

- Go gateway에 고정 `GET /api/market-calendar` 프록시를 추가했다.
- 허용 query를 `market`, `venue`, `date`로 제한하고 날짜·시장·venue 조합을 gateway에서 검증한다. 상류 경로 선택, mutation, provider 수집 경로는 없다.
- Rust reader의 JSON body와 HTTP status를 보존한다. `state=unverified`는 정상 200으로 통과한다.
- query 1 KiB, 응답 1 MiB, 상류 timeout 5초를 고정했다.

### N14-B

- writer 소유자를 `ls-market-feed`로 두고 `(asset_kind, market, symbol, quote_axis, record_kind)` exact key를 journal/checkpoint에 저장한다.
- B0 정본 상한을 제품 상수로 고정했다: 200,000 keys, record 4 KiB, dirty 256 MiB, directory 1 GiB, flush 1초.
- feed publish와 별도 coalescing writer를 사용한다. journal append와 `fsync`가 끝난 뒤에만 `durable_at` watermark를 반영한다. checkpoint rename의 부모 디렉터리 `fsync`를 journal 절단보다 먼저 수행한다.
- KR trade는 실제 `feed_mode` 한 축, KR orderbook은 원본에 있는 축만 기록한다. US trade는 `session_code`의 `daytime|premarket|regular|after`만 기록한다. session 축을 증명할 수 없는 US orderbook은 저장하지 않는다.
- 실제 `quoted_at`/`price_date`로 최신값을 고르고 늦은 tick이 최신 durable 값을 되돌리지 못하게 했다. restore/observed/durable 시각은 가격 순서를 전진시키지 않는다.
- gateway reader는 checkpoint 뒤 journal을 bounded replay하며 exact-axis 외 값을 반환하지 않는다. corrupt 교체는 이미 검증한 last-good generation을 지우지 않는다.
- `/api/markets/realtime/prices?include_stale=true`는 기존 bus-axis mismatch 조기 반환보다 먼저 실행된다. 명시적 KR venue 또는 US session을 요구하고 Redis exact-axis와 durable exact-axis를 가격 시각 규칙으로 병합한다.
- DTO는 `live_tick|snapshot`, market, symbol, quote_axis, price, source, price_date, 실제 quoted_at 또는 null, observed_at, stale_reason, durable_at을 구분한다. 빈 cold store와 잘못된 session은 완료된 unavailable 행을 반환한다.
- `include_stale`가 없거나 false이면 기존 Redis 분기와 응답을 유지한다. watch-bot/NPS 호출 계약은 바꾸지 않았다.
- compose에 동일 host subpath를 feed RW, gateway RO로 겹쳐 마운트했다. 기존 feed의 shared 전체 RO와 gateway의 기존 shared mount 권한은 넓히지 않았다.

### N14-C0

- `us_candle_store/n14_c0_cohort_test.rs` test-only dry runner를 추가했다. 제품 상태 구조와 실행 경로는 바꾸지 않았다.
- 고정 seed `20260919`, fixture digest `692b483bc93e4fc9ce37fa3ce830e08eaa1c239427777443135f90efafb9d0d4`를 출력한다.
- ref 필드가 없는 구 진행본은 기존 active-only 25종으로 해석하고, 명시 ref 유실·hash 변조는 `campaign_manifest_unavailable`로 차단한다.
- seed·incremental·deepen이 동일한 정렬 membership을 소비하고 D/W/M/Y 분모가 확대되지 않음을 확인한다.
- stage 500 dry plan은 seed 119,500 calls, incremental 3,500 calls, common reserve 5,000 calls로 계산되어 promotion gate=false, product_activated=false, external_calls=0이다. 자동 500종 활성화는 없다.

### N14-D0

- `candle_ingestion/n14_d0_weekend_test.rs` test-only window/queue/measurement runner를 추가했다. 제품 updater·transport·queue를 활성화하지 않았다.
- ET 금·토 20:10에 만든 창을 UTC 시작 +18,000초로 저장한다. 2026-03-06/07, 2026-10-30/31 네 DST 표본과 다음 주 offset 변화를 확인했다.
- 시작 직전/정각/종료, 금요일 휴장 표본, 월말·연말·ISO 연도, 동일 manifest dedupe, 상충 manifest replan, restart, retry 시 `next_attempt_at`만 전진, 창 밖 send 0, D/1m 비차단을 확인한다.
- 고정 seed `20260919`, fixture digest `21a126b97c21fc62716e4565de6bd6d0d4103a04494e634a2f415ce5e7290dbd`를 출력한다.
- 예산 표본만 보면 budget gate=true지만 현재 `ls_coordinator.rs::ExecuteRequest`와 Go coordinator에 `start_utc/end_utc` capability가 없다. 따라서 transport_window_capability=false, promotion_gate=false, product_activated=false, external_calls=0으로 고정했다.

### N14-G0

- `portfolio/n14_g0_rotation_test.go`에 고정 가상 키와 임시 디렉터리만 쓰는 test-only fixture를 추가했다. 운영 key file·secret을 읽지 않고 `Service`/`Source.Fetch`를 생성하거나 호출하지 않는다.
- 제품 `opaqueAccountRef`를 사용해 old/new HMAC mapping을 계산하고 source manifest 불일치·duplicate new alias를 거절하며 orphan의 물리 ref를 보존한다.
- `Prepared → Copying → CatchingUp → Ready → Published → Retiring` 전이를 모델링했다. CatchingUp에서 admission을 닫고 old/candidate applied LSN이 같아야 Ready로 간다.
- mutation payload와 digest를 authoritative WAL에 먼저 append+fsync한 뒤 old/candidate에 적용한다. WAL 뒤 old 적용 전 crash를 재현해 restart replay로 두 store가 같은 LSN에 도달함을 확인한다.
- active pointer는 generation id, key selector/fingerprint, source manifest hash, applied LSN을 file fsync → rename → parent fsync 순으로 공개한다.
- publish 뒤 rollback은 old pointer로 돌아가지 않고 `compat-forward` generation을 새로 공개한다. fixture digest는 `09f33a4ea556b4918bc8bda2c02c54c91892b93e86e0c129f8146cf0c7ed5929`, external_fetch_calls=0이다.

## N14-I 착수 판정

B가 feed snapshot의 exact-axis 입력은 제공하지만 staged N13 source만으로 I 계약은 확정되지 않는다. 다음 입력이 빠져 있어 I를 구현하지 않았다.

1. `handlers/pricing.go`의 `projectionPriceRequest`는 `market/symbol/price/quoted_at`만 받고 `quoted_at`을 RFC3339 필수로 검증한다. B의 `quoted_at=null` date-only snapshot을 표현할 수 없다.
2. 요청에 `valuation_basis`, 제한된 `source(feed_snapshot|daily_close|holding_snapshot)`, `price_date`, `observed_at`, 가격별 exact quote axis가 없다.
3. `holding_snapshot`의 대상 overview generation과 feed/daily/holding 간 선택·우선순위 계약이 없다.
4. `pricing.ResolveInput`은 nonzero `ProjectionAsOf`를 필수로 하며 표시 추정 전용 date basis가 없다.
5. projection response와 resolver에 `next_revaluation_at` 계산 경계가 없다. 관측 비용 TTL과 시장별 요율 effective 경계 중 다음 시각을 고르는 소유 함수도 없다.
6. 현재 `valuation_generation`은 holding generation, pricing revision, venue와 기존 4필드 price request를 hash한다. source·basis·price date를 식별자에 결합할 수 없다.
7. staged frontend는 quote `ts`를 현재 `quoted_at`으로 만들고 가격 없는 보유를 요청에서 제외한다. nullable timestamp snapshot을 projection으로 전달하는 고정 decoder/consumer가 없다.

위 선택을 임의로 정하면 strict projection을 약화하거나 restore 시각을 가격 시각으로 꾸밀 수 있으므로 I는 정확한 입력 계약이 정본화될 때까지 보류한다.

## 실행한 focused 검사

- Gateway: `GOPROXY=off GOSUMDB=off GOTOOLCHAIN=local go test -p 1 . ./handlers ./marketdata ./portfolio -run '^TestN14(A2|B|G0)' -count=1 -v`
  - root compile 성공, A2 2건, B handler 3건, B marketdata 3건(기존 B0 restore 계측 1건 포함), G0 4건 통과. 0 selected/skip 없음.
  - B0 restore: 123,660 records, 5회 p50 3.735s / max 3.769s, max RSS 421,986,304 B, external calls 0.
- Feed: `GOPROXY=off GOSUMDB=off GOTOOLCHAIN=local go test -p 1 ./... -run '^TestN14B' -count=1 -v`
  - 6건 통과(기존 B0 2건 + 제품 regression 4건), 0 selected/skip 없음.
  - B0 writer latency p95 1.138s / max 1.140s로 1.25s / 1.5s 합격값 이내, external/Redis calls 0.
- Rust C0: `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1 cargo test --offline --locked n14_c_ -- --test-threads=1 --nocapture`
  - 4 passed, 0 failed, 0 ignored, 1043 filtered out. 선택 건수 4 확인.
- Rust D0: 같은 명령의 `n14_d_` filter
  - 5 passed, 0 failed, 0 ignored, 1042 filtered out. 선택 건수 5 확인.
- Compose: `docker compose --env-file /dev/null config --no-env-resolution --quiet` 성공.
  - 최초 일반 `docker compose config --quiet`는 detached worktree에 명시 `env_file: .env`가 없어 실행 불가였다. 비밀 env를 복제하지 않고 env-file resolution만 끈 구문 검사를 사용했다.
- `git diff --check` 성공. 상속 index의 `git write-tree`는 `520d126dc8c11be74cfc0976e5fa2266ccaf3950`로 유지됐다.
- Rust에는 기존 `src/store_routes/today_tests.rs:487` unused variable 경고 1건이 있으며 이번 파일과 무관하다.

## 제외·이월

- A3: 공식 CTCA terminal evidence 미충족으로 미구현.
- C/D 제품 활성화: 측정/수송 게이트 미충족으로 미구현.
- E/F, real G key rotation, J: 지정 범위 밖 또는 별도 소유자이므로 미변경.
- full verification, 브라우저/E2E, 배포, commit, push는 실행하지 않았다.
