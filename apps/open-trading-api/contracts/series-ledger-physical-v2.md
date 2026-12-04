# Series ledger physical2 — reader foundation

이 문서는 M2 정본에서 채택한 logical schema1 / physical format2의 구현 계약이다. 논리 원장은 기존 `data_integrity_ledger` DTO가 소유하며 시장 달력·CSVv2·WAL commit point·proof 권위를 변경하지 않는다. 최초 구현은 신형 읽기와 구 writer용 permit만 제공한다. 실제 main/state/WAL/caller 연결, 신규 데이터/receipt/ACTIVE writer, import/export/redo/GC는 후속이다.

구현 소유는 `core-engine-rust/src/series_ledger_store{.rs,/format.rs,/paths.rs,/owner.rs,/reader.rs}`다. `tests.rs`의 synthetic 입력 정본은 `fixtures/series-ledger-v2/reader-first-manifest.json`이다. 모든 기대 논리 bytes/listing hash는 고정 구 reader 실행물에서 얻는다. 검사를 돌리며 기대값을 제품 decoder 출력으로 다시 만들지 않는다.

## 3. physical2 DTO의 정확 encoding

### 3.1 공통 규칙

문자 인코딩은 UTF-8, JSON BOM 없음. 새 writer의 canonical 출력은 **Rust typed struct 선언 순서의 `serde_json::to_vec`**, indentation/trailing newline 없음이다. 문자열 normalization/trim/case-fold 금지, 배열은 아래 정한 순서이며 값/빈 문자열/null을 의미 보존한다. logical enum은 기존 snake_case의 complete/no_trade/partial/retry/terminal만. 정수형은 각 원 DTO의 u32/u64/usize 값 범위와 JSON 정수 토큰을 따르며 float로 우회 변환하지 않는다. bool은 bool, missing과 null은 다르다. 기존 serde_json(raw_value)의 전역 feature를 바꾸지 않는다.

새 physical DTO는 모든 필드가 필수이며 `Option`도 **명시 null**을 요구한다. unknown field/duplicate key/duplicate store_ref/duplicate identity/duplicate trading_date는 오류다. derive만으로 Option 누락이 null이 되는 함정을 피하고 presence/duplicate 검사를 수행하는 strict visitor를 쓴다. unknown 값을 Value에 넣어 조용히 버리는 대안은 정본 §6-4와 충돌하므로 기각한다. raw whole-file Value를 먼저 만들어 duplicate를 잃지도 않는다. old listing-only의 기존 관용 parser는 §4의 별도 경로로 유지한다.

`Hex64`는 정확64자리 lowercase hex SHA-256, `Bucket`은 정확2자리 lowercase hex, `Generation`은 u64다. `EpochId`는 신규 physical2의 path token인 Hex64로 고정한다. 이는 정렬/시각/완료 권위가 아니다. 실제 epoch 생성/공개는 후속 writer 소유이며 reader fixture는 고정된 synthetic token을 넣는다. `migration_id`는 nonempty opaque UTF-8 string, path에 직접 쓰지 않는다. `installation_id`도 Hex64 token이다. 문자열/배열 전체 byte/count는 이미 채택한 enclosing cap 안에서 읽는다. 새 별도 자원 숫자는 추가하지 않는다.

### 3.2 DTO 필드 — 표의 순서가 출력 순서

| DTO | 정확 필드·타입 |
|---|---|
| `ActiveV2` | `physical_format_version:u32(2)`, `ledger_epoch:EpochId`, `metadata_generation:Generation`, `metadata_root_ref:String`, `metadata_root_sha256:Hex64`, `migration_id:String` |
| `MetadataRootV2` | `physical_format_version:u32(2)`, `ledger_epoch:EpochId`, `metadata_generation:Generation`, `logical_schema_version:u32(1)`, `reconciled_at:String`, `window_start:String`, `window_end:String`, `scan_complete:bool`, `stats:SeriesScanStats`, `pages:Vec<PageRefV2>` |
| `PageRefV2` | `bucket:Bucket`, `path:String`, `sha256:Hex64` |
| `MetadataPageV2` | `physical_format_version:u32(2)`, `ledger_epoch:EpochId`, `bucket:Bucket`, `entries:Vec<MetadataEntryV2>` |
| `MetadataEntryV2` | `asset:String`, `market:String`, `venue:String`, `symbol:String`, `timeframe:String`, `eligibility:EligibilityEvidence`, `store_ref:String`, `payload_ref:String` |
| `CoordinateEnvelopeV2` | `physical_format_version:u32(2)`, `ledger_epoch:EpochId`, `logical:SeriesLedgerSeries`, `projection_receipt:Option<ProjectionReceiptV2>` |
| `ProjectionReceiptV2` | `tx_id:String(nonempty)`, `new_sha:Hex64`, `projection_digest:Hex64`, `ledger_epoch:EpochId` |
| `OwnerManifestV2` | `physical_format_version:u32(2)`, `installation_id:Hex64`, `created_at:String(UTC RFC3339)` |

