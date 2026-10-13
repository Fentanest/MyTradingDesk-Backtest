# W-N2r 구현 보고 — W-N2 계약 차단 수리 + W-R01c env 계약 게이트 · 2026-09-20

## 대상·기준

- 기준 소스: `main` `ed9d00a94663bc3462d353588135ffa64267eb06`, 착수 시 추적 변경 0건.
- 지시서: `docs/jobs/todo/w-n2r-execution-20260920.md` (SHA-256 `127404bd9409abc3397817d88eaa24e25d9e5dc8aa535bb9f29fb7ed144cbb17`).
- 구현 범위: W-N2r 검수 차단 수리 항목 1~3, 추가 항목 W-R01c.
- 제외 범위: `evaluation.rs` 등 제품 코드, 서버 검증, W-N2 UI, `.env`, 생성물 드리프트 수리, push·배포.
- `.env`는 직접 열람하거나 수정하지 않았다. 승인된 `verify-env-contracts.py --check`와 `validate-all --full`이 값 비노출 계약 검사로만 읽었으며 출력에는 키 수와 판정만 남았다.

## 구현 결과

### W-N2r

1. `test_intraday_document_time_window_guard_execution_surface.py`에 `_assert_watchbot_time_window_guard`를 만들고 검사 구간을 다음처럼 분리했다.
   - `session_context.local_minutes()`에서 `episode_base_qty` 전까지의 시간 가드 설정 구간에서 진입 가드와 강제 청산 함수의 세 번째 인자가 각각 `selected_market_minutes`인지 직접 확인한다.
   - `let order_decision = if ...`에서 `ROAD-RISK-1` 전까지의 주문 결정 구간을 청산 우선 분기와 `match base_order_decision`으로 분리한다. 청산 우선 분기에는 `!entry_window_open`이 없고 SELL이 존재함을, 진입 match에는 `!entry_window_open` 조건이 하나이며 그 arm이 정확히 `Side::Buy`에서 `OrderDecision::Blocked`로 이어짐을 확인한다.
2. 같은 검사 파일에 self-test를 추가했다. 원본 계약 통과 뒤 메모리에서 BUY 가드 arm을 SELL로 바꾼 사본과 강제 청산 시각 인자를 `0`으로 바꾼 사본을 각각 만들고, 두 사본 모두 검사 함수가 `AssertionError`로 거부함을 고정했다.
3. `w-n2-session-required.spec.ts`가 legacy 상세 화면으로 이동한 직후 `시작`과 `즉시 실행` 버튼을 각각 직접 찾아 비활성 상태를 단언한다. 기존 생성·수정·목록 시작 차단과 mutation 0건 검증은 유지했다.

### W-R01c

1. `verify-env-contracts.py`의 루트 `.env`/`.env.example` 기대 키 수를 각각 152에서 155로 갱신하고 성공 출력도 155로 정합화했다.
2. `LS_FEED_AUTHORITY_DATA_DIR`를 `HOST_BIND_DATA_DIR_KEYS`의 명시 허용목록에 추가했다. Compose의 `${LS_FEED_AUTHORITY_DATA_DIR:-./data/ls-feed-authority}:/app/data/authority:rw`와 연결되며 wildcard나 현행 파일 기반 자기 생성은 추가하지 않았다.
3. `LS_FEED_AUTHORITY_DIR=/app/data/authority`, UID/GID 65532 고정 배선과 RW mount를 정적 확인했다. 새 세 키는 `INTERNAL_WIRING_KEYS | IMAGE_ENV_KEYS`와 교집합이 없다.

## 검증 결과

