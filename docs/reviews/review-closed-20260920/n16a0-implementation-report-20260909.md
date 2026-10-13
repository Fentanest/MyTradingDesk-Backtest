# N16-A0 구현 보고 — Codx / Astra, 2026-09-09

상태: 구현·작업 중 검증 완료. 전체 검사·독립 검수·커밋·배포는 root 통합 단계가 남아 있다. 사용자 지시 「까다로운 코딩은 아스트라」에 따라 SOL 초안을 Astra가 인수하여 완성했다. N16 전체 완료나 영속 capture/writer authority 확보를 뜻하지 않는다.

## 착수 게이트

- PROJECT_RULES.md 전문, AGENTS.md, N16-A0 v2 전체, 수정 모듈 헤더를 선독했다.
- 기준 `cb315fe27c05b725ef97770ca4826fc947a09343` → 작업 시작 `a88be50ce3fa50be499957b72a4113873b5ed73e`: `git diff --name-only cb315fe27c05b725ef97770ca4826fc947a09343 HEAD`는 `CHANGELOG.md`, `docs/backlog.md` 두 문서뿐이었다. 제품·검사·Compose 영향 0.
- 열린 todo를 observation/N16-A0로 스캔하여 N16 모 계획의 동일 계약, N17의 「A0는 진단 독립, 내구 authority로 승격하지 않음」을 대조했다. A0 표면의 상반 지시 없음. root가 다른 표면을 병행하며 feed 코드 소유권은 이 구현자에게 한정했다.

## 구현 결과

- `observation.go`: boot UUID/shard/connection generation/registration revision/원천 종목·거래소·feed axis·TR/channel을 보존한다. 전송 전 intent를 만들고 송신 완료, 유효 수신, Lua 저장 수락을 독립 최초 사실로 기록한다. UTC RFC3339Nano, 미관측 null. 재접속 종료와 신규 수신 차단을 같은 mutex 경계에서 수행하고 구 generation의 늦은 write/flush callback만 구 record에 귀속한다.
- `wsmanager.go`: 기존 등록·수신 경로에 sidecar만 연결한다. 등록 identity는 실제 `Symbol → SubscriptionsFor` 매핑에서 얻는다. 다중 후보/식별 불가능 중복 intent는 ambiguous, 근거 없는 TR은 unverified_payload다. 원문 body 종목·가격·량·시간과 기존 normalize 결과를 함께 검사한다. quote의 malformed→0 호환 fallback을 진단 성공으로 읽지 않는다. 응답의 등록 echo key도 대조한다. 키 없는 ACK는 수신/저장 근거가 아니다. write error 때문에 reader를 새로 닫지 않는다.
- `candles.go`, `redisbus.go`: 실제 tick owner를 current bar와 flush snapshot에 결합한다. prev는 prev owner, current는 current owner다. mixed/unknown과 gap filler는 저장 근거에서 제외한다. 기존 Lua의 append/update 및 err=nil에서만 first persist를 기록한다. pipeline 성공/실패는 별도 카운터다. 초안의 production `flushRun` 테스트 훅은 제거하고 테스트가 Redis의 실제 EvalSHA/Lua 인자 경계를 가로채도록 했다. Lua 본문·인자·LIST key·OHLCV·capture/source·순서 불변.
- `main.go`: 기존 세 health 경로의 status/readiness/envelope를 유지한다. 기본은 상수 개수 요약, 상세만 selector/정렬/직렬화한다. 최대 20 codes, parsing 입력도 유한 길이로 제한한다. 모든 관측 추가 메타데이터를 포함해 256KiB 아래에서 자른다. 초안의 전체 wire 복사/반복 전체배열 marshal을 제거했다.
- `testdata/observation/ls-frames.json`: 로컬 원본 `docs/broker-apis/ls-sec-openapi-tr-field-spec.json`의 S3_/K3_/NS3/US3/GSC/H1_/HA_/NH1/UH1/GSH `resExample` 열 개를 내용 변경 없이 추출했다. 원본 경로·SHA256을 fixture에 보존했다. 새 broker/API 조회 0.
- `observation_test.go`: 정본의 신규 최상위 세 묶음을 모두 만들었다. 실제 로컬 WebSocket 등록/수신/취소와 네트워크 접근을 금지한 Redis Hook으로 검사한다. production-only 우회가 아닌 실제 Lua vector를 관측 on/off에서 비교한다.

기각한 방식: 글로벌 현재 shard 조회로 늦은 callback 재귀속, ACK/pipeline을 receive/persist로 승격, quote 정규화의 0 fallback을 유효 payload로 간주, active cap 초과로 feed 중단, mixed/filler를 실제 체결 소유로 인정, health 기본 요청의 종목 전수 직렬화, wire JSON의 sidecar 노출, observer 자체 영구 원장/Redis 키 추가.

## 검증 명령과 원출력

아래 로그/exit 파일은 `/tmp/todo-execution-20260909/`에 있다. live broker·live Redis 요청은 하지 않았다.