`pages`는 bucket 00~ff **각1개, 정확256개**를 bucket 순서로 둔다. 빈 bucket도 실제 빈 entries page에 대한 참조가 있고 누락을 빈 page로 처리하지 않는다. 같은 metadata를 공유하는 root가 같은 page path를 다시 가리키는 것은 허용한다. page entries는 store_ref UTF-8 bytes 오름차순·유일이다. entries에 날짜 배열·receipt·payload content hash를 넣지 않는다. root generation을 page/receipt에 억지로 복제하지 않는다.

`SeriesScanStats`, `ReconcileLimits`, `SeriesLedgerSeries`, `EligibilityEvidence`, `SeriesDateEntry`는 기존 `data_integrity_ledger.rs:267~366`의 선언/field type/order를 그대로 쓴다. root에서는 구 schema_version이 logical_schema_version으로 감싸졌을 뿐 export 때 값1로 되돌린다. 구 stats/window/reconciled_at을 현재 시각이나 합계로 다시 만들지 않는다. logical.dates의 원 순서를 보존하여 serialize하고 중복 날짜만 거절한다. importer의 후속 정렬 여부가 논리 field를 바꾸지 않더라도 reader-first가 임의로 날짜 배열을 재배열하지 않는다.

`projection_receipt:null`은 WAL 투영 receipt가 없는 imported coordinate의 표현이며 “완료” 증거가 아니다. 관련 APPLIED/PREPARE가 요구하는 receipt가 없으면 `MissingOrStaleReceipt` 판정이다. null을 가짜 tx/new_sha/digest로 채우지 않는다. 최신 receipt는 history 목록이 아니고, active epoch 일치와 해당 WAL tx/new_sha·logical projection digest를 함께 대조한다. **metadata_generation과 receipt의 epoch/과거 APPLIED 세대를 숫자 동일성으로 비교하지 않는다.**

### 3.3 경로와 digest 결속

namespace 상대 경로를 아래로 고정한다.

- `ACTIVE.json`
- `OWNER.lock`, `OWNER.json`
- `epochs/<epoch>/metadata/roots/<generation>.json` (`generation`은 선행0 없는 십진수, 0 자체 허용)
- `epochs/<epoch>/metadata/pages/<bucket>/<page-sha256>.json`
- `epochs/<epoch>/series/<store-ref-sha256 앞2자리>/<store-ref-sha256>.json`

root ref는 ActiveV2의 epoch/generation으로 **직접 유도한 경로와 exact 일치**해야 한다. page ref는 root epoch/bucket/sha로 유도한 경로와, payload_ref는 validated store_ref/epoch로 유도한 경로와 exact 일치해야 한다. 디렉터리의 물리 순서가 listing 순서가 아니다. ACTIVE/root/page의 epoch/bucket/generation 일치와 page entry↔logical identity/eligibility/store_ref를 확인한다.

| digest | 정확 입력·읽기 검증 |
|---|---|
| store-ref SHA | 검증 완료된 store_ref의 **원 UTF-8 bytes**. `candle_csv::sha`/기존 sha2·hex를 재사용 |
| page/root SHA | **FD 하나에서 실제 읽은 파일 bytes 그대로**. hash 후 같은 bytes를 strict decode한다. 재직렬화한 bytes의 hash를 파일 hash 대신 쓰지 않는다. 따라서 JSON 공백/키순서를 바꿨다면 참조 SHA도 달라야 함 |
| projection_digest | `serde_json::to_vec(&logical: SeriesLedgerSeries)` bytes의 SHA-256. 기존 field/array 순서를 재사용하며 receipt 자체는 제외해 자기 참조를 피함 |
| receipt new_sha | 기존 WAL PREPARE.new_sha, 즉 canonical CSV 원문 hash. 다른 root/page hash로 대용 금지 |
| listing hash | 아래 §4의 기존 Entry bytes. 위 물리 digest와 완전히 별개 |

