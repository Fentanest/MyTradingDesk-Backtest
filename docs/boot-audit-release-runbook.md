# 기동 감사 격리 사건 복원·해제

운영 실행·정지는 총괄, 해제 승인은 사용자 사건별로 받는다. 계획 승인·코드 검수·dry-run 성공은 사건별 승인을 대신하지 않는다. 구현자와 검수자는 합성 fixture만 사용한다. C 자동 격리 활성화는 별도 승인 사항이다.

## 0. 도구와 실행 조건

- 실제 CLI는 `series-ledger-tool audit-release` 하나다(dry-run / `--restore-only` / `--apply`). `audit-quarantine status/inspect/release` 같은 하위 명령은 없다. 사건 현황은 marker 파일과 receipt로만 본다.
- `series-ledger-tool`은 별도 cargo bin이라 **출고 이미지에 들어 있지 않다**(이미지에는 `core-engine-rust`만 있음). 승인된 소스 revision에서 `cargo build --release --locked --bin series-ledger-tool`(`CARGO_BUILD_JOBS=2`)로 빌드하고 산출물 SHA-256·빌드 명령·rustc 버전을 사건 기록에 남긴다. 그 SHA를 manifest `tool_sha256`에 쓴다.
- 실행 파일은 **실행 uid 소유의 regular 파일(nlink=1)** 이어야 한다. 아니면 도구가 `OwnerMismatch`(exit 11, 변경 전 거절)로 거절한다. 컨테이너에서 실행하면 컨테이너 uid 소유 사본을 쓰고 SHA가 같음을 확인한다.
- **복합 mount root**: 데이터 root가 여러 bind mount의 합성(예: 서비스의 `/app/data`에 `candle-store/*`, `shared`, `investor-flow-store`를 별도 호스트 디렉터리로 mount)이면 호스트 단일 경로로는 `candle-store/…` 좌표가 보이지 않는다. `--data-root`는 **서비스가 실제로 보는 것과 같은 mount 배치**를 재현한 실행 환경(같은 이미지·`--network none`·동일 mount 표)의 정규 경로로 정하고, manifest의 `root_realpath`·모든 `{dev,ino}`를 그 환경 안에서 `stat`으로 얻는다. 사건 디렉터리는 root 밖에 별도 mount한다.

## 1. 사건 고정과 정지

사건 ID, 정규 CSV 좌표 한 개, 발견 cycle/시각, error_class/source_kind, 원 오류 로그, marker를 고정한다. `collectors-paused.json`을 유지하고 기존 drain의 `paused=true`, `drained=true`, `writers=0`, `inflight=0`, `us_campaigns=0`, `maintenance=false`를 확인한다. core, Rust/LEAN 소비자, 자동 재시작, 같은 root를 변경하는 정비·재적재·호스트 작업의 **실제 종료**를 기록한다. pause 파일 존재나 새 오프라인 프로세스의 빈 메모리 map은 종료 증명이 아니다.

실제 root·사건 경로와 승인된 mount 표를 비교한다. 사건 경로는 root 밖이며 root의 symlink/hardlink/bind alias가 아니어야 한다. CLI는 no-follow FD와 조상 inode를 검사한다. 다른 하위 디렉터리에 대한 bind mount 별칭 여부는 총괄이 확인하며 불명확하면 중단한다. 새 전역 scheduler나 외부 flock 아래 자식 CLI를 사용하지 않는다.

**복제본 리허설 전용 사건 생성**: 사건 도구 `audit-rehearsal-fixture`(브랜치 `bt-r-rehearsal-tool` 커밋 `386287c5`, 개발용 bin·출고 이미지 제외)가 `--data-root --coordinate --case-dir(새 경로) --rehearsal-root-confirm(정규 root 경로)`로 좌표 canonical을 보존·손상시키고 기존 `inspect_and_record`로 marker를 만든다. root가 임시 디렉터리 또는 `.sol-logs` 하위가 아니면 거부한다. **주의**: 일반 audit은 pause가 이미 있으면 Nonterminal이라 marker를 만들지 못하는데, 이 도구는 canonical을 먼저 손상시킨 뒤에 그 결과를 알게 된다. pause 순서는 도구가 정하지 않으므로 사건 생성 전에 순서를 정하고 손상 후 상태를 확인한다(리허설 r3에서는 pause 파일을 임시로 옮겼다가 동일 SHA로 원복했으며 이는 정해진 절차가 아니다). 운영에는 쓰지 않는다.

