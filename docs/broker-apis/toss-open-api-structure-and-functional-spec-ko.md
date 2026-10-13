# 토스증권 Open API 구조도 및 상세 기능서

## 범위

이 문서는 토스증권이 공개한 **공식 Open API** 를 A부터 Z까지 구조화한 설명서입니다. 추정이 아니라 토스가 server-owned 로 제공하는 OpenAPI 3.1 spec 원본을 직접 파싱해 작성했습니다.

| 출처 | 역할 |
| --- | --- |
| `https://developers.tossinvest.com/docs` | 사람용 개발자 문서 셸 (JS 렌더링, SPA) |
| `https://developers.tossinvest.com/llms.txt` | AI agent / non-JS 용 문서 인덱스 |
| `https://openapi.tossinvest.com/openapi-docs/overview.md` | 사람이 읽는 overview (인증·rate limit·에러모델) |
| `https://openapi.tossinvest.com/openapi-docs/latest/api-reference/README.md` | LLM 소비용 마크다운 API 레퍼런스 |
| `https://openapi.tossinvest.com/openapi-docs/latest/openapi.json` | **source of truth** — canonical OpenAPI 3.1 문서 |
| `../tossinvest-cli/docs/migration/openapi.latest.json` | 위 spec 의 로컬 미러 (이 문서의 1차 파싱 대상) |

> **검증 기준 버전:** OpenAPI `3.1.0` · `info.title = 토스증권 Open API` · `info.version = 1.1.5` · **경로 20개** · 스키마 53개. *(→ 낡음: 2026-08-31 포털 라이브 검증에서 `v1.2.14` · 경로 33개 · 스키마 90개로 확장 확인 — 아래 재검증 문단 참조.)* 로컬 스냅샷 메타(`docs/migration/.openapi-snapshot.json`) 기준 `spec_version 1.1.1`, `updated_at 2026-06-11`, `last_checked_at 2026-06-16`. (마이그레이션 문서에 적힌 `v1.0.3` 은 과거 버전 표기이며, 경로 목록·경로 해시는 1.1.1 과 동일합니다.)
>
> **라이브 재검증 (2026-06-30, Claude):** `https://openapi.tossinvest.com/openapi-docs/latest/openapi.json` 직접 fetch. `info.version` 이 `1.1.1 → 1.1.5` 로 올랐으나 **경로 20개·스키마 53개·OpenAPI 3.1.0 동일**(경로 인벤토리 무변경). 주문 모델도 동일 확인: `OrderCreateRequest.orderType ∈ {LIMIT, MARKET}`, `timeInForce ∈ {DAY, CLS}`(CLS=장마감, 현재 미국+LIMIT만), `side ∈ {BUY, SELL}`. **거래소(venue/exchange/NXT) 지정 필드 없음** — 토스 공식 Open API 는 거래소 라우팅을 노출하지 않고 서버가 처리하며, 정규장 외 소수점 매도 등은 `422 …-outside-regular-hours` 로 서버가 세션을 검증한다(→ 세션 라우팅 [[order-session-routing]]에서 토스는 본장시간 통과 + 장외 안전차단이 정확). 장 운영시간은 `GET /api/v1/market-calendar/KR` 가 통합(preMarket 08:00–09:00·단일가 08:50 / regularMarket 09:00–15:30·단일가 15:20 / afterMarket 15:30–20:00·단일가종료 15:40)으로 제공.
>
> **[브로커 잔류 스톱 조사 — B2] 토스 오픈API엔 스톱주문 없음(2026-06-30):** `OrderCreateRequest` 에 stop/trigger/조건가 필드가 전혀 없음(spec 전문에 `stop`/`trigger` 0건, `loss` 34건은 모두 `ProfitLoss`=손익이지 스톱로스 아님). `orderType` 은 LIMIT/MARKET 둘뿐. → **토스 공식 Open API 로는 브로커 잔류 스톱 불가**(앱 UI엔 있어도 공개 API 미노출). B2 브래킷에서 토스는 D2 소프트스톱만. [[order-session-routing]]
>
> **↳ 정정 (2026-08-31 포털 라이브 검증):** v1.2.13 에서 **조건부주문 `POST /api/v1/conditional-orders` 가 신설**되어 위 결론이 뒤집혔다. 생성 요청이 제공하는 것은 서버 감시형 가격 트리거(`STOP`)이며 이를 `SINGLE`/`OCO`/`OTO` 그룹으로 구성한다. 조회 응답 스키마의 `PROFIT_RATE`는 향후 확장을 위해 예약되어 있을 뿐 현재 생성할 수 없다. 따라서 **브로커(토스 서버) 잔류 가격 스톱은 공식 Open API 로 가능**하지만 수익률 조건 생성은 불가하다(→ §7.9). 일반 주문 `OrderCreateRequest` 자체에 stop 필드가 없다는 사실도 여전히 유효(스톱은 별도 리소스로 분리).
>
> **라이브 재검증 (2026-08-31, Gemini 조사·Claude 검증):** canonical `https://openapi.tossinvest.com/openapi-docs/latest/openapi.json`의 `info.version`은 **1.2.14**이며, 경로 33개·스키마 90개로 로컬 JSON과 해시까지 일치한다. v1.2.13에서 신설된 조건부주문·국내 수급·랭킹·시장지표 표면은 유지되고, 마켓별 전체 종목 조회 `/api/v1/stocks/all`과 `ListedStock` 스키마가 현행 spec에 포함된다. 다만 조건부주문 생성 `ConditionRequest`는 `orderSide`·`triggerPrice`·`orderPrice`만 허용하므로 현재 생성 가능한 조건은 가격 `STOP`뿐이다. 응답 `ConditionalOrderCondition.type`의 `PROFIT_RATE`는 향후용 예약 스키마이며 현재 생성 API에는 대응 필드가 없다. 주문 생성·정정에 거래소(venue/exchange/NXT) 지정 필드가 없고 KR 주문은 계좌 설정 기반 SOR를 요구한다는 기존 결론도 유지된다.
>
> **라이브 재검증 (2026-10-03, Gemini 조사):** canonical `https://openapi.tossinvest.com/openapi-docs/latest/openapi.json`의 `info.version`은 **1.2.19**로 판올림됐다. 경로 33개·스키마 90개 인벤토리는 유지되며, 조건주문 수정 `POST /api/v1/conditional-orders/{conditionalOrderId}/modify`의 description에 필수 전달 파라미터(`type`·`quantity`·`orderType`·`expireDate`·`first`/`second`)가 명시되었고, `POST /oauth2/token`의 400 에러 응답 및 4개 구체적 에러 예제가 보강되었다. `asyncapi.json`은 41,523바이트로 SHA-256 동일. 상세는 [`broker-api-changes-20261003-ko.md`](./broker-api-changes-20261003-ko.md) 참조.

이 문서의 목적은 마케팅 설명을 반복하는 것이 아니라, spec 에서 확인된 실제 전송 모델·리소스 버킷·엔드포인트 인벤토리·enum·에러모델을 구조적으로 고정해 두는 데 있습니다.

---

## 1. 빠른 요약

| 항목 | 값 | 비고 |
| --- | ---: | --- |
| OpenAPI 버전 | 3.1.0 (REST) / 3.0.0 (AsyncAPI) | server-owned canonical spec |
| spec 버전 | 1.2.19 | `info.version` (2026-10-03 포털 라이브 검증; 구 1.2.17) |
| 엔드포인트(경로) 수 | 33 | REST 33개 + WebSocket 1개 |
| 논리 태그(API 그룹) 수 | 13 | 구 9 + Ranking·Market Indicators·Conditional Order·Conditional Order History (2026-08-10) |
| 컴포넌트 스키마 수 | 90 | request/response/enum 포함 (구 53 → 현행 90) |
| 인증 동작 수 | 1 | `POST /oauth2/token` |
| 쓰기(주문 mutation) 동작 수 | 6 | 주문 생성·정정·취소 + 조건부주문 등록·수정·취소 (구 3 → 2026-08-10) |
| 실시간(WebSocket/SSE) 동작 수 | 1 | 공식 OpenAPI도 WebSocket 실시간 스트리밍 지원 (v1.2.15 신설: `wss://openapi-ws.tossinvest.com/ws/v1`) |
| rate limit 그룹 수 | 18 | 구 10 + v1.2.13의 7개 그룹 + `STOCK_ALL` |

