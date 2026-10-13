# W-R04-b Astra 검수 결과 사본 (task-mua2nejk-2nmvwv, gpt-6-astra, 2026-09-21) — Astra 세션이 read-only라 Claude가 원문 그대로 보관

차단 1건

대상은 `769569d2..2f2a0fe5`입니다. 제품·검사기 커밋 분리와 깨끗한 worktree를 확인했습니다. **해시 체인 보강은 확인됐지만, 실제 중지 API와 detached 게시의 경합 때문에 취소 안전성 차단은 해소되지 않았습니다.**

**차단**

1. **중지 요청이 detached 게시를 막아 memory/disk 불일치를 남길 수 있습니다.** W-R04 취소 문제의 미해소 경로입니다.

   실제 코드상 다음 순서가 가능합니다.

   - detached task가 commit guard를 보유하고 저장을 완료합니다. [cycle.rs:592](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:592)
   - `stop_job_task_first()`가 호출 task를 abort하고, 게시 전 snapshot으로 비활성 상태 저장을 시도합니다. [manager_api.rs:1107](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/manager_api.rs:1107)
   - commit guard 경합으로 `try_lock_owned()`가 실패합니다. snapshot은 복원되지만, 중지 API는 이 일시적 `busy`를 workspace 불가용 상태로 기록합니다. [persistence.rs:1456](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:1456), [manager_api.rs:1157](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/manager_api.rs:1157)
   - detached task도 `available_workspace_mut()`에서 거절되어 candidate를 게시하지 못합니다. 디스크 재조정은 없습니다. 이후 일반 저장도 불가용 판정으로 차단됩니다. [cycle.rs:642](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:642), [workspace.rs:476](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/workspace.rs:476)

   **코드 경로로 확정했으며 실행 재현으로 표기하지 않습니다.** stop-intent가 재시작 자동 기동을 막는 보호는 남지만, 요구한 “abort 후 memory=disk·다음 저장 성공”은 충족하지 못합니다.

   현재 abort 테스트는 manager mutex 대기가 아닌 `Notify` gate에서 단순 `abort()`를 호출하고, **게시 완료를 기다린 뒤** 두 번째 저장을 시작합니다. 실제 중지 API와 게시 전 다음 저장 경합을 검사하지 않습니다. [cycle.rs:1216](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:1216), [cycle.rs:1244](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:1244)

   Sol 후속: manager mutex를 잡지 않은 상태에서 진행 중 commit·게시와 중지 저장의 순서를 조정하고, 실제 중지 API를 호출하는 회귀 검사를 추가해야 합니다. 저장 후 게시 실패에 대한 reconcile도 확인해야 합니다.

**비차단**

- **캐시 확보 뒤의 손상 검출은 보강됐습니다.** 매 append의 `confirmed_workspace_head()`가 전체 byte-chain 검증을 먼저 호출합니다. 레코드 canonical bytes·digest·이전 chain·파일명·fork·도달성을 확인한 뒤 cached head와 대조합니다. [persistence.rs:143](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:143), [persistence.rs:200](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:200), [persistence.rs:1172](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:1172)

  신규 반례는 head를 유지한 채 append하므로 손상 뒤 전체 replay로 우회하는 검사는 아닙니다. 동일 파일 수 교체는 cached-chain 불일치로 거절됩니다. compaction 반례는 chain과 cached digest까지 맞춘 뒤 logical replay 실패를 유도합니다. [persistence.rs:2328](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:2328), [persistence.rs:3403](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:3403), [persistence.rs:3467](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:3467)

- **최초 load·compaction의 검증은 게시 전입니다.** schema 1은 full replay로 읽고 startup checkpoint로 전환합니다. schema 혼합은 거절합니다. [persistence.rs:950](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:950), [persistence.rs:1362](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:1362), [persistence.rs:1707](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:1707)

- **일반 runtime-event끼리는 게시 순서가 보호됩니다.** 다음 호출은 commit guard 획득 후 snapshot을 다시 읽습니다. 비교 직렬화도 manager mutex 밖으로 이동했습니다. 다만 다른 동기 저장은 기다리지 않고 `busy`를 반환하며, 위 중지 경로가 이를 잘못 처리합니다. [cycle.rs:554](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:554), [cycle.rs:583](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:583), [cycle.rs:637](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:637)

- **LS 검사기 변경은 기존 탐색·허용목록 계약을 유지합니다.** repo-wide 재귀 탐색과 명시적 집합 비교는 그대로이고, 제외 판정만 저장소 상대경로로 바뀌었습니다. wildcard 예외 추가는 없습니다. [ls_coordinator_contracts.py:15](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/tests/architecture/ls_coordinator_contracts.py:15), [동일 파일:151](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/tests/architecture/ls_coordinator_contracts.py:151), [동일 파일:254](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/tests/architecture/ls_coordinator_contracts.py:254)

  독립 실행 결과:

  | 검사 | 결과 |
  |---|---|
  | worktree LS 3검사 | 3 passed, 8 deselected, exit 0 |
  | 후보 검사기를 메모리에서 로드하고 `ROOT`를 주 작업 공간으로 지정 | 같은 3검사 통과, exit 0 |
  | `Path.rglob()` 결과를 메모리에서 비운 반례 | 3검사 모두 거절, 검증 스크립트 exit 0 |
  | 허용목록 밖 신규 실행 경로를 메모리에서 추가 | 3검사 모두 거절, 검증 스크립트 exit 0 |
  | 의도적 `-k w_r04_astra_intentional_zero_selection` | 11 deselected, **exit 5: 기대값** |
  | `git diff --check 769569d2..2f2a0fe5` | exit 0 |

  pytest 명령은 `PYTHONDONTWRITEBYTECODE=1 PYTEST_DISABLE_PLUGIN_AUTOLOAD=1 python3 -B -m pytest -s -p no:cacheprovider tests/architecture/ls_coordinator_contracts.py -q -k '<해당 선택식>'`입니다. 새 로그 파일은 쓰기 제한으로 생성하지 못했으며 실행 출력은 이 대화의 도구 기록에 있습니다.

