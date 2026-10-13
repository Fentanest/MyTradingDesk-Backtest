# N18 A1F 즉시 구현 완료 보고 — 2026-09-20

## 1. 실행 기준과 보존 상태

- 실행 정본: `docs/jobs/todo/n18-a1f-execution-20260919.md`
  - SHA-256: `11dc48bf57b615b832dcbf22dbcf4267b98cdc18c145591f1819708f24357fc7`
- worktree: `/home/<user>/projects/mytradingdesk-worktrees/n18_chain-20260919`
- 기준 HEAD: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa` (detached)
- 인수한 실제 index tree: `520d126dc8c11be74cfc0976e5fa2266ccaf3950`
- 구현 후보용 alternate index: `/tmp/n18-a1f-index-20260920-v4`
- 최종 candidate tree: `838917cf14c34bef9ac5dddf6dc0a217a6d1202c`
- 최종 N18 diff: 44 files, 2,883 insertions, 98 deletions
- 정리 후 실제 `git write-tree`: `520d126dc8c11be74cfc0976e5fa2266ccaf3950`

기존 staged 52경로는 reset·clean·unstage하지 않았다. N18 변경은 실제 index에 올리지 않고 unstaged/untracked로 유지했으며, 검사에만 alternate index를 사용했다. 임시 `node_modules` symlink 세 개는 모두 제거했다. 커밋·push·배포와 broker/계좌/토큰/실주문 호출은 실행하지 않았다.

보호 계약 bytes는 기준 tree와 동일하다.

| 파일 | SHA-256 |
|---|---|
| `apps/open-trading-api/contracts/temporary-order-policy.json` | `1d4e6b99d69332bea6bed5d4750880084be6d8f25d04f1dd0f0b526529f0563d` |
| `apps/open-trading-api/contracts/domestic-session-contract.json` | `820dd28b457c035168e501d1e5440f8e20ed99abf173b49bf2650865a2829e4a` |
| `apps/open-trading-api/contracts/candle-slot-contract.json` | `68537dcf76a687cb9b77d5f0ea083440716a5b2c05eca71566c0a556b3d23ffd` |

## 2. 완료한 즉시 구현과 명시적 미지원 분기

1. LS t8451 로컬 원문을 byte-copy 첨부하고 MANIFEST에 출처·수집시각·크기·SHA를 기록했다. 첨부는 27,938 bytes, SHA-256 `94bc7f276ca4f32207a7bd9d6de1ce91f5f738eacfa772e172b7bf6e6d73479a`이며 원문과 `cmp`가 일치한다. LS/Kiwoom 명세는 확인된 항목만 고쳤고 합성 응답으로 표기하지 않았다.
2. 순수 broker 사실 fixture에 KIS WS 신필드, KIS venue/operation별 코드, Kiwoom GTP/KRX 미확정 구별, LS t8451 필드, Toss 미확정을 함께 고정했다. 확인된 코드는 실행 sender에 연결하지 않았다.
3. KIS codegen 입력에 신 WS 필드와 `comp_interest`의 신 TR `HHPST070200C0`, 필수 `DATA_GB`, paper 미지원을 반영했다. 생성된 `TRSpec.Preflight`는 해당 TR에만 적용하며 다른 TR의 nil 동작과 `ForMode` fallback은 유지한다. 누락·blank·1/2/3 이외 값과 paper는 token/business 호출 전에 닫힌다.
4. KIS WS는 count=1이면서 정확한 신 record 길이일 때만 시장 phase/예상체결 거래소를 해석한다. 구판·count>1·미지 코드는 기존 가격/수량을 유지하고 새 메타데이터를 `None`으로 둔다. browser frame까지 raw/해석 optional 필드를 전달한다.
5. LS t8451 header 여섯 필드를 `missing / blank / zero / valid / invalid`로 분리했다. `HHMMSS` 실제 범위와 `dshmin` 두 자리 십진 규격을 검사하며 candle OHLCV parser는 유지했다. t8452/3 활성화는 하지 않았다.
6. gateway의 daily/minute/today와 order capability에 read-only `aftermarket_support` sibling을 추가했다. 시행 전은 `not_effective/before_effective_date`, 이후 계약 미완은 `unavailable/contracts_pending`, 날짜·달력 증거 부족은 `unavailable/calendar_unverified`다. core 봉 사실, N17 expiry, order revision/eligibility, A0 `block_reason`은 유지했다. `market_minute_candles.go`는 이미 `seriesFactsJSON` 조립점을 공유하므로 별도 diff 없이 같은 sibling을 받는다.
7. frontend decoder는 sidecar 부재·malformed·미지 enum을 지원 미확인으로만 처리한다. J/UN에는 정확히 `KRX 애프터마켓 데이터 지원 미확인`을 표시하고 NX와 시행 전에는 숨긴다. 축 전환과 늦은 이전 응답에서 이전 support 상태를 되살리지 않는다. 주문 패널은 capability의 기존 `block_reason`을 제출 비활성 사유로 먼저 사용하며 취소 조작은 유지한다.
8. legacy graph의 close 미지정 930분과 명시 close 저장/reload fixture를 추가했다. A0 실제 HTTP 경로에서 4 broker와 확인된 KIS 코드를 모두 차단하고 cancel·해외 분류를 보존했다. 기존 offline N13 runner에 desktop/mobile, J/NX/UN, missing/invalid/pre-effective, rows/axis_empty/N17 expired, A0 경계, 4 broker, cancel, `comp_interest` preflight fixture를 연결했다.

## 3. 생성 경로와 source proof

다음 순서로 생성했다.

```text
python3 apps/open-trading-api/tools/build_tr_registry.py --pretty
python3 apps/open-trading-api/tools/codegen/gen_go_handler.py --category domestic_stock --surface quote
python3 apps/open-trading-api/tools/codegen/gen_ts_sdk.py
python3 apps/open-trading-api/tools/codegen/gen_ws_subscribe.py
```

- registry: 334 specs
- 실제 생성 diff: `tr_registry.json`, `generated_domestic_stock_quote.go`, `ws_generated.rs`
- 양 frontend generic query SDK는 입력 계약상 byte diff가 없었다.
- `GIT_INDEX_FILE=/tmp/n18-a1f-index-20260920-v2 python3 scripts/check-generated-drift.py`: PASS, 명시 manifest 89 files, drift 0. 이후 변경은 `tests/e2e/specs/n18-aftermarket.spec.ts`와 `tests/e2e/support/n18-aftermarket-fixture.ts`뿐이라 generator 입력·출력 bytes는 최종 candidate에서도 같다.

최종 browser source proof:

- `/tmp/n13-step1-artifacts-n18-a1f-20260919/candidate-source-proof.json`
- `/tmp/n13-step1-artifacts-n18-a1f-20260919/candidate-manifest.json`
- `ready=true`, verified HEAD/tree = `d2b51ebb…` / `838917cf14c34bef9ac5dddf6dc0a217a6d1202c`
- runtime sources 31개, snapshot 440 files / 4,680,322 bytes
- snapshot digest: `59c3c0b7e565224d601af650d3c0954ffea3b47bba65781c2e7a077284936b98`
- proof SHA-256: `0f71a4163570a170f2db3b871e38e60f9df2c778eebae96868721c539d1fc3b6`
- candidate staged diff SHA-256: `10526c476af426d65572b5ee2e2692cdf4db09a05e2af78a97f0755cd570fcaa`
- `/tmp/n13-step1-artifacts-n18-a1f-20260919/network-counters.json`: API forward, unexpected, external, broker, order send 모두 0
- test별 network counter 10개도 `deniedMutations=0`, `externalRequests=0`, `unexpectedRequests=[]`

화면 캡처:

| 파일 | SHA-256 |
|---|---|
| `desktop-chromium-n18-aftermarket-light.png` | `fd69907a7f0f1e420fa927fd90997a6b146aee0ca52d09128444d39f037dacbb` |
| `desktop-chromium-n18-aftermarket-dark.png` | `c2ff0819d91e927fc38d2173814452e83339f4c85d3dc91eab5bfa9e004f22e7` |
| `mobile-chromium-n18-aftermarket-light.png` | `9285632dd62b8196c3c311c31b13e690d309659fab868ced7965abdd0069ce53` |
| `mobile-chromium-n18-aftermarket-dark.png` | `de4dc16960c67947af959d974315f8979c9622fc70bd61cf65628be86dc9c844` |

최종 desktop trace 5개는 `/tmp/n13-step1-artifacts-n18-a1f-20260919/playwright-results/`에 있다. 최종 mobile 실행도 trace-on으로 5/5 통과했으나, 같은 Playwright output directory를 쓰는 뒤이은 desktop source-proof 재실행이 해당 디렉터리를 정리해 mobile trace zip은 남지 않았다. mobile 캡처와 test별 network counter는 보존됐다.

## 4. 검사 결과

| 검사 | 결과 |
|---|---|
| Go `TestN18A1F` | 6 top-level + 8 subtests PASS, 실패/skip 0 |
| Rust `cargo test n18_a1f_ -- --nocapture` | 7 PASS, 실패/skip 0, 1,038 filtered out |
| frontend 지정 3파일, `TZ=UTC` | 12 PASS, 실패/skip 0 |
| 같은 frontend 검사, `TZ=Asia/Seoul` | 12 PASS, 실패/skip 0 |
| 같은 frontend 검사, `TZ=America/New_York` | 12 PASS, 실패/skip 0 |
| 같은 frontend 검사, `TZ=Pacific/Kiritimati` | 12 PASS, 실패/skip 0 |
| frontend `tsc --noEmit` | PASS |
| 변경 frontend ESLint | 오류 0; 기존 `kr.ts:1130 minuteLabelFromTs` unused 경고 1 |
| generated drift | PASS, 89 files, diff 0 |
| 기존 Go focused 1 — A0/auth/cancel/revision/supervised mock | 5 top-level PASS |
| 기존 Go focused 2 — N6 routing/revision | 5 top-level + 24 subtests PASS |
| 기존 Go focused 3 — N2 projection/unknown | 3 PASS |
| offline Playwright `--list`, desktop | 5 selected |
| offline Playwright 최종 desktop | 5 PASS, 실패/skip 0 |
| offline Playwright 최종 mobile | 5 PASS, 실패/skip 0 |

검사 중 실패와 처리:

- 첫 frontend node 실행은 worktree에 `node_modules`가 없어 source 실행 전에 module resolution으로 실패했다. 설치나 온라인 조회 없이 기존 workspace 설치를 임시 symlink로 연결해 네 TZ 48/48을 통과시켰고 symlink는 제거했다. 최초 symlink 명령은 잘못된 cwd라 대상 생성 전에 실패했다.
- 첫 desktop E2E는 3 PASS / 2 FAIL이었다. fixture의 `StorageEvent` 생성자와 N17 expired today의 `partial` 계약을 기존 구현에 맞춰 고친 뒤 최종 5/5를 통과했다.
- 첫 mobile E2E는 4 PASS / 1 FAIL이었다. 모바일 “주문” 컨트롤의 실제 role이 `button`인데 spec이 `tab`으로 찾던 locator를 고친 뒤 최종 5/5를 통과했다.
- Rust 실행에 기존 `store_routes/today_tests.rs:487` unused variable 경고 1이 있었고 실패는 아니었다.
- alternate index v1에 임시 symlink가 들어간 것을 source proof 전에 발견해 폐기했다. v2부터 해당 경로를 제외했고 최종 v4에도 없다.

다음 정본 지정 명령은 2026-09-20 통합 담당의 “새 변경/실패가 없으면 반복 검사를 넓히지 말고 현재 focused 결과를 정리” 지시에 따라 이번 묶음에서 실행하지 않았다. PASS로 표기하지 않는다.

- LS feed `TestN6CalendarProjectionReplacesWeekendOnlyAuthority`
- Rust `kis_ws::tests::`, `browser_frame_`, `parses_t845`, `graph_plan_session_open_trigger_gates_entries_not_exits` 개별 필터 재실행
- `bash scripts/tz-matrix-test.sh gateway --strict`
- `bash scripts/tz-matrix-test.sh engine --strict`
- `bash scripts/validate-all.sh --full`

## 5. 정확한 변경 파일 44개

```text
A apps/open-trading-api/api-gateway-go/handlers/domestic_aftermarket_support.go
A apps/open-trading-api/api-gateway-go/handlers/domestic_aftermarket_support_test.go
M apps/open-trading-api/api-gateway-go/handlers/generated_domestic_stock_quote.go
M apps/open-trading-api/api-gateway-go/handlers/market_daily_live.go
M apps/open-trading-api/api-gateway-go/handlers/market_minute_today.go
A apps/open-trading-api/api-gateway-go/handlers/n18_a1f_compat_test.go
A apps/open-trading-api/api-gateway-go/handlers/n18_broker_catalog.go
A apps/open-trading-api/api-gateway-go/handlers/n18_broker_catalog_test.go
M apps/open-trading-api/api-gateway-go/handlers/order_authority.go
M apps/open-trading-api/api-gateway-go/handlers/tr_proxy.go
M apps/open-trading-api/core-engine-rust/src/graph_runtime/interpreter_tests.rs
M apps/open-trading-api/core-engine-rust/src/kis_ws.rs
M apps/open-trading-api/core-engine-rust/src/ls_rest.rs
M apps/open-trading-api/core-engine-rust/src/ws.rs
M apps/open-trading-api/core-engine-rust/src/ws_generated.rs
M apps/open-trading-api/examples_llm/domestic_stock/asking_price_krx/asking_price_krx.py
M apps/open-trading-api/examples_llm/domestic_stock/asking_price_total/asking_price_total.py
M apps/open-trading-api/examples_llm/domestic_stock/ccnl_krx/ccnl_krx.py
M apps/open-trading-api/examples_llm/domestic_stock/ccnl_nxt/ccnl_nxt.py
M apps/open-trading-api/examples_llm/domestic_stock/ccnl_total/ccnl_total.py
M apps/open-trading-api/examples_llm/domestic_stock/comp_interest/chk_comp_interest.py
M apps/open-trading-api/examples_llm/domestic_stock/comp_interest/comp_interest.py
M apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/DeskPage.tsx
M apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/DeskTradePanel.tsx
M apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/kr.ts
M apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/types.ts
M apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/useDeskLiveData.ts
M apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/mobile/DeskMobileSymbol.tsx
A apps/open-trading-api/strategy_builder/frontend/src/lib/api/aftermarket-support.test.ts
A apps/open-trading-api/strategy_builder/frontend/src/lib/api/aftermarket-support.ts
M apps/open-trading-api/strategy_builder/frontend/src/lib/api/market.ts
M apps/open-trading-api/strategy_builder/frontend/src/lib/api/order-resolution.ts
M apps/open-trading-api/strategy_builder/frontend/src/lib/api/today-minute.ts
A apps/open-trading-api/tests/fixtures/n18-broker-facts-20260919.json
M apps/open-trading-api/tools/codegen/gen_go_handler.py
M apps/open-trading-api/tr_registry.json
M apps/open-trading-api/tr_registry.overrides.yaml
M docs/broker-apis/attachments/MANIFEST.md
A docs/broker-apis/attachments/ls/ls_t8451_property_20260919.json
M docs/broker-apis/kiwoom-rest-api-spec.json
M docs/broker-apis/ls-sec-openapi-tr-field-spec.json
A tests/e2e/specs/n18-aftermarket.spec.ts
M tests/e2e/support/n13-server.mjs
A tests/e2e/support/n18-aftermarket-fixture.ts
```

이 완료 보고서는 `docs/jobs/todo/**`의 ignored 로컬 기록이므로 candidate 44경로에는 포함하지 않았다.

## 6. 그대로 남긴 차단 범위

- LS t8451/2/3 및 t1901–6의 실제 broker 응답·venue/date/request/header/body 수집과 ETF/ETN default 판단
- B의 시행일 contract 선택, old/new source hash reader, persisted ledger/override migration, rollback 계약
- C의 공급자별 공식 D/W/M/Y OHLCV 귀속, finality/settlement, minute emission, live TTL·absolute expiry 정책
- 공식 U 가용성 및 history 합성/차단 정책
- D runtime eligibility 권위와 상품·관리/경고/위험 제외 범위
- 새 close 의미, N2 session/evaluation 정책, N16 index anchor, N10 의미 선택
- KIS 확인 코드의 sender 연결, LS/Kiwoom/Toss 미확정 주문 코드와 실제 broker 검증
- A0 감독 실주문(A0′), prepared command, 계좌·종목·수량 선택

따라서 이번 결과는 애프터마켓 데이터/주문의 가용 선언이 아니다. 미완 계약은 명시적으로 unavailable로 보이고 A0는 16:00 포함, 20:00 제외의 기존 권위를 그대로 유지한다.