**핵심 구조적 특징:**

- **경로가 곧 기능.** 키움(`api-id` 헤더)·LS(`tr_cd` 헤더)·KIS(`tr_id` 헤더)와 달리, 토스 공식은 RESTful 한 의미 있는 URL(`/api/v1/holdings`, `/api/v1/orders/{orderId}/cancel`)로 동작을 구분합니다. **헤더 기반 동작 선택자가 없습니다.**
- **OAuth2 Client Credentials.** 사용자 위임이 아니라 클라이언트(앱) 자격증명으로 토큰을 받습니다. refresh token 이 없어, 만료 시 동일 엔드포인트로 재발급합니다 → 무인 자동화에 유리.
- **계좌 컨텍스트는 헤더로.** 계좌·자산·주문 API 는 `X-Tossinvest-Account` 헤더(= `accountSeq`)로 대상 계좌를 지정합니다.
- **BFF 공통 envelope.** 성공 응답은 `{ "result": {…} }` 로 감싸고(`ApiResponse` + `allOf` 로 구체 타입 명시), 에러는 `{ "error": { requestId, code, message, data? } }` 형태입니다. 단, `/oauth2/token` 만 OAuth2 표준 형식을 따릅니다.
- **SOR(통합) 강제형 — 거래소 선택권 없음 (2026-08-10 포털 라이브 검증).** 주문 생성/정정 요청 스키마에 거래소·venue·시장구분 필드가 전무하며, KR 주문은 계좌의 '투자자지시 거래소' 설정이 **통합(SOR)일 때만 접수**됩니다(아니면 `422 investor-exchange-not-integrated`). 라우팅(KRX/NXT)은 토스 서버가 자동 최선집행으로 수행하고, 주문 단위 KRX/NXT 개별 지정은 불가합니다. 이 설정을 조회·변경하는 Open API 도 없습니다.

---

## 2. 호스트와 환경

| 항목 | 값 |
| --- | --- |
| Base URL (운영) | `https://openapi.tossinvest.com` |
| 토큰 엔드포인트 | `POST https://openapi.tossinvest.com/oauth2/token` |
| API prefix | `/api/v1/...` (토큰만 prefix 없는 `/oauth2/token`) |
| 샌드박스/모의 | spec 미공개 (KIS 의 `vps`, 키움 `mockapi`, LS 모의서버 같은 별도 모의 환경이 spec 상 명시되지 않음) |

발급 절차는 토스 WTS 설정에서 앱 등록 → `client_id` / `client_secret` 획득. (콘솔 절차·거래 scope 모델은 사전 신청자 단계적 롤아웃 중이며 spec 외 영역)

---

## 3. 인증 (OAuth 2.0 Client Credentials)

### 3.1 토큰 발급 — `POST /oauth2/token`

- **태그:** Auth · **rate group:** AUTH (5 TPS) · **security:** 없음(이 호출 자체는 토큰 불필요)
- **Content-Type:** `application/x-www-form-urlencoded`
- **요청 본문 (`OAuth2TokenRequest`):**

  | 필드 | 필수 | 설명 |
  | --- | :--: | --- |
  | `grant_type` | ✅ | `client_credentials` 만 지원 |
  | `client_id` | ✅ | 발급받은 클라이언트 ID |
  | `client_secret` | ✅ | 클라이언트 시크릿 (서버 측에서만 사용, 노출 금지) |

- **성공 응답 200 (`OAuth2TokenResponse`):**

  | 필드 | 설명 |
  | --- | --- |
  | `access_token` | JWT 형식 access token. 이후 모든 API 의 `Authorization: Bearer {access_token}` 헤더에 사용 |
  | `token_type` | 항상 `Bearer` |
  | `expires_in` | 만료까지 남은 초 (overview/migration 기준 86400 = 24h) |

- **에러 응답 (`OAuth2ErrorResponse`, OAuth2 표준):** `400` 잘못된 요청(필수 누락·미지원 grant), `401` 클라이언트 인증 실패, `429`.
  - `error` enum: `invalid_request` · `invalid_client` · `invalid_grant` · `unauthorized_client` · `unsupported_grant_type`
  - `error_description`(선택, non-ASCII 포함 시 생략 가능), `error_uri`(선택)

### 3.2 토큰 사용 규칙

- **refresh token 없음.** 만료 시 같은 엔드포인트로 재발급 → `client_secret` 으로 사람 개입 없이 영구 갱신 가능(무인 운영 친화).
- **클라이언트당 유효 토큰 1개** (overview 기준).
- 시세 API 는 `Authorization` 헤더만 필요. **계좌·자산·주문 API 는 추가로 `X-Tossinvest-Account` 헤더 필수.**

### 3.3 공통 헤더

| 헤더 | 적용 범위 | 값 |
| --- | --- | --- |
| `Authorization` | 토큰 발급 제외 전체 | `Bearer {access_token}` |
| `X-Tossinvest-Account` | Account · Asset · Order · Order History · Order Info | `accountSeq` (`/api/v1/accounts` 응답값) |
| `X-Request-Id` (응답) | 전체 | 에러 시 `ApiError.requestId` 와 동일, CS 문의 시 첨부 권장 |

---

## 4. Rate Limit 모델

per-client, per-API-group, **초당 요청 수(TPS)** 기준.

| rate group | TPS | 비고 |
| --- | ---: | --- |
| AUTH | 5 | 토큰 발급 |
| ACCOUNT | 1 | 계좌 목록 |
| ASSET | 5 | 보유 주식 |
| STOCK | 5 | 종목 기본 정보·매수 유의사항 |
| STOCK_ALL | spec에 수치 미수록 | 마켓별 전체 종목(응답 헤더의 현행 한도를 따름) |
| STOCK_TRADING_TREND | 10 | 국내 수급 5종 (투자자별·프로그램·공매도·신용·대차) — 2026-08-10 신설 확인 |
| MARKET_INFO | 3 | 환율·장 운영 |
| MARKET_DATA | 10 | 현재가·호가·체결·상하한가 |
| MARKET_DATA_CHART | 5 | 캔들 |
| RANKING | 5 | 랭킹 — 2026-08-10 신설 확인 |
| MARKET_INDICATOR_PRICE | 10 | 지표 현재가 (overview 표 기준; spec description 은 `/market-indicators/prices` 를 MARKET_INDICATOR 로 표기) — 2026-08-10 신설 확인 |
| MARKET_INDICATOR | 10 | 시장지표 (지수 투자자별 매매대금 등) — 2026-08-10 신설 확인 |
| MARKET_INDICATOR_CHART | 5 | 지표 캔들 — 2026-08-10 신설 확인 |
| ORDER | 10 | 주문 생성·정정·취소 (**구 6 TPS·피크 3 TPS → 2026-08-10 검증 10 TPS, 09:00–09:10 KST 피크도 10 TPS**) |
| ORDER_HISTORY | 5 | 주문 목록·상세 |
| ORDER_INFO | 6 | 매수가능·수수료·매도가능 (**09:00–09:10 KST 는 3 TPS**) |
| CONDITIONAL_ORDER | 5 | 조건부주문 등록·수정·취소 — 2026-08-10 신설 확인 |
| CONDITIONAL_ORDER_HISTORY | 10 | 조건부주문 목록·상세 — 2026-08-10 신설 확인 |

응답 헤더: `X-RateLimit-Limit`, `X-RateLimit-Remaining`, `X-RateLimit-Reset`, 429 시 `Retry-After`. 한도 수치는 사전 공지 없이 조정될 수 있으며 현재 허용 한도는 `X-RateLimit-Limit` 이 기준(overview 명시).

