# W-R05 구현 보고 — Clippy `dead_code` 명시 허용목록 · 2026-09-21

## 1. 결과

- 기준 소스: `00773545e1bac6be7312e838c3acfff4102131a4`
- 작업 브랜치/worktree: `w-r05` / `/home/better0101/projects/mytradingdesk/.worktrees/w-r05`
- 제출 커밋: `c3090824c96abd9310658c2d2641d32899bc7d09` (`Clippy dead_code 명시 허용목록을 추가한다`)
- 변경: baseline 검사기가 `scripts/validation-warning-baseline.json`에 고정된 정적 allowlist를 읽고 `(code, file, symbol)` 정확 일치만 제외한다. allowlist 항목이 실제 진단에 없으면 stale로 exit 1이다. `file`·`symbol`의 wildcard/glob과 중복 키를 입력 오류로 거부한다.
- baseline: Clippy `warning_counts` 합계 181은 불변이다. 현재 고유 `dead_code` 52건 중 51건만 등록했다. 최신 지시대로 신규 `ExistingWrite` 1건은 등록하지 않았다.
- 제외 범위: 제품 코드 0, `#[allow]` 추가 0, baseline 수치 상향 0, wildcard/glob 0, 실행 진단에서 allowlist 자기 생성 0.
- push·main 통합·배포: 수행하지 않았다.

### 등록 수 요약

| 소유 | 등록 | 비고 |
|---|---:|---|
| W-A1 | 7 | N16 writer receipt adapter, W-A1 ④ 배선 시 해제 |
| W-N18S | 7 | LS t8451 metadata parser 배선 시 해제 |
| M2-후속 | 30 | backlog ID `M2-DC-01`; ledger 묶음 31건 중 `ExistingWrite` 1건 제외 |
| W-F4 | 2 | historical cache 계측 |
| N17 | 1 | provider finality |
| N16-D1 | 2 | provider minute cache provenance·계측 |
| US-candle-updater | 1 | 기존 minute universe guard |
| N14-C | 1 | US minute cohort manifest 생성 |
| **합계** | **51** | 고유 `dead_code` 52건 중 등록 금지 1건 제외 |

## 2. `dead_code` 52건 전수표

`ExistingWrite`를 포함한 관측 52건 전부를 적었다. 표의 “제외”는 allowlist에 등록하지 않았다는 뜻이다.

