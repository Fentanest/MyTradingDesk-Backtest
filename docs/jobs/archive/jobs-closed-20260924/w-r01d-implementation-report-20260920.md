# W-R01d 구현 보고 — Track 9 생성물 드리프트와 남은 full 단계 전수 열거

- 작업 기준: `main` `c778939dfb8b1df48726e69ab40a1d41fd80bd8d`
- 최종 제품/검사기 HEAD: `91c5c617d7f52d2d24b22fdbd47da51ac3163dc5`
- 지시서 SHA-256: `b6842034e90506b4f7ce9b01840a055c4070474dc437f23c3904a68365e5335b`
- 작업 공간: `/home/better0101/projects/mytradingdesk`
- 제외 준수: `.env`와 Claude 소유 문서 3개는 읽거나 수정·stage하지 않았다. 다른 Sol worktree를 직접 열람·수정·stage하지 않았으나, 최종 full의 결함 있는 repo-wide scanner가 별도 checkout을 자동 순회한 사실은 아래에 별도 기록한다. push·배포하지 않았다.
- 이 보고서는 `docs/jobs/**` 규칙에 따라 커밋하지 않는다.

## 1. 커밋

| SHA | 내용 | 범위 |
|---|---|---|
| `62a8093e80cdd3cd857e96925f0ecb14ba52a7c5` | 인트라데이 생성물 포맷 드리프트를 고정한다 | 생성기 1개와 파생 생성물 4개 |
| `6933f7909793017034206e58c8dff26648d03482` | Clippy 다중 타깃 경고 중복 집계를 제거한다 | 경고 검사기와 회귀 테스트 |
| `91c5c617d7f52d2d24b22fdbd47da51ac3163dc5` | 별도 worktree를 저장소 계약 스캔에서 분리한다 | repo-wide 검사기 4개 |

## 2. Track 9 드리프트 원인과 결정

확정 원인은 생성기와 Rust 정규 포맷의 불일치다.

1. `git log -S'POLICY_GENERATION'`과 파일 이력에서 `3d863803`이 `gen_intraday_evidence_bundle.py`와 Rust 생성물을 처음 넣었고, 생성기는 세 상수를 모두 한 줄로 출력했다.
2. `git log -S'generated_intraday_bundle.rs'`에서 같은 `3d863803`이 Track 9 허용목록·재생성 명령에 번들을 연결했다. 그 뒤 생성기 템플릿 변경은 없었다.
3. 통합 커밋 `ff51c969`는 입력 해시를 갱신하면서 길이가 100열을 넘는 `POLICY_GENERATION`, `US_CONTRACT_SHA256` 두 상수만 rustfmt 형태인 2줄로 체크인했다. `SCHEMA_SHA256`은 100열 이하여서 한 줄로 남았다. `git blame`도 해당 두 줄을 `ff51c969`로 가리킨다.
4. 저장소에는 `rustfmt.toml`, `.rustfmt.toml`, `rust-toolchain*`가 없고 실행 도구는 `rustfmt 1.9.0-stable (59807616e1 2026-04-14)`이다. 기본 100열 규칙으로 현재 체크인본이 그대로 통과한다.
5. 다른 Rust 생성기 `gen_ws_subscribe.py`는 “수동 포맷 단계 기각, 생성 단계 rustfmt 정본화” 결정을 헤더에 적고 실제로 rustfmt를 실행한다. 따라서 체크인된 Rust 정규 포맷을 정본으로 채택했다.

수리는 생성기의 `rust_const`가 완성된 선언 길이를 계산해 100열 이하는 한 줄, 초과는 rustfmt와 같은 2줄로 결정적으로 출력하게 했다. 검사 기대값이나 89개 명시 허용목록은 바꾸지 않았다. 생성기 자체가 16개 입력 중 하나라 policy hash가 바뀌어 Rust·Go 상수와 policy JSON 두 사본을 함께 재생성했다.

- 재현 전: `.venv-tests/bin/python scripts/check-generated-drift.py`, exit 1, 두 Rust 상수 2줄→1줄 diff (`/tmp/w-r01d-track9-before.log`).
- 생성기 직접 확인: 생성·`--check`·`rustfmt --edition 2021 --check`, 모두 exit 0 (`/tmp/w-r01d-bundle-regenerate.log`).
- 커밋 뒤 Track 9: 89개 명시 생성물, diff 0, exit 0 (`/tmp/w-r01d-track9-after.log`).

## 3. 검사 정합화 수리

### Clippy 다중 bin 중복

