# W-N15 구현 보고 — 2026-09-21

## 결론

- 기준: `e36ced32`, 작업 브랜치 `w-n15`, 최종 HEAD `5f64058ccc1c7baffc783e2d123e67924d39490c` (tree `a96894f9c75ae0b0f1c59a0a70ef61ce4ef44d4f`).
- ① W-A1 receipt를 N15 B-2 자체 분봉 적격성에 연결했다. receipt가 정확히 한 슬롯을 증명하고 세대가 일치할 때만 1/3/5/10/15/30분 OHLCV와 증명된 forming을 표시한다.
- ② native 60분, ③ daytime/premarket D, ④ 공급 정책, ⑤ current book은 필요한 외부 artifact가 없어 typed unavailable을 유지했다. 이 네 상태는 구현 오류가 아니다.
- 표시 객체와 자체 집계는 저장하지 않았고 전략·백테스트·워치봇 입력에도 연결하지 않았다.
- 배포 판정: **차단**. ④ 공급 정책 artifact와 ⑤ GSH current book 원본 거래일이 없으므로 「전 세션 분봉·시세 계약 완성」 게이트를 충족하지 못한다.
- push, main 통합, 배포는 하지 않았다. 운영 Redis/6379, 운영 컨테이너, 실브로커, 실주문은 사용하지 않았다. 이번 제한 검사는 합성 receipt와 오프라인 fixture로 충분하여 격리 Redis도 시작하지 않았다.

## 커밋

| 구분 | SHA | 메시지 |
|---|---|---|
| 서버 | `564f01fc18a0520d9b4cbb58a6b2d398c2b7f1cb` | `미장 분봉 영수증 권위 연결` |
| 프런트 | `9fed4d67719c06cfd136bcc364cbcb0fee940b47` | `영수증 분봉 표시와 전 세션 고지 반영` |
| E2E | `5f64058ccc1c7baffc783e2d123e67924d39490c` | `미장 차트 4시간대 브라우저 검증 추가` |

`docs/jobs/**`는 어느 커밋에도 포함하지 않았다.

## 변경 파일과 연결 지점

| 파일 | 연결 지점 | 변경 |
|---|---:|---|
| `apps/open-trading-api/core-engine-rust/src/ls_overseas_chart.rs` | 2959, 2994, 3042, 3118, 3180, 3415 | W-E sidecar에서 기존 W-A1 receipt snapshot을 읽어 N15 표시 projection에 연결. exact-slot·세대·authority·forming gate, identity와 typed unavailable을 구현 |
| 같은 파일 | 6220, 6252, 6277, 6301, 6314, 6322 | receipt 정상/결손/실패/세대 변경/stale forming/공급 정책/F 반례 |
| `apps/open-trading-api/strategy_builder/frontend/src/lib/api/overseas-market.ts` | 883, 999, 1139 | 신규 typed reason과 `receipt_atoms`의 `owner_id/flush_seq/origin` decoder 보존 |
| `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/us.ts` | 463, 470, 510, 869 | timestamp 기준 receipt projection 결합, receipt-only forming 삽입, no-trade/gap 보존; 브라우저 봉 조립 금지 |
| 같은 파일 | 922, 966, 995, 1417, 1428, 1446 | current book fail-closed, 당일 3분봉 전 trading_date 창, quote/tape 원문 축·시각 gate 유지 |
| `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/desk-all-session-minutes.test.ts` | 304 | 배열 순서가 아닌 timestamp 결합과 서버 전용 forming bucket 회귀 |
| `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/DeskChartPanel.tsx` | 1068 | 고지 문구를 `확정 봉은 정규장 기준 공식 봉, 오늘 칸은 현재 세션 기준, 분봉은 전 세션`으로 고정 |
| `tests/e2e/playwright.n13.config.ts` | 36 | `N15_FOUR_ZONES=1`일 때 desktop/mobile을 4 IANA 존으로 확장 |
| `tests/e2e/specs/n15-us-session-candles.spec.ts` | 302, 340, 343, 377 | 실제 데스크 D/W/M/Y↔분봉, receipt 표시, native60 unavailable, warm-cache 추가 HTTP 0, 고지, 장치·존별 캡처 |

다른 묶음 소유인 `watch_bot/**`, `coordinate_retry.rs`, `session*.rs`, `pricing.go`, W-E 수송 로직, W-A1 receipt DTO/계약은 수정하지 않았다.

## ①~⑤ 상태

| 번호 | 최종 상태 | 근거 | 활성화에 필요한 artifact / 소유자 |
|---|---|---|---|
| ① 자체 1/3/5/10/15/30분 | **활성화** | `receipt_backed`는 `verified_trade`, `receipt_backed_generated`는 `verified_no_trade`로만 소비. exact slot 1건, 동일 calendar/source/price/evidence generation을 요구하고 `owner_id/flush_seq/origin`을 표시 identity에 보존 | W-A1 writer receipt 생산, N15-B 표시 소비. missing/conflict/truncated/실패는 계속 결손 |
| ② native 60분 | **unavailable 유지** (`native_unverified`) | generic 1분 receipt를 native 60으로 승격하지 않음. E2E에서 60m evidence unavailable 확인 | 실제 native bucket/label/capability가 결합된 receipt; native 원천/N16-0 증거 생산, N15-B 소비 |
| ③ daytime/premarket D | **unavailable 유지** | 세션 시작부터 `as_of`까지의 완전 prefix와 no-trade proof가 없어 F를 만들지 않음 | exact trading_date/window의 verified 1m prefix 또는 no-trade proof; N16-0 원자 증거 생산, N15-F 소비 |
| ④ 공급 정책 | **unavailable 유지** (`supply_unavailable`) | policy generation이 없고 LS 헤더 문구를 scoped policy로 승격하지 않음 | provider/TR/symbol/period/date/window/policy revision/evidence 결합 artifact; N15-E 정책 소유, N16-D admission/cache 소비 |
| ⑤ GSH current book | **unavailable 유지** | receipt-derived 날짜나 quote 시각을 책의 원본 거래일 증거로 쓰지 않음 | GSH 원문 book의 local date/time/source axis/trading_date; 원천·W-E 수송 소유 묶음이 생산하고 N15 current-book 소비 |