| 범위 | 실제 명령(해당 모듈 cwd) | 원출력 | 결과 |
|---|---|---|---|
| 신규 목록 | `go test -list '^TestObservation'` | `n16a0-test-list.log` | 최상위 정확히 3개 선택 |
| 신규 집중 | `go test ./... -run '^TestObservation(FactsSeparateSentReceivedPersisted\|GenerationLifecycle\|LeavesCandleAndCorrectionUnchanged)$' -count=1 -v` | `n16a0-focused.log`, `.exit` | 3개 묶음 PASS, exit 0 |
| race | `go test -race ./... -run '^TestObservation' -count=1` | `n16a0-race.log`, `.exit` | PASS, exit 0, 30.486초 |
| feed 기존 표본 | `go test ./... -run 'Test(CaptureCoverageAndFinalityAreIndependentFields\|GapFillers.*\|SocketStatusesKeepPerShardSubscriptionAndTickFacts)$' -count=1 -v` | `n16a0-feed-regression.log`, `.exit` | 8개 PASS, exit 0 |
| gateway 기존 표본 | `go test ./handlers -run 'Test(MinuteMetadataAggregatesFinalityAndCoverageIndependently\|PartialFeedBarUsesCompleteProviderCorrection\|MinuteTradingDayTail.*)$' -count=1 -v` | `n16a0-gateway-regression.log`, `.exit` | 4개 PASS, exit 0. 부분 feed 봉의 공급자 correction 선택 불변 |
| Rust 기존 표본 | `cargo test --offline evaluates_session_anchors_for_surge_detection -- --nocapture` | `n16a0-rust-regression.log`, `.exit` | 1 passed, 0 failed, 0 ignored, exit 0 |
| 네 시간대 | 각 `TZ=UTC/Asia/Seoul/America/New_York/Pacific/Kiritimati go test ./... -run '^TestObservation' -count=1 -v` | `n16a0-tz-<zone>.log`, `n16a0-tz-results.json` | 4개 TZ 각각 최상위 3개 PASS, exit 0. KST 주입 시계의 UTC 나노초 wire 및 Lua/candle 동일 |
| diff | `git diff --check -- apps/open-trading-api/ls-market-feed` | 터미널 원출력 0행 | exit 0 |

집중 반례: receive-before-write-complete, 원문 가격/량·시간 오류, 키 없는 ACK/quote-only, pipeline failure+candle append 및 반대, update/stale/malformed/unknown Lua/redis.Nil, writer 실패 후 reader 유지 on/off, AddSymbols 기존 시각·revision 보존, serve ctx 취소, 동시 receive/end, 종료 뒤 구 callback, boot reset, ambiguous/unknown TR, record 크기 증가 후 cap 초과·부활 금지, ambiguous receive-index 마지막 record 폐기 시 index도 제거, stable sort/truncation, 세 HTTP 경로의 healthy/degraded 및 invalid query 불변, prev/current 분리, mixed/unknown, 9개 filler 제외와 다음 단일-owner 봉의 저장 성공.

## 상한·메모리 실측과 뜻

집중 테스트의 격리 20,000 intent 입력에서:

- 직렬화 record 추정 payload: **8,388,191 B** ≤ 8,388,608 B(8MiB).
- health의 **전체 관측 추가 영역**: **261,794 B** ≤ 262,144 B(256KiB). 기존 health 본체의 크기는 이 cap 주장이 아니다.
- retained record 16,019개와 loss marker 1개 → matched 16,020, returned 502, truncated=true. unavailable 3,981.
- 동일 fixture 상태의 map bucket 복제 할당 실측: **630,808 B**. Go `runtime.MemStats.TotalAlloc` 차이며 record pointer/string을 재사용하여 records/receiveIndex/tombstone map bucket을 별도 측정했다. 이 fixture는 같은 selector의 ambiguous intent를 많이 만들므로 운영 map 크기 예측이 아니다. record struct/string backing·health 임시 pointer slice·런타임 allocator overhead는 해당 bucket 수치에 포함하지 않는다. **8MiB는 실제 프로세스 RSS/heap 상한이라는 주장이 아니다.**
- receive index는 retained indexed record reference count로 수명을 묶고, loss selector는 최대 16,384개 및 selector 128B 한도로 별도 제한한다. 현재 generation map의 shard 수는 기존 feed shard 구성에서 온다.

현재 boot에 등록 intent가 없으면 `not_observed`; 이전 process의 내용은 상세 응답 `previous_process_records=not_retained`로 구분한다. 이미 폐기한 selector는 not_retained, active 용량 초과는 unavailable이다. bounded tombstone마저 잃은 이후에는 미관측으로 단정하지 않는다. 이 모든 값은 `evidence_grade=diagnostic_only`이며 캔들 전체 완전성이나 영속 보존의 인증이 아니다.

## 통합·배포 인계

- root 요청에 따라 **전체 검사/커밋/배포 미실행**. `scripts/validate-all.sh --full` 및 `scripts/tz-matrix-test.sh all --strict` 각 1회는 root 통합 커밋 직전 단계가 수행한다. CHANGELOG(Codx)/구조도도 root가 통합한다.
- **배포 게이트 미실행, root가 독립 검수 뒤 수행**: `scripts/deploy-compose.sh --check`/`--verify`의 원결과와 정본에 명시한 feed 단일 서비스 immutable-image/config/env/health 대체검증을 기록해야 한다. 실제 core/gateway revision 및 NXT readiness 불변을 대조하고 reader 교체를 편승시키지 않는다.
- 아직 운영 feed를 재기동하지 않았으므로 새 기능의 운영 시각 수집이나 N9 시작 오류 0을 완료로 주장하지 않는다. 거래 없는 시점의 null은 실패라고 단정하지 않는다.

최종 7개 파일의 SHA256은 `/tmp/todo-execution-20260909/n16a0-source-sha256.json`에 기록했다. 이 해시를 root 검수/통합의 입력 대조에 사용할 수 있다.
