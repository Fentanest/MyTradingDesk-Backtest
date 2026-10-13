# W-A1 선행 계약 초안 — N17 writer receipt 공통 DTO·수송·봉 revision 결합 · v0.6 · 2026-09-21

- 소유: **N17(생산자, `ls-market-feed`)**. 작성 Claude, Astra 1차(`task-mu9uq5hm-1ba27e`, v0.1 차단 6)·2차(`task-mu9v4xug-fx3g83`, v0.2 미해소 4·신규 2·권고 1) 반영본. **v0.3 = 별도 versioned evidence 경계 `n17-writer-evidence-v1`의 실행 가능한 입력 계약. v0.4 = Astra 3차(`task-mu9vfhiu-g75is3`, 차단 5) 반영: 무손실 보장 삭제·유계 backlog·봉 인스턴스 식별자·owner별 결손 판정·filler 구분.** 채택 뒤 Sol이 W-A1 ②~④ 구현. 계획 v1.3 §4 W-A1 ①. 공통 identity/schema의 상위 소유는 N17 정본 §4(:138)의 N16-0 규정을 따른다.
- 기준 소스: `apps/open-trading-api/ls-market-feed/writer_authority.go`(:463 `token = namespace + ":" + counter`, :128 namespace=난수 hex, :271/:394 회전 조건=관측한 Redis root 소실, :444 `AllocateBatch`, :646 `Activate`·:679 `Retire`는 counter 불변, :616 `retireAll`은 `g.active` 미정리, :309 ledger 쓰기=rename 뒤 부모 dir fsync), `candles.go`(:143/:570/:631 봉 owner는 생성 시 고정·flush에서 재검사, Redis JSON에는 미포함), `redisbus.go`(:689 Redis 실행 오류=`commit_unknown`, :741 tick commit 불일치=`rejected_retired`), `core-engine-rust/src/n16_writer_receipt_adapter.rs`, `docker-compose.yml`(:570 core shared 부모 마운트 rw, :676 `VCS_REF`, :789 feed 마운트), `ls-market-feed/Dockerfile`(:6 build, :9 `ARG VCS_REF` 라벨만). W-N17R(`f52792a0`, Astra 검수 중)의 세 수리(퇴역 후 key 부재=`rejected_retired`, activation CAS 동일 token만 멱등, 권위 client 재시도 0)를 전제로 한다.
- v0.1 대비 변경 요약: ① namespace·counter 비공개(토큰 복원 차단) ② 수집 세대를 namespace가 아니라 `process_boot_id`+`socket_generation`으로 ③ N17 관리 `publication_revision` 신설(활성화·퇴역·flush마다 증가) ④ 세대 대소 비교 폐기, epoch 체인 검증 ⑤ 정적 게이트를 계약 파일 digest로, 배치별 값은 payload digest로 분리 ⑥ body를 별도 파일로 두고 원문 bytes를 해시(canonical JSON 불필요) ⑦ 봉 결합은 flush 경계의 봉별 증거 레코드로 ⑧ outcome을 활성화/틱/flush로 분리 ⑨ 디바운스 시 변경 로그 보존 ⑩ rename 뒤 dir fsync·시작 재검증·구본 사용 금지·rollback 조합표 ⑪ 빌드 revision을 Go 바이너리에 ldflags로 전달.

## 1. 두 층 — 권위 receipt(비공개)와 산출물 envelope(공개)
- **층 A(불변, 비공개)**: `WriterReceipt{namespace,counter,token,sink}`. 토큰이 `namespace:counter`이므로 **namespace와 counter는 어떤 형태로도 공유 파일에 쓰지 않는다.** allocator·epoch·fence·활성화 CAS는 N17 단일 소유.
- **공개 식별자(신설)**: 할당 시 N17이 receipt마다 난수 `owner_id`(UUIDv4, 토큰과 무관)를 만들어 ledger 레코드에 함께 저장한다. `authority_epoch_id`도 namespace와 별개의 난수 UUID로 ledger에 저장하며 회전 때마다 새로 만들고 `previous_epoch_id`를 남긴다(체인). 외부에는 `owner_id`·`authority_epoch_id`·`previous_epoch_id`만 나간다.
- **수집 세대**: `stream_generation = "<process_boot_id>/<socket_generation>"`(이미 관측 로그에 있는 값). 재기동은 boot id, 재접속은 socket generation이 바뀌므로 N16 §5(:200,:210)의 "재기동·재접속 전후 증거 구분"을 만족한다. namespace 유지 여부와 무관하다.

