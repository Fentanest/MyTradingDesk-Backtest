# W-N18S 구현 보고서 (2026-09-21)

## 실행 식별

- 지정 호출: `gpt-5.6-sol` 지정 호출 성공, 런타임 식별자 추가 노출 없음.
- 작업 공간: `/home/better0101/projects/mytradingdesk/.worktrees/w-n18s`
- 브랜치/기준: `w-n18s` / `6d374245283d1080e00c04155e8d660989515eb3`
- 최종 커밋 tree: `32a7694c36b781fe884d085dc34ba22e3064e572`
- push, main 통합, 배포, 실주문, 실브로커 호출, 운영 Redis 접근은 수행하지 않았다.
- 주 작업 공간의 기존 수정 `docs/agent-dispatch-runbook.md`, `docs/backlog.md`, `docs/review-notes.md`는 건드리지 않았다. 이 보고서만 사용자가 지정한 주 저장소 경로에 작성했으며 커밋하지 않았다.

## 커밋 SHA

- `32864e35c4e0ea208525c6fbc67f8d870b8428ec` — 국내 세션 계약 v3, 7개 소비자 projection, KIS·Kiwoom 공식 주문 코드 배선, LS typed 거부, 생성 mirror, 정적 금지 계약 및 UI/E2E를 한 커밋으로 반영했다.

## 구현 결과

### 주문 매핑

- `domestic-session-contract.json`을 v3으로 올리고 `market_trading_date` 기준 시행일 `2026-09-14`, 종전 KRX `post_offhours_single` 16:00–18:00, 신규 KRX `krx_aftermarket` 16:00–20:00, NXT 기존 시간표를 한 정본에 기록했다. A0 저녁 전면 차단은 유지했다.
- `session.rs`, `sessions.go`, `calendar_contract.rs`, `historical_reader.rs`, `live_snapshot.rs`, gateway `calendar_projection.go`, `domestic-market-time.ts`가 같은 계약 projection을 읽는다. 일부 소비자에 남은 시간표 숫자는 Astra 검수에서 확인됐으며, 아래 W-N18S-b에서 named boundary 치환 결과를 기록한다.
- isolated Docker build context에서도 같은 bytes를 쓰도록 생성기 `gen_domestic_session_contract.py`가 frontend JSON mirror와 LS `go:embed` mirror를 만든다. `check-generated-drift.py`가 두 출력을 재생성하고 drift를 검사한다.
- KIS KRX 애프터마켓 명시 intent를 `limit=41`, `limit_ioc=42`, `limit_fok=43`, `best_limit=44`, `best_limit_ioc=45`, `best_limit_fok=46`, `priority_limit=47`로 실제 주문 준비 경로에 연결했다. `market` 및 세션 밖의 신규 intent는 typed 거부한다.
- KIS NXT 프리마켓의 명시 GTP intent만 `limit_gtp=27`, `best_limit_gtp=28`, `priority_limit_gtp=29`로 연결했다. Kiwoom 실계좌 공식표의 명시 GTP만 `40/46/47`로 연결하고 NXT 프리마켓이 아닌 경로를 거부한다. 감독 실주문 시험은 사용자 결정에 따라 수행하지 않았다.
- Kiwoom 장상태 `g/h`는 `krx_aftermarket_open/close` 사실로만 카탈로그화했다. 현재 저장소에 해당 실시간 수신기가 없어 런타임 수신 배선은 만들지 않았다.
- LS는 신규 KRX 애프터마켓에서 `ls_aftermarket_ordptncode_unconfirmed` typed 거부를 유지한다. 시행 전의 확인된 `82` 동작은 selector로 보존했다.
- 최초 구현은 `OrderAuthority.Resolve` 안에 ETF/ETN 가드를 뒀지만 revision 없는 비LS execute의 독립 차단 및 실제 transport 호출 0 증거가 부족했다. 이 주장은 최초 결과로 인정하지 않으며, 아래 W-N18S-b에서 수리·검증 결과를 기록한다.
- 저장소 광역 검사에서 실행 소스 `.go/.rs/.py/.ts/.tsx/.js/.mjs/.cjs/.sh`의 폐지 코드 `ORD_DVSN=07`, `trde_tp=62` 생성을 재귀 탐색한다. `.git`, `.worktrees`, `node_modules`, `target`, `.next`만 탐색 제외하고 공식 사실/테스트 fixture 3곳만 allowlist에 둔다. 멀티라인 literal 반례도 검사한다.
- desk에는 시행 후 `KRX + NXT 애프터마켓`, 시행 전 `NXT 애프터`를 표시한다. 신규 window도 `regularOpen=false`다. `buildIntradayQueryAnchors`의 J anchor는 regularOpen만 보므로 계속 마감 anchor를 사용한다. 전략 상수·일봉 의미 변경이 제외 범위이므로 별도 개장 anchor를 발명하지 않았다.

## 계약·해시·지연 영향

| 항목 | 값/판정 |
|---|---|
| broker facts fixture SHA-256 | `7a2a7e65baea833d405fc61572f9bfaa70ef242c1fa89dae9cc091b45d8cb328` |
| domestic session SHA-256 | `dc664c7b350045305f631e2e318a99e0c9fb0a8619b874f0c509e31d81f62341` |
| candle-slot SHA-256 | `64d3e1f27a4754bc3b5a0b3ec217e65a5364b4b10b7f794ebfcf1e17b9a5847c` |
| candle fixture SHA-256 | `2750f0f9910ec1e1dcd909d3abe627d4a00c6ced3efe0e34ac818a9965e10752` |
| boundary proof 이전 write/read SHA | `68537dcf76a687cb9b77d5f0ea083440716a5b2c05eca71566c0a556b3d23ffd` 유지 |
| boundary proof current read SHA | 새 candle-slot raw SHA를 read set에 추가 |
| candle emission | `krx_aftermarket`는 `None`; 새 일봉/분봉 slot을 만들지 않음 |
| `periods.rs` / `series_fetch` / `today_leg_ttl` | expected slot·effective close가 늘지 않아 이번 변경으로 인한 지연 없음. 관련 상수/구현은 수정하지 않음 |
| cutover artifact | `load_cutover`와 gateway가 candle-slot SHA exact match를 요구한다. 기존 NXT cutover artifact는 새 raw SHA와 자동 호환되지 않을 수 있어 배포 전 artifact 재생성·재검증이 필요하다. read hash를 넓혀 우회하지 않음 |

