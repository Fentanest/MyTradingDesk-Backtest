# W-F1 실행 지시 — N13 F1 raw 거래 소비자 proof 전환 + preview 최소 허용목록 · 2026-09-20

- 정본: 계획 v1.3 §3.3 T-F1·§4 W-F1, N13 정본 §7.11·§8.2 단계 5(F1→F3→F2→F4), 반박 r1 §16.2. 구현 허가 있음. 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: 선행 묶음 커밋 뒤 clean. 파일 소유: raw 소비자 파일들, `main.rs`(preview allowlist 등록만; W-D보다 먼저), `tests/architecture/`(신규 검사 1개), `historical_reader.rs`는 호출측만.
- 경로 기준: 짧은 Rust 파일명은 `apps/open-trading-api/core-engine-rust/src/`(`backtester/data_loader.rs`·`backtester/series_loader.rs`·`historical_reader.rs`·`ls_overseas_chart.rs`·`series_fetch.rs`·`store_routes.rs`·`main.rs`), `n1_data_ledger_contracts.py`는 `tests/architecture/`. `tests/architecture/n13_f1_raw_consumer_contracts.py`는 이번 작업이 신설하는 파일이다.
- 현황: proof-bearing 진입 `historical_reader.rs:140 HistoricalAuthorityProof::capture`, `:315 load_required`, `:521 read_required`; 제품 호출 `series_fetch.rs:145,1769`. raw 직접 소비 `store_routes.rs:954`, `main.rs:996`(preview), `backtester/data_loader.rs:79,87`, `backtester/series_loader.rs:120,128,247,251,274,282`, `ls_overseas_chart.rs:1633,1860,4865`. preview allowlist 구조물 0.

- **병렬 실행 공간(2026-09-20 밤 지정)**: 주 작업 공간은 Sol W-R01d 소유. 이 묶음은 `git worktree add .worktrees/w-f1 -b w-f1 62a8093e`에서 작업한다(경로는 `.git/info/exclude`로 무시됨). 편집·테스트·커밋은 worktree·브랜치 `w-f1`에서만. `CARGO_TARGET_DIR`을 worktree 전용(예: `/tmp/mtd-w-f1-target`)으로 두고 `CARGO_BUILD_JOBS=4`로 제한(다른 잡과 CPU 공유). main 통합은 통합 담당이 뒤에 수행. `main.rs` 허용목록 등록은 이 묶음이 먼저 고정하고 W-D는 그 뒤에 착수한다. 공통 문서(CHANGELOG·review-notes·backlog)는 수정하지 않는다.

## 바꿀 것
1. 위 raw 소비자를 proof-bearing API(`load_required/read_required`)로 전환. 거래 적격 API에는 raw Vec를 넘기지 않는다. preview(`main.rs:996`)는 원시 표시가 허용되므로 **최소 허용목록**(파일·함수·목적·소유자)에 등록.
2. 검사 신설(`tests/architecture/n13_f1_raw_consumer_contracts.py` 등): 실행 가능한 확장자 전부에 대한 repo-wide 재귀 탐색(`git ls-files` + `rg --files --hidden`) + exact 허용목록(`assert matched == set(ALLOW)`, 0건 선택 실패, wildcard·현재 glob 자기 생성 금지). M2 raw owner 검사(`n1_data_ledger_contracts.py:175-219`)와 같은 형식.
3. 전환으로 바뀌는 출력 계약이 있으면 소비자(Go/TS)까지 추적해 보고.

## 바꾸지 말 것
F3 warm identity(`historical_reader.rs:129-136,255-263`)와 그 테스트, F4 예산(`:283-285`), 전략 의미, `series_fetch.rs`(W-E 소유 — F1은 호출만 유지).

