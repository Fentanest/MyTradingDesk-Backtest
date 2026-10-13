# W-A1 ②·③ 구현 보고 — 2026-09-21

## 범위와 기준

- 역할: Codex Sol (`gpt-5.6-sol`)
- 기준: W-N17R 최종 커밋 `942479f6`
- 작업 공간: `.worktrees/w-a1`, 브랜치 `w-a1`
- 구현 범위: 실행 지시서의 ② Go 생산자와 ③ 왕복 fixture만. ④ Rust 실제 소비 배선(`series_fetch.rs`, gateway, Compose)은 변경하지 않았다.
- 계약 정본: `w-a1-receipt-contract-draft-20260920.md` v0.5 채택본(v0.3 §A~§H에 v0.4·v0.5 델타 우선 적용)
- 격리 자원: Redis `mtd-test-redis-a1`, `127.0.0.1:6398`, DB 15만 사용했다. 종료 전 `DBSIZE=0`을 확인한 뒤 컨테이너를 제거했다. `.env`, 운영 Redis 6379, `FLUSHDB`, 운영 파일·컨테이너는 사용하지 않았다.
- 캐시: Go `/tmp/mtd-w-a1-go-build`, `/tmp/mtd-w-a1-go-mod`; Rust `/tmp/mtd-w-a1-target`, `CARGO_BUILD_JOBS=4`.

## 커밋

1. ② `58213d6264af9d828852fa865cf3644c9f8d0a86` — `N17 writer receipt 생산자를 구현한다`
2. ③ `19ff2dfe45665e48a88fbfc329c7a6a9d8477b4c` — `writer receipt 왕복 fixture를 고정한다`

push, main 통합, 배포는 수행하지 않았다. 이 보고서는 `docs/jobs/**` 커밋 금지에 따라 커밋하지 않았다.

## ② Go 생산자 구현

- ledger schema를 2로 올리고 v1 ledger를 UUIDv4 owner/authority epoch 및 epoch history 구조로 이행한다. 공개 receipt에는 비밀 namespace·counter·token을 내보내지 않는다. 발행 revision은 별도의 durable 상태 파일에 원자적으로 저장한다.
- owner는 `process_boot_id`, `shard_id`, `socket_generation`, `registration_revision` 네 축과 `bound`를 가진다. 예약은 unbound로 생성되고 등록 직전에 한 번 결합하며 이후 불변이다. 퇴역·비활성 예약은 시각과 함께 보존하고 26시간 뒤에만 정리한다.
- activation, retirement/invalidation, tick commit 실패, flush 사건을 receipt에 연결했다. tick commit 실패에는 `observe_applied=false`와 bucket 범위를 기록하며 이후 성공 flush가 실패 증거를 지우지 않는다.
- 봉 JSON에 additive 필드 `owner_id`, owner별 단조 증가 `flush_seq`, `origin`(`observed`, `generated_filler`, `seed`)을 추가했다.
- body에는 schema/producer/epoch/previous epoch/publication revision, UTC 시각, `boot_transition`, 최근 8개 `epoch_history`, owners/changes/flushes/failures와 절단 마커를 기록한다. envelope에는 body SHA-256·길이·파일명, source kind, stream generation, store revision, 계약 SHA, authority epoch, publisher boot, outcome, heartbeat를 기록한다.
- body 4 MiB 제한을 우선 적용하고 미발행 backlog는 16 MiB 또는 65,536건으로 제한한다. `log_truncated`, `backlog_truncated`, `backlog_overflow` 세 마커를 구현했다.
- 사건 발행 debounce는 250 ms(요구 상한 1초 이내), heartbeat는 30초이며 heartbeat는 envelope만 갱신한다. body와 envelope 각각 temp write → file fsync → rename → directory fsync 순서를 지킨다. shutdown에도 최종 발행한다.
- Docker build에 `VCS_REF`를 `-ldflags -X main.buildRevision=...`로 주입하며 빈 값 또는 `unversioned` 생산자는 receipt를 발행하지 않는다.
- 계약/예제 파일 `apps/open-trading-api/contracts/n17-writer-receipt-v1.schema.json`을 추가했다. SHA-256은 `de223224d6fb80984480be49bccdc59792c535ceae51d342d0af4d17a81174c3`이다.
- rollback용 `scripts/n17-receipt-tombstone.sh`를 추가했다. body를 유지하고 envelope outcome을 `retired_by_rollback`으로 바꾸며 SHA·길이·heartbeat를 갱신한 뒤 원자 발행한다.
- `TestN17WriterReceipt*` 13건으로 migration/token privacy, 동일 namespace 재기동, epoch 순서·절단, debounce 실패 보존, 4 MiB 절단, backlog overflow, tick 실패 보존, owner/sequence/origin/unbound, 결합·퇴역 정리, 발행 순서·dir fsync 실패, unversioned 거부, 계약/build revision을 검증했다.

## ③ 왕복 fixture와 adapter 검사

- Go가 envelope/body 두 파일을 산출하고 Rust `n16_writer_receipt_adapter.rs`가 파일을 직접 읽는 독립 adapter 검사를 추가했다. 실제 런타임 소비 경로에는 연결하지 않았다.
- 거부 분류는 `N17AuthorityNotAdopted`, `OldProducer`, `UnsupportedIndexAnchor`, `PartialCapture`, `MissingAuthority` 5종을 실제 fixture로 도달시켰다.
- envelope outcome 경로는 정상 `accepted`, 퇴역, `authority_unavailable`, `commit_unknown`, `retired_by_rollback`을 검증했다.
- 증거 상태는 `receipt_backed`, `receipt_backed_generated`, `store_failure`, `retired_fenced`, `authority_unverified`를 검증했다. 지시서의 “6종” 표기에는 상태 이름이 5개만 열거되어 있어 `authority_unverified`를 flush commit-unknown과 unbound owner 두 시나리오로 나눠 총 6개 상태 시나리오를 고정했다.
- v0.4/v0.5 반례인 boot crash, 미발행 초과/overflow, 같은 값·다른 owner, 과거 epoch, 퇴역 owner와 새 owner, 0량 observed/filler, tick commit-unknown과 flush commit-unknown을 모두 포함했다.

fixture 루트: `apps/open-trading-api/contracts/fixtures/n17-writer-receipt-v1`

fixture 28개:

`backlog_overflow`, `backlog_truncated`, `boot_crash`, `epoch_historical`, `flush_commit_unknown`, `generated_filler`, `missing_digest`, `missing_file`, `missing_identity`, `missing_revision`, `normal_observed`, `old_contract`, `old_schema`, `outcome_authority_unavailable`, `outcome_commit_unknown`, `partial_capture`, `retired`, `retired_fenced`, `retired_old_new_success`, `rollback_tombstone`, `same_value_different_owner`, `stale`, `tick_commit_unknown`, `unbound_owner`, `unsupported_index`, `unversioned`, `zero_volume_filler`, `zero_volume_observed`.