projection_digest가 맞아도 CSV/proof가 맞다는 뜻은 아니다. canonical/evidence 검증은 기존 WAL authority 경로만 수행한다. root SHA는 metadata snapshot 식별이며 mutable coordinate의 전체 날짜 snapshot hash가 아니다. 전체 export는 후속 exclusive drain 아래 실제 논리 전체를 읽어 비교한다.

page는1MiB/root 및 ACTIVE·owner 같은 작은 control document는 기존 root128KiB cap 안에서, coordinate는8MiB/16384date 안에서 **cap+1 bounded read**로 초과를 탐지한다. max series/date/metadata retained64MiB도 기존 caps를 사용하고 heap 구조·pin/retired/cache overhead를 별도로 계수한다. 작은 control doc을 root cap에 포함하는 선택은 새로운 숫자 도입을 피하는 내부 accounting 결정이다. old listing/full 경로에 이 신형 coordinate cap을 잘못 적용해 기존 입력을 거절하지 않는다.

## 4. 경로 보안·구 저장본 호환

`paths.rs`가 root dirfd에서 component별 `openat`/no-follow로 연다. 절대경로, 빈 component, `.`/`..`, backslash, NUL, 비UTF-8, trailing slash를 거절한다. parent는 directory FD로 걸어가고 final은 regular file/기대 uid/nlink1을 확인한다. 기대 uid는 process effective uid와 validated owner manifest의 설치 경계로 결속하고 물리 manifest 문자열만으로 신뢰하지 않는다. 심볼릭링크·하드링크·다른 uid·owner 불명은 삭제하지 않고 오류를 노출한다. 문자열 canonicalize 후 일반 open으로 되돌아가 TOCTOU를 만드는 대안은 기각한다.

store_ref는 위 lexical 조건을 만족하는 `candle-store/.../*.csv`여야 하고 기존 `series_key_from_path`가 유도하는 asset/market/venue/symbol/timeframe과 logical 및 metadata가 exact 일치해야 한다. 기존 함수를 필요한 pub(crate) wrapper로 노출하고 family/시장/세션을 새로 추측하지 않는다. 현재 equity는 `equity_kr`/`equity_us`, US venue는 `regular`이며 기존 index/derivatives/bonds 분기도 그대로다. canonical CSV를 이 검증만으로 열거나 전체 재조사하지 않는다.

구 reader artifact의 full fixture는 `synthetic/store/100`, asset=equity, US venue=nasdaq 등 **serializer/listing 검증용 가상 좌표**다. 원본/hash는 보존한다. 이를 신형 canonical path 성공 fixture로 재라벨하지 않고 `fixtures/series-ledger-v2/reader-first-manifest.json`에 실제 parser가 인정하는 별도 synthetic fixture를 등록한다. 구 full fixture는 순수 logical serializer/비교의 이전 검증으로만 재사용하고, 새 physical validator에 넣으면 path/identity 오류라는 별도 부정 대조로 쓸 수 있다.

old store는 두 읽기 모드를 둔다.

1. `read_legacy_listing`은 현 candle_due의 `Ledger {series:Vec<Entry>}`와 `Entry` field 순서/serde 동작을 재사용한다. eligibility-only 최소 fixture와 기존 unknown date/root fields를 엄격 full schema로 갑자기 거절하지 않는다.
2. `read_legacy_full`/후속 import의 엄격 무손실 경계는 구 full schema의 필드 전부를 읽고 unknown/duplicate의 보존 불가를 오류로 남긴다. partial listing 성공을 full migration 적격으로 승격하지 않는다.

