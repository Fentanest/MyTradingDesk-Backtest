# W-N2r 실행 지시 — W-N2 검수 차단 1건 수리 · 2026-09-20

- 배경: Astra 검수(커밋 `f51c3ff5`)에서 차단 1건 — 항목 4로 갱신한 Python 계약 `apps/open-trading-api/backtester/tests/test_intraday_document_time_window_guard_execution_surface.py:95-98`이 넓은 구간의 문자열 존재만 확인해, 진입 가드를 BUY→SELL로 바꾼 반례와 강제 청산의 선택 세션 시각을 0으로 바꾼 반례에서도 PASS한다(계약이 실질을 고정하지 못함). 제품 코드 결함은 아님. 구현 허가 있음. 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: W-R01b 커밋 뒤 clean(기준 HEAD 기록).

## 바꿀 것
1. 계약 검사를 **분기·인자 직접 검사**로 보강: (a) `watch_bot/evaluation.rs`에서 `is_new_entry_window_open_at_minutes(`가 **선택 세션의 현지 시각(분)** 인자로 호출되는지(호출 문맥 :1830 부근의 실제 인자 이름·계산식 문자열을 좁은 구간에서 확인), (b) `!entry_window_open`에 의한 `OrderDecision::Blocked`가 **BUY 분기에만**(:1949 부근의 match arm이 `Buy`/매수 의도임을 확인) 적용되고 청산 분기(:1910 부근)는 그 조건에 걸리지 않는지, (c) 반례 검증 — 검사 함수 자체에 대해 "BUY→SELL 치환본"과 "시각 0 치환본"을 메모리에서 만들어 검사가 **실패**함을 확인하는 self-test(같은 파일 안 보조 테스트)로 고정한다. 문자열 매칭을 쓰더라도 구간을 함수·match arm 단위로 좁힌다.
2. E2E `tests/e2e/specs/w-n2-session-required.spec.ts`에 상세 화면의 시작·즉시 실행 버튼 비활성 assertion을 추가하거나, 불가하면 구현 보고의 검증 범위 문구를 실제 assertion에 맞게 좁힌다(둘 중 하나, 보고에 명시).
3. 구현 보고에 단위 28/28·tsc·ESLint 원로그 경로를 적고 로그를 `/tmp/w-n2r-*.log`로 남긴다.

## 바꾸지 말 것
제품 코드(`evaluation.rs` 포함), 서버 검증, W-N2 UI 변경, 다른 묶음 파일.