> **운영 함의:** ACCOUNT 가 초당 1회로 가장 빡빡합니다. 계좌 목록은 부팅 1회 캐싱 후 재사용하고, 다건 조회가 가능한 엔드포인트(`prices`/`stocks` 는 콤마로 최대 200건, `candles` 는 최대 200봉)는 묶어서 호출하세요.

---

## 5. 공통 응답/에러 envelope

### 5.1 성공 envelope (`ApiResponse`)

```json
{ "result": { /* 엔드포인트별 구체 타입 */ } }
```

각 엔드포인트는 `ApiResponse` + `allOf` 로 `result` 의 구체 타입을 명시합니다. (`/oauth2/token` 만 예외 — OAuth2 표준 본문)

### 5.2 에러 envelope (`ErrorResponse` → `ApiError`)

```json
{ "error": { "requestId": "…", "code": "invalid-request", "message": "…", "data": { } } }
```

| 필드 | 설명 |
| --- | --- |
| `requestId` | 요청 식별 ID. 응답 헤더 `X-Request-Id` 와 동일 |
| `code` | flat string 식별자. 도메인 에러는 이유를 직접 표현 (예: `invalid-request`, `order-not-found`, `amount-order-outside-regular-hours`, `confirm-high-value-required`, `us-modify-quantity-not-supported`) |
| `message` | 사용자 노출 가능 메시지. 정책상 빈 문자열일 수 있어 **클라이언트는 `code` 기반으로 처리** 권장 |
| `data` | 에러 해결 힌트(선택). 코드별로 키 구조가 다르며 없으면 필드 자체가 생략 (예: 호가 단위 위반 시 올바른 호가 단위 포함) |

### 5.3 HTTP 상태코드 의미

| 코드 | 의미 |
| --- | --- |
| `400` | 검증 실패 (invalid-request 등) |
| `401` | 토큰 만료/무효 |
| `403` | 권한 없음 (일부 stock 엔드포인트) |
| `404` | 리소스 없음 (계좌·주문·종목·환율) |
| `409` | 충돌 (중복 주문, 취소/정정 불가 상태) |
| `422` | 비즈니스 규칙 위반 (매수가능 부족, 장외 금액주문 등) |
| `429` | rate limit 초과 (`Retry-After`) |
| `500` | 서버 오류 / 일시적 주문 처리 오류 / 점검 |

---

## 6. 엔드포인트 인벤토리 (전 33개 — 2026-08-31 포털 라이브 검증, 구 20개)

아래 첫 표는 v1.1.5 까지의 기존 20개 경로(전부 현행 v1.2.14 에도 그대로 존속), §6.1 은 v1.2.13 에 신설되어 v1.2.14 에도 유지되는 12개 경로입니다.

| # | 태그 | 메서드 · 경로 | operationId | 기능 | rate group | 계좌헤더 |
| --: | --- | --- | --- | --- | --- | :--: |
| 1 | Auth | `POST /oauth2/token` | issueOAuth2Token | OAuth2 토큰 발급 | AUTH | — |
| 2 | Account | `GET /api/v1/accounts` | getAccounts | 계좌 목록 조회 | ACCOUNT | (반환) |
| 3 | Asset | `GET /api/v1/holdings` | getHoldings | 보유 주식 조회 | ASSET | ✅ |
| 4 | Market Data | `GET /api/v1/prices` | getPrices | 현재가 조회 (다건) | MARKET_DATA | — |
| 5 | Market Data | `GET /api/v1/orderbook` | getOrderbook | 호가 조회 | MARKET_DATA | — |
| 6 | Market Data | `GET /api/v1/trades` | getTrades | 최근 체결 내역 | MARKET_DATA | — |
| 7 | Market Data | `GET /api/v1/price-limits` | getPriceLimit | 상/하한가 조회 | MARKET_DATA | — |
| 8 | Market Data | `GET /api/v1/candles` | getCandles | 캔들 차트 조회 | MARKET_DATA_CHART | — |
| 9 | Market Info | `GET /api/v1/exchange-rate` | getExchangeRate | 환율 조회 | MARKET_INFO | — |
| 10 | Market Info | `GET /api/v1/market-calendar/KR` | getKrMarketCalendar | 국내 장 운영 정보 | MARKET_INFO | — |
| 11 | Market Info | `GET /api/v1/market-calendar/US` | getUsMarketCalendar | 해외 장 운영 정보 | MARKET_INFO | — |
| 12 | Stock Info | `GET /api/v1/stocks` | getStocks | 종목 기본 정보 (다건) | STOCK | — |
| 13 | Stock Info | `GET /api/v1/stocks/{symbol}/warnings` | getStockWarnings | 매수 유의사항·VI | STOCK | — |
| 14 | Order | `POST /api/v1/orders` | createOrder | 주문 생성 | ORDER | ✅ |
| 15 | Order | `POST /api/v1/orders/{orderId}/modify` | modifyOrder | 주문 정정 | ORDER | ✅ |
| 16 | Order | `POST /api/v1/orders/{orderId}/cancel` | cancelOrder | 주문 취소 | ORDER | ✅ |
| 17 | Order History | `GET /api/v1/orders` | getOrders | 주문 목록 조회 | ORDER_HISTORY | ✅ |
| 18 | Order History | `GET /api/v1/orders/{orderId}` | getOrder | 주문 상세 조회 | ORDER_HISTORY | ✅ |
| 19 | Order Info | `GET /api/v1/buying-power` | getBuyingPower | 매수 가능 금액 | ORDER_INFO | ✅ |
| 20 | Order Info | `GET /api/v1/sellable-quantity` | getSellableQuantity | 판매 가능 수량 | ORDER_INFO | ✅ |
| — | Order Info | `GET /api/v1/commissions` | getCommissions | 매매 수수료 | ORDER_INFO | ✅ |

*(표는 가독성을 위해 commissions 를 마지막에 별도 표기 — 기존분 20개 경로, `/api/v1/orders` 는 GET+POST 두 동작이라 동작 수로는 21. → 2026-08-10 검증: 신설 12개 경로 합산 시 총 32개 경로·35개 동작.)*

### 6.1 v1.2.13 신설 경로 12개 (2026-08-10 포털 라이브 검증)

| # | 태그 | 메서드 · 경로 | operationId | 기능 | rate group | 계좌헤더 |
| --: | --- | --- | --- | --- | --- | :--: |
| 21 | Stock Info | `GET /api/v1/stocks/{symbol}/investor-trading` | getStockInvestorTrading | 투자자별 매매동향 (KR 수급) | STOCK_TRADING_TREND | — |
| 22 | Stock Info | `GET /api/v1/stocks/{symbol}/program-trades` | getStockProgramTrades | 프로그램매매 (KR) | STOCK_TRADING_TREND | — |
| 23 | Stock Info | `GET /api/v1/stocks/{symbol}/short-selling` | getStockShortSelling | 공매도 (KR) | STOCK_TRADING_TREND | — |
| 24 | Stock Info | `GET /api/v1/stocks/{symbol}/credit-trades` | getStockCreditTrades | 신용거래 (KR) | STOCK_TRADING_TREND | — |
| 25 | Stock Info | `GET /api/v1/stocks/{symbol}/securities-lending` | getStockSecuritiesLending | 대차거래 (KR) | STOCK_TRADING_TREND | — |
| 26 | Ranking | `GET /api/v1/rankings` | getRankings | 국내·미국 랭킹 (거래대금·거래량·급등락 등, 실시간~1년) | RANKING | — |
| 27 | Market Indicators | `GET /api/v1/market-indicators/prices` | getMarketIndicatorPrices | 코스피·코스닥 지수 및 한국 국채 금리 현재가 | MARKET_INDICATOR | — |
| 28 | Market Indicators | `GET /api/v1/market-indicators/{symbol}/candles` | getMarketIndicatorCandles | 지표 캔들 | MARKET_INDICATOR_CHART | — |
| 29 | Market Indicators | `GET /api/v1/market-indicators/{symbol}/investor-trading` | getMarketIndicatorInvestorTrading | KRX 투자자별 매매대금 | MARKET_INDICATOR | — |
| 30 | Conditional Order | `POST /api/v1/conditional-orders` | createConditionalOrder | 조건부주문 등록 (SINGLE/OCO/OTO) | CONDITIONAL_ORDER | ✅ |
| 30 | Conditional Order History | `GET /api/v1/conditional-orders` | getConditionalOrders | 조건부주문 목록 조회 | CONDITIONAL_ORDER_HISTORY | ✅ |
| 31 | Conditional Order History | `GET /api/v1/conditional-orders/{conditionalOrderId}` | getConditionalOrder | 조건부주문 상세 조회 | CONDITIONAL_ORDER_HISTORY | ✅ |
| 31 | Conditional Order | `DELETE /api/v1/conditional-orders/{conditionalOrderId}` | cancelConditionalOrder | 조건부주문 취소 | CONDITIONAL_ORDER | ✅ |
| 32 | Conditional Order | `POST /api/v1/conditional-orders/{conditionalOrderId}/modify` | modifyConditionalOrder | 조건부주문 수정 | CONDITIONAL_ORDER | ✅ |

