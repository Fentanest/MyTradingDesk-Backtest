# Kiwoom REST API Structure And Functional Spec

> **Frozen English edition (2026-06-04):** This file is retained for historical reference and is no longer maintained. Use the [Korean canonical document](./kiwoom-rest-api-structure-and-functional-spec-ko.md) for current decisions.

Korean translation: [Kiwoom REST API 구조도 및 상세 기능서](./kiwoom-rest-api-structure-and-functional-spec-ko.md)

## Scope

This document is based on both the local source set and the official Kiwoom live guide pages that were inspected together.

| Source | Role |
| --- | --- |
| `키움 REST API 문서.xlsx` | Official sheet-level specification. |
| `../kiwoom/kiwoom-rest-api` | Python wrapper that exposes the surface as `KiwoomAPI`. |
| `../kiwoom/KiwoomRestApi.Net` | .NET wrapper with typed enums, DI support, and range helpers. |
| `https://openapi.kiwoom.com/guide/apiguide?dummyVal=0` | Official live guide shell, downloadable spec entry point, and TR metadata loader. |
| `https://openapi.kiwoom.com/intro/serviceInfo` | Official onboarding and service-application guide. |
| `https://openapi.kiwoom.com/m/guide/index?dummyVal=0` | Official getting-started guide with end-to-end REST and WebSocket code samples. |

The goal here is not to restate marketing text, but to pin down the actual transport model, resource buckets, API counts, and the feature inventory that appears consistently across the workbook and both SDKs.

The official web pages and AJAX-backed metadata endpoints were re-checked on May 27, 2026 (KST).

## 1. Quick Summary

| Item | Count | Notes |
| --- | ---: | --- |
| Workbook sheets | 209 | `API 리스트` 1 + callable sheets 207 + `오류코드` 1 |
| Callable sheets | 207 | Auth + domestic REST + WebSocket |
| Live guide API entries | 207 | `/guide/getApiInfoListAjax`, matching the callable workbook sheets |
| HTTP operations | 184 | `POST` only in the workbook view |
| WebSocket operations | 23 | 19 realtime feeds + 4 condition-search calls |
| OAuth operations | 2 | `au10001`, `au10002` |
| Official error codes | 33 | `/errorcode/getErrorCodeListAjax` |
| Domestic stock logical categories | 16 | Account, stock info, market, ranking, chart, order, credit, ELW, ETF, theme, sector, foreign/institution, short sale, SLB, condition search, realtime |

The key architectural trait is that Kiwoom groups many functions behind a small number of URL buckets and selects the concrete operation through the `api-id` header.

## 2. Source Inventory

### 2.1 Official workbook

- The workbook is the most authoritative structural artifact in the local set.
- `API 리스트` row 2 defines the canonical columns: `API ID`, `API 명`, `대분류`, `중분류`, `URL`.
- Each callable sheet repeats the same section layout:
  - `API 정보`
  - `기본정보`
  - `Request`
  - `Response`
  - `Request Example`
  - `Response Example`
- The last sheet is an `오류코드` catalog rather than a callable API.

### 2.2 Python wrapper

`../kiwoom/kiwoom-rest-api` organizes the surface as:

- `auth.py`: OAuth token issue/revoke.
- `base.py`: HTTP client, `api-id` header builder, `cont-yn` / `next-key` continuation handling, `request_all()`.
- `websocket.py`: realtime subscribe/unsubscribe client plus condition-search send helper.
- `domestic/*.py`: one module per logical feature cluster.
- `rate_limiter.py`: optional token-bucket limiter.

The top-level facade is `KiwoomAPI`, which lazy-loads submodules such as `account`, `stock_info`, `market`, `chart`, `order`, `ranking`, `theme`, `condition_search`, `elw`, and `etf`.

### 2.3 .NET wrapper

`../kiwoom/KiwoomRestApi.Net` mirrors the same bucket structure but adds:

- typed enum parameters,
- `CancellationToken` support,
- `CreateAsync()` bootstrap,
- `PagingDelay`,
- chart range helpers such as `GetDailyChartsByRangeAsync()`,
- DI registration helpers,
- a dedicated WebSocket client with typed service names.

### 2.4 Official web guide portal

The live guide at `openapi.kiwoom.com` is not just a rendered copy of the workbook.

- The visible guide shell loads TR detail dynamically through `/guide/apiGuideContents`.
- The Excel and PDF download buttons are generated from the same backend metadata and save files as `키움 REST API 문서.xlsx` and `키움 REST API 문서.pdf`.
- `/guide/getApiInfoListAjax` returns 207 metadata objects, each carrying `apiInfo`, `commonHeader`, and `apiTrIo`.
- `apiInfo` includes `jobRealDomain`, `jobSimulateDomain`, `jobDevDomain`, `jobMethod`, `jobFormat`, `jobContentType`, `svcUri`, and `svcTransTp`.
- `/errorcode/getErrorCodeListAjax` returns 33 official error-code rows.
- The live guide category IDs line up with the workbook groupings: `a1`, `a2`, `01` through `17`.