| # | 파일 | 심볼 | 소유·상태 | 목적 | 해제 조건 |
|---:|---|---|---|---|---|
| 1 | `src/n16_writer_receipt_adapter.rs` | `EXPECTED_N17_SHARED_FILE_SHA256` | W-A1·등록 | N17 receipt 공유 계약 해시 고정 | W-A1 ④ writer-authority 배선으로 진단이 사라지면 삭제 |
| 2 | `src/n16_writer_receipt_adapter.rs` | `ReceiptUnavailable` | W-A1·등록 | receipt 부재 typed failure | W-A1 ④ 배선으로 진단이 사라지면 삭제 |
| 3 | `src/n16_writer_receipt_adapter.rs` | `WriterCommitOutcome` | W-A1·등록 | commit 결과의 receipt 변환 타입 | W-A1 ④ 배선으로 진단이 사라지면 삭제 |
| 4 | `src/n16_writer_receipt_adapter.rs` | `consume_writer_receipt` | W-A1·등록 | receipt 검증·소비 진입점 | W-A1 ④ 배선으로 진단이 사라지면 삭제 |
| 5 | `src/n16_writer_receipt_adapter.rs` | `ConsumedReceipt` | W-A1·등록 | 검증을 통과한 receipt 결과 | W-A1 ④ 배선으로 진단이 사라지면 삭제 |
| 6 | `src/n16_writer_receipt_adapter.rs` | `WriterReceiptEnvelope` | W-A1·등록 | receipt와 공유 계약 버전 운반 | W-A1 ④ 배선으로 진단이 사라지면 삭제 |
| 7 | `src/n16_writer_receipt_adapter.rs` | `WriterReceipt` | W-A1·등록 | commit 내구 결과 DTO | W-A1 ④ 배선으로 진단이 사라지면 삭제 |
| 8 | `src/ls_rest.rs` | `T8451MetadataKind` | W-N18S·등록 | metadata 의미 enum | W-N18S 세션 소비자 배선으로 진단이 사라지면 삭제 |
| 9 | `src/ls_rest.rs` | `T8451MetadataState` | W-N18S·등록 | metadata 파싱 상태 | W-N18S 세션 소비자 배선으로 진단이 사라지면 삭제 |
| 10 | `src/ls_rest.rs` | `parse_t8451_metadata_field` | W-N18S·등록 | 단일 metadata typed 파싱 | W-N18S 세션 소비자 배선으로 진단이 사라지면 삭제 |
| 11 | `src/ls_rest.rs` | `parse_t8451_session_metadata` | W-N18S·등록 | 세션 metadata 묶음 검증 | W-N18S 세션 소비자 배선으로 진단이 사라지면 삭제 |
| 12 | `src/ls_rest.rs` | `valid_hhmmss` | W-N18S·등록 | metadata HHMMSS 형식 검증 | W-N18S 세션 소비자 배선으로 진단이 사라지면 삭제 |
| 13 | `src/ls_rest.rs` | `T8451MetadataField` | W-N18S·등록 | 필드 값과 파싱 상태 보존 | W-N18S 세션 소비자 배선으로 진단이 사라지면 삭제 |
| 14 | `src/ls_rest.rs` | `T8451SessionMetadata` | W-N18S·등록 | 세션 metadata typed 결과 | W-N18S 세션 소비자 배선으로 진단이 사라지면 삭제 |
| 15 | `src/candle_wal.rs` | `commit_new` | M2-후속·등록 | `M2-DC-01` 신규 canonical commit 내구 순서 | production writer 배선으로 진단이 사라지면 삭제 |
| 16 | `src/candle_wal.rs` | `migration_has_prepared_abort` | M2-후속·등록 | `M2-DC-01` migration prepared-abort 판별 | migration recovery 배선으로 진단이 사라지면 삭제 |
| 17 | `src/series_ledger_store/cleanup.rs` | `CleanupIntent` | M2-후속·등록 | `M2-DC-01` cleanup 의도 내구 상태 | cleanup 상태기 배선으로 진단이 사라지면 삭제 |
| 18 | `src/series_ledger_store/cleanup.rs` | `allowed` | M2-후속·등록 | `M2-DC-01` cleanup 전이 허용 조건 | cleanup 상태기 배선으로 진단이 사라지면 삭제 |
| 19 | `src/series_ledger_store/cleanup.rs` | `intent_path` | M2-후속·등록 | `M2-DC-01` cleanup intent 고정 경로 | cleanup 상태기 배선으로 진단이 사라지면 삭제 |
| 20 | `src/series_ledger_store/cleanup.rs` | `prepare_and_unlink` | M2-후속·등록 | `M2-DC-01` unlink 전 intent 준비 | cleanup 상태기 배선으로 진단이 사라지면 삭제 |
| 21 | `src/series_ledger_store/cleanup.rs` | `resume` | M2-후속·등록 | `M2-DC-01` 중단 cleanup 재개 | cleanup recovery 배선으로 진단이 사라지면 삭제 |
| 22 | `src/series_ledger_store/migration.rs` | `read_logical_coordinates` | M2-후속·등록 | `M2-DC-01` migration logical 좌표 읽기 | migration reader 배선으로 진단이 사라지면 삭제 |
| 23 | `src/series_ledger_store/owner.rs` | `metadata_publication, coordinate_locks, hot_projection_count` | M2-후속·등록 | `M2-DC-01` 공개 직렬화·좌표 잠금·projection 계수 | writer ownership 소비로 진단이 사라지면 삭제 |
| 24 | `src/series_ledger_store/owner.rs` | `purpose, expected_active` | M2-후속·등록 | `M2-DC-01` reconcile permit 문맥 | physical reconcile 소비로 진단이 사라지면 삭제 |
| 25 | `src/series_ledger_store/owner.rs` | `expected_active` | M2-후속·등록 | `M2-DC-01` 고정 active identity 조회 | physical reconcile 소비로 진단이 사라지면 삭제 |
| 26 | `src/series_ledger_store/owner.rs` | `handle, check_coordinate` | M2-후속·등록 | `M2-DC-01` projection handle·좌표 불변식 | hot projection writer 소비로 진단이 사라지면 삭제 |
| 27 | `src/series_ledger_store/owner.rs` | `try_new_write, coordinate_lock` | M2-후속·등록 | `M2-DC-01` write permit·좌표 잠금 | writer admission 소비로 진단이 사라지면 삭제 |
| 28 | `src/series_ledger_store/owner.rs` | `HotProjectionSlot` | M2-후속·등록 | `M2-DC-01` projection 수명·잠금 보유 | hot projection writer 생성으로 진단이 사라지면 삭제 |
| 29 | `src/series_ledger_store/owner.rs` | `NewWritePermit` | M2-후속·등록 | `M2-DC-01` 신규 write 단일 소유권 | writer admission 소비로 진단이 사라지면 삭제 |
| 30 | `src/series_ledger_store/owner.rs` | `ReconcilePhysical` | M2-후속·등록 | `M2-DC-01` physical reconcile 목적 | reconcile 경로가 variant를 생성하면 삭제 |
| 31 | `src/series_ledger_store/paths.rs` | `unlink_inode` | M2-후속·등록 | `M2-DC-01` inode fence 아래 unlink | cleanup inode fence 소비로 진단이 사라지면 삭제 |
| 32 | `src/series_ledger_store/reader.rs` | `handle` | M2-후속·등록 | `M2-DC-01` reader owner handle 제공 | reader 소비자 배선으로 진단이 사라지면 삭제 |
| 33 | `src/series_ledger_store/writer.rs` | `apply_wal_rows` | M2-후속·등록 | `M2-DC-01` WAL row canonical 적용 | recovery 배선으로 진단이 사라지면 삭제 |
| 34 | `src/series_ledger_store/writer.rs` | `envelope` | M2-후속·등록 | `M2-DC-01` commit receipt envelope 생성 | receipt writer 배선으로 진단이 사라지면 삭제 |
| 35 | `src/series_ledger_store/writer.rs` | `latest` | M2-후속·등록 | `M2-DC-01` 최신 좌표 상태 생성 | hot writer 배선으로 진단이 사라지면 삭제 |
| 36 | `src/series_ledger_store/writer.rs` | `map_projection` | M2-후속·등록 | `M2-DC-01` commit 결과 projection 변환 | hot writer 배선으로 진단이 사라지면 삭제 |
| 37 | `src/series_ledger_store/writer.rs` | `publish_new` | M2-후속·등록 | `M2-DC-01` 신규 series commit 공개 | production writer 배선으로 진단이 사라지면 삭제 |
| 38 | `src/series_ledger_store/writer.rs` | `replace_existing` | M2-후속·등록 | `M2-DC-01` 기존 series fenced 교체 | production writer 배선으로 진단이 사라지면 삭제 |
| 39 | `src/series_ledger_store/writer.rs` | `validate_entry` | M2-후속·등록 | `M2-DC-01` writer row 무결성 검사 | writer admission 소비로 진단이 사라지면 삭제 |
| 40 | `src/series_ledger_store/writer.rs` | `validate_new_identity_and_count` | M2-후속·등록 | `M2-DC-01` 신규 identity·row count 검증 | writer admission 소비로 진단이 사라지면 삭제 |
| 41 | `src/series_ledger_store/writer.rs` | `write_immutable` | M2-후속·등록 | `M2-DC-01` immutable candidate 내구 기록 | production writer 배선으로 진단이 사라지면 삭제 |
| 42 | `src/series_ledger_store/writer.rs` | `HotCommit` | M2-후속·등록 | `M2-DC-01` commit 결과·projection 묶음 | hot writer가 결과를 생성하면 삭제 |
| 43 | `src/series_ledger_store/writer.rs` | `HotWriteMetrics` | M2-후속·등록 | `M2-DC-01` hot writer 계측 | 운영 계측 소비로 진단이 사라지면 삭제 |
| 44 | `src/series_ledger_store/writer.rs` | `Latest` | M2-후속·등록 | `M2-DC-01` 최신 physical identity | hot writer가 상태를 생성하면 삭제 |
| 45 | `src/series_ledger_store/writer.rs` | `ExistingWrite` | **등록 제외·신규** | 기존 write 교체 준비 타입이나 Astra 표에서 신규 진단으로 판정 | 이번 allowlist에 넣지 않음; M2 후속이 배선·삭제하고 별도 판정 |
| 46 | `src/historical_reader.rs` | `HistoricalCacheMetrics` | W-F4·등록 | 도입 `ff51c969`, N7-F/N13 F4 historical cache 예산 계측 | W-F4 하네스·운영 계측 배선으로 진단이 사라지면 삭제 |
| 47 | `src/historical_reader.rs` | `metrics` | W-F4·등록 | 도입 `ff51c969`, N7-F/N13 F4 계측 조회 | W-F4 하네스·운영 계측 배선으로 진단이 사라지면 삭제 |
| 48 | `src/provider_finality.rs` | `Final` | N17·등록 | 도입 `ff51c969`, 공급자 정정 종료 증명용 닫힌 variant | N17 fixture가 종료를 증명하고 소비자가 생성하면 삭제 |
| 49 | `src/provider_minute_cache.rs` | `acquired_at` | N16-D1·등록 | 도입 `ff51c969`, cache 취득 시각 provenance | N16-D1 소비자가 시각을 검증·노출하면 삭제 |
| 50 | `src/provider_minute_cache.rs` | `metrics` | N16-D1·등록 | 도입 `ff51c969`, bounded cache 계측 조회 | N16-D1 운영 계측 소비로 진단이 사라지면 삭제 |
| 51 | `src/us_candle_store.rs` | `scope_minute_symbols` | US-candle-updater·등록 | 도입 `b4f000b5`, 분봉 fan-out 활성 유니버스 제한 | N14-C가 완전 대체하면 삭제, fallback 유지면 production 배선 |
| 52 | `src/us_candle_store/minute_cohort.rs` | `create` | N14-C·등록 | 도입 `ff51c969`, immutable minute cohort manifest 생성 | N14-C 관리 경로가 생성을 호출하면 삭제 |