*(`/api/v1/conditional-orders` 는 POST+GET, `/{conditionalOrderId}` 는 GET+DELETE 두 동작씩이라 12개 경로 = 14개 동작. 기존 21 동작과 합쳐 총 35 동작.)*

### 6.2 v1.2.14 현행 경로 추가 확인

| # | 태그 | 메서드 · 경로 | operationId | 기능 | rate group | 계좌헤더 |
| --: | --- | --- | --- | --- | --- | :--: |
| 33 | Stock Info | `GET /api/v1/stocks/all` | listStocks | 마켓별 전체 거래 가능 종목 조회 | STOCK_ALL | — |

마켓(`KOSPI`·`KOSDAQ`·`NYSE`·`NASDAQ`·`AMEX`·`KR_ETC`·`US_ETC`)을 필수로 받고 `status`·`securityType`·`commonShare`로 필터링한다. 페이지네이션 없이 `ListedStock{symbol,name,securityType,isCommonShare,isinCode}` 배열을 반환하므로 일 1회 로컬 캐싱이 권장된다. 이 경로까지 포함한 현행 합계는 33개 경로·36개 동작이다.

---

## 7. 그룹별 상세 명세

### 7.1 Account — 계좌

#### `GET /api/v1/accounts` (getAccounts)
- 사용자의 계좌 목록 조회. 현재는 **종합매매(`BROKERAGE`) 계좌만 반환**, 없으면 빈 배열. 자녀계좌 미지원.
- 응답 `accountSeq` 는 **다른 모든 사용자 컨텍스트 API** 의 `X-Tossinvest-Account` 헤더에 사용.
- 응답 `Account[]`:

  | 필드 | 타입 | 설명 |
  | --- | --- | --- |
  | `accountNo` | string | 계좌번호 |
  | `accountSeq` | integer | **계좌 식별 키** — 주문 등 호출 시 헤더로 사용 |
  | `accountType` | enum | `BROKERAGE`(종합매매) / `OVERSEAS_DERIVATIVES` / `PENSION_SAVINGS` / `RESHORING_INVESTMENT` — 현재 BROKERAGE 만 |

- 상태: `200` / `401` / `429` / `500`

### 7.2 Asset — 자산

#### `GET /api/v1/holdings` (getHoldings) · 헤더 필수
- 보유 주식 조회. **국내(KR)·미국(US) 주식만** 포함, 해외 옵션·채권 제외. 없으면 요약 0 + 빈 items.
  - 쿼리: `symbol`(선택, 제공 시 해당 종목만 필터 — KR 6자리 종목코드 (숫자 또는 영문·숫자 조합; 예: 0101N0) / US 티커, 영숫자·`.`·`-` 허용)
- 응답 `HoldingsOverview`:
  - `totalPurchaseAmount`(통화별 합산 투자원금), `marketValue`, `profitLoss`, `dailyProfitLoss`(각각 통화별 합산 객체), `items: HoldingsItem[]`
  - `HoldingsItem`: `symbol`, `name`, `marketCountry`(KR/US), `currency`(KRW/USD), `quantity`, `lastPrice`(현재가, 거래통화), `averagePurchasePrice`(매수평균가), `marketValue`, `profitLoss`, `dailyProfitLoss`, `cost`

### 7.3 Market Data — 시세 (공개, 토큰만 필요)

#### `GET /api/v1/prices` (getPrices)
- 현재가 다건 조회. 쿼리 `symbols`(필수, 콤마 구분 **최대 200건**, 예 `005930,000660` / `AAPL,MSFT`).
- 상태: `200` / `400` / `404` / `429` / `500`

#### `GET /api/v1/orderbook` (getOrderbook)
- 매수/매도 호가·잔량. 응답 `OrderbookResponse`(`OrderbookEntry{ price, volume }` 배열).

#### `GET /api/v1/trades` (getTrades)
- 당일 최근 체결 내역. 쿼리 `count`(선택, **최대 50**). 응답 `Trade[]`.

#### `GET /api/v1/price-limits` (getPriceLimit)
- 당일 상한가·하한가. 응답 `PriceLimitResponse`.

#### `GET /api/v1/candles` (getCandles) · rate group MARKET_DATA_CHART
- OHLCV 캔들, **최대 200봉** 반환.
- 쿼리:
  - `interval`(필수): `1m` / `1d` — **분봉은 1분봉만, 일봉만 제공** (3/5/15/30/60분봉 없음)
  - `count`(선택, 최대 200)
  - `before`(선택, ISO 8601, exclusive 상한): 페이지네이션. 다음 페이지는 직전 응답의 `nextBefore` 전달
  - `adjusted`(선택, boolean): 수정주가 적용 여부
- 응답 `CandlePageResponse`: `Candle{ timestamp, openPrice, highPrice, lowPrice, closePrice, volume, currency }` + `nextBefore` (최신순, 즉 timestamp 내림차순 정렬이며 일봉의 경우 timestamp가 00:00:00 으로 반환됨)

### 7.4 Market Info — 시장 정보

#### `GET /api/v1/exchange-rate` (getExchangeRate)
- KRW ↔ USD 환율. **갱신 주기 1분, 참고용 표시 환율**(실거래 환율과 다를 수 있음).
- 쿼리: `baseCurrency`(필수, KRW/USD), `quoteCurrency`(필수), `dateTime`(선택, 특정 시점 조회 — 미지정 시 현재 유효 환율)
- 응답 `ExchangeRateResponse`: `baseCurrency`, `quoteCurrency`, `rate`(매수 환율), `midRate`(매매기준율), `basisPoint`((rate-midRate)/midRate×10000), `rateChangeType`(`UP`/`EQUAL`/`DOWN`), `validFrom`~`validUntil`(유효 윈도, 보통 1분)

공식 문서 메뉴의 **market business-days**는 아래 실제 OpenAPI 경로 이름 `market-calendar/{KR,US}`에 대응한다.

#### `GET /api/v1/market-calendar/KR` (getKrMarketCalendar)
- 국내 거래 가능 시간. **통합 모드(KRX+NXT) 기준**, 특수장(시간외종가/단일가) 제외. 전일/당일/익일 3영업일. 모든 시간 KST(+09:00).
- 쿼리: `date`(선택, YYYY-MM-DD)