## 3. Surface Architecture

```mermaid
flowchart TD
    A[OAuth<br>/oauth2/token<br>/oauth2/revoke] --> B[HTTP POST Buckets]
    B --> B1[/api/dostk/acnt]
    B --> B2[/api/dostk/stkinfo]
    B --> B3[/api/dostk/mrkcond]
    B --> B4[/api/dostk/chart]
    B --> B5[/api/dostk/ordr]
    B --> B6[/api/dostk/rkinfo]
    B --> B7[/api/dostk/elw]
    B --> B8[/api/dostk/etf]
    B --> B9[/api/dostk/sect]
    B --> B10[/api/dostk/frgnistt]
    B --> B11[/api/dostk/shsa]
    B --> B12[/api/dostk/slb]
    B --> B13[/api/dostk/thme]
    B --> B14[/api/dostk/crdordr]
    A --> C[WebSocket<br>/api/dostk/websocket]
    C --> C1[19 realtime channels]
    C --> C2[4 condition search calls]
```

### 3.1 URL buckets from the workbook

| URL | Count | Meaning |
| --- | ---: | --- |
| `/oauth2/token` | 1 | OAuth token issue |
| `/oauth2/revoke` | 1 | OAuth token revoke |
| `/api/dostk/acnt` | 33 | Account, balance, deposits, realized PnL, gold spot account views |
| `/api/dostk/stkinfo` | 31 | Domestic stock information |
| `/api/dostk/mrkcond` | 25 | Market quote and market condition surface |
| `/api/dostk/chart` | 21 | Stock, industry, and gold spot charts |
| `/api/dostk/rkinfo` | 23 | Ranking and top lists |
| `/api/dostk/ordr` | 8 | Cash stock and gold spot orders |
| `/api/dostk/crdordr` | 4 | Credit order entry |
| `/api/dostk/elw` | 11 | ELW |
| `/api/dostk/etf` | 9 | ETF |
| `/api/dostk/sect` | 6 | Sector |
| `/api/dostk/frgnistt` | 4 | Foreign and institution |
| `/api/dostk/slb` | 4 | Securities lending and borrowing |
| `/api/dostk/thme` | 2 | Theme |
| `/api/dostk/shsa` | 1 | Short sale |
| `/api/dostk/websocket` | 23 | 19 realtime feeds + 4 condition search APIs |

### 3.2 What this means architecturally

- Kiwoom is not path-per-operation first.
- The resource path only identifies a coarse bucket.
- The concrete operation is chosen by `api-id`.
- Continuation is also header-driven through `cont-yn` and `next-key`.
- The workbook models almost every read as `POST`, including quote/chart requests.

This is materially different from KIS, where the path itself carries far more semantic detail.

## 4. Auth, Environment, and Common Headers

### 4.1 Environment split

| Item | Production | Mock | Dev metadata |
| --- | --- | --- | --- |
| REST host | `https://api.kiwoom.com` | `https://mockapi.kiwoom.com` | `https://apidev.kiwoom.com` |
| WebSocket host | `wss://api.kiwoom.com:10000` | `wss://mockapi.kiwoom.com:10000` | `wss://apidev.kiwoom.com:10000` |
| Coverage note | n/a | Workbook and README both note `KRX만 지원가능` | Exposed in live guide JSON metadata; operational policy is not explained in the rendered guide text |

### 4.2 Common HTTP header contract

The workbook repeats the same header family on most sheets:

| Header | Meaning |
| --- | --- |
| `api-id` | Concrete API selector such as `ka10001`, `kt10000` |
| `authorization` | `Bearer <token>` |
| `cont-yn` | Continuation flag for the next call |
| `next-key` | Continuation cursor |

### 4.3 Response envelope

The workbook and Python wrapper align on these basic response conventions:

- business success is indicated by `return_code = 0`,
- message text is in `return_msg`,
- continuation metadata is carried in response headers,
- the payload fields are mostly terse lowercase abbreviations such as `stk_cd`, `cur_prc`, `for_exh_rt`.

### 4.4 Implementation caveat: secret field naming

One important inconsistency showed up while cross-checking sources.

| Source | Token issue body field |
| --- | --- |
| Workbook sheet `접근토큰 발급(au10001)` | `secretkey` |
| Live guide `getApiInfoListAjax` for `au10001` | `secretkey` |
| .NET wrapper `KiwoomRestApiClientOAuth.cs` | `secretkey` |
| Python wrapper `auth.py` | `appsecretkey` |

The official live guide confirms the workbook and .NET interpretation, so the Python wrapper is the outlier. If a future integration fails only on the Python path, this field-name mismatch is the first thing to verify.