## 2. 보존과 manifest 고정

복원 전에 marker, WAL/coordinate descriptor/settled, canonical, 모든 참조 proof/raw, OWNER/ACTIVE/metadata root/page/payload, 정지 전 readiness/pending, 오류 원문과 서비스·이미지·빌드 revision 근거를 사건 디렉터리에 보존한다. 손상 원본과 정확한 복원 입력을 구분한다. 각 보존 파일과 디렉터리를 sync하고 실제 bytes/SHA-256을 기록한다. 유실된 원본은 `absent_originals`와 보존 완료 기록에 명시한다. 파일·manifest를 덮어쓰지 않는다. 보존 완료 전에는 사용자 해제 승인을 받지 않는다.

고정 JSON schema는 `candle-audit-release`, version `1`이다. 실행 DTO의 정확한 필드명은 `src/series_ledger_store/audit_release.rs`의 `Manifest`와 중첩 DTO를 따른다. 중복 필드·미지 필드·미지원 version을 거절한다.

| 필드 | 내용 |
|---|---|
| `schema`, `version`, `case_id`, `executor`, `approval_ref`, `approved_at` | 사건, 총괄, **이 manifest SHA를 승인한 사용자 원문** 위치/ID, 승인 시각 |
| `approval_scope` | `coordinate`, 허용 `restore_files` 목적지 배열, 정확한 `marker` 상대 경로 |
| `target` | `root_realpath`, `root`, `namespace`, `owner_lock`의 `{dev,ino}`, `owner_sha256`, decoded `installation_id` |
| `target_revision`, `execution_revision`, `tool_sha256` | 정지 전 제품 소스, 승인된 R 도구 소스, **실행 바이너리 실제 SHA** |
| `revision_evidence`, `error_log` | 사건 아래 `{path,sha256}` 기록. 서비스/이미지 revision·빌드·도구 bytes 연결과 원 오류 |
| `marker`, `marker_identity`, `marker_sha256` | 원 marker JSON 10필드 전부, `{dev,ino}`, 원본 bytes SHA |
| `case_dir_realpath`, `case_dir` | 사건 디렉터리 정규 절대 경로와 `{dev,ino}` |
| `preservation` | `{original_path,path,bytes,sha256}` 목록. 원 root 상대 경로와 사건 안 보존 경로를 구분 |
| `absent_originals` | 보존 시 유실된 정확한 root 상대 경로 목록; 부재 근거를 완료 기록에 보존 |
| `preservation_complete` | `{record:{path,sha256},completed_at,executor}`. sync·부재·mount·정지 점검도 기록 |
| `restore_files` | 아래 한 파일 DTO 목록. 승인 목적지 집합과 정확히 같아야 함 |

**보존 최소 목록**(도구가 누락 시 exit 12 `required original preservation/absence record missing`으로 하나씩 알려 준다; 미리 모두 포함한다). root 상대 `original_path` 기준: marker, 손상 canonical, 복원 입력(좋은 canonical), `collectors-paused.json`, `candle-ingestion/wal/<sha256(coordinate)>.wal`과 `.coordinate`, 현재 최종 거래의 `candle-ingestion/wal/<tx_id>.settled.json`, `series-ledger-v2/OWNER.json`·`ACTIVE.json`, ACTIVE가 가리키는 metadata root, 대상 좌표 bucket의 metadata page와 그 payload(`epochs/<epoch>/series/<h2>/<h>.json`), WAL이 참조하는 모든 `row-proofs/<id>.json`과 그 proof가 참조하는 provider raw. 유실은 `absent_originals`에 둔다.

**manifest 작성 절차**: ① 새 사건 디렉터리(root 밖)를 만든다. ② 위 목록을 `saved-N`로 복사·fsync하고 bytes/SHA-256을 `preservation`에 기록한다. ③ `revision_evidence`(이미지·빌드 revision 근거)·`error_log`(원 오류+marker)·`preservation_complete` 기록 파일을 사건 안에 쓰고 SHA를 잰다. ④ root·namespace·`OWNER.lock`·marker·사건 디렉터리의 `{dev,ino}`를 실행 환경에서 얻고 `OWNER.json`의 SHA와 `installation_id`(JSON 값 그대로)를 넣는다. ⑤ manifest를 사건 안에 새 파일로 쓰고 SHA-256을 승인 대상으로 고정한다. manifest나 보존 목록을 고치면 **새 사건 디렉터리·새 manifest SHA**로 다시 한다(덮어쓰지 않는다).

