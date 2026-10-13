# 통합 1차 실행 보고 — 2026-09-21

- 실행자: Codx (Sol, 1차 통합 담당)
- 기준 main: `91c5c617d7f52d2d24b22fdbd47da51ac3163dc5`
- 통합 브랜치/worktree: `integ-1` / `/home/better0101/projects/mytradingdesk/.worktrees/integ-1`
- 최종 통합 후보: `6d374245283d1080e00c04155e8d660989515eb3` (tree `0920883a2a73e063cf39092b2dc33789a0170ec5`)
- main fast-forward: **미실행**. 최종 후보 자체의 유효한 `validate-all --full` 완주 결과가 없고, 실제 1회 실행은 첫 단계 실패 뒤 나머지 단계가 미도달했다.
- push/배포: 미실행. CHANGELOG도 통과 조건이 충족되지 않아 추가하지 않았다.
- 제외 준수: 2차 대상 `w-d`·`w-a1`·`w-ij`·`w-r04`는 포함하지 않았다. 다른 `w-*` worktree와 주 작업 공간의 `docs/agent-dispatch-runbook.md`·`docs/backlog.md`·`docs/review-notes.md`, `.env`를 수정하지 않았다. `docs/jobs/**`는 커밋하지 않았고 `git add -f`를 사용하지 않았다.

## 1. 병합 순서·충돌

| 순서 | 고정 SHA | 통합 커밋 | 결과 |
|---:|---|---|---|
| 1 | W-N17R `942479f6b5b10e287245aff414d177e88724a083` | `f7a09715aace3dc79dff7e11e8c47f5991a6643b` | 충돌 없음 |
| 2 | W-G `929f4836ea12ee85a383bcb8389596b4e2157644` | `b797a7f67a49446c5af8bef110080e7e7c58cad9` | 충돌 없음 |
| 3 | W-B `6b6164f657a9d82aab323cd00751fd387c68c8ce` | `8265ab6ef7a895c7900d0a95e09a638b165a0327` | 충돌 없음 |
| 4 | W-F1 `57d43d281775aa90ae595df49b00febc2e8ae767` | `daad000be76110160b8d26f0456594758ec20a75` | 충돌 없음 |
| 5 | W-R03 `00773545e1bac6be7312e838c3acfff4102131a4` | `7198f64387adce4e58f38257b381d536c3791703` | `watch_bot/evaluation.rs` 1곳 충돌 |
| 6 | W-R05 `2e0069144dfda4f8f603e5055841428b17f7b559` | `82307b35991e20ece54685fd90ecbde3d1393238` | 충돌 없음 |

충돌은 `n7f_held_correlation_reads_selected_session_cache` fixture 한 곳이었다. W-R03의 성공 기대(`unwrap`)를 유지하고, W-F1의 정본 키 생성기 `session_candle_cache_key("J", "005930", "1m")`를 보존했다. 하드코딩 문자열 `kr::krx::J::005930::1m`은 중복 정본이므로 채택하지 않았다.

## 2. 브랜치 결과 재사용과 무효화

최종 후보에서 각 브랜치가 바꾼 파일 집합을 고정 SHA와 비교했다.

| 작업 | 소유 파일 수 | 최종 후보 차이 | 처리 |
|---|---:|---|---|
| W-N17R | 8 | 0 | 고정 SHA 결과 재사용 가능. 통합 후보에서 feed 전체와 Redis gate를 새 실행 |
| W-G | 22 | 0 | 고정 SHA 결과 재사용 가능. W-B와 같은 gateway 패키지이므로 4패키지를 새 실행 |
| W-B | 19 | 0 | 고정 SHA frontend 전체 668건 결과를 재사용. 병합·격리 14건, tsc, E2E는 새 실행 |
| W-F1 | 8 | 4 (`ls_overseas_chart.rs`, `store_routes.rs`, `watch_bot.rs`, `watch_bot/evaluation.rs`) | 결과 일부 무효. F1 Rust·architecture와 직접 소비자 회귀를 최종 후보에서 새 실행 |
| W-R03 | 22 | 3 (`ls_overseas_chart.rs`, `watch_bot.rs`, `watch_bot/evaluation.rs`) | 전체 결과 중 겹친 경로만 무효. F1/watch 회귀와 Clippy를 새 실행 |
| W-R05 | 4 | 0 | 검사기·allowlist 소스 동일. 최종 Clippy JSON으로 baseline을 새 판정 |

접근 확인한 브랜치 원로그 예시는 `/tmp/w-n17r-e-{writer-authority,gate,feed}.log`, `/tmp/w-g-d-{n14g,go-packages-minus-inherited}.log`, `/tmp/w-b-c-{merge,frontend-full,tsc,e2e}.log`, `/tmp/w-f1-{b-rust-n13-f1,d-architecture-focused}.log`, `/tmp/w-r03-{cargo-test,go-handlers,tz-gateway-strict}.log`, `/tmp/w-r05-b-{baseline,checker-tests}.log`이다. 각 로그 첫 줄의 고정 SHA를 직접 확인했다.

## 3. 통합 후보 focused 검사

모든 `/tmp/integ-1-*.log` 첫 줄은 해당 실행 대상 SHA다. Go는 `GOCACHE=/tmp/mtd-integ-1-go-cache`, Rust는 `CARGO_TARGET_DIR=/tmp/mtd-integ-1-target CARGO_BUILD_JOBS=6`, Redis는 `REDIS_TEST_URL=redis://127.0.0.1:6400/15`를 사용했다.

| 검사·명령 | 대상 SHA | 처리·선택 | 결과·exit | 원로그 |
|---|---|---|---|---|
| gateway `go test ./handlers ./portfolio ./pricing ./marketdata -count=1` | `82307b35` | 새 실행, 4패키지 | 4/4 통과, exit 0 | `/tmp/integ-1-gateway-fixture-rerun3.log` |
| feed `go test ./... -count=1` | `82307b35` | 새 실행, 1패키지 | 통과, exit 0 | `/tmp/integ-1-feed.log` |
| `bash scripts/check-writer-authority.sh` | `82307b35` | 새 실행, selected/completed 29/29, skip 0 | 통과, exit 0 | `/tmp/integ-1-authority.log` |
| Rust `cargo test --locked n13_f1_ -- --test-threads=1` | `6d374245` | 수리 뒤 새 실행, 2 | 2 통과, exit 0 | `/tmp/integ-1-rust-repair-postcommit.log` |
| Rust `watch_bot::evaluation::tests::` | `6d374245` | 수리 직접 영향, 6 | 6 통과, exit 0 | 같은 로그 |
| Rust `store_routes::tests::` | `6d374245` | 수리 직접 영향, 31 | 31 통과, exit 0 | 같은 로그 |
| F1 architecture | `6d374245` | 새 실행, 9 | 9 통과, exit 0 | `/tmp/integ-1-architecture-f1-repair-postcommit.log` |
| frontend 병합·격리 단위 | `82307b35` | 새 실행, 14 | 14 통과, exit 0 | `/tmp/integ-1-frontend-merge.log` |
| strategy-builder `tsc --noEmit` | `82307b35` | 새 실행, 1명령 | 통과, exit 0 | `/tmp/integ-1-frontend-tsc.log` |
| 통합 수리 architecture 두 파일 전체 | `95a355cc` | 새 실행, 40 | 40 통과, exit 0 | `/tmp/integ-1-contract-repair-postcommit.log` |
| Clippy 생성 + warning baseline | `6d374245` | 고유 233 → exact dead-code 52 제외 → 판정 181 | cargo exit 0, baseline exit 1. `Admission` large_enum_variant 1건만 증가 | `/tmp/integ-1-clippy-postrepair.log`, JSON `/tmp/integ-1-clippy-postrepair.jsonl` |

gateway 최초 실행은 R03 보고의 비추적 보존 fixture `docs/jobs/archive/n13-rebuttal-20260907/u11-raw`가 통합 worktree에 없어 handlers 1건만 실패했다(`/tmp/integ-1-gateway.log`). 원본 13파일을 주 작업 공간에서 읽기 전용 symlink로 연결한 뒤 통과했다. 중간에 symlink를 잘못된 모듈 하위에 둔 1회(`/tmp/integ-1-gateway-fixture-rerun.log`)와 저장소 루트에서 Go 명령을 실행한 1회(`/tmp/integ-1-gateway-fixture-rerun2.log`)도 실패로 보존했다. 최종 통과 뒤 symlink는 제거했다.

## 4. `validate-all.sh --full` 1회

- 명령: `MTD_TEST_PYTHON=/home/better0101/projects/mytradingdesk/.venv-tests/bin/python MTD_GO_CACHE=/tmp/mtd-integ-1-go-cache CARGO_TARGET_DIR=/tmp/mtd-integ-1-target CARGO_BUILD_JOBS=6 REDIS_TEST_URL=redis://127.0.0.1:6400/15 bash scripts/validate-all.sh --full`
- 실행 대상: `82307b35991e20ece54685fd90ecbde3d1393238`
- 결과: exit 1, 첫 단계에서 `281 passed / 5 failed`(184.22초). 원로그 `/tmp/integ-1-full.log`.
- 지시의 1회 제한에 따라 full 전체를 반복하지 않았다. 뒤의 수리 커밋 때문에 최종 후보 `6d374245` 자체의 full 결과는 미확인이다.