#### `GET /api/v1/market-calendar/US` (getUsMarketCalendar)
- 미국 장 운영. **4세션**(`dayMarket`/`preMarket`/`regularMarket`/`afterMarket`) 별 nullable, 휴장 시 4세션 모두 null. 전일/당일/익일 3영업일. KST 기준.
- 쿼리: `date`(선택, 미국 현지 날짜)
- **4세션 시간표 (2026-08-10 포털 라이브 검증, spec 예시 `businessDay` 기준 — 모두 KST `+09:00`):**

  | 세션 | KST 시간 (spec 예시) | 비고 |
  | --- | --- | --- |
  | `dayMarket` | 09:00 – 16:50 | **데이마켓 세션 (토스증권)** = 주간거래. spec 이 "토스증권" 세션으로 명기 |
  | `preMarket` | 17:00 – 22:30 | 프리마켓 |
  | `regularMarket` | 22:30 – 익일 05:00 | 정규장 |
  | `afterMarket` | 익일 05:00 – 07:00 | 애프터마켓 |

  각 세션은 `{ startTime, endTime }`(ISO 8601 KST) 객체이며, 응답 스키마(`UsMarketDay`)가 세션별 전용 타입(`UsDayMarketSession` 등)을 참조합니다. Market Info 태그 설명이 이 캘린더를 "주문 가능 시간대 판단"에 활용하라고 명시하나, **일반 정수수량 LIMIT/MARKET 주문이 4세션 중 어디까지 접수되는지의 명문 규정은 spec 에 없음**(서버가 `422 order-hours-closed` + `data.retryAfterAt` 으로 시간 검증 — §7.6). 위 시각은 예시값이므로 실제 운용은 이 API 응답을 따를 것(서머타임에 따라 KST 환산이 달라짐).

### 7.5 Stock Info — 종목 정보

#### `GET /api/v1/stocks` (getStocks) · rate group STOCK
- 종목 기본 정보 다건. 쿼리 `symbols`(필수, 콤마 구분 **최대 200건**).
- 응답 `StockInfo[]`:

  | 필드 | 설명 |
  | --- | --- |
  | `symbol`, `name`(한글), `englishName`, `isinCode`(ISO 6166) | 식별 |
  | `market` | `KOSPI`·`KOSDAQ`·`NYSE`·`NASDAQ`·`AMEX`·`KR_ETC`·`US_ETC` |
  | `securityType` | `STOCK`·`FOREIGN_STOCK`·`DEPOSITARY_RECEIPT`·`INFRASTRUCTURE_FUND`·`REIT`·`ETF`·`FOREIGN_ETF`·`ETN`·`STOCK_WARRANTS` |
  | `status` | `SCHEDULED`·`ACTIVE`·`DELISTED` |
  | `isCommonShare` | 보통주 여부 (우선주면 false) |
  | `currency`, `sharesOutstanding`(발행주식수) | |
  | `leverageFactor` | ETF/ETN 레버리지 배수(1.0/2.0/-1.0 등), 해당 없으면 null |
  | `listDate`/`delistDate` | 상장/폐지일 (없으면 null) |
  | `koreanMarketDetail` | 국내 종목에만 제공, 해외는 null |

#### `GET /api/v1/stocks/all` (listStocks) · rate group STOCK_ALL
- 마켓별 전체 거래 가능 종목 유니버스를 페이지네이션 없이 조회한다. `market` 필수, `status`(기본 `ACTIVE`)·`securityType`·`commonShare` 선택 필터를 제공하며 응답은 `symbol` 오름차순이다.
- 응답 `ListedStock[]`: `symbol`, `name`, `securityType`, `isCommonShare`, `isinCode`. 상세 통화·상장 상태 등은 반환 심볼을 `GET /api/v1/stocks`에 최대 200건씩 전달해 보강한다.

#### `GET /api/v1/stocks/{symbol}/warnings` (getStockWarnings)
- 매수 유의사항 + 변동성완화(VI) 발동 정보.
- `StockWarning.warningType` enum: `LIQUIDATION_TRADING`(정리매매)·`OVERHEATED`(단기과열)·`INVESTMENT_WARNING`(투자경고)·`INVESTMENT_RISK`(투자위험)·`VI_STATIC`·`VI_DYNAMIC`·`VI_STATIC_AND_DYNAMIC`·`STOCK_WARRANTS`(신주인수권)
- **`StockWarning.exchange` 필드 추가 (2026-08-10 포털 라이브 검증):** nullable string — "거래소 코드 (KRX, NXT 등 물리적 거래소 단위). stocks API 의 market(상장 시장 단위)과 추상화 수준이 다름. 거래소 무관 경고는 null". **읽기 전용 표기일 뿐 주문 라우팅과 무관**(주문에는 여전히 거래소 필드 없음).

#### 국내 수급 5종 — v1.2.13 신설 (2026-08-10 포털 라이브 검증) · rate group STOCK_TRADING_TREND (10 TPS)
- `GET /api/v1/stocks/{symbol}/investor-trading`(투자자별 매매동향) · `/program-trades`(프로그램매매) · `/short-selling`(공매도) · `/credit-trades`(신용거래) · `/securities-lending`(대차거래) — **국내(KR) 종목 대상**, 토큰만으로 호출 가능.
- Stock Info 태그 설명(spec): "수급 동향 시계열은 데이터별로 반영 시점이 다르므로(장중 잠정치 ~ T+1) 각 엔드포인트 설명의 데이터 적시성 안내를 참조".

### 7.6 Order — 주문 (쓰기, 헤더 필수)

> **SOR(통합) 강제형 (2026-08-10 포털 라이브 검증):** 주문 생성(`OrderCreateRequest`)·정정(`OrderModifyRequest`) 스키마에 **거래소·venue·시장구분 필드가 전무**하다(spec 전문에서 `exchange` 필드는 읽기 전용 `StockWarning.exchange` 가 유일). 생성·정정 두 API 모두 422 예시로 `investor-exchange-not-integrated` — message **"투자자지시 거래소가 통합(SOR) 으로 설정되어 있어야 주문할 수 있습니다."** (KR 한정) — 를 명시한다. 즉 KR 주문은 계좌의 '투자자지시 거래소' 설정이 통합(SOR)일 때만 접수되고 라우팅은 토스 서버가 자동 최선집행한다. **주문 단위 KRX/NXT 선택 불가, 해당 설정의 조회/변경 Open API 없음**(앱/WTS 설정 영역으로 추정). 미국 주식도 별도 해외주문 API 없이 **동일 endpoint 가 심볼(KRX 6자리 vs US 티커)로 시장을 구분**하며, `MarketCountry` enum 은 KR/US 뿐(미국 외 해외 없음). 주문 요청에 세션 선택 파라미터도 없고, 서버가 접수 시간을 검증해 `422 order-hours-closed` + `data.retryAfterAt`(재시도 가능 시각)으로 응답한다.

#### `POST /api/v1/orders` (createOrder) · rate group ORDER
- 매수/매도 주문 생성. **`quantity` / `orderAmount` 중 정확히 하나** 사용 → 본문이 `oneOf` 두 변형:

**(A) 수량 기반 `OrderCreateQuantityBased`** (required: `symbol`, `side`, `orderType`, `quantity`)

  | 필드 | 설명 |
  | --- | --- |
  | `symbol` | KR 6자리 종목코드 (숫자 또는 영문·숫자 조합; 예: 0101N0) / US 티커 |
  | `side` | `BUY` / `SELL` |
  | `orderType` | `LIMIT`(지정가) / `MARKET`(시장가) |
  | `quantity` | 주 단위 수량. 기본은 양의 정수만. *(정정 2026-08-10 포털 라이브 검증: "소수점 불가" 는 낡음 —)* **소수점 수량은 US `MARKET`+`SELL` 조합에만 허용**(소수점 6자리까지, 초과 시 `400 fractional-quantity-scale-exceeded`; 그 외 매수/지정가/국내 소수점은 `400 invalid-request`). 소수점 매도는 **정규장 시작~정규장 종료 1시간 전까지만 접수**(그 외 `422 fractional-quantity-outside-regular-hours`, `data` 에 `regularHours`/`orderableHours`). 소수점 매수는 (B) `orderAmount` 사용 |
  | `price` | `LIMIT` 일 때 필수, `MARKET` 일 때 전달 불가. KR=정수(호가 단위 준수, 위반 시 `400` + `data` 에 올바른 단위), US=$1 미만 소수 4자리·$1 이상 2자리(초과 자릿수 절삭 — 2026-08-10 검증) |
  | `timeInForce` | `DAY`(기본, 당일 — 정규장 종료까지 미체결분 자동 취소) / `CLS`(장 마감 At-the-Close, **US + LIMIT 조합만**) — `LIMIT`+`CLS`=LOC. **`OPG`(At-the-Opening)는 `Order` 응답 enum 에는 있으나 spec 이 "현재는 지원하지 않습니다" 라고 명시**(요청 enum 은 `DAY`/`CLS` 뿐, 2026-08-10 포털 라이브 검증) |
  | `confirmHighValueOrder` | 기본 false. **1억원 이상 주문 시 true 아니면 `400 confirm-high-value-required`** |
  | `clientOrderId` | 멱등성 키(선택, 최대 36자, `[a-zA-Z0-9\-_]`). 동일 값 재요청 시 이전 결과 재반환. **10분간 유효**. 서버 자동생성 안 함 |