복원 파일 DTO는 `source`(사건 상대 보존 경로), `destination`(root 상대 정확한 파일), `bytes`, `sha256`, `before_sha256`(원 대상 부재이면 JSON null), `reference_proof_id`(raw이면 현재 WAL에 결속된 proof ID, 그 외 null), `affected_coordinates`다. 공유 proof/raw는 영향 좌표를 전부 기록한다. 소스는 `preservation`에 있어야 한다.

marker DTO는 `schema`, `version`, `coordinate`, `epoch`, `tx_id`, `expected_sha`, `error_class`, `source_kind`, `observed_at`, `cycle_id`다. schema=`candle-audit-quarantine`, version=1만 지원한다. 앞의 여섯 키를 실제 full Bound/epoch/거래와 대조하고 출처도 보존한다. legacy/incomplete marker는 별도 수리 판단으로 넘긴다.

총괄은 승인 원문의 진위·범위, 실제 서비스 종료, target/execution revision과 빌드 기록의 의미, 보존 시 sync 사실을 실행 직전에 확인·서명한다. CLI는 실제 파일 해시와 FD 신원·설치·거래·실행 바이너리 bytes를 대조한다. CLI는 사용자 승인을 생성하거나 서명의 진위를 검증하지 않는다. 현재 marker SHA만으로 보존본 존재를 갈음하지 않는다.

## 3. 동일 러너로 제한 복원

모든 실행은 신규 프로세스이며 기존 설치의 owner flock을 직접 획득한다. root를 새로 만들지 않는다. receipt는 같은 사건 아래 **매번 새 파일**이다. 모든 조상·파일을 no-follow로 연다. owner 충돌이면 receipt/temp/root 쓰기 없이 10이다.

```bash
series-ledger-tool audit-release \
  --data-root /absolute/canonical/data-root \
  --coordinate candle-store/us/D/EXAMPLE.csv \
  --manifest /absolute/case/manifest.json --manifest-sha256 APPROVED_SHA256 \
  --receipt-out /absolute/case/restore-1.jsonl \
  --restore-only --restore-file candle-store/us/D/EXAMPLE.csv
```

위 경로와 SHA는 예시 자리표시자다. 실제 사건의 승인된 값을 사용한다. 정확한 보존본이 없으면 복원하지 않고 marker·정지를 유지한다. canonical 기대 SHA는 현재 최종 WAL `new_sha`, proof는 WAL proof ID, raw는 인증한 현재/보존 proof의 response hash에서 확인한다. OWNER/lock, 설치/epoch, WAL, metadata 수리는 지원하지 않는다.

도구는 승인된 파일 한 개만 sibling temp에 스트리밍 복사하고 SHA/길이/권한을 확인한다. 파일 sync → 현재 대상 신원·교체 전 SHA와 root/pause/marker 재확인 → rename → 부모 sync 순서다. marker는 삭제하지 않는다. temp 이름은 `restore_prepared`에 기록된다. 실패 temp나 불확실 상태를 자동 정리·재시도로 숨기지 않는다. 각 파일에 새 실행·새 receipt가 필요하다. 복원 0은 파일 내구 반영 성공만 뜻한다.

## 4. dry-run과 apply

같은 필수 인자에서 모드 옵션을 빼면 dry-run이다. 전체 WAL/settled/Bound, canonical 실제 CSV 행·SHA·row hash, 모든 참조 proof/raw를 기존 decoder로 검증한다. 실제 행 수 0, 실패 또는 미확인은 해제 불가다. root 쓰기 없이 marker를 유지한다. receipt의 `verification_complete`, `rows_verified`, `actual_canonical_sha256`, 실제 `files`의 종류·경로·SHA·bytes와 distinct `proof_count`/`raw_count`를 확인한다.

같은 manifest SHA와 새 receipt 경로로 `--apply`를 실행한다. dry receipt를 입력으로 쓰거나 성공 cache로 재사용하지 않는다. apply도 full 검증을 처음부터 실행한다. `verified_before_unlink`를 파일·부모 sync한 뒤 marker schema/거래/원본 SHA/dev/ino, pause, owner와 증거 신원을 다시 확인하고 정확한 marker 한 개만 unlink한다. 삭제 부모 sync와 최종 receipt sync까지 같은 owner/lease를 유지한다. 일반 `candle_audit::inspect`는 marker에서 계속 Nonterminal이다. release 검증 구간에는 record/recovery/일반 writer/pending clear/새 commit이 없다.

