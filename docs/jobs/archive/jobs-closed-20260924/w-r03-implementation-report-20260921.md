# W-R03 구현 보고 — 통합 회귀 테스트 드리프트·환경 간섭·정적 품질 수리

- 기준: `91c5c617d7f52d2d24b22fdbd47da51ac3163dc5`
- 브랜치/작업 공간: `w-r03`, `/home/better0101/projects/mytradingdesk/.worktrees/w-r03`
- 최종 HEAD: `00773545e1bac6be7312e838c3acfff4102131a4`
- 지시서 SHA-256: `81adbfadaff8778a49a39f9ffbe3bbff2341686c167f6a7fb8b7f6cddb97d96a`
- 범위: 테스트·fixture·mock·정적 경고만 수정했다. 제품 계약과 제품 동작은 바꾸지 않았다.
- 제외 준수: `.env`는 읽거나 수정하지 않았다. `weekend_period_queue.rs`, `candles.go`, `writer_authority.go`와 다른 worktree는 수정하지 않았다. baseline 상향, `#[allow]` 추가, 기대값 약화, push, main 통합은 하지 않았다. 이 보고서는 `docs/jobs/**` 규칙에 따라 커밋하지 않는다.

## 1. 커밋

| SHA | 항목 | 내용 |
|---|---:|---|
| `5078f0e237b997bdc6a0662a8f139a0d9337c768` | 1 | N2 세션 계약에 맞춰 회귀 fixture를 정합화한다 |
| `14b78f597fde7c0fb20b31b1fe127969af9ae805` | 2 | N7S9 조회 무변경 검사를 기동 마이그레이션 뒤로 옮긴다 |
| `d18cc6f3f17cfb7d9649dd4920efd02002260d11` | 3 | N14-C 분봉 cohort 순서에 맞춰 예산 회귀를 갱신한다 |
| `c15262cac9829b448904e8dbfc4341c774dad9a4` | 4 | M2 fault 주입을 테스트 스레드에 격리한다 |
| `1789fca01a424054f1f905c7a74c6e60f6780d37` | 5 | 해외 분봉 캐시 회귀 fixture의 전체 키를 맞춘다 |
| `b961ac1d26606fa54b34ae60d7e2761afa2f5028` | 6 | KIS 만료 fixture를 명시적 KST로 직렬화한다 |
| `00773545e1bac6be7312e838c3acfff4102131a4` | 7 | 정적 경고 순증 중 소유 범위를 최소 수리한다 |

## 2. 항목별 결과와 정본 근거

| 항목 | 상태 | 결과와 근거 |
|---:|---|---|
| 1. N2 15건 | 수정 | 평가 테스트에 실제 `SessionEvaluationContext`를 전달하고, 10개 minute/feed mock에 `serving/bus_venue/requested_venue` 축 증명을 추가했으며, held cache 키를 `kr::krx::J::005930::1m`로 맞췄다. N2 §4에 따라 16:01 override는 축을 바꾸지 않으므로 유효한 선택 축 `UN` fixture를 썼고, N2 §5·§6·§9에 따라 live/dry/backtest의 동일 컨텍스트·정확한 선택 축·필수 `market_session`을 고정했다. `ConfirmedClosed`의 `BUY → HOLD` 기대값 변경은 신규 진입을 막되 SELL/보호 처리를 계속하라는 N2 §3의 직접 결과다. 보호 SELL 1건은 그대로 유지했다. |
| 2. N7S9 | 수정 | `open()`의 v2→v3 기동 마이그레이션 뒤 bytes를 기준으로 잡아 GET 무변경 검사와 마이그레이션을 분리했다. 조회는 무부작용이어야 한다는 N7S9 §1과 v2 의미 보존 및 migration/GET 분리라는 N7S9 §2.1에 따른 검사 경계 변경이며 제품 기대값은 완화하지 않았다. |
| 3. US budget | 수정 | `git show ff51c969`과 N14-C §4를 대조해 D/W/M/Y hot scope와 세 1m entrypoint cohort가 분리된 의도임을 확인했다. 레그 순서가 `D,D,1m,…`이므로 `attempted 2 → 3`은 예산 약화가 아니라 세 번째 1m 레그에서 소진되는 N14-C §4 계약의 기대값이다. |
| 4. M2 3건 | 수정 | 프로세스 전역 fault env가 병렬 테스트로 누출되는 것을 재현했다. 테스트 전용 thread-local RAII guard로 import/terminalize fault를 현재 테스트 스레드에만 묶었고, production env fault 경로는 그대로 유지했다. |
| 5. Go N160a | 수정 | 테스트 cache 키에 제품 키의 `view=""`, `includeToday="true"`를 반영했다. handler 동작은 변경하지 않았다. |
| 6. TZ mock | 수정 | 만료 fixture를 `time.Now().In(kstZone)` 기준으로 직렬화했다. 제품 parser의 KST 축과 일치시키고 4 TZ에서 동일 통과했다. |
| 7. Clippy | 수정+보고만 | 현재 소유 경고 20건을 동작 불변 형태로 제거했다. `drop_non_drop` 2, `if_same_then_else` 1, `needless_borrow` 1, 신규 `nonminimal_bool` 1, 신규 `too_many_arguments` 4, 명백한 구 helper `dead_code` 6, `unused_imports` 4, `unused_variables` 1이 사라졌다. W-D 소유 `weekend_period_queue.rs` 1건과 후속 작업의 미배선 안전 코드 `dead_code` 52건은 삭제·억제하지 않고 보고만 했다. |