| 검사·명령·범위 | 선택 수 | exit | 결과·증거 |
|---|---:|---:|---|
| `.venv-tests/bin/python -m pytest apps/open-trading-api/backtester/tests/test_intraday_document_time_window_guard_execution_surface.py -q` | 2/2 | 0 | 본 계약 + BUY→SELL/강제청산 시각→0 치환 반례 self-test 통과. `/tmp/w-n2r-contract.log` |
| `node --import tsx --test src/lib/watch-bot/runtime-events.test.ts src/components/board/watch-bot/useWatchBotJobFormState.test.ts` | 28/28 | 0 | PASS. `/tmp/w-n2r-unit.log` |
| `./node_modules/.bin/tsc --noEmit` (`strategy_builder/frontend`) | TypeScript 프로젝트 1개 | 0 | 오류 0. 도구가 성공 시 출력하지 않아 원로그는 0바이트. `/tmp/w-n2r-tsc.log` |
| `eslint` W-N2 앱 변경 파일 명시 목록 | 7파일 | 0 | 오류·경고 0. 도구가 성공 시 출력하지 않아 원로그는 0바이트. `/tmp/w-n2r-eslint.log` |
| Playwright `--list`, `w-n2-session-required.spec.ts` | 1 spec, 2건 | 0 | desktop/mobile 각 1건 선택. `/tmp/w-n2r-e2e-list.log` |
| Playwright 실제 실행, 같은 spec | 2/2 | 0 | desktop/mobile PASS. fixture 요청 각 5, 의도된 read denial 각 3, mutation denial·외부·예상 밖 요청 0. `/tmp/w-n2r-e2e.log` |
| E2E 고정 소스 증명 | staged tree `8823c75d3e882f53351c38dfd0c2effe3be116b9` | 0 | HEAD `ed9d00a9`, staged tree, runtime source blob 일치. `/tmp/n13-step1-artifacts-w-n2r-20260920/candidate-manifest.json` |
| 캡처 실제 열람 | 2개 | 0 | desktop 상세 화면에서 시작·즉시 실행 비활성과 수정 요구 안내 확인. mobile 설정 오류·경고의 줄바꿈과 가로 잘림 없음 확인. `/tmp/n13-step1-artifacts-w-n2r-20260920/screenshots/` |
| `.venv-tests/bin/python scripts/verify-env-contracts.py --check` | env 파일 4개; root 155, TradingAgents 45, backtester 4 | 0 | 키 순서·값 예외·참조·고정 배선 계약 통과. `/tmp/w-r01c-env-contract.log` |
| authority env/Compose 정적 계약 표본 | 새 키 3개 + mount/고정 배선 | 0 | host bind RW, container DIR/UID/GID 고정, 금지 집합 충돌 0. `/tmp/w-r01c-compose-contract.log` |
| `git diff --cached --check` | W-N2r 2파일, W-R01c 1파일을 각 커밋 전 분리 검사 | 0 | 공백 오류 0 |

## `validate-all --full` 단계별 결과

- 명령: `bash scripts/validate-all.sh --full`
- 대상: W-N2r 커밋 `f49e511c` + W-R01c 최종 작업트리 후보.
- 전체 결과: **실패**, exit 1. 원로그 `/tmp/w-r01c-validate-all-full.log`.

| 단계 | 선택 수·결과 | 판정 |
|---|---|---|
| 저장소 계약 정본 | 273/273 PASS | 통과 |
| 후속 Python 계약 | 306/306 PASS | 통과. W-N2r self-test 1건 증가 반영 |
| N18 주문 전송 경계·이미지 정책 | 실행 파일 3,713개 검색, `failures: []` | 통과 |
| 브로커 API 명세 인덱스 | 23 files | 통과 |
| context-service API 인덱스 | 31 routes | 통과 |
| 캔들스토어 무결성 | 전 자산군 재귀 `--quiet`; 선택 수 미출력 | 통과. 다음 단계가 실행됨 |
| Track 6 env 계약 | root 155, TradingAgents 45, backtester 4, 보존 미참조 0 | 통과 |
| Track 9 생성물 드리프트 | 명시 생성 출력 manifest 89파일 대조 중 Rust 생성 번들 1파일 diff | **실패**, step exit 1 |
| strict TZ·shell 4종·Rust/Clippy·Go·Ruff·TypeScript·E2E discovery·프런트 전체 단위 | 0건 | Track 9 `set -e` 중단으로 미실행·미확인 |

Track 9 실패는 `apps/open-trading-api/core-engine-rust/src/generated_intraday_bundle.rs`의 두 긴 상수에 대해 체크인본은 2줄, 현 생성기는 1줄을 내는 포맷 드리프트다. W-N2r/W-R01c 범위 밖이므로 생성기나 체크인 생성물을 수정하지 않았다. full 실행이 작업트리에 만든 1줄 포맷은 원래 바이트로 복구했고 해당 파일 diff가 0임을 확인했다.

## 커밋·작업트리·배포

- W-N2r: `f49e511c63100d161dce6f2f8e02f548eb57bae2` — `워치봇 시간 가드 계약 검사를 보강한다` (계약 테스트·E2E spec 2파일).
- W-R01c: `c778939dfb8b1df48726e69ab40a1d41fd80bd8d` — `LS 피드 권위 env 계약 게이트를 정합화한다` (검사기 1파일).
- `docs/jobs/**`는 커밋하지 않았고 `git add -f`를 사용하지 않았다.
- full 실행 도중 다른 세션이 추가한 것으로 보이는 `docs/agent-dispatch-runbook.md`, `docs/backlog.md`, `docs/review-notes.md` 추적 변경이 순차적으로 나타났다. 이 파일들은 수정·staging·커밋하지 않았으며 현재 작업트리에 보존돼 있다.
- push·배포: 미실행.
