# TradingAgents Doc Sync By Document

이 문서는 `apps/tradingagents/tradingagents/doc_sync_registry.py`를 문서별 filtered export로 펼친 것이다.
특정 운영 문서를 수정할 때 어떤 코드 엔트리를 같이 열어야 하는지 빠르게 좁혀 볼 때 쓴다.

재생성 명령:

```bash
PYTHONPATH=apps/tradingagents python -m tradingagents.doc_sync_markdown --view by-document
```

총 `6`개 운영 문서를 기준으로 filtered export를 유지한다.

## `docs/tradingagents/README.md`

- linked entries: `1`
- categories: `source`

| Key | Owner | Source | Sync Docs | Notes |
| --- | --- | --- | --- | --- |
| `context_bundle_bridge` | Context Service Bridge | `apps/tradingagents/tradingagents/context_service.py` | `docs/tradingagents/README.md`<br>`docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | KR/US context bundle fetch bridge used by the web runtime and graph execution. |

## `docs/tradingagents/agent-prompts-excerpts.md`

- linked entries: `12`
- categories: `prompt`

| Key | Owner | Source | Sync Docs | Notes |
| --- | --- | --- | --- | --- |
| `market_analyst` | Market Analyst | `apps/tradingagents/tradingagents/agents/analysts/market_analyst.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | System-message plus ChatPromptTemplate prompt for market analysis. |
| `sentiment_analyst` | Sentiment Analyst | `apps/tradingagents/tradingagents/agents/analysts/sentiment_analyst.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | US/KR sentiment system-message builders with pre-fetched context blocks. |
| `news_analyst` | News Analyst | `apps/tradingagents/tradingagents/agents/analysts/news_analyst.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Tool-calling prompt for company plus macro news interpretation. |
| `fundamentals_analyst` | Fundamentals Analyst | `apps/tradingagents/tradingagents/agents/analysts/fundamentals_analyst.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Tool-calling prompt for filings, financials, and broker reports. |
| `bull_researcher` | Bull Researcher | `apps/tradingagents/tradingagents/agents/researchers/bull_researcher.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Bull-side debate prompt for the investment plan stage. |
| `bear_researcher` | Bear Researcher | `apps/tradingagents/tradingagents/agents/researchers/bear_researcher.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Bear-side debate prompt for the investment plan stage. |
| `research_manager` | Research Manager | `apps/tradingagents/tradingagents/agents/managers/research_manager.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Debate-facilitator prompt that turns bull/bear arguments into the trader plan. |
| `trader` | Trader | `apps/tradingagents/tradingagents/agents/trader/trader.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Structured trading-plan prompt that consumes the research manager output. |
| `aggressive_debator` | Aggressive Risk Analyst | `apps/tradingagents/tradingagents/agents/risk_mgmt/aggressive_debator.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | High-risk upside debate prompt for the risk round. |
| `conservative_debator` | Conservative Risk Analyst | `apps/tradingagents/tradingagents/agents/risk_mgmt/conservative_debator.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Downside-protection debate prompt for the risk round. |
| `neutral_debator` | Neutral Risk Analyst | `apps/tradingagents/tradingagents/agents/risk_mgmt/neutral_debator.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Balanced debate prompt for the risk round. |
| `portfolio_manager` | Portfolio Manager | `apps/tradingagents/tradingagents/agents/managers/portfolio_manager.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Final trading-decision synthesis prompt after the risk debate. |

## `docs/tradingagents/agent-prompts.md`

- linked entries: `13`
- categories: `prompt`

| Key | Owner | Source | Sync Docs | Notes |
| --- | --- | --- | --- | --- |
| `market_analyst` | Market Analyst | `apps/tradingagents/tradingagents/agents/analysts/market_analyst.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | System-message plus ChatPromptTemplate prompt for market analysis. |
| `sentiment_analyst` | Sentiment Analyst | `apps/tradingagents/tradingagents/agents/analysts/sentiment_analyst.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | US/KR sentiment system-message builders with pre-fetched context blocks. |
| `news_analyst` | News Analyst | `apps/tradingagents/tradingagents/agents/analysts/news_analyst.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Tool-calling prompt for company plus macro news interpretation. |
| `fundamentals_analyst` | Fundamentals Analyst | `apps/tradingagents/tradingagents/agents/analysts/fundamentals_analyst.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Tool-calling prompt for filings, financials, and broker reports. |
| `bull_researcher` | Bull Researcher | `apps/tradingagents/tradingagents/agents/researchers/bull_researcher.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Bull-side debate prompt for the investment plan stage. |
| `bear_researcher` | Bear Researcher | `apps/tradingagents/tradingagents/agents/researchers/bear_researcher.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Bear-side debate prompt for the investment plan stage. |
| `research_manager` | Research Manager | `apps/tradingagents/tradingagents/agents/managers/research_manager.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Debate-facilitator prompt that turns bull/bear arguments into the trader plan. |
| `trader` | Trader | `apps/tradingagents/tradingagents/agents/trader/trader.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Structured trading-plan prompt that consumes the research manager output. |
| `aggressive_debator` | Aggressive Risk Analyst | `apps/tradingagents/tradingagents/agents/risk_mgmt/aggressive_debator.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | High-risk upside debate prompt for the risk round. |
| `conservative_debator` | Conservative Risk Analyst | `apps/tradingagents/tradingagents/agents/risk_mgmt/conservative_debator.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Downside-protection debate prompt for the risk round. |
| `neutral_debator` | Neutral Risk Analyst | `apps/tradingagents/tradingagents/agents/risk_mgmt/neutral_debator.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Balanced debate prompt for the risk round. |
| `portfolio_manager` | Portfolio Manager | `apps/tradingagents/tradingagents/agents/managers/portfolio_manager.py` | `docs/tradingagents/agent-prompts.md`<br>`docs/tradingagents/agent-prompts-excerpts.md` | Final trading-decision synthesis prompt after the risk debate. |
| `reflection_prompt` | Reflector | `apps/tradingagents/tradingagents/graph/reflection.py` | `docs/tradingagents/agent-prompts.md` | Deferred reflection prompt reused in future analyst context. |