미확인으로 남긴 항목은 없다. 단, Clippy baseline 게이트는 아래의 의도적 보고 전용 경고 때문에 exit 1이며 통과로 쓰지 않는다.

## 3. M2 환경 간섭 재현과 수리 확인

### 격리 선확인

기준 `91c5c617`에서 세 테스트를 각각 `--exact --nocapture --test-threads=1`로 실행했다.

| 테스트 | 선택 | exit | 로그 |
|---|---:|---:|---|
| `m2_contract_14_active_parent_fsync_unknown_recovers_before_terminalize` | 1 | 0 | `/tmp/w-r03-m2-14-isolated.log` |
| `m2_contract_15_terminalize_failure_two_restarts_are_idempotent` | 1 | 0 | `/tmp/w-r03-m2-15-isolated.log` |
| `m2_contract_17_20_full_import_export_and_old_listing_hashes` | 1 | 0 | `/tmp/w-r03-m2-17-20-isolated.log` |

세 건 모두 격리 실행에서는 panic 없이 통과했다. 즉 개별 제품 계약 실패가 아니라 병렬 환경 간섭이라는 1차 조건을 충족했다.

### 병렬 재현과 실제 panic

- 수정 전 M2 모듈 기본 병렬: `39 passed / 1 failed / 1 ignored`, exit 101 (`/tmp/w-r03-m2-module-parallel-before.log`).
- 실제 panic 테스트: `m2_contract_14_active_parent_fsync_unknown_recovers_before_terminalize`.
- 실제 panic 위치: `src/series_ledger_store/tests.rs:287:6`, `setup_migration(...).unwrap()`.
- 실제 오류: `StoreError { kind: StorageUnavailable, detail: "... injected import interruption: Interrupted system call (os error 4) ..." }`.
- 원인: 동시에 실행된 contract 13의 process env import fault가 contract 14의 `setup_migration()`으로 누출됐다. contract 15와 17/20은 이 재현 실행에서는 통과했다.
- 수정 후 M2 모듈 기본 병렬: `40 passed / 0 failed / 1 ignored`, exit 0 (`/tmp/w-r03-m2-module-parallel-after.log`).
- 수정 후 지정 세 건 단일 묶음 격리 재실행: `3/3`, exit 0 (`/tmp/w-r03-item4-m2-isolated.log`).

## 4. Clippy 보고 전용 잔여

최종 Clippy 실행 자체는 exit 0이고 고유 진단은 `actual=233 / allowed=181`이다. baseline 검사는 exit 1이다.

- W-D 소유, 수정 금지: `weekend_period_queue.rs:76`의 신규 `large_enum_variant` 1건. 나머지 같은 code 3건은 기존 baseline이다.
- M2 후속 미배선 안전 코드: `series_ledger_store/{cleanup,migration,owner,paths,reader,writer}.rs`, `candle_wal.rs`의 writer/recovery/cleanup 경로.
- W-A1/N16 후속: `n16_writer_receipt_adapter.rs`의 receipt adapter 경로.
- W-N18S 후속: `ls_rest.rs`의 T8451 metadata parser 경로.
- 기타 이미 배선 대기 중인 계측/contract 경로: `historical_reader.rs`, `provider_finality.rs`, `provider_minute_cache.rs`, `us_candle_store.rs`, `us_candle_store/minute_cohort.rs`.

위 그룹 합계가 `dead_code` 52건이다. safety code 일괄 삭제, baseline 상향, `#[allow]` 추가는 하지 않았다.

## 5. 항목별 focused 검사

모든 로그 첫 줄은 해당 검사 소스의 SHA다. Rust는 `CARGO_TARGET_DIR=/tmp/mtd-w-r03-target CARGO_BUILD_JOBS=4`, Go는 `GOCACHE=/tmp/mtd-w-r03-go-cache`를 사용했다.