## 2. 파일 형식 — envelope 파일 + body 파일
- 디렉터리: 호스트 `${SHARED_DATA_DIR:-./data/shared}/writer-authority/`. feed `rw`, core-engine에는 **이 하위 디렉터리만** `:ro`로 정확히 overlay(부모 shared 마운트가 rw이므로 별도 줄 필요). 디렉터리 0755·파일 0644·소유 65532:65532(`LS_FEED_AUTHORITY_UID/GID` 재사용). ledger·lock 디렉터리(`LS_FEED_AUTHORITY_DIR`)는 공유하지 않는다.
- `writer-receipt.body.json`(원문 bytes가 해시 대상): 
  ```json
  {"schema_version":1,"producer_revision":"<git sha>","authority_epoch_id":"…","previous_epoch_id":"…|null",
   "publication_revision":1234,"published_at":"RFC3339 UTC",
   "active":[{"owner_id":"…","sink":{provider,market,listing_exchange,symbol,feed_axis,tr,channel},"stream_generation":"boot/socket","activated_at":"…"}],
   "changes":[{"publication_revision":1230,"kind":"activate|retire|invalidate","owner_id":"…","activation_outcome":"accepted|rejected_retired|authority_unavailable|commit_unknown","at":"…"}],
   "flushes":[{"owner_id":"…","sink":{…},"bucket_ts":1758000000,"bar_sha256":"…","proof_revision":77,"flush_outcome":"accepted|rejected_retired|authority_unavailable|commit_unknown","publication_revision":1233,"at":"…"}]}
  ```
  `changes`·`flushes`는 유계 링(변경 최근 256건, flush는 sink당 최근 32버킷 = N16의 26시간/32구간 상한과 동일). `bar_sha256`는 Redis에 쓴 봉 JSON 원문 bytes의 SHA-256, `proof_revision`은 N17 봉 증명 revision.
- `writer-receipt.json`(envelope, Rust `WriterReceiptEnvelope{receipt,outcome}`에 그대로 대응):
  ```json
  {"receipt":{"schema_version":1,"producer_revision":"<git sha>","shared_file_sha256":"<body 파일 bytes SHA-256>",
              "source_kind":"equity","stream_generation":"<boot/socket of publisher>","store_revision":1234,"whole_byte_count":<body 바이트 수>},
   "outcome":"accepted","body_file":"writer-receipt.body.json","contract_sha256":"<contracts/n17-writer-receipt-v1.schema.json digest>"}
  ```
  `store_revision` = `publication_revision`(counter 아님). 최상위 `outcome`은 **가장 최근 publication 자체의 성공 여부**(파일 발행 성공=accepted)이며 활성화·틱·flush 결과는 body의 각 레코드에만 있다(합치지 않음).
- 직렬화 규칙 문제를 피하기 위해 **Rust는 body 파일 bytes를 그대로 읽어 SHA-256·길이를 대조**한다(canonical JSON 불필요). 정수는 u64 범위, 문자열은 UTF-8, 배열 순서는 생산 순서(검증 대상 아님).

## 3. 정적 게이트와 동적 digest의 분리
- `EXPECTED_N17_SHARED_FILE_SHA256`(값 None)은 **`EXPECTED_N17_CONTRACT_SHA256`로 이름·의미를 바꾼다**: 체크인 계약 파일 `apps/open-trading-api/contracts/n17-writer-receipt-v1.schema.json`(JSON Schema + 위 예제 fixture)의 SHA-256을 상수로 채택. envelope의 `contract_sha256`가 이 값과 다르면 `OldProducer`. 배치마다 바뀌는 값은 `shared_file_sha256`·`whole_byte_count`로 body 파일을 재계산해 대조(불일치=`MissingAuthority`).
- SHA 일치는 생산자 인증·현재 권위 증명이 아니다(파일 무결성만). 계획 §4 W-A1의 "공유 파일 SHA 동결" 문구는 "계약 파일 digest 동결 + payload digest 재계산"으로 정정한다.
- Rust adapter 검증 확장(현행 5종 유지·도달 조건 명시): `N17AuthorityNotAdopted`(상수 None), `OldProducer`(schema≠1, contract digest 불일치, `producer_revision` 비어있거나 `unversioned`, retired outcome), `UnsupportedIndexAnchor`(source_kind=index), `PartialCapture`(`whole_byte_count` 없음 또는 body 길이 불일치), `MissingAuthority`(body digest 불일치, `stream_generation` 빈 값, `store_revision` 없음, envelope와 body의 `publication_revision`/`producer_revision`/epoch 불일치, 파일 부재, 오래된 파일 §4).