forming은 열린 동일 세션, 유효한 authority, `as_of`까지 증명된 prefix일 때만 표시하며 항상 forming이다. 과거 확정 봉으로 승격하지 않는다.

## 검증

모든 최종 로그 첫 줄에 대상 SHA, 명령, 선택 수, exit를 기록했다. full suite와 `validate-all`은 실행하지 않았다.

| 검사 | 선택 | 결과 | 원로그 |
|---|---:|---|---|
| Rust `n15_b_`, `n15_e_`, `n15_f_` × 4 TZ | 24 | PASS, fail 0, skip 0 | `/tmp/w-n15-rust.log` |
| Go 지정 regex × 4 TZ | 12 | PASS, fail 0, skip 0 | `/tmp/w-n15-go.log` |
| 프런트 변경 소비자 6파일 | 90 | PASS, fail 0, skip 0 | `/tmp/w-n15-frontend.log` |
| TypeScript `tsc --noEmit` | 1 project | PASS | `/tmp/w-n15-tsc.log` |
| 변경 프런트 파일 ESLint | 4 files | PASS, warning 0 | `/tmp/w-n15-eslint.log` |
| `tz-matrix-test.sh n15-b1 --strict` | 4 TZ × 15 | PASS, 네 존 동일 | `/tmp/w-n15-tz-matrix.log` |
| Playwright commit-mode desktop/mobile × 4 TZ | 8 | PASS (`8 passed`, 2.3m), external/unexpected/broker/order 0 | `/tmp/w-n15-e2e.log` |
| `git diff --check`, worktree clean | 2 | PASS | `/tmp/w-n15-hygiene.log` |

필수 반례는 Rust receipt 적격성(B/E/F), 프런트 세션 경계·구 서버·절단/결손/가격 충돌·지표 gap·D 미진입·원문 시각/DST 테스트로 고정했다. 실제 브라우저에서는 D/W/M/Y 양방향 전환, 1m receipt, native60 unavailable, 고지, warm-cache candle HTTP 추가 0을 네 존과 두 장치에서 확인했다. 별도 브라우저 시계 보정 없이 fixture 결과가 같았다.

### 선행 실패와 교정

- 최초 E2E staged 실행은 fixture의 `valid_until=60초`가 decoder 상한 30초를 어겼고 session-authority GET route가 빠져 8건 모두 동일 실패했다. 제품 계약을 약화하지 않고 fixture를 30초와 명시 route로 고친 뒤 staged 및 최종 commit-mode 8/8 통과했다.
- 원로그 재고정 첫 시도는 후보 backtester의 `node_modules` symlink가 빠져 webServer가 시작되지 않았다. worktree의 실행 의존성 symlink만 보완하고 별도 경로에서 같은 최종 커밋을 재실행해 8/8 통과했으며 검사 뒤 symlink를 모두 제거했다.
- `tz-matrix` 최초 재실행은 기본 Go cache가 읽기 전용이라 네 존 모두 동일 실패했다. 지시된 `GOCACHE=/tmp/mtd-w-n15-go-cache`를 명시해 재실행했고 네 존 모두 통과했다.
- Go 첫 수동 호출은 module 상위 경로에서 실행해 `go.mod`를 찾지 못했다. 실제 module `api-gateway-go`에서 같은 지정 regex를 재실행해 4 TZ 모두 통과했다.
- 프런트 의존성은 주 저장소의 기존 `node_modules`를 worktree에 임시 symlink하여 사용했고 검사 후 제거했다. 제품 파일이나 lockfile은 바꾸지 않았다.

## 브라우저 캡처

- desktop: `/tmp/mtd-w-n15-e2e/desktop/{UTC,Asia-Seoul,America-New_York,Pacific-Kiritimati}-final.png`
- mobile: `/tmp/mtd-w-n15-e2e/mobile/{UTC,Asia-Seoul,America-New_York,Pacific-Kiritimati}-final.png`
- 8개 모두 실제 열람했다. 지정 고지가 보였고 차트/라벨의 잘림·겹침은 발견하지 못했다.
- 실제 열람한 final 캡처의 commit source proof와 network evidence: `/tmp/n13-step1-artifacts/w-n15-final-5f64058c/`
- 실제 원로그 재실행 evidence: `/tmp/n13-step1-artifacts/w-n15-rawlog2-5f64058c/` (network counter 모두 0)

## 배포 게이트 항목표

| 항목 | 상태 | 증거/판정 |
|---|---|---|
| 미장 세션 탭 제거 | 완료 | `DeskPage.tsx:326`에서 세션 버튼은 KR에만 렌더. desktop/mobile 캡처에도 미장 선택 탭 없음 |
| 전 세션 분봉에 세션 필터 없음 | 완료 | `live/us.test.ts:453`, E2E request `session=all`, `desk_all_sessions_v1` |
| 당일 3분봉 trading_date 전체 창 | 완료 | `live/us.ts:966-1029`가 서버 days=1 전 행을 유지; `live/us.test.ts:735-765` |
| quote 원문 축·시각 | 완료 | `live/us.ts:1417-1460`; session_code와 원문 KST/ET 쌍만 사용하고 recv_ts fallback 금지 |
| book 원문 축·시각 | **미완/차단** | `live/us.ts:913-927`; GSH 원본 거래일 부재로 current book unavailable 유지 |
| tape 원문 축·시각 | 완료 | `useDeskLiveData.ts:1056-1067`; 원문 frame 순서와 tradeTime을 소비하고 현재 authority/stream 문맥을 유지 |
| 현재 spark 원문 축·시각 | 완료 | `live/us.test.ts:835-929`; 활성 세션 계열만 요청하고 authority/세션 부재 시 legacy fallback 없이 unavailable |
| scoped 공급 정책 | **미완/차단** | ④ artifact 부재. policy generation null을 정상 공급 정책으로 승격하지 않음 |