| full 단계 | 결과 | 귀속·후속 |
|---|---|---|
| 저장소 계약 정본 | **실패** — 281 통과, 5 실패 | 아래 5건. 통합 신규 4건은 수리·focused 통과, 기존 환경 1건은 유지 |
| N18 주문 전송 경계·이미지 정책 | 미도달 | full 첫 단계 종료 |
| 브로커 API 명세 인덱스 | 미도달 | 동일 |
| context-service API 인덱스 | 미도달 | 동일 |
| 캔들스토어 무결성 | 미도달 | 동일 |
| Track 6 env 계약 | 미도달 | 동일 |
| Track 9 생성물 드리프트 | 미도달 | 동일 |
| 시간대 행렬 전체 strict | 미도달 | 동일 |
| shell test 4종 | 미도달 | 동일 |
| Rust 전체 | 미도달 | 동일 |
| startup recovery | 미도달 | 동일 |
| Rust Clippy baseline | 미도달 | 별도 최종 실행으로 `Admission` 1건만 잔여 확인 |
| N17 Redis gate | 미도달 | focused 최종 관련 소스에서 29/29 통과 |
| Go 5모듈 | 미도달 | 변경된 gateway 4패키지와 feed 전체는 focused 통과; 나머지는 브랜치/main 결과 재사용 |
| Ruff baseline | 미도달 | full 증거 없음 |
| TypeScript 3패키지 | 미도달 | 변경 frontend tsc 통과, W-B 전체 unit 668건은 소스 diff 0으로 재사용 |
| E2E discovery | 미도달 | N14 B 선택 4건과 실제 브라우저 4건은 별도 통과 |
| strategy-builder frontend 전체 unit | 미도달 | W-B `6b6164f6`의 668건 통과를 frontend 소스 diff 0 근거로 재사용 |

### full 실패 5건의 귀속

| 실패 | 귀속 | 처리 |
|---|---|---|
| compose image contract가 `.env` 부재로 실패 | **기존 환경 경계**. W-F1/R01d에 같은 실패가 기록돼 있고 지시상 `.env` 읽기·복사 금지 | 미수리 |
| LS REST domain/credential owner | **통합 worktree에서 드러난 R01d 검사기 결함**. 절대경로 상위의 `.worktrees` 때문에 현 후보까지 제외해 owner가 0건이 됨 | 상대경로 기준 제외로 수리 |
| `t8412` repo-wide allowlist | 같은 검사기 결함 | 같은 수리 |
| repair caller entrypoint exact set | 같은 검사기 결함 | 같은 수리 |
| desk quote visibility static contract | **W-B 뒤 테스트 기대값 드리프트**. 제품은 bootstrap abort와 stream close를 모두 정리하지만 검사는 옛 `return openStream(` 문자열만 요구 | `const close = openStream(`, cleanup 반환, `close()`를 함께 검사하도록 수리 |

main `91c5c617` 대조에서 위 네 정적 계약은 4/4 통과(`/tmp/integ-1-main-contract-control.log`)했고, 통합 후보 수리 뒤 두 architecture 파일 전체 40/40을 확인했다.

## 5. 통합으로 생긴 수리 커밋

| SHA | 변경 | 검증 |
|---|---|---|
| `95a355ccbef9e3ecfe0b43b293b0380dc68a9189` | nested worktree에서도 현재 후보를 스캔하도록 상대경로 기준으로 바꾸고 W-B stream cleanup 계약을 현 구현과 정합화 | 두 architecture 파일 40/40 |
| `6d374245283d1080e00c04155e8d660989515eb3` | W-F1 통합 뒤 재발한 `if_same_then_else`·`too_many_arguments`·`unused_imports` 3건을 동작 불변으로 제거 | F1 2, watch 6, store route 31, architecture 9 통과; Clippy는 W-D `Admission` 1건만 잔여 |

Rust 수리는 미국 확정 과거의 proof-bearing candle-store 원천, broker/raw fallback 금지, 선택 세션 키 계약을 바꾸지 않았다. 중복된 두 미국 분기가 이미 같은 함수를 호출하므로 한 분기로 합쳤고, 국내 historical reader의 시작/끝 인자만 내부 tuple로 묶었다. 테스트 전용 watch-bot 재수출은 `#[cfg(test)]`로 한정했다.

## 6. E2E·실제 열람

- 대상: commit `95a355ccbef9e3ecfe0b43b293b0380dc68a9189`, tree `5ad0f937248463470a19a8b1af9af0953d9e8bc3`.
- 최종 `6d374245`는 Rust 3파일만 바꿔 E2E runtime/source roots와 diff 0이므로 결과를 재사용했다.
- 선택 확인: `--grep 'N14 (B)' --list`, desktop 2 + mobile 2 = 4. `/tmp/integ-1-e2e-list.log`.
- 실제 실행: 4/4 통과, exit 0. `/tmp/integ-1-e2e.log`.
- 후보 증명: `/tmp/n13-step1-artifacts-integ-1-95a355cc/candidate-source-proof.json`, manifest 같은 디렉터리의 `candidate-manifest.json`.
- 네트워크: API forward/unexpected/external/broker/order-send 전부 0. per-test denied mutation 0, external/unexpected 0.
- 실제 열람 결과: 국장 현재가 72,000과 같은 초 72,100/72,000 원문 체결 보존, 미장 휴장 249.75와 `종가 (2026-09-18) · 공식 일봉`, `장 마감`을 desktop/mobile에서 확인했다. desktop 국장 상단 종목명이 세로로 잘리는 현상은 W-B 보고의 기존 백로그 후보와 동일하게 관찰했으나 기준 캡처를 이번에 새로 만들지 않아 신규/기존 판정은 미확인이다.

캡처:

- `/tmp/n13-step1-artifacts-integ-1-95a355cc/screenshots/desktop-chromium/n14-b-kr-sse.png`
- `/tmp/n13-step1-artifacts-integ-1-95a355cc/screenshots/desktop-chromium/n14-b-us-closed.png`
- `/tmp/n13-step1-artifacts-integ-1-95a355cc/screenshots/mobile-chromium/n14-b-kr-sse.png`
- `/tmp/n13-step1-artifacts-integ-1-95a355cc/screenshots/mobile-chromium/n14-b-us-closed.png`

## 7. 자원 정리·미확인

- Redis DB 15 `DBSIZE=0`, `mtd-test-redis-integ1` 제거, 잔존 0. `/tmp/integ-1-redis-cleanup.log`.
- 임시 node_modules symlink 4개와 보존 fixture symlink를 제거했고 `integ-1` worktree는 clean이다.
- 미확인: 최종 SHA `6d374245`에서 full 전체 완주, full에서 미도달한 단계의 최종 후보 직접 실행, `.env`를 요구하는 compose 계약, 운영 데이터/운영 Redis/실브로커/실계좌, push·배포.
- 따라서 이 보고 시점에는 main fast-forward와 CHANGELOG 커밋을 하지 않았다. Claude/Astra가 미도달 단계와 full 재실행 정책을 판정한 뒤 후속 지시가 필요하다.

Codx

## 추가 항목 통합 2차-c — persistence·Clippy 차단 수리와 full 1회 · 2026-09-21

**main fast-forward: 아니오. main `7669acdd63183362a2f12657a65ec8929ecc88a4`, 주 작업 공간 `HEAD=main` 복귀.**

- 실행자: Codx (Sol, 통합 담당). 기준은 `integ-2` `09b71cb9cc876a9a69d9d4b093333d59a9d54382`, 수리 commit은 `31be1a3538f06bd9afd2a14147bf36356b4205c7` (`수리: 2차 통합 persistence와 Clippy 차단을 해소한다`)이다. 수리 뒤 worktree는 clean이다.
- 주 작업 공간에서 수리 SHA를 `git checkout --detach`로 꺼냈고 exact-name Redis `mtd-test-redis-integ2c`, `127.0.0.1:6408`, DB 15만 사용해 `REDIS_TEST_URL=redis://127.0.0.1:6408/15 bash scripts/validate-all.sh --full`을 정확히 1회 실행했다. `.env`, 운영 Redis, 실주문, push·배포에는 접근하지 않았다.
- full exit 1이므로 조건부 CHANGELOG 요약 commit을 만들지 않았고 `git merge --ff-only`도 실행하지 않았다.

### freshness fixture 대 persistence 계약 판정

판정은 **W-R04의 새 typed/byte-chain persistence 계약이 맞고, fixture만의 낡은 기대가 아니라 제품의 full-checkpoint receipt 갱신 경로가 빠진 결함**이다.

`WorkspacePersistenceHead`는 직렬화하지 않는 process-local receipt이며 다음 delta의 raw hash, typed hash, byte-chain hash, record count를 증명한다. 문제 fixture는 메모리 workspace를 바꾼 뒤 raw `save_workspace_file`로 full checkpoint를 저장하고도 이전 receipt를 계속 보유했다. 같은 경로가 제품의 `watch_bot/manager_api.rs` startup recovery에도 있었다. startup이 workspace를 보정해 full 저장한 뒤 stale receipt가 든 객체를 manager에 다시 넣으므로 다음 정상 delta가 `workspace cached typed precondition mismatch`로 거부됐다. 따라서 fixture만 완화하면 실제 startup 경로가 남고, typed precondition을 완화하면 W-R04의 same-count replacement·branch 방어를 약화한다.

