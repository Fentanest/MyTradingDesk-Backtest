# W-R04 구현 보고 — 워치봇 persistence 저장 경로 성능 회귀 수리

## 제출 정보

- 기준 커밋: `00773545e1bac6be7312e838c3acfff4102131a4`
- 작업 브랜치 / worktree: `w-r04` / `.worktrees/w-r04`
- 제출 커밋: `769569d2450e9bc033ac193be4a38e9d9907956e`
- 커밋 제목: `워치봇 저장 체인 검증과 잠금 경계를 증분화한다`
- 지시서 SHA-256: `3944333cea5678294b448b6f02cf68282edd8078eefd3ae31d8f2ee6460c9d2e`
- N16 정본 SHA-256: `afba8b77a8e1ab35b80e349da69635f34abca43ff4e4015a21f48d288c3b0907`
- 변경 규모: 6개 제품 파일, 423 insertions / 68 deletions
- `.env`는 읽거나 수정하지 않았다. push, main 통합, 배포도 수행하지 않았다.

## 변경 내용

### 증분 검증

- `WatchBotWorkspaceFile`에 직렬화되지 않는 내부 `WorkspacePersistenceHead`를 두어 마지막 확정 raw JSON, raw/typed SHA-256, durable delta 레코드 수를 기억한다. 디스크 JSON 스키마는 바뀌지 않는다.
- 최초 append, 재시작, 또는 캐시 무효화 시에는 기존처럼 전체 reachable chain을 replay하여 raw projection과 typed workspace의 일치를 확인한다.
- 이후 append에서는 이전 확정 head와 현재 typed 상태를 O(1)로 확인하고 새 operation만 raw head에 적용한다. fsync 이후에는 새 delta 레코드 하나만 재읽어 확인하며, 매 저장 전·후 전체 replay를 제거했다.
- 외부/롤링 writer가 delta를 추가하면 durable 레코드 수 불일치로 캐시를 폐기하고 전체 chain을 한 번 재검증한다. 이 경로를 unknown-only 외부 delta 표본으로 검증하여 미래 필드가 유실되지 않음을 확인했다.
- compaction은 raw checkpoint 게시, fsync, base 전체 readback 검증을 그대로 유지한다. CAS 실패·손상·I/O 실패의 fail-closed 및 복구 계약도 유지한다.

### 잠금 분리

- workspace 경로별 async commit lock으로 같은 workspace의 durable commit을 직렬화한다.
- 고빈도 runtime event 저장은 manager 잠금 아래서 candidate와 durable snapshot만 만든 뒤 manager 잠금을 풀고 직렬화·append·fsync를 수행한다. 완료 후 다시 잠가 현재 상태가 snapshot과 같을 때만 결과를 publish한다.
- 동시 변경이나 저장 실패 시 기존 durable 상태를 복원하고 retryable 오류로 닫는다. reader는 I/O 동안 이전 durable 상태를 계속 읽는다.
- 일반 동기 저장 경로는 commit lock 경합을 `try_lock`으로 감지하고 durable snapshot을 복원한다.

변경 파일:

- `apps/open-trading-api/core-engine-rust/src/watch_bot.rs`
- `apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs`
- `apps/open-trading-api/core-engine-rust/src/watch_bot/event_runtime.rs`
- `apps/open-trading-api/core-engine-rust/src/watch_bot/model.rs`
- `apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs`
- `apps/open-trading-api/core-engine-rust/src/watch_bot/workspace.rs`

## 계측