따라서 통합 후보를 배포 완료로 표시할 수 없다. ④·⑤ owner artifact를 인수한 뒤 해당 consumer 검사와 브라우저 상태를 재검증해야 한다.

## 미확인·이월

- ④ 공급 정책 artifact의 실제 production 표본과 policy generation은 미확인이다.
- ⑤ GSH book 원본 거래일/축을 제공하는 production payload는 미확인이다.
- native 60 bucket/label/capability receipt와 daytime/premarket D 완전 prefix/no-trade proof는 미확인이다.
- repository-wide/full validation, 최종 통합, push, 배포는 W-N18/통합 담당으로 이월했다.

## W-N15-b

### 결론과 커밋

- 기준 HEAD는 `5f64058ccc1c7baffc783e2d123e67924d39490c`, 최종 HEAD는 `0050a10c956ed0109d264de07c879d498c5a8086` (tree `84a70e51743b89c4ca65e0251821a7436465ab6e`)이다.
- 아래 세 커밋은 모두 `w-n15` 브랜치에서 만들었다. main 통합·push·배포는 하지 않았고 `docs/jobs/**`는 커밋하지 않았다.

| 구분 | SHA | 한국어 커밋 메시지 |
|---|---|---|
| 서버 | `3d36199ef1062931b11e82b060b9d7bdf372be5a` | `관측시각과 봉 증거 적격성 계약을 수리한다` |
| 프런트 | `f8cff68c904155a4fe1849bb3bcd8442e8c199dd` | `차트 증거 결손 상태를 화면에 보존한다` |
| E2E | `0050a10c956ed0109d264de07c879d498c5a8086` | `세션 전환과 결손 화면 회귀를 보강한다` |

### 차단 5건 수리와 수리 전 반례

| 차단 | 수리 내용 | 수리 전 반례: 재현 조건 | 계약상 기대값 | 수리 전 실제값 |
|---:|---|---|---|---|
| 1 | feed writer가 원문 frame의 `recv_ts`를 `observed_at`으로 minute atom마다 기록하고 gateway DTO를 거쳐 Rust 소비자까지 보존한다. 다음 분의 실수신이 직전 원자의 종료 증명이 되며, 누락·파싱 실패는 unknown으로 남긴다. 요청/flush 시각 대체는 없다. writer JSON→gateway 실제 HTTP→Rust 소비자 왕복 검사를 추가했다. | 정상 receipt와 OHLCV가 있어도 writer JSON에 `observed_at`이 없는 생산 payload를 N15 snapshot에 넣는다. | 실제 관측시각으로 receipt projection이 활성화되어야 하며, 없으면 명시적으로 거부해야 한다. | gateway가 전달할 값이 없어 `series.observed_at=None`; snapshot이 항상 탈락했다. 직접 만든 snapshot 테스트만 통과했다. |
| 2 | 별도 exact-window 무체결 증명이 없는 `ReceiptBackedGenerated`를 적격 슬롯에서 제외해 `no_trade_proof_unavailable`로 유지한다. 생성 봉은 `verified_no_trade_count` 및 OHLCV 집계에 들어가지 않는다. | 3분 버킷의 가운데 atom을 `ReceiptBackedGenerated`, 가격을 high `9999`/low `1`로 둔다. | 행 `unavailable`, OHLCV `null`, verified no-trade 0이어야 한다. | final로 발행되고 generated atom을 no-trade 1건으로 세며 그 가격이 혼합 OHLC에 들어갔다. 기존 기대값도 이 잘못을 고정했다. |
| 3 | atom별 `finality`와 `observed_at`을 보존한다. final은 모든 atom이 `final`이고 각 슬롯 끝까지 관측됐을 때만 성립한다. forming은 **`as_of`까지 증명된** 연속 prefix이며 앞 atom은 종료 증명, 마지막 atom은 forming/final 증명을 요구한다. | 같은 1분 receipt(`finality=forming`, proof end 610)를 `as_of=620`, 이어서 새 수신 없이 `as_of=670`으로 조회한다. | 610 증명은 `as_of=620`에서 forming을 발행하지 않아야 하며, proof end가 620일 때만 forming이다. 새 수신 없이 `as_of=670`으로 넘어가면 final이 아니라 unavailable이어야 한다. | 610 증명을 `as_of=620`의 forming으로 발행했고, `bucket_end <= as_of`만으로 뒤의 조회가 final로 승격됐다. |
| 4 | 각 슬롯의 source/session/complete coverage와 owner의 `process_boot_id/shard_id/socket_generation` 수집 세대를 검사한다. 버킷 안 세대가 다르면 `evidence_generation_mismatch`, 공통 source가 다르면 `source_generation_mismatch`, 세대가 없으면 `evidence_generation_unavailable`로 가격 없이 거부한다. 가격은 exact receipt atom 값만 사용한다. | 한 버킷에 `boot-a/3/7`과 `boot-b/3/1` atom 또는 다른 source atom을 섞는다. | 버킷 전체를 typed unavailable로 거부해야 한다. | 응답 전체 hash만 달라지고 슬롯별 혼합은 정상 집계로 통과했다. |
| 5 | 기존 N15 E2E에 애프터 세션 전환, closed, unknown, C 결손/4세션 경계/지표 gap, F 일봉 오늘 칸 unavailable 상태를 추가했다. desktop/mobile×4 IANA 존에서 추가 상태만 8건 실행하고 상태별 캡처를 만들었다. | 종전 E2E를 실행한다. | 세션 전환·closed/unknown·C/F·경계 표식·공백 비연결을 실제 화면에서 판정해야 한다. | 일봉 종료 화면 8장만 있었고 해당 상태·표식·공백 연결 검사가 없었다. |

