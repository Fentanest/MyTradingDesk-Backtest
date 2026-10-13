# N16 A/B/D 잔여 구현 완료 보고 — 2026-09-20

## 기준과 상태

- 기준 HEAD: d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa
- 상위 실행서: docs/jobs/todo/n16-abd-execution-20260920.md
- 상속 staged 후보는 52파일이며 binary diff SHA-256 129937df3d07b31902c7ec72188812ba07a94ec130d79f6935ab45623e362841 로 변경 없이 보존했다.
- 기존 C1/N2 unstaged·untracked 변경도 reset/clean하지 않았다. main.rs와 series_fetch.rs에는 기존 변경이 함께 있어 이번 N16 변경은 모듈 등록과 provider minute cache 접합 부분이다.
- commit, 배포, 전체 검사, 실브로커·실피드·실주문·외부 호출은 수행하지 않았다.

## 구현

### B — passive transport와 writer 종료

- ls-market-feed health에 receive의 accepted/authority_unavailable, store의 accepted/rejected_retired/authority_unavailable/commit_unknown, writer의 terminal_errors를 typed counter로 추가했다.
- Lua append/update는 단일 observation owner일 때만 accepted, stale은 rejected-retired, Redis 오류·nil·malformed/unknown 결과는 commit-unknown, owner가 없거나 섞인 성공 write는 authority-unavailable로 분리한다.
- registration writer의 WebSocket write 실패는 registrationWriteError kind=authority_unavailable을 반환하고 연결을 닫아 reader를 끝낸다. 기존 reconnect 경로가 오류를 받으며 heartbeat나 추가 feed 트래픽은 만들지 않았다.

### D1 — provider-only 1분봉 cache

- t8452의 boundary-proven/cacheable 결과만 새 in-memory ProviderMinuteCache에 넣는다. key는 market/session(axis)/symbol/period/trading-date/source-generation 전체를 포함한다.
- cache는 64MiB 합계, 16MiB 항목, 20초 absolute TTL을 적용한다. equality 시점은 expired다. LRU, pin, reservation, used/reserved bytes, hit/miss/eviction/rejection을 계측한다.
- hit은 원 TodayLegAuthority와 provider response hash provenance를 복제해 원 acquired-at/absolute expiry를 유지한다. 축·거래일·기간·generation 불일치, authority 부재, 만료, cap 초과는 hit으로 승격하지 않는다.
- cache는 process memory뿐이며 새 instance/restart는 empty다. durable store나 positive persistence/capture coverage를 만들지 않았다.

### A1 — N17 consumer boundary만

- consumer-side WriterReceipt, WriterCommitOutcome, envelope, typed unavailable/result adapter를 추가했다.
- 최종 N17 shared-file SHA 상수는 의도적으로 None이다. 따라서 equity positive receipt도 N17AuthorityNotAdopted, 구 producer는 OldProducer, index는 UnsupportedIndexAnchor로 끝난다.
- allocator, epoch, active-token fence를 구현하지 않았다. whole-byte-count 부재는 PartialCapture이며 complete로 승격하지 않는다.

### D2 — 비활성 prototype만

- gateway marketdata에 mutex 원자 snapshot/change-index prototype을 추가했다. revision/change/proof revision, generation, oldest revision, overflow generation reset, bounded response를 갖는다.
- default 상한은 128 streams, stream당 2,048 changes/1MiB, 합계 32MiB, 응답 256 changes/256KiB로 고정했다. prototype은 Redis LIST/HTTP/product overlay에 연결하지 않았다.
- overflow와 새 instance(crash/restart)는 reset-required/empty로 fail closed한다. old producer, authority 부재, index source를 거부하며 모든 snapshot/delta의 overlay_status는 unavailable이다.

## 변경 파일

이번 N16에서 직접 편집하거나 추가한 파일:

- apps/open-trading-api/ls-market-feed/observation.go
- apps/open-trading-api/ls-market-feed/candles.go
- apps/open-trading-api/ls-market-feed/wsmanager.go
- apps/open-trading-api/ls-market-feed/observation_test.go
- apps/open-trading-api/core-engine-rust/src/main.rs
- apps/open-trading-api/core-engine-rust/src/series_fetch.rs
- apps/open-trading-api/core-engine-rust/src/provider_minute_cache.rs
- apps/open-trading-api/core-engine-rust/src/n16_writer_receipt_adapter.rs
- apps/open-trading-api/core-engine-rust/src/series_fetch/n17_tests.rs — 기존 cache test 접합을 새 key/API로 갱신
- apps/open-trading-api/api-gateway-go/marketdata/change_index_prototype.go
- apps/open-trading-api/api-gateway-go/marketdata/change_index_prototype_test.go
- 이 보고서

## focused 검사

통과:

1. ls-market-feed: go test ./... -run '^(TestObservationFactsSeparateSentReceivedPersisted|TestObservationGenerationLifecycle|TestObservationLeavesCandleAndCorrectionUnchanged)$' -count=1
   - 선택 top-level 3, exit 0.
2. api-gateway-go: go test ./marketdata -run '^TestN16D2AtomicSnapshotOverflowCrashAndFailClosed$' -count=1
   - 1 passed, exit 0.
3. core-engine-rust: cargo test n16_d1 -- --nocapture
   - 2 passed, 0 failed, 1,079 filtered, exit 0.
   - 20초 equality, 64/16MiB cap, generation mismatch, LRU pin/reservation, restart empty와 provider singleflight/cache recovery를 실행했다.

수리 과정에서 숨기지 않은 실패:

- 첫 feed 실행은 수정 test의 미사용 peer 때문에 build fail했고 fixture close를 명시한 뒤 같은 선택이 통과했다.
- cargo test n16_d1 --lib 은 binary-only crate에 library target이 없어 exit 101이었다. 검사로 세지 않았다.
- 첫 cargo test n16_d1 compile은 기존 N17 test가 옛 HashMap cache API를 참조해 실패했다. 새 typed cache lookup/removal API로 같은 의미를 접합한 뒤 위 2건이 통과했다.
- A1 exact test는 종료 지시 이후 별도 실행하지 않았다. Rust test binary compile에는 포함됐지만 이를 A1 test PASS로 세지 않는다.
- 실제 0건 선택 결과를 PASS로 사용하지 않았다.

## 남은 실제 차단

- N17 최종 WriterReceipt/WriterCommitOutcome 공유 파일과 고정 SHA가 아직 인수되지 않았다. 그 전까지 A1 positive binding은 typed unavailable이다.
- index anchor 정책은 미정이며 index 입력은 typed unsupported/unavailable이다.
- D2 positive overlay에는 lossless source authority가 없다. prototype은 의도대로 비활성이다.
- 최종 full/integration, commit, 배포와 운영 검증은 이번 범위 밖이며 미실행이다.