구판 boundary proof의 `suppressed_windows=["post_offhours_single"]`가 신규 전역 axis에 의해 거부되는 반례를 발견해 날짜 selector를 calendar validator에도 적용했다. 9/11은 구 vocabulary만, 9/14는 신규 `krx_aftermarket` vocabulary만 허용한다. proof read SHA 호환 범위는 낮추거나 무조건 확장하지 않았다.

`generated_domestic_stock_quote.go`의 금리 TR은 `HHPST070200C0`이다. 사용자 예제 `examples_user/domestic_stock/domestic_stock_functions.py`에는 구 `FHPST07020000` 호출이 남아 있으므로 “호출처 0”으로 판정하지 않았고, 운영 생성 handler와 예제 호출처를 구분했다.

## 6시각 × 2날짜 × 3축 × 4TZ 증거

- 시각은 15:59:59, 16:00:00, 17:59:59, 18:00:00, 19:59:59, 20:00:00이고 날짜는 2026-09-11/14이다.
- Rust `n18_six_times_two_dates_cover_krx_nxt_and_unified_contract_axes` 한 테스트가 36 projection(12 조합 × KRX/NXT/unified)을 검증한다. 이를 4TZ에서 반복했으므로 144 projection assertion이며, 해당 4TZ 실행 전체 선택 수 116은 29개 상위 테스트 × 4회다.
- Go projection 테스트는 같은 12 조합에서 KRX/NXT 24 projection을, TS 테스트는 unified desk 12 projection을 검증한다. TS 4TZ 16 선택은 상위 테스트 4개 × 4회이고, 조합 assertion 수와 상위 테스트 수를 혼동하지 않았다.
- timezone은 `UTC`, `Asia/Seoul`, `America/New_York`, `Pacific/Kiritimati`다. `tz-matrix-test.sh`에는 `TZ_MATRIX_GO_CACHE=/tmp/mtd-w-n18s-go-cache`를 명시했다.

## 검사 표

최종 커밋 `32864e35...`의 tree는 `32a7694...`와 동일하다. 표의 커밋이 아닌 40자리 대상값은 검사 당시 고정한 staged Git tree object이고, `+dirty:` 뒤 값은 당시 `git diff HEAD`의 SHA-256이다. 늦은 최종 변경은 Rust/Go calendar validator와 그 테스트뿐이다. `27bd601...` 또는 `4cdb4aae...` 결과는 이후 해당 소비자 소스가 바뀌지 않은 경우에만 재사용했다. gateway strict는 validator 수정 전 결과로만 표시하고, 최종 커밋은 Rust/Go calendar 20건씩 4TZ와 Go 전체 653건으로 다시 고정했다.