W-A1 receipt DTO의 외부 의미는 바꾸지 않았다. owner table에서 계산한 수집 세대는 N15 내부 적격성 메타데이터로만 사용한다. `watch_bot/evaluation.rs` 변경은 확장된 내부 테스트 fixture struct literal에 `None` 필드 6개를 명시한 컴파일 연동뿐이며 watch-bot 동작은 바꾸지 않았다. native60, daytime/premarket D, 공급 정책, GSH current book typed unavailable과 표시 객체 비저장 원칙도 그대로 유지했다.

### 실행한 검사

모든 아래 로그 첫 줄에는 최종 대상 SHA, 실제 명령, 실측 선택 건수와 exit code가 있다. 전체 suite와 `scripts/validate-all.sh`는 실행하지 않았다.

| 검사명 | 명령 요약 | 대상 SHA | 선택 건수 | exit | 원로그 |
|---|---|---|---:|---:|---|
| Rust B/E/F 4TZ | `cargo test n15_b_`, `n15_e_`, `n15_f_`를 UTC·Asia/Seoul·America/New_York·Pacific/Kiritimati에서 실행 | `0050a10c956ed0109d264de07c879d498c5a8086` | 36 | 0 | `/tmp/w-n15-b-rust-4tz.log` |
| Go 지정 소비자 4TZ | `go test ./handlers -run 'TestN15(SessionAuthority|SlotDTO|Forming)|TestN15DeskChart' -count=1 -v` × 4TZ | 같음 | 최상위 20 (5 정의×4), 하위 80 | 0 | `/tmp/w-n15-b-go-4tz.log` |
| writer→gateway→Rust 왕복 | feed `TestN15WriterPublishesActualObservationTimeWithoutRequestFallback` → gateway `TestWA1GatewayCoreHTTPRoundTripServer` → Rust `w_a1_gateway_core_actual_http_roundtrip` | 같음 | 3 | 0 | `/tmp/w-n15-b-writer-gateway-rust.log` |
| receipt adapter | `cargo test n16_writer_receipt_batch_reads_one_snapshot_for_all_bars` | 같음 | 1 | 0 | `/tmp/w-n15-b-receipt-adapter.log` |
| 프런트 변경 소비자 | 아래 실제 5개 파일을 `node --import tsx --test`로 실행 | 같음 | 5파일, 43테스트 | 0 | `/tmp/w-n15-b-frontend-consumers.log` |
| TypeScript | `tsc --noEmit` 후 `--listFilesOnly`로 동일 project 입력 목록 기록 | 같음 | 실제 852파일 | 0 | `/tmp/w-n15-b-tsc.log` |
| ESLint | 아래 실제 변경 프런트 2파일만 실행 | 같음 | 2파일 | 0 | `/tmp/w-n15-b-eslint.log` |
| 추가 상태 E2E | N13 commit mode, desktop/mobile×4TZ, `--grep 'N15 B/C/F 세션 전환'` | 같음 | 8 | 0 | `/tmp/w-n15-b-e2e.log` |
| Git 위생 | `git diff --check`, `git status --porcelain` | 같음 | 2 | 0 | `/tmp/w-n15-b-hygiene.log` |

프런트 소비자 실제 5파일:

1. `src/components/markets/shared/desk/desk-all-session-minutes.test.ts`
2. `src/components/markets/shared/desk/desk-chart-slot-display.test.ts`
3. `src/components/markets/shared/desk/desk-session-forming-bar.test.ts`
4. `src/components/markets/shared/desk/desk-chart-time-format.test.ts`
5. `src/lib/api/overseas-market.test.ts`

ESLint 실제 2파일:

1. `src/components/markets/shared/desk/DeskChartPanel.tsx`
2. `src/lib/api/overseas-market.ts`

E2E source proof는 `/tmp/n13-step1-artifacts/w-n15-b-0050a10c/candidate-source-proof.json`, network counter는 같은 디렉터리의 `network-counters.json`이다. `api_forward`, `unexpected`, `external`, `broker`, `order_send`가 모두 0이었다.

### 새 E2E 캡처와 직접 열람

실제 파일은 40개(상태 5×장치 2×존 4)이며 전부 `view_image`로 직접 열람했다. 단순 생성 확인이 아니다. 각 장치·존 아래에 `session-transition-after`, `closed`, `unknown`, `coverage-gap`, `forming-daily` 다섯 파일이 있다.

- `/tmp/mtd-w-n15-e2e/desktop/UTC-w-n15-b-{session-transition-after,closed,unknown,coverage-gap,forming-daily}.png`
- `/tmp/mtd-w-n15-e2e/desktop/Asia-Seoul-w-n15-b-{session-transition-after,closed,unknown,coverage-gap,forming-daily}.png`
- `/tmp/mtd-w-n15-e2e/desktop/America-New_York-w-n15-b-{session-transition-after,closed,unknown,coverage-gap,forming-daily}.png`
- `/tmp/mtd-w-n15-e2e/desktop/Pacific-Kiritimati-w-n15-b-{session-transition-after,closed,unknown,coverage-gap,forming-daily}.png`
- `/tmp/mtd-w-n15-e2e/mobile/UTC-w-n15-b-{session-transition-after,closed,unknown,coverage-gap,forming-daily}.png`
- `/tmp/mtd-w-n15-e2e/mobile/Asia-Seoul-w-n15-b-{session-transition-after,closed,unknown,coverage-gap,forming-daily}.png`
- `/tmp/mtd-w-n15-e2e/mobile/America-New_York-w-n15-b-{session-transition-after,closed,unknown,coverage-gap,forming-daily}.png`
- `/tmp/mtd-w-n15-e2e/mobile/Pacific-Kiritimati-w-n15-b-{session-transition-after,closed,unknown,coverage-gap,forming-daily}.png`

열람 결과 애프터 세션 표식, 장 마감, 현재 세션 미확인, 주간거래/프리/정규/애프터 4개 경계, `증거 unavailable · 지표 제외`, `오늘 칸 unavailable`이 각 화면에서 식별됐다. 상태를 가리는 겹침·잘림은 발견하지 못했다. 결손 fixture는 `data-desk-gap-count=3`, `data-desk-indicator-gap-safe=true`도 실제 DOM에서 검증했다.

