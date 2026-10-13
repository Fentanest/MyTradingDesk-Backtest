# Kiwoom vs KIS Detailed Capability Comparison

> **Frozen English edition (2026-06-04):** This historical file is no longer maintained and is superseded by the [canonical four-broker comparison](./4-broker-detailed-comparison-ko.md). The [Korean two-broker edition](./kiwoom-vs-kis-detailed-capability-comparison-ko.md) is retained only as the reciprocal archive.

Korean translation: [Kiwoom vs KIS 세부 기능 비교서](./kiwoom-vs-kis-detailed-capability-comparison-ko.md)

## Scope and Counting Basis

This comparison was built from the local artifacts that were actually inspected.

| Broker | Basis |
| --- | --- |
| Kiwoom | `키움 REST API 문서.xlsx`, `../kiwoom/kiwoom-rest-api`, `../kiwoom/KiwoomRestApi.Net`, official web guide pages and live metadata endpoints (`/guide/apiguide`, `/intro/serviceInfo`, `/m/guide/index`, `/guide/getApiInfoListAjax`, `/errorcode/getErrorCodeListAjax`) |
| KIS | `../open-trading-api-original/README.md`, `examples_llm`, `examples_user`, `kis_auth.py`, adjacent builder/backtester/MCP docs |

Counting caveat:

- Kiwoom is easier to count from an official workbook.
- Kiwoom now also has a live AJAX-backed guide surface that confirms the workbook counts and adds operational metadata.
- KIS is easier to count from the sample tree itself.
- So the comparison is capability-accurate, but the raw counts come from two different kinds of source.

## 1. Executive Summary

The shortest accurate summary is:

- Kiwoom is a domestic-market-first API with a compact bucket model and strong domestic stock, ranking, condition-search, and gold-spot coverage.
- KIS is a broader multi-asset API family with much deeper overseas, bond, futures/options, pension, finance, and corporate-action coverage.
- Kiwoom's operation selector is mainly `api-id`.
- KIS's operation selector is mainly the URL path plus `tr_id`.
- Both brokers support realtime feeds, continuation, and mock/demo environments, but they express those concerns very differently.
- Kiwoom's official portal also exposes stricter onboarding constraints such as IP allowlisting, account registration, one-time secret download, and explicit WebSocket `LOGIN` / `PING` session handling.

## 2. Coverage by Surface Count

### 2.1 Kiwoom inspected surface

| Surface | Count |
| --- | ---: |
| HTTP operations | 184 |
| WebSocket operations | 23 |
| Realtime market feeds | 19 |
| Condition-search WebSocket calls | 4 |

### 2.2 KIS inspected surface

| Surface | REST | WebSocket | Total |
| --- | ---: | ---: | ---: |
| Auth | 1 | 1 | 2 |
| Domestic stock | 130 | 25 | 155 |
| Domestic bond | 15 | 3 | 18 |
| Domestic futures/options | 23 | 20 | 43 |
| ELW | 21 | 3 | 24 |
| ETF/ETN | 5 | 1 | 6 |
| Overseas stock | 46 | 4 | 50 |
| Overseas futures/options | 31 | 4 | 35 |
| **Total** | **272** | **61** | **333** |

## 3. Architecture and Protocol Comparison

| Topic | Kiwoom | KIS | Practical implication |
| --- | --- | --- | --- |
| Path philosophy | Coarse bucket path | Semantic path-per-feature family | KIS is easier to route by URL alone |
| Operation selector | `api-id` header | `tr_id` header plus path | Broker adapters need different request builders |
| Read method style | Workbook shows `POST` almost everywhere | Reads usually `GET`, writes `POST` in samples | Shared client cannot assume one verb style |
| Continuation | `cont-yn`, `next-key` | `tr_cont` header and recursive follow-up | Pagination abstraction should be broker-specific |
| Success signal | `return_code`, `return_msg` | `rt_cd`, `msg_cd`, `msg1` | Normalized error envelope is mandatory |
| Auth endpoints | `/oauth2/token`, `/oauth2/revoke` | `/oauth2/tokenP`, `/oauth2/Approval` | KIS has a separate WS approval-key flow |
| Provisioning workflow | Official portal requires IP allowlist, account registration, and one-time App Secret download | App-key/app-secret and approval-key concepts are present, but the inspected local repo is not portal-workflow-centric | Secret lifecycle and bootstrap automation differ materially |
| Demo/mock naming | `is_mock`, `mockapi` | `vps`, `vops`, paper app keys | Environment mapping needs broker-specific terminology |
| WS payload model | Common `REG/REMOVE` envelope | `tr_type`, `approval_key`, raw/realtime/system frames | KIS WS client is heavier operationally |
| WS session control | Official getting-started flow shows `LOGIN` after connect and echo-on-`PING` | Approval-key handshake plus separate realtime/system frame handling | Shared WS runtime needs broker-specific session state machines |
| Machine-readable guide metadata | Official portal exposes AJAX-backed `apiInfo/commonHeader/apiTrIo` and `jobDevDomain` | Inspected local set is sample-tree-first, not live-guide-metadata-first | Kiwoom docs can be harvested directly from the portal in a way KIS samples cannot |
| Centralized error catalog | Official `33`-row error-code list exposed by `/errorcode/getErrorCodeListAjax` | No single centralized catalog was surfaced in the inspected KIS local sample set | Error normalization and operator guidance may differ |
| Encrypted notices | Not surfaced in inspected Kiwoom sources | Explicit AES-CBC decrypt path | KIS notices need key/IV lifecycle handling |