- 각 fixture는 `writer-receipt.json`과 `writer-receipt.body.json` 두 파일이다(총 56개).
- 파일별 SHA 목록: `SHA256SUMS` 56행
- `SHA256SUMS` 자체 SHA-256: `b72b040c9a09fdf145ae035bad1a52f21d2a567c60f6b2f8058ea656ca547f60`

| fixture | envelope SHA-256 | body SHA-256 |
|---|---|---|
| `backlog_overflow` | `2841d519ff4a09158c0f98adf4ec56602f005873ff648666c8515ac8523dc543` | `579f7069f0ef9afa652ef70727acb34e8c841068f8b66e13a43a7b995a70d28e` |
| `backlog_truncated` | `b4619af39a0c259de779c6abb4821f14c134affe37f032a21d53c5c53ec62d80` | `f40f420805d9887c7690fa0f9252ce3bc0199cd7c2ab6d497b58db995193aa69` |
| `boot_crash` | `2e4d541cbba86ac67076c8dd2cb047643bb28dfb060a15a8acd324110d7f777b` | `e76fa79b1168b0e5059bb5523703e225c8494af69d9c73b2b8a1f72f31cdc0c5` |
| `epoch_historical` | `639330b9920ea0d1876f981dbde9f333f9e795db832454964b3e891c9d32f449` | `88ce266c344c1ffb0ca09f81e4d92ec596e077c47fa53a028b6e0d65c24da1ad` |
| `flush_commit_unknown` | `82c85db14076362f2a9fe28d8268aaaf53021688aeb14a169bdb0d88a4e3ed1c` | `acfd0a2a6795cbc10ba97c20eaf109c6302d846dd7b088e8c8b794c569cebe12` |
| `generated_filler` | `31cc61733602d0686063871b9ba25e57e338843a92119532c0a461ee18c3b873` | `0890dc3473d0ed5b5c20f0e62dff78f80c47a665d721e7eed55babdb346a0e57` |
| `missing_digest` | `c7d5c618b3a901874a20d61e1ac890ce0e87dba82f2fc1318dfe61b59c16fe8a` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `missing_file` | `dc7374bb24a1ad409cc9c29770347c5128a28526700d6b2a2ce1453d2f63afc9` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `missing_identity` | `a2d92b9c2e78f3616da3657facfcf243917d84a2765244e166c0e26c06f7280e` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `missing_revision` | `3067a5e3df4c6ac2c1391b19c012a101aeda0370c78f8689f565f73c12c3d319` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `normal_observed` | `2b7a8c4d237f919621df3473d4cb91c4099ce4374feeb1066d30c6ed2fa976cc` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `old_contract` | `3b8cb0c04daa4ce6be9fbb6e6865cefc2e88edd240e1e8fcf5c2384b2b783710` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `old_schema` | `f38d3fc0aeecd42704da64cd16112e9df0380031ecc8caeef563e6b5fea300ef` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `outcome_authority_unavailable` | `d42c95fbba440f9d4c7081ec7c4d11d4a454cc4517e91e8c3f7b65fc40129db4` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `outcome_commit_unknown` | `abe9c962546555e90c572ba34e25847087d2113d36e7904fb95e77f1b32fd5e8` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `partial_capture` | `fa91bbeffd45bb902436b56d06bb24b7d66a0d2a9b5396c173980833eead8c2c` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `retired` | `64bb0adc0f6f5bd31ca9f8ff0316583b1789fac2f2e132d0f6d7f6d7493b818e` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `retired_fenced` | `13bc99e91dc93fd78099e5fdc4c57723d19c37d8aac41de07a0f8d3091caa8ce` | `bd7599511ccd191e6095044c75dda30178d6479b6ffe9d55cd1f5817e8e1322a` |
| `retired_old_new_success` | `97eb22c6ed685109e117e199a8fa1e2c46b4fcb0cc314fc06745df6b7d20df41` | `5442add24ff22dc178dd5eff30d8e93bb46b88e8b711b6e4e6dfdc503485a09c` |
| `rollback_tombstone` | `8547e1d38a6b1897aa29c7b346c183c9c771455f4b1c0a24b875b555794bbf62` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `same_value_different_owner` | `2b7a8c4d237f919621df3473d4cb91c4099ce4374feeb1066d30c6ed2fa976cc` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `stale` | `30a50410b701de272688529dc817e4fcae403fef744eaf718215ac04fe3ed36c` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `tick_commit_unknown` | `13a537ba76363a3c092869c8c91b7385bbf18d5d7e70aa358d7f64f7422df28e` | `5795f0ccdbd764c143c65bc08855a3bb322bfade8ec042d415bd2da90ee9a96c` |
| `unbound_owner` | `63086d911e1323ceec0cd98c5dfa2dfd7548a6cec68ccbed74ff744471e5c3e8` | `63ee64d7adf951ec5b8c146178e965051925319f8b39485f0526557d10d94dbd` |
| `unsupported_index` | `2960ed9c67e3305cab7181818c0e81fcaae57ccd99af518d6326de3797c3e7b4` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `unversioned` | `9e3a750475dbd13c9c90b915bdac266464bfe14e2f433cdee581dcd763fa016c` | `df944b25eb4649072b25423cfbbd424173442b4d9e035a96a5650d7afc4cb8ff` |
| `zero_volume_filler` | `ac3618a94f290c9b7e04667bd1f7fe5b8fb235b9d64b02c7cbb3afbd1657b250` | `9a94644ed990cb1c854d4fa8102c1e70bb172af277337852d3c7a9057d1af4e3` |
| `zero_volume_observed` | `d2e4be4c3b6bef2319a3591e6f09b49551a378e4e87954c4f41b768354e74111` | `607b2ce12325738b636c0532406236f26efd3bf28a0e329c4e5ca218d857c7a1` |

## 검사 결과

모든 원로그의 첫 줄은 최종 ③ 커밋 `19ff2dfe45665e48a88fbfc329c7a6a9d8477b4c`이고 마지막 판정은 `EXIT=0`이다.