수리는 full checkpoint를 실제 저장할 exact raw JSON, typed hash, pretty-byte base-chain hash로 먼저 계산하고 저장 성공 뒤에만 process-local receipt를 교체하는 `save_workspace_file_with_head`를 추가했다. manager startup, freshness의 retained workspace 저장, base 부재 delta 경로를 이 API로 연결했다. 실패 뒤 메모리 복구가 이미 전진한 디스크를 가리키지 않도록 receipt 갱신은 durable save 성공 뒤에만 한다. raw snapshot helper는 retained mutable workspace가 아닌 기존 immutable/test 용도로 유지했다. 새 회귀 `full_checkpoint_refreshes_typed_head_before_next_delta`가 full checkpoint 다음 delta와 reload를 검증한다.

| 검사 | 선택·결과 | 원로그 |
|---|---:|---|
| 문제 freshness exact | 1/1 통과, broker request 0 | `/tmp/integ-2c-freshness.log` |
| 새 persistence exact | 1/1 통과 | `/tmp/integ-2c-persistence.log` |

### Clippy 199/181 분류와 수리

baseline은 올리지 않았다. `too_many_arguments`는 실제 요청 구조체로, `large_enum_variant`는 실제 `Box`로 수리했다. 이번 dead code는 의도적으로 미배선된 production 경계가 아니라 test helper였으므로 새 허용목록을 등록하지 않고 `#[cfg(test)]`로 경계를 바로잡았다. 기존 exact 허용목록의 W-A1 7항목은 이제 stale이므로 삭제했고 wildcard는 추가하지 않았다. 허용목록 계약은 52에서 45 exact 항목으로 갱신했으며 stale 항목 0이다.

| 분류 | 파일·심볼 | 처리 |
|---|---|---|
| `too_many_arguments` 1 | `candle_store.rs::fetch_chart_candles_for_update` | `ChartUpdateRequest` |
| `too_many_arguments` 4 | `ls_coordinator.rs::{execute_capped, execute_windowed, execute_windowed_capped, execute_with_window}` | `ExecuteInput` 하나의 typed 실행 경계로 통합 |
| `too_many_arguments` 3 | `ls_rest.rs::{send_coordinated, post_overseas_chart, call_tr_page_lane}` | `CoordinatedRequest`, `OverseasChartRequest`, `TrPageRequest` |
| `too_many_arguments` 1 | `series_fetch.rs::build_runtime_series_context_for_symbol_with_feed_batch` | `RuntimeSeriesContextRequest` |
| `too_many_arguments` 2 | `us_candle_store.rs::{fetch_daily, update_symbol_period}` | `DailyFetchRequest`, `UpdatePeriodRequest` |
| `too_many_arguments` 2 | `weekend_period_queue.rs::{retry_confirmed_period_if_present, isolate_confirmed_period_if_present}` | `ConfirmedPeriodTransition`; 이미 수리된 `Admission`에는 새 변경 없음 |
| `large_enum_variant` 1 | `watch_bot/decision.rs::ResolvedJobRuntime::Graph` | 큰 variant payload `Box` |
| `large_enum_variant` 1 | `watch_bot/quote_runtime.rs::SseFrame::Tick` | 큰 tick payload `Box` |
| `large_enum_variant` 1 | `main.rs::ResolvedExecuteRuntime::Graph` | 큰 variant payload `Box` |
| `dead_code` 1 | `n16_writer_receipt_adapter.rs::consume_writer_receipt_files` | test-only helper로 `#[cfg(test)]`; 새 allowlist 없음 |
| `dead_code` 1 | `n16_writer_receipt_adapter.rs::consume_writer_receipt_with_reader` | test-only helper로 `#[cfg(test)]`; 새 allowlist 없음 |
| `dead_code` 1 | `session.rs::hms` | test-only helper로 `#[cfg(test)]`; 새 allowlist 없음 |
| `dead_code` 1 | `session.rs::MarketSession::from_seconds` | test-only helper로 `#[cfg(test)]`; 새 allowlist 없음 |
| `dead_code` 1 | `weekend_period_queue.rs::{admission, retry, snapshot}` diagnostic | test inspection API로 `#[cfg(test)]`; 새 allowlist 없음 |
| 부수 `unused_imports` 1 | `series_fetch.rs::BTreeMap` | test import만 `#[cfg(test)]` |
| stale exact allowlist 7 | W-A1 receipt adapter의 이전 준비 심볼 | 실제 production 배선·test 경계 변화에 맞춰 삭제; architecture 기대 52→45 |

고정 SHA의 exact Clippy는 `actual=177`, `allowed=181`, dead-code exact 45, `too_many_arguments=37/37`, `large_enum_variant=0/3`, 신규·증가 0, exit 0이다. 허용목록 계약은 10/10 통과했다. 원로그는 `/tmp/integ-2c-clippy.log`, raw JSON은 `/tmp/integ-2c-cargo-clippy.jsonl`, 계약 검사는 `/tmp/integ-2c-warning-contract.log`다.

### full 1회 단계표

| 단계 | 선택·결과 | 판정 |
|---|---:|---|
| 저장소 계약 정본 | architecture 288/288, backtester 306/306 | 통과 |
| N18 주문 전송 경계·이미지 정책 | source files 3,745, failures 0 | 통과. 권한 제한 runtime data 경고는 명시적 비소스 경계이며 scanner 결과 실패 0 |
| broker/context 인덱스 | 23 files, 31 routes | 통과 |
| 캔들스토어 무결성 | quiet 단계, 개별 선택 수 미출력 | 통과 종료; 선택 수 미확인 |
| env 계약 | root 155, tradingagents 45, backtester 4, 보존 미참조 0 | 통과 |
| generated drift | manifest 91 files, diff 0 | 통과 |
| strict timezone | 11 suites × 4존 | 전 suite·전 존 통과 |
| shell tests | candle-quality 3 fixture 결과, upstream 35/35, NXT archive와 US keepalive 각 script 1 | 통과 |
| Rust 전체 | 1,231 passed, 3 ignored, 0 failed | 통과. 새 persistence와 freshness 사례 포함 |
| P0 startup recovery | child exact 각 1과 actual-server 시나리오 | 통과 |
| Rust Clippy | actual 177/allowed 181, exact allowlist 45 | 통과 |
| N17 writer authority Redis | selected/completed 29/29 | 통과 |
| Go 5모듈 | order-guard, gateway, coordinator, feed, screener | 통과 |
| TradingAgents Ruff | actual 0/allowed 0 | 통과 |
| TypeScript 3패키지 | 각 `tsc --noEmit` 단계 종료 | 통과 |
| E2E discovery | 268 tests / 30 files | 통과 |
| strategy-builder frontend unit | 691 tests 중 690 pass, 1 fail | **실패**, full exit 1 |

full 원로그는 `/tmp/integ-2c-full.log`이며 첫 줄에 대상 SHA, 명령, 선택 범위, exit 1이 있다.

### 잔여 실패·통합 판정

실패는 `N17 actual Go expired response withdraws both authority layers and cache` 한 건이다. `api-gateway-go/handlers/testdata/n17-expired-overseas.json`의 persistence identity 여섯 필드가 빈 문자열이라 현재 엄격 decoder는 구조 자체를 `invalid_metadata`로 거부하지만 test는 `identity_mismatch`를 기대했다. 2차-c 수리 diff에는 이 fixture, decoder, test 경로가 없으므로 이번 두 차단 수리의 회귀는 아니다. 다만 지시된 full은 1회뿐이라 main/이전 후보에서의 발생 시점과 fixture·기대값 중 어느 쪽을 고쳐야 하는지는 미확인으로 남긴다. 계약을 임의로 약화하거나 범위 밖 fixture를 추가 수리하지 않았다.

full 실패 조건에 따라 CHANGELOG의 W-R04·W-N10P·W-IJ·W-E·W-A1·W-D·W-N7S9·W-N18S 요약은 작성·commit하지 않았고 main ff도 하지 않았다. `integ-2`는 수리 commit `31be1a35`에 보존했다.

### 상태 보존·자원 정리·미확인

- 시작 주 작업 공간은 main `7669acdd`, 지정 문서 5건 `M`이었다. 종료도 같은 main과 같은 5건 `M`이며 stage·commit하지 않았다. `agent-dispatch-runbook.md`와 `deployment-runbook.md` 해시는 동일하다. 장시간 full 실행 중 별도 동시 변경으로 `CLAUDE.md`, `backlog.md`, `review-notes.md` 해시는 시작값과 달라졌으며 본 작업은 그 내용을 편집·복구·stage하지 않고 현재 변경을 그대로 보존했다. 시작/종료 증거는 `/tmp/integ-2c-start-status.log`, `/tmp/integ-2c-end-status.log`다.
- Redis DB 15는 종료 전 `DBSIZE=0`이었고 exact container를 stop/remove했다. exact-name 잔존 0이며 `/tmp/integ-2c-redis-start.log`, `/tmp/integ-2c-redis-stop.log`에 있다. 운영 Redis와 `FLUSHDB`는 사용하지 않았다.
- 각 `.log` 첫 줄은 대상 SHA·명령·선택 수·exit를 기록한다. push·배포는 실행하지 않았다.
- 미확인: N17 frontend fixture/기대 계약의 정본과 최초 발생 시점, quiet candle-store 선택 수, 운영 데이터·운영 Redis·실브로커·실계좌, push·배포.