### 이전 보고 정정

- 기존 검증 표의 Go 선택 수 `12`는 오류다. 지정 regex가 선택하는 최상위 정의는 `TestN15DeskChartRequiresActualExchangeAndForwardsOptIn`, `TestN15DeskChartExpiryWithdrawsOnlyCurrentBinding`, `TestN15SessionAuthorityWireAndNullable`, `TestN15SessionAuthorityActualRoutePassFailureAndNoCache`, `TestN15SessionAuthorityTransitClockAndFailure`의 5개다. 따라서 4TZ 실측은 **20개**이며, 별도로 하위 subtest 80개가 실행됐다.
- 기존 `/tmp/w-n15-frontend.log`의 `<6 changed-consumer test files>`는 추정 placeholder였다. 실제 6파일은 `desk-all-session-minutes.test.ts`, `desk-chart-slot-display.test.ts`, `desk-session-forming-bar.test.ts`, `desk-chart-time-format.test.ts`, `live/us.test.ts`, `lib/api/overseas-market.test.ts`이고 당시 실측 테스트 수는 90이다. 이번 W-N15-b 로그는 위 실제 5파일/43테스트를 명령과 함께 기록했다.
- 기존 `/tmp/w-n15-eslint.log`의 `<4 changed frontend files>`도 placeholder였다. 실제 4파일은 `DeskChartPanel.tsx`, `desk-all-session-minutes.test.ts`, `live/us.ts`, `lib/api/overseas-market.ts`다. 이번 W-N15-b ESLint는 실제 변경 2파일을 완전한 경로로 기록했다.
- 기존 ① 상태 표의 `receipt_backed_generated`를 `verified_no_trade`로 소비한다는 문장은 차단 2의 잘못된 계약이다. W-N15-b 이후에는 별도 exact-window 무체결 증거가 없으면 `no_trade_proof_unavailable`이며 OHLCV에 참여하지 않는다.

### 미확인·보류와 선행 실패

- native60, daytime/premarket D 무체결 증명, scoped 공급 정책 artifact, GSH current book 원본 거래일은 이 묶음의 생산 증거가 아니므로 기존 typed unavailable로 보류했다.
- repository-wide/full validation, `validate-all`, 통합, push, 배포는 지시대로 이월했다.
- crate 전체 `cargo fmt --check` 진단은 이번 소유가 아닌 기존 `candle_store.rs`, `coordinate_retry.rs`, `us_candle_store.rs` 등에서 대량 formatting diff를 내고 실패했다. 해당 파일은 수정하지 않았다. 이번에 바꾼 Rust 4파일은 `rustfmt --check`를 개별 실행해 통과했고 `git diff --check` 및 최종 worktree clean도 확인했다.
- 추가 E2E 진단 중 첫 fixture는 `after`의 미래 `session_start_ts` 때문에 decoder가 unknown으로 접었고, 다음 fixture는 `row_content_generation`에 hex가 아닌 `g/h/i`를 사용해 `desk_chart_invalid`가 됐다. 제품 decoder를 약화하지 않고 fixture의 과거 세션 시작과 유효한 64자리 hex 세대로 고친 뒤 최종 commit-mode 8/8을 통과했다.
- 검사 동안 사용한 세 개의 `node_modules` 임시 symlink는 모두 제거했다. 운영 Redis/6379, 운영 컨테이너, 실브로커, 실주문은 사용하지 않았다.

## W-N15-c

### 결론과 커밋

- 기준 HEAD는 `0050a10c956ed0109d264de07c879d498c5a8086`, 최종 HEAD는 `e89d6ac0ec79746730fefda8dd50741935072d91` (tree `bf8b3404cfd56ae5dde187887c6b3542b72631eb`)이다.
- 아래 커밋은 모두 `w-n15` 브랜치에서 만들었다. main 통합·push·배포는 하지 않았고 `docs/jobs/**`는 커밋하지 않았다.

| 구분 | SHA | 한국어 커밋 메시지 |
|---|---|---|
| 서버·왕복 검사 | `43bd2a6cf89081d576e01ad790c4296850007d0a` | `writer 왕복과 forming 증명 경계를 수리한다` |
| 프런트 지표 공백 | `84c513da83fc9d1b6b9ce81523fc65aedcbb8b29` | `지표선의 세션 공백 연결을 차단한다` |
| E2E 주 변경 | `375d9c1b5e71ce88debe67cf5396d0d23337ecd7` | `같은 화면 세션 전환 회귀를 보강한다` |
| E2E 선택자 | `c449eaf9fd62e122cc3433959571181b6f157daf` | `차트 범위 입력 검사를 실제 역할에 맞춘다` |
| E2E 재조회 시계 | `adf2f70e8e167e066122d8a678ee2e904ff7e5b0` | `세션 전환 재조회 시계를 실제 주기와 동기화한다` |
| E2E 독립 상태 시간 | `e89d6ac0ec79746730fefda8dd50741935072d91` | `전환 뒤 독립 상태 검사의 권위 시각을 복원한다` |

### 차단 3건 수리와 반례