`git log -S` 결과에서 #46~#50·#52는 `ff51c9692c8c78100730684178aa43fcf0f9696b`, #51은 최초 `b4f000b542c6bcdd98167f8d2c260440aeb7c8c1`이며 `ff51c969`에서 다시 변경됐다. 파일 헤더와 열린 계획의 소유 표를 함께 대조해 위 트랙을 정했다.

## 3. 등록하지 않은 별도 진단

- `src/series_ledger_store/writer.rs::ExistingWrite` — `dead_code` 1건. 신규 진단이라 allowlist 등록 금지.
- `src/weekend_period_queue.rs::Admission` — `clippy::large_enum_variant` 1건. W-D 소유이며 이 작업의 dead-code allowlist 대상이 아님.

두 건 때문에 최종 baseline 검사는 `actual=182 / allowed=181`, exit 1이다. 정확 일치 51건과 stale 0건은 확인됐으며, baseline 181을 올리거나 위 두 진단을 우회하지 않았다.

## 4. 검증

| 검사·명령·범위 | 처리 | 선택 수 | 결과·exit | 원로그 |
|---|---|---:|---|---|
| `CARGO_TARGET_DIR=/tmp/mtd-w-r03-target CARGO_BUILD_JOBS=4 cargo clippy --message-format=json` (`core-engine-rust`) | 새 실행 | 검사기 고유 진단 233, 그중 `dead_code` 52 | Clippy 생성 통과, exit 0 | `/tmp/w-r05-clippy-regenerate.log` (JSON `/tmp/w-r05-clippy.jsonl`) |
| `python3 scripts/check-validation-warning-baseline.py --manifest scripts/validation-warning-baseline.json --tool cargo-clippy --input /tmp/w-r05-clippy.jsonl` | 새 실행 | 고유 233 → exact 제외 51 → 판정 182 | **실패**, exit 1; `ExistingWrite` 1 + `Admission` 1만 증가 | `/tmp/w-r05-baseline.log` |
| `python3 -m pytest -q tests/architecture/validation_suite_contracts.py -k 'warning_checker_rejects_dead_code_outside_exact_allowlist or warning_checker_rejects_stale_dead_code_allowlist or warning_checker_accepts_exact_dead_code_allowlist'` | 새 실행 | 3 선택 | 3 passed, exit 0 | `/tmp/w-r05-checker-cases.log` |
| `python3 -m pytest -q tests/architecture/validation_suite_contracts.py` | 새 실행 | 10 선택 | 10 passed, exit 0 | `/tmp/w-r05-validation-suite-contracts.log` |
| `git diff --stat 00773545 HEAD`; `git diff --name-only 00773545 HEAD -- apps` | 새 실행 | 변경 4파일, 제품 0파일 | exit 0 | `/tmp/w-r05-diff-stat.log` |