**(B) 금액 기반 `OrderCreateAmountBased`** (required: `symbol`, `side`, `orderType`, `orderAmount`) — **US MARKET 전용**

  | 필드 | 설명 |
  | --- | --- |
  | `symbol` | US 티커 |
  | `side` | `BUY` / `SELL` |
  | `orderType` | `MARKET` 만 허용 |
  | `orderAmount` | 주문 금액(달러). 수량은 체결 시점 시장가로 결정. *(정정 2026-08-10 포털 라이브 검증: "정규장 시간에만 접수" 는 부정확 —)* **정규장 시작부터 정규장 종료 1시간 전까지만 접수** — 그 외 시간 호출 시 `422 amount-order-outside-regular-hours`(message "미국 주식 금액 주문은 정규장 종료 1시간 전까지만 접수할 수 있습니다.", `data` 에 `field`/`regularHours{start,end}`/`orderableHours{start,end}` 포함) |
  | `confirmHighValueOrder`, `clientOrderId` | (A)와 동일 |

- 응답 `OrderResponse`: `orderId`(서버 생성, 정정/취소에 사용), `clientOrderId`(요청값 그대로 또는 null)
- 상태: `200` / `400` / `401` / `409`(중복) / `422`(비즈규칙) / `429` / `500`
- **422 에러 코드 인벤토리 (2026-08-10 포털 라이브 검증 — spec 의 createOrder 422 examples 전량):**

  | `error.code` | 의미 (spec summary/message) |
  | --- | --- |
  | `insufficient-buying-power` | 주문 가능 금액 부족 |
  | `order-hours-closed` | 주문 접수 불가 시간 — `data.retryAfterAt`(ISO 8601)에 재시도 가능 시각 |
  | `stock-restricted` | 종목 주문 제한 |
  | `price-out-of-range` | 주문 가격 허용 범위 초과 |
  | `opposite-pending-order-exists` | 동일 종목 반대 방향 미체결 주문 존재 |
  | `order-type-not-allowed` | 현재 사용 불가 호가 유형 |
  | `prerequisite-required` | 사전 자격 요건 미충족 (약관 동의/교육 이수/위험고지 등록) |
  | `market-not-supported-for-stock` | 종목-마켓 조합 거래 불가 (KR) |
  | `investor-exchange-not-integrated` | **투자자지시 거래소가 통합(SOR)이 아님 (KR)** — "투자자지시 거래소가 통합(SOR) 으로 설정되어 있어야 주문할 수 있습니다." |
  | `amount-order-outside-regular-hours` | 금액 주문 접수 시간 외 (US, 정규장 종료 1시간 전 마감) — `data.regularHours`/`orderableHours` |
  | `fractional-quantity-outside-regular-hours` | 소수점 수량 주문 접수 시간 외 (US, 정규장 종료 1시간 전 마감) |
  | `account-restricted` | 계좌 거래 제한 (사고 계좌, 거래 정지 등) |
  | `max-order-amount-exceeded` | 최대 주문가능금액 초과 (KR, `data.limits.maxAmount` 예시 30억원) |
  | `idempotency-key-conflict` | 동일 `clientOrderId` 로 다른 본문 재요청 (멱등성 키 충돌) |

#### `POST /api/v1/orders/{orderId}/modify` (modifyOrder)
- 가격/수량 정정. 본문 `OrderModifyRequest`(required: `orderType`):
  - `orderType`(`LIMIT`/`MARKET`), `price`(LIMIT 시 필수), `quantity`, `confirmHighValueOrder`
  - **KR: `quantity` 필수**(양의 정수). **US: `quantity` 전달 불가**(가격 변경만, 전달 시 `400 us-modify-quantity-not-supported`)
- 응답 `OrderOperationResponse`: `orderId`(**정정으로 새로 발급된 식별자, 원주문과 다름**)
- 상태: `200` / `400` / `404` / `409`(정정 불가) / `422` / …
- **422 예시 (2026-08-10 포털 라이브 검증):** `account-restricted` · `investor-exchange-not-integrated`(**정정도 SOR 설정 필수, KR**) · `max-order-amount-exceeded` · `modify-restricted` · `order-hours-closed` · `prerequisite-required`. **US 정정은 가격만 가능**(수량 전달 시 `400 us-modify-quantity-not-supported` — 기존 기술 그대로 유효 재확인).

#### `POST /api/v1/orders/{orderId}/cancel` (cancelOrder)
- 기존 주문 취소. **이미 체결된 주문은 취소 불가.** 응답 `OrderOperationResponse`(새 `orderId`).
- 상태: `200` / `409`(취소 불가 상태) / `422` / …

### 7.7 Order History — 주문 내역

#### `GET /api/v1/orders` (getOrders)
- 주문 목록. 쿼리:
  - `status`(필수): **그룹 라벨** `OPEN` 또는 `CLOSED` (이는 `orders[].status` 세부값을 그룹화한 것 — 값 체계가 다름)
    - `OPEN` = PENDING·PARTIAL_FILLED·PENDING_CANCEL·PENDING_REPLACE
    - `CLOSED` = FILLED·CANCELED·REJECTED·REPLACED 등
  - `symbol`(선택), `from`/`to`(선택, `orderedAt` 기준 KST, inclusive)
  - `cursor`/`limit`: **`OPEN` 에서는 무시(전량 반환)**, `CLOSED` 에서만 적용(기본 20, 최대 100)
  - **조회 제약:** Open API가 지원하는 호가 유형(지정가, 시장가, 장마감지정가)으로 접수된 주문만 반환하며, 시간외단일가/종가 등은 조회되지 않음.
- 응답 `PaginatedOrderResponse`: `orders: Order[]`, `nextCursor`(없으면 null), `hasNext`

#### `GET /api/v1/orders/{orderId}` (getOrder)
- 단건 상세. 모든 상태(체결/취소/거부)의 주문 조회 가능. 응답 `Order`.

**`Order` 스키마 (공통):**

| 필드 | 설명 |
| --- | --- |
| `orderId`, `symbol`, `side`, `orderType` | 식별 |
| `timeInForce` | `DAY`/`CLS`/`OPG` |
| `status` | `OrderStatus` (아래) |
| `quantity`, `price`(MARKET 시 null), `orderAmount`(금액기반 US 매수만, 그 외 null), `currency` | |
| `orderedAt`(ISO 8601 KST), `canceledAt`(없으면 null) | |
| `execution` | `OrderExecution` 객체 — 체결 없으면 `filledQuantity=0` |

**`OrderExecution`:** `filledQuantity`, `averageFilledPrice`, `filledAmount`, `commission`, `tax`, `filledAt`, `settlementDate`(YYYY-MM-DD KST, 미결제 시 null)

**`OrderStatus` enum (10종):** `PENDING`·`PENDING_CANCEL`·`PENDING_REPLACE`·`PARTIAL_FILLED`·`FILLED`·`CANCELED`·`REJECTED`·`CANCEL_REJECTED`·`REPLACE_REJECTED`·`REPLACED`

### 7.8 Order Info — 주문 보조 정보 (헤더 필수)