## 5. Representative Spec Patterns

### 5.1 OAuth token issue - `au10001`

From the workbook sheet `접근토큰 발급(au10001)`:

- method: `POST`
- URL: `/oauth2/token`
- body: `grant_type`, `appkey`, `secretkey`
- response: `expires_dt`, `token_type`, `token`, `return_code`, `return_msg`

Observation:

- the workbook reuses the common header table even on the token sheet,
- but the Python wrapper only sends `Content-Type` and the JSON body for initial issue,
- and the live guide JSON still models the shared header family on the token sheet,
- so the workbook header block is better treated as a global template than a literal must-send set for the first token request.

### 5.2 Basic stock info - `ka10001`

The workbook sheet `주식기본정보요청(ka10001)` shows how dense even a simple lookup can be.

- request body is just `stk_cd`,
- but the response mixes identity, valuation, liquidity, yearly range, 250-day range, opening/high/low/limit values, and current trade snapshot fields.

Notable details:

- `stk_cd` accepts exchange-qualified forms such as `039490`, `039490_NX`, `039490_AL`,
- the response contains both valuation metrics like `per`, `pbr`, `roe` and live quote fields like `cur_prc`, `pred_pre`, `flu_rt`, `trde_qty`,
- the sheet explicitly warns that some metrics come from an external vendor and are not real-time.

### 5.3 Stock cash buy order - `kt10000`

The workbook sheet `주식 매수주문(kt10000)` shows:

- URL bucket: `/api/dostk/ordr`
- exchange selector: `dmst_stex_tp`
- stock code: `stk_cd`
- quantity and price: `ord_qty`, `ord_uv`
- order-style selector: `trde_tp`
- optional conditional price: `cond_uv`

Important integration points:

- `dmst_stex_tp` supports `KRX`, `NXT`, `SOR`,
- the order-style set is richer than simple limit/market and includes IOC, FOK, 최유리, 중간가, and 시간외 variants,
- a successful response is intentionally small: mostly `ord_no` plus the standard success fields.

### 5.4 WebSocket orderbook - `0D`

The workbook sheet `주식호가잔량(0D)` is structurally one of the most revealing realtime sheets.

Request shape:

```json
{
  "trnm": "REG",
  "grp_no": "1",
  "refresh": "1",
  "data": [
    {
      "item": ["005930"],
      "type": ["0D"]
    }
  ]
}
```

Key traits:

- transport URL is `/api/dostk/websocket`,
- service name is `REG` for subscribe and `REMOVE` for unsubscribe,
- realtime frames use `trnm = REAL`,
- the payload is a field-code map under `values`.

Important payload families in the sheet:

- 10-level ask prices and bid prices,
- 10-level ask/bid quantities,
- total ask/bid queue sizes,
- expected match price and quantity,
- LP quantities,
- KRX-specific queue totals,
- NXT-specific queue totals,
- KRX/NXT midpoint-related fields.

This means the realtime surface is not limited to a simple best-bid-best-ask feed. It already carries enough structure for a richer orderbook abstraction.

### 5.5 Official getting-started WebSocket session flow

The official getting-started page adds a session-control layer that the workbook alone does not spell out as clearly.

- full sample URI: `wss://api.kiwoom.com:10000/api/dostk/websocket`
- transport library in the sample: Python `websockets`
- immediately after connecting, the sample sends `{"trnm":"LOGIN","token":ACCESS_TOKEN}`
- when the server sends `PING`, the sample echoes the same payload back
- realtime registration is then sent as `REG` with `grp_no`, `refresh`, and `data[].item/type`

Integration implication:

- a production adapter should treat `LOGIN` and `PING` as session-control traffic, not as ordinary business events,
- and should keep the path-inclusive WebSocket URI form available rather than storing only the hostname and port separately.

## 6. Functional Inventory

### 6.1 Category-level breakdown

| Category | Count | Transport | Notes |
| --- | ---: | --- | --- |
| OAuth 인증 | 2 | HTTP | Token issue and revoke |
| 계좌 | 33 | HTTP | Balance, deposits, realized PnL, gold spot account views |
| 종목정보 | 31 | HTTP | Core domestic stock lookup surface |
| 시세 | 25 | HTTP | Quote boards, investor flows, execution strength, market snapshots |
| 순위정보 | 23 | HTTP | Movers, volume, foreign, broker, after-hours ranking |
| 차트 | 21 | HTTP | Stock, industry, gold spot |
| 실시간시세 | 19 | WebSocket | Realtime domestic feeds |
| ELW | 11 | HTTP | ELW quote and ranking surface |
| ETF | 9 | HTTP | ETF quote and NAV-related surface |
| 주문 | 8 | HTTP | Cash stock and gold spot orders |
| 업종 | 6 | HTTP | Sector-level market views |
| 기관/외국인 | 4 | HTTP | Investor-flow views |
| 대차거래 | 4 | HTTP | SLB trend and detail |
| 신용주문 | 4 | HTTP | Credit order entry |
| 조건검색 | 4 | WebSocket | Condition list, search, realtime search, cancel |
| 테마 | 2 | HTTP | Theme group and components |
| 공매도 | 1 | HTTP | Short-sale trend |