## 4. 발행 절차·실패·복구·rollback
- 단일 publisher(feed 프로세스 하나). 순서: body 임시 파일(같은 디렉터리) 작성 → fsync → rename → **dir fsync** → envelope 임시 파일 작성 → fsync → rename → dir fsync. 트리거: 활성화·퇴역·invalidation·봉 flush마다 `publication_revision` 증가; 파일 쓰기는 최대 1초 디바운스하되 **모든 revision 변화를 `changes`/`flushes` 링에 보존**(마지막 상태만 쓰지 않음). 종료 시 보류분 발행.
- Redis 전이와 파일 발행은 원자 트랜잭션이 아니다. 파일 발행 실패(ENOSPC·rename 실패·종료)는 **Redis 전이를 되돌리지 않고** `publication_lag` 관측 사실로 남기며 다음 트리거에서 재발행한다. 시작 시 기존 파일을 읽어 ledger의 `authority_epoch_id`와 대조하고, 다르면 즉시 재발행(구본을 권위로 쓰지 않음).
- reader(N16): envelope→body 순으로 읽고 digest 불일치(교체 중 torn read)면 1회 재읽기, 그래도 불일치면 `MissingAuthority`. `published_at`이 현재보다 `N17_RECEIPT_MAX_AGE`(기본 120초, 상수) 이상 오래됐거나 epoch가 ledger 체인과 맞지 않으면 stale → `MissingAuthority`.
- rollback 조합표(구현 전 fixture로 검증, N16:256·N17:247 준수 — 무검증 구 binary로 자동 복귀 금지):

| producer | consumer | 결과 |
|---|---|---|
| 신(발행) | 구(adapter 미채택) | 파일 무시, 현행대로 `N17AuthorityNotAdopted` |
| 구(미발행) | 신(채택) | 파일 부재 → `MissingAuthority`(typed unavailable, positive 없음) |
| 신 | 신 | 정상 소비 |
| 신(구 schema로 되돌린 사본) | 신 | contract digest 불일치 → `OldProducer` |

## 5. 봉·증거 결합 규칙 (N16 소비 측)
- N16은 **봉 단위**로 결합한다: 읽은 봉(sink, bucket_ts, Redis JSON bytes)에 대해 body `flushes`에서 같은 `owner_id`·sink·`bucket_ts`·`bar_sha256`가 일치하는 레코드가 있고 `flush_outcome=accepted`일 때만 그 봉을 receipt-backed로 인수한다. 활성 집합 스냅샷만으로 봉을 결합하지 않는다(옛 owner 봉에 새 owner receipt가 붙는 반례 차단).
- 순서 판정: **같은 `authority_epoch_id` 안에서만 `publication_revision` 단조 비교**. epoch 전이는 `previous_epoch_id` 체인이 마지막 인수 epoch로 이어질 때만 인정(문자열 대소 비교 금지). 체인이 끊기면 typed unavailable + 명시 gap.
- 실패 처리: `flush_outcome≠accepted`·레코드 부재·stale은 `coverage=partial`이 아니라 **typed unavailable + gap 구간 표시**로 보존한다(현행 adapter의 accepted→partial은 §3 확장에서 "receipt-backed" 값으로 승격 조건을 별도 정의). receipt 미확인만으로 C1의 모든 관측 지표를 막지 않는다(N16:278).
- N16 §5 "원자 published revision 또는 CAS fence" 문구는 소비 측에서 "N17 artifact(봉별 flush 레코드) 인수"로 읽는다.

## 6. W-A1 ②~④ 구현 항목 (Sol, 직렬)
② Go: `owner_id`·`authority_epoch_id`·`previous_epoch_id` ledger 필드(schema 상향, 구 ledger 마이그레이션 규칙), `publication_revision` 영속, body/envelope 발행기(§4 순서·디바운스·링), flush 경계에서 `bar_sha256`·`proof_revision` 기록, `retireAll`의 `g.active` 정리, 빌드 revision 전달(Dockerfile build 단계에 `ARG VCS_REF` + `-ldflags "-X main.buildRevision=${VCS_REF}"`, `unversioned`/빈 값이면 발행 안 함), `TestN17WriterReceipt*`(발행 순서·digest·링 상한·디바운스 중 실패 보존·토큰 복원 불가·같은 namespace 재기동·역순 epoch·파일 실패 후 재발행·구본 재등장). ③ 왕복 fixture: Go 산출 파일 2개를 Rust 테스트가 읽어 정상 소비 1건 + 거부 5종·outcome 4종 실제 도달 검사. ④ Rust adapter §3·§5 반영, `consume_writer_receipt` 실제 배선(N16 C1/B 관측·N15 권위 연결 지점 명시), 계약 파일 체크인·상수 채택. compose 마운트 2줄(feed rw 하위 디렉터리·core ro overlay)은 **`docker-compose.yml` 소유자 W-E와 순서 조정**(W-E 뒤 또는 W-E 잡에 인계) — 계획 §5 갱신 필요.