| 항목 | 명령/선택 | 선택 수 | exit | 로그 |
|---:|---|---:|---:|---|
| 1 | 지시서의 Rust 15개 이름을 각각 `cargo test <완전한 이름> -- --exact --nocapture` | 15/15 | 0 | `/tmp/w-r03-item1-n2-tests.log` |
| 2 | `cargo test ingestion_observability::n7s9::actual_handlers_preserve_failed_terminal_and_do_not_write -- --exact --nocapture` | 1/1 | 0 | `/tmp/w-r03-item2-n7s9.log` |
| 3 | `cargo test us_candle_store::tests::budget_stops_before_starting_a_new_leg -- --exact --nocapture` | 1/1 | 0 | `/tmp/w-r03-item3-us-budget.log` |
| 4 | 지정 M2 3건 각각 `--exact --nocapture --test-threads=1` | 3/3 | 0 | `/tmp/w-r03-item4-m2-isolated.log` |
| 5 | `go test ./handlers -run '^TestN160aProductionR05USColdWarmStale$' -count=1 -v` | 1/1 | 0 | `/tmp/w-r03-item5-go-n160a.log` |
| 6 | `TestN18A1FCompInterestPreflightAndGeneratedQuery`를 UTC/KST/NY/Kiritimati 각각 실행 | 4/4 | 0 | `/tmp/w-r03-item6-go-n18-tz.log` |
| 7 | observation 1 + persistence 2 + session 6 + M2 verify 1 focused Rust 검사 | 10/10 | 0 | `/tmp/w-r03-item7-static-tests.log` |

## 6. 최종 필수 검사

| 검사 | 명령 | 선택 수 | exit | 결과 | 로그 |
|---|---|---:|---:|---|---|
| Rust 전체 | `cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml -- --skip workspace_six_hours_growth_is_bounded_and_replays_identically` | 1,135 pass, 3 ignored, 1 filtered | 0 | 실패 0. 장기 persistence 1건만 지시대로 명시 제외 | `/tmp/w-r03-cargo-test.log` |
| Clippy 실행 | `cargo clippy --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml --message-format=json` | 고유 진단 233 | 0 | 컴파일/진단 성공 | `/tmp/w-r03-clippy.log` |
| Clippy baseline | `python3 scripts/check-validation-warning-baseline.py --manifest scripts/validation-warning-baseline.json --tool cargo-clippy --input <json>` | actual 233 / allowed 181 | 1 | W-D 1건 + 보고 전용 dead code 52건. baseline 미상향 | `/tmp/w-r03-clippy.log` |
| Go handlers | `go test ./handlers -count=1 -v` | top-level 445 | 0 | 445/445 통과 | `/tmp/w-r03-go-handlers.log` |
| gateway strict TZ | `bash scripts/tz-matrix-test.sh gateway --strict` | gateway 전체를 4 TZ + UTC 대조군, 총 5회 | 0 | UTC, Asia/Seoul, America/New_York, Pacific/Kiritimati와 대조군 모두 통과 | `/tmp/w-r03-tz-gateway-strict.log` |

### 비추적 보존 fixture 환경 보정

새 worktree에는 Git 비추적 보존 입력 `docs/jobs/archive/n13-rebuttal-20260907/u11-raw`가 없어 최초 Go handlers 및 strict TZ가 `TestN13U11Retained3mResponsesShowDateAndLimitDefect`에서 파일 없음으로 실패했다. 제품/시간대 실패로 세지 않았다.

- 최초 handlers: top-level 445 선택, 위 1건 실패, exit 1 (`/tmp/w-r03-go-handlers-missing-fixture.log`).
- 최초 strict TZ: 네 TZ 모두 같은 파일 없음 실패, exit 1 (`/tmp/w-r03-tz-gateway-strict-missing-fixture.log`).
- 주 작업 공간의 기존 보존 디렉터리 13개 파일을 읽기 전용 symlink로만 연결했다. JSON 12개의 `sha256sum` 목록을 다시 SHA-256 한 값은 `4ce12a536b9b120711fe98cced78b54df5546bf9a50fd8f4bf297ea44dc2c667`이며 원본을 수정하지 않았다.
- 같은 명령을 새로 실행해 위 최종 0 결과를 얻은 뒤 symlink와 빈 임시 디렉터리를 제거했다. 최종 worktree는 clean이다.

## 7. 종료 상태

- 항목 1~6은 모두 수정 및 focused/전체 회귀 통과다.
- 항목 7의 현재 소유 경고는 수정했고, 다른 작업 소유·미배선 안전 코드만 보고 전용으로 남겼다. 따라서 Clippy baseline exit 1은 숨기지 않으며 전체 게이트 통과로 쓰지 않는다.
- `git diff --check 91c5c617..00773545` 통과, worktree clean이다.
- push·main 통합·배포 없음.
