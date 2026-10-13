# N15 B/C/E/F 고정 계약 구현 보고 — Codx, 2026-09-19

N15 B의 `desk_all_sessions_v1` 제품 경로와, 이미 정해진 사실만으로 닫을 수 있는 C/E/F 소비·표시 경계를 구현했다. 원천·정책 증거가 없는 native 60분, 주간/프리 세션 D prefix, 무체결 및 공급 공백은 성공값으로 만들지 않고 명시적 `unavailable`로 남겼다. 실 브로커·원격·주문 호출, 전체 검사, 커밋, push, 배포는 수행하지 않았다.

## 기준과 변경 분리

- 작업 공간: `/home/<user>/projects/mytradingdesk-worktrees/n15_chain-20260919`
- 기준 HEAD: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`
- 상속 후보: N13 Stage3의 staged 52파일, 4,269 additions / 521 deletions. index를 수정하지 않았다.
- N15 변경: tracked unstaged 25파일과 신규 focused test 3파일. 임시 `node_modules` symlink는 검사 뒤 제거했다.
- 정본: `n15-us-session-candles-plan-20260908.md` v12, `n15-b-remainder-execution-20260913.md` exact wire v2, B1 구현·R1 보고, N16/N17 계약, `broker-api-survey-20260919.md`와 첨부를 대조했다.

## 구현 결과

### B — 전 세션 분봉과 서버 권위

- Rust 차트 route에 opt-in `view=desk_all_sessions_v1`, minute-only·`session=all`, 실제 상장 거래소 NAS/NYS/AMS 검증과 additive `desk_chart` schema 1을 연결했다. legacy view의 응답과 캐시 경계는 분리했다.
- B1의 같은 immutable `LiveSnapshot`에서 달력 상태, 실제 override 창, 세대와 최종 `is_current` fence를 함께 얻는 crate-private context를 만들었다. 달력 unknown/교체를 정규장 기본값으로 바꾸지 않는다.
- 요청 identity는 normalized symbol/exchange/period/days/to/limit/include_today와 고정 범위에 결속하고, 움직이는 `observed_to_ts`는 hash에서 제외했다. content generation은 실제 projection/원문 binding과 수용된 generation에 결속한다.
- 자체 집계 dispatch는 1/3/5/10/15/30분의 닫힌 집합이고 60분 및 그 밖 주기는 native다. 60분을 1분 합성으로 native라고 광고하는 경로는 없다.
- 원문 관측 행은 index/hash/timestamp/OHLCV를 보존한 `observed_rows`로 결속한다. 19:59와 3분 19:57 같은 경계 행은 `unconfirmed`로 남아 화면에는 보이지만 집계 atom, 확정 세션 수, 지표, forming/tick 권위로 승격되지 않는다.
- Go gateway는 새 query를 정규화해 전달하고 raw `desk_chart`를 보존한다. 캐시 키에 view와 실제 exchange를 넣고, 만료 응답은 과거 bytes/generation을 유지한 채 `stale/authority_expired`로 내리고 forming만 제거한다.
- controller는 종목 미선택 공통 달력 부트스트랩에만 NAS를 쓰며, 선택 뒤에는 실제 상장 거래소를 요구한다. 브라우저 ET 계산과 NAS listing fallback을 제거했다. US 세션 탭을 제거하고 상세/당일 분봉 모두 all-session 관측을 유지한다.
- raw stream은 현재 quote 필터 전에 차트 입력으로 분기한다. 원문 KST 날짜·시각과 ET 자기서술을 보존하며 recv time을 체결시각으로 쓰지 않는다. chart tick은 symbol/request generation/체결시각/세션/가격 basis/server forming binding이 모두 맞을 때만 기존 봉의 price/high/low를 갱신하고 서버 volume을 유지한다.
- 현재 quote/book/tape/spark는 유효한 서버 authority를 요구한다. GSH book의 날짜가 receipt-derived인 현행 입력에서는 quote provenance를 붙이지 않고 current book을 unavailable로 둔다. legacy 전 세션 spark를 현재 세션 값으로 대체하지 않는다.

### C — 결손·미정 표시 소비

- strict frontend decoder가 request, authority, range, windows, generation, projected rows, observed bindings/counts, forming을 검증한다. 새 필드가 없거나 identity가 다르면 성공 문맥으로 해석하지 않는다.
- 실제 봉과 gap/unavailable 표시를 분리하고, 미확정·증거 없음 배지/tooltip/세션 띠를 연결했다. 지표 계산은 unconfirmed/unavailable 및 timestamp gap에서 구간을 끊어 공백을 가로질러 잇지 않는다.
- `verified_no_trade` owner proof가 없는 현행 입력에서는 가격이나 0량 봉을 만들지 않는다. 원문 관측은 보존하되 projection은 all-null `unavailable`이다.

### E — 공급 정책 경계

- `generations.policy`를 decoder와 화면 문맥까지 보존하고, 정책이 없다는 사실을 명시한다. 기존 LS 18:00 안내 문구를 provider/TR/symbol/date/window/revision에 결속된 공급 정책으로 승격하지 않는다.
- 수용된 scoped policy artifact가 없으므로 `supply_unavailable` slot이나 admission/retry 변경은 만들지 않았다. 기존 ingestion queue와 다음 거래일/다른 창의 시도 의미는 그대로다.

### F — D 오늘 칸 표시 전용

- D에만 일반 candle/store row와 구별되는 표시 전용 타입을 연결했다. regular/after는 기존 provider unsettled D와 출처가 있는 보정 시드만 표시 후보이며, W/M/Y에는 F 객체를 만들지 않는다.
- daytime/premarket은 세션 시작부터 `as_of`까지 검증된 1분 prefix가 없으므로 명시적 unavailable이다. unavailable 객체에도 trading date/session/authority identity와 사유를 유지하며 화면에서 표시 전용임을 고지한다.
- 새 저장 producer나 writer 입력 변환을 만들지 않았다. 따라서 이 표시 객체는 canonical CSV/WAL/store 경계에 도달하지 않는다.

## 외부 증거 차단과 정상 unavailable

1. production N16 artifact는 현재 `capabilities=[]`, source/evidence generation null, price basis unknown이다. 자체 1/3/5/10/15/30분의 완전 1분 grid·무체결 proof를 확인할 수 없어 정상 OHLCV/forming/content authority를 발행하지 않는다.
2. native 60분 및 다른 native 주기의 실제 bucket/label/capability receipt가 없다. 결과는 `native_unverified`다.
3. daytime/premarket D의 완전 prefix와 no-trade proof가 없다. F는 `unavailable`이며 부분 거래를 정상 D로 합성하지 않는다.
4. provider/TR/symbol/date/window/policy revision/evidence에 묶인 공급 정책 artifact가 없다. E의 `supply_unavailable` 판정과 admission 변경은 보류 상태다.
5. GSH current book은 원본 거래일이 없고 날짜가 receipt-derived다. 현 상태에서 current book으로 사용하지 않는다.

이 항목들은 구현 오류가 아니라 정본이 요구한 외부 증거의 부재다. 향후 owner artifact를 인수하면 같은 schema/consumer 경계에서 positive 결과를 활성화할 수 있다.

## 집중 검사

| 검사 | 결과 |
|---|---|
| `cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml n15_desk -- --nocapture` | 3 passed, 0 failed, 1038 filtered. 상속 staged `today_tests.rs`의 기존 unused-variable warning 1건. |
| `go test ./handlers -run 'TestN15DeskChart|TestOverseasChartEngineURL|TestOverseasChartForwardsNormalizedParams' -count=1` | PASS |
| N15 desk/frontend 9파일 `node --import tsx --test ...` | 103 passed, 0 failed/skipped |
| frontend `tsc --noEmit` | PASS |
| 변경 TS/TSX + 신규 test 대상 ESLint | PASS, warning 0 |
| 대상 Rust 두 파일 `rustfmt --edition 2021 --check` | PASS |
| 대상 Go 두 파일 `gofmt -d` empty 확인 | PASS |
| `git diff --check` | PASS |

focused frontend 묶음은 all-session minute/slot 표시/forming bar, API decoder, chart tick, quote-only stream, watchlist/current 소비, account fixture를 포함한다. 브라우저 실행·캡처는 하지 않았다. 기존 실행서는 고정 후보 사본의 브라우저 실행을 root 후행으로 배정하며, 이번 작업에서는 UI 상태를 data attribute와 unit fixture로 고정했다.

최종 repository-wide/full validation과 Docker/운영 검사는 지시대로 실행하지 않았다. 커밋·staging·배포도 하지 않았다.

## 자체 변경 파일

- 서버: `market_overseas_chart.go`, `market_overseas_chart_test.go`, `ls_overseas_chart.rs`, `us_session_authority.rs`
- API/상태: `lib/api/market.ts`, `lib/api/overseas-market.ts`, `live/types.ts`, `types.ts`
- 소비 경로: `live/stream.ts`, `live/us-watchlist.ts`, `live/us.ts`, `live/chart-bar.ts`, `live/indicators.ts`, `live/useDeskLiveData.ts`, `live/useQuoteOnlyStream.ts`, `useDeskController.ts`
- UI: `DeskChartPanel.tsx`, `DeskFeaturePanels.tsx`, `DeskPage.tsx`, `mobile/DeskMobileHome.tsx`, `mobile/DeskMobileSymbol.tsx`
- 기존 test 수정: `account-live.test.ts`, `us-watchlist.test.ts`, `us.test.ts`, `useQuoteOnlyStream.test.ts`
- 신규 test: `desk-all-session-minutes.test.ts`, `desk-chart-slot-display.test.ts`, `desk-session-forming-bar.test.ts`

이 보고서는 `docs/jobs/todo/**` ignore 정책 때문에 git diff에는 나타나지 않지만 위 경로에 실제 생성했다.