Codx

## 2차-b — 잔여 검증 결함 수리·주 작업 공간 full · 2026-09-21

- **main fast-forward 실행: 아니오. main `7669acdd63183362a2f12657a65ec8929ecc88a4`, 주 작업 공간 `HEAD=main` 복귀, 지정 미커밋 문서 5건 모두 `M` 상태와 시작 SHA-256으로 보존.**
- 실행자: Codx (Sol, 통합 담당 2차-b). 기준 후보 `96265dc8c4627742f5d98af53239dcea15c4a66a`, 수리 후보/커밋 `09b71cb9cc876a9a69d9d4b093333d59a9d54382` (`테스트: 2차 통합 검증 환경 의존을 제거한다`). `integ-2`는 수리 커밋에서 clean이다.
- `.env`를 읽거나 수정·출력하지 않았고 운영 Redis 6379, `FLUSHDB`, 실주문, push·배포에 접근하지 않았다. 본 `docs/jobs` 보고서만 지시된 예외로 수정했고 commit하지 않았다.

### 세 결함 수리와 원인 판정

1. gateway E0 두 측정은 `REDIS_TEST_URL`의 포트를 재구성하거나 6420으로 고정하지 않고 그대로 사용한다. loopback·DB 15 조건만 검사하며 불충족이면 실제 사유와 관측 addr/DB를 남기고 skip한다. 별도 6407/DB15 컨테이너에서 `TestN14E0TransportMeasure`와 `TestN14E0MaxCombinationMeasure` 2/2가 실제 실행·통과했다(`/tmp/integ-2b-gateway-e0-6407-final.log`). DB14 반례는 0건 통과로 세지 않고 2건 모두 사유 있는 skip임을 확인했다(`/tmp/integ-2b-gateway-e0-skip-guard-final.log`). 첫 Go 시도는 read-only 기본 build cache로 선택 0·exit 1이라 증거에서 제외했다(`/tmp/integ-2b-gateway-e0-6407.log`).
2. `series_fetch` 계열 테스트 helper는 `MARKET_CANDLE_BATCH_POLICY_JSON`을 설정하지 않고 `fixture_batch_policy()`를 `fetch_feed_minute_candles_batch_with_policy`에 직접 주입한 뒤 실제 소비자에 전달한다. 환경변수를 제거한 focused는 73/73, 4TZ는 각 73/73 통과했다(`/tmp/integ-2b-rust-series-fixture-final.log`, `/tmp/integ-2b-rust-series-4tz-final.log`). 제품의 미설정 503 계약과 환경변수 reader는 바꾸지 않았다.
3. `n14_e_cycle_deadline_is_distinct_from_chunk_deadline`은 제품 시간대 결함이 아니라 테스트 시계 가정 결함이다. 수정 전 exact를 UTC·서울·뉴욕·키리티마티 각 20회, 총 80/80 통과해 시간대 의존을 배제했다(`/tmp/integ-2b-deadline-repro.log`). 반면 전체 병렬 부하에서는 50ms chunk 한계 안의 10ms 실시간 sleep이 지연돼 chunk 오류가 cycle 오류 기대를 가릴 수 있었다. 응답 50ms, chunk 500ms, 40개 순차 chunk로 chunk/cycle 여유를 분리했다. 가상 시계 첫 시도는 loopback HTTP driver에서 outer timeout을 재현하지 못해 19/20·exit 101이었고 통과 증거로 쓰지 않았다(`/tmp/integ-2b-rust-n14-focused.log`). 최종 `n14_e_batch_tests`는 20/20, `series_fetch` 4TZ는 각 73/73 통과했다(`/tmp/integ-2b-rust-n14-focused-final.log`, `/tmp/integ-2b-rust-series-4tz-final.log`).

### `validate-all.sh --full` 정확히 1회

주 작업 공간에서 `git checkout --detach 09b71cb9` 후 exact-name Redis `mtd-test-redis-integ2b`, `127.0.0.1:6406`, DB 15로 `REDIS_TEST_URL`을 지정했다. `bash scripts/validate-all.sh --full`은 정확히 한 번 실행했고 자연 종료 exit 1이다(`/tmp/integ-2b-full.log`).

| full 단계 | 처리·선택 수 | 결과·exit |
|---|---:|---|
| 저장소 계약 정본 | architecture 288, backtester 306 | 288/288, 306/306 통과; exit 0 |
| N18 주문 전송 경계·이미지 정책 | source files 3,745 | failures 0; exit 0 |
| broker/context 인덱스 | 23 files, 31 routes | 통과; exit 0 |
| 캔들스토어 무결성 | quiet 단계 완료; 종료 뒤 CSV 97,143개 직접 대조 | 통과; 단계 자체 선택 수 미출력 |
| Track 6 env 계약 | root 155, tradingagents 45, backtester 4, 보존 미참조 0 | 통과; exit 0 |
| Track 9 생성물 드리프트 | manifest 91 files | diff 0; exit 0 |
| strict 4TZ | 11 suites × 4존. feed·gateway·screener·context·agents·backtester·keepalive·nxt-calendar·context-full·agents-full 40/40 suite-zone 통과 | engine만 각 존 동일 1건 실패; strict/full exit 1 |
| shell 4종·Rust 전체·P0 startup recovery·Clippy·N17 writer gate·Go 5모듈·Ruff·TypeScript·E2E discovery·frontend unit | 0, 미도달 | strict의 `set -e` 종료; 통과로 기록하지 않음 |

gateway는 6406/DB15를 사용하는 full의 네 존에서 모두 통과했다. 소스 조건상 해당 URL은 skip 경로가 아니며, 별도 6407 실측 2/2와 함께 포트 하드코딩 제거를 확인했다. engine의 원래 `series_fetch` 5건과 Asia/Seoul 전용 deadline 실패는 더 이상 나타나지 않았다.

### 실패 분류·Clippy 직접 판정

| 분류 | 항목·근거 | 처리 |
|---|---|---|
| (a) 기존 | 이번 full에서 main 기존 실패로 확정한 항목 없음 | 없음 |
| (c) 2차 통합 후보 잠복 fixture 결함(2차-b 수리 신규 아님) | `watch_bot::freshness::tests::n7f_evaluation_cycle_with_mock_gateway_never_sends_a_broker_request`가 4존 동일 실패. exact 재현은 `workspace cached typed precondition mismatch`이며, 9월 6일 fixture가 in-memory workspace에 job을 직접 추가한 뒤 `save_workspace_file`을 호출해 W-R04 typed persistence head를 갱신하지 않는다. `96265dc8..09b71cb9`의 runtime/persistence/freshness diff는 0이고 두 테스트 파일만 바뀌었다 | 미수리. full 실패·ff 차단. `/tmp/integ-2b-freshness-diagnostic.log` |
| (c) 2차 통합 후보 Clippy gate 잔여(2차-b 수리 신규 아님) | full은 Clippy 미도달. 동일 SHA 직접 checker는 actual 199/allowed 181, `too_many_arguments` 50/37·`dead_code` 5/0·`unused_imports` 1/0으로 exit 1 | 미수리. `/tmp/integ-2b-clippy.log` |

`weekend_period_queue::Admission` 자체는 **해소 확인**이다. `Admitted.item`이 `Box<PeriodQueueItem>`이고 `clippy::large_enum_variant`는 actual 3/allowed 3이며 Admission 진단은 없다. Clippy 전체 실패를 Admission 잔여로 오분류하지 않는다.

### 통합 판정·정리·미확인

- full과 Clippy gate가 통과하지 않아 CHANGELOG 요약 커밋을 만들지 않았고 `main` fast-forward도 실행하지 않았다. main은 `7669acdd` 그대로이며 push·배포도 없다.
- Redis DB 15는 종료 전 `DBSIZE=0`이었고 `mtd-test-redis-integ2b`를 제거했으며 exact-name 잔존은 0이다(`/tmp/integ-2b-redis-cleanup.log`). focused용 `mtd-test-redis-integ2b-focused`도 앞서 DB15 0·제거·잔존 0을 확인했다(`/tmp/integ-2b-redis-focused-cleanup.log`).
- 시작/복귀 증거: `/tmp/integ-2b-start-status.log`, `/tmp/integ-2b-primary-detach.log`, `/tmp/integ-2b-main-return.log`. 보호 문서 5건의 종료 SHA-256은 시작값 `CLAUDE.md 587dfde8…`, `agent-dispatch-runbook 6df6fe01…`, `backlog 188fd3d7…`, `deployment-runbook 715d852a…`, `review-notes 52dab919…`와 같다.
- 원로그는 위 경로 외 `/tmp/integ-2b-redis-start.log`, `/tmp/integ-2b-redis-cleanup.log`, `/tmp/integ-2b-clippy.log`에 있고 모두 첫 줄에 대상 SHA·명령·선택·exit가 있다. full은 정확히 1회뿐이다.
- 미확인: strict 이후 full 단계의 실제 실행 결과, 위 freshness fixture와 Clippy 전체 잔여의 수리·재full, 운영 데이터·운영 Redis·실브로커·실계좌, CHANGELOG 취합, main ff, push·배포.