| 항목 | 수정 전 / 비교 경로 | 수정 후 | 판정 |
|---|---:|---:|---|
| 2,160회 저장 장기 테스트 | 기준 SHA에서 총 180.00초 제한에 미완주(exit 124). 새 target 컴파일 1분 51초 후에도 약 69초 동안 테스트 미완료. 지시서 관찰값은 15분 이상 미종료 | 테스트 31.11초, 전체 명령 31.29초, exit 0 | 목표 5분 이내 충족 |
| 체인 길이 360에서 저장 1회 | full pre-replay + append + full post-readback인 legacy-equivalent 1,609,811µs | 증분 append 11,850µs | 135.8배, 99.26% 감소 |
| runtime event 저장 중 manager 잠금 | 구 코드에서는 위 저장 전체가 manager guard 범위였다. 따라서 같은 체인 표본의 저장 1,609,811µs가 잠금 보유 비용의 대응값이며, 별도 구 코드 lock probe는 없음 | durable commit을 의도적으로 막은 동안 manager 잠금 획득 23µs | 직렬화·fsync가 manager 잠금 밖임을 직접 확인 |

- 수정 전 장기 로그: `/tmp/w-r04-long-before.log`
- 수정 후 장기 로그: `/tmp/w-r04-long-final.log`
- 저장 1회 비교 로그: `/tmp/w-r04-single-save-final.log`
- 잠금 및 UTC 로그: `/tmp/w-r04-lock-utc-final.log`
- 모든 원로그 첫 줄은 해당 검사 대상 SHA다.

시각 필드는 잠금 회귀 테스트가 실제 reload 결과의 `event_at == "2026-09-21T00:00:00Z"`, `received_at == "2026-09-21T00:00:00.001Z"`를 확인했다. 둘 다 UTC `Z` 표기다.

## 검증 결과

모든 Rust 명령은 `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4`와 `--locked`를 사용했다.

| 검사 | 명령 요약 | 선택 수 | exit | 원로그 |
|---|---|---:|---:|---|
| 장기 성장·동일 replay | `cargo test --locked watch_bot::persistence::tests::workspace_six_hours_growth_is_bounded_and_replays_identically -- --exact --nocapture` | 1 | 0 | `/tmp/w-r04-long-final.log` |
| 저장 1회 지연 | `cargo test --locked watch_bot::persistence::tests::workspace_single_save_latency_probe_compares_full_and_incremental_validation -- --exact --nocapture` | 1 | 0 | `/tmp/w-r04-single-save-final.log` |
| 잠금 분리·UTC reload | `cargo test --locked watch_bot::cycle::tests::runtime_event_persistence_does_not_hold_manager_lock_during_commit_wait -- --exact --nocapture` | 1 | 0 | `/tmp/w-r04-lock-utc-final.log` |
| persistence 전체 | `cargo test --locked watch_bot::persistence::tests -- --nocapture` | 31 | 0 | `/tmp/w-r04-persistence-suite-final.log` |
| cycle 전체 | `cargo test --locked watch_bot::cycle::tests -- --nocapture` | 18 | 0 | `/tmp/w-r04-cycle-suite-final.log` |
| N16-C1 필터 | `cargo test --locked c1_ -- --nocapture` | 25 | 0 | `/tmp/w-r04-c1-suite-final.log` |
| strategy observation | `cargo test --locked strategy::observation::tests -- --nocapture` | 2 | 0 | `/tmp/w-r04-strategy-observation-final.log` |
| observation inputs | `cargo test --locked watch_bot::observation_inputs::tests -- --nocapture` | 3 | 0 | `/tmp/w-r04-observation-inputs-final.log` |
| 전체 게이트 1차 | `bash scripts/validate-all.sh --full` | 시작 전 중단 | 2 | `/tmp/w-r04-validate-all-full.log` |
| 전체 게이트, 공유 검증 Python 명시 | `MTD_TEST_PYTHON=/home/better0101/projects/mytradingdesk/.venv-tests/bin/python bash scripts/validate-all.sh --full` | repository contracts 274 | 1 | `/tmp/w-r04-validate-all-full-with-python.log` |