## 7. 미확인·검토 요청 (v0.2)
- W-N17R(`f52792a0`) Astra 검수 결과가 나오면 epoch 회복·active 유실·동시 activation 전제만 재대조.
- 배포 런북에 공유 디렉터리 준비 절차(소유권·모드)를 추가해야 함(v0.1이 인용한 "N14-B last-known-quotes 절차"는 현행 런북에 없음 — backlog 9/20 소유권 항목과 함께 작성).
- Astra 2차 검토 요청 항목: §1 공개 식별자·세대 정의, §2 두 파일 형식, §3 게이트 분리, §4 실패·rollback 표, §5 봉별 결합·epoch 체인, §6 누락.

---

# v0.3 — 2차 검토 반영 (아래가 v0.2 §1~§6을 대체하는 부분만 적는다)

## A. owner 식별 — N16:200의 4축을 그대로 쓴다 (2차 §2 해소안)
- `owner_id`(난수 UUID)는 공개 핸들이고, body의 `owners` 표가 각 owner를 **`process_boot_id + shard_id + socket_generation + registration_revision`**(N16-A 연결 신원)과 sink에 불변 결합한다. socket generation은 샤드별 카운터(`observation.go:246` `BeginGeneration(shardID)`)이므로 shard_id 없이 쓰지 않는다. 퇴역한 owner도 `owners` 표에서 **보존 지평(26h) 동안 제거하지 않는다**(과거 flush 레코드의 세대 복원 근거). 파일 publisher 자체는 owner가 아니며 `publisher_boot_id`만 갖는다.
- `registration_revision`은 N17의 구독 등록 revision(관측 사실 `registration_write_completed`의 revision). 코드에 노출 필드가 없으면 W-A1 ②에서 관측 저장소의 값을 owner 생성 시점에 복사한다.

## B. 봉 결합 — 바이트 해시가 아니라 값 일치로, gateway 경로 변경 없이 (2차 §6 해소안)
- Redis 봉 JSON에는 owner가 없고(`candles.go:143`) Rust 소비 경로는 OHLCV만 남기며(`series_fetch.rs:440`) gateway가 재직렬화하므로 **원문 bytes 해시는 소비자가 재현할 수 없다.** 따라서 flush 레코드는 봉 **값 자체**를 실어 나른다: `{owner_id, sink, bucket_ts, o,h,l,c,v, sess, finality, flush_seq, publication_revision, at, outcome}`. 소비자는 자기가 이미 가진 봉(기존 차트/관측 경로의 `ts,o,h,l,c,v`)과 `(sink→symbol·venue·axis, bucket_ts)`로 찾고 **다섯 값의 f64 동일성**(양쪽 모두 JSON 십진 텍스트를 파싱한 값)으로 결합한다. 언어별 부동소수 포맷 차이가 개입하지 않는다.
- 세대·epoch는 레코드에 직접 두지 않고 `owner_id → owners 표`와 `authority_epoch_id`(envelope·body 공통 필드)로 복원한다. `proof_revision`은 코드에 대응물이 없어 **삭제**하고 owner별 단조 `flush_seq`로 대체.
- 소비 지점: core-engine이 `:ro` 마운트의 두 파일을 **직접** 읽는다(gateway 경유 없음 → W-E 소유 파일과 무관, compose 마운트 줄만 조정). 연결 위치는 W-A1 ④에서 N16 C1 관측 입력(`consume_writer_receipt` 호출부)과 N15 권위 연결 지점으로 고정한다.

## C. 틱 commit 실패의 공개 기록 (2차 신규 차단 1 해소안)
- `redisbus.go:741`의 tick commit 결과가 `accepted`가 아니면(`rejected_retired`·`authority_unavailable`·`commit_unknown`) RedisBus가 그 자리에서 **failure 레코드**를 publisher에 넘긴다: `{kind:"tick_commit"|"flush"|"activation", owner_id, sink, bucket_from, bucket_to, outcome, at, publication_revision}`(bucket은 틱 시각의 분 버킷). failure 레코드는 **이후 같은 버킷의 성공 flush로 지워지지 않는다**(별도 배열, 보존 지평 26h).
- 소비 규칙: 어떤 버킷이 failure 레코드와 겹치면 그 버킷은 **확인된 저장 실패** → N16:278이 허용하는 「명시 gap/저장실패」로 C1에 전달. 레코드가 **없는** 경우는 §D의 `authority_unverified`이며 gap이 아니다.