Codx

## 2차 — 확정 통합 실행 · 2026-09-21

- **main fast-forward 실행: 아니오. main `7669acdd63183362a2f12657a65ec8929ecc88a4`, 주 작업 공간 `HEAD=main` 복귀, 지정 미커밋 문서 5건 모두 `M` 상태와 시작 SHA-256으로 보존.**
- 실행자: Codx (Sol, 통합 담당 2차). 기준 `7669acdd63183362a2f12657a65ec8929ecc88a4`, 최초 병합 후보 `44b3c6bc3cc86eb6bf24d592e11e0e5458611082`, 통합 계약 수리 후보 `96265dc8c4627742f5d98af53239dcea15c4a66a`.
- worktree/branch: `/home/better0101/projects/mytradingdesk/.worktrees/integ-2`, `integ-2`. `.env`를 읽거나 수정·출력하지 않았고 운영 Redis 6379, `FLUSHDB`, 실주문, push·배포에 접근하지 않았다.
- 주 작업 공간 시작·종료 상태는 `/tmp/integ-2-primary-start-status.log`, `/tmp/integ-2-final-status.log`에 남겼다. `docs/agent-dispatch-runbook.md`, `docs/backlog.md`, `docs/review-notes.md`, `docs/deployment-runbook.md`, `CLAUDE.md`의 종료 해시는 각각 `6df6fe01…`, `188fd3d7…`, `52dab919…`, `715d852a…`, `587dfde8…`로 시작값과 같다. 본 `docs/jobs` 보고서만 지시된 예외로 수정했고 commit하지 않았다.

### 병합 순서·충돌

| 순서 | 고정 입력 | merge commit | 충돌·판정 |
|---:|---|---|---|
| 1 | W-R04 `d8d95c96` | `b3a2af39` | `tests/architecture/ls_coordinator_contracts.py`: main의 `data` 제외와 W-R04의 repository-relative 판정을 함께 보존 |
| 2 | W-N10P `d7bc4f22` | `be178823` | 없음 |
| 3 | W-IJ `fdb56927` | `dab185b1` | 없음 |
| 4 | W-A1-4 `e36ced32` | `d5d99fed` | 없음. W-E와 W-A1 포함 확인 |
| 5 | W-N7S9-2 `43b9d998` | `e409f02d` | `ingestion_observability.rs` 설명 통합, `persistence_coverage.rs`는 W-A1 typed `HistoryIdentity`와 W-N7S9의 `3m`을 함께 보존, `DeskMobileSymbol.tsx`는 W-IJ `eventPrice`와 W-N7S9 `persistenceCoverage`를 함께 보존. W-D 포함 확인 |
| 6 | W-N18S `76179ad9` | `44b3c6bc` | 없음 |

W-E, W-A1, W-D는 포함 관계 때문에 별도 병합하지 않았고 W-N15는 제외했다. 포함/제외 판정은 고정 SHA ancestry로 확인했다.

### 무효화 검사·브랜치 결과 재사용

| 검사 | 선택·결과 | 원로그 |
|---|---|---|
| Rust 지정 필터 11묶음 | 최초 284건 중 274 통과·10 실패, exit 1. 실패는 `series_fetch::tests` 35건 중 W-E fixture batch policy가 없는 10건뿐이었다. 같은 필터를 지시된 fixture policy로 재실행해 35/35 통과했고, 나머지 10묶음 249/249는 최초 실행에서 통과 | `/tmp/integ-2-rust-focused.log`, `/tmp/integ-2-rust-series-fetch-policy.log` |
| W-N10P tool `n10p_` | 전용 branch cache를 사용해 6/6 통과. 최초 global Cargo cache 시도는 read-only cache의 `cfg-if 1.0.5` 부재로 선택 0·exit 101이어서 결과로 사용하지 않음 | `/tmp/integ-2-n10p.log`, 최초 실패 `/tmp/integ-2-n10p-first.log` |
| gateway `TestN14I|TestN14B|TestN14E|TestN18|TestKiwoom|TestOrder` | 120 선택, 118 통과·E0 측정 2 skip, exit 0. E0 두 건은 테스트가 강제하는 별도 격리 Redis `127.0.0.1:6420/15`에서 2/2 통과 후 컨테이너 제거 | `/tmp/integ-2-gateway-focused.log`, `/tmp/integ-2-gateway-e0.log`, `/tmp/integ-2-gateway-e0-redis-cleanup.log` |
| feed 전체 | 299 선택, 299/299 통과 | `/tmp/integ-2-feed.log` |
| writer authority Redis 경계 | 1/1 통과 | `/tmp/integ-2-writer-authority.log` |
| generated drift | manifest 91 files, diff 0 | `/tmp/integ-2-generated-drift.log` |
| retired-code repo-wide 계약 | 2/2 통과 | `/tmp/integ-2-retired-code-contract.log` |

브랜치별 기존 결과는 대상 blob 대조로만 재사용했다. W-R04는 8개 대상 중 7개 exact·1개 무효화, W-N10P 12/12 exact, W-IJ 38개 중 32 exact·6 무효화, W-A1-4 132/132 exact, W-N7S9 46개 중 35 exact·11 무효화, W-N18S 39개 중 37 exact·2 무효화다. 무효화된 경로는 위 focused와 E2E로 새 실행했고 대조 원문은 `/tmp/integ-2-branch-reuse.log`에 있다.

### full 실행·통합 수리

주 작업 공간에서 각 후보를 `git checkout --detach`로 꺼내고 `REDIS_TEST_URL=redis://127.0.0.1:6405/15`와 exact-name 컨테이너 `mtd-test-redis-integ2`만 사용했다.

| 실행/단계 | 선택·결과 | 판정 |
|---|---|---|
| 최초 full, `44b3c6bc` | architecture 288 중 285 통과·3 실패, exit 1 | compose exact volume 1건, historical source allowlist 1건, watch-bot write counter 1건이 통합 신규 (c) |
| 통합 수리 focused | 최초 3건 중 2 통과·compose 1 실패(LS feed writer-authority mount 누락); 기대값 추가 뒤 compose 1/1 통과 | 최종 세 계약은 후속 full의 architecture 288/288로 함께 확인 |
| 재full 저장소 계약 | architecture 288/288, backtester 306/306 | 통과 |
| N18 주문 경계·이미지 정책 | source files 3,745, failures 0 | 통과 |
| broker/context 인덱스 | 23 files, 31 routes | 통과 |
| 캔들스토어 무결성 | quiet 단계 완료, 개별 선택 수 미출력 | 통과로 종료했으나 선택 수는 미확인 |
| env 계약 | root 155, tradingagents 45, backtester 4, 보존 미참조 0 | 통과 |
| generated drift | manifest 91 files, diff 0; domestic mirror, N16 bundle, TR 334, handlers, SDK, websocket metadata, OpenAPI, frontend shared 포함 | 통과 |
| strict timezone | 11 suites × 4존. feed/screener/context/agents/backtester/keepalive/nxt-calendar/context-full/agents-full은 전 존 통과. gateway와 engine은 전 존 실패 | full exit 1 |
| strict 이후 shell·Rust 전체·startup recovery·Clippy·writer gate·Go·Ruff·TypeScript·E2E discovery·frontend unit | 0, 미도달 | strict의 `set -e` 종료. 통과로 기록하지 않음 |

최초 실패 3건은 `tests/architecture/compose_contracts.py`, `historical_source_boundary.py`, `watch_bot_wiring.py`의 실제 병합 결과를 반영해 수리하고 `96265dc8c4627742f5d98af53239dcea15c4a66a` (`테스트: 2차 통합 계약 허용목록을 맞춘다`)로 commit했다. 최초 full은 `/tmp/integ-2-full.log`, 수리 focused는 `/tmp/integ-2-architecture-repair.log`와 `/tmp/integ-2-compose-repair-final.log`, 허용된 두 번째 full은 `/tmp/integ-2-full-postrepair.log`다. 지시된 수리 후 재실행 1회를 이미 사용했으므로 세 번째 full은 실행하지 않았다.

### 실패 분류

| 분류 | 항목·근거 | 처리 |
|---|---|---|
| (a) 기존 | 이번 두 full에서 기존 실패로 확정한 항목 없음 | 없음 |
| (b) 알려진 잔여 | `weekend_period_queue::Admission` Clippy는 W-D의 `Box` 변경이 후보에 포함됐지만 strict에서 먼저 종료해 Clippy 단계가 미도달했다. 따라서 이번 후보에서 잔여로 재현되지는 않았고 해소 여부도 직접 확정하지 못했다 | 미확인으로 이월; 실패로 가장하지 않음 |
| (c) 통합 신규 — 수리 완료 | 최초 architecture 3건 | commit `96265dc8`; 재full 288/288 통과 |
| (c) 통합 신규 — 잔여 | gateway E0 두 측정 테스트가 full Redis `6405/15`를 거부하고 `6420/15`만 허용한다. exact E0는 6420에서 2/2 통과했지만 full의 네 존에서는 같은 두 건이 실패했다 | full/E0 격리 포트 계약 연결 필요 |
| (c) 통합 신규 — 잔여 | engine은 W-E `MARKET_CANDLE_BATCH_POLICY_JSON` fixture가 strict runner에 전달되지 않아 `series_fetch`가 네 존에서 실패했고, Asia/Seoul에서는 `n14_e_cycle_deadline_is_distinct_from_chunk_deadline`도 1건 나타났다. 직접 focused는 policy 포함 `series_fetch` 35/35, `n14_e_` 21/21 통과했다 | strict runner fixture 전달과 deadline 안정성 재검증 필요 |