## 4. Detailed Capability Matrix

| Capability | Kiwoom | KIS | Notes |
| --- | --- | --- | --- |
| OAuth access token issue | Yes | Yes | Both support client-credential style auth |
| OAuth token revoke | Yes | Not surfaced in inspected sample repo | Kiwoom exposes explicit revoke API |
| Separate WS approval-key issue | No separate step in inspected sources | Yes | KIS uses `/oauth2/Approval` |
| Official portal IP allowlist requirement | Yes | Not evidenced in inspected local sample repo | Kiwoom service onboarding is explicitly allowlist-driven |
| Official portal account-registration step | Yes | Not evidenced in inspected local sample repo | Kiwoom ties usable API credentials to a portal registration workflow |
| One-time secret download in official portal | Yes | Not evidenced in inspected local sample repo | Kiwoom secret capture is operationally stricter |
| Domestic cash stock orders | Yes | Yes | Both support buy/sell/modify/cancel |
| Domestic credit stock orders | Yes | Yes | Kiwoom `신용주문`, KIS `order-credit` |
| Domestic reserved stock orders | Not surfaced in inspected sources | Yes | KIS `order-resv*` |
| Domestic stock balance/evaluation | Yes | Yes | Both have rich account surfaces |
| Domestic realized PnL history | Yes | Yes | Present in account/trading query surfaces |
| Domestic possible-order inquiry | Yes | Yes | Both expose orderability checks |
| Domestic current price | Yes | Yes | Core feature in both |
| Domestic orderbook | Yes | Yes | Both have realtime orderbook feeds |
| Domestic execution ticks | Yes | Yes | Both provide realtime trade feeds |
| Domestic daily/minute/tick charts | Yes | Yes | Both cover chart families |
| Domestic weekly/monthly/yearly charts | Yes | Partial in sample naming, strong daily/time coverage | Kiwoom workbook is explicit on week/month/year stock charts |
| Domestic investor flow | Yes | Yes | Both cover investor and institution flow |
| Domestic program trading | Yes | Yes | Present on both sides |
| Domestic ranking/top movers | Yes | Yes | KIS domestic stock ranking set is broader |
| Sector/index snapshots | Yes | Yes | Both have market/sector views |
| Theme lookup | Yes | Limited direct theme emphasis | Kiwoom has explicit `theme` category |
| Official condition search | Yes | No exact equivalent surfaced | KIS has `psearch_*`, but not the same official realtime condition-search model |
| Short-sale trend | Yes | Yes | Both surface short-sale-related reads |
| Securities lending / borrowing | Yes | Yes | Kiwoom `slb`, KIS `lendable_by_company` and related stock quote endpoints |
| ETF/ETN | Yes | Yes | KIS uses `etfetn` namespace |
| ELW | Yes | Yes | Both have ELW quote/ranking/realtime coverage |
| Gold spot orders and balances | Yes | No evidence in inspected KIS sample repo | Kiwoom-only strength in this comparison |
| Domestic bond | No evidence in inspected Kiwoom local sources | Yes | KIS-only in this comparison |
| Domestic futures/options | No evidence in inspected Kiwoom local sources | Yes | KIS-only in this comparison |
| Overseas stock | No evidence in inspected Kiwoom local sources | Yes | KIS-only in this comparison |
| Overseas futures/options | No evidence in inspected Kiwoom local sources | Yes | KIS-only in this comparison |
| Pension trading/account queries | No evidence in inspected Kiwoom local sources | Yes | KIS domestic stock trading namespace includes pension views |
| Finance statements and ratios | Limited valuation fields in stock-info response | Yes, explicit `finance/*` | KIS has a much richer fundamentals surface |
| Corporate action / KSD info | No evidence in inspected Kiwoom local sources | Yes, `ksdinfo/*` | KIS-only in this comparison |
| Broker/member lookup | Yes | Yes | Both expose member/broker activity style data |
| After-hours specific ranking/quote variants | Yes | Yes | Both cover after-hours market behavior |
| NXT-specific support | Yes | Yes | Kiwoom uses `NXT` and exchange-qualified codes; KIS has dedicated `*_nxt` and `*_total` feeds |
| Integrated KRX+NXT views | Partial, seen in code suffixes and 0D response fields | Yes, explicit `total/integrated` patterns | KIS is more explicit; Kiwoom still shows NXT-aware fielding |
| Explicit WebSocket `LOGIN` / `PING` session flow | Yes, documented in official getting-started guide | Different model: approval key + frame-type handling | WS client abstractions should not assume one common control-plane contract |
| Centralized official error-code catalog | Yes | Not surfaced as one catalog in the inspected sample repo | Kiwoom gives operators a single catalog for key onboarding/runtime failures |
| Dev metadata domain exposure | Yes, `jobDevDomain` exists in live guide metadata | Not surfaced in inspected local sample repo | Environment-tier modeling is not symmetric |
| Realtime order execution notices | Yes | Yes | KIS adds encrypted notice handling path |