- persistence 31건에는 2,160회 장기 성장, unknown 필드 보존, CAS/손상/복구/compaction, 128MiB recovery child가 포함되며 전부 통과했다. 자식 프로세스 1건은 별도 `running 1 test`로 표시되지만 상위 선택 수 31건에 포함되는 내부 실행이라 중복 합산하지 않았다.
- 전체 게이트 1차는 worktree의 `.venv-tests/bin/python` 부재로 검사 전 종료됐다. 공유 검증 Python을 명시한 재실행은 repository contracts에서 270 passed / 4 failed 후 중단됐다.
- 실패 4건은 `.env` 부재로 인한 compose check 1건과 LS 배포 소유자 allowlist 3건이다. 모두 이번 6개 `watch_bot` 변경 파일 밖이며 발생 시점은 이번 작업에서 독립 기준 재현하지 못했다. `.env`를 읽거나 복사하지 말라는 지시 때문에 compose 실패를 우회하지 않았다.
- Rust 검사에서 기존 위치의 unused/dead-code 경고 7건이 관찰됐다. 선택 검사는 모두 exit 0이다.
- 잘못된 짧은 `--exact` 필터로 0건이 선택된 탐색 로그와 작업 디렉터리 오류/중간 컴파일 오류 로그는 판정 근거에서 제외했다.
- `git show --check 769569d2450e9bc033ac193be4a38e9d9907956e` 통과, 제출 worktree clean을 확인했다.

## 미확인·이월

- 전체 게이트는 위 repository contract 4건 때문에 Rust 전체, Go, TypeScript, Playwright 단계까지 도달하지 못했다.
- 수정 전 코드에 lock probe를 주입하지 않았으므로 수정 전 manager 잠금 보유 시간은 구 코드 범위와 legacy-equivalent 저장 계측을 결합한 대응값이다.
- 실운영 데이터, 실주문, 배포 환경에서는 실행하지 않았다.
- push, main 통합, 배포는 수행하지 않았다.

CHANGELOG 서명: Codx

## W-R04-b — 검수 차단 2건 및 검사기 절대경로 결함 수리

### 제출 정보

- 기준 커밋: `769569d2450e9bc033ac193be4a38e9d9907956e`
- 제품 커밋: `cfe2a945d459f68c04b876e77d4f054cc9957f4e` (`워치봇 저장 해시 체인과 취소 안전성을 보강한다`)
- 검사기 커밋: `2f2a0fe52afe2ef87ab797966e64319767452425` (`LS 검사기의 worktree 상대경로 판정을 바로잡는다`)
- 작업 브랜치 / worktree: `w-r04` / `/home/better0101/projects/mytradingdesk/.worktrees/w-r04`
- 변경 파일: 제품 4개(`watch_bot.rs`, `watch_bot/cycle.rs`, `watch_bot/model.rs`, `watch_bot/persistence.rs`)와 검사기 1개(`tests/architecture/ls_coordinator_contracts.py`)
- `docs/jobs/**`는 커밋하지 않았고 `git add -f`, push, main 통합, 배포를 수행하지 않았다. `.env`는 읽거나 수정하지 않았다.

### 설계 및 계약 보존

- delta schema 2 레코드에 `prev_chain_sha256`·`record_sha256`을 추가하고 process-local `WorkspacePersistenceHead`에 `chain_sha256`을 추가했다. base의 실제 파일 bytes SHA-256을 루트로 삼고, 각 레코드는 `record_sha256` 필드를 비운 canonical bytes 전체와 이전 chain을 포함한 레코드 bytes를 해시한다. final bytes의 canonical 일치도 검사한다.
- 매 append 전 base와 모든 delta 파일 bytes를 다시 읽어 레코드 hash·이전 chain·파일명/본문·단일 도달 경로·cached head를 검증한다. operation은 replay하지 않는다. append/fsync 뒤에도 전체 byte chain을 다시 확인해 외부 writer가 만든 동시 fork를 fail-closed로 닫는다.
- 최초 load와 compaction 직전에는 전체 operation replay와 byte-chain 검증을 모두 수행한다. schema 1 구 journal은 최초 load에서 전체 replay한 뒤 checkpoint로 접고, unknown raw 필드는 typed operation을 raw JSON에 적용하는 기존 경로로 보존한다. typed CAS·write/fsync/readback·복구 실패 시 publish 금지 계약을 유지했다.
- runtime-event 저장→manager 게시를 per-workspace commit guard를 소유한 detached completion task로 묶었다. 호출 task가 저장 직후 abort돼도 내부 task가 정확한 candidate 게시까지 끝낸다. durable snapshot과 현재 snapshot의 JSON 직렬화는 manager 잠금 밖에서 수행하고, 재잠금 뒤 revision/head token을 다시 확인한다.
- LS 검사기의 제외 판정은 절대 `Path.parts`가 아니라 `path.relative_to(ROOT).parts`에 적용한다. exact allowlist assertion은 유지되어 후보 0건이면 여전히 실패한다.