| 종료 | 조치 |
|---|---|
| 0 | dry=full 성공·marker 유지, restore=한 파일 내구 복원·marker 유지, apply=full·unlink·부모/최종 receipt sync 성공. **사건 전체 복귀 완료 아님** |
| 2 | 인자/기존 receipt 등 준비 오류. 새 경로·정확한 인자를 확인 |
| 10 | core 또는 다른 오프라인 owner 충돌. 도구 파일 쓰기 0; 실제 실행자를 확인 |
| 11 | 검증 실패/0행/pause 부재·불명/변경 전 출력 실패. root 변경 전 거절·marker 유지 |
| 12 | 승인 SHA/root/설치/revision 증거/marker·거래 결속 불일치. unlink 전 거절 |
| 13 | rename/unlink 시작 뒤 실패·불확실. 실제 존재/내구성을 단정하지 말고 정지·미정산 유지 |

삭제 전 출력 실패는 11이다. 삭제 뒤 최종 출력 실패는 13이며 marker 불변이라고 보고하지 않는다. durable pre-unlink receipt, stderr, 실제 marker 관찰 결과를 함께 보존한다. crash/종료 코드 유실도 미정산이다. 자동 apply 재시도·자동 재개·자동 marker 재생성은 하지 않는다.

## 5. 실제 복귀 인수와 사건 종결

apply 0 뒤에도 durable pause를 유지한다. core를 정상 재기동하고 **실제 startup recovery 종료**와 global/startup admission, 대상 coordinate/epoch/tx 및 pending 사유 부재를 확인한다. 새 owner의 빈 map은 정산 증명이 아니다. `/health/ready`, `series_ledger.pending_count/pending_reasons`를 보존하되 총 pending 0을 요구하지 않는다.

대상 runtime full 완료/coverage(`is_committed` → `new_projection`), 같은 좌표 Rust warm/evaluation 직접 읽기와 LEAN historical/year 직접 소비자 결과를 보존한다. 단순 readable/CSV 존재/HTTP200만으로 갈음하지 않는다. 다른 좌표의 bytes·거래·보호와 정상 진행도 따로 확인한다. 새 관리 HTTP API를 만들지 않는다.

복제본에서는 정상 PREPARE/commit 한 번까지 인수한다. **운영에 시험 commit을 만들지 않는다.** 운영은 full receipt·대상 완료/reader·readiness를 확인하고, revision 변경이면 [배포 런북](deployment-runbook.md)의 drain → 출고 → 달력 재결속/readiness → 승인 resume 및 실제 다음 레그 진행을 따른다. 다음 commit이 아직 없으면 미확인이다. resume 누락을 완료로 보고하지 않는다.

**복제본 리허설 r3에서 미확인으로 남은 항목**(네트워크 없는 복제본에 commit을 일으키는 기존 진입점과 US 좌표 읽기 전용 진입점이 없었다): 정상 PREPARE/commit 1회, 같은 좌표 Rust warm/evaluation 직접 읽기, 대상 runtime full/coverage. readiness·pending 0·LEAN 직접 소비자 읽기만 확인했다. 이 항목은 완료로 쓰지 않으며 운영에 시험 commit을 만들어 대신하지 않는다.

재기동/recovery/reader/full 실패면 pause·정지를 유지한다. 승인 실행자인 총괄이 보존 원 marker로 재보호하거나 추가 수리할지 별도로 판단한다. 코드 rollback은 사건 파일 자동 원복이 아니다. 실패·미정산이 해소된 뒤 총괄이 resolved 시각과 근거를 기록하며 과거 감사 발견 수/checkpoint 이력을 지우지 않는다.

최종 통합은 `bash scripts/validate-all.sh --full`과 승인 운영 복제본 `--network none` 실제 기동·WF-2/readiness/pending·compose 게이트를 별도로 회수한다. 작은 R fixture는 이를 대신하지 않는다. C 활성화에는 R 정식 검수·R-1~R-3 및 실제 복제본 복귀·총괄 복제 root 리허설·외부 경보 실제 수신과 별도 권한이 모두 필요하다.

서명: Codx