`listing_validity_hash`는 old/new 모두 market **exact** 필터 후 `(asset,venue,symbol,timeframe)` stable 정렬 → 기존 Entry6(eligibility8 포함) 선언 순서 serde bytes → calendar_contract hash다. 신규 경로의 page 정렬/store_ref/물리 필드는 hash 입력에 들어가지 않는다. old fixture의 대문자 KR와 kr 구분도 유지한다. 현재 준비 artifact에 대한 N16 source complete 의미를 이 원장 reader에 추가하지 않는다.


## 구현 API와 현재 범위

- `StoreHandle::open_owner(root, caps, resolver)`가 Linux dirfd/no-follow 및 `flock(LOCK_EX|LOCK_NB)`를 소유한다. **resolver는 기존 N1 series_key_from_path의 field mapping callback**이다. 모듈이 시장/path policy를 복제하지 않으며 실제 caller 연결 때 기존 함수의 좁은 공개 wrapper를 연결한다. standalone 검사는 그 함수와 SeriesKey를 원본 bytes 그대로 추출해 사용한다.
- `for_registered_root`는 기존 process handle만 얻는다. main/state의 owner 초기화는 실제 서비스 연결 단계다. ReadView/SharedLease/LegacyWritePermit/ExclusiveLease가 owner Arc를 붙들어 마지막 작업보다 FD가 먼저 닫히지 않는다. OWNER.lock은 unlink/replace하지 않으며 manifest/hash·namespace/lock inode의 교체를 거절한다.
- `try_read_view`, `try_legacy_write`, `try_exclusive`는 새로운 대기 queue/timer 없이 Busy를 반환한다. permit은 caller의 CSV lock 이전에 얻고 `check_coordinate(root, store_ref)`로 root/활성 상태/좌표를 재검사한다. 신규 ACTIVE이면 구 writer가 차단된다. 실제 CSV/PREPARE 이전 전 caller 연결은 아직 구현하지 않았다.
- `ReadView::listing`은 `Listing`을 반환한다. `entries()`와 `hash()`를 제공하고 RAII memory ticket을 같이 보유한다. 신형 listing은 immutable metadata만 읽는다. 구 listing은 기존의 streaming serde 입력을 유지하여 큰 old 원문을 통째 Vec로 버퍼링하지 않는다. Legacy 선택은 안전한 파일 존재/접근 판정이며 full schema 인증이 아니다. 실제 listing/full 읽기의 오류를 비어 있음으로 바꾸지 않는다.
- `ReadView::coordinate`는 요청 좌표와 같은 FD의 envelope를 읽는다. 반환 `receipt_binding: ReceiptBinding::{Bound,MissingOrStale}`는 **envelope 내부 결속만** 뜻한다. `ProjectionCheck::Satisfied`와 구분한다. 후자는 `validate_wal_projection`에서 실제 caller가 공급한 canonical/evidence 검사 결과와 WAL tx/new_sha를 모두 대조한 결과다. boolean authority 입력을 실제 검증 없이 만드는 caller는 계약 위반이며 standalone 검사는 실제 WAL recovery 통과를 주장하지 않는다.
- metadata pin/page/cache/temporary listing 및 conservative parse bookkeeping은 채택64MiB retained/128MiB transient budget을 사용한다. pages는 lazy 읽기이고 listing 출력의 메모리는 복제 전에 reserve한다. 파서는 nonqueued try mutex로 제한한다. physical writer hot2·RSS512/768MiB·최대 실자료 성능은 이 기반 단계의 통과 주장이 아니다. CSV/caller 보유값/allocator/page cache는 별도 관측 대상이다.
- `legacy_full`은 제한된 오프라인 full inspection helper다. 대량 이관용 streaming importer를 대신하지 않는다. 실제 M2 import/export는 별도 도구 단계가 소유한다.

구 listing의 기존 field serde/unknown-field 의미는 유지하면서 root·series 배열의 seed visitor로 각 matching entry를 Vec에 넣기 전에 retained 예약을 한다. dates는 `IgnoredAny`로 흘려보낸다. serde scratch 할당을 막기 위해 raw token은 사용 가능한 transient 예산의 1/64를 상한으로 검사한다. 이는 entry의 알려진 문자열13개와 각 문자열의 보수적4배 복사를 예산 안에 두는 내부 할당 계수이며 새로운 저장 필드 정책이 아니다. 해당 예산을 확보할 수 없거나 token/series/retained cap을 넘으면 capacity 오류로 중단한다. `legacy_full`은 raw 파일을 할당하기 전 input/transient 상한의 작은 쪽을 적용한다. 기존 대용량 full 파일을 이 helper로 읽지 않으며, 구 listing의 streaming 경로와 구분한다.