`ff51c969`가 동일 `src/main.rs`를 `core-engine-rust`, `series-ledger-tool`, `series-ledger-reader` 3개 bin으로 선언했다. `cargo clippy --message-format=json`은 같은 소스 위치의 같은 진단을 각 target마다 내보냈고, 기존 검사기는 이를 모두 더해 `actual=759 / allowed=181`로 잘못 셌다.

검사기는 `(code, message, primary source span)` identity가 같은 진단만 중복 제거하도록 바꿨다. 서로 다른 위치의 같은 warning code는 계속 별개로 센다. 회귀 테스트는 같은 위치의 두 target 진단은 1건, 다른 위치는 별도 1건으로 합계 2건임을 고정한다.

- 검사기 테스트: `tests/architecture/validation_suite_contracts.py`, 7/7, exit 0.
- 저장된 실제 Clippy JSON 재판정: 고유 `actual=253 / allowed=181`, exit 1. 3배 중복은 제거됐지만 실제 신규 제품 경고는 그대로 실패한다 (`/tmp/w-r01d-clippy-deduplicated.log`).

### 병렬 worktree 스캔 오염

최종 full의 repo-wide 검사 9건이 현재 후보가 아닌 `.worktrees/w-b`, `w-d`, `w-f1`, `w-g`, `w-n17r` checkout까지 재귀 탐색했다. 제품 허용목록을 늘리지 않고 네 검사기의 탐색 경계에서 최상위 `.worktrees`를 “별도 작업 checkout, 현재 후보 아님”으로 제외했다.

- 원래 실패 9개 그대로 재실행: 9/9, exit 0 (`/tmp/w-r01d-worktree-scan-tests.log`).
- 제외 정책 자체: 2/2, exit 0 (`/tmp/w-r01d-worktree-scan-contract-tests.log`).
- 다른 worktree 파일을 직접 열람·수정하지 않았다. 최초 full scanner의 자동 read-only 순회가 만든 실패 로그의 경로만 원인 판정에 사용했고, 후속 검사는 `.worktrees` 진입 자체를 막았다.

## 4. `validate-all.sh` 남은 단계 개별 실행

`scripts/validate-all.sh`의 실제 명령을 순서대로 사용했다. E2E는 discovery이며 브라우저 실행 통과로 세지 않았다.

| 단계 | 실제 명령 | 선택 수 | exit | 결과·핵심 오류 | 로그 |
|---|---|---:|---:|---|---|
| strict TZ | `bash scripts/tz-matrix-test.sh all --strict` | 11 suite 선택; 8 완료, engine 시작, 2 미도달 | 130 | gateway가 존별 실패 집합 불일치. engine의 장기 Rust 실행에서 중단 | `/tmp/w-r01d-tz-strict.log` |
| shell: candle quality | `bash scripts/tests/monitor-candle-store-quality.test.sh` | fixture 결과 3종 | 0 | 통과 | `/tmp/w-r01d-shell-monitor-candle-store-quality.test.sh.log` |
| shell: NXT archive | `bash scripts/tests/nxt-archive-status.test.sh` | 스크립트 1종 | 0 | 통과 | `/tmp/w-r01d-shell-nxt-archive-status.test.sh.log` |
| shell: upstream merge | `bash scripts/tests/upstream-merge-scaffold.test.sh` | assertion 35 | 0 | 35/35 통과 | `/tmp/w-r01d-shell-upstream-merge-scaffold.test.sh.log` |
| shell: US keepalive | `bash scripts/tests/us-backfill-keepalive.test.sh` | 회귀 1종 | 0 | 통과 | `/tmp/w-r01d-shell-us-backfill-keepalive.test.sh.log` |
| Rust tests | `(cd apps/open-trading-api/core-engine-rust && cargo test)` | 전체 1,139; 중단 전 1,115 pass·20 fail·1 ignored, 장기 1건 미완료 | 130 | 제품 테스트 20건 실패, `workspace_six_hours...` 15분 이상 미완료라 중단 | `/tmp/w-r01d-rust-tests.log` |
| startup recovery | `.venv-tests/bin/python scripts/test-core-startup-recovery.py` | 고정 Rust child 2건 + 실제 서버 복구 시나리오 | 0 | 통과 | `/tmp/w-r01d-rust-startup-recovery.log` |
| Rust Clippy | `cargo clippy --message-format=json` 후 warning baseline 검사 | 고유 진단 253 | 0 / 1 | Clippy 실행 성공, baseline 9 code군 증가로 실패 | `/tmp/w-r01d-cargo-clippy.jsonl`, `/tmp/w-r01d-clippy-deduplicated.log` |
| Go order guard | `(cd .../order-guard-go && go test ./...)` | package 1 | 0 | 통과 | `/tmp/w-r01d-go-order-guard-go.log` |
| Go gateway | `(cd .../api-gateway-go && go test ./...)` | package 14 | 1 | handlers의 `TestN160aProductionR05USColdWarmStale` 실패: exact cache key 없음 | `/tmp/w-r01d-go-api-gateway-go.log` |
| Go coordinator | `(cd .../ls-coordinator && go test ./...)` | package 1 | 0 | 통과 | `/tmp/w-r01d-go-ls-coordinator.log` |
| Go feed | `(cd .../ls-market-feed && go test ./...)` | package 1 | 0 | 통과 | `/tmp/w-r01d-go-ls-market-feed.log` |
| Go screener | `(cd .../market-screener && go test ./...)` | package 1 | 0 | 통과 | `/tmp/w-r01d-go-market-screener.log` |
| Ruff | `ruff check . --output-format=json` 후 warning baseline 검사 | 진단 0 | 0 / 0 | 통과 | `/tmp/w-r01d-ruff.log` |
| TS backtester | `tsc --noEmit` | package 1 | 0 | 통과 | `/tmp/w-r01d-ts-backtester-frontend.log` |
| TS shared | `tsc --noEmit` | package 1 | 0 | 통과 | `/tmp/w-r01d-ts-open-trading-api-frontend-shared.log` |
| TS strategy builder | `tsc --noEmit` | package 1 | 0 | 통과 | `/tmp/w-r01d-ts-strategy_builder-frontend.log` |
| E2E discovery | `(cd tests/e2e && npm run test -- --list)` | 258 tests / 27 files | 0 | 발견 통과; 브라우저 동작은 미실행 | `/tmp/w-r01d-e2e-discovery.log` |
| frontend unit | `(cd .../strategy_builder/frontend && npm run test)` | 656 tests | 0 | 656/656 통과 | `/tmp/w-r01d-frontend-unit.log` |