## 검증
- Rust `n13_f1_`(신규: 거래 API raw 진입 0, proof 부재 시 typed unavailable, preview는 allowlist로만), 기존 `n13_`·`n13_f` 회귀 PASS; backtester 관련 단위 PASS.
- 새 architecture 검사 PASS(선택 수 기록), `.venv-tests/bin/python -m pytest tests/test_architecture_invariants.py -q` 회귀 없음.

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-f1-implementation-report-20260920.md`(소비자 전환 목록·allowlist·검사 선택 수). 이 묶음의 **제품·테스트·설정 파일만** 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지).

## 추가 항목 W-F1-b — 검수 차단 2건 수리 (브랜치 `w-f1`, 별도 커밋)

- 배경(Astra `task-mu9wkhpo-6xowdg`, Claude 3렌즈 → **차단 채택**, 거래 경계): (1) `main.rs:998` preview가 raw 봉을 읽어 `:1005 state.candles.put`으로 **공용 캐시**에 저장하고, 워치봇이 같은 키로 읽어 `watch_bot/evaluation.rs:2209`의 BUY 상관검사에 넘긴다(보유종목 proof 검증 없음) → "비거래 표시 전용 예외" 근거 불충분(렌즈 A: 캐시 소비 경로에 proof 가드 없음, B: preview 실행 뒤 워치봇 평가로 도달, C: 주문 판단이 미증명 봉을 씀). (2) 신설 architecture 검사의 정규식이 중첩 모듈 alias(`use crate::{candle_store as raw}`)·중첩 함수 import·함수 포인터를 놓쳐 `ACCEPTED 7 8`로 통과(Astra 메모리 반례 3종 exit 0); 확장자 목록이 추적 중인 `.cs`·`.pas`·`.dpr` 등을 목적·소유자 없이 제외.
- 바꿀 것: (1) preview의 raw 봉을 **공용 거래 캐시에 저장하지 않는다** — preview 전용 캐시(키 분리) 또는 캐시 항목에 provenance(`proof|raw_preview`)를 붙이고 **거래 적격 소비자**(워치봇 상관검사 `evaluation.rs:2209` 포함, 전략·백테스트 입력)는 `proof`가 아닌 항목을 typed unavailable로 거부. 어느 쪽이든 preview 표시 동작은 유지. (2) 검사 강화: 식별자 기반 탐색(raw reader 함수 이름·`candle_store` 모듈 경로가 `use … as`, 중첩 import, 경로 별칭, 함수 포인터로 참조되는 경우 전부 매치) + Astra 반례 3종을 **검사기 자체의 반례 테스트**로 고정(치환본에서 실패 확인); 확장자는 실행 가능한 전부를 포함하거나 제외 항목마다 목적·소유자를 적는다(광역 wildcard 예외 금지). (3) 로그 첫 줄에 대상 SHA 기록.
- 바꾸지 말 것: 전환 6곳의 의미, 출력 계약(503/502), W-N2r 계약 구간.
- 검증: Rust `n13_f1_`(신규: preview 뒤 워치봇 상관검사가 proof 없는 봉을 거부·preview 표시 유지) + 기존 6 스위트 재실행, architecture 검사 3+반례 테스트, `git diff --check`. 원로그 `/tmp/w-f1-b-*.log`.
- 보고·커밋: 보고서 「W-F1-b」 절, 브랜치 `w-f1` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지. **W-D(브랜치 w-d, 64a13de7에서 분기)는 이 수리 뒤 rebase가 필요할 수 있음 — `main.rs` 변경 범위를 보고에 명시.**

## 추가 항목 W-F1-c — 검사기 잔여 우회(glob import) 수리 (브랜치 `w-f1`, 별도 커밋)

- 배경(Astra 2차 `task-mu9xguxr-3rt379`, Claude 판정 **차단 채택** — 광역 금지 계약의 검사기 완결성): preview 격리·BUY 차단은 해소(비차단, 독립 실행 1 passed). 남은 우회: `use crate::candle_store::*;` 뒤 무접두사 `read_for_timeframe(...)` 호출이 `GLOB_IMPORT_ACCEPTED 7 8`로 통과(검사기 `:168`은 import 안의 reader 이름·`as`만 거부, `:179`는 무접두사 호출을 건너뜀; 기준 64a13de7에도 있던 결함). 확장자: 추적 중인 `.xlsm` 2개(VBA 포함)에 제외 기록 없음.
- 바꿀 것: (1) raw 모듈(`candle_store` 등)의 **glob import(`::*`)를 금지**하고, 파일에 glob import가 있으면 무접두사 reader 이름 호출도 raw 소비로 계수(허용목록 밖이면 실패); 반례를 검사기 자체 테스트에 고정(치환본 실패 확인). (2) `.xlsm` 2개를 명시적 최소 제외 목록에 목적·소유자와 함께 기록(광역 wildcard 예외 금지). (3) 로그 첫 줄 SHA.
- 검증: pytest `tests/architecture/n13_f1_raw_consumer_contracts.py`(자체 반례 테스트 포함) + 기존 architecture focused; Rust 재실행 불필요(검사기·문서만) — 단 제품 변경이 없음을 `git diff --stat`으로 보고. 원로그 `/tmp/w-f1-c-*.log`.
- 보고·커밋: 보고서 「W-F1-c」 절, 브랜치 `w-f1` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-F1-d — 파일 간 재수출 별칭 우회 수리 (브랜치 `w-f1`, 별도 커밋)

- 배경(Astra 3차 `task-mu9xyclq-jvseir`, Claude 판정 **차단 채택**): glob·같은 파일 별칭·`.xlsm`은 해소. 남은 우회(기존 결함): `unexpected/raw_exports.rs`에 `pub(crate) use crate::candle_store::{self as cs};`를 두고 다른 파일에서 `crate::unexpected::raw_exports::cs::read_for_timeframe(...)`를 호출하면 `ACCEPTED 7 8`(검사기 `:170` 모듈명 없는 파일 조기 반환, `:187` 같은 파일 내 별칭만 검사).
- 바꿀 것: (1) 검사기가 저장소 전체에서 **raw 모듈의 재수출/별칭(`use … as`, `pub use`, `pub(crate) use`, `self as`)을 먼저 수집**해 별칭 경로 집합을 만들고, 모든 파일에서 그 경로(및 완전 경로 `crate::candle_store::read_for_timeframe`)를 통한 reader 호출을 raw 소비로 계수; 조기 반환 제거. (2) Astra 반례(두 파일)를 자체 테스트에 고정(치환본 실패). (3) 로그 첫 줄 SHA.
- 검증: pytest 검사기(자체 테스트 포함)·기존 focused; 제품 변경 0 증명. 원로그 `/tmp/w-f1-d-*.log`.
- 보고·커밋: 보고서 「W-F1-d」 절, 브랜치 `w-f1` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.