gateway의 6405 재현은 `/tmp/integ-2-gateway-focused-wrong-redis.log`에 `isolated E0 requires redis://127.0.0.1:6420/15`로 남겼다. 남은 (c) 때문에 full 통과 조건을 충족하지 못해 제품/러너를 더 수정하거나 main으로 ff하지 않았다.

### E2E·캡처 실제 열람

- 후보: commit `96265dc8c4627742f5d98af53239dcea15c4a66a`, tree `1cbf5d194529048a3a2cd808b484694f07775743`; desktop/mobile manifest의 expected·verified SHA/tree가 모두 일치했다.
- 선택: N14 B 2건, N14 I/J 1건, N18 aftermarket 5건, N7S9 coordinate retry 2건 = 장치별 10건. desktop 10/10, mobile 10/10 통과. 목록/실행 로그는 `/tmp/integ-2-e2e-desktop-list.log`, `/tmp/integ-2-e2e-mobile-list.log`, `/tmp/integ-2-e2e-desktop.log`, `/tmp/integ-2-e2e-mobile.log`.
- 네트워크: 양쪽 모두 API forward, unexpected, external, broker, order-send가 0이고 denied API 목록도 비어 있다.
- 캡처 14장을 모두 실제 열람했다. N14 B의 국장 SSE 체결·미장 휴장 공식 종가, N14 I/J의 폐장 추정 가격/방향, N18의 장축·지원 미확인·light/dark·legacy/schedule 표현은 해당 장치에서 확인됐다. mobile N7S9 캡처는 넓은 표의 재시도 버튼을 `scrollIntoViewIfNeeded`한 가로 스크롤 위치라 좌측 내용이 잘려 보인다. 기능 단언은 통과했지만 모바일 표 전체 가독성은 별도 미확인이다.

산출물 루트:

- desktop: `/tmp/n13-step1-artifacts/integ-2-96265dc8/desktop` — PNG 8장
- mobile: `/tmp/n13-step1-artifacts/integ-2-96265dc8/mobile` — PNG 6장

### 신규 commit·정리·미확인

- 신규 commit은 통합 계약 수리 `96265dc8c4627742f5d98af53239dcea15c4a66a` 1건이다. full 실패로 조건부 CHANGELOG 요약 commit은 만들지 않았고, main도 ff하지 않았다.
- 격리 Redis DB 15는 종료 전 `DBSIZE=0`이었고 `mtd-test-redis-integ2`를 제거했다. E0용 임시 컨테이너도 앞서 제거돼 exact-name 잔존은 0이다. `/tmp/integ-2-redis-cleanup.log`.
- 미확인: strict 이후 full 단계 전체, 현재 후보의 Clippy와 `Admission` 해소 직접 판정, engine deadline의 strict 재현 안정성, mobile N7S9 표 전체 가독성, 운영 데이터·운영 Redis·실브로커·실계좌, push·배포.
- `integ-2`는 `96265dc8`에서 clean으로 보존했다. 주 작업 공간은 `main` `7669acdd`로 복귀했고 push·배포는 실행하지 않았다.

Codx

## 1차-b — 최종 후보 full 재검증 · 2026-09-21

- 실행자: Codx (Sol, 통합 담당 1차-b)
- 대상: `integ-1` / `6d374245283d1080e00c04155e8d660989515eb3`; 시작 시 tracked·untracked 상태와 index 모두 clean.
- 격리 환경: Redis `mtd-test-redis-integ1b`, `127.0.0.1:6402`, DB 15; `CARGO_TARGET_DIR=/tmp/mtd-integ-1-target`, `CARGO_BUILD_JOBS=6`, `GOCACHE=/tmp/mtd-integ-1-go-cache`(`MTD_GO_CACHE`도 같은 값).
- `.env`는 직접 읽거나 수정·출력하지 않았고 env 계약 검사에만 맡겼다. 주 작업 공간의 사용자 문서 변경 3건도 건드리지 않았다.

### full 실행과 단계별 결과

최초 호출은 검사 진입 전 검증용 Python 사전조건에서 exit 2로 종료했다. 통합 worktree에 `.venv-tests`가 없어서였으며 선택·실행된 검사는 0건이다(`/tmp/integ-1b-full-1.log`). 기존 1차와 동일한 주 작업 공간 검증 Python을 `MTD_TEST_PYTHON`으로 명시한 뒤 substantive full을 1회 실행했다(`/tmp/integ-1b-full.log`). 두 로그의 첫 줄은 모두 대상 SHA `6d374245283d1080e00c04155e8d660989515eb3`다.

명령:

`MTD_TEST_PYTHON=/home/better0101/projects/mytradingdesk/.venv-tests/bin/python REDIS_TEST_URL=redis://127.0.0.1:6402/15 CARGO_TARGET_DIR=/tmp/mtd-integ-1-target CARGO_BUILD_JOBS=6 GOCACHE=/tmp/mtd-integ-1-go-cache MTD_GO_CACHE=/tmp/mtd-integ-1-go-cache bash scripts/validate-all.sh --full`

| full 단계 | 처리·선택 수 | 결과·exit |
|---|---|---|
| 저장소 계약 정본 | architecture 286, backtester 306 | architecture 286/286 통과; backtester 297 통과·9 실패; 단계/full exit 1 |
| N18 주문 전송 경계·이미지 정책 | 0, 미도달 | 앞 단계의 `set -e` 종료 |
| 브로커 API 명세 인덱스 | 0, 미도달 | 동일 |
| context-service API 인덱스 | 0, 미도달 | 동일 |
| 캔들스토어 무결성 (전 자산군 재귀) | 0, 미도달 | 동일 |
| Track 6 env 계약 | 0, 미도달 | 동일 |
| Track 9 생성물 드리프트 | 0, 미도달 | 동일 |
| 시간대 행렬 전체 strict | 0, 미도달 | 동일 |
| shell: candle quality | 0, 미도달 | 동일 |
| shell: NXT archive | 0, 미도달 | 동일 |
| shell: upstream merge | 0, 미도달 | 동일 |
| shell: US keepalive | 0, 미도달 | 동일 |
| Rust 전체 | 0, 미도달 | 동일 |
| P0 startup recovery | 0, 미도달 | 동일 |
| Rust Clippy warning baseline | 0, 미도달 | 알려진 `weekend_period_queue::Admission` 1건도 이번 full에서는 직접 재확인하지 못함 |
| N17 writer authority Redis 경계 | 0, 미도달 | 동일 |
| Go 5모듈 | 0, 미도달 | 동일 |
| TradingAgents Ruff baseline | 0, 미도달 | 동일 |
| TypeScript 3패키지 | 0, 미도달 | 동일 |
| E2E test discovery | 0, 미도달 | 동일 |
| strategy-builder frontend unit | 0, 미도달 | 동일 |

### 실패 귀속

9건은 모두 `apps/open-trading-api/backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`의 `FileNotFoundError`다. 실패 테스트는 document executed evidence/전략 섹션/smoke/status mapping 계약 9종이다.

| 분류 | 판정·근거 | 처리 |
|---|---|---|
| (a) 범위 밖 기존 환경·fixture 실패 | 9건 전부. summary는 git 미추적이며 `.gitignore`의 `reports/` 규칙 대상이다. clean `integ-1`에는 없고 주 작업 공간에만 존재했다. `main` `91c5c617`과 후보의 `apps/open-trading-api/backtester` diff는 0이고, 해당 테스트도 통합 전 커밋부터 존재한다. 따라서 1차 병합으로 생긴 제품 회귀가 아니라 clean checkout에 evidence가 전달되지 않는 기존 검증 환경 결함이다. W-R01d/W-R02의 제품 실패 열거에는 없었던 별도 fixture 결함이다. | 지시상 (c)만 수리하므로 제품·검사기·fixture를 수정하거나 커밋하지 않음 |
| (b) 알려진 잔여 | `weekend_period_queue::Admission` large enum variant 1건 | Clippy 단계 미도달로 이번 full 직접 판정은 미확인; 기존 `/tmp/integ-1-clippy-postrepair.log`만 존재 |
| (c) 통합 신규 | 확인된 항목 0건 | 신규 수리 커밋 없음; (c) 수리 뒤 허용된 두 번째 full도 실행하지 않음 |

W-R01d/W-R02에 열거됐고 W-R03에서 수리된 N18 session·N7S9·M2·minute/feed·watch 계열은 이번 full이 Rust/TZ/Go 단계에 도달하지 못했으므로 잔존 여부를 새로 확인하지 못했다. 통과로 간주하지 않는다.

### E2E 재사용·통합 판정