| 차단 | 수리 | 수리 전 반례 | 수리 후 판정 |
|---:|---|---|---|
| 1 | 실제 `MinuteRoller.observeWithAuthorityAt`가 tick에서 두 분봉을 만들어 격리 Redis에 적재하고 receipt를 발행한다. 같은 Redis를 production bounded reader가 읽고 실제 Fiber gateway HTTP로 내보낸 뒤 Rust fetcher·receipt consumer·N15 projection이 final `verified_aggregate`와 OHLCV·origin을 판정하는 한 건의 왕복 검사를 추가했다. | writer 검사가 봉을 직접 만들어 직렬화했고 gateway는 가짜 reader를 써서, 실제 이음매가 분리됐다. | writer 1건, 실 reader/gateway 1건, Rust N15 1건이 같은 격리 Redis·receipt를 거쳐 3/3 통과했다. 운영 Redis 6379는 사용하지 않았다. |
| 2 | 진행 중 마지막 atom은 `proof_end >= as_of`일 때만 forming으로 발행한다. 기존 `proof_end <= as_of` 검사와 합쳐 이 요청의 `as_of`까지 정확히 증명된 경우로 한정했다. | proof end 610 receipt가 `as_of=620`에서 forming으로 통과했고, 새 수신 없이 시간만 흘러 final로 승격했다. | 610/620은 `authority_unverified` unavailable, 620/620은 `verified_prefix` forming, 같은 receipt의 620/670은 final이 아닌 unavailable을 검증했다. W-N15-b의 기존 설명도 “`as_of` 이하”에서 **“`as_of`까지 증명”**으로 정정했다. |
| 3 | 첫 1m 화면을 regular 6봉으로 열고 재진입 없이 60초 재조회에서 after로 권위를 바꿔 12봉으로 늘어나는지 검사했다. 이전 `from`, regular 6봉, MA5, 사용자 범위 N=5의 보존과 after 추가를 함께 검증했다. 공백 fixture는 중앙 결손 앞·뒤 5봉씩의 11봉으로 늘렸고, 지표의 null 시점을 lightweight-charts whitespace로 전달했다. 다만 whitespace는 렌더 데이터에서 제외되므로 실제 선 연결을 막지 못했다(W-N15-d에서 정정·수리). | 기존 E2E는 처음부터 after였고 상태별 `page.goto`를 했으며, 공백 fixture는 4봉이라 MA5 값이 하나도 없었다. 또한 null 지표 point를 필터링해 차트 라이브러리가 공백 양쪽을 재연결할 수 있었다. | desktop/mobile×4TZ 8/8에서 전환 후 `count=12`, 기존 `from`, latest after, MA5 point 4, N=5를 검증했다. 공백은 `gap-count=1`, MA5 point 2, gap whitespace 1, 지표 gap-safe와 4세션 경계를 검증했다. |

이전 수리인 generated receipt 거부와 세대 혼합 거부는 변경하지 않았다. native60, daytime/premarket D, 공급 정책, GSH current book의 typed unavailable 보류와 표시 객체 비저장 원칙도 그대로다.

### 실행한 검사

모든 최종 로그의 첫 줄에 대상 SHA, 실제 명령, 선택 건수, exit code를 기록했다. 전체 suite와 `validate-all`은 실행하지 않았다.

| 검사 | 선택/결과 | exit | 원로그 |
|---|---:|---:|---|
| Rust forming 계약 4TZ: B 정상 forming + C 610/620·620/620·620/670 반례 | 8/8 | 0 | `/tmp/w-n15-c-rust-4tz.log` |
| 실제 writer→격리 Redis→reader/gateway→Rust N15 왕복 | 3/3 | 0 | `/tmp/w-n15-c-writer-reader-gateway.log` |
| 프런트 W-N15 소비자 4파일 | 15/15 | 0 | `/tmp/w-n15-c-frontend.log` |
| TypeScript project + 변경 프런트 3파일 ESLint | 1 project + 3 files | 0 | `/tmp/w-n15-c-frontend-static.log` |
| 추가 E2E, commit source, desktop/mobile×4TZ | 8/8 | 0 | `/tmp/w-n15-c-e2e.log` |
| diff/worktree 위생 | 2/2 | 0 | `/tmp/w-n15-c-hygiene.log` |

E2E source proof는 `/tmp/n13-step1-artifacts/w-n15-c-e89d6ac0/candidate-source-proof.json`이며 HEAD/tree가 위 최종 값과 일치한다. 같은 경로의 `network-counters.json`에서 `api_forward`, `unexpected`, `external`, `broker`, `order_send`는 모두 0이다.

### 새 E2E 캡처와 열람

- 최종 실행은 상태 5×장치 2×존 4의 40장을 `/tmp/mtd-w-n15-e2e/{desktop,mobile}/<zone>-w-n15-c-<state>.png`에 생성했다.
- 이번 차단에 직접 해당하는 `session-transition-after`와 `coverage-gap` 16장을 전부 직접 열람했다. 열람용 contact sheet는 `/tmp/w-n15-c-{desktop,mobile}-{transition,gap}-contact.png` 4개이다.
- 전환 화면에서 12봉 헤더, N=5, regular/after 경계와 after 봉·MA5가 보였다. 공백 화면에서 11봉, 4세션 경계, `증거 unavailable · 지표 제외`를 확인했으나, 당시 “결손을 가로지르는 지표선은 보이지 않았다”는 판정은 잘못됐다. Astra 검수 `task-mualeoaa-wbz8qu`와 제출 캡처의 재확인 결과 서울 데스크톱에서 MA5가 09:29→09:35로 09:30 결손을 통과했다. 표시 범위를 고정하지 않아 일부 캡처가 마지막 2봉만 보인 한계도 있다. W-N15-d의 실제 선분 검사·새 캡처로 다시 확인한다.

### 미확인·이월과 선행 진단

- native60, daytime/premarket D 무체결 증명, scoped 공급 정책 artifact, GSH current book 원본 거래일은 이 묶음의 생산 증거가 아니므로 기존 typed unavailable로 보류했다.
- repository-wide/full validation, `validate-all`, 통합, push, 배포는 지시대로 실행하지 않았다.
- 첫 N13 실행은 고정 격리 포트 18080 대신 18085를 probe하는 잘못된 실행 인자로 서버 대기 600초 타임아웃이 났다. 세 후보 서버의 Ready 로그를 확인했고 정본 포트로 재실행했다. 진단 로그는 `/tmp/w-n15-c-e2e-server-port-diagnostic.log`이다.
- E2E 대표 진단에서 number input을 textbox으로 찾은 선택자와 `setFixedTime`으로는 interval을 전진시키지 못한 시계 문제, 60초 전진 후 독립 fixture의 30초 권위 lease가 만료된 문제를 차례로 확인했다. 제품 계약을 완화하지 않고 실제 `spinbutton`, timer clock 설치, 전환 검증 후 독립 fixture 시각 복원으로 고쳤다.
- 검사에 쓴 `node_modules` 임시 symlink 3개는 제거했고 최종 `w-n15` worktree는 clean이다. `.env`, 운영 Redis/6379, 운영 컨테이너, 실브로커, 실주문은 열람·사용하지 않았다.