기존 Cargo/기동/worker 파일을 이 기반 단계에서 수정하지 않는다. 독립 검증 crate에서 이미 저장소 lock에 있는 libc0.2.186·serde·tokio·chrono를 정확 version/checksum으로 인수한다. 실제 runtime Cargo 및 Rust Docker build 연결은 후속이다. 새 의존성 upgrade나 serde arbitrary_precision 전역 feature 합성은 하지 않는다.

## 검사 완료를 세는 범위

reader-first tests는 ID06/08/09/11/12/16/17/23/24의 기반 assertions다. ID09는 실제 별도process lock 경쟁/해제, ID11은 실제 reader 호출에 대한 네 errno injection, ID24는 payload 파일을 없앤 상태의 listing hash까지 검사한다. ID12는 전달된 authority 결과 분류이며 기존 WAL fail-isolate 실행은 후속이다. ID06 disk GC, ID16 redo/ACK, ID17 import/export, ID23 cleanup intent/삭제도 아직 미구현이다. 각 ID의 일부를 통과했다고 전체 M2 24ID/G1~G5 완료로 바꾸지 않는다.

선택0/skip/실패/옛 source의 결과는 통과로 세지 않는다. 실제 날짜 의미를 바꾸지 않지만 frozen fixture를 네 TZ에서 동일하게 실행한다. 구현 보고서의 source/build/fixture/argv/선택수/exit/원출력이 실행 증거이며, 이 기술 계약 자체는 통과 기록이 아니다. 제품 배포·NXT 같은C 게이트는 승인된 통합 담당이 별도로 수행한다.

## Reader-first caller wiring (2026-09-13)

The compatibility service registers the existing N1 identity resolver and holds
its OS owner in a separate `Startup` value retained by the router Extension.
Configured relative roots are bound to the startup cwd; parent components resolve
through actual directory FDs. Symlinks are rejected before a later parent token,
and stored metadata/payload references still prohibit every parent component.
Missing startup roots use mkdirat beneath checked directory FDs; neither explicit
startup nor the default-root probe calls create_dir_all before no-follow checks.
Owner/recovery failure preserves process liveness and an explicit readiness
reason; legacy writes remain disabled. Workers do not infer permission from an
old checkpoint filename. Bootstrap rechecks under exclusive admission before a
CSV walk, and normal reconciliation borrows that admission for WAL status reads.

A failed root admission also suppresses main's workspace/investor/calendar
background bootstrap, while a valid new owner retains those separate services.
US completion status loads preserve the legacy facts in memory; their hidden
snapshot/journal migration acquires a legacy permit before the completion mutex
and does not write without it. Deferring admission to worker dispatch would
already be too late for these status calls.

Legacy permits precede validation quarantine, provider-proof persistence,
staging, CSV locks, WAL mutation and projection locks. The old WAL framing and
canonical rename commit point, including the commit generation notification,
remain unchanged. New-store recovery first binds each enumerated WAL basename to the descriptor
coordinate hash, then inspects that exact WAL pathname. An extra journal cannot
alias a healthy journal through its descriptor. It uses the pure frame decoder and reports
pending receipts or evidence conflicts without tail truncation, markers, redo,
ACK, abort cleanup or a new projection. The ingestion coverage and US target
proof consumers read the current receipt/canonical/WAL binding. Reconciliation
cannot publish into a new ACTIVE namespace.

Actual authority reads share the existing 128MiB transient budget with physical
coordinate reads. A single opened FD supplies metadata and bounded bytes;
capacity is reserved before allocating and growth past the reservation is an
explicit error. WAL decode uses a conservative four-times input reservation
and a pre-parse charge for container/vector capacity and String nodes. Coordinate
descriptors use the same budget.
CSV rows reserve raw string capacities, vector spare capacity and proof-id set
nodes before decoding. Retained decoded proof caches use an eight-times serialized
input reservation plus pre-parse container/String/cache-node overhead; raw
response reads reserve their own bytes. Dense malformed arrays of empty strings
therefore cannot bypass accounting through a small raw input. These factors
are allocation accounting choices, not additional resource budgets or a claim
that process RSS equals these counters. The already adopted RSS limits still
require their own measurements at the relevant final M2 workload gates.