| 검사 | 명령 요약 | 선택/완료 | exit | 원로그 |
|---|---|---:|---:|---|
| N17 receipt | `go test -p 1 ./... -run '^TestN17WriterReceipt' -count=1 -v` | 13/13 | 0 | `/tmp/w-a1-go-receipt.log` |
| 기존 WriterAuthority | `go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` | 29/29, skip 0 | 0 | `/tmp/w-a1-writer-authority.log` |
| authority gate | `bash scripts/check-writer-authority.sh` | 29/29, skip 0 | 0 | `/tmp/w-a1-gate.log` |
| feed 전체 | `go test -p 1 ./... -count=1 -v` | top-level 187, subtest 포함 260 | 0 | `/tmp/w-a1-feed.log` |
| feed race | `go test -race -p 1 ./... -count=1` | 1 package, 동일 전체 suite | 0 | `/tmp/w-a1-feed-race.log` |
| Rust adapter 4 TZ | 각 TZ에서 `cargo test n16_writer_receipt -- --nocapture` | 5 × 4 = 20/20 | 0 | `/tmp/w-a1-rust-adapter.log` |
| fixture 왕복·SHA | Go 왕복 1건 + `sha256sum -c SHA256SUMS` | 1/1 + 56/56 | 0 | `/tmp/w-a1-fixtures.log` |
| tombstone | 임시 디렉터리에서 스크립트 실행 후 outcome/file/SHA/length 단언 | 1 시나리오, 4/4 | 0 | `/tmp/w-a1-tombstone.log` |
| 정적·빌드 | diff/gofmt/rustfmt/shell/JSON/scope/executable/ldflags Go build | 8/8 | 0 | `/tmp/w-a1-static.log` |
| Redis 정리 | DB 15 크기 확인, 컨테이너 제거, 잔존 여부 확인 | 3/3 (`DBSIZE=0`) | 0 | `/tmp/w-a1-redis-cleanup.log` |

검사는 `REDIS_TEST_URL=redis://127.0.0.1:6398/15` 및 지정된 분리 캐시로 실행했다. Rust 시간대는 `UTC`, `Asia/Seoul`, `America/New_York`, `Pacific/Kiritimati`이다. 기존 Rust 경고 18건은 이번 변경과 무관하며 테스트 실패는 없었다.

## 미확인·이월

- ④ Rust 실제 소비 배선(`series_fetch.rs`, gateway, Compose)과 운영 fallback 연결은 W-E 이후 별도 작업으로 이월했다.
- 최종 후보의 `scripts/validate-all.sh --full`은 지시서대로 통합 담당에게 이월했다.
- 실제 배포 환경의 shared volume 권한·mount 및 운영 heartbeat 관측은 수행하지 않았다.
- Astra 결과 검수, Claude 최종 판정, push, main 통합, 배포는 수행하지 않았다.

## W-A1-b — ②③ 검수 차단 수리

### 기준·커밋

- 역할/공간: Codex Sol (`gpt-5.6-sol`), `.worktrees/w-a1`, 브랜치 `w-a1`; 기준 HEAD `19ff2dfe45665e48a88fbfc329c7a6a9d8477b4c`.
- 계약: `w-a1-receipt-contract-draft-20260920.md` v0.6 하단 델타를 적용했다.
- 커밋: `496fd8a25cf940ab0bdf55fef7fcc259fd178d19` — `writer receipt 검수 차단을 수리한다`.
- push, main 통합, 배포는 하지 않았다. 이 보고서는 `docs/jobs/**` 커밋 금지에 따라 커밋하지 않았다.

### 항목별 변경

1. `writer_receipt.go`에서 publication revision 발급·영속 시도·사건 추가를 `publicationMu` 한 잠금 안에 두어 발급 순서와 queue 추가 순서를 같게 했다. 영속 실패도 revision과 사건을 메모리에 남기고 `publication_lag`를 기록하며 다음 snapshot에서 재발행한다.
2. `writer_authority.go`의 `Activate`가 `!Ready()` 또는 namespace 불일치로 거절되는 경로에서도 `activation/authority_unavailable` failure를 발행한다.
3. producer 재기동 시 기존 body의 owners/changes/flushes/failures를 26시간 지평 안에서 복원한다. envelope 교체 전에 중단되어 body만 앞선 torn 상태도 완전한 body를 복원해 다음 snapshot에서 다시 발행한다. 현재 ledger를 overlay하되 과거 epoch owner를 지우지 않는다.
4. body DTO와 schema에 `retained_from_revision`, `truncated_ranges[]`를 추가했다. `log_truncated`, `backlog_truncated`, `backlog_overflow` 범위는 publisher 상태에 남아 이후 snapshot에서도 유지되며 26시간 밖에서만 제거된다.
5. Rust adapter는 같은 owner·bucket의 failure 전부를 검사하고 `store_failure > retired_fenced > authority_unverified` 우선순위를 적용한다.
6. 같은 epoch의 역행 revision을 받으면 evidence는 unverified로 두되 기존 cursor를 유지해 단조성을 보장한다.
7. stale heartbeat는 `current_authority_verified=false`로 현재 liveness만 내리고 digest/epoch/봉 결합을 통과한 과거 accepted 사실성은 유지한다. body digest 불일치는 envelope→body를 한 번 다시 읽고 재판정한다.
8. fixture 생성기를 고정 map 직렬화에서 실제 `n17ReceiptPublisher`의 임시 파일·고정 시계·실패 주입 경로로 바꿨다. 실제 5 MiB backlog, log truncation, envelope 발행 실패 뒤 인스턴스 폐기·재기동, tick/flush authority unavailable, 실제 body 파일 부재, epoch 역순·이력 절단, envelope/body identity 불일치, 다중 failure 우선순위를 산출한다. `tick_commit_unknown`은 body/failure revision 모두 11로 일치한다.

계약 schema SHA-256은 `8b655cc3173f610b482a2b5f97bd2961ed56db590819c90dc50e50815811b731`이다. fixture는 35개 디렉터리, manifest 대상 69개 파일이며 `missing_file`의 body는 의도대로 실제 부재한다. `SHA256SUMS` SHA-256은 `fd7c417a6f132e1cf4b7418cee8f24ef38ca2ae964ad3518e06ff19cc519965b`이다.

### 검사 결과

모든 원로그 첫 줄은 최종 커밋 `496fd8a25cf940ab0bdf55fef7fcc259fd178d19`이고 마지막 줄은 `EXIT=0`이다. Redis는 `mtd-test-redis-a1b`, `127.0.0.1:6399`, DB 15만 사용했고 `.env`, 운영 6379, `FLUSHDB`는 사용하지 않았다.

