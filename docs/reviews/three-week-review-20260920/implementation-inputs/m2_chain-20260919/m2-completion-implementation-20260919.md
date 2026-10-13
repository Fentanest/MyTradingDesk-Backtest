# M2 구현 완료 보고 — 2026-09-19 작업사본

## 작업 경계와 보존 상태

- 작업사본: `/home/<user>/projects/mytradingdesk-worktrees/m2_chain-20260919`
- 기준 HEAD: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`
- 상속 index tree: `520d126dc8c11be74cfc0976e5fa2266ccaf3950`
- 상속된 N13 stage3 staged 52파일은 수정·unstage·reset하지 않았다. 아래 M2 변경은 unstaged/untracked로만 남겼다.
- 운영 데이터, `WRITE=new`, 실운영 이관·삭제, 브로커 호출은 수행하지 않았다.
- `validate-all --full`, commit, push, deploy도 수행하지 않았다.

## 구현 결과

M2 정본과 reader-first 선행 통합분을 실제 코드에 맞춰 다음 범위를 구현했다.

1. physical-v2 원장 writer
   - WAL projection에 결합된 coordinate payload와 receipt를 기록하고 APPLIED terminal을 남기는 실제 commit 경로를 연결했다.
   - 기존 coordinate는 immutable payload를 교체하고 새 coordinate는 payload → metadata page → metadata root → `ACTIVE.json` 순서로 게시한다.
   - coordinate lock과 metadata publication lock, 게시 전 최신 ACTIVE 재검사, 충돌 시 fail-closed, rename 이후 parent-fsync 불확실성 시 startup write 차단을 구현했다.
   - hot path는 전 원장 JSON 재파싱·재작성을 피하고 coordinate-local read/write를 사용한다.
2. bounded parser, 경로·소유자·자원 한도
   - 중복/미지 필드와 타입·버전·epoch 불일치를 거부하는 strict JSON parsing과 파싱 예산을 적용했다.
   - `openat` 계열 directory handle, regular-file/uid 검사, component 검증, atomic write와 inode 확인 삭제를 적용했다.
   - process owner, legacy/new writer permit, exclusive tool lease, 메모리 예산과 pin cache 상한을 연결했다.
3. 이관·복구 도구
   - 제품 바이너리 `series-ledger-tool`의 `inspect`, `import`, `resume`, `verify`, `activate`, `export` 여섯 명령을 구현했다.
   - source fingerprint·boundary·checkpoint·verified manifest, 재시작 가능한 import, source mismatch 거부, same-filesystem activation, activation intent, cleanup intent 재개를 구현했다.
   - 실패한 export가 최신 산출물이나 활성 원장을 바꾸지 않도록 임시 산출물과 원자 게시를 사용했다.
4. G1~G5 재현 harness
   - 고정 manifest와 바이너리/이미지 해시, 입력 불변성, 명령별 exit/status를 검증하는 `scripts/test-m2-ledger-gates.py`를 추가했다.
   - 정상 이관과 old-reader 비교, 중단/재개, source 변경, rename/fsync 및 terminalize 실패·재시작, export 실패를 각각 G1~G5로 실행한다.
5. N1-B3 offline CLI 호환
   - `series-ledger-reader`가 legacy 및 schema-v2를 자동 선택하고 scope에 지정된 logical coordinate만 bounded read하도록 구현했다.
   - `build-n1-missing-map.py`가 market-ledger schema v2, venue-aware identity, 원장 eligibility/evidence를 읽어 보존된 117개 좌표를 offline 분류하도록 확장했다.

## 변경 파일

추적 파일 13개:

- `apps/open-trading-api/core-engine-rust/Cargo.toml`
- `apps/open-trading-api/core-engine-rust/Dockerfile`
- `apps/open-trading-api/core-engine-rust/src/candle_wal.rs`
- `apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs`
- `apps/open-trading-api/core-engine-rust/src/main.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/format.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/owner.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/paths.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/reader.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/tests.rs`
- `scripts/build-n1-missing-map.py`
- `tests/architecture/n1_missing_map_contracts.py`

신규 파일 6개:

- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/cleanup.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/logical_tool.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/migration.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/tool.rs`
- `apps/open-trading-api/core-engine-rust/src/series_ledger_store/writer.rs`
- `scripts/test-m2-ledger-gates.py`