## 5. Representative Mapping Examples

These are not always 1:1 mappings. Some Kiwoom calls split across multiple KIS features, and vice versa.

| Kiwoom capability | Closest KIS counterpart | Difference |
| --- | --- | --- |
| `ka10001` 주식기본정보요청 | `inquire-price`, `search_stock_info`, `finance_*`, `market-cap` | KIS spreads basic info, quote, and fundamentals across several paths |
| `kt10000` 주식 매수주문 | `order_cash` | Very similar intent, different parameter vocabulary |
| `kt10006` 신용 매수주문 | `order_credit` | Similar intent, KIS keeps it in domestic-stock trading namespace |
| `ka10079/80/81...` stock chart family | `inquire-time-itemchartprice`, `inquire-daily-itemchartprice` | KIS path surface is more semantically split |
| `0D` 주식호가잔량 | `asking_price_krx`, `asking_price_nxt`, `asking_price_total` | KIS separates market variants into different realtime functions |
| `ka10171~ka10174` 조건검색 | `psearch_title`, `psearch_result` only as rough neighbors | No exact like-for-like KIS equivalent was found in inspected sources |
| Gold spot order/balance/chart | none surfaced | Kiwoom-only capability in this local comparison |
| Kiwoom domestic-only ranking universe | KIS domestic + overseas ranking families | KIS covers a much broader market set |

## 6. Unique Strengths and Gaps

### 6.1 Kiwoom-only strengths in the inspected local sources

- official condition-search workflow,
- gold-spot trading and account support,
- simpler bucketed domestic API shape,
- dense domestic orderbook field map in the official workbook,
- live AJAX-backed guide metadata that mirrors the workbook,
- explicit portal onboarding constraints around IP allowlists, account registration, and one-time secret download,
- centralized official error catalog and explicit `LOGIN` / `PING` WebSocket control flow,
- domestic-stock-centric surface that may be easier to normalize when overseas coverage is out of scope.

### 6.2 KIS-only strengths in the inspected local sources

- domestic bond support,
- domestic futures/options support,
- overseas stock support,
- overseas futures/options support,
- pension account/order queries,
- explicit finance statement and ratio APIs,
- KSD corporate-action and listing-data APIs,
- separate WebSocket approval-key flow,
- encrypted realtime notice handling,
- AI-adjacent MCP tooling and example layout built for LLM traversal.

### 6.3 Shared strengths

- strong domestic stock account/order/quote coverage,
- realtime quote/orderbook/trade feeds,
- continuation-aware reads,
- mock/demo environments,
- ETF and ELW support,
- investor-flow and ranking data,
- after-hours coverage.

## 7. What This Means for `mytradingdesk`

If both brokers are ever abstracted into the same execution/reporting layer, the cleanest shared capability model should not be path-based. It should normalize around:

| Abstraction axis | Why it matters |
| --- | --- |
| `broker` | Kiwoom and KIS differ too much in transport shape |
| `asset_class` | KIS spans more asset classes than Kiwoom in the inspected sources |
| `market_scope` | `KRX`, `NXT`, integrated, overseas exchanges |
| `transport` | HTTP read/write vs realtime WS |
| `continuation_model` | `cont-yn/next-key` vs `tr_cont` |
| `order_style` | cash, credit, reserved, futures/options, bond |
| `notice_encryption` | especially relevant for KIS |
| `account_product` | stock, futures/options, pension, etc. |

For this project specifically:

- Kiwoom can complement KIS if you want another domestic-stock adapter.
- KIS remains the broader base if you need overseas, bonds, or futures/options.
- Any shared auto-entry/auto-exit pipeline should treat condition-search, reserved-order, and notice-encryption as broker-specific optional capabilities, not universal assumptions.

## 8. Bottom Line

The comparison is not "which broker is better" but "which broker is shaped for what."

- Kiwoom is tighter, more workbook-driven, and very strong for domestic-stock-centric automation with official condition-search and gold-spot support.
- KIS is broader, code-catalog-driven, and materially stronger when your product needs multi-asset expansion, overseas reach, or a deeper surrounding toolchain.

For `mytradingdesk`, the safest conclusion is:

- keep KIS as the primary wide-surface broker model,
- treat Kiwoom as a second domestic adapter with a different transport contract,
- and normalize by capability class rather than by raw endpoint name.