## D. 증거 상태 3분류 — 부재를 gap으로 승격하지 않는다 (2차 신규 차단 2 해소안)
| 상태 | 조건 | C1 전달 |
|---|---|---|
| `receipt_backed` | 값 일치 flush 레코드 + `outcome=accepted` + owner·epoch 복원 가능 | 확인된 관측 봉 |
| `store_failure` | §C failure 레코드와 겹침 | 명시 gap(N16:278 허용) |
| `authority_unverified` | 레코드 부재·파일 stale·로그 truncated·체인 미검증·파일 부재 | **gap 아님**. 기존 관측 지표는 그대로 계산하고 receipt 표시만 「미확인」 |

## E. 보존·초과 정책 (2차 §5 해소안)
- `changes`·`flushes`·`failures`는 링이 아니라 **`retained_from_revision`이 붙은 세그먼트 로그**다. publisher는 **미발행 전이를 절대 버리지 않는다**(메모리에 보유, 발행 성공 후에만 보존 지평 밖 항목을 제거). 상한: 보존 지평 26h, body 최대 4 MiB. 상한 초과가 불가피하면 오래된 **발행 완료** 항목부터 제거하고 `{kind:"log_truncated", from_revision, to_revision}` 마커를 남긴다 → 소비자는 그 revision 구간을 `authority_unverified`로 본다(gap 아님). 미발행 항목은 제거 대상이 아니다(파일 오류가 길어지면 body가 커질 뿐이며 이는 `publication_lag` 관측 사실로 노출).
- 같은 버킷의 반복 flush 압축: 사이에 non-accepted outcome이 없을 때만 마지막 accepted로 합친다. failure는 §C대로 별도 보존.
- "32버킷=32구간" 대응은 폐기. 지평은 시간(26h)으로만 정한다.

## F. 발행·재검증·freshness·rollback (2차 §4·권고 해소안)
- envelope 필드 추가: `authority_epoch_id`, `publisher_boot_id`, `heartbeat_at`. **변화가 없어도 30초마다 envelope만 재발행**(heartbeat). `heartbeat_at`이 120초 이상 오래되면 「현재 권위 미확인」(§D `authority_unverified` — 단 **과거 flush 레코드의 사실성은 유지**된다: 이미 일어난 accepted 사건은 파일이 오래돼도 거짓이 되지 않는다). 즉 freshness는 「지금 이 publisher가 살아 있는가」에만 걸고, 과거 증거 인수는 digest·epoch 복원으로 판정한다.
- 시작 재검증(같은 epoch 포함): 재기동 시 publisher는 항상 `publication_revision`을 증가시켜 **새 boot의 전체 snapshot을 즉시 발행**한다(이전 boot의 파일은 그때까지만 유효). 재기동 직후 Redis 권위·owner 상태를 W-N17R-b의 복구 규칙(같은 namespace의 stale token 회수)으로 맞춘 뒤 발행한다.
- rollback 조합(잔존 파일 있음 포함):

| 상황 | 결과 |
|---|---|
| 신 producer → 구 producer 전환, 파일 잔존 | heartbeat 중단 → ≤120초 내 현재 권위 미확인. 과거 레코드는 사실로 남되 새 봉은 `authority_unverified`. **운영 절차**: 전환 전 `scripts/n17-receipt-tombstone.sh`(W-A1 ② 산출)로 tombstone envelope(`outcome:"retired_by_rollback"`) 발행 → 소비자는 즉시 `N17AuthorityNotAdopted` 상태로 |
| 같은 epoch, Redis 전이 성공·파일 발행 실패 후 재기동 | 재기동 snapshot 발행이 이전 파일을 대체. 실패 구간의 전이는 미발행 보유분에서 복원돼 `changes`에 포함 |
| consumer 동시 재기동 | 최초 인수 규칙(§G)로 재기준 |
| 구 consumer + 신 producer | 파일 무시(`N17AuthorityNotAdopted`) |