| 검사명 | 명령 | 대상 SHA | 선택 수 | exit | 로그 경로 | 결과 |
|---|---|---:|---:|---:|---|---|
| commit/tree·clean 대응 | `test "$(git rev-parse HEAD^{tree})" = 32a7694... && test -z "$(git status --porcelain)"` | `32864e35...` | 2 | 0 | `/tmp/w-n18s-tree-commit-map.log` | 통과 |
| 생성물 drift | `python3 scripts/check-generated-drift.py` | `32a7694...` | 91 | 0 | `/tmp/w-n18s-generated-drift-final.log` | 통과 |
| domestic mirror | `python3 tools/codegen/gen_domestic_session_contract.py --check` | `6d374245...+dirty:c89a...` | 2 | 0 | `/tmp/w-n18s-domestic-contract-mirrors.log` | 통과 |
| Rust calendar·historical·live 직접 소비자 | `for filter in calendar_contract::tests historical_reader::tests data_integrity_ledger::live_snapshot::tests; do CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target cargo test -q "$filter" -- --test-threads=1; done` | `32a7694...` | 16 | 0 | `/tmp/w-n18s-rust-direct-consumers-final.log` | 통과 |
| Rust calendar 최종 4TZ | `for zone in UTC Asia/Seoul America/New_York Pacific/Kiritimati; do TZ="$zone" CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target cargo test -q calendar_contract::tests -- --test-threads=1; done` | `32864e35...` | 20 | 0 | `/tmp/w-n18s-rust-calendar-4tz-commit.log` | 통과 |
| gateway 전체 UTC | `TZ=UTC GOCACHE=/tmp/mtd-w-n18s-go-cache go test -count=1 ./...` | `32a7694...` | 653 | 0 | `/tmp/w-n18s-gateway-full-utc-final.log` | 통과 |
| Go calendar 최종 4TZ | `for zone in UTC Asia/Seoul America/New_York Pacific/Kiritimati; do TZ="$zone" GOCACHE=/tmp/mtd-w-n18s-go-cache go test ./handlers -run TestCalendar -count=1 -v; done` | `32864e35...` | 20 | 0 | `/tmp/w-n18s-go-calendar-4tz-commit.log` | 통과 |
| 폐지 코드 광역 계약 | `python3 -m pytest -q tests/architecture/n18_aftermarket_code_contracts.py` | `32a7694...` | 2 | 0 | `/tmp/w-n18s-abolished-code-contract-commit-tree.log` | 통과 |
| 타 묶음 소유/명시 금지 파일 동일성 | `git diff --exit-code 6d374245 --` + 원로그 첫 줄의 13개 정확한 경로 | `32864e35...` | 13 | 0 | `/tmp/w-n18s-forbidden-head-equality.log` | 통과 |
| staged diff 형식 | `git diff --cached --check` | `32a7694...` | 37 files | 0 | `/tmp/w-n18s-staged-diff-check.log` | 통과 |
| Rust session 4TZ | `for TZ in UTC Asia/Seoul America/New_York Pacific/Kiritimati; do CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target cargo test session::tests; cargo test n18_order_intent_tests; done` | `27bd601...` | 116 | 0 | `/tmp/w-n18s-rust-session-4tz.log` | 통과 |
| TS domestic session 4TZ | `for TZ in UTC Asia/Seoul America/New_York Pacific/Kiritimati; do TZ=$TZ node --import tsx --test src/components/markets/shared/desk/domestic-session.test.ts; done` | `27bd601...` | 16 | 0 | `/tmp/w-n18s-frontend-session-4tz-final.log` | 통과 |
| gateway strict 4TZ+control | `TZ_MATRIX_ROOT=/home/better0101/projects/mytradingdesk/.worktrees/w-n18s TZ_MATRIX_GO_CACHE=/tmp/mtd-w-n18s-go-cache GOCACHE=/tmp/mtd-w-n18s-go-cache CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target bash scripts/tz-matrix-test.sh gateway --strict` | `27bd601...` | 5 suite runs | 0 | `/tmp/w-n18s-tz-gateway-strict-retry.log` | 통과(validator 수정 전) |
| LS feed strict 4TZ+control | `TZ_MATRIX_ROOT=/home/better0101/projects/mytradingdesk/.worktrees/w-n18s TZ_MATRIX_GO_CACHE=/tmp/mtd-w-n18s-go-cache GOCACHE=/tmp/mtd-w-n18s-go-cache CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target bash scripts/tz-matrix-test.sh feed --strict` | `27bd601...` | 5 suite runs | 0 | `/tmp/w-n18s-tz-feed-strict.log` | 통과 |
| engine strict 4TZ+control | `timeout 240s env TZ_MATRIX_ROOT=/home/better0101/projects/mytradingdesk/.worktrees/w-n18s TZ_MATRIX_GO_CACHE=/tmp/mtd-w-n18s-go-cache GOCACHE=/tmp/mtd-w-n18s-go-cache CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target bash scripts/tz-matrix-test.sh engine --strict` | `27bd601...` | 0 complete / 5 planned | 124 | `/tmp/w-n18s-tz-engine-strict.log` | 실패 |
| Rust N18 선택 회귀 | `CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target cargo test n18_ -- --list && CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target cargo test n18_ -- --nocapture` | `27bd601...` | 22 | 0 | `/tmp/w-n18s-rust-n18.log` | 통과 |
| Rust candle 기대값 | `CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target cargo test candle_expectations::tests -- --nocapture` | `6d374245...+dirty:a6f7...` | 24 | 0 | `/tmp/w-n18s-rust-candle-contract.log` | 통과 |
| LS market feed 전체 | `GOCACHE=/tmp/mtd-w-n18s-go-cache go test -count=1 ./...` | `6d374245...+dirty:00da...` | 175 | 0 | `/tmp/w-n18s-ls-full-embed.log` | 통과 |
| LS coordinator N18 | `GOCACHE=/tmp/mtd-w-n18s-go-cache go test -count=1 ./... -run TestN18 -v` | `27bd601...` | 2 | 0 | `/tmp/w-n18s-ls-coordinator-n18.log` | 통과 |
| frontend typecheck 최초 | 주 설치본의 `tsc --noEmit` | `6d374245...+dirty:49ff...` | 1 | 2 | `/tmp/w-n18s-frontend-typecheck.log` | 실패 |
| frontend typecheck 재시도 | 검사 전용 `node_modules` symlink 후 `node_modules/.bin/tsc --noEmit` | 같은 소스 | 1 | 0 | `/tmp/w-n18s-frontend-typecheck-retry.log` | 통과 |
| frontend ESLint | 변경 TS/TSX 3파일 eslint | `27bd601...` | 3 | 0 | `/tmp/w-n18s-frontend-eslint.log` | 통과 |
| 브라우저 목록 | `N13_SOURCE_PHASE=staged N13_EXPECTED_HEAD=6d374245... N13_EXPECTED_TREE=4cdb4aae... N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts-w-n18s WEB_GATEWAY_URL=http://127.0.0.1:18080 npm run test -- --config=playwright.n13.config.ts specs/n18-aftermarket.spec.ts --project=desktop-chromium --project=mobile-chromium --list` | `4cdb4aae...` | 10 | 0 | `/tmp/w-n18s-browser-list.log` | 통과 |
| 브라우저 desktop+mobile | 앞 명령에서 `--list`만 제거 | `4cdb4aae...` | 10 | 0 | `/tmp/w-n18s-browser-e2e.log` | 통과 |
| 브라우저 시행 전 desktop | `N13_SOURCE_PHASE=staged N13_EXPECTED_HEAD=6d374245... N13_EXPECTED_TREE=27bd601... N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts-w-n18s WEB_GATEWAY_URL=http://127.0.0.1:18080 npm run test -- --config=playwright.n13.config.ts specs/n18-aftermarket.spec.ts --project=desktop-chromium --grep '시행 전'` | `27bd601...` | 1 | 0 | `/tmp/w-n18s-browser-legacy.log` | 통과 |
| validation suite 계약 | `.venv-tests/bin/python -m pytest -q tests/architecture/validation_suite_contracts.py` | `27bd601...` | 10 | 0 | `/tmp/w-n18s-validation-contracts-final.log` | 통과 |
| 보고서·원로그 참조 무결성 | `bash /tmp/w-n18s-report-integrity-check.sh` | `32864e35...` | 28 logs | 0 | `/tmp/w-n18s-report-integrity.log` | 통과 |