Full logical import/export APIs and exact old serializer fixtures are retained
for the later tool stage. They are not used to warm startup/readiness or listing.
The reader-first service does not create a new ACTIVE, metadata generation,
coordinate receipt, export, migration or GC result. Standalone foundation checks
and actual caller checks are recorded separately in the implementation manifest.

## WF-2 coordinate readiness (2026-09-27)

Startup/access recovery validates owner, ACTIVE/root, the descriptor/hash binding,
and the coordinate's shared metadata page before isolating a projection/evidence
failure. It never treats missing/mismatched descriptors or corrupt shared pages
as a single-coordinate fault. Enumeration and global trust/publication failures
withhold all writes and readiness; unresolved isolation scope also withholds both.
The process retains global admission failures until explicit recovery/restart.
During runtime access recovery, typed `GenerationBusy` (including parser contention),
`CapacityExceeded` (including transient budget exhaustion), and explicitly retryable
I/O (`WouldBlock`, `Interrupted`, `TimedOut`) reject only that write attempt; they
are not evidence of unresolved scope and do not latch global admission/readiness.
Startup still withholds readiness if it cannot complete its recovery scan.
After pressure clears, unrelated writes and retries may proceed without restart.
Missing descriptors, corrupt pages, owner/root/ACTIVE identity or epoch failures,
and unknown activation continue to withhold all writes.

After the descriptor and shared trust boundary have been validated, payload EIO
is coordinate pending: the failing file belongs to that coordinate. EIO alone
does not establish a disk-wide trust failure. Other coordinates may proceed only
through their own normal admission and I/O checks; any shared-boundary failure
still withholds global admission. These semantics do not claim disk health.

A proven coordinate-local failure retains WAL/evidence, refuses its next PREPARE,
successful coverage and completion proofs, and permits other coordinates to proceed.
A bound receipt alone is insufficient: the latest COMMIT must also have APPLIED.
The observer never clears pending; successful startup/access redo or a complete
runtime commit does. Runtime PREPARE/projection/terminal failures update pending.
Health includes `pending_count` and `pending_reasons` below `series_ledger`.
Coordinate-only pending keeps core HTTP 200 and top-level `status:"ready"` when
other existing readiness conditions hold. Global failures return not_ready and
`failure_scope` (`global_trust` or `scope_unresolved`). Gateway preserves the nested
payload and its existing dependency/policy gates. Readiness is not a claim of zero
pending or whole-ledger correctness. These diagnostics change no WAL wire or v2 DTO.
Unpublished coordinates without recovery intent remain pending; intent publication
is the separate WF-1 scope. — Codx

## WF-1 first-coordinate publication intent (2026-09-27)

Normal first writes retain global identity and series-cap validation of all
metadata pages before PREPARE. Recovery and its scope checks read only the
requested bucket; they do not re-run that scan or reconstruct candidates from a
possibly changed calendar. Initial validation and recovery page reads are
measured separately. Existing metadata coordinates retain their receipt/epoch,
canonical CSV and proof recovery path without requiring an intent.

Under the owner, generation lease, CSV lock, coordinate projection lock and
metadata publication mutex, a first write durably stores these immutable files
**before its WAL callback can append PREPARE**:

- `epochs/<epoch>/publication-intents/<store-ref-sha>/<tx-id-sha>/payload.json`,
  `page.json`, `root.json`, `active.json`: the exact prepared publication bytes.
- `intent.json` in that directory: version 1, tx_id, coordinate, ledger_epoch,
  base_root_sha256, WAL new_sha, and payload/page/root/active objects, each with
  a target namespace path and SHA-256 of the candidate file bytes.
- `epochs/<epoch>/publication-generations/<generation>.json`: exact candidate
  root bytes reserving that generation, so concurrent/sequential pending first
  writes cannot claim the same unpublished root path.