이 보고서는 `docs/jobs/todo` ignore 정책 때문에 제품 diff 목록에는 나타나지 않으며 지정 경로에 별도 보존한다.

## 집중 검사

| 검사 | 실제 선택 | 통과 | 실패 | 결과 |
|---|---:|---:|---:|---|
| `CARGO_TARGET_DIR=/tmp/m2-chain-20260919-target CARGO_BUILD_JOBS=2 cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml m2_contract_ --no-run` | compile | 1 | 0 | PASS |
| 같은 환경의 `cargo test ... m2_contract_ -- --test-threads=1 --nocapture` | 25 | 25 | 0 | PASS |
| 같은 환경의 `cargo test ... reconcile_ -- --test-threads=1 --nocapture` | 3 | 3 | 0 | PASS |
| `cargo test ... m2_new_wal_commit_publishes_bound_receipt_and_applied_terminal` | 1 | 1 | 0 | PASS |
| `cargo test ... m2_logical_reader_selects_only_requested_payloads_in_legacy_and_v2` | 1 | 1 | 0 | PASS |
| Python import wrapper로 `test_missing_map_is_deterministic_and_keeps_terminal_out_of_recollection` 직접 실행 (`pytest` 미설치) | 1 | 1 | 0 | PASS |
| `PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/test-m2-ledger-gates.py --manifest /tmp/m2-chain-20260919-gate-manifest.json --output-dir /tmp/m2-chain-20260920-gates` | 5 scenarios / 34 command records | 5 / 34 | 0 | PASS |

`m2_contract_` 선택에는 정본 ID 01~24가 모두 포함되며 17/20 결합 검사 때문에 총 25개가 실행됐다. warm 100회 등록 p95는 17 ms로 정본 상한 250 ms 이하였다. 과거 보고서의 250 ms 초과 실패 원인은 전역 원장 parse/rewrite 경로였고, 현재 coordinate-local writer 경로에서 상한 내 결과를 재현했다.

컴파일 경고는 multi-bin에서 사용하지 않는 항목과 상속 소스의 기존 경고이며 focused 검사 실패는 없었다. `git diff --check`도 통과했다.

### 최종 G1~G5 증거

- 상태: `PASS`
- scenarios: `G1`, `G2`, `G3`, `G4`, `G5`
- 실제 실행 subcommands: `activate`, `export`, `import`, `inspect`, `resume`, `verify`
- 보호 입력 불변: `calendar`, `csv`, `proof`, `source`, `wal`
- manifest SHA-256: `9b9ca597f658d2c5e4eecc9e25449f486abde09f969613cc79f5d450c17f199b`
- tool SHA-256: `1e1ed223da640970039ec604ed6ee92c2b23a59f45b2aff5cdf5c1b22652162c`
- writer driver SHA-256: `a43d45edfb73a2a0cc6f02d27a0f0eec244b0eefe10cfdbbc9c9dbba98a84948`
- `/tmp/m2-chain-20260920-gates/summary.json`: `2e05ad306378ea6873cf7dc9031752c9bdf1d65cee6920589361b84dc82dfb5d`
- `/tmp/m2-chain-20260920-gates/result.json`: `36e7b02c8ad98b8f7bccc32f9f9ebd8bdf98f00c889f2f641db4512df7b130ab`
- 고정 old-reader image: `sha256:090c2dfe1cb1661cf3a05bccc916950e3a98fccafddac7f364b06c169d358602`
- old-reader revision: `20dbc926f314a2074d948c2d338adaed91542a2c`
- old-reader는 network none, read-only, cap-drop, no-new-privileges, uid 65534로 실행했고 full-field export 및 market별 listing hash를 비교했다.