### 반례 및 취소 회귀

- 중간 delta operation bytes 손상, 다른 delta bytes로 교체, `prev_chain_sha256` 순서 변경, 동일 파일 수의 외부 branch 교체는 cached head가 있어도 다음 append 전에 모두 거부됐다.
- compaction 반례는 손상 operation 뒤의 record hash와 chain을 다시 계산하고 cached chain까지 맞춘 표본이다. byte chain만으로는 유효해 보이는 이 표본을 compaction 직전 전체 replay가 거부했고 base는 게시 전 bytes 그대로 남았다.
- 저장 완료 직후 publish gate에서 호출 task를 abort한 표본은 detached task가 memory publish를 완료했다. reload 결과 memory=disk였고 이어진 두 번째 저장도 성공했다.

### 계측

| 항목 | W-R04 기준/이전 보고 | W-R04-b 최종 | 판정 |
|---|---:|---:|---|
| 2,160회 장기 저장 | `769569d2`에서 31.11초 | 176.89초(real), exit 0 | byte 전수 검증 비용이 늘었으나 5분 목표 충족 |
| chain 360 저장 1회 | W-R04 증분 tail 11,850µs; 구 full replay 1,609,811µs | byte-chain 131,528µs; 같은 후보 full replay 2,086,143µs | W-R04-b byte-chain은 같은 후보 full replay 대비 15.9배 빠름 |
| manager 잠금 | 이전 23µs는 commit lock 대기 중 획득 시간으로 fsync 계측이 아니었음 | delta fsync test gate에서 직접 획득 26µs | 이전 문구 철회, fsync 구간에서 manager mutex 미보유 확인 |
| persistence 전체 | W-R04 31건 | 36건, 234.95초(real) | 신규 반례 5건 포함, 5분 이내 |

장기 표본은 `cycles=2160`, `peak_delta_bytes=197640`, `peak_files=360`, `total_written=1298349`였다. 저장 1회와 lock 수치는 단독 최종 실행 값이다.

### 검증 결과

모든 Rust 명령은 `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4`와 `--locked`를 사용했다. 모든 원로그 첫 줄은 검사 대상 SHA다.

