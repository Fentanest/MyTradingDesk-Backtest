# KIS Open API Original Repository Structure And Functional Spec

> **Frozen English edition (2026-06-04):** This file is retained for historical reference and is no longer maintained. Use the [Korean canonical document](./kis-open-trading-api-original-structure-and-functional-spec-ko.md) for current decisions.

Korean translation: [KIS Open API 원본 저장소 구조도 및 상세 기능서](./kis-open-trading-api-original-structure-and-functional-spec-ko.md)

## Scope

This document covers the local repository at `../open-trading-api-original`, which is the original Korea Investment and Securities sample workspace that this project has been porting and extending.

The most important local inputs were:

| Source | Role |
| --- | --- |
| `../open-trading-api-original/README.md` | Top-level intent, layout, and supported domains |
| `../open-trading-api-original/examples_llm/` | One-feature-per-folder API catalog |
| `../open-trading-api-original/examples_user/` | User-oriented grouped wrappers, including WebSocket helper files |
| `../open-trading-api-original/examples_llm/kis_auth.py` | Common auth, transport, pagination, and WebSocket runtime |
| `../open-trading-api-original/strategy_builder/README.md` | UI-based strategy execution pipeline |
| `../open-trading-api-original/backtester/README.md` | Lean-based backtest pipeline |
| `../open-trading-api-original/MCP/README.MD` | MCP-based AI tooling layer |

## 1. Quick Summary

### 1.1 Repository character

This repository is not just an API wrapper.

It is a combined sample platform that contains:

- a code-first Open API catalog,
- grouped user examples,
- legacy reference material,
- master-data utilities,
- a visual strategy builder,
- a backtester,
- and MCP tooling for AI agents.

### 1.2 Feature counts from `examples_llm`

The clearest callable inventory in the repository is `examples_llm`, where each feature usually lives in its own folder with one callable file and one check file.

| Category | REST | WebSocket | Total |
| --- | ---: | ---: | ---: |
| `auth` | 1 | 1 | 2 |
| `domestic_stock` | 130 | 25 | 155 |
| `domestic_bond` | 15 | 3 | 18 |
| `domestic_futureoption` | 23 | 20 | 43 |
| `elw` | 21 | 3 | 24 |
| `etfetn` | 5 | 1 | 6 |
| `overseas_stock` | 46 | 4 | 50 |
| `overseas_futureoption` | 31 | 4 | 35 |
| **Total** | **272** | **61** | **333** |

This means the original repository exposes a far broader asset-class surface than Kiwoom's local source set.

## 2. Repository Structure

### 2.1 Top-level layout

| Path | Purpose |
| --- | --- |
| `examples_llm/` | One-feature-per-folder catalog for AI/code agents |
| `examples_user/` | Product-grouped user examples |
| `stocks_info/` | Master data and symbol code resources |
| `legacy/` | Older REST, WebSocket, Postman, VBA samples |
| `strategy_builder/` | Visual strategy design and live signal/order workflow |
| `backtester/` | Lean-based backtest stack |
| `MCP/` | AI-tool integration for KIS code search and trading |
| `kis_devlp.yaml` | Environment configuration template |
| `pyproject.toml`, `uv.lock` | Python project packaging and dependency locks |

### 2.2 Why the repository is structured this way

The top-level README says the repository serves both:

- humans who want grouped end-to-end examples,
- and LLM/code agents that work better with smaller, single-purpose files.

That dual-mode goal explains why:

- `examples_llm` is very granular,
- `examples_user` is grouped by product,
- `strategy_builder` and `backtester` sit beside the raw samples instead of being separate repos.

## 3. Surface Architecture

```mermaid
flowchart TD
    A[OAuth Token<br>/oauth2/tokenP] --> B[REST Namespaces]
    A2[WS Approval Key<br>/oauth2/Approval] --> C[WebSocket TR IDs]
    B --> B1[/uapi/domestic-stock/v1/*]
    B --> B2[/uapi/domestic-bond/v1/*]
    B --> B3[/uapi/domestic-futureoption/v1/*]
    B --> B4[/uapi/elw/v1/*]
    B --> B5[/uapi/etfetn/v1/*]
    B --> B6[/uapi/overseas-stock/v1/*]
    B --> B7[/uapi/overseas-price/v1/*]
    B --> B8[/uapi/overseas-futureoption/v1/*]
    B --> B9[/uapi/hashkey]
    B --> D[Strategy Builder]
    B --> E[Backtester]
    B --> F[MCP Tools]
    C --> D
    C --> F
```

## 4. Transport, Auth, and Runtime Model

### 4.1 Environment model

From `kis_auth.py`:

- production REST base comes from `prod`,
- mock REST base comes from `vps`,
- production WebSocket base comes from `ops`,
- mock WebSocket base comes from `vops`.

The common runtime object also routes account numbers by product code:

- stock account,
- domestic futures/options account,
- overseas futures/options account,
- pension-related product codes.

### 4.2 Token issue and token caching

The common auth flow in `kis_auth.py`:

- reads `~/KIS/config/kis_devlp.yaml`,
- caches the daily access token at `~/KIS/config/KISYYYYMMDD`,
- reuses the cached token if still valid,
- falls back to `/oauth2/tokenP` when needed.

Representative auth endpoints from `examples_llm/auth/`:

| Function | URL | Notes |
| --- | --- | --- |
| `auth_token` | `/oauth2/tokenP` | OAuth access token |
| `auth_ws_token` | `/oauth2/Approval` | WebSocket approval key |

### 4.3 Common REST contract

`_url_fetch()` in `kis_auth.py` reveals the runtime rules:

- base URL is `getTREnv().my_url`,
- reads default to `GET`,
- writes set `postFlag=True`,
- `tr_id` is sent as a header,
- `custtype` is fixed to `P`,
- `tr_cont` is the continuation header,
- `hashkey` can be requested through `/uapi/hashkey` for order integrity.

This is very different from Kiwoom:

- KIS is path-first and `tr_id`-second,
- Kiwoom is bucket-path-first and `api-id`-selector-first.

### 4.4 Common response contract

`APIResp` in `kis_auth.py` normalizes these conventions:

- success is `rt_cd == "0"`,
- message code is `msg_cd`,
- message text is `msg1`,
- continuation information is read from HTTP headers,
- many list-style reads continue when response header `tr_cont == "M"`.

### 4.5 WebSocket runtime model

The WebSocket helper layer adds several KIS-specific behaviors:

- approval-key based WebSocket auth,
- per-subscription `tr_id`,
- `tr_type` header for register/unregister,
- AES-CBC Base64 decryption support for encrypted notice payloads,
- internal `open_map` and `data_map` registries,
- automatic re-subscribe on startup through `KISWebSocket.start()`.

This AES-based decrypt path matters especially for execution/notice channels.

## 5. Namespace and Feature Inventory

### 5.1 Domestic stock

`domestic_stock` is the largest category in `examples_llm`.

| Subpath | Count | Examples |
| --- | ---: | --- |
| `quotations` | 66 | `inquire-price`, `inquire-daily-price`, `news-title`, `market-time`, `program-trade-by-stock` |
| `trading` | 23 | `order-cash`, `order-credit`, `order-rvsecncl`, `inquire-balance`, `inquire-psbl-order` |
| `ranking` | 22 | `after-hour-balance`, `market-cap`, `overtime-volume`, `volume-rank` |
| `finance` | 7 | `balance-sheet`, `income-statement`, `profit-ratio`, `growth-ratio` |
| `ksdinfo` | 12 | `dividend`, `bonus-issue`, `merger-split`, `pub-offer` |
| WebSocket | 25 | `asking_price_krx`, `asking_price_nxt`, `asking_price_total`, `ccnl_krx`, `ccnl_notice` |

What stands out:

- the domestic-stock surface is not just quotes and orders,
- it also includes finance statements, corporate-action/KSD data, pension queries, NXT/integrated market views, and multiple realtime variants.

### 5.2 Domestic bond

| Subpath | Count | Examples |
| --- | ---: | --- |
| `quotations` | 8 | `inquire-price`, `issue-info`, `search-bond-info`, `avg-unit` |
| `trading` | 7 | `buy`, `sell`, `order-rvsecncl`, `inquire-balance`, `inquire-psbl-order` |
| WebSocket | 3 | `bond_asking_price`, `bond_ccnl`, `bond_index_ccnl` |

### 5.3 Domestic futures/options

| Subpath | Count | Examples |
| --- | ---: | --- |
| `quotations` | 9 | `display-board-top`, `display-board-futures`, `display-board-callput`, `inquire-price` |
| `trading` | 14 | `order`, `order-rvsecncl`, `inquire-balance`, `inquire-daily-amount-fee` |
| WebSocket | 20 | index futures/options, commodity futures, stock futures, KRX night-session feeds, notices |

This is a notably deep realtime category.

### 5.4 ELW

| Subpath | Count | Examples |
| --- | ---: | --- |
| `quotations` | 16 | `indicator`, `sensitivity`, `compare-stocks`, `volatility-trend-daily` |
| `ranking` | 5 | `volume-rank`, `quick-change`, `updown-rate` |
| WebSocket | 3 | `elw_asking_price`, `elw_ccnl`, `elw_exp_ccnl` |

### 5.5 ETF/ETN