### 실패·재시도 원로그

- 초기 gateway strict는 N18 관련 기존 routing 기대 2건과 worktree에 없는 archive fixture 1건으로 실패했다(`/tmp/w-n18s-tz-gateway-strict.log`, exit 1). routing 기대는 시행 전 동등성과 시행 후 예외를 분리해 수정했다. archive fixture는 주 저장소의 tracked archive를 읽기 전용 symlink로 제공했고, 최종 strict 5회와 gateway 653건이 통과했다. symlink는 커밋 전에 제거했다.
- engine strict는 첫 engine suite가 240초 안에 끝나지 않았다. 기준 `6d374245`에 W-R04의 watch persistence 장기 실행 수리가 포함되지 않은 사실은 확인했지만, 이번 timeout의 정확한 원인은 해당 실행에서 특정하지 못했다. exit 124이며 5회 중 완주 0이므로 통과로 보지 않는다. 직접 영향 4TZ Rust 116건과 최종 calendar 20건은 별도 완주했다.
- frontend typecheck 최초 실패는 worktree에 dependency resolution이 없었기 때문이다. 주 저장소 설치본을 읽는 검사 전용 symlink로 재실행해 통과했고 symlink는 제거했다.
- 개발 초기에 `CARGO_TARGET_DIR` 없이 `cargo check -q`를 시작했다가 즉시 중단하고 생성된 worktree `target`만 삭제했다. 이후 모든 Rust 검사는 `/tmp/mtd-w-n18s-target`을 사용했다. 이 최초 출력은 원로그로 보존하지 못했으며 통과로 보고하지 않는다.
- 개발 중 `cargo fmt --manifest-path ... -- <file>`가 crate 전체를 포맷해 범위 밖 파일을 일시 변경했다. 본인이 만든 포맷 변경만 HEAD로 복원하고 이후 대상 파일에만 `rustfmt`를 적용했다. 최종 13개 금지/타 소유 파일의 기준 동일성을 `/tmp/w-n18s-forbidden-head-equality.log`로 확인했다.
- 초기 몇 차례 좁은 개발 검사 출력과 초기 포맷 출력은 metadata wrapper 적용 전이라 원로그를 남기지 못했다. 이후 실패도 exit 0으로 바꾸지 않고 `w-n18s-*retry*` 이름의 원로그에 보존했다. 보고 표는 최종 판정 또는 원인 설명에 필요한 로그만 싣는다.

## 브라우저 실제 열람

기존 저장 캡처는 desktop 3장과 mobile 2장, 총 **5장**이다. 기존 원로그의 **10은 E2E 테스트 수**이며 캡처 수가 아니다. 아래 기존 열람 기록은 최초 구현자의 기록이다. 추가 desktop 시간표 캡처와 이번 열람 결과는 W-N18S-b 절에 별도로 남긴다.

- `/tmp/n13-step1-artifacts-w-n18s/desktop-chromium-n18-aftermarket-light.png`
- `/tmp/n13-step1-artifacts-w-n18s/desktop-chromium-n18-aftermarket-dark.png`
- `/tmp/n13-step1-artifacts-w-n18s/desktop-chromium-n18-aftermarket-legacy.png`

앞 두 장에서 `KRX + NXT 애프터마켓` 라벨과 지원 미확인 안내를 확인했다. 캡처 아래가 잘려 A0 차단 문구는 시각 판정하지 않았고 자동 E2E assertion으로만 검증했다. legacy 장에서는 `NXT 애프터`를 확인했다. legacy 캡처의 차트 내부는 빈 상태였으므로 차트 정상으로 판정하지 않았다.

## 범위 결정 절 적용

### (a) 다른 묶음 소유가 아니어서 포함

- 승인된 `calendar_projection.go`와 직접 연결된 projection·calendar 계약 테스트를 포함했다.
- calendar proof의 시행 전 suppressed vocabulary 보존을 위해 Rust `calendar_contract.rs`와 Go `calendar_contract.go` 및 직접 테스트를 포함했다.
- 단독 frontend/LS Docker build context에서 계약 JSON을 읽지 못하는 연결 결함을 해결하기 위해 공통 codegen, frontend/LS 생성 mirror, generated drift manifest를 포함했다. 정본은 원본 JSON 한 벌이다.
- 기존 desk 상태 소비 표면인 desktop `DeskPage.tsx`, N13 source proof/E2E, gateway 주문 준비 경로, 정적 폐지 코드 검사를 포함했다.

### (b) 다른 묶음 소유라 보류

- `ls-coordinator/*.go`, `egress.go`는 W-D 소유이므로 제품 수정하지 않았다. 기존 `TestN18` 2건만 실행했다.
- `tests/architecture/ls_coordinator_contracts.py`의 worktree 판정 수리는 W-R04 소유이므로 수정하지 않았다.
- `desk/mobile/*`는 W-N15 소유이므로 mobile 라벨 연결은 보류했다. mobile E2E의 기존 주문 차단·상태 흐름은 실행했다.
- `PortfolioPanel.tsx`는 W-IJ, candle stores/ls coordinator는 W-D, writer authority는 W-A1/W-R04 범위라 수정하지 않았다. 최종 기준 동일성 검사를 남겼다.

## 보류·미해결