| 검사·명령 요약 | 선택 수 | exit | 원로그 |
|---|---:|---:|---|
| `cargo test --locked watch_bot::persistence::tests -- --nocapture` | 36 | 0 | `/tmp/w-r04-b-persistence.log` |
| `cargo test --locked watch_bot::cycle::tests -- --nocapture` | 19 | 0 | `/tmp/w-r04-b-cycle.log` |
| `cargo test --locked c1_ -- --nocapture` | 25 | 0 | `/tmp/w-r04-b-c1.log` |
| `cargo test --locked strategy::observation::tests` + `watch_bot::observation_inputs::tests` | 2+3 | 0+0 | `/tmp/w-r04-b-c1-supplemental.log` |
| cached-head 반례 필터 4건 + compaction replay exact 1건 | 4+1 | 0+0 | `/tmp/w-r04-b-counterexamples.log` |
| `workspace_six_hours_growth_is_bounded_and_replays_identically --exact` | 1 | 0 | `/tmp/w-r04-b-long.log` |
| `workspace_single_save_latency_probe_compares_full_replay_and_byte_chain --exact` | 1 | 0 | `/tmp/w-r04-b-single-save.log` |
| `runtime_event_persistence_does_not_hold_manager_lock_during_delta_fsync --exact` | 1 | 0 | `/tmp/w-r04-b-lock-fsync.log` |
| `runtime_event_abort_after_save_still_publishes_and_next_save_succeeds --exact` | 1 | 0 | `/tmp/w-r04-b-abort.log` |
| LS allowlist 3검사, worktree | 3 | 0 | `/tmp/w-r04-b-ls-worktree.log` |
| LS allowlist 3검사, 주 작업 공간 read-only | 3 | 0 | `/tmp/w-r04-b-ls-main.log` |
| LS 의도적 0건 선택 경계 | 0 | 5(기대값) | `/tmp/w-r04-b-ls-zero-selection.log` |

Rust 전체에서 기존 위치의 unused/dead-code 경고 7건이 반복 관찰됐으나 선택 검사는 모두 통과했다. `bash scripts/validate-all.sh --full`은 `.env`를 읽지 말라는 최신 지시와 기존 W-R04의 compose gate 실패 근거 때문에 재실행하지 않았으며, 이번 지시의 필수 범위는 위 표에서 모두 새로 실행했다.

### 미확인·이월

- 실운영 데이터, 실제 다중 프로세스 writer, 실주문, 배포 환경에서는 실행하지 않았다. 외부 writer 반례는 독립 writer가 같은 파일 수로 branch를 교체한 디스크 상태를 합성해 검증했다.
- push, main 통합, 배포는 금지 범위라 수행하지 않았다.

CHANGELOG 서명: Codx

<!-- W-R04-c 절: Sol이 worktree 사본에 작성한 내용을 Claude가 본체 보고서로 이관(2026-09-21) -->
## W-R04-c — 중지 API와 detached 게시 경합 수리

- 기준: `2f2a0fe52afe2ef87ab797966e64319767452425`, 브랜치 `w-r04`.
- 제출 커밋: `d8d95c96db25e39334fd11cae04086ee45b18dc7`. 변경 파일은 `watch_bot/cycle.rs`, `watch_bot/manager_api.rs`, `watch_bot/persistence.rs` 3개다. docs/jobs 원문·보고서는 커밋에서 제외했다.
- 지정 companion result 명령은 exit 1, `No job found for task-mua2nejk-2nmvwv`를 반환했다. 대신 본체의 `docs/jobs/todo/w-r04-astra-review-b-20260921.md`(Claude가 원문 그대로 보관한 사본), W-R04-c 지시서 및 실제 코드를 대조했다. 열린 W-R03/W-R05/통합 지시와 작업 범위 충돌은 확인되지 않았다.
- 경로 지시 해석: 본체 보고서 경로에 쓰라는 요구와 최종 action_safety의 worktree 밖 수정 금지가 충돌한다. 후자를 우선해 기존 보고서를 이 worktree의 같은 상대경로에 그대로 복사하고 본 절만 덧붙였다. 본체 파일은 수정하지 않았다. 통합 담당에게 이 절의 이관을 인계한다.

### 구현·계약