- **제출 검사 결과를 재사용했습니다.** 원로그 첫 줄 SHA는 후보와 일치하고, main LS 로그만 명시대로 `91c5c617`입니다. persistence 36건, cycle 19건, C1 25건, 보충 2+3건의 성공 출력을 확인했습니다. exit 0은 Sol 보고값이며, 이번에 Rust 검사를 다시 실행한 것은 아닙니다. [persistence 로그:130](/tmp/w-r04-b-persistence.log:130), [cycle 로그:99](/tmp/w-r04-b-cycle.log:99), [C1 로그:107](/tmp/w-r04-b-c1.log:107), [보고서:129](/home/better0101/projects/mytradingdesk/docs/jobs/todo/w-r04-implementation-report-20260921.md:129)

**권고**

- **성능 개선 여지는 있으나 별도 차단으로 올리지 않습니다.** 2,160회는 176.89초로 목표 5분 이내입니다. 저장 131.528ms는 구 full-replay 대응 계측 1,609.811ms보다 약 **12.2배 빠릅니다**. 다만 1.6초는 실제 이전 main의 직접 측정이 아니라 `769569d2`의 `legacy_equivalent` 계측입니다. [장기 로그:79](/tmp/w-r04-b-long.log:79), [단일 저장 로그:78](/tmp/w-r04-b-single-save.log:78), [이전 보고서:45](/home/better0101/projects/mytradingdesk/docs/jobs/todo/w-r04-implementation-report-20260921.md:45)

  장기 표본 최대 규모는 `23,715 + 197,640 = 221,355 bytes`입니다. 이 규모를 저장 전후 두 번 읽는다고 근사하면 `442,710 bytes / 0.131528s ≈ 3.37 MB/s`입니다. 독립 Python/OpenSSL SHA 대조는 같은 크기에서 약 1,399MB/s였지만, **Rust 비최적화 빌드의 정확한 비용 분해를 대신하지는 않습니다**.

  코드에는 레코드별 파싱·canonical 재직렬화·clone 후 재직렬화, 저장 전후 전체 파일 재open, base의 논리 해시와 bytes 해시가 있습니다. 따라서 131.5ms 전부를 byte 전수 해시의 필연적 비용이라고 설명하면 부정확합니다. [persistence.rs:130](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:130), [persistence.rs:201](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:201), [persistence.rs:1429](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:1429)

  runtime-event 저장은 manager mutex 밖이지만 일반 상태 저장은 여전히 mutex 안에서 동기 실행됩니다. 저장당 지연이 사용자 요청 대기와 다른 잡에 영향을 줄 수 있습니다. 운영 저장 빈도·release 빌드 계측을 권고합니다. [cycle.rs:731](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:731)

- **26µs 표현은 더 정확히 고쳐야 합니다.** 실제 `sync_all()` 실행 중 보유 시간을 잰 것이 아니라, **직전 test gate에서 manager mutex를 얻는 데 걸린 시간**입니다. 해당 저장 closure가 mutex를 보유하지 않는다는 코드 근거는 유효합니다. [persistence.rs:1413](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:1413), [cycle.rs:1166](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:1166), [계측 로그:78](/tmp/w-r04-b-lock-fsync.log:78)

**미확인**

- 실제 동시 외부 writer 실행은 없습니다. 같은 파일 수 branch 테스트는 append 전에 교체된 상태를 합성합니다. 다중 프로세스의 모든 interleaving까지 통과했다고 판정하지 않습니다. [persistence.rs:3442](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/persistence.rs:3442)
- detached task의 프로세스 종료·runtime 종료·panic 주입 검사는 없습니다. 일반 호출자 abort와 달리 완료가 보장되지 않으며, 저장 후 게시 오류에는 reconcile이 없습니다. 재시작은 디스크 replay 경로를 거칩니다. [cycle.rs:605](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:605), [cycle.rs:640](/home/better0101/projects/mytradingdesk/.worktrees/w-r04/apps/open-trading-api/core-engine-rust/src/watch_bot/cycle.rs:640)
- 전체 통합 게이트는 이번 재검수에서 실행하지 않았습니다. 기존 미완료 상태를 통과로 바꾸지 않습니다. [보고서:144](/home/better0101/projects/mytradingdesk/docs/jobs/todo/w-r04-implementation-report-20260921.md:144)

현재 세션의 **파일시스템 read-only 제한 때문에 지정 보고서 `docs/jobs/todo/w-r04-astra-review-b-20260921.md`를 작성하지 못했습니다.** `/tmp`도 쓰기가 막혀 첫 pytest 실행은 exit 1이었고, 캡처를 끈 실행으로 위 읽기 전용 검사를 완료했습니다. 제품 수정·커밋·push·배포·`.env` 열람은 수행하지 않았습니다.

Codex session ID: 01a0bfcb-b65c-7961-9cb7-26ee0be55fa4
Resume in Codex: codex resume 01a0bfcb-b65c-7961-9cb7-26ee0be55fa4