## G. epoch 체인·최초 인수·재기준 (2차 §6 체인 해소안)
- body에 공개 `epoch_history`(최근 8개: `{epoch_id, previous_epoch_id, started_at}`)를 둔다(비공개 ledger 대조 불필요). 소비자는 마지막 인수 `(epoch_id, revision)`을 자기 상태에 보관하고, 새 파일의 `epoch_history`에 마지막 인수 epoch로부터의 경로가 있으면 전이를 인정한다. 경로가 없으면(이력 절단) `authority_unverified` + **재기준**: 현재 파일을 새 기준점으로 삼되 그 사이 구간은 미확인으로 표시.
- 최초 인수·consumer 재기동: 저장된 상태가 없으면 현재 파일(digest·contract digest 통과)을 기준점으로 삼는다. 같은 epoch 안에서만 `publication_revision` 단조 비교, 문자열 대소 비교 금지(유지).

## H. W-A1 ②~④ 갱신 항목
② Go: `owners` 표(4축)·`flush_seq`·failure 레코드 훅(RedisBus commit 결과·flush 결과·activation 결과)·세그먼트 로그와 상한·heartbeat·재기동 snapshot·tombstone 스크립트·ldflags. 테스트: 토큰 복원 불가, 같은 namespace 재기동, 역순/절단 epoch 이력, 디바운스 중 실패 보존, 미발행 보유 후 발행, 4 MiB 초과 truncation 마커, tick 실패 레코드 → 이후 성공으로 미삭제. ③ 왕복 fixture: Go 산출 두 파일 → Rust 소비 정상 1 + 거부 5종·outcome 4종 도달 + §D 3상태 각 1건. ④ Rust: 두 파일 직접 읽기, §B 값 일치 결합, §C/§D 상태 산출, `EXPECTED_N17_CONTRACT_SHA256`, N16 C1/N15 연결 지점. compose 마운트 2줄은 W-E와 순서 조정.

---

# v0.4 — 3차 검토 반영 (v0.3 §B·§C·§D·§E·§F·§A를 아래로 수정)

## B1 해소 — crash 구간은 복원하지 않는다 (보장 삭제)
- publisher의 미발행 전이는 **메모리에만** 있으며 재기동으로 사라진다. 이를 복원한다는 문구(v0.3 §F "미발행 보유분에서 복원")는 **삭제**한다. ledger(`writer_authority.go:97`)는 allocation 원장이지 사건 저널이 아니며 N17:156의 tick WAL 제외 범위를 유지한다.
- 재기동 첫 snapshot은 `boot_transition: {previous_publisher_boot_id, last_published_revision, first_revision_of_this_boot}`를 싣는다. 소비자는 `(last_published_revision, first_revision_of_this_boot)` 구간을 **`authority_unverified`**로 둔다(gap 아님). 이전 boot의 파일이 없으면 `last_published_revision=null`로 표시.

## B2 해소 — 두 상한, 무손실 보장 없음
- 공개 body ≤ 4 MiB(발행 완료 항목 중 오래된 것부터 제거, `log_truncated` 마커). **미발행 backlog ≤ 16 MiB 또는 ≤ 65,536 항목** — 초과하면 새 상세 항목 기록을 중단하고 `backlog_overflow: {from_revision, entries_dropped}` 마커 하나만 유지하며, 발행이 복구되면 마커와 함께 발행하고 상세 기록을 재개한다. 소비자는 overflow 구간을 `authority_unverified`로 본다. "무손실 보유"는 계약이 아니며 "유계 저장 + 유실 범위의 명시"가 계약이다(N16:210 byte 상한과 정합).

## B3 해소 — 봉 인스턴스 식별자를 저장 봉에 싣고, owner에 epoch를 결합
- **N17이 Redis 봉 JSON에 `owner_id`·`flush_seq` 두 필드를 추가**(additive, `candles.go:625` payload). 소비 경계까지 보존: gateway `handlers/market_minute_candles.go`·`market_minute_today.go`가 두 필드를 pass-through하고 Rust 소비 봉(`series_fetch.rs:440` 등 관측 입력 경로)이 optional로 보존한다. **이 보존이 연결되기 전에는 값 일치만으로 `receipt_backed`를 주지 않는다**(항상 `authority_unverified`). 값 일치는 보조 검사로만 남긴다(식별자 일치 + 값 일치 둘 다 요구).
- `owners` 표의 각 항목에 **생성 당시 `authority_epoch_id`**를 결합한다(owner는 정확히 한 epoch에 속함). 과거 flush 레코드의 epoch는 owner→epoch로 복원하며 현재 envelope epoch에 의존하지 않는다.
- 같은 분의 owner 교체(`candles.go:551`)·같은 ts LIST 꼬리 덮어쓰기(`:278`)는 `owner_id`+`flush_seq`로 구분된다.