| 검사 | 명령 요약 | 선택/완료 | exit | 원로그 |
|---|---|---:|---:|---|
| N17 receipt | `go test -p 1 ./... -run '^TestN17WriterReceipt' -count=1 -v` | 18/18 | 0 | `/tmp/w-a1-b-go-receipt.log` |
| 기존 WriterAuthority | `go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` | 29/29, skip 0 | 0 | `/tmp/w-a1-b-writer-authority.log` |
| authority gate | `bash scripts/check-writer-authority.sh` | 29/29, skip 0 | 0 | `/tmp/w-a1-b-gate.log` |
| feed 전체 | `go test -p 1 ./... -count=1 -v` | top-level 192/192, subtest 포함 265/265 | 0 | `/tmp/w-a1-b-feed.log` |
| feed race | `go test -race -p 1 ./... -count=1` | 1 package, 동일 전체 suite | 0 | `/tmp/w-a1-b-feed-race.log` |
| Rust adapter 4 TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} cargo test n16_writer_receipt -- --nocapture` | 9×4 = 36/36 | 0 | `/tmp/w-a1-b-rust-adapter.log` |
| fixture 왕복·SHA | Go 왕복 검사 + `sha256sum -c SHA256SUMS` | 1/1 + 69/69 | 0 | `/tmp/w-a1-b-fixtures.log` |
| 정적·schema | commit diff, gofmt 4, rustfmt 1, schema 2, fixture 불변식 5 | 13/13 | 0 | `/tmp/w-a1-b-static.log` |
| Redis 정리 | DB 15 `DBSIZE`, 컨테이너 제거, 잔존 확인 | 3/3 (`DBSIZE=0`) | 0 | `/tmp/w-a1-b-redis-cleanup.log` |

Go 캐시는 `/tmp/mtd-w-a1-go-build`, `/tmp/mtd-w-a1-go-mod`, Rust target은 `/tmp/mtd-w-a1-target`, `CARGO_BUILD_JOBS=4`를 사용했다. Rust 기존 경고 18건은 유지됐고 새 실패는 없다.

### 미확인·이월

- 지시 범위 밖인 ④ 실제 runtime 소비 배선, gateway/Compose 및 운영 shared volume 확인은 하지 않았다.
- 최종 통합 후보의 `bash scripts/validate-all.sh --full`은 통합 담당 단계로 이월했다.
- Astra 결과 검수, Claude 최종 판정, push, main 통합, 배포는 수행하지 않았다.

## W-A1-c — 2차 검수 차단 2건 수리

### 기준·커밋

- 역할/공간: Codex Sol (`gpt-5.6-sol`), `.worktrees/w-a1`, 브랜치 `w-a1`; 기준 HEAD `496fd8a25cf940ab0bdf55fef7fcc259fd178d19`.
- 계약: `w-a1-receipt-contract-draft-20260920.md` v0.6 하단과 실행 지시서의 마지막 절 「추가 항목 W-A1-c」만 적용했다.
- 커밋: `9d87c4a7ec462de8db3334c20f38dd97886040a3` — `writer receipt 2차 검수 차단을 수리한다`.
- push, main 통합, 배포는 하지 않았다. 이 보고서는 `docs/jobs/**` 커밋 금지에 따라 커밋하지 않았다.

### 항목별 변경

1. `writer_receipt.go`의 유실 범위를 `first_at`·`last_at`으로 분리했다. 인접 범위를 병합할 때 최초·최근 유실 시각을 각각 유지하고 26시간 보존 제거는 `last_at`을 기준으로 한다. 짧게 발행된 기존 v0.6 초안의 `at`은 복원 시 두 값으로 정규화하되 새 snapshot에는 쓰지 않는다.
2. 25시간 연속 유실 뒤 복구 시 최근 1시간 구간을 보존하는 경계와 마지막 유실에서 27시간 뒤 제거하는 경계를 Go 테스트로 고정했다.
3. fixture 생성기는 publisher 임시 디렉터리에 기록된 body/envelope bytes를 `fixtureFiles`로 그대로 읽고, 정상·전이 20개 사례에는 재직렬화·digest/길이/revision/producer/epoch 재작성 없이 복사한다. 생성 직후 저장 파일과 publisher bytes의 바이트 동일성도 검사한다.
4. 거부 15개 사례만 `normal_observed` 원본에서 의도한 envelope 필드 하나를 변조한 파생본으로 만들며, `fixture-meta.json`에 `derived_from`·`mutation_field`를 기록한다. 실제 body 파일 부재 사례는 단일 파일 대상 `$file.writer-receipt.body.json`으로 기록한다. 생성기는 JSON leaf 변경 수가 정확히 하나인지 검사한다.
5. `boot_crash`·`log_truncated`·`backlog_truncated`·`backlog_overflow`는 해당 marker가 실제 matching flush revision을 덮는 publisher 전이로 생성한다. Rust 대조 테스트는 원본이 `authority_unverified`이고 해당 marker 하나만 제거하면 `receipt_backed`가 되는지 확인한다.
6. 계약 schema의 truncated range를 `first_at`·`last_at`으로 갱신하고 Go/Rust 계약 SHA 상수를 함께 교체했다. 계약 SHA-256은 `0d9764263652fe07389ec520495172ea65637095b7231b7c4e1d80d2de83ffee`다.

fixture는 35개 디렉터리(정상·전이 publisher 원본 20, 거부 파생 15), manifest 대상 104개 파일이다. `SHA256SUMS` SHA-256은 `0e79705fba75bd485f5c12c1c65f5132017b1026a64138f682a091a1b0c2f028`이다.

### 검사 결과

모든 원로그 첫 줄은 최종 커밋 `9d87c4a7ec462de8db3334c20f38dd97886040a3`, 마지막 줄은 `EXIT=0`이다. Redis는 `mtd-test-redis-a1c`, `127.0.0.1:6401`, DB 15만 사용했고 `.env`, 운영 6379, `FLUSHDB`는 사용하지 않았다.

| 검사 | 명령 요약 | 선택/완료 | exit | 원로그 |
|---|---|---:|---:|---|
| N17 receipt | `go test -p 1 ./... -run '^TestN17WriterReceipt' -count=1 -v` | 20/20 | 0 | `/tmp/w-a1-c-go-receipt.log` |
| fixture 재생성·SHA | `UPDATE_N17_FIXTURES=1 go test -p 1 . -run '^TestN17WriterReceiptRoundTripFixtures$' -count=1 -v` + `sha256sum -c SHA256SUMS` | 1/1 + 104/104 | 0 | `/tmp/w-a1-c-fixtures.log` |
| 기존 WriterAuthority | `go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` | 29/29, skip 0 | 0 | `/tmp/w-a1-c-writer-authority.log` |
| authority gate | `bash scripts/check-writer-authority.sh` | 29/29, skip 0 | 0 | `/tmp/w-a1-c-gate.log` |
| Rust adapter 4 TZ | `TZ={UTC,Asia/Seoul,America/New_York,Pacific/Kiritimati} cargo test n16_writer_receipt -- --nocapture` | 9×4 = 36/36 | 0 | `/tmp/w-a1-c-rust-adapter.log` |
| feed 전체 | `go test -p 1 ./... -count=1 -v` | top-level 194/194, subtest 포함 267/267 | 0 | `/tmp/w-a1-c-feed.log` |
| feed race | `go test -race -p 1 ./... -count=1` | 1 package, 동일 전체 suite | 0 | `/tmp/w-a1-c-feed-race.log` |
| 정적·schema·fixture 메타 | commit/worktree diff, gofmt 3, rustfmt 1, branch/SHA, schema SHA·상수 2, fixture 35·manifest 104·메타 분류 | 13/13 | 0 | `/tmp/w-a1-c-static.log` |
| Redis 정리 | DB 15 `DBSIZE`, 컨테이너 제거, 잔존 확인 | 3/3 (`DBSIZE=0`) | 0 | `/tmp/w-a1-c-redis-cleanup.log` |

Go 캐시는 `/tmp/mtd-w-a1-go-build`, `/tmp/mtd-w-a1-go-mod`, Rust target은 `/tmp/mtd-w-a1-target`, `CARGO_BUILD_JOBS=4`를 사용했다. Rust 기존 경고 18건은 유지됐고 새 실패는 없다.

### 미확인·이월

- 최종 통합 후보의 `bash scripts/validate-all.sh --full`은 통합 담당 단계로 이월했다.
- Astra 결과 검수와 Claude 최종 판정은 아직 수행되지 않았다.
- push, main 통합, 배포는 지시대로 수행하지 않았다.

## W-A1 ④ — Rust 소비 배선

### 기준·커밋

- 역할/공간: Codex Sol (`gpt-5.6-sol`), `.worktrees/w-a1-4`, 브랜치 `w-a1-4`.
- 기준 HEAD: `f2d2dac480eb19a0ece40a52607b80c291fb7665` (W-E 최종 + W-A1 ②③ `9d87c4a7` 병합), 착수 시 staged/unstaged/untracked 없음.
- 구현 커밋: `867e3990585bd842d7e9bc6be6fa9a9c947d5114`(소비 배선), `967d15a4aaa77f2eacc3aed4e89b3913b7d9a7be`(실제 gateway↔core HTTP 왕복 검사). push/main 통합/배포 없음.
- 이 절은 폐기된 잘못된 모델 결과(`75644d5e`, `6e88bfa9`, `88ab67c5`)를 재사용하지 않고 현재 Sol 결과로 전체 교체했다. `docs/jobs/**`는 커밋하지 않았다.

### 변경

1. 계약 SHA-256 `0d9764263652fe07389ec520495172ea65637095b7231b7c4e1d80d2de83ffee`와 공개 read-only 경로 `/app/data/shared/writer-authority`를 고정하고 envelope→body 직접 읽기, digest 재읽기, §B 식별자+값 결합, §C/§D/§S1 판정을 runtime C1 입력에 연결했다.
2. `marketdata.MinuteBar`, minute handler, batch API, Rust `CandleBatchBar`가 optional `owner_id/flush_seq/origin`을 보존한다. 최신 반환 봉 한 건으로 파일 snapshot을 읽어 owner history와 명시 실패 범위를 결합하므로 봉마다 두 파일을 재독하지 않는다.
3. `store_failure` 명시 실패 범위가 요구 `required_end`와 겹칠 때만 `watch_bot/evaluation.rs`의 기존 candle source error 경로로 전달한다. `authority_unverified`·legacy 봉·receipt 파일 부재만으로 기존 지표를 차단하지 않는다. receipt 상태 sidecar는 N15가 후속 소비할 연결점만 노출했다.
4. Compose는 공개 `${SHARED_DATA_DIR}/writer-authority`만 feed `rw`, core 동일 경로 `ro` overlay로 추가했다. 비공개 authority ledger 디렉터리는 공유하지 않았다.
5. 실제 Fiber TCP listener의 batch route를 Rust 기존 HTTP client가 호출하는 교차 프로세스 왕복 테스트를 추가했다.

### 검사

| 검사 | 처리 상태·대상 | 결과 | 원로그 |
|---|---|---|---|
| Rust adapter 상태표·digest·truncated, 4 TZ | 새 실행, `867e3990`; 9개 × UTC/KST/ET/UTC+14 | 36/36, exit 0 | `/tmp/w-a1-4-rust-adapter.log` |
| Rust N14-E batch/④ 필드·요구창 반례 | 새 실행, 최종 `967d15a4` | 11/11, exit 0 | `/tmp/w-a1-4-rust-n14-e.log` |
| `series_fetch::tests` | 새 실행, 최종 `967d15a4`, W-E `fixture-e0` policy 명시 | 34/34, exit 0 | `/tmp/w-a1-4-rust-series-fetch.log` |
| gateway metadata HTTP handler | 새 실행, 최종 `967d15a4` | 1/1, exit 0 | `/tmp/w-a1-4-go-roundtrip.log` |
| gateway N14-E 회귀 | 새 실행, 최종 `967d15a4` | 선택 9, exit 0 | `/tmp/w-a1-4-go-n14-e.log` |
| gateway↔core 실제 TCP HTTP 왕복 | 새 실행, 최종 `967d15a4`; Go listener 1 + Rust client 1 | 2/2, exit 0 | `/tmp/w-a1-4-http-roundtrip.log` |
| N17 receipt 생산자 | 새 실행, `867e3990`; 후속은 Go 생산자 미변경 | exit 0 | `/tmp/w-a1-4-go-receipt.log` |
| WriterAuthority | 새 실행, `867e3990`; 격리 Redis 6430/DB15 | exit 0 | `/tmp/w-a1-4-go-authority.log` |
| feed 전체 / race | 새 실행, `867e3990`; 후속은 feed 미변경 | 각 exit 0 | `/tmp/w-a1-4-go-feed.log`, `/tmp/w-a1-4-go-race.log` |
| Compose 공개 mount 정적 parse | 새 실행, `867e3990`; 후속은 compose 미변경 | 2/2, exit 0 | `/tmp/w-a1-4-compose-static.log` |
| 최종 diff·digest·금지 파일 | 새 실행, 최종 `967d15a4` | 4/4, exit 0 | `/tmp/w-a1-4-static.log` |
| 격리 Redis 정리 | 새 실행; DB15=0, 컨테이너 제거·부재 확인 | 3/3, exit 0 | `/tmp/w-a1-4-redis-cleanup.log` |

상태 반례는 `receipt_backed`, `receipt_backed_generated`, `store_failure`, `retired_fenced`, `authority_unverified`; 계약 digest 불일치 fail-closed; boot/log/backlog truncated 구간; tick/flush 단계 차이를 포함한다. `series_fetch::tests`는 policy 없이 실행하면 기준 W-E 계약대로 `batch_capability_policy_unavailable`이므로, 정본 W-E의 `fixture-e0` policy를 명시한 실제 진입점에서 34/34를 확인했다.

### 미확인·이월

- 최종 통합 후보의 `bash scripts/validate-all.sh --full`은 지시서와 공통 규칙에 따라 통합 담당 단계로 이월했다. 브랜치 결과를 통합 후보 통과로 쓰지 않는다.
- 실제 배포 shared 디렉터리 소유권/모드, heartbeat/readiness, Astra 결과 검수와 Claude 최종 판정은 미실행이다.
- N15 권위 소비 정책은 W-N15 소유로 활성화하지 않았고 연결점만 남겼다.

## W-A1 ④-b — 소비 영수증 owner/요구창/cursor/다봉 보강

### 기준·커밋

- 역할/공간: Codex Sol (`gpt-5.6-sol`), `.worktrees/w-a1-4`, 브랜치 `w-a1-4`; 기준 HEAD `967d15a4aaa77f2eacc3aed4e89b3913b7d9a7be`, 착수 시 clean.
- 구현 커밋: `e51f748fc5f6105ab39ecdd81027ab35f5d61f39`(B1~B4 구현·검사), `4949ee385e4845858ec0315f6caaedfbe857d03a`(반례별 선택 수 분리), `1389c9a4613aa019368abbcb2a46094959cfd4db`(임시 receipt 경로 격리). 최종 HEAD는 `1389c9a4613aa019368abbcb2a46094959cfd4db`다.
- 변경 파일은 `n16_writer_receipt_adapter.rs`, `series_fetch.rs`, `watch_bot/evaluation.rs`, 기존 `handlers/n14_e_candle_batch_test.go` 네 개뿐이다. `docs/jobs/**`는 커밋하지 않았다.

### 변경

1. 명시 실패 sidecar가 `owner_id`와 7축 sink를 보존하며, 요구 입력에 실제 존재하는 동일 owner·호환 sink의 원천 1분 봉과만 결합한다. 다른 owner 실패, receipt 미확인, legacy 봉만으로 계산을 막지 않는다.
2. primary와 보조 self 시계열 모두 원천 1분 슬롯을 유지한 채 진입에 도달하는 typed condition의 가격/지표 요구량을 registry N, offset, cross 추가 폭, 주기별 폭으로 계산한다. 5분봉 내부 슬롯, SMA 과거 입력, offset 창 밖, 일봉 primary+5분 auxiliary 반례를 각각 고정했다. 실제 graph처럼 지표 노드가 흐름 edge에 직접 연결되지 않아도 진입 조건이 참조한 alias로 지표를 찾는다.
3. process-lifetime runtime consumer가 마지막 인수 cursor를 다음 snapshot 읽기에 전달한다. 같은 epoch revision 역행은 반복해서 `authority_unverified`이고 cursor를 낮추지 않으며, chain 단절은 한 snapshot을 미확인 처리한 뒤 새 epoch로 재기준한다.
4. batch의 모든 봉에 optional `owner_id/flush_seq/origin`과 sink sidecar를 남기고, 식별자 있는 봉 전부를 envelope/body 한 snapshot 읽기로 판정한다. 실제 Go listener→Rust client 왕복은 3개 봉, owner 교체, 마지막 legacy 봉의 전수 보존을 확인한다.

### 검사

모든 정식 원로그 첫 줄은 최종 SHA, 실제 명령 요약, 선택 수, exit를 기록한다. Rust는 `/tmp/mtd-w-a1-4-target`, Go는 `/tmp/mtd-w-a1-4-go-cache`, 임시 receipt/state는 `/tmp/mtd-w-a1-4-shared/`만 사용했다.

| 검사 | 처리 상태·대상 | 결과 | 원로그 |
|---|---|---|---|
| 요구창 반례 4종 | 새 실행, 최종 SHA, 각 exact test | 4/4, exit 0: 5분 내부 슬롯 차단, SMA 과거 입력 차단, offset 창 밖 비차단, 일봉 primary+분봉 auxiliary | `/tmp/w-a1-4b-counterexamples.log` |
| adapter 상태표·B1/B3/B4, 4 TZ | 새 실행, UTC/KST/ET/UTC+14 | 12×4 = 48/48, exit 0 | `/tmp/w-a1-4b-adapter-4tz.log` |
| Rust `n14_e_` | 새 실행, 최종 SHA | 14/14, exit 0 | `/tmp/w-a1-4b-rust-n14-e.log` |
| Rust `series_fetch::tests` | 새 실행, W-E 정본 `fixture-e0` policy 명시 | 34/34, exit 0 | `/tmp/w-a1-4b-rust-series-fetch.log` |
| Go N14-E | 새 실행, `./handlers ./marketdata`, `-v` | 선택 9, 7 통과, 2 SKIP, exit 0. SKIP은 격리 Redis URL이 필요한 기존 transport/max 측정 | `/tmp/w-a1-4b-go-n14-e.log` |
| Go optional 필드 handler | 새 실행, exact `TestN14ETypedExactCodeBatchAndMetadata`, `-v` | 1/1, exit 0 | `/tmp/w-a1-4b-go-fields.log` |
| 실제 TCP HTTP 다봉 왕복 | 새 전용 listener, Go server 1 + Rust client 1 | 2/2, exit 0; 3봉·old/new owner·legacy 혼합 | `/tmp/w-a1-4b-http-roundtrip.log` |
| 최종 branch/SHA·clean·허용 파일·diff check | 새 실행, 최종 SHA | 4/4, exit 0 | `/tmp/w-a1-4b-static.log` |

실패/재실행도 숨기지 않는다. `series_fetch::tests`를 policy 없이 실행하면 W-E 계약대로 `batch_capability_policy_unavailable`이 발생해 34개 중 24 통과/10 실패(exit 101)했고, 정본 `fixture-e0` policy를 명시한 위 검사에서 34/34를 확인했다(`/tmp/w-a1-4b-series-fetch-policy-missing.log`). 전용 HTTP 첫 시도는 Go 디렉터리에서 Rust manifest를 지정하지 않은 실행 명령 오류로 Go 1 통과/Rust 0 선택, exit 1이었고(`/tmp/w-a1-4b-http-roundtrip-first-failure.log`), 새 listener와 명시적 manifest 경로로 2/2 재실행했다.

### 미확인·이월

- 변경 직접 영향 검사는 완료했다. 최종 통합 후보의 `bash scripts/validate-all.sh --full`은 통합 담당 단계로 이월하며 브랜치 통과를 통합 후보 통과로 바꾸어 쓰지 않는다.
- 기존 Go N14-E의 격리 Redis transport/max 측정 2건은 환경 미제공으로 SKIP이다. 이번 변경은 W-E 수송 로직을 바꾸지 않았고, Redis 컨테이너를 새로 기동할 필요가 있는 승인 범위로 확대하지 않았다.
- Astra 결과 검수와 Claude 최종 판정은 아직 수행되지 않았다. push, main 통합, 배포, 운영 Redis/공유 디렉터리 접근, 실주문은 수행하지 않았다.

## W-A1 ④-c — 실제 소비 입력 슬롯에 실패 결합

### 기준·커밋

- 역할/공간: Codex Sol (`gpt-5.6-sol`), `.worktrees/w-a1-4`, 브랜치 `w-a1-4`; 기준 HEAD `1389c9a4613aa019368abbcb2a46094959cfd4db`, 착수 시 clean.
- 검수 원문은 companion의 `result task-muad3011-y1h84a`로 읽고, 실행 지시서 마지막 절 「추가 항목 W-A1 ④-c」만 적용했다.
- 구현 커밋: `8a4105eef466576fbe126328c1167fc18574418a` — `실제 소비 슬롯에 writer 실패를 결합한다`.
- 변경 파일은 `graph_runtime/expression.rs`, `graph_runtime/interpreter.rs`, `series_fetch.rs`, 허용된 연결부 `watch_bot/evaluation.rs` 네 개다. B1의 owner/sink 결합과 B3·B4 수리 의미를 보존했고 adapter/digest/mount, W-E 수송, 금지 파일은 변경하지 않았다.

### 변경

1. expression 평가와 동일한 parser AST에서 가격 필드·지표 alias와 bar offset을 수집한다. `close[0]` 같은 expression 조건도 더 이상 요구량 0으로 빠지지 않는다.
2. interpreter가 진입 도달 조건의 실제 `condition_cursor_index`를 사용하고, `closed_offset`과 cross의 이전 cursor를 적용한 뒤 보조 시계열을 base candle 시각에 `<= ts`로 정렬한다. 지표 N은 정렬된 source index에서 과거 방향으로만 펼친다.
3. `series_fetch`는 위 결과인 정확한 소비 슬롯 집합만 받아 각 슬롯의 원천 1분 구간 `[slot, slot+timeframe)`과 owner/sink가 일치하는 명시 저장 실패를 결합한다. 최신 정산 시각과 봉 수로 trailing window를 재구성하는 경로는 제거했다.
4. 보조 self 시계열은 merge와 forming/closed visibility 필터가 끝난 실제 interpreter 입력에서 gate한다. primary는 quote/forming 처리 뒤 interpreter에 전달할 `signal_candles`에서 gate한다. legacy는 기존대로 최신 소비 봉 한 슬롯만 검사한다.

### 실제 interpreter/series_fetch 경로 반례 4종

네 검사는 모두 production `entry_receipt_store_failure_for_series` → interpreter의 실제 cursor/정렬 슬롯 계산 → 원천 1분 receipt 결합 경로를 사용한다. forming·expression·보조 정렬 3건은 같은 plan/candle/context로 `evaluate_graph_plan_with_context`가 실제 BUY 조건을 읽는 것도 함께 확인했다.

| 반례 | 실제 소비 슬롯·실패 | 기대·결과 | 테스트 |
|---|---|---|---|
| `SMA(3)[closed_offset=2]` 상한 | 입력 `t-4,t-3,t-2`; 실패 `t-1`·`t` | 둘 다 비차단, 소비 중인 `t-3` 실패만 차단 — 통과 | `w_a1_4c_actual_closed_offset_excludes_newer_slots` |
| forming 가시성 | 마지막 정산 5분 슬롯 뒤 forming `10:05`; 원천 `10:07` 실패 | forming 5분 구간 안이므로 차단 — 통과 | `w_a1_4c_actual_forming_slot_includes_failure_after_settled_end` |
| expression 의존 | `close[0] > 0`; 최신 1분 슬롯 실패 | 최신 슬롯을 읽으므로 차단 — 통과 | `w_a1_4c_actual_expression_close_zero_reads_latest_slot` |
| 일봉 primary + 5분 auxiliary 정렬 | primary 시각에 정렬된 보조 종점은 `10:00`; 보조 최신 `10:05` | `10:05` 실패 비차단, 정렬 뒤 SMA 입력인 `09:55` 구간 실패 차단 — 통과 | `w_a1_4c_actual_daily_primary_uses_aligned_minute_auxiliary_slot` |

### helper·회귀 검사

기존 helper 검사는 실제 경로 4종과 별도로 유지했다. `w_a1_failure_inside_five_minute_source_slot_blocks`, `w_a1_sma_history_failure_honors_owner`, `w_a1_offset_outside_requirement_window_does_not_block`, `w_a1_entry_requirement_uses_indicator_n_offset_and_auxiliary_timeframe`가 슬롯-실패 결합과 정확한 슬롯 산출을 각각 확인하며 `n14_e_` 회귀에 포함된다.

| 검사 | 처리 상태·대상 | 결과 | 원로그 |
|---|---|---|---|
| 실제 경로 반례 4종 | 새 실행, 최종 `8a4105ee`, exact prefix | 4/4, exit 0 | `/tmp/w-a1-4c-counterexamples.log` |
| adapter 4 TZ | 새 실행, UTC/KST/ET/UTC+14 | 12×4 = 48/48, exit 0 | `/tmp/w-a1-4c-adapter-4tz.log` |
| Rust `n14_e_` | 새 실행, 실제 경로 4 + helper/기존 회귀 | 18/18, exit 0 | `/tmp/w-a1-4c-rust-n14-e.log` |
| Rust `series_fetch::tests` | 새 실행, W-E 정본 `fixture-e0` policy 명시 | 34/34, exit 0 | `/tmp/w-a1-4c-rust-series-fetch.log` |
| 최종 diff·허용 파일·clean·변경 파일 rustfmt | 새 실행, 최종 `8a4105ee` | 4 checks, exit 0 | `/tmp/w-a1-4c-static.log` |

첫 컴파일 시 신규 테스트의 `assert_eq!(Action, Action)`이 기존 `Action`의 `PartialEq` 미구현으로 컴파일 실패했다. 제품 타입을 확대하지 않고 테스트 assertion을 `matches!`로 고친 뒤 위 최종 SHA 검사에서 모두 통과했다. 기존 경고 7종은 유지됐고 새 테스트 실패는 없다.

### 미확인·이월

- 사용자 지시대로 전체 suite와 `validate-all --full`은 실행하지 않았다. 최종 통합 후보 검사는 통합 담당 단계로 이월하며 브랜치 통과를 통합 후보 통과로 쓰지 않는다.
- 실제 배포 shared 디렉터리·heartbeat/readiness와 운영 replay는 미확인이다. 운영 Redis·운영 공유 디렉터리·실주문에는 접근하지 않았다.
- Astra 결과 검수와 Claude 최종 판정은 아직 수행되지 않았다. push, main 통합, 배포는 수행하지 않았고 이 보고서는 `docs/jobs/**` 커밋 금지에 따라 커밋하지 않았다.

## W-A1 ④-d — 실패 원천 봉 결합·expression offset 정합

### 기준·커밋

- 역할/공간: Codex Sol (`gpt-5.6-sol`), `.worktrees/w-a1-4`, 브랜치 `w-a1-4`; 기준 HEAD `8a4105eef466576fbe126328c1167fc18574418a`, 착수 시 clean.
- 검수 원문은 Astra `result task-muadzawm-a0m840`을 읽고, 실행 지시서 마지막 절 「추가 항목 W-A1 ④-d」만 적용했다.
- 구현 커밋: `e36ced3280a3a8c8c95d0f0fb587681d1e615417` — `W-A1 실패 구간과 표현식 오프셋을 정확히 결합한다`.
- 변경 파일은 `graph_runtime/expression.rs`, `series_fetch.rs` 두 개다. ④-b/④-c의 B3 cursor·B4 전 봉 식별자·기존 4종 경계, adapter/digest/mount 판정, W-E 수송 로직과 금지 파일은 변경하지 않았다.

### 변경

1. 5분 등 소비 슬롯의 명시 실패는 그 슬롯 안의 임의 동일 owner 봉을 빌려 판정하지 않는다. `bar.ts`가 실패 구간 `[bucket_from, bucket_to]` 안에 있고 owner·sink·필수 식별자가 모두 같은 원천 1분봉일 때만 `store_failure`로 차단한다.
2. expression 의존 분석은 정적 offset을 별도 산술 구현으로 흉내 내지 않고 실제 runtime `eval_expr`로 계산한다. 리터럴 산술과 `$params.*`/`$name` 결합, evaluator의 coercion·나눗셈·반올림을 그대로 따르며, 실제 시계열·state처럼 동적인 식만 보수적으로 전체 가시 이력으로 확대한다. 정적으로 평가됐지만 유효한 `usize`가 아닌 offset은 evaluator처럼 어떤 봉도 읽지 않는 것으로 처리한다.
3. 실제 캔들스토어 fetch와 prefetched 원천 1분 피드, 5분 집계·가시성, `SMA(1)[closed_offset=2]` BUY 평가를 정상 대조군에서 수행한 뒤 동일 입력의 소비 슬롯 내부 동일 owner 실패가 차단되는 통합 검사를 추가했다.

### 반례 3+1

| 반례 | 입력 | 기대·결과 | 테스트 |
|---|---|---|---|
| 다른 owner 실패 비차단 | 10:00·10:01 owner A, 10:02~10:04 owner B, A 실패 10:02 | 실패 시각에 A 원천 봉이 없으므로 비차단 — 통과 | `w_a1_4d_failure_does_not_borrow_owner_from_another_minute` |
| 같은 owner 실패 차단 | 10:02 원천 봉과 실패 모두 owner A·동일 sink | 동일 원천 1분봉 결합으로 차단 — 통과 | `w_a1_4d_failure_blocks_matching_owner_in_same_minute` |
| 정적 산술·params offset | `close[1+1] > 0`, 추가로 `close[1+$extra]`, `$extra=1` | `t-2` 실패 차단, `t` 실패 비차단; 실제 evaluator BUY와 같은 offset — 통과 | `w_a1_4d_expression_static_arithmetic_uses_evaluator_offset` |
| fetch→visibility→평가→차단 통합 | 실제 store+prefetched 1분 피드→5분 가시성→SMA offset BUY→동일 owner 실패 | 정상 입력 BUY, 소비 5분 슬롯 안 `+2분` 실패 차단 — 통과 | `w_a1_4d_fetch_visibility_evaluation_and_sma_offset_block` |

### 검사

모든 원로그 첫 줄은 최종 커밋 SHA, 실제 명령, 선택 수, exit를 기록한다. Rust target은 `/tmp/mtd-w-a1-4-target`만 사용했다.

| 검사 | 처리 상태·대상 | 결과 | 원로그 |
|---|---|---|---|
| 반례 3+1 | 새 실행, 최종 SHA, `w_a1_4d_` | 4/4, exit 0 | `/tmp/w-a1-4d-counterexamples.log` |
| adapter 4 TZ | 새 실행, UTC/KST/ET/UTC+14 | 12×4 = 48/48, exit 0 | `/tmp/w-a1-4d-adapter-4tz.log` |
| Rust `n14_e_` | 새 실행, 신규 단위 반례 3건+기존 회귀 | 21/21, exit 0 | `/tmp/w-a1-4d-n14-e.log` |
| Rust `series_fetch::tests` | 새 실행, W-E 정본 `fixture-e0` policy 명시, 신규 통합 1건 포함 | 35/35, exit 0 | `/tmp/w-a1-4d-series-fetch.log` |

기존 compiler warning 7종은 유지됐고 새 실패·SKIP·0건 선택은 없다. 최종 커밋 worktree는 clean이며 `git diff --check`도 통과했다. 작업 중 `cargo fmt --all`이 건드린 비소유 Rust 파일은 기준 SHA와 대조해 모두 원복했고 커밋에는 위 두 파일만 포함했다.

### 미확인·이월

- 사용자 지시대로 위 네 검사 외 전체 suite와 `validate-all --full`은 실행하지 않았다. 최종 통합 후보 검사는 통합 담당 단계로 이월하며 브랜치 통과를 통합 후보 통과로 쓰지 않는다.
- 실제 배포 shared 디렉터리·heartbeat/readiness와 운영 replay는 미확인이다. `.env`, 운영 Redis 6379, 운영 공유 디렉터리, 실주문에는 접근하지 않았다.
- Astra 결과 재검수와 Claude 최종 판정은 아직 수행되지 않았다. push, main 통합, 배포는 수행하지 않았고 이 보고서는 `docs/jobs/**` 커밋 금지에 따라 커밋하지 않았다.