## `docs/tradingagents/kr-official-market-data-capabilities.md`

- linked entries: `3`
- categories: `source`

| Key | Owner | Source | Sync Docs | Notes |
| --- | --- | --- | --- | --- |
| `korea_sources_policy` | KR Policy Adapters | `apps/tradingagents/tradingagents/dataflows/korea_sources_policy.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md`<br>`docs/tradingagents/kr-official-market-data-capabilities.md` | BOK, MOFE, MOTIE, and ECOS policy-feed adapters. |
| `opendart` | OpenDART Adapter | `apps/tradingagents/tradingagents/dataflows/opendart.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md`<br>`docs/tradingagents/kr-official-market-data-capabilities.md` | KR disclosures, financials, insider activity, and notes adapters. |
| `krx_openapi` | KRX OpenAPI Adapter | `apps/tradingagents/tradingagents/dataflows/krx_openapi.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md`<br>`docs/tradingagents/kr-official-market-data-capabilities.md` | KRX official market snapshot and listing metadata adapter. |

## `docs/tradingagents/project-structure.md`

- linked entries: `13`
- categories: `source`

| Key | Owner | Source | Sync Docs | Notes |
| --- | --- | --- | --- | --- |
| `source_progress` | Analysis Runtime | `apps/tradingagents/tradingagents/source_progress.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | User-visible context source catalog and pre-analysis collection failure progress. |
| `context_bundle_bridge` | Context Service Bridge | `apps/tradingagents/tradingagents/context_service.py` | `docs/tradingagents/README.md`<br>`docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | KR/US context bundle fetch bridge used by the web runtime and graph execution. |
| `advanced_market_data` | open-trading-api Bridge | `apps/tradingagents/tradingagents/dataflows/advanced_market_data.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Same-origin bridge for quotes, orderbook, broker flow, and official market snapshots. |
| `korea_sources` | KR Source Wrapper | `apps/tradingagents/tradingagents/dataflows/korea_sources.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Monkeypatch-safe wrapper that fronts Korea-specific source adapters. |
| `korea_sources_http` | KR Source HTTP Helpers | `apps/tradingagents/tradingagents/dataflows/korea_sources_http.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Shared request/fetch/retry helpers used by the Korea source wrapper surface. |
| `korea_sources_endpoints` | KR Source Endpoint Constants | `apps/tradingagents/tradingagents/dataflows/korea_sources_endpoints.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Shared Naver, ThinkPool, community, and policy endpoint/header constants. |
| `opendart` | OpenDART Adapter | `apps/tradingagents/tradingagents/dataflows/opendart.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md`<br>`docs/tradingagents/kr-official-market-data-capabilities.md` | KR disclosures, financials, insider activity, and notes adapters. |
| `krx_openapi` | KRX OpenAPI Adapter | `apps/tradingagents/tradingagents/dataflows/krx_openapi.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md`<br>`docs/tradingagents/kr-official-market-data-capabilities.md` | KRX official market snapshot and listing metadata adapter. |
| `fred` | FRED Macro Vendor | `apps/tradingagents/tradingagents/dataflows/fred.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | US Federal Reserve macro series (rates, inflation, labor, growth); enabled for the KR track too. |
| `polymarket` | Polymarket Prediction Vendor | `apps/tradingagents/tradingagents/dataflows/polymarket.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Keyless prediction-market probabilities used as a forward-looking macro/event signal. |
| `symbol_utils` | Symbol Normalizer | `apps/tradingagents/tradingagents/dataflows/symbol_utils.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Single source of truth for user input -> canonical vendor symbol; KR 6-digit and .KS/.KQ pass through unchanged. |
| `market_data_validator` | Market Data Validator | `apps/tradingagents/tradingagents/dataflows/market_data_validator.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Deterministic OHLCV snapshot used to ground numeric claims; rejects stale frames. |
| `vendor_errors` | Vendor Error Hierarchy | `apps/tradingagents/tradingagents/dataflows/errors.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | VendorError/NoMarketDataError hierarchy that unifies how vendor failures degrade. |

## `docs/tradingagents/us-vs-kr-data-source-comparison.md`

- linked entries: `24`
- categories: `source`

| Key | Owner | Source | Sync Docs | Notes |
| --- | --- | --- | --- | --- |
| `source_progress` | Analysis Runtime | `apps/tradingagents/tradingagents/source_progress.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | User-visible context source catalog and pre-analysis collection failure progress. |
| `context_bundle_bridge` | Context Service Bridge | `apps/tradingagents/tradingagents/context_service.py` | `docs/tradingagents/README.md`<br>`docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | KR/US context bundle fetch bridge used by the web runtime and graph execution. |
| `advanced_market_data` | open-trading-api Bridge | `apps/tradingagents/tradingagents/dataflows/advanced_market_data.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Same-origin bridge for quotes, orderbook, broker flow, and official market snapshots. |
| `korea_sources` | KR Source Wrapper | `apps/tradingagents/tradingagents/dataflows/korea_sources.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Monkeypatch-safe wrapper that fronts Korea-specific source adapters. |
| `korea_sources_http` | KR Source HTTP Helpers | `apps/tradingagents/tradingagents/dataflows/korea_sources_http.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Shared request/fetch/retry helpers used by the Korea source wrapper surface. |
| `korea_sources_endpoints` | KR Source Endpoint Constants | `apps/tradingagents/tradingagents/dataflows/korea_sources_endpoints.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Shared Naver, ThinkPool, community, and policy endpoint/header constants. |
| `korea_sources_naver` | KR Naver Adapters | `apps/tradingagents/tradingagents/dataflows/korea_sources_naver.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | Naver company-news and discussion adapters. |
| `korea_sources_policy` | KR Policy Adapters | `apps/tradingagents/tradingagents/dataflows/korea_sources_policy.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md`<br>`docs/tradingagents/kr-official-market-data-capabilities.md` | BOK, MOFE, MOTIE, and ECOS policy-feed adapters. |
| `korea_sources_thinkpool` | KR ThinkPool Adapters | `apps/tradingagents/tradingagents/dataflows/korea_sources_thinkpool.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | ThinkPool issue, discussion, and report adapters. |
| `korea_sources_community` | KR Community Adapters | `apps/tradingagents/tradingagents/dataflows/korea_sources_community.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | Dormant compatibility adapters; the production bundle deliberately excludes DCInside, FM Korea, and Clien. |
| `korea_sources_toss` | KR Toss Adapter | `apps/tradingagents/tradingagents/dataflows/korea_sources_toss.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | Toss community export and HTML fallback adapters. |
| `opendart` | OpenDART Adapter | `apps/tradingagents/tradingagents/dataflows/opendart.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md`<br>`docs/tradingagents/kr-official-market-data-capabilities.md` | KR disclosures, financials, insider activity, and notes adapters. |
| `krx_openapi` | KRX OpenAPI Adapter | `apps/tradingagents/tradingagents/dataflows/krx_openapi.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md`<br>`docs/tradingagents/kr-official-market-data-capabilities.md` | KRX official market snapshot and listing metadata adapter. |
| `sec_sources` | SEC Adapter | `apps/tradingagents/tradingagents/dataflows/sec_sources.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | US EDGAR filing body, notes, and companyfacts adapter. |
| `stocktwits` | StockTwits Adapter | `apps/tradingagents/tradingagents/dataflows/stocktwits.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | US retail social-sentiment adapter. |
| `reddit` | Reddit Adapter | `apps/tradingagents/tradingagents/dataflows/reddit.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | US/KR fallback social discussion adapter. |
| `y_finance` | Yahoo Finance Price Adapter | `apps/tradingagents/tradingagents/dataflows/y_finance.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | Shared OHLCV, fundamentals, and table-data adapter. |
| `yfinance_news` | Yahoo Finance News Adapter | `apps/tradingagents/tradingagents/dataflows/yfinance_news.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | Shared company/global news adapter. |
| `fred` | FRED Macro Vendor | `apps/tradingagents/tradingagents/dataflows/fred.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | US Federal Reserve macro series (rates, inflation, labor, growth); enabled for the KR track too. |
| `polymarket` | Polymarket Prediction Vendor | `apps/tradingagents/tradingagents/dataflows/polymarket.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Keyless prediction-market probabilities used as a forward-looking macro/event signal. |
| `symbol_utils` | Symbol Normalizer | `apps/tradingagents/tradingagents/dataflows/symbol_utils.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Single source of truth for user input -> canonical vendor symbol; KR 6-digit and .KS/.KQ pass through unchanged. |
| `market_data_validator` | Market Data Validator | `apps/tradingagents/tradingagents/dataflows/market_data_validator.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | Deterministic OHLCV snapshot used to ground numeric claims; rejects stale frames. |
| `vendor_errors` | Vendor Error Hierarchy | `apps/tradingagents/tradingagents/dataflows/errors.py` | `docs/tradingagents/project-structure.md`<br>`docs/tradingagents/us-vs-kr-data-source-comparison.md` | VendorError/NoMarketDataError hierarchy that unifies how vendor failures degrade. |
| `google_news` | Google News Adapter | `apps/tradingagents/tradingagents/dataflows/google_news.py` | `docs/tradingagents/us-vs-kr-data-source-comparison.md` | KR macro/global RSS news adapter. |