모든 원로그 첫 줄은 최종 제출 SHA `c3090824c96abd9310658c2d2641d32899bc7d09`다. 검사 뒤 worktree는 clean이며, 결과 재사용 없이 최종 커밋에서 다시 실행했다.

## 5. 변경 파일

- `scripts/check-validation-warning-baseline.py`
- `scripts/clippy-dead-code-allowlist.json`
- `scripts/validation-warning-baseline.json` (`warning_counts` 181 불변, allowlist 경로만 연결)
- `tests/architecture/validation_suite_contracts.py`

`docs/jobs/**`는 커밋하지 않았고 `git add -f`를 사용하지 않았다.

## 6. W-R05-b — `ExistingWrite` 신규 `dead_code` 처분

### 판정과 변경

- 기준/제출: `c3090824c96abd9310658c2d2641d32899bc7d09` → `2e006914` (`ExistingWrite를 M2 후속 허용목록에 등록한다`). push·main 통합·배포는 수행하지 않았다.
- 판정: **복원하지 않고 M2-후속 허용목록에 등록**했다. `git diff 91c5c617..00773545 -- writer.rs`와 `git log -S ExistingWrite`에서 `ExistingWrite`는 `00773545`가 `replace_existing`의 `too_many_arguments`를 해소하려 도입한 인자 구조체다. 현재도 `publish_new`와 `apply_wal_rows` 안에서 실제로 생성되므로 사용처가 끊긴 고아 타입이 아니다.
- 소유 근거: `replace_existing`·`publish_new`·`apply_wal_rows` 자체가 모두 `M2-DC-01` production writer/recovery 배선 대기 허용 항목이다. 따라서 소유 함수와 함께 배선하거나 소유 함수를 삭제할 때 해제하도록 파일·심볼·도입 커밋·목적·해제 조건을 정확 등록했다.
- 변경 파일: `scripts/clippy-dead-code-allowlist.json`, `tests/architecture/validation_suite_contracts.py`. 검사기 계약 테스트의 고정 허용목록 수만 51→52, M2-후속 수만 30→31로 갱신했다. 제품 코드와 baseline `warning_counts`는 변경하지 않았다.