## N1-B3 보존 좌표 최종 offline 분류

입력은 `/home/<user>/projects/mytradingdesk/docs/jobs/archive/todo-execution-20260909/n1-b3-read-observation/`의 보존 증거만 사용했다. 운영 파일은 읽거나 수정하지 않았다.

- 좌표: 117
- logical series: 100
- snapshot 내 present: 116
- snapshot 내 absent: 1
- snapshot window 밖: 1
- ledger complete: 107
- retry: 9
- calendar proof match: 0
- calendar proof mismatch: 116
- coverage certified: 0

최종 disposition:

- `ledger_complete_evidence_chain_unverified`: 107
- `recollect_candidate`: 9
- `outside_snapshot_unresolved`: 1

calendar proof가 116개 present 좌표 모두에서 일치하지 않아 complete 107개도 증거 사슬이 인증됐다고 승격하지 않았다. 첫 activation 시 isolated data root에 owner shell이 없어 exit 3이 발생했다. 같은 격리 fixture에 `init-owner`를 선행한 뒤 activation restart가 통과했다. 이는 fixture 준비 순서의 수정이며 운영 데이터나 제품 계약을 바꾸지 않았다.

입력·포인터 해시:

- preserved observation: `73e6095a778f0a9a8ff45c44a77d9d4b7181f150cbffd29e8ebf7eef65ea77b5`
- scope: `37235ded780a0321adad33bc02b36bc7a9628ef1180b155e6306aee4cbfeae04`
- derived legacy series source: `a018c233b51d840ca51266e775b4bb36478f11adbb063911a9f335b7b66f7c54`
- derived market schema-v2 source: `eec1d612308b0d622641eaccde3875ea097633e8771b13cfe4a84c462cc1ef9e`
- epoch: `d15024149b13635f227bc58ff160cd083d01fc180a5d0fa1ccaed1fb93fd49b1`
- ACTIVE: `31036bbd4ad152f03c7707a1e4d69fd9957a004870c2881593695e31b035803a`

산출물:

- `/tmp/m2-chain-20260919-n1-b3/result/classification.jsonl`: `0a9050eebd71acff3da5a4c66d4fb3da5c909b1c57a8623326e5bba5f36cc28f`
- `/tmp/m2-chain-20260919-n1-b3/result/classification-manifest.json`: `cb898d8c5baab0174bea8895b3e75ed976671065e032aebfed8ef8927cdcdf42`
- `/tmp/m2-chain-20260919-n1-b3/result/classification.stdout.json`: `4fef6b30b1a2ff605984d0b42b4df14ac350b6126c0b62b734c9de43d0289e0c`

## 정확한 이월 범위

### N7S9 §9-L

정본은 M2 logical reader 이후 manifest × expected buckets × series-date/proof/WAL을 snapshot-consistent하게 결합한다는 방향과 “L/R/H의 별도 계약까지 정본화해야 한다”는 조건만 둔다. endpoint, response schema, row identity/cursor, pagination·resource cap, snapshot lifetime, join 실패 의미, 소비자 계약은 고정되어 있지 않다. 새 제품 API를 임의로 만들 수 없으므로 구현하지 않았다. 이 계약들이 정본화되어야 진행할 수 있다.

### N7S9 §9-R

canonical request_id↔coordinate mapping, 실행 owner, safety window와 next_retry 의미, provider cap, 상태 전이표가 고정되어 있지 않다. §9-R은 이 계약이 정본화된 뒤에만 구현할 수 있어 이월했다.

## 최종 판정 경계

- isolated writer/tool, bounded parser/resource caps, concurrency/restart, G1~G5, N1-B3 offline 분류까지 focused PASS다.
- 운영 이관과 `WRITE=new` 전환은 명시적 제외 범위이며 수행 완료로 판정하지 않는다.
- N7S9 L/R은 외부 정본 계약 공백만 남아 있다.
- 전체 검사, commit, 배포는 통합 담당 단계로 이월한다.