- 1차 E2E 대상 `95a355ccbef9e3ecfe0b43b293b0380dc68a9189`에서 N14(B)는 desktop 2 + mobile 2, 실제 4/4 통과·exit 0이었다(`/tmp/integ-1-e2e.log`).
- `95a355cc..6d374245` 사이 E2E·strategy-builder frontend·frontend-shared source diff는 0이다. 전체 변경도 Rust `store_routes.rs`, `watch_bot.rs`, `watch_bot/evaluation.rs` 3파일뿐이다. 따라서 기존 N14(B) 4/4를 재사용했다. 대조 로그 `/tmp/integ-1b-e2e-reuse.log` 첫 줄은 최종 후보 SHA다.
- full이 알려진 잔여 (b) 외 전부 통과한 상태가 아니므로 main fast-forward는 **미실행**이다. main은 `91c5c617d7f52d2d24b22fdbd47da51ac3163dc5`에 남아 있다.
- 조건부 CHANGELOG 요약 커밋도 만들지 않았다. 최종 후보는 그대로 `6d374245283d1080e00c04155e8d660989515eb3`, 신규 수리 커밋 없음, push·배포 없음이다.

### 자원 정리·미확인

- Redis DB 15 `DBSIZE=0` 확인 뒤 `mtd-test-redis-integ1b`를 제거했고 잔존 컨테이너는 없다. `/tmp/integ-1b-redis-cleanup.log` 첫 줄은 대상 SHA다.
- 원로그: `/tmp/integ-1b-full.log`(substantive full), `/tmp/integ-1b-full-1.log`(검사 전 Python preflight 종료), `/tmp/integ-1b-e2e-reuse.log`, `/tmp/integ-1b-redis-cleanup.log`. 모두 첫 줄 `6d374245283d1080e00c04155e8d660989515eb3`.
- 미확인: 저장소 계약 뒤 모든 full 단계, 현재 후보의 Clippy 알려진 1건 직접 재판정, W-R03 수리 대상의 full 경로 재확인, 운영 데이터/운영 Redis/실브로커/실계좌, push·배포.

Codx

## 1차-c — 최종 후보 full 재실행 · 2026-09-21

- 실행자: Codx (Sol, 통합 담당 1차-c)
- 최초 후보: `6d374245283d1080e00c04155e8d660989515eb3`; 수리 후보: `7df6627360417618de8c8d0c60448e86c6b1711c`.
- 격리 환경: Redis `mtd-test-redis-integ1c`, `127.0.0.1:6403`, DB 15; `MTD_TEST_PYTHON=/home/better0101/projects/mytradingdesk/.venv-tests/bin/python`, `CARGO_TARGET_DIR=/tmp/mtd-integ-1-target`, `CARGO_BUILD_JOBS=6`, `GOCACHE=MTD_GO_CACHE=/tmp/mtd-integ-1-go-cache`.
- `.env`는 직접 읽거나 수정·출력하지 않았다. 운영 Redis·실주문·push에 접근하지 않았고 주 작업 공간의 문서 변경 3건도 보존했다.

### 실행과 단계별 결과

최초 full은 저장소 계약 architecture 286/286와 backtester 306/306을 통과한 뒤 strict TZ engine UTC에서 N13-F1 이력 권위 gate와 기존 N17 HTTP fixture가 어긋나 503을 반환하는 (c)를 확인했다. 동일 장기 테스트의 남은 존 반복을 중단해 exit 130으로 기록했다(`/tmp/integ-1c-full.log`). 제품 proof gate를 우회하지 않고 합성 calendar와 non-empty canonical D/W/1m history를 fixture에 추가했다. N17 묶음 13/13 통과 뒤 `7df66273`으로 별도 커밋하고 두 번째 full을 자연 종료까지 실행했다(`/tmp/integ-1c-full-postrepair.log`, exit 1).

| full 단계 | 처리·선택 수 | 결과·exit |
|---|---:|---|
| 저장소 계약 정본 | architecture 286, backtester 306 | 286/286, 306/306 통과; exit 0 |
| N18 주문 전송 경계·이미지 정책 | repo files 3,721 | failures 0; exit 0 |
| 브로커 API 명세 인덱스 | files 23 | 통과; exit 0 |
| context-service API 인덱스 | routes 31 | 통과; exit 0 |
| 캔들스토어 무결성 (전 자산군 재귀) | 선택 0 (종료 후 동일 root 파일 목록 확인) | full 당시 quiet 출력에는 개별 선택 수 미노출; exit 0이나 실데이터 검증 미실행 |
| Track 6 env 계약 | root 155, tradingagents 45, backtester 4, 보존 미참조 0 | 통과; exit 0 |
| Track 9 생성물 드리프트 | manifest 89 files | diff 0, 통과; exit 0 |
| 시간대 행렬 전체 strict | 11 suites × (4존 + UTC 대조) = 55 호출; 개별 test 수 미노출 | engine 포함 7 suites 4존 통과; gateway·backtester·context-full·agents-full 실패, strict/full exit 1 |
| shell: candle quality | 0, 미도달 | TZ 단계의 `set -e` 종료 |
| shell: NXT archive | 0, 미도달 | 동일 |
| shell: upstream merge | 0, 미도달 | 동일 |
| shell: US keepalive | 0, 미도달 | 동일 |
| Rust 전체 | 0, 미도달 | 동일 |
| P0 startup recovery | 0, 미도달 | 동일 |
| Rust Clippy warning baseline | 0, 미도달 | 알려진 `weekend_period_queue::Admission` 1건 직접 재판정 못함 |
| N17 writer authority Redis 경계 | 0, 미도달 | 동일 |
| Go 5모듈 | 0, 미도달 | 동일 |
| TradingAgents Ruff baseline | 0, 미도달 | 동일 |
| TypeScript 3패키지 | 0, 미도달 | 동일 |
| E2E test discovery | 0, 미도달 | 동일 |
| strategy-builder frontend unit | 0, 미도달 | 동일 |

### 실패 분류

| 분류 | 항목·근거 | 처리 |
|---|---|---|
| (a) 범위 밖 기존 환경·fixture | gateway `TestN13U11Retained3mResponsesShowDateAndLimitDefect`가 4존 모두 실패했다. 1차에서 확인한 gitignored `u11-raw` fixture 부재이며 test/runtime의 해당 경로는 이번 수리와 무관하다. 러너가 TZ 결함으로 분류한 정확한 원인은 원 full에 실패 서명 전문이 없어 미확인이고, 코드상 서명에 실행시간이 포함될 가능성이 있다. | 미수리 |
| (a) 범위 밖 기존 환경·fixture | backtester 4존 exit 127. `tz-matrix-test.sh`가 worktree 내부 `.venv-tests/bin/python`을 하드코딩하며 `MTD_TEST_PYTHON`을 사용하지 않는다. main과 후보의 스크립트 diff는 0이다. | 미수리 |
| (a) 잠정 / 발생 시점 미확인 | context-full·agents-full 4존 동일 exit 1. 두 제품 경로·`docker-compose.yml`·TZ 스크립트는 main `91c5c617..7df66273` diff 0이며 시간대 무관 실패지만, 러너가 실패 전문·선택 수를 보존하지 않아 실제 원인과 main 재현 여부는 미확인이다. | 기존 실패로 확정하지 않음; 필수 항목 미확인으로 ff 보류 |
| (b) 알려진 잔여 | `weekend_period_queue::Admission` large enum variant 1건 | Clippy 단계 미도달로 현재 후보 직접 재판정 미확인 |
| (c) 통합 신규 | N13-F1 proof gate 도입 뒤 N17 HTTP fixture가 calendar/canonical history를 만들지 않아 HTTP 503, 뒤 lock poison 연쇄. 수정 전 exact 1/1 실패(`left=503`, `/tmp/integ-1c-n17-focused.log`). | fixture에 실제 proof 입력을 보강; N17 13/13 통과(`/tmp/integ-1c-n17-repair-suite-final.log`), engine 4존+UTC 대조 통과; 커밋 `7df66273` |

### E2E 재사용·통합 판정

- N14(B) E2E는 후보 `95a355ccbef9e3ecfe0b43b293b0380dc68a9189`에서 desktop 2 + mobile 2, 4/4 통과·exit 0(`/tmp/integ-1-e2e.log`). `95a355cc..7df66273`의 `tests/e2e`, 두 frontend, `frontend-shared` diff는 0이므로 재사용한다.
- 두 번째 full에는 (a) 기존 실패와 발생 시점 미확인 실패가 남아 통과 조건을 충족하지 못했다. CHANGELOG 요약 커밋과 main fast-forward는 실행하지 않았다. push·배포도 없다.
- 신규 커밋: `7df6627360417618de8c8d0c60448e86c6b1711c` (`test: N17 이력 권위 fixture 보강`).

### 자원 정리·원로그·미확인