### Baseline 결과와 잔여 사유

- Clippy 고유 진단 233건 중 `dead_code` 정확 허용목록 일치가 52건이고 stale은 0건이다. 판정 대상은 `actual=181`, baseline 합계도 `allowed=181`이다.
- 잔여 증가는 `src/weekend_period_queue.rs::Admission`의 `clippy::large_enum_variant` 한 건뿐이다(`4/3`). 전체 합계가 같은 이유는 `clippy::collapsible_match`가 기존 2건에서 1건으로 감소했기 때문이며, 검사기는 코드별 증가를 허용하지 않아 baseline exit은 1이다.
- `Admission`은 W-D 소유이며 W-D-d의 `Box` 처리 대상이라 이 작업에서 수정·허용·baseline 상향하지 않았다. 따라서 기대한 “Admission 1건만 잔여” 상태는 충족했지만, baseline 게이트 자체는 이 제외 항목 때문에 통과하지 않았다.

### 검증

| 검사·명령·범위 | 처리 | 선택 수 | 결과·exit | 원로그 |
|---|---|---:|---|---|
| `CARGO_TARGET_DIR=/tmp/mtd-w-r03-target CARGO_BUILD_JOBS=4 cargo clippy --message-format=json` (`core-engine-rust`) | 새 실행 | 고유 진단 233 | 생성 통과, exit 0 | `/tmp/w-r05-b-clippy-regenerate.log` (JSON `/tmp/w-r05-b-clippy.jsonl`) |
| `python3 scripts/check-validation-warning-baseline.py --manifest scripts/validation-warning-baseline.json --tool cargo-clippy --input /tmp/w-r05-b-clippy.jsonl` | 새 실행 | 233 → exact 제외 52 → 판정 181 | **Admission 1건 잔여로 실패**, exit 1; stale 0 | `/tmp/w-r05-b-baseline.log` |
| `python3 -m pytest -q tests/architecture/validation_suite_contracts.py` | 새 실행 | 10 | 10 passed, exit 0 | `/tmp/w-r05-b-checker-tests.log` |
| `CARGO_TARGET_DIR=/tmp/mtd-w-r03-target CARGO_BUILD_JOBS=4 cargo test series_ledger_store` (`core-engine-rust`) | 새 실행 | 41 | 40 passed, 1 ignored, 0 failed, exit 0 (1,098 filtered) | `/tmp/w-r05-b-series-ledger-store.log` |
| `git diff --stat c3090824 HEAD`; `git diff --stat`; `git status --short` | 새 실행 | 커밋 범위 2파일, 작업트리 변경 0 | 10 insertions, 2 deletions; clean, exit 0 | `/tmp/w-r05-b-diff-stat.log` |

모든 `/tmp/w-r05-b-*.log`의 첫 줄은 제출 SHA `2e006914`의 전체 해시다. `docs/jobs/**`는 커밋하지 않았고 `git add -f`를 사용하지 않았다.