## 5. 개별 단계 실패 전수

### strict TZ

- gateway 모든 TZ에서 `TestN160aProductionR05USColdWarmStale` 실패.
- UTC·America/New_York에서는 `TestN18A1FCompInterestPreflightAndGeneratedQuery`도 실패하고 Asia/Seoul·Pacific/Kiritimati에서는 나타나지 않아, 대조군 재실행 뒤 스크립트가 시간대 결함으로 판정했다.
- feed, screener, context, agents, backtester, keepalive, nxt-calendar는 4 TZ 통과했다.
- engine은 `cargo test -q`의 장기 persistence 테스트군 때문에 반환 전 중단했다. context-full, agents-full은 미실행이므로 strict TZ 전체는 통과가 아니다.

### Rust 20건

아래는 `cargo test` 로그에서 실제 `FAILED`로 나온 전부다.

- N18 session close 2건: `n18_a1f_explicit_session_close_override_survives_reload`, `n18_a1f_legacy_session_close_without_close_reloads_at_1530`.
- N7S9 1건: `actual_handlers_preserve_failed_terminal_and_do_not_write`.
- minute/feed authority 10건: `astra_auxiliary_rejects_internal_minute_gap`, `astra_auxiliary_j_excludes_nxt_premarket`, `n7f_auxiliary_minute_merges_fresh_server_feed`, `n7f_auxiliary_minute_missing_feed_blocks_with_reason`, `round3_cold_incomplete_control`, `round3_shared_cache_cannot_promote_forming_prefix`, `round3_cycle_cache_cannot_promote_forming_prefix`, `round3_recovered_feed_replaces_forming_prefix`, `round3_single_print_settled_bar_reaches_context`, `round3_partial_settled_bar_reaches_context`.
- M2 원장 3건: `m2_contract_17_20_full_import_export_and_old_listing_hashes`, `m2_contract_15_terminalize_failure_two_restarts_are_idempotent`, `m2_contract_14_active_parent_fsync_unknown_recovers_before_terminalize`.
- US budget 1건: `budget_stops_before_starting_a_new_leg`.
- watch trigger 1건: `one_plan_registers_timer_quote_fill_and_dispatches_all_six_entrypoints`.
- watch N7F 2건: `n7f_held_correlation_reads_selected_session_cache`, `n7f_evaluation_cycle_with_mock_gateway_never_sends_a_broker_request`.