## W-N15-d

### 이전 판정·재현 명령 정정

- 검수 원문은 `node /home/better0101/.claude/plugins/cache/openai-codex/codex/1.0.6/scripts/codex-companion.mjs result task-mualeoaa-wbz8qu`로 직접 읽었다. W-N15-c의 whitespace 전달만으로 실제 선이 끊겼다는 설명과 시각 판정을 위 본문에서 정정했다. 기존 null·점 수 검사는 실제 단절 증거로 사용하지 않는다.
- `/tmp/w-n15-c-e2e.log` 첫 줄의 `--grep N15_B_C_F_session_transition`은 실제 테스트명과 다른 잘못된 기록이다. 실제 소스의 테스트명은 `N15 B/C/F 세션 전환·closed/unknown·경계·공백 상태를 보존한다`이며, 재현 필터는 `--grep 'N15 B/C/F 세션 전환·closed/unknown·경계·공백 상태를 보존한다'`이다. 당시 8건 실행 결과와 잘못 기록한 재현 명령을 구분하며, 기존 원로그는 덮어쓰지 않는다.

### 결과·커밋·변경 범위

- 구현·커밋은 지정 Sol이 `w-n15`에서 단독 수행했다. 부모 Astra는 원문·diff·기존/새 캡처·로그·소스 일치를 읽기 검토하고 이 보고서만 작성했다. Claude의 감사·최종 판정을 대신하지 않는다.
- 커밋: `8933847663175be36b372cfac887ba3de15f6884` — **지표선이 결손을 건너지 않게 분리한다**. tree `a0fa7141ee173c3ce05520222b49e3e3fce0c85e`. 작업 후 worktree clean을 확인했다.
- 기준 HEAD `e89d6ac0ec79746730fefda8dd50741935072d91` 위 staged tree를 고정해 검사했다. 단위·E2E 로그 첫 줄의 tree, N13 source proof 및 최종 커밋 tree가 일치한다. 검사 이후 제품·테스트 변경은 없다.
- `deskIndicatorSegments`가 null을 경계로 연속 구간을 나누고, `DeskChartPanel`이 MA/BB/RSI 구간을 별도 LineSeries에 넣는다. 추가 시리즈의 표시 토글·테마·크로스헤어 판독·정리와 RSI 포맷도 기존 경로에 연결했다.
- E2E fixture는 15봉 중 중앙 1봉 결손이며 양쪽 MA5가 각각 3점/2선분을 갖는다. 표시 범위를 15봉으로 고정하고 실제 Canvas stroke의 최신 렌더 경로 2개, 좌우 경로의 x 범위 분리, 경로 내부 최대 간격보다 큰 중앙 공백을 검사한다. 점 개수와 null만으로 판정하지 않는다. `crossingSegments: 0`은 이 분리 assertion으로부터 도출한 값이다.

변경 파일은 아래 4개이며 서버·저장 경로·생성물·의존성 변경은 없다.

- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/DeskChartPanel.tsx`
- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/desk-chart-slot-display.test.ts`
- `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/indicators.ts`
- `tests/e2e/specs/n15-us-session-candles.spec.ts`

### 실행 검사와 준비 실패

실제 단위 검사는 1회 2건, 실제 브라우저 검사는 1회 desktop/mobile 2건 실행했다. 단, 명령 시도 전체가 각각 1회였던 것은 아니다. 실행 전 준비 실패 2회와 포트 오류 중단 1회가 있었고 아래에 모두 보존한다. 0건 실행을 통과로 세지 않는다.

| 검사/시도 | 대상 SHA·tree | 선택 수 | exit | 결과 | 원로그 |
|---|---|---:|---:|---|---|
| 지표 단위 | `target_sha=e89d6ac0ec79746730fefda8dd50741935072d91 target_tree=a0fa7141ee173c3ce05520222b49e3e3fce0c85e` | 2 | 0 | 통과 | `/tmp/w-n15-d-frontend-unit.log` |
| 해당 E2E desktop/mobile | `target_sha=e89d6ac0ec79746730fefda8dd50741935072d91 target_tree=a0fa7141ee173c3ce05520222b49e3e3fce0c85e` | 2 | 0 | 통과 | `/tmp/w-n15-d-e2e.log` |
| 단위 의존성 준비 실패 | `target_sha=e89d6ac0ec79746730fefda8dd50741935072d91 target_tree=4a90bed04412fd116c96204819ccb1889c77bae8` | 0 | 1 | tsx 미해결 | `/tmp/w-n15-d-frontend-unit-setup-failed.log` |
| E2E 의존성 준비 실패 | `target_sha=e89d6ac0ec79746730fefda8dd50741935072d91 target_tree=a0fa7141ee173c3ce05520222b49e3e3fce0c85e` | 0 | 1 | @playwright/test 미해결 | `/tmp/w-n15-d-e2e-setup-failed.log` |
| E2E 포트 오류 중단 | `target_sha=e89d6ac0ec79746730fefda8dd50741935072d91 target_tree=a0fa7141ee173c3ce05520222b49e3e3fce0c85e` | 0 | 130 | 브라우저 시작 전 중단 | `/tmp/w-n15-d-e2e-port-cancelled.log` |

단위 명령의 cwd는 worktree의 `apps/open-trading-api/strategy_builder/frontend`, E2E 명령의 cwd는 worktree의 `tests/e2e`다. 실제 명령은 원로그 첫 줄에서 그대로 옮겼다.

**지표 단위**

```bash
node --import /home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/node_modules/tsx/dist/loader.mjs --test src/components/markets/shared/desk/desk-chart-slot-display.test.ts
```