- `stop_job_task_first()`는 기존 durable stop-intent를 먼저 기록하고 실제 호출 task를 abort한 다음, manager mutex 밖에서 per-workspace commit guard를 기다린다. detached 게시가 완료된 최신 snapshot을 읽고 locked 저장 함수로 비활성 상태를 저장한다. 이 경로는 try-lock busy를 반환하지 않으므로 일시적 경합을 영구 불가용 상태로 올리지 않는다.
- 게시 중 메모리 변경·workspace 불가용·게시 비교 실패가 발생하면 detached task가 commit guard를 유지한 채 디스크 full replay와 byte-chain 검증을 수행한다. 디스크 head를 가진 workspace를 즉시 메모리에 반영하고 복구 사유를 오류로 반환한다. 따라서 다음 저장 전에 낡은 typed precondition이 제거된다. 정상 게시 경로에는 full replay를 추가하지 않았다.
- 복구 성공은 기존의 영구 불가용 gate를 지우지 않는다. 복구 자체가 실패하면 오류 원인을 남기고 다음 저장을 불가용 상태로 차단한다. 해시 체인 형식·검증, unknown raw 필드 보존, stop-intent 보호, N16-C1 관측 소비 계약은 변경하지 않았다.
- 신규 회귀 5건: saved/release 창에서 실제 중지 API 호출(등록된 caller abort 포함), 게시 전 일반 저장 busy→복원→재시도, 메모리 변경 후 replay→다음 저장, 불가용 상태에서도 memory/disk 재조정 및 기존 gate 보존, 디스크 손상 시 replay 실패·다음 저장 차단. 두 필수 경합 사례는 모두 memory=disk 및 다음 저장 성공을 확인한다.

### 26µs 정정

W-R04-b 계측 표의 “delta fsync test gate에서 직접 획득 26µs / fsync 구간에서 manager mutex 미보유 확인”을 다음으로 정정한다.

> 26µs는 실제 `sync_all()` 실행 중 mutex 보유 시간이 아니라, **fsync 직전 테스트 gate에서 manager mutex를 획득하는 데 걸린 시간**이다. 실제 fsync 실행 중 잠금 보유 시간은 직접 계측하지 않았다. 저장 closure가 manager mutex를 보유하지 않는다는 코드 근거는 유지한다.

근거: 이전 원로그 `/tmp/w-r04-b-lock-fsync.log:78`의 수치 26, 검수 사본의 “26µs 표현” 지적, 현재 `persistence.rs:1444`의 `pause_workspace_delta_fsync_for_test` 다음 줄 `temp.sync_all()`, `cycle.rs`의 spawn_blocking 저장 closure 및 lock probe. 오해를 줄이도록 출력 항목 이름을 `manager_lock_wait_at_pre_fsync_gate_us`로 정정했다. 이번 cycle 전체 검사에서 같은 pre-fsync gate probe는 8µs였으며(`/tmp/w-r04-c-cycle.log:93`), 역시 실제 fsync 실행 중 계측으로 해석하지 않는다. 이전 절은 이력 보존을 위해 원문 그대로 두며 이 정정이 우선한다.

### 실제 실행 검사

모든 Rust 검사는 worktree의 `apps/open-trading-api/core-engine-rust`에서 실행했다. W-R04-b와 동일한 target 디렉터리 및 build jobs를 재사용했다. 검사 중 제품 소스는 고정했다. 최종 커밋 전 실행이므로 원로그에 실행 당시 HEAD와 diff SHA-256을 보존하고, 커밋 후 3개 파일의 SHA-256 및 git blob 일치를 확인해 대상 SHA를 확정했다. 첫 중간 회귀 검사는 별도 diff로 표시하며 최종 후보 증거와 혼동하지 않는다. 로그 첫 줄에는 명령 전문·대상 SHA·선택 건수·최종 exit code·경과 시간이 있다.