마지막 N7F 테스트는 개별 재현 1/1, exit 101에서 `left=Some("HOLD")`, `right=Some("BUY")` assertion을 확인했다 (`/tmp/w-r01d-rust-n7f-repro.log`). 전체 Rust는 summary 출력 전에 장기 테스트를 중단했으므로 실패 20건 외 남은 3건의 최종 상태를 통과로 쓰지 않는다.

### Clippy 제품 경고

검사기 중복 제거 뒤에도 고유 진단 253건으로 기준선 181건을 초과한다. 증가 code는 `drop_non_drop` 2/0, `if_same_then_else` 1/0, `large_enum_variant` 4/3, `needless_borrow` 1/0, `nonminimal_bool` 2/1, `too_many_arguments` 41/37, `dead_code` 58/0, `unused_imports` 4/0, `unused_variables` 1/0이다. 허용목록을 늘리지 않았다.

## 6. 최종 `validate-all --full`

- 명령: `bash scripts/validate-all.sh --full`
- 실행 후보: `6933f7909793017034206e58c8dff26648d03482`
- 결과: exit 1, 첫 단계 `저장소 계약 정본`에서 `265 passed / 9 failed`, 1,106.66초. Track 9와 이후 단계 미도달 (`/tmp/w-r01d-final-full.log`).
- 9건 모두 별도 `.worktrees/*`를 후보 소스로 중복 스캔한 검사기 범위 오류였고, 후속 커밋 `91c5c617`에서 수리했다. 같은 9개는 9/9, 제외 정책은 2/2 통과했다.
- 지시의 final full 1회 제한을 지켜 full을 반복하지 않았다. 따라서 현재 HEAD `91c5c617`의 전체 full 결과는 **미확인**이며, 마지막 full의 자연 종료 지점과 후속 focused 증거를 구분한다.

## 7. 미수리 제품 결함과 귀속 제안

| 결함 | 상태 | 귀속 제안 |
|---|---|---|
| `TestN160aProductionR05USColdWarmStale`: `ls-overseas-chart|v9n15dfix|auto|AAPL|1m|all|1|19421|` cache key 부재 | Go 전체와 strict TZ에서 재현. 제품 cache key/fixture 의미라 미수리 | 계획 상태표가 이미 W-G의 기존 실패로 식별했으므로 W-G-b 또는 별도 W-G 후속 |
| N18 session close 2건과 strict TZ의 comp-interest 실패 | TZ별 실패 집합 불일치 포함. 주문/세션 제품 계약이라 미수리 | W-N18S의 4 TZ 시간표·주문 코드 검증 묶음 |
| N7S9 failed terminal 보존 실패 | Rust 전체에서 재현, 제품 원장/관측 계약 | W-N7S9 2단계 |
| `series_fetch` minute/feed authority 10건 + watch selected-session correlation 1건 | 서버 feed·형성 prefix·선택 세션 cache 제품 동작 | W-E의 N7-F 보존 조건 및 필요 시 W-F1-b proof 경계와 함께 처리 |
| M2 import/terminalize/fsync recovery 3건 | 저장 원장 제품 계약 | M2 reader/store 후속 묶음 |
| US budget leg 시작 경계 1건 | backfill 실행 예산 제품 동작 | US candle update 담당 후속(W-D/E와 계약 겹침 확인 후 소유 확정) |
| watch 6 entrypoint dispatch 1건 | 트리거 제품 동작 | W-N2 후속 또는 watch runtime 전용 후속 |
| N7F evaluation HOLD/BUY 불일치 1건 | 개별 1/1 재현. 제품 평가 의미 | W-E/N7-F 후속 |
| Clippy 고유 신규 경고 9 code군 | 검사기 오탐은 제거했으나 제품 경고는 남음 | W-R01 위생 후속; baseline 상향 금지 |
| Rust 장기 persistence test `workspace_six_hours_growth_is_bounded_and_replays_identically` | 15분 이상 미완료, 강제 종료. 통과/실패 미확인 | W-R01 테스트 성능/종료성 후속 |

## 8. 종료 상태

- Track 9 생성물 드리프트는 정본 생성기에서 수리되고 커밋 기준 exit 0이다.
- 개별 남은 단계는 전부 명령을 시작했고, 통과·실패·중단·미도달을 구분했다.
- 검사기 범위 오류 두 종류(Clippy target 중복, nested worktree 스캔)는 기대값 완화 없이 수리했다.
- 제품 동작 결함과 제품 경고는 수정하지 않았다.
- push·배포 없음.