- **최종 통합 이월(최신 W-N18S-b 지시로 정정):** engine strict 4TZ+control의 이전 실행은 240초 timeout(exit 124), 완주 0회다. 이번 브랜치의 착수·완료 차단으로 취급하지 않으며 최종 통합 후보의 `validate-all.sh --full`에서 회수한다. 이번에는 관련 스위트 4TZ만 실행한다.
- **최종 통합 이월:** 지시서의 병렬 실행 절에 따라 `validate-all.sh` 전체는 이 브랜치에서 실행하지 않았다. 통합 담당이 고정 커밋을 병합한 최종 후보에서 실행한다.
- **운영 artifact:** 새 candle-slot raw SHA에 맞춘 NXT cutover artifact 재생성·검증이 필요하다. 운영 데이터와 Redis에는 접근하지 않았다.
- **Kiwoom 실시간 g/h:** 공식 의미는 고정했으나 저장소에 실시간 장상태 수신기가 없어 배선할 대상이 없다. 추측 수신기를 만들지 않았다.
- **LS 애프터마켓:** `OrdPtnCode` 공식값 미확인으로 typed 거부를 유지했다.
- **모바일 라벨:** W-N15 소유로 보류했다.
- **브라우저 시각 범위:** 자동 주문 차단 assertion은 통과했지만 현재 캡처에서 A0 문구는 화면 밖이어서 직접 시각 확인은 미확인이다.


## W-N18S-b

### 대상·완료 상태

- 구현: `gpt-5.6-sol` 지정 하위 잡 `/root/n18s_b_sol`의 단독 제품 작성·커밋. 상위 잡은 원본 증거 대조와 이 보고서 정정을 담당했다. Claude 감사·최종 통합 판정을 대신하지 않는다.
- 작업 공간 `/home/better0101/projects/mytradingdesk/.worktrees/w-n18s`, 브랜치 `w-n18s`, 기준 `32864e35c4e0ea208525c6fbc67f8d870b8428ec`.
- 제출 커밋 **`bc16c7eb4b89cedaf445c892175e9cd6dd192152`** — `국장 애프터 주문 충돌과 세션 경계를 보강`.
- 최종 tree `1d024d6ebe1e386ef45a91985857a32288b8df8b`, 변경 9파일, worktree clean. `docs/jobs/**` 커밋 0. 주 작업 공간은 이 보고서만 수정했다.
- W-N18S-b의 구현·관련 검사·캡처는 완료했다. push·main 통합·배포는 실행하지 않았다. `.env` 열람·수정·출력, 실브로커·실주문, 운영 Redis 접근은 수행하지 않았다.

### 변경과 검증 의미

1. `orders.go` 공통 execute 입구에서 GTP intent와 `stop_price>0` 또는 `use_broker_stop` 동시 지정을 HTTP 400, `code=gtp_stop_conflict`, `sent=false`로 거부한다. KIS `PlaceOrder`와 키움 직접 execute에도 같은 가드를 적용했다. KIS 41~47/27~29 매핑과 A0 정책·우선순위는 유지했다.
2. 키움의 실제 본문 생성·송신 부분을 `executeKiwoomRoutedOrder`로 분리하고 기존 execute가 호출하게 했다. 2026-09-14 08:35 KST에 고정한 mock에서 GTP 단독은 `trde_tp=40`, 스톱 단독은 `28`·`cond_uv=69000`, 충돌은 400으로 확인했다. OAuth는 양성 대조 전체에서 1회, 주문 본문은 정확히 2개이며 충돌에 의한 추가 송신은 0회다. HTTP `/execute`의 typed 충돌과 KIS·키움 직접 진입 거부도 검사했다. 라우팅 이후 송신 mock과 HTTP 상위 진입 검사를 구분하며 실계좌 도달 검증으로 확대하지 않는다.
3. ETF/ETN 가드를 공통 execute에서 `capability_revision`과 무관하게 적용한다. 기존 비LS Resolve 호출 조건은 유지해 KIS Rust resolution 호출을 새로 강제하지 않았다. 실제 `/execute`에서 첫 A0 판정은 15:59:59.999999999, 다음 capability 판정은 16:00으로 진행시키는 반례로 ETF·ETN 각각 `krx_aftermarket_etp_ineligible` 422를 확인했다. 고정 저녁 A0 거부도 별도로 확인했다. 연결된 KIS Rust upstream mock 호출은 모두 0회이며, 그 뒤 OAuth·계좌·원주문 경로에 진입하지 않는다. 프리·정규의 비차단 대조는 분류 helper 수준 검사다. 기존의 transport에 연결되지 않은 0 카운터 주장은 폐기했다.
4. Go `sessionLabel`의 15:30/15:40/16:00을 `nxt_after_order_open`·`nxt_after_execution_open`·`closing_price_end`로, Rust 최초 체결 시각을 `krx_opening_auction_open`·`nxt_pre_open`으로 치환했다. 기존 Go 세션 회귀와 Rust named-boundary 동등성 회귀를 4TZ로 확인했다. 계약 정본 값은 그대로다. Rust 파일에는 국소 rustfmt에 따른 같은 파일 내부 포맷 변경도 포함된다.
5. desktop `DeskPage.tsx`에서 기존 세션 hint를 화면에 표시해 시간표 문구를 캡처할 수 있게 했다. 새 시간표나 세션 계산을 복제하지 않았다. 모바일 소유 파일은 수정하지 않았다.

### 검사 표

시간대는 `UTC`, `Asia/Seoul`, `America/New_York`, `Pacific/Kiritimati`다. Go는 `GOCACHE=/tmp/mtd-w-n18s-go-cache`, Rust는 `CARGO_TARGET_DIR=/tmp/mtd-w-n18s-target`를 사용했다. 아래 선택 수는 테스트 실행 횟수이며 assertion 수가 아니다. 전체 실행 명령과 환경은 각 원로그 첫 줄에 있다.