## 검증
- 보강한 Python 계약 PASS + 두 반례 self-test가 원본 PASS·치환본 FAIL을 보임(exit 기록). `.venv-tests/bin/python -m pytest apps/open-trading-api/backtester/tests/test_intraday_document_time_window_guard_execution_surface.py -q`.
- 단위 `useWatchBotJobFormState.test.ts`·`runtime-events.test.ts` 재실행 로그, `tsc --noEmit`, 선택 파일 ESLint 0, E2E spec 재실행(실제 열람 캡처 경로).

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-n2r-implementation-report-20260920.md`. 계약 테스트·E2E spec만 한국어 커밋. `docs/jobs/**` 커밋 금지(`git add -f` 금지), push 금지.

## 추가 항목 W-R01c — Track 6 env 계약 게이트 (같은 잡에서 별도 커밋)

- 배경: `validate-all --full`이 「Track 6 env 계약」(`scripts/verify-env-contracts.py --check`)에서 `.env.example 키 수 불일치: expected=152, actual=155`로 멈춘다. 통합 커밋 ff51c969(N17 writer authority)가 `.env.example:191-193`에 `LS_FEED_AUTHORITY_DATA_DIR/UID/GID`를 추가했지만 검사기 `EXPECTED_KEY_COUNTS`(`:38-40`, ROOT_ENV·ROOT_EXAMPLE 152)는 갱신되지 않았다. 운영 `.env`에는 Claude가 같은 순서로 세 키를 추가해 두었다(비밀 아님, 값은 .env.example 기본값). **`.env`는 읽거나 수정하지 않는다.**
- 바꿀 것: `scripts/verify-env-contracts.py`의 `EXPECTED_KEY_COUNTS`를 155로 갱신하고, 검사기가 키 목록을 고정하는 구조(`EXPECTED_AUXILIARY_KEYS` 등)에 세 키가 들어가야 하면 Track 6 규칙대로 명시 추가(글로브·자기 생성 금지). compose `docker-compose.yml:778-780,792`의 대응(`LS_FEED_AUTHORITY_DIR/UID/GID`·mount)과 `INTERNAL_WIRING_KEYS|IMAGE_ENV_KEYS` 금지 집합 충돌 여부를 확인해 보고.
- 검증: `.venv-tests/bin/python scripts/verify-env-contracts.py --check` exit 0(루트 `.env`/`.env.example` 키 순서 일치 검사 포함 — 실행만 하고 `.env` 내용을 출력하지 않는다). 이어 `bash scripts/validate-all.sh --full`을 한 번 실행해 다음 단계(캔들스토어 무결성·Rust·Go·TS·discovery·strict TZ)까지 결과를 기록. 범위 밖 실패는 수정하지 않고 보고.
- 커밋: 검사기 파일만 별도 한국어 커밋(W-N2r 커밋과 분리). push 금지.


## 추가 항목 W-R01d — Track 9 생성물 드리프트 + 남은 full 단계 전수 열거 (별도 잡·별도 커밋)

- 배경: W-R01c 커밋 `c778939d` 뒤 `validate-all --full`이 「Track 9 생성물 드리프트」에서 멈춘다: `apps/open-trading-api/core-engine-rust/src/generated_intraday_bundle.rs`의 긴 상수 2개가 체크인본은 2줄, 현 생성기는 1줄(포맷 드리프트, W-N2r 보고 §Track 9). 이후 단계(strict TZ·shell 4종·Rust/Clippy·Go·Ruff·TS·E2E discovery·프런트 단위)는 `set -e` 중단으로 미실행. 통합 커밋 ff51c969 이후 검사기·생성물이 단계마다 하나씩 어긋나 있으므로 이번에는 **남은 단계를 전부 개별 실행해 실패를 한 번에 열거**한다.
- 바꿀 것: (1) 드리프트 원인 확정 — 생성기(`scripts/check-generated-drift.py`가 호출하는 생성 명령)와 체크인본 중 어느 쪽이 정본인지(rustfmt 버전·`rustfmt.toml`·생성기 변경 커밋을 `git log -S`로 추적), 생성기가 정본이면 재생성본을 체크인, 체크인 포맷이 정본이면 생성기를 결정적으로 고정. 어느 쪽이든 **검사기의 기대값을 낮추거나 파일을 제외 목록에 넣어 통과시키지 않는다.** (2) Track 9 통과 뒤 남은 단계를 `scripts/validate-all.sh`의 각 트랙 명령으로 **개별 실행**(스크립트가 지원하는 필터·개별 명령만, 없는 옵션 발명 금지)해 실패 목록(단계·명령·선택 수·exit·핵심 오류)을 전부 적는다. (3) 그중 검사기·허용목록·생성물·env 계약처럼 **검사 정합화 범위**의 실패만 각각 별도 커밋으로 수리하고, 제품 동작 결함은 수정하지 않고 보고(계획 §4의 해당 묶음으로 귀속 제안). (4) 마지막에 `validate-all --full` 1회로 도달 단계를 기록.
- 검증: 재생성/포맷 결정의 근거 커밋·명령, 개별 단계 실행 로그(`/tmp/w-r01d-*.log`), full 도달 단계.
- 커밋: 생성물/검사기 파일만 한국어 커밋(항목별 분리), push 금지. `docs/jobs/**` 커밋 금지(`git add -f` 금지). 보고 `docs/jobs/todo/w-r01d-implementation-report-20260920.md`.
- 작업 공간: 주 작업 공간(main, 기준 c778939d). 작업트리의 `docs/agent-dispatch-runbook.md`·`docs/backlog.md`·`docs/review-notes.md` 변경은 Claude 소유이므로 건드리지 않는다. `.worktrees/w-n17r`은 다른 Sol 잡 소유.