| Subpath | Count | Examples |
| --- | ---: | --- |
| `quotations` | 5 | `inquire-price`, `inquire-component-stock-price`, `nav-comparison-*` |
| WebSocket | 1 | `etf_nav_trend` |

### 5.6 Overseas stock

| Namespace | Count | Examples |
| --- | ---: | --- |
| `/uapi/overseas-price/v1/quotations` | 17 | `price`, `price-detail`, `dailyprice`, `news-title`, `inquire-search` |
| `/uapi/overseas-stock/v1/trading` | 18 | `order`, `order-rvsecncl`, `inquire-balance`, `inquire-ccnl`, `inquire-psamount` |
| `/uapi/overseas-stock/v1/ranking` | 10 | `market-cap`, `trade-vol`, `volume-surge`, `updown-rate` |
| WebSocket | 4 | `asking_price`, `delayed_asking_price_asia`, `delayed_ccnl`, `ccnl_notice` |

This category explicitly separates market-data and trading namespaces across `overseas-price` and `overseas-stock`.

### 5.7 Overseas futures/options

| Subpath | Count | Examples |
| --- | ---: | --- |
| `quotations` | 20 | `inquire-price`, `daily-ccnl`, `market-time`, `search-contract-detail`, `stock-detail` |
| `trading` | 11 | `order`, `order-rvsecncl`, `inquire-deposit`, `inquire-unpd`, `margin-detail` |
| WebSocket | 4 | `asking_price`, `ccnl`, `order_notice`, `ccnl_notice` |

## 6. `examples_llm` vs `examples_user`

### 6.1 `examples_llm`

Design goal:

- one folder per callable feature,
- a minimal function file,
- a `chk_*.py` checker,
- easy searchability for LLMs and code generation.

### 6.2 `examples_user`

Design goal:

- one grouped module per asset class,
- one grouped WebSocket module per asset class where applicable,
- easier for a human developer to browse and run.

This means the same API surface exists in two views:

- feature-first,
- product-first.

## 7. Adjacent Subsystems That Use the API

### 7.1 Strategy Builder

`strategy_builder/README.md` describes a UI runtime that:

- builds strategies visually,
- exports `.kis.yaml`,
- generates BUY/SELL/HOLD signals,
- can execute mock or live orders through KIS.

Backend surfaces mentioned there include:

- `/api/strategies`
- `/api/strategies/execute`
- `/api/orders/execute`
- `/api/auth/*`
- `/api/market/*`

### 7.2 Backtester

`backtester/README.md` describes a second runtime that:

- imports `.kis.yaml`,
- runs Lean-based backtests,
- searches symbols from master files,
- uses KIS market data for collection and preparation.

### 7.3 MCP

`MCP/README.MD` positions two AI-facing layers:

- KIS Code Assistant MCP for API/code discovery,
- KIS Trading MCP for direct KIS API calls.

This is important because the original repo is already designed with AI-assisted usage in mind, not just classic SDK usage.

## 8. Structural Characteristics That Matter for Porting

### 8.1 The repo is code-first, not spec-first

Unlike Kiwoom's official workbook, this repo expresses most of the API through executable sample files.

Practical consequence:

- the best inventory source is the folder tree itself,
- feature counts come from callable folders,
- transport behavior is clearest in `kis_auth.py`.

### 8.2 KIS uses richer market segmentation

Across the sample tree you can see explicit support for:

- domestic stock `KRX`, `NXT`, and integrated feeds,
- domestic bonds,
- domestic futures/options including night-session variants,
- overseas stock and delayed Asia feeds,
- overseas futures/options,
- pension-related trading queries,
- finance and KSD corporate-action data.

### 8.3 Realtime notices are operationally heavier

Because KIS WebSocket notices may be encrypted:

- a plain subscribe/unsubscribe client is not enough,
- you also need approval-key handling,
- system-message parsing,
- key/IV extraction,
- AES-CBC decryption.

### 8.4 Pagination is header-driven but wrapper-managed

The sample files commonly recurse when:

- header `tr_cont == "M"`,
- a continuation call should be made with `"N"` on the next hop.

This is not as universal a bucket-level contract as Kiwoom's `cont-yn/next-key`, but it appears repeatedly in the KIS sample set.

## 9. Bottom Line

`../open-trading-api-original` is best understood as a multi-layer KIS platform:

- raw feature catalog,
- grouped human examples,
- common auth and websocket runtime,
- AI-oriented MCP tooling,
- strategy execution UI,
- and backtesting UI.

From the inspected local sources, the callable sample surface alone spans 333 feature folders, with especially strong breadth in:

- domestic stock,
- overseas stock,
- domestic futures/options,
- overseas futures/options,
- bonds,
- and operational realtime tooling.