| 검사·명령 | 처리 | 대상 | 선택 수 | exit | 원로그 |
|---|---|---|---:|---:|---|
| gateway: `go test -v -count=1 ./handlers -run 'Test(N18\|Kiwoom\|Order)'`, 4TZ | 새 실행 후 blob 동일성으로 최종 재사용 | `2e964124…` tree | 28×4=112 | 0 | `/tmp/w-n18s-b-gateway-4tz.log` |
| feed: `go test -v -count=1 . -run 'Test(DetectSession\|N18EffectiveDate\|DomesticSecond\|DomesticRequired)'`, 4TZ | 새 실행 후 blob 동일성으로 최종 재사용 | `48136d8d…` tree | 6×4=24 | 0 | `/tmp/w-n18s-b-feed-4tz.log` |
| Rust: `cargo test session::tests -- --nocapture` + `cargo test n18_ -- --nocapture`, 4TZ | 최종 소스 새 실행 | 최종 tree | (29+22)×4=204 | 0 | `/tmp/w-n18s-b-rust-4tz-final.log` |
| `python3 -m pytest -q tests/architecture/n18_aftermarket_code_contracts.py` | 새 실행 | 최종 tree | 2 | 0 | `/tmp/w-n18s-b-abolished-code.log` |
| `python3 scripts/check-generated-drift.py` | 새 실행 | 최종 tree | 91 | 0 | `/tmp/w-n18s-b-generated-drift.log` |
| desktop N13 E2E: `playwright test --config=playwright.n13.config.ts specs/n18-aftermarket.spec.ts --project=desktop-chromium` | commit phase 새 실행 | `bc16c7eb…` | 5 | 0 | `/tmp/w-n18s-b-e2e-desktop-n13-final.log` |
| `git ls-tree` gateway/feed 입력 blob 대조 | 재사용 근거 | 검사 tree → 최종 tree | 5+2 | 0 | `/tmp/w-n18s-b-reuse-proof.log` |
| Python: 최종 source proof의 Git 내용 SHA-256 대조·정본 불변 검사 | 새 대조 | `bc16c7eb…` | runtime 40 + snapshot 447 + 정본 3 = 490 | 0 | `/tmp/w-n18s-b-source-evidence.log` |
| Python: 기존 PNG 목록·E2E metadata 대조 | 보고 정정 | 기존 `32864e35…` 증거 | 5캡처+2로그 | 0 | `/tmp/w-n18s-b-report-correction.log` |

Gateway 재사용 대상 5파일은 `broker_kis.go`, `kiwoom_domestic.go`, `n18_aftermarket_order_test.go`, `n18_orders.go`, `orders.go`다. Feed는 `sessions.go`와 `sessions_test.go`다. 해당 검사 tree 이후 이 입력의 blob은 동일하며 나머지 변경은 Rust·desktop/E2E에 한정된다. Rust는 포맷 후 최종 tree에서 재실행했다. 최종 커밋 tree와 source proof의 runtime 40개·frontend snapshot 447개도 직접 대조했다.

최종 E2E는 `N13_SOURCE_PHASE=commit`, `N13_EXPECTED_HEAD=bc16c7eb4b89cedaf445c892175e9cd6dd192152`, `N13_EXPECTED_TREE=1d024d6ebe1e386ef45a91985857a32288b8df8b`, `N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts-w-n18s-b-final`, `WEB_GATEWAY_URL=http://127.0.0.1:18080`를 명시했다. 기존 설치 runner를 사용했고, N13 설정의 service worker 차단과 소스 확인을 유지했다. 검사 전용 dependency symlink는 종료 후 제거했다.

### 재시도·증거 한계

| 시도 | 선택/실행 | exit | 증거·판정 |
|---|---:|---:|---|
| 최초 E2E 목록·실행, runner PATH 없음 | 계획 5 / 실행 0 | 127 | `/tmp/w-n18s-b-e2e-list.log`, `/tmp/w-n18s-b-e2e-desktop.log` |
| 기존 runner로 E2E 목록 확인 | 발견 5 / 동작 실행 0 | 0 | `/tmp/w-n18s-b-e2e-list-retry.log`; 브라우저 통과 아님 |
| artifact 허용 prefix 불일치 | 계획 5 / 실행 0 | 1 | `/tmp/w-n18s-b-e2e-desktop-retry.log` |
| 후보 dependency 연결 실패 | 계획 5 / 실행 0 | 1 | `/tmp/w-n18s-b-e2e-n13-final.log`; 초기 b2 실패는 `/tmp/n13-step1-artifacts-w-n18s-b2/server-error.log`에 원인 보존, 당시 wrapper는 후속 실행에 덮여 독립 원로그 없음 |
| readiness 18118 / 실제 서버 18080 불일치 | 실행 0 | wrapper 미완 | 300초 중단 시도는 완성 원로그 없음. 통과 증거에서 제외 |
| 이미 빌드된 후보에 기본 Playwright 설정으로 실행 | 5 | 0 | `/tmp/w-n18s-b-e2e-desktop-final.log`; 지정 N13 gate 결과를 대신하지 않으며 최종 N13 실행으로 대체 |
| 초기 국소 Go 탐색 | 공식 선택 수 미기록 | 원로그 없음 | 공식 증거에서 제외; 최종 관련 4TZ 결과로 대체 |

실패·누락을 없던 것으로 취급하지 않는다. 위 이력과 별개로 최종 필수 결과는 원로그가 있는 유효한 소스에서 확보했다.

### 캡처와 실제 열람

기존 캡처는 **5장**, **10은 기존 E2E 테스트 수**로 정정했다. 이번 최종 desktop 실행은 5개 테스트와 4장 캡처(schedule/light/dark/legacy)를 생성했다. 새 시간표 증거는 다음과 같다.

- `/tmp/n13-step1-artifacts-w-n18s-b-final/desktop-chromium-n18-aftermarket-schedule.png` — Sol과 상위 잡 모두 실제 원본 열람 완료. desktop light·통합 축에서 `16:00~20:00 KRX와 NXT 애프터마켓 체결이 함께 진행 중입니다.` 문구를 확인했다.
- `/tmp/n13-step1-artifacts-w-n18s-b-final/candidate-source-proof.json` — 최종 커밋·tree와 일치.
- `/tmp/n13-step1-artifacts-w-n18s-b-final/network-counters.json` — API forward·unexpected·external·broker·order send 모두 0.