### 6.2 What the SDKs say explicitly

The Python README tables align with the workbook counts above.

- `api.account`: 33
- `api.stock_info`: 31
- `api.market`: 25
- `api.chart`: 21
- `api.ranking`: 23
- `api.order`: 8
- `api.credit_order`: 4
- `api.sector`: 6
- `api.foreign_institution`: 4
- `api.short_selling`: 1
- `api.slb`: 4
- `api.theme`: 2
- `api.condition_search`: 4
- `api.elw`: 11
- `api.etf`: 9
- realtime types: 19

The .NET wrapper mirrors the same buckets through `ApiEndpoint.DomesticStock.*` and splits them into dedicated client classes such as:

- `KiwoomRestApiClientDomesticStockAccount`
- `KiwoomRestApiClientDomesticStockChart`
- `KiwoomRestApiClientDomesticStockOrder`
- `KiwoomRestApiClientDomesticStockMarketCondition`
- `KiwoomRestApiClientDomesticStockWebSocket`

### 6.3 What the live guide JSON confirms

The official live portal gives a second machine-readable confirmation of the same structure.

- `getApiInfoListAjax` returns exactly 207 API entries, matching the workbook's callable-sheet count.
- `svcTransTp` splits cleanly into `REST = 184` and `WEBSOCKET = 23`.
- `jobMethod` is `POST` for all 207 entries.
- The category counts from `jobTpCode` match the workbook grouping exactly.

## 7. SDK Abstraction Notes

### 7.1 Python wrapper

Strengths:

- simple facade via `KiwoomAPI`,
- optional token-bucket `RateLimiter`,
- `request_all()` auto-pagination,
- callback-based websocket client,
- lightweight enough to embed in scripts quickly.

Tradeoffs:

- parameter typing is looser,
- token request field naming differs from workbook and .NET sources,
- the implementation is domestic-stock focused, matching the workbook surface rather than attempting a broader multi-asset expansion.

### 7.2 .NET wrapper

Strengths:

- typed enums for many request selectors,
- `CancellationToken` support throughout,
- DI hooks and custom `HttpClient` injection,
- range helpers that build repeated pagination loops for chart history,
- explicit `PagingDelay`.

Tradeoffs:

- it is more opinionated and higher-level,
- you need to understand the wrapper-level type system, not just the workbook field list.

## 8. Integration Notes for This Project

These points matter if Kiwoom support is later abstracted into the same runtime family as the KIS port.

- Kiwoom is domestic-stock centric, but it is not strictly KRX-only. The workbook uses `NXT` and `SOR` in request and code examples.
- The operation-selection unit is `api-id`, not the URL path.
- Realtime subscriptions are grouped under one WebSocket endpoint and one common `REG/REMOVE` envelope.
- Condition search is structurally different from normal REST calls even though it appears beside them in the logical catalog.
- Gold spot is first-class in Kiwoom account, chart, order, and investor views.
- Mock coverage is narrower than production and should be treated as KRX-biased.
- Real-investment and mock-investment App Keys are managed separately in the official portal.
- IP registration is mandatory before App Key use, and the official service guide says the allowlist is capped at 10 IPs.
- Account registration is a separate portal step after IP allowlisting, with up to 20 registered live accounts and 20 registered mock accounts.
- App Key and App Secret download is one-time in the official portal, so secret capture and vaulting should happen immediately at issuance time.
- Access tokens are documented as 24-hour credentials that must be reissued every 24 hours.
- The official error catalog contains 33 codes, and the most integration-relevant ones include `1700` (request count exceeded), `8010` (token IP mismatch), `8030` / `8031` (live-vs-mock mismatch), and `8104` (API unsupported in mock investment).

## 9. Bottom Line

Kiwoom's local source set describes a broker API that is:

- strongly domestic-market oriented,
- bucketed by coarse URLs plus `api-id`,
- POST-heavy even for reads,
- continuation-aware through headers,
- rich in domestic microstructure, ranking, and gold spot support,
- and already carrying NXT/SOR-aware fields in both request and realtime payload design.

The live guide also makes the operational side concrete: the portal is AJAX-backed rather than static, exposes a dev-domain metadata tier, requires IP/account registration workflow steps, and documents a WebSocket session layer with explicit `LOGIN` and `PING` handling.

That makes it a good candidate for a broker-adapter model, but not for a naive path-per-endpoint translation layer.