- Redis DB 15 `DBSIZE=0` 확인 뒤 `mtd-test-redis-integ1c`를 제거했다(`/tmp/integ-1c-redis-cleanup.log`).
- 원로그: `/tmp/integ-1c-full.log`(첫 full, exit 130), `/tmp/integ-1c-full-postrepair.log`(두 번째 full, exit 1), `/tmp/integ-1c-n17-focused.log`, `/tmp/integ-1c-n17-repair-suite-final.log`, `/tmp/integ-1c-redis-cleanup.log`, `/tmp/integ-1c-selection-check.log`. 모두 첫 줄에 각 대상 SHA가 있다. 수리 focused 로그는 커밋 전 working diff 대상이며 최종 suite 로그의 diff가 커밋 `7df66273`과 동일하다. 선택 확인은 `data/candle-store` 존재·비 symlink, CSV 0, 하위 symlink 0을 기록했다.
- 미확인: context-full·agents-full의 개별 실패명/선택 수, TZ 이후 모든 full 단계, 현재 후보의 알려진 Clippy 1건 직접 재판정, 운영 데이터·운영 Redis·실브로커·실계좌, push·배포.

Codx

## 1차-d — 주 작업 공간 최종 후보 full 실행 · 2026-09-21

- **main fast-forward 실행: 예. main `7669acdd63183362a2f12657a65ec8929ecc88a4`, 주 작업 공간 `HEAD=main` 복귀, 지정 미커밋 문서 4건 모두 `M` 상태로 보존.**
- 실행자: Codx (Sol, 통합 담당 1차-d). 최초 후보 `7df6627360417618de8c8d0c60448e86c6b1711c`, 통합 신규 수리 후보 `8b26ae2f2fe59509332ca12567632f1e38745530`, CHANGELOG 후보/최종 main `7669acdd63183362a2f12657a65ec8929ecc88a4`.
- 주 작업 공간에서 `git checkout --detach 7df66273` 후 실행했다. 격리 Redis는 `mtd-test-redis-integ1d`, `127.0.0.1:6404`, DB 15만 사용했다. `.env`를 직접 읽거나 수정·출력하지 않았고 운영 Redis·실주문·push·배포에 접근하지 않았다.
- 시작 시 지정 문서 4건만 `M`이었다. 종료 시에도 네 문서는 `M`이며 stage/commit하지 않았다. 작업 중 별도 동시 변경으로 `CLAUDE.md`가 `M`에 추가됐고, 지정 문서 중 `agent-dispatch-runbook.md`·`backlog.md`·`deployment-runbook.md`의 파일 해시도 시작 대조값과 달라졌다. 이 동시 변경은 읽거나 수정·stage하지 않고 그대로 보존했다. `review-notes.md` 해시는 유지됐다.

### 실행과 단계별 결과

첫 full(`/tmp/integ-1d-full.log`)은 저장소 계약 286건 중 278 통과·8 실패, exit 1이었다. W-F1의 새 repo-wide scanner가 `rg --files --hidden -0`로 주 작업 공간의 권한 제한 런타임 `data/**`까지 열거하면서 `rg` exit 2를 낸 통합 신규 (c)였다. `data/**`를 목적·소유자와 함께 명시적 비소스 제외로 고정했고 focused 9/9를 확인한 뒤 `8b26ae2f`로 별도 커밋했다. 지시대로 이 후보에서 full을 한 번 더 실행했다(`/tmp/integ-1d-full-postrepair.log`).

| full 단계 | 처리·선택 수 | 결과·exit |
|---|---:|---|
| 저장소 계약 정본 | architecture 286, backtester 306 | 286/286, 306/306 통과; exit 0 |
| N18 주문 전송 경계·이미지 정책 | repo files 3,721 | failures 0; exit 0 |
| 브로커 API 명세 인덱스 | files 23 | 통과; exit 0 |
| context-service API 인덱스 | routes 31 | 통과; exit 0 |
| 캔들스토어 무결성 (전 자산군 재귀) | CSV 92,329 | quiet 검사 통과; exit 0 |
| Track 6 env 계약 | root 155, tradingagents 45, backtester 4, 보존 미참조 0 | 통과; exit 0 |
| Track 9 생성물 드리프트 | manifest 89 files | diff 0, 통과; exit 0 |
| 시간대 행렬 전체 strict | 11 suites × (4존 + UTC 대조) = 55 호출 | 전 suite·전 존 통과; exit 0 |
| shell: candle quality | 3 fixture 결과 | healthy 1 files/2 rows, unhealthy 3/9, review 3/6; exit 0 |
| shell: NXT archive | 1 script, 세부 선택 수 미출력 | 통과; exit 0 |
| shell: upstream merge | 35 assertions | 35/35 통과; exit 0 |
| shell: US keepalive | 1 script | 통과; exit 0 |
| Rust 전체 | 1,141 tests | 1,138 통과·3 ignored·0 실패; exit 0 |
| P0 startup recovery | 1 harness; child 선택 각 1과 actual-server 시나리오 | 통과; exit 0 |
| Rust Clippy warning baseline | actual 181, allowed 181; dead-code exact 52 | `large_enum_variant` actual 4/allowed 3, 알려진 `Admission` 1건만 증가; checker/full exit 1 |
| N17 writer authority Redis 경계 | 0, 미도달 | Clippy의 `set -e` 종료. 1차-c 수리 뒤 N17 13/13 및 engine 4TZ 결과 재사용 |
| Go 5모듈 | 0, 미도달 | 동일. 1차 focused의 변경 gateway 4패키지·feed 전체 결과와 소스 무변경 근거 재사용 |
| TradingAgents Ruff baseline | 0, 미도달 | 동일; 이번 full의 직접 결과 없음 |
| TypeScript 3패키지 | 0, 미도달 | 동일. W-B frontend 전체 668건·tsc 결과는 관련 소스 무변경으로 재사용 |
| E2E test discovery | 0, 미도달 | 동일. N14(B) 실제 브라우저 4/4 결과 재사용 |
| strategy-builder frontend unit | 0, 미도달 | 동일. W-B 668건 결과 재사용 |

Clippy가 알려진 (b)에서 비정상 종료하도록 설계돼 그 뒤 단계는 이번 full의 새 통과로 적지 않았다. 다만 `7df66273..7669acdd`의 제품 변경은 없고 architecture 검사 1파일과 CHANGELOG만 바뀌었다. N14(B) E2E·두 frontend·`frontend-shared` 네 root는 `95a355cc..7669acdd` diff 0(`/tmp/integ-1d-e2e-reuse.log`)이므로 기존 desktop 2 + mobile 2, 4/4 결과를 재사용했다.

### 실패 분류·통합 판정

| 분류 | 항목·근거 | 처리 |
|---|---|---|
| (a) 기존(R01d/R02 열거) | 0건. 1차-c에서 환경 때문에 실패했던 gateway·backtester·context-full·agents-full을 포함해 strict TZ 55호출이 주 작업 공간에서 모두 통과했다. Rust 장기 전체도 자연 종료해 1,138/1,138 실행 대상이 통과했다. | 잔여 없음 |
| (b) 알려진 잔여 | `weekend_period_queue::Admission`의 `clippy::large_enum_variant` 1건. actual 4/allowed 3이며 다른 warning 증가는 없다. | 지시서의 허용 잔여로 유지; ff를 되돌리지 않음 |
| (c) 통합 신규 | 최초 full의 W-F1 scanner 8건: 권한 제한 런타임 `data/**`가 source enumeration을 실패시킴. | `data/**` 명시적 제외, focused 9/9와 재full architecture 286/286 통과; 커밋 `8b26ae2f` |

알려진 (b) 외 새로 실행 가능한 선행 단계가 모두 통과했고, 뒤 단계는 기존 결과 및 최종 제품 소스 무변경을 구분해 재사용했다. 각 구현 보고의 Codx 서명을 보존한 W-N17R·W-G·W-B·W-F1·W-R03·W-R05 사용자 의미 변경 요약을 CHANGELOG에 추가해 `7669acdd`로 커밋한 뒤 `main`을 `91c5c617..7669acdd`로 fast-forward했다.

### 신규 커밋·자원 정리·미확인

| SHA | 변경 | 검증 |
|---|---|---|
| `8b26ae2f2fe59509332ca12567632f1e38745530` | N13-F1 repo scanner에서 `data/**` 런타임 서비스 볼륨을 명시적 비소스 경계로 제외 | focused 9/9; 재full architecture 286/286 |
| `7669acdd63183362a2f12657a65ec8929ecc88a4` | W-N17R·W-G·W-B·W-F1·W-R03·W-R05 CHANGELOG 통합 요약 | CHANGELOG만 별도 커밋; main ff 대상 |

- 원로그: `/tmp/integ-1d-full.log`(최초 full, exit 1), `/tmp/integ-1d-n13-f1-focused.log`(9/9, exit 0), `/tmp/integ-1d-full-postrepair.log`(재full, 알려진 Clippy에서 exit 1), `/tmp/integ-1d-e2e-reuse.log`, `/tmp/integ-1d-redis-start.log`, `/tmp/integ-1d-redis-cleanup.log`, `/tmp/integ-1d-final-status.log`. 각 첫 줄에 대상 SHA·명령·선택 수·exit가 있다.
- Redis DB 15는 종료 전 `DBSIZE=0`이었고 `mtd-test-redis-integ1d`를 제거했으며 exact-name 잔존은 0이다.
- 미확인: Clippy 뒤 N17·Go·Ruff·TypeScript·E2E discovery·frontend unit 단계의 이번 full 직접 실행, 운영 데이터·운영 Redis·실브로커·실계좌, push·배포. push·배포는 지시대로 미실행이다.

Codx