| 검사명 | 명령 | 대상 SHA | 선택 건수 | exit code | 로그 경로 |
|---|---|---|---:|---:|---|
| regression-initial | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo test --locked publication_race_ -- --nocapture` | 2f2a0fe52afe2ef87ab797966e64319767452425 + 중간 diff `3c65b733…` | 5 | 0 | `/tmp/w-r04-c-regression-initial.log` |
| regression-final-candidate | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo test --locked publication_race_ -- --nocapture` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 5 | 0 | `/tmp/w-r04-c-regression-final-candidate.log` |
| build | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo build --locked --bin core-engine-rust` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 1 build | 0 | `/tmp/w-r04-c-build.log` |
| cycle | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo test --locked watch_bot::cycle::tests -- --nocapture` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 24 | 0 | `/tmp/w-r04-c-cycle.log` |
| stop-safety | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo test --locked watch_bot::manager_api::runtime_safety_tests -- --nocapture` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 7 | 0 | `/tmp/w-r04-c-stop-safety.log` |
| c1 | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo test --locked c1_ -- --nocapture` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 25 | 0 | `/tmp/w-r04-c-c1.log` |
| strategy-observation | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo test --locked strategy::observation::tests -- --nocapture` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 2 | 0 | `/tmp/w-r04-c-strategy-observation.log` |
| observation-inputs | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo test --locked watch_bot::observation_inputs::tests -- --nocapture` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 3 | 0 | `/tmp/w-r04-c-observation-inputs.log` |
| persistence | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo test --locked watch_bot::persistence::tests -- --nocapture` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 36 | 0 | `/tmp/w-r04-c-persistence.log` |
| long | `CARGO_TARGET_DIR=/tmp/mtd-w-r04-target CARGO_BUILD_JOBS=4 cargo test --locked watch_bot::persistence::tests::workspace_six_hours_growth_is_bounded_and_replays_identically -- --exact --nocapture` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 1 | 0 | `/tmp/w-r04-c-long.log` |
| commit-check | `git show --check --format=fuller d8d95c96db25e39334fd11cae04086ee45b18dc7` | d8d95c96db25e39334fd11cae04086ee45b18dc7 | 1 commit / 3 files | 0 | `/tmp/w-r04-c-commit-check.log` |

- persistence 36건 전체 통과: 기존 byte-chain 손상·교체·순서·branch·compaction 반례와 128MiB recovery child를 포함한다. 하위 child 실행은 상위 36건에 중복 합산하지 않았다.
- cycle 24건 전체 통과: 기존 19건과 신규 5건을 포함한다. C1 25건 및 소비자 2+3건 전체 통과. 중지 안전성 7건은 stop-intent 생성 실패·workspace 쓰기 실패·재시작 보호를 포함한다.
- 장기 검사: 단독 2,160회 **171.88초(테스트), 172.067초(전체 명령)**, exit 0. W-R04-b 176.89초(real)와 같은 기본 입력·비최적화 빌드로 실행했다. 단독 real 176.89→172.067초로 이 표본에서 성능 회귀는 관찰되지 않았고 5분 목표를 충족했다. 전체 persistence 스위트 시간은 236.239초다. 선택 축소·skip·ignore 추가·허용오차 변경은 없다.
- 일반 바이너리 build 52개, test build 7개의 unused/dead-code 계열 경고가 출력됐다. 검사 실패는 없었다. 경고 정리는 이번 범위에 포함하지 않았다.

### 미확인·인계

- 전체 통합 게이트 `bash scripts/validate-all.sh --full`은 이번 실행 대상에 포함하지 않았다. `.env` 접근 및 운영 데이터 스캔 경로가 최신 금지 조건과 충돌하며, 통합 후보 전체 판정은 별도 통합 담당 단계로 이월한다. 이번 필수 검사만 통과로 보고한다.
- 실제 fsync 구간의 mutex 보유 시간, release 성능·운영 저장 빈도, 실운영 데이터·다중 프로세스 writer의 모든 interleaving, runtime/process 종료·panic 주입은 확인하지 않았다.
- 운영 Redis 6379·운영 데이터·실주문에 접근하지 않았고 `.env`를 열람/수정/출력하지 않았다. push·main 통합·배포는 수행하지 않았다.
- 본체 보고서에는 아직 본 절이 반영되지 않았다. 위 경로 충돌 해석에 따라 이 worktree 보고서에서 이관해야 한다.

서명: Codx
