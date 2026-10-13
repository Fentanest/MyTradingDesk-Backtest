# Gemini 보충 검수 증거 보고서

- **실제 모델 ID**: `gemini-3.8-flash-high`
- **검수 기준 소스**: candidate tree `4e2fa297ba1d6c4142921d37b758a7147ab2eac1`
- **읽은 범위**:
  - 규칙 및 기준: [`PROJECT_RULES.md`](file:///tmp/mtd-review-20260920/gemini-input/PROJECT_RULES.md), [`GEMINI.md`](file:///tmp/mtd-review-20260920/gemini-input/GEMINI.md)
  - 작업 계획 및 완료 문서:
    - `docs/jobs/todo/`: [`n14-calendar-liveness-ingest-plan-20260907.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/todo/n14-calendar-liveness-ingest-plan-20260907.md), [`n2-session-engine-plan-20260904.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/todo/n2-session-engine-plan-20260904.md), [`n16a0-implementation-report-20260909.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/todo/n16a0-implementation-report-20260909.md), [`n16a0-review-20260909.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/todo/n16a0-review-20260909.md), [`n16a0-observation-facts-20260909.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/todo/n16a0-observation-facts-20260909.md), [`n4-etf-evidence-20260909.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/todo/n4-etf-evidence-20260909.md), [`n4-etf-tax-expansion-20260909.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/todo/n4-etf-tax-expansion-20260909.md), [`observation-standalone-closure-20260913.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/todo/observation-standalone-closure-20260913.md)
    - `docs/jobs/done/`: [`indices-dualaxis-portfolio-auto-plan-20260903.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/indices-dualaxis-portfolio-auto-plan-20260903.md), [`todaybar-assembly-plan-20260904.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/todaybar-assembly-plan-20260904.md), [`ownership-d1d9-followup-workorder-20260831.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/ownership-d1d9-followup-workorder-20260831.md), [`ownership-r1r5-followup-workorder-20260831.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/ownership-r1r5-followup-workorder-20260831.md), [`ownership-rarf-followup-workorder-20260831.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/ownership-rarf-followup-workorder-20260831.md), [`ownership-v1-followup-workorder-20260830.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/ownership-v1-followup-workorder-20260830.md)
  - 이력 및 변경로그: [`commits.tsv`](file:///tmp/mtd-review-20260920/gemini-input/commits.tsv), [`recent-changelog.md`](file:///tmp/mtd-review-20260920/gemini-input/recent-changelog.md)
  - 실제 구현 소스 코드:
    - [`apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/stream.ts`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/stream.ts)
    - [`apps/open-trading-api/strategy_builder/frontend/src/lib/api/market.ts`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/lib/api/market.ts)
    - [`apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/PortfolioPanel.tsx`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/PortfolioPanel.tsx)
    - [`apps/open-trading-api/api-gateway-go/handlers/pricing.go`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/api-gateway-go/handlers/pricing.go)
    - [`apps/open-trading-api/strategy_builder/frontend/src/lib/watch-bot/runtime-events.ts`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/lib/watch-bot/runtime-events.ts)
    - [`apps/open-trading-api/strategy_builder/frontend/src/lib/watch-bot/job-payload.ts`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/lib/watch-bot/job-payload.ts)
    - [`apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/useWatchBotJobFormState.ts`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/useWatchBotJobFormState.ts)
    - [`apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotJobForm.tsx`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotJobForm.tsx)
    - [`apps/open-trading-api/core-engine-rust/src/watch_bot/api.rs`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/core-engine-rust/src/watch_bot/api.rs)
    - [`apps/open-trading-api/core-engine-rust/src/watch_bot/market.rs`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/core-engine-rust/src/watch_bot/market.rs)
- **금지 준수 확인**: 제품/테스트/설정/문서 수정 0건, 외부 검색 0건, 브로커/주문 호출 0건, 추가 에이전트 실행 0건, 비밀/운영 데이터 열람 0건. UI 비실행으로 시각/브라우저 PASS 주장 배제.

---

## 1. N14 B/I/J 및 N2 세션 필수화 요구 vs 실제 UI / Decoder / API 코드 대조

### (1) N14-B (데스크 상시 생존 — Snapshot DTO 및 REST Bootstrap)
- **계약 요구**:
  - 라이브 틱(`live_tick`)과 표시용 `snapshot` DTO 분리 (`kind`, `source`, `price_date`, `quoted_at` (nullable), `observed_at`, `stale_reason`, `durable_at` 보존).
  - 브라우저 첫 진입 및 콜드 스타트 시 SSE 프레임 외에 REST bootstrap 병합 경로 제공.
  - UI 요청 시 `include_stale=true` 및 명시적 국장 축/미장 세션 전송.
- **실제 소스 대조 [확정 불일치]**:
  - [`apps/.../desk/live/stream.ts:217-248`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/stream.ts#L217-L248): `LsTickFrame` 원본 정의에 `kind`, `source`, `price_date`, `quoted_at`, `stale_reason`, `durable_at` 필드가 전혀 정의되어 있지 않음.
  - [`apps/.../desk/live/stream.ts:269-311`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/stream.ts#L269-L311): `toLsQuoteFrame`은 `raw.price > 0` 여부만 검사하여 `DeskLiveQuoteFrame`을 생성하며, snapshot DTO 분기 및 메타데이터 보존 로직이 전무함.
  - [`apps/.../desk/live/stream.ts:321-355`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/stream.ts#L321-L355): `openLsQuoteStream` 함수는 `openDeskSse`를 통한 단일 SSE 연결만 열며, 콜드 스타트용 REST bootstrap 호출/병합 경로가 연결되어 있지 않음.
  - [`apps/.../lib/api/market.ts:729-739`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/lib/api/market.ts#L729-L739): `realtimeQuoteStreamUrl`은 `codes`와 `market` 쿼리만 조립하며, `include_stale=true` 파라미터를 지원하지 않음.
- **영향**: 장 개시 전, 야간, 주말 및 Redis 재기동 직후 브라우저 접속 시 수신되는 실시간 SSE 틱이 없으므로, 데스크가 마지막 저장 가격을 복원하지 못하고 빈 카드 또는 무한 동기화 대기 상태로 유지됨.

### (2) N14-I (포트폴리오 제세금 반영 — Valuation Basis 및 1초 폴링 제거)
- **계약 요구**:
  - `valuation_basis=last_known_estimate` 요청 확장 및 `quoted_at=null`(일봉 종가 등 시각 부재 시) 허용.
  - 서버가 `next_revaluation_at`을 반환하고, 클라이언트는 1초 무조건 폴링을 제거하며 식별자 변경 또는 만료 시점에만 재계산.
- **실제 소스 대조 [확정 불일치]**:
  - [`apps/.../components/portfolio/PortfolioPanel.tsx:207-209`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/PortfolioPanel.tsx#L207-L209):
    ```ts
    const quote = (h.market === "kr" ? krQuotesRef.current.byCode : usQuotesRef.current.byCode)[h.symbol];
    if (!quote || !Number.isFinite(quote.price) || quote.price <= 0 || !Number.isFinite(quote.ts) || quote.ts <= 0) return [];
    return [{ market:h.market,symbol:h.symbol,price:String(quote.price),quoted_at:new Date(quote.ts).toISOString() }];
    ```
    N14-I가 결함 근인으로 지목했던 "유효 ts가 없는 종목을 요청에서 원천 배제"하는 필터링 코드가 그대로 잔존함.
  - [`apps/.../components/portfolio/PortfolioPanel.tsx:211`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/PortfolioPanel.tsx#L211): `getPortfolioProjection` 요청 시 `valuation_basis` 파라미터를 전달하지 않음.
  - [`apps/.../components/portfolio/PortfolioPanel.tsx:217`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/PortfolioPanel.tsx#L217): `void project(); const timer = window.setInterval(() => void project(), 1000);` 로 무조건 1초 주기 폴링이 활성화되어 있음.
  - [`apps/.../handlers/pricing.go:82-89, 117-128`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/api-gateway-go/handlers/pricing.go#L82-L89): Go 게이트웨이의 `projectionRequest`에 `valuation_basis` 필드가 없고, `projectionResponse`에 `next_revaluation_at` 필드가 없음.
  - [`apps/.../handlers/pricing.go:614-617`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/api-gateway-go/handlers/pricing.go#L614-L617): `validateProjectionPrices`에서 `quoted_at`을 무조건 RFC3339로 엄격 파싱하여 빈 값/null일 경우 422 오류를 반환함.
- **영향**: 실시간 틱이 도착하지 않은 상태에서 포트폴리오 화면 진입 시 전 종목이 `price_missing` 및 `quote_stale`로 떨어져 세후 수익률이 계산되지 않고 "시세 평가 대기"로 방치되며, 게이트웨이로 초당 1회의 낭비성 요청이 지속 발생함.

### (3) N14-J (포트폴리오 현재가 열 색상 기준 교체)
- **계약 요구**:
  - 포트폴리오 현재가 열의 색상 기준을 기존 매입가 대비(`portfolioDirectionClass(row.price - average_price)`)에서 데스크의 정규화된 "당일 등락 방향(`--ds-up`/`--ds-down`)"으로 교체.
- **실제 소스 대조 [확정 불일치]**:
  - [`apps/.../components/portfolio/PortfolioPanel.tsx:332, 339`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/portfolio/PortfolioPanel.tsx#L332):
    ```ts
    332: const direction = decimalDirection(row.native.gross_profit_loss.amount);
    ...
    339: { label: "현재가", value: decimalMoney(row.price, row.holding.currency), color: direction },
    ```
- **영향**: 현재가 열이 당일 가격 변동 방향이 아니라 여전히 '평균 매입단가 대비 평가손익(`gross_profit_loss`)' 방향으로 색칠되어, 당일 주가가 상승 중이라도 매입가보다 낮으면 파란색/하락색으로 표시되는 심각한 시각적 오인을 유발함.

### (4) N2 (워치봇 잡 `market_session` 전건 필수화 및 유효성 검사)
- **계약 요구**:
  - 모든 신규·수정·실행 가능한 워치봇 잡에 `market_session` 전건 필수화.
  - 프런트엔드 폼 유효성 검사 및 서버(Rust/Go) 422 검사 강제.
- **실제 소스 대조 [확정 불일치 및 배선 단절]**:
  - [`apps/.../lib/watch-bot/runtime-events.ts:138-145`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/lib/watch-bot/runtime-events.ts#L138-L145):
    ```ts
    if (triggers.includes("quote_tick")) {
      const allowed = watchBotSessionOptions(market).map((option) => option.value);
      if (!marketSession) {
        reasons.push("실시간 시세 갱신에는 대상 시장 세션을 직접 선택해야 합니다.");
      ...
    ```
    UI 차단 검사가 오직 `triggers.includes("quote_tick")`일 때만 적용됨. `bar_close`, `session_open`, `order_fill` 등 `quote_tick`이 없는 트리거 잡은 `marketSession`이 비어 있어도 프런트엔드 차단 사유에 잡히지 않음.
  - [`apps/.../board/watch-bot/useWatchBotJobFormState.ts:604-658`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/useWatchBotJobFormState.ts#L604-L658): `validateWatchBotJobForm` 내부 필수 입력 검증 목록에 `marketSession` 유효성 검사가 완전히 누락되어 있음.
  - [`apps/.../core-engine-rust/src/watch_bot/market.rs:98-121`](file:///tmp/mtd-review-20260920/gemini-input/apps/open-trading-api/core-engine-rust/src/watch_bot/market.rs#L98-L121):
    `validate_config_market_session`이 구현되어 있고 "모든 변경/시작 경로에서 이를 호출한다"는 주석(L96)이 있으나, **호출처 검색 결과 자체 단위 테스트(`market.rs:220`) 외에 러스트 코어 엔진의 실제 잡 시작/활성화 경로 어디에도 호출 배선이 연결되어 있지 않음 (호출 단절)**.
- **영향 및 [가설]**:
  - [확정]: 사용자가 UI에서 봉 마감(`bar_close`) 트리거로 잡을 생성할 때 세션을 비운 채 제출할 수 있음.
  - [가설]: 러스트 코어 엔진 기동/평가 경로에서 `validate_config_market_session`을 거치지 않아, 레거시 잡이나 세션 미지정 잡이 시작될 경우 KST 09:00~15:30 기본값 또는 전역 캔들 설정으로 폴백되어 잘못된 세션 경계에서 주문/평가가 발화될 위험이 존재함.

---

## 2. docs/jobs/done 6개 vs commits.tsv / recent-changelog (8/31~9/4) 비교 분석

### (1) 6개 완료 문서 대조표

| 완료 문서명 | 실제 반영 커밋 | changelog 기록 | 모순 또는 후속 소유 누락 분석 |
|---|---|---|---|
| [`indices-dualaxis-portfolio-auto-plan-20260903.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/indices-dualaxis-portfolio-auto-plan-20260903.md) | `1b9b6c3b` (U1)<br>`d21dd113` (U2) | 2026-09-04 (L73~74) | **[기록 모순/누락]**: 문서 본문이 최종 구현/검수 서명 없이 계획 정본(R3 이견 0) 상태 그대로 `done/`에 방치됨. U2의 "16:10 ET 스케줄러 실제 마감 관측"과 U1의 "Playwright 실측"이 배포 후 확인 과제로 명시되었으나, 현재 작업공간 내에 이를 소유하는 독립 todo/backlog 작업서가 부재함. |
| [`todaybar-assembly-plan-20260904.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/todaybar-assembly-plan-20260904.md) | `1eb688b4`<br>`2c45fb53` | 2026-09-04 (L75) | **[후속 소유 누락]**: Phase A(서버 권위 조립)는 구현 완료되었으나, 계획서에 명시된 **Phase B 하부 계약 6종**(provider finality, ingress fence, durable generation allocator, typed quote seed 범위, Redis 권위, t8452 서버 상한)을 승계받아 관리하는 별도 후속 정본이 `todo/`에 생성되지 않은 채 본 계획서 전체가 `done/`으로 이동됨. |
| [`ownership-v1-followup-workorder-20260830.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/ownership-v1-followup-workorder-20260830.md) | `bf3ef10d` (8/31 09:24) | 2026-08-31 (L155) | **[보관 규약 불일치]**: R1~R5 구현 후 오프라인 아카이브 회수 대상이었으나 git 관리 디렉터리(`done/`)에 잔존. |
| [`ownership-r1r5-followup-workorder-20260831.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/ownership-r1r5-followup-workorder-20260831.md) | `bf3ef10d` (8/31 09:24) | 2026-08-31 (L155) | **[완료 기록 모순]**: L282에 "살아 있는 소유권 후속은 없으며 backlog 이관 항목도 없다"고 명시했으나, 직후 해당 커밋이 유발한 신규 회귀로 인해 `ownership-rarf`(D1~D9) 작업서가 즉시 재발행됨. |
| [`ownership-rarf-followup-workorder-20260831.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/ownership-rarf-followup-workorder-20260831.md) | `6db0872b` (8/31 12:28) | 2026-08-31 (L154) | **[연쇄 회귀]**: D1~D9 수리를 종결했으나 다시 파생 결함 E1~E5가 발생하여 `ownership-d1d9`로 후속 이관됨. |
| [`ownership-d1d9-followup-workorder-20260831.md`](file:///tmp/mtd-review-20260920/gemini-input/docs/jobs/done/ownership-d1d9-followup-workorder-20260831.md) | `148417b7` (8/31 14:57) | 2026-08-31 (L153) | **[종결]**: 소유권 연쇄 작업의 최종 종결 커밋. E4는 backlog 이관으로 명시됨. |

### (2) 제공된 코드만으로 판단 불가능한 항목 [확인불가 분리]
- **배포 환경 검증 및 마감 관측**: U2 일일 스케줄러의 실제 16:10 ET 스냅샷 캡처 성공 여부, U1 코스피/코스닥 동시 곡선 브라우저 실측(Playwright) 여부, Compose source-build 컨테이너 OCI label exact 일치 여부는 실행 중인 런타임/컨테이너 환경이 없으므로 본 입력 사본만으로는 판단 불가.
- **백로그 실제 이관 여부**: E4 항목 등의 `docs/backlog.md` 실물 파일이 본 작업공간 사본에 제공되지 않아 장기 문서 내 실제 이관 완료 여부는 판단 불가.

---

## 3. N16A0 / N4 현재 발주 범위의 문서 보관 가능 조건 및 상위 잔여

### (1) N16-A0 (feed 관측 최소 계측)
- **현재 발주 범위**:
  - `ls-market-feed` 내부의 `observation.go` 및 관측 훅, health 엔드포인트의 `observation_schema=1` 및 bounded `observations` 필드 제공. (진단 전용 `evidence_grade=diagnostic_only`).
- **문서 보관 가능 조건**:
  - 독립 검수(`n16a0-review-20260909.md`) 및 종결 보고(`observation-standalone-closure-20260913.md`)를 통해 코드 구현 및 로컬 회귀 검증은 완료 판정되었음.
  - 단, 종결 보고서 L10에 명시된 바와 같이 **"진행 중인 부모(N16)가 원 작업서를 참조 중"**이므로, 상위 N16 계획서가 A0의 진단 결과를 공식 인계하거나 참조 연결이 분리될 때 `docs/jobs/archive/`로 이동 가능.
- **상위 잔여 과제**:
  - N16 본체 전체 미완:
    1. 실시간 캔들 무손실 증명 및 writer-fence, reader-writer 실패 연계 (N16-0, N16-A~D).
    2. C1 관측창 정책, 롤백 기제 및 Rust reader 배선.
    3. N9 상태 UI 및 데스크/워치봇 정책 연계 (화면 소비 계층).
    4. 영속 캡처 완전성 및 운영 13개 컨테이너 배포 검증.

### (2) N4-ETF (ETF 과세 차단 게이트 및 요율 확장)
- **현재 발주 범위**:
  - `E0`: 국장 ETF의 컴포넌트 기반 세후 계산 전면 차단 게이트 (`reason: "etf_tax_evidence_unavailable"`).
  - `E1'/E2`: 브로커 과표 원문 대조 및 E2 가용성 판정 (2026-09-13 조사에서 키움 `txbs=""`, LS 빈 block으로 인해 **E2 미입증 유지로 종결**).
  - `E5`: 4개사 수수료율 조사 인수 (20개 행 대조 완료, 미확인 분리).
  - *(주의: `E4` 세후 계산 활성화는 이번 발주 범위에서 보류)*.
- **문서 보관 가능 조건**:
  - `E0` 차단 게이트 제품 구현 및 테스트 검증이 완료되고, `E2` 미입증 종결 사실과 `E5` 조사 결과가 `CHANGELOG.md` 및 `review-notes.md`에 공식 정본으로 요약 기록된 후, 관련 2개 문서(`n4-etf-tax-expansion-20260909.md`, `n4-etf-evidence-20260909.md`)를 `docs/jobs/archive/`로 이동 가능.
- **상위 잔여 과제**:
  - `E4`: 국장 ETF 실제 세후 계산 활성화 (브로커 API에서 과표 기준가격 및 취득 lot 원문 증거 확보가 선행되어야 함).
  - `E5` 미확인 요율(unverified) 행에 대한 공식 원문 보충 및 resolver 정식 적용.
  - 상위 N4의 다계좌·다거래소(NXT 포함) 완결된 제세금 자동 정산 체계.

---

Gemini