All fields are mandatory; duplicate or unknown intent fields are rejected.
Paths are derived from validated epoch and hashed original coordinate/tx bytes,
never an opaque tx as a path component. The normal physical DTOs and WAL wire
format are unchanged. Candidate file caps reuse payload/page/root caps; intent
uses the root control-document cap. Writes use no-follow dirfd CreateOnly,
file fsync and parent/ancestor fsync. An identical existing immutable file is
re-synced before accepting durability. Partial sidecars and reservations are
preserved on failure and do not establish COMMIT or readiness failure alone.

Generation numbers may have gaps: while holding the publication mutex, probe
upward from the active generation, skipping existing root and reservation paths
(max_series bounds the number of control-path probes). An exact transaction retry
reuses its saved candidate generation; every candidate byte and base binding must
still match before PREPARE. Never replace/delete an
unpublished root to make another writer succeed. This allows B to publish while
A's g+1 root remains intact; no shard enumeration is involved.

An absent coordinate may be published only for an actual valid COMMIT without
APPLIED, after descriptor, exact canonical new_sha and proof validation. Read and
hash the saved candidates, validate their strict physical DTOs, receipt tx/epoch/
new_sha/projection digest, derived targets and reservation, and prove that their
page/root represent exactly one coordinate added to the current target page.
The current epoch and root SHA must equal the intent's validation base under the
publication mutex. This root equality reuses the original global identity/cap
validation; a different base is never silently rebased. Missing or tampered
candidates, PREPARE-only, ABORT and sidecar-only images cannot publish.

Publish payload → page → root → ACTIVE, then verify a fresh metadata view and
bound receipt, sync ACTIVE, settle and append APPLIED. Recovery reservations
cover raw candidate bytes, decoding containers, comparison/re-encoding and
working copies before allocation, within the existing transient budget. No
unrelated coordinate payload is consulted. Recovery revalidates ACTIVE for scope checks and each coordinate, reusing the
pinned view only while its ACTIVE is unchanged. A changed root requires a fresh
ReadView, so an earlier publication in the same pass is visible without duplicating
root memory on stable existing-coordinate recovery. Already pinned external views
remain immutable snapshots.

If A is already visible, use the existing-coordinate recovery/terminal path;
intent absence or an unrelated subsequent metadata generation does not prevent
that recovery. If A is still absent and its base changed, preserve and quarantine
A while other coordinates continue under WF-2. With several valid unpublished
candidates sharing an epoch/base, only the first successful publication advances
that base; the remaining candidates are quarantined. An invalid first entry does
not win. ACTIVE rename/parent-fsync uncertainty revokes global write admission
and readiness until explicit recovery/restart establishes durability. Payload,
page and root publication I/O failures are StorageUnavailable; metadata absence,
identity conflicts and malformed evidence are not relabeled as storage failures.

Intents, reservations and candidate bytes remain protected after APPLIED as well
as after rejection/interruption. This change adds no automatic cleanup or age
expiry. Future cleanup must prove terminal/superseded ownership and follow the
existing durable deletion-evidence contract; it cannot infer permission from a
filename or mtime. Sidecar-free historical unpublished transactions remain pending
and require explicit inspection. WF-2 coverage/PREPARE exclusion and readiness
semantics continue to apply. — Codx

`calendar_proof_id`는 기존 문자열 필드로 보존하며 빈 문자열을 허용한다. 이 필드와 행 proof 부속 파일은 정상 공급자 봉의 저장·원장 투영·읽기·백테스트 실행 허가가 아니다. 기존 nonempty 값은 보존하며 새 가짜 proof를 발급하지 않는다. `Complete`는 실제 작업/저장 처리 종료를 뜻하며 전체 시장 이력 완전성을 증명하지 않는다.

**역내보내기 폐지(2026-12-02, B#24):** `series-ledger-tool export`(신형 원장을 옛 `series-date-ledger.json`으로 되돌리는 경로)와 `migration::export`·`ToolExclusivePurpose::Export`는 제거했다. 위 export 관련 서술은 폐지 전 이력이다. 운영 복구는 반영 전 데이터 사본(`data/bt-reflect-rollback-…`)과 호환 이미지의 함께 복원만 사용한다(`docs/deployment-runbook.md` 「BT-DEGATE 데이터 스냅샷·복귀」).