이번 상위 잡의 최종 시각 판정은 시간표 캡처 1장에 한정한다. 나머지 최종 캡처 3장의 생성과 자동 assertion을 전체 화면 열람으로 부르지 않는다. A0 제출 사유는 E2E assertion으로 확인했고 이 시간표 캡처에서는 화면 밖이므로 시각 확인은 미확인이다. 초기 b3 시간표 캡처도 열람했지만 최종 증거는 위 commit phase 캡처다.

### 이월·미확인·인계

- engine strict 전체 4TZ와 `bash scripts/validate-all.sh --full`은 최신 지시대로 이번에 실행하지 않았다. 최종 통합 후보에서 회수한다. 이전 240초 timeout을 이번 브랜치 차단이나 통과로 바꾸지 않는다.
- 운영 cutover artifact 재생성·배포 gate는 배포 담당에게 인계한다. 실계좌 주문·운영 브로커 동작·배포 완료는 검증하지 않았다.
- 모바일 신규 라벨은 W-N15 소유로 유지했다. LS 미확인 애프터 주문 코드는 계속 거부하며 이번 수정에서 매핑을 추측하지 않았다.
- 프리·정규 ETF 허용 대조는 helper 검증, ETF/ETN 독립 거부는 실제 HTTP 경계진행 mock, GTP 단독 매핑은 production routed 송신 경로 mock이라는 검증 범위를 보존한다.

서명: Codx

최종 보고 무결성: 보고서의 로그 16개 경로와 최종 판정 metadata 9개, 캡처 4개 존재·커밋 clean·`git diff --check`를 확인했다(exit 0). 원로그 `/tmp/w-n18s-b-report-integrity.log`.


## W-N18S-c — 검증 공백 보완·상단바 잘림 수리 (Codx)

- 기준: `bc16c7eb4b89cedaf445c892175e9cd6dd192152`
- 검사 시 고정한 staged tree(최종 커밋 tree와 동일): `6d406a27391f826813669c4c4aa393ddf402f12b`
- 커밋: `76179ad9dfe6ef33d2606294d6137d4775ca4473` (`HEAD^{tree}`가 위 검증 tree와 일치, worktree clean)
- 범위: feed 라벨 경계, revision 없는 `/execute` ETF/ETN 양성·음성 대조, 국장 데스크 상단바, 미연결 계측 제거, gateway B2 필터 보완

| 항목 | 결과 | 근거 |
|---|---|---|
| 1. feed `Label` 경계 | **통과.** 시행 전 2026-09-11·시행 후 2026-09-14의 15:29:59/15:30:00/15:30:01, 15:39:59/15:40:00/15:40:01, 15:59:59/16:00:00/16:00:01, 19:59:59/20:00:00/20:00:01을 명시했다. 4TZ에서 새 24케이스와 기존 계약 전초 검사를 실행했다. 15:29:59 `동시호가`, 15:30~15:39:59 `종가매매·애프터접수`는 계약 phase와 기존 label 우선순위의 실제 결과이며 기대 완화가 아니다. | `/tmp/w-n18s-c-feed-4tz-final.log`, 상위 테스트 3×4=12회, 하위 케이스 포함 RUN 180회(새 라벨 24×4=96회), exit 0 |
| 2. ETF/ETN `/execute` | **통과.** `Asia/Seoul` 고정 2026-09-14 08:35·10:00에 revision 없는 일반주식·ETF·ETN 각각 실제 Fiber `/execute`를 통과시켰다. mock OAuth와 원주문 upstream을 각 요청당 1회 계측한다. 기존 16:00 ETF/ETN 422·upstream 0 및 16:30 A0 반례도 같은 `TestN18*` 필터에서 유지됐다. | `/tmp/w-n18s-c-gateway-4tz-final.log`, 상위 테스트 24×4=96회, 하위 케이스 포함 RUN 152회(새 양성 대조 6×4=24회), exit 0 |
| 3. DeskPage 잘림 | **통과.** 긴 시간표는 축소 가능+ellipsis+title로 바꾸고, 901~1500px 국장 데스크만 112px 두 줄 상단바로 만들었다. 1440×1100 desktop light/dark에서 종목명·세션 라벨·시간표 및 `미장으로`, 투자자 집계, 국민연금, 캔들 적재, 설정, AI 링크가 전부 viewport와 header bounds 안에 있음을 검사했다. 모바일 홈의 `미장` 전환 링크와 우측 설정도 100% viewport 안이며 상세 심볼 화면 수평 overflow가 없다. | `/tmp/w-n18s-c-e2e-final4.log`, 최종 영향 테스트 2/2, exit 0. 직전 전체 spec `/tmp/w-n18s-c-e2e-final3.log`, 10/10, exit 0(최종 후보 전체 실행으로 합산하지 않음). 최종 캡처 `/tmp/n13-step1-artifacts-w-n18s-c-final4/{desktop,mobile}-chromium-n18-aftermarket-{light,dark}.png` |
| 4. `transportCalls` | **통과.** helper에 연결되지 않아 항상 0이던 변수와 assertion을 제거했다. 실제 upstream 계측은 항목 2의 token/order counter와 기존 애프터 거부 counter만 남겼다. | `/tmp/w-n18s-c-static-contract.log`(0건), gateway 4TZ 로그 |
| 5. gateway B2 필터 | **통과.** 최종 4TZ 정규식에 `TestApplyKisBrokerStop`, `TestApplyKiwoomBrokerStop`을 명시적으로 포함했다. | `/tmp/w-n18s-c-gateway-4tz-final.log`, exit 0 |