#### `GET /api/v1/buying-power` (getBuyingPower) · rate group ORDER_INFO
- 매수 가능 금액(미수 제외 현금 기준). 쿼리 `currency`(필수). 응답 `BuyingPowerResponse{ currency, cashBuyingPower }`.
- OPS-5-TOSS: 국내 holdings의 `deposit`은 `currency=KRW`의 `cashBuyingPower`로 표시한다. 포트폴리오 스냅샷은 KRW·USD 각 통화의 공식 `cashBuyingPower`를 현금으로 사용한다(USD는 소수점 허용). **주문가능 현금**이며 출금가능액·결제된 예수금과 다를 수 있다. `total_eval`은 현행 KIS/LS와 같이 보유 평가액에 KRW 주문가능 현금을 더한다. 어느 통화든 조회 실패·필드 누락/오류 시 해당 현금은 미확인, 계좌 평가는 partial이며 스냅샷을 생성하지 않는다. 이 대리값을 사용하는 토스 스냅샷의 NAV는 실제 예수금 기준 NAV와 다를 수 있다.

#### `GET /api/v1/sellable-quantity` (getSellableQuantity)
- 특정 종목 판매 가능 수량. 응답 `SellableQuantityResponse{ sellableQuantity }`(KR 정수 / US 소수 가능).

#### `GET /api/v1/commissions` (getCommissions)
- 시장별 매매 수수료율 배열. `Commission{ marketCountry, commissionRate(%), startDate, endDate }`.

### 7.9 Conditional Order — 조건부주문 (v1.2.13 신설, v1.2.14 재검증, 헤더 필수)

서버가 가격을 감시하다 조건 충족 시 자동으로 일반 주문을 생성하는 **브로커 잔류형 조건주문**. §머리말의 B2 정정 참조 — 이 표면의 신설로 "토스 오픈API엔 스톱주문 없음"(2026-06-30) 결론이 뒤집혔다. spec 태그 설명: 이 API 로 등록한 것뿐 아니라 **다른 채널(토스증권 앱 등)에서 등록한 조건주문도 목록에 함께 반환**된다.

#### `POST /api/v1/conditional-orders` (createConditionalOrder) · rate group CONDITIONAL_ORDER
- 조건부주문 등록. 요청 `ConditionalOrderCreateRequest`(required: `symbol`, `type`, `quantity`, `orderType`, `expireDate`, `first`):

  | 필드 | 설명 |
  | --- | --- |
  | `symbol` | KR 6자리 종목코드 (숫자 또는 영문·숫자 조합; 예: 0101N0) / US 영문 티커 (국·미장 모두 지원) |
  | `type` | `SINGLE`(한 조건만 감시) / `OCO`(One-Cancels-the-Other — 두 조건 동시 감시, 하나 충족 시 나머지 자동 취소) / `OTO`(One-Triggers-the-Other — `first` 체결 후 `second` 감시 시작) |
  | `quantity` | 매매 수량(주 단위, decimal 문자열). **그룹 공통값** — OCO/OTO 는 동일 포지션이라 first/second 가 같은 수량 사용 |
  | `orderType` | `LIMIT`/`MARKET` (그룹 공통). `LIMIT` 이면 각 조건의 `orderPrice` 필수, `MARKET` 이면 `orderPrice` 금지. **OCO/OTO 는 `LIMIT` 만 지원** |
  | `expireDate` | 만료일 (YYYY-MM-DD, 필수). 만료일까지 조건 미충족 시 자동 만료 |
  | `first` | 첫번째 감시 조건 `ConditionRequest` (필수). OTO 는 먼저 감시할 부모 조건 |
  | `second` | 두번째 감시 조건. **SINGLE 은 생략, OCO/OTO 는 필수** |
  | `clientOrderId` | 멱등키(선택) — 주문 생성 API 와 동일 규격(최대 36자, `[a-zA-Z0-9\-_]`) |
  | `confirmHighValueOrder` | 1억원 이상 주문 동의 여부 (기본 false) |

- **`ConditionRequest` (감시 조건 leg,** required: `orderSide`, `triggerPrice`**):** 생성 요청 필드는 `orderSide`(`BUY`/`SELL`), `triggerPrice`(감시가 — 현재가가 이 값에 닿으면 주문 생성), `orderPrice`(`LIMIT` 시 필수 지정가 — KR 정수·US 소수점, 호가 단위 위반 시 `400 invalid-request` + `data` 에 올바른 단위)뿐이다. `type`·`targetProfitRate` 입력 필드가 없으므로 생성 가능한 조건은 가격 `STOP`뿐이고 `PROFIT_RATE` 조건은 현재 생성할 수 없다.
- **타입별 방향 규칙 (spec 명시):** OCO 는 `first`/`second` **모두 SELL** 이며 `first` 감시가 > 현재가 > `second` 감시가 필요(위·아래 이탈 청산 = 브래킷 청산). OTO 는 `first`=**BUY**, `second`=**SELL**.
- 응답 `ConditionalOrderCreateResponse`: `conditionalOrderId`(서버 생성 식별자, 이후 조회·수정·취소에 사용), `clientOrderId`(요청값 또는 null)

#### `GET /api/v1/conditional-orders` (getConditionalOrders) · rate group CONDITIONAL_ORDER_HISTORY
- 목록 조회. 쿼리: `status`(필수 — 라이프사이클 그룹 `OPEN`/`CLOSED`), `symbol`(선택), `cursor`(이전 응답 `nextCursor`), `limit`(기본 20, 최대 100). 응답 `PaginatedConditionalOrderResponse`.

#### `GET /api/v1/conditional-orders/{conditionalOrderId}` (getConditionalOrder)
- 단건 상세. 응답 `ConditionalOrderDetailResponse`(required: `conditionalOrderId`, `type`, `status`, `symbol`, `market`, `quantity`, `orderType`, `first`, `createdAt` — `market` 은 `KR`/`US`).
- **조건(leg) 상세 `ConditionalOrderCondition`:** 조회 응답의 `type` enum은 `STOP`(가격 트리거)과 `PROFIT_RATE`(목표 수익률 트리거)를 선언한다. 그러나 `PROFIT_RATE`는 향후 확장용으로 예약된 응답 스키마이며 생성 요청으로 만들 수 없다. 따라서 현행 생성분은 `STOP`; `triggerPrice`는 현재 값이 존재하지만 향후 수익률·추종형 조건에서는 null일 수 있다. 나머지 응답 필드는 `status`, `targetProfitRate`(비-PROFIT_RATE이면 null), `orderPrice`(LIMIT 시 값·MARKET 시 null), `triggeredOrderId`(**조건 충족으로 생성된 일반 주문 ID — `GET /orders/{orderId}` 에 그대로 사용 가능**, 생성 전 null)다.
- **상태 체계 2단:** 최상위(그룹) `status` = `WATCHING`/`PAUSED`/`ORDERING`/`ORDERED`/`COMPLETED`/`EXPIRED`. leg 전용으로 `HOLDING`(OTO first 체결 전 대기)·`CANCELED`(완료된 OCO 의 자동취소된 반대편)가 추가되며 최상위로는 내려오지 않음.

#### `POST /api/v1/conditional-orders/{conditionalOrderId}/modify` (modifyConditionalOrder) · `DELETE /api/v1/conditional-orders/{conditionalOrderId}` (cancelConditionalOrder)
- 수정: `ConditionalOrderModifyRequest`(required: `type`, `quantity`, `orderType`, `expireDate`, `first`; 선택 `second`, `confirmHighValueOrder`) — 생성 요청과 같은 골격. 취소: DELETE (토스 유일의 DELETE 동작).
- 수정·취소 응답 `ConditionalOrderResponse`: `conditionalOrderId` 만 반환.

---

## 8. 핵심 enum 모음 (한눈에)