## N1 해소 — 결손 판정은 owner·단계별로, `rejected_retired`는 결손이 아니다
- failure 레코드에 `owner_id`·`stage(activation|tick_commit|flush)`·`outcome`·영향 버킷을 둔다. 소비 판정:

| outcome | 뜻 | 소비 봉(해당 owner_id의 봉)에 대한 판정 |
|---|---|---|
| `rejected_retired` | 펜스가 작동해 옛 owner 쓰기를 막음 | **결손 아님**(`retired_fenced`). 새 owner 봉에는 영향 0 (N17:119) |
| `authority_unavailable` | 권위 불명으로 미저장 확정 | 같은 owner_id 봉만 `store_failure`(명시 gap 허용) |
| `commit_unknown` | 저장 여부 불명 | `store_unknown` → `authority_unverified` 취급(gap 아님, 확정 실패와 구분) |
- 다른 owner의 봉은 어떤 failure에도 영향받지 않는다. 버킷 겹침만으로 판정하던 v0.3 §C 규칙은 폐기.

## N2 해소 — 생성 봉을 관측 봉으로 승격하지 않는다
- flush 레코드와 저장 봉 JSON에 `origin: observed|filler|seed`(`observedTrade`·`Source`에서 파생)를 싣는다. `receipt_backed`는 `origin=observed`에만. `filler`/`seed`는 `receipt_backed_generated`(저장 승인은 확인, 실수신 증거 아님)로 별도 상태(N16:212). 실제 0량 봉과 filler를 모양으로 구분하지 않는다.

## §A 보완(비차단) — owner 예약과 4축 결합의 순서
- `owner_id`는 allocation 시 예약(`wsmanager.go:598`), 4축 결합은 `PrepareRegistration`(`:691`)에서 `registration_revision`이 생긴 뒤 완료한다. `owners` 항목은 `bound:false`로 시작해 결합 시 `bound:true`가 되며, **bound 전 owner의 레코드는 공개 인수하지 않는다**(`authority_unverified`).

## §D 갱신 — 상태표
| 상태 | 조건 |
|---|---|
| `receipt_backed` | 봉의 `owner_id`·`flush_seq`가 flush 레코드와 일치 + 값 일치 + `outcome=accepted` + `origin=observed` + owner `bound` + epoch 복원 가능 |
| `receipt_backed_generated` | 위와 같되 `origin≠observed` |
| `store_failure` | 같은 owner_id·stage∈{tick_commit,flush}·`authority_unavailable` |
| `retired_fenced` | `rejected_retired`(결손 아님) |
| `authority_unverified` | 그 외 전부(부재·stale·truncated·overflow·boot 전환 구간·unbound·`commit_unknown`·체인 미검증·식별자 미보존 경로) |

## §H 추가 fixture
발행 실패 후 강제종료(boot_transition 구간 unverified), 미발행분만으로 backlog 초과(overflow 마커), 동일 값·다른 owner(식별자로 구분), epoch 전환 후 과거 기록(owner→epoch 복원), 퇴역 owner 실패와 새 owner 성공(새 owner 봉 receipt_backed), 실제 0량 봉과 filler(origin), unbound owner 레코드 미인수. Go→Rust 판정 fixture로 각 1건.

## 종결 기준(Claude)
4차 검토에서 차단이 0이면 채택. 차단이 남되 같은 쟁점의 반복이면 문서 라운드를 멈추고 **판별 실험**(Go 발행기·Rust 소비기 최소 프로토타입 fixture, W-A1 ③ 선행)으로 전환한다.

---

# v0.5 — 4차 검토 반영 (Astra `task-mu9vnmge-2e5qrz`: B1·B3·N1·N2·registration 해소, B2 잔여·S1 신규 차단·S2 비차단)

## B2 잔여 해소 — 공개 상한이 우선하며, 들어가지 않는 미발행분은 표시하고 버린다
- 발행 시 body 4 MiB 상한이 **항상** 우선한다. 미발행 레코드가 그 안에 들어가지 않으면 **가장 최근 것부터 들어가는 만큼만** 싣고, 들어가지 못한 오래된 미발행 구간은 `backlog_truncated: {from_revision, to_revision, entries_dropped}` 마커 하나로 대체해 **버린다**(무손실 보장 없음은 v0.4 §B1·B2와 일관). 분할 발행은 하지 않는다(reader 단순성). backlog 메모리 상한(16 MiB/65,536)은 별도로 유지되며 초과 시 `backlog_overflow` 마커(v0.4). 두 마커 구간은 모두 `authority_unverified`.
- fixture 추가: 미발행 5 MiB·건수 상한 미만·발행 완료 항목 0 → 단일 발행에 최신 ≤4 MiB + `backlog_truncated` 마커, 소비자는 마커 구간 unverified.