### 프런트 검사·시각 열람

- ESLint: `/tmp/w-n18s-c-eslint-final.log`, 변경 TSX/Playwright spec 2파일, exit 0.
- TypeScript: `/tmp/w-n18s-c-tsc-final.log`, frontend tsconfig, exit 0.
- 최종 light/dark 원본을 Sol과 root가 각각 직접 열어 1440×1100에서 첫 줄과 두 번째 줄이 모두 header 안에 있고 오른쪽 유틸리티가 잘리지 않음을 확인했다. 모바일 light 원본도 Sol이 직접 열어 상세 화면 수평 잘림이 없음을 확인했다.
- final3 전체 10개 실행 뒤 국장 상단바 높이와 bounds assertion을 보완했으므로, 최종 tree에서는 직접 영향 첫 테스트 desktop/mobile 2개를 재실행했다. final3의 나머지 8개는 같은 제품 로직에서 통과했지만 최종 tree 전체 통과로 과장하지 않는다.

### 실패·보류·이월

- 최초 feed 기대를 15:29:59 본장, 15:30~15:39:59 장후시간외로 잘못 두어 재현 실패했고 실제 phase/label 우선순위 확인 후 교정했다. 이 임시 출력은 별도 원로그로 보존하지 못했다.
- 최초 gateway 양성 대조는 `Auth=nil`로 panic했다. mock OAuth를 실제 연결해 token/order를 분리 계측했다. 이 임시 출력은 별도 원로그로 보존하지 못했다.
- 최초 E2E runner 미발견 exit 127 원로그는 후속 `/tmp/w-n18s-c-e2e.log` 작성 때 덮어써 유실됐다. 실제 runner 절대경로로 교정했다.
- `/tmp/w-n18s-c-e2e.log`에는 모바일 상세 하단 주문 버튼을 즉시 viewport에 요구한 과도 assertion 실패(9/10)와 trace가 보존돼 있다. 홈 상단 `미장`·설정을 검사하는 것으로 교정했다.
- `/tmp/w-n18s-c-e2e-final2.log`에는 중복 global/desk `투자자 집계` strict locator 실패(9/10), `/tmp/w-n18s-c-e2e-final3.log`에는 10/10 통과가 보존돼 있다. final3 캡처 열람에서 56px 안의 두 줄이 상하로 잘린 것을 발견해 최종 112px/bounds 검사로 교정했다.
- engine strict 전체와 `bash scripts/validate-all.sh --full`은 지시대로 실행하지 않았으며 최종 통합으로 이월한다. 운영 cutover·push·main 통합·배포도 하지 않았다.

### 캡처 실제 열람

- `/tmp/n13-step1-artifacts-w-n18s-c-final4/desktop-chromium-n18-aftermarket-light.png`
- `/tmp/n13-step1-artifacts-w-n18s-c-final4/desktop-chromium-n18-aftermarket-dark.png`
- `/tmp/n13-step1-artifacts-w-n18s-c-final4/mobile-chromium-n18-aftermarket-light.png`
- source proof: `/tmp/n13-step1-artifacts-w-n18s-c-final4/candidate-source-proof.json` (`6d406a27391f826813669c4c4aa393ddf402f12b`)

서명: Codx

### 원본 증거 대조·한계

- 구현은 지정 `gpt-5.6-sol` 하위 작업 `/root/sol_n18s_c` 한 명이 담당했고, root는 읽기 대조·캡처 열람·이 보고서 추가만 수행했다. Claude의 감사·최종 판정을 대신하지 않는다.
- `/tmp/w-n18s-c-source-evidence.log`: 최종 커밋과 candidate source proof의 runtime 40개·snapshot 447개(총 487개) 콘텐츠 SHA-256 일치, 최종 Git tree 일치, clean, 변경 5파일, `docs/jobs` 커밋 0, diff 형식 검사 exit 0. 최종 캡처는 각각 1440×1100이며 root도 두 장 모두 실제 열람했다.
- 최종 network counters의 API forward·unexpected·external·broker·order send는 모두 0이다. ETF/ETN Go 검사는 로컬 mock 호출만 계측했다. 실제 브로커·실계좌 동작을 검증한 것으로 해석하지 않는다.
- gateway의 KIS·키움 broker stop 전용 상위 테스트는 각각 정확히 4회 실행됐다. feed의 RUN 180과 gateway의 RUN 152는 하위 케이스를 포함한 실행 시작 행 수이며 상위 테스트 개수와 구분한다.
- ESLint JSON에서 실제 검사 2파일 각각 error 0·warning 0을 확인했다. 명령 stderr의 Next pages 디렉터리 안내는 별도로 남아 있다. 최초 ESLint·tsc 도구 연결 실패(exit 1)는 `/tmp/w-n18s-c-eslint.log`, `/tmp/w-n18s-c-tsc.log`에 보존됐고 최종 실행으로 대체됐다.
- 항목 (1)~(5)의 최종 지정 검증은 통과했다. 초기 feed 기대값 실패·Auth panic·E2E runner 실행 실패의 일부 원로그는 유실되어 해당 시도는 원본으로 재확인할 수 없다. 최종 유효 로그와 구분한다.
- 시각 판정은 지정 1440×1100 desktop light/dark와 기존 mobile 프로젝트 범위다. 901~1500px의 모든 중간 폭을 전수 검사하지 않았다. 최종 후보에서 E2E 전체 10개를 다시 실행하지 않았으며, 변경 영향 첫 테스트 2개를 실행한 결과다.
- 주 작업 공간에는 이 보고서에 본 절만 추가했으며 기존 내용은 바이트 단위로 보존했다. `.env` 열람·수정·출력, 실브로커·실주문, 운영 Redis 접근, push·main 통합·배포는 수행하지 않았다.