**해당 E2E desktop/mobile**

```bash
N13_SOURCE_PHASE=staged N13_EXPECTED_HEAD=e89d6ac0ec79746730fefda8dd50741935072d91 N13_EXPECTED_TREE=a0fa7141ee173c3ce05520222b49e3e3fce0c85e N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts/w-n15-d-a0fa7141 WEB_GATEWAY_URL=http://127.0.0.1:18080 N15_SCREENSHOT_RUN=w-n15-d ./node_modules/.bin/playwright test --config=playwright.n13.config.ts specs/n15-us-session-candles.spec.ts --grep="N15 B/C/F 세션 전환·closed/unknown·경계·공백 상태를 보존한다" --project=desktop-chromium --project=mobile-chromium --output=/tmp/mtd-w-n15-e2e/w-n15-d-results
```

**단위 의존성 준비 실패**

```bash
node --import tsx --test src/components/markets/shared/desk/desk-chart-slot-display.test.ts
```

**E2E 의존성 준비 실패**

```bash
N13_SOURCE_PHASE=staged N13_EXPECTED_HEAD=e89d6ac0ec79746730fefda8dd50741935072d91 N13_EXPECTED_TREE=a0fa7141ee173c3ce05520222b49e3e3fce0c85e N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts WEB_GATEWAY_URL=http://127.0.0.1:18115 N15_SCREENSHOT_RUN=w-n15-d /home/better0101/projects/mytradingdesk/tests/e2e/node_modules/.bin/playwright test --config=playwright.n13.config.ts specs/n15-us-session-candles.spec.ts --grep="N15 B/C/F 세션 전환·closed/unknown·경계·공백 상태를 보존한다" --project=desktop-chromium --project=mobile-chromium --output=/tmp/mtd-w-n15-e2e/w-n15-d-results
```

**E2E 포트 오류 중단**

```bash
N13_SOURCE_PHASE=staged N13_EXPECTED_HEAD=e89d6ac0ec79746730fefda8dd50741935072d91 N13_EXPECTED_TREE=a0fa7141ee173c3ce05520222b49e3e3fce0c85e N13_ARTIFACT_DIR=/tmp/n13-step1-artifacts WEB_GATEWAY_URL=http://127.0.0.1:18115 N15_SCREENSHOT_RUN=w-n15-d ./node_modules/.bin/playwright test --config=playwright.n13.config.ts specs/n15-us-session-candles.spec.ts --grep="N15 B/C/F 세션 전환·closed/unknown·경계·공백 상태를 보존한다" --project=desktop-chromium --project=mobile-chromium --output=/tmp/mtd-w-n15-e2e/w-n15-d-results
```

### 캡처 실제 열람·증거 확인

- `/tmp/mtd-w-n15-e2e/desktop/Asia-Seoul-w-n15-d-coverage-gap.png`
- `/tmp/mtd-w-n15-e2e/mobile/Asia-Seoul-w-n15-d-coverage-gap.png`

Sol과 부모 Astra 모두 위 두 원본을 `view_image`로 직접 열었다. 데스크톱에서 MA5는 09:27~09:29와 09:35~09:37의 두 주황 선분으로 보이며 09:30 결손을 포함한 중앙 구간에는 연결선이 없다. 모바일에서도 좌우 주황 선분과 그 사이의 단절을 확인했다. 모바일 캡처에서는 하단 고정 주문 버튼 때문에 시간축이 보이지 않으므로 모바일의 시각 라벨 검증까지 확대하지 않는다. 다른 상태 캡처 8장은 생성됐지만 이번 부모 시각 열람 대상은 결손 2장이다.

- Playwright 출력: `/tmp/mtd-w-n15-e2e/w-n15-d-results/` 아래 desktop-chromium/mobile-chromium별 분리.
- 후보 source proof: `/tmp/n13-step1-artifacts/w-n15-d-a0fa7141/candidate-source-proof.json`. staged tree와 최종 commit tree 일치를 직접 대조했다.
- 같은 디렉터리 `network-counters.json`의 API 전달·미예상 요청·외부 요청·브로커 요청·주문 전송은 모두 0이다.
- 캔버스 좌표 JSON은 테스트가 body attachment로 전달했으나 기본 list reporter 결과 디렉터리에 별도 JSON 파일로 남지 않았다. 보존 증거는 실제 stroke assertion을 실행한 소스·통과 로그·캡처이며 별도 좌표 파일이 있다고 보고하지 않는다.

### 유지·미확인·인계

- 이전 writer→reader→gateway→N15 왕복 수리, forming 증명 경계, 같은 페이지 세션 전환 검사는 유지했다. E2E의 기존 전환 검사도 이번 2건에 포함됐다.
- native60·daytime/premarket D 무체결 증명·공급 정책 artifact·GSH current book 보류, 표시 객체 저장 금지는 그대로다. 해당 서버 검사를 새로 실행하거나 이번 결과로 대체하지 않았다.
- 사용자 한도 제한에 따라 추가 단위 반복·별도 tsc/ESLint·전체 회귀·4TZ 확대·validate-all은 실행하지 않았다. E2E에 필요한 기존 N13 격리 후보 빌드만 수행했다.
- 이번 시각 확인은 Asia/Seoul 브라우저·밝은 테마·MA5 결손 fixture의 desktop/mobile이다. 다른 지표의 실제 결손 렌더·어두운 테마·나머지 시간대와 최종 통합 후보·운영 배포는 미확인이다.
- `.env` 열람/수정/출력, 운영 Redis 6379, 실브로커·실주문, main 통합·push·배포는 하지 않았다. docs/jobs 파일은 커밋하지 않았으며 주 작업 공간에는 이 보고서 한 파일만 수정했다.
- 이번 읽기 검수에서는 요구된 결손 단절 수리·소스 일치·두 장치 캡처를 확인했다. 통합/배포 및 Claude 최종 판정은 별도다.

— Codx (Sol 구현, Astra 증거 확인·보고 정정)