| enum | 값 |
| --- | --- |
| `Currency` | `KRW`, `USD` |
| `MarketCountry` | `KR`, `US` |
| `Account.accountType` | `BROKERAGE`, `OVERSEAS_DERIVATIVES`, `PENSION_SAVINGS`, `RESHORING_INVESTMENT` |
| `orderType` | `LIMIT`, `MARKET` |
| `side` | `BUY`, `SELL` |
| `timeInForce` | `DAY`, `CLS`, `OPG` |
| `OrderStatus` | PENDING / PENDING_CANCEL / PENDING_REPLACE / PARTIAL_FILLED / FILLED / CANCELED / REJECTED / CANCEL_REJECTED / REPLACE_REJECTED / REPLACED |
| `StockInfo.market` | KOSPI / KOSDAQ / NYSE / NASDAQ / AMEX / KR_ETC / US_ETC |
| `StockInfo.securityType` | STOCK / FOREIGN_STOCK / DEPOSITARY_RECEIPT / INFRASTRUCTURE_FUND / REIT / ETF / FOREIGN_ETF / ETN / STOCK_WARRANTS |
| `StockInfo.status` | SCHEDULED / ACTIVE / DELISTED |
| `StockWarning.warningType` | LIQUIDATION_TRADING / OVERHEATED / INVESTMENT_WARNING / INVESTMENT_RISK / VI_STATIC / VI_DYNAMIC / VI_STATIC_AND_DYNAMIC / STOCK_WARRANTS |
| `ExchangeRateResponse.rateChangeType` | UP / EQUAL / DOWN |
| OAuth2 `error` | invalid_request / invalid_client / invalid_grant / unauthorized_client / unsupported_grant_type |
| `ConditionalOrder.type` *(2026-08-10 신설 확인)* | `SINGLE`, `OCO`, `OTO` |
| `ConditionalOrderCondition.type` *(v1.2.14 재검증)* | `STOP`(현재 생성 가능), `PROFIT_RATE`(응답 스키마 예약·현재 생성 불가) |
| 조건부주문 그룹 `status` *(2026-08-10 신설 확인)* | WATCHING / PAUSED / ORDERING / ORDERED / COMPLETED / EXPIRED |
| 조건부주문 leg `status` *(2026-08-10 신설 확인)* | 그룹 status + `HOLDING`(OTO 대기) / `CANCELED`(OCO 반대편 자동취소) |
| `ConditionalOrderDetailResponse.market` *(2026-08-10 신설 확인)* | `KR`, `US` |

---

## 9. 공식 API 의 한계 (spec 으로 확인된 사실)

- **REST only.** WebSocket/SSE 실시간 푸시 **없음**. *(2026-08-31 v1.2.14 재확인 — 여전히 유효)*
- **캔들은 1분봉·일봉만.** 3/5/15/30/60분봉 없음. *(2026-08-10 재확인 — 여전히 유효)*
- **시세 보조 지표 없음.** 체결강도·52주 고저·수급(투자자별 순매수)·시장지수·인기순위·AI 시그널·조건검색(스크리너) 없음. *(정정 2026-08-10 포털 라이브 검증: v1.2.13 에서 상당 부분 해소 — **수급 5종**(`/stocks/{symbol}/investor-trading` 등, §7.5)·**시장지수/국채금리**(`/market-indicators/...`)·**랭킹**(`/rankings`) 신설. 체결강도·52주 고저·AI 시그널·조건검색은 여전히 없음)*
- **거래내역 ledger(transactions) 없음**, **관심종목(watchlist) 없음**. *(2026-08-10 재확인 — 여전히 유효)*
- **rate limit 존재** (특히 ACCOUNT 1 TPS).
- **종합매매(BROKERAGE) 계좌만**, 선물옵션·채권·연금 매매 미지원.
- **거래소 선택 불가 — SOR 강제형 (2026-08-10 추가):** 주문 단위 KRX/NXT 지정 불가, 계좌의 '투자자지시 거래소' 설정이 통합(SOR)이어야 KR 주문 접수(`422 investor-exchange-not-integrated`), 설정 조회/변경 API 없음. 해외는 미국(US)만(`MarketCountry` = KR/US).
- **미문서화 영역 (2026-08-10 조사에서 확인된 공백):** 일반(정수수량) US LIMIT/MARKET 주문이 데이마켓/프리/애프터 각 세션에서 실제 접수되는지의 명문 규정 없음(캘린더 4세션 + `order-hours-closed` 서버 검증만 제공, 금액·소수점 주문만 "정규장 종료 1시간 전" 명시). SOR 계좌의 세부 라우팅 규칙(NXT 단독 개장 시간대 처리 등)도 spec 미문서화.

이 공백을 메우는 **비공식 web 내부 API** 는 별도 문서 참조:
- 내부 API 재사용 구조: [toss-internal-web-api-reusable-structures-ko.md](./toss-internal-web-api-reusable-structures-ko.md)
- 키움·LS·KIS 와의 비교: [toss-vs-kiwoom-ls-kis-comparison-ko.md](./toss-vs-kiwoom-ls-kis-comparison-ko.md)

---

*작성: Claude. 1차 소스 = `../tossinvest-cli/docs/migration/openapi.latest.json` (OpenAPI 3.1.0, v1.1.1) 직접 파싱 + `developers.tossinvest.com` / `openapi.tossinvest.com` 공식 마크다운. 점검일 2026-06-17 (KST). **최종 갱신 2026-08-31 (KST): canonical `openapi.json`(v1.2.14, 경로 32·스키마 89) 로컬 해시 일치 재검증, `ExchangeRateResponse` 필드·market business-days 경로명 매핑·`PROFIT_RATE` 응답 스키마 예약/생성 불가 사실을 정정.***

## 9. 긴급 API 변경사항 (2026-09-14 반영)

### 9.1 주문 유효 조건(`timeInForce`) 옵션 `OPG` 신설
* 기존 `DAY`, `CLS` 외에 **`OPG` (국내 시가단일가)**가 공식 옵션으로 스키마에 추가되었습니다 (`LIMIT`, `MARKET` 모두 사용 가능).
* **문서 오류 주의**: 에러 응답 예시(`invalidTimeInForce`)에는 `OPG`가 누락되어 `DAY`, `CLS`만 허용된다고 적혀있으나 이는 증권사 측 문서 내부 불일치(오류)입니다.

### 9.2 조건주문 API의 야간장(애프터마켓) 감시 불가 제한
* 토스의 조건주문(Stop, OCO 등)은 발동 조건이 **"KRX 정규장"**으로 제한되어 있습니다.
* **중요**: 16:00~20:00 애프터마켓의 급등락 방어를 위해 토스 서버의 조건주문에 의존해서는 안 됩니다. 애프터마켓 시세 감시 및 손절 로직은 반드시 클라이언트(봇) 사이드에서 직접 구현해야 합니다.

## 10. OpenAPI 업데이트 (2026-09-19 갱신)

### 10.1 2026-09-14 KRX 애프터마켓 도입 반영
* **`AfterMarketSession`**: 기존 "애프터마켓 세션 (NXT)"에서 "KRX·NXT 애프터마켓의 합집합(가장 이른 시작 ~ 가장 늦은 종료)"으로 의미가 확장/변경되었습니다. `endTime`, `singlePriceAuctionEndTime`, `startTime` 설명에도 KRX/NXT 통합 개념이 반영되었습니다.
* **`IntegratedHour`**: 장운영시간 설명에서 애프터마켓이 "특수장(제외)"이 아니라 운영세션에 포함되는 방향으로 문구가 정비되었습니다 ("장전/장후 시간외종가는 제외").

### 10.2 공매도 비중 산정 기준 명확화
* **`ShortSellingRecord`**: `shortSellingAmountRate` 및 `shortSellingVolumeRate`의 분모 기준이 "정규장 외 세션(장전·장후 시간외종가, 애프터마켓)을 포함한 당일 누적"으로 명시적으로 수정되었습니다.

### 10.3 AsyncAPI 구조 대폭 개편
* `asyncapi.json` 스키마가 크게 확장(9KB -> 41KB) 및 세분화되었습니다.