## S1 해소 — `commit_unknown`을 단계별로 나눈다: Observe 미실행은 확정 결손
- `redisbus.go:741`의 오류 경로는 즉시 반환하므로 `:772 observeWithAuthority`가 실행되지 않는다. 따라서 `stage=tick_commit`의 `commit_unknown`·`authority_unavailable`은 **Redis 부수효과와 무관하게 로컬 봉에 그 틱이 반영되지 않았음이 확정**이다. failure 레코드에 `observe_applied:false`를 싣고, 소비자는 같은 owner_id·버킷의 봉을 **`store_failure`(명시 결손, N16:278 허용)**로 판정한다 — 이미 accepted 봉이 있어도 그 봉은 불완전하므로 결손이다.
- `stage=flush`의 `commit_unknown`은 저장 여부 불명(로컬 봉은 완전) → `authority_unverified` 유지. `stage=flush`의 `authority_unavailable` → `store_failure`.
- 갱신된 판정표:

| stage | outcome | 판정(같은 owner_id 봉) |
|---|---|---|
| tick_commit | `commit_unknown` / `authority_unavailable` | `store_failure`(observe_applied=false 확정) |
| tick_commit / flush | `rejected_retired` | `retired_fenced`(결손 아님) |
| flush | `authority_unavailable` | `store_failure` |
| flush | `commit_unknown` | `authority_unverified` |
- fixture 추가: 같은 owner·버킷에 accepted 봉 → 다음 유효 틱 `commit_unknown`(tick_commit) → 버킷 `store_failure`; 대조: flush `commit_unknown` → unverified.

## S2 반영(비차단) — 식별자 전달 경로와 소유 조정
- Rust의 실제 입력은 `series_fetch.rs:399`의 realtime API이며 그 앞 `api-gateway-go/marketdata/client.go:369`가 typed `MinuteBar`로 역직렬화한다. 따라서 W-A1 ④의 보존 대상은 **`marketdata.MinuteBar`(optional `owner_id`·`flush_seq`·`origin`) → minute handler 출력 → Rust 소비 봉**이며, gateway↔core 실제 API 왕복 테스트로 세 필드 보존을 검증한다. 미보존 경로에서는 v0.4 §B3대로 `receipt_backed` 불가.
- `series_fetch.rs`·`docker-compose.yml`은 계획 §5에서 W-E 소유 → **W-A1 ④는 W-E 커밋 뒤에 착수**(순서 조정, §5 갱신). gateway `marketdata/client.go`·minute handlers는 W-A1 소유로 추가.

## 종결
5차 검토는 B2 잔여·S1·S2 변경점에 한정. 차단 0이면 채택하고 W-A1 ②~④ 지시서를 확정한다. 새 차단이 나오면 문서 라운드를 종료하고 판별 실험(③ 왕복 fixture 프로토타입)으로 전환한다.

---

# v0.6 — ②③ 구현 검수 반영(Astra `task-mu9zseqo-7i1s9o`) · 2026-09-21
- body에 `retained_from_revision`(보존 시작 revision)·`truncated_ranges[]`(`{from_revision,to_revision,kind:"log_truncated|backlog_truncated|backlog_overflow",first_at,last_at}` — 제거 판정은 `last_at` 기준; 구 snapshot의 `at`은 복원 시 두 필드로 정규화)를 두고 **보존 지평 안에서는 다음 snapshot에도 유지**한다(지역 마커 금지). 소비자는 범위 안을 `authority_unverified`.
- revision 발급과 사건 추가는 한 잠금 안(발급 순서=추가 순서). 저장 실패 시 사건은 메모리에 유지·`publication_lag` 관측 + 다음 발행에 포함.
- 재기동은 기존 body(owners·changes·flushes·failures)를 보존 지평 안에서 복원한 뒤 `boot_transition`을 추가한다(이미 발행된 사건은 소실되지 않는다). epoch 회전 시 owners 표는 26h 보존.
- 소비 판정: 같은 owner·버킷의 모든 failure를 보고 `store_failure` > `retired_fenced` > `authority_unverified` 우선; 같은 epoch 역행 파일은 cursor를 내리지 않음(단조); heartbeat stale은 현재 권위만 미확인(과거 accepted 사실성 유지); digest 불일치 1회 재읽기.
- 왕복 fixture는 실제 publisher(테스트용 FS·시계 주입) 산출물이어야 한다.
