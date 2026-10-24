# TradingAgents US vs KR Data Source Comparison

> BT-P4 범위 정정 (2026-10-25 Codx): WTS TradingAgents의 당시 자료다. 캔들 저장소에는 해당 분석·feed·Redis 런타임이 없다. 현재 국장 캔들=한투·미장=LS와 수집 대상 계약은 루트 서비스 구조·저장 계약을 따른다.

이 문서는 2026-08-26 현재 `apps/tradingagents/tradingagents`와 실제 입력을 만드는 `apps/context-service` 기준으로, TradingAgents가 미장(`us`)과 국장(`kr`) 분석에서 실제로 어떤 데이터를 받고 어디서 쓰는지 비교한 운영 문서다. bundle-only 그래프에서는 context-service 경로가 런타임 권위이고, `tradingagents/dataflows`의 live tool은 직접 바인딩되지 않는다.

범위는 다음 네 층을 함께 본다.

1. 시장 판별과 공용 라우팅
2. 데이터 소스별 수집 범위
3. 분석가(`market/news/fundamentals/sentiment`)별 실제 사용 지점
4. 시장별 비대칭과 운영상 주의점

## 0. 실행 화면의 수집 진행 소스 그룹

TradingAgents 실행 화면은 context-service 번들의 `source_status`와 같은 키를 사용한다.
수집 전에는 아래 목록을 표시하고, 번들 수신 직후 각 상태와 누락 영향을 기록한 다음에만
"수집한 정보를 분석 중입니다" 단계로 넘어간다. `partial`·`stale`·`degraded`는 부분 수집,
그 밖의 비성공 상태는 실패로 표시되어 분석 완료 전부터 무엇이 빠지는지 보인다.

| Key | 화면 이름 | 실패 시 보고서 영향 |
| --- | --- | --- |
| `overview` | 종목 개요 | 기본 종목·시장 맥락 |
| `market` | 시장 가격·기술 데이터 | 시장 분석과 가격 근거 |
| `financials` | 재무·기업 공시 | 펀더멘털 분석 |
| `reports` | 리서치·분석 보고서 | 외부 리서치 근거 |
| `official` | 공식 기관 데이터 | 공식 공시·거시 근거 |
| `news` | 기업·시장 뉴스 | 뉴스 분석 |
| `community` | 투자자 커뮤니티 | 심리·커뮤니티 분석 |

정본 구현은 `tradingagents/source_progress.py`이며 `/api/meta.source_catalog`도 이 표를 그대로
내보낸다. 외부 벤더의 세부 구성은 아래 비교표가 소유한다.

## 1. 시장 판별 방식

- 시장 판별 기준 파일: `tradingagents/dataflows/market_profile.py`
- `005930.KS`, `035420.KS`, `091990.KQ`처럼 `.KS` 또는 `.KQ`가 붙으면 `kr`
- 그 외 대부분은 `us`
- `default_config.py`의 `market_profile=auto`일 때 위 규칙이 자동 적용된다

즉 같은 그래프/에이전트 구조를 타더라도, 티커 suffix에 따라 국장 전용 수집기와 미장 전용 수집기가 갈라진다.

## 2. 한눈에 보는 비교표

| 범주                      | 미장(`us`)                                  | 국장(`kr`)                                                                                                                                                       | 공용 여부                 | 주요 구현 파일                                                                                                            |
| ------------------------- | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| 일봉 OHLCV                | **런타임 번들: open-trading-api 미장 캔들스토어**. 미노출 direct tool에는 yfinance/AV 경로가 남음 | 공용 direct tool은 yfinance/AV, 국장 런타임은 별도 세션 무결성 때문에 이번 전환 범위 밖                                                                          | 런타임 비대칭             | `context-service/.../adapters/us_candles.py`, `.../us_finance.py`, `dataflows/y_finance.py`                               |
| 기술적 지표               | `stockstats` + OHLCV 기반                   | `stockstats` + OHLCV 기반                                                                                                                                        | 공용                      | `dataflows/y_finance.py`                                                                                                  |
| 심볼 정규화               | 브로커/CFD/FX/크립토 심볼을 Yahoo 규칙으로 변환(`XAUUSD+`→`GC=F`, `BTCUSD`→`BTC-USD`, `EURUSD`→`EURUSD=X`, `SPX500`→`^GSPC`) | 6자리 코드와 `.KS`/`.KQ`는 별칭·크립토·FX 규칙 어디에도 걸리지 않아 대문자화 외 무변경                                                                            | 공용(국장은 사실상 no-op) | `dataflows/symbol_utils.py`, `cli/utils.py`                                                                               |
| 수치 검증 스냅샷          | 확정 OHLCV 행 + 지표 11종으로 LLM의 수치 주장을 대조 | 동일 경로를 타지만 가격이 원 단위 정수라 `.00` 소수부가 붙고 통화 표기는 없음                                                                                    | 공용(현재 도구 미노출)    | `dataflows/market_data_validator.py`                                                                                      |
| 기본 펀더멘털 요약        | **런타임 번들: Finnhub `/stock/profile2` + `/stock/metric`** | 국장 공식/로컬 경로 + 공용 direct tool                                                                                                                           | 시장별 런타임             | `context-service/.../adapters/us_finnhub.py`, `dataflows/y_finance.py`                                                     |
| 재무제표 원문형 line item | SEC `companyfacts` XBRL                     | OpenDART 재무제표 상세                                                                                                                                           | 시장별 전용               | `dataflows/sec_sources.py`, `dataflows/opendart.py`                                                                       |
| 공시 본문                 | SEC EDGAR `10-K/10-Q/8-K`                   | OpenDART 최근 정기보고서 본문                                                                                                                                    | 시장별 전용               | `dataflows/sec_sources.py`, `dataflows/opendart.py`, `dataflows/advanced_market_data.py`                                  |
| 주석/노트 섹션            | SEC `10-K/10-Q` note section 추출           | OpenDART note section 우선순위 추출                                                                                                                              | 시장별 전용               | `dataflows/sec_sources.py`, `dataflows/opendart.py`, `dataflows/advanced_market_data.py`                                  |
| 거래소 공식 스냅샷        | 별도 미국 거래소 공식 snapshot 없음         | KRX 공식 일별 snapshot                                                                                                                                           | 국장만                    | `dataflows/krx_openapi.py`                                                                                                |
| 상장 메타데이터           | 별도 미국 거래소 listing metadata 없음      | KRX 상장 메타데이터                                                                                                                                              | 국장만                    | `dataflows/krx_openapi.py`                                                                                                |
| 공식 공시 목록            | SEC filing body 중심, 별도 list 도구는 약함 | OpenDART 공시 목록                                                                                                                                               | 국장 우세                 | `dataflows/opendart.py`                                                                                                   |
| 종목 뉴스                 | **런타임 번들: Finnhub `/company-news`**    | yfinance 글로벌 와이어 + 네이버 금융 기업뉴스                                                                                                                    | 시장별 구현               | `context-service/.../adapters/us_finnhub.py`, `.../kr_global_news.py`, `dataflows/korea_sources.py`                       |
| 글로벌/매크로 뉴스        | **런타임 번들: Finnhub `/news?category=general`** | Google News RSS 한국어 쿼리                                                                                                                                      | 시장별 구현               | `context-service/.../adapters/us_finnhub.py`, `dataflows/korea_sources.py`                                                 |
| 매크로 시계열             | FRED 국면(금리·물가·고용·신용스프레드)을 `us_macro_regime_block`에 주입 | FRED + KOSPI/KOSDAQ/USDKRW/국고채를 정렬·계산한 `us_macro_linkage_block`                                                                                           | 공용 원천, 별도 렌더러    | `context-service/.../adapters/us_macro_regime.py`, `.../us_macro_fred.py`, `.../kr_macro_linkage.py`                      |
| 예측시장·금리 기대        | Kalshi 공식 Trade API 우선 + Polymarket Gamma/CLOB 보조, ZQ 12개월 기간구조 | 동일한 Fed 공통 신호를 시장별 오늘 판정(KR=KST, US=ET) 뒤 별도 두 슬롯에 주입                                                                                      | 공용, **번들 배선 완료**  | `context-service/.../adapters/prediction_markets.py`, `.../prediction_markets_kalshi.py`, `.../rates_futures.py`, `us_builder.py`, `kr_builder.py`             |
| 소셜/커뮤니티             | StockTwits, Reddit                          | 네이버 종토방, ThinkPool 종목토론/이슈/리포트, Toss, Reddit fallback                                                                                             | 시장별 전용               | `dataflows/stocktwits.py`, `dataflows/reddit.py`, `dataflows/korea_sources.py`, `context-service/.../us_reddit.py`, `.../us_stocktwits.py`(실제 런타임 경로)                                            |
| 정책/거시 feed            | 별도 미국 정책 피드 없음                    | BOK, MOFE, MOTIE, ECOS                                                                                                                                           | 국장만                    | `dataflows/korea_sources.py`                                                                                              |
| 내부자/대주주 활동        | Finnhub `/stock/insider-transactions` + `/stock/insider-sentiment` | OpenDART 내부자/주요주주 활동                                                                                                                                    | 시장별 전용               | `context-service/.../adapters/us_finnhub.py`, `dataflows/opendart.py`                                                      |
| 기업 대체데이터           | Finnhub 로비·미 정부계약·특허·H-1B·FDA 일정 | 이번 미장 재편에 대응하는 단일 국장 블록 없음                                                                                                                     | 미장 전용                 | `context-service/.../adapters/us_finnhub.py`                                                                               |
| 옵션 체인                 | 지원                                        | 지원                                                                                                                                                             | 공용                      | `dataflows/advanced_market_data.py`                                                                                       |
| 호가/실시간 quote         | context-service → LS `GSC/GSH` store        | context-service → LS 국내 snapshot/orderbook                                                                                                                     | 공용 LS 계약              | `context-service/.../adapters/{us,kr}_microstructure.py`, `dataflows/advanced_market_data.py`                             |
| 기관/브로커 흐름          | 브로커 리포트/포지셔닝 맥락                 | 기관/브로커/수급 맥락                                                                                                                                            | 공용이나 데이터 성격 다름 | `dataflows/advanced_market_data.py`                                                                                       |
| 공매도/숏 데이터          | short interest                              | `context-service`가 LS `t1927/t1941` 선택종목 공매도·대차 이력을 한 번의 market fetch로 요약하며 전종목 ranking은 만들지 않음                                     | 시장별 구현 다름          | `context-service/service/providers/adapters/kr_microstructure.py`, `dataflows/advanced_market_data.py`                    |
| 선물/옵션 방향·포지셔닝 요약 | 사내 LS GSC/GSH Redis의 QQQ/SPY `%` 전용 1차 프록시(`16:00 ET Regular Market Close`, volume/VWAP null, deadzone stale 경고) + CFTC TFF Futures Only 주간 포지션. QQQ/SPY가 없으면 빈 섹션+사유이며 KIS CME 티어는 없음. LS 해외선물 REST는 observer 진단 전용 | LS `t9943/t2111/t2112/t2424` 국내선물 현재가·호가·미결제 | 시장별 구현 다름 | `context-service/service/providers/adapters/us_microstructure.py`, `.../us_cftc.py`, `.../kr_microstructure.py` |
| 파생 일별 snapshot        | 옵션 체인 + 공식 futures proxy summary 위주 | `context-service`가 KRX `eqsfu_stk_bydd_trd` / `eqkfu_ksq_bydd_trd` / `eqsop_bydd_trd` / `eqkop_bydd_trd`를 요약해 `TradingAgents market bundle`로 주입          | 시장별 구현 다름          | `context-service/service/providers/adapters/kr_krx.py`, `context-service/service/providers/adapters/kr_microstructure.py` |

## 3. 공용 계층과 시장별 계층

### 3.1 공용 벤더 라우팅 계층

`tradingagents/dataflows/interface.py`는 아래 기능을 vendor 기반으로 공통 라우팅한다.

- `get_stock_data`
- `get_news`
- `get_global_news`
- `get_fundamentals`
- `get_balance_sheet`
- `get_cashflow`
- `get_income_statement`
- `get_insider_transactions`
- `get_macro_indicators`
- `get_prediction_markets`

기본값은 대체로 `yfinance` 계열이다.

- 가격/기초 펀더멘털/재무제표 표형 데이터: `dataflows/y_finance.py`
- 종목 뉴스/글로벌 뉴스: `dataflows/yfinance_news.py`
- 대체 뉴스/내부자 거래 공급자: Alpha Vantage 계열(`dataflows/alpha_vantage_*.py`)
- 매크로 시계열: `dataflows/fred.py`
- 예측시장 확률: `dataflows/polymarket.py`

즉 미장과 국장은 기본 뼈대는 공유하지만, 그 위에 시장 전용 공식 데이터와 커뮤니티 데이터가 얹힌다.

#### 벤더 선택과 실패 처리

`route_to_vendor()`는 `data_vendors`(카테고리 단위)와 `tool_vendors`(도구 단위)를 읽어 벤더 체인을 만든다. 설정에 적힌 벤더 목록이 곧 체인이고, 사용자가 고르지 않은 벤더로 몰래 폴백하지 않는다(`default` 센티넬일 때만 등록된 전 벤더를 순회한다).

체인 순회 중 발생하는 예외는 `dataflows/errors.py`의 계층으로 구분해 반응이 갈린다.

- `VendorError` — 벤더가 쓸 만한 데이터를 못 준 모든 경우의 베이스
- `NoMarketDataError` — 유효한 행이 없음(빈 결과 또는 stale). 다음 벤더로 넘어가되 “no data”로 기억한다
- `VendorRateLimitError` — 일시적 throttle. 조용히 다음 벤더로
- `VendorNotConfiguredError` — 키/설정 누락. `ValueError`도 겸하므로 기존 `except ValueError` 호출부와 호환된다

체인이 다 끝났을 때:

- 하나라도 `NoMarketDataError`였다면 `NO_DATA_AVAILABLE: ...` 센티넬 문자열을 돌려준다. 요청 심볼과 정규화된 심볼, stale 사유까지 담아 “값을 지어내지 말고 미가용이라고 보고하라”는 지시가 붙는다
- 그런 보고가 없고 실제 오류만 있었다면, `OPTIONAL_CATEGORIES = {"macro_data", "prediction_markets"}`에 속한 카테고리는 `DATA_UNAVAILABLE: optional ...` 센티넬로 degrade하고, 가격/펀더멘털/뉴스 같은 코어 카테고리는 그대로 raise한다

즉 매크로/예측시장은 “있으면 좋은 맥락”으로 분류되어, 키가 없거나 네트워크가 흔들려도 분석 런을 중단시키지 않는다.

#### 매크로(FRED)와 예측시장(direct Polymarket 도구 / context-service dual venue)

`default_config.py`의 `data_vendors`에 `macro_data: "fred"`, `prediction_markets: "polymarket"` 두 카테고리가 있고, market profile별 벤더 override가 없으므로 **국장 티커로 돌려도 같은 설정이 그대로 적용된다**.

- FRED(`dataflows/fred.py`)
  - `https://api.stlouisfed.org/fred`의 `series`(메타)와 `series/observations`(관측치)를 호출한다
  - `MACRO_SERIES` 별칭표로 사람이 읽는 이름을 시리즈 ID에 매핑한다. 정책금리/국채(`FEDFUNDS`, `DGS2`, `DGS10`, `DGS30`, `T10Y2Y`), 물가(`CPIAUCSL`, `CPILFESL`, `PCEPI`, `PCEPILFE`, `T10YIE`), 성장(`GDPC1`, `GDP`, `INDPRO`), 고용(`UNRATE`, `PAYEMS`, `ICSA`), 통화/시장(`M2SL`, `VIXCLS`, `DTWEXBGS`), 심리/주택/소매(`UMCSENT`, `HOUST`, `RSAFS`)
  - 별칭에 없으면 원시 FRED 시리즈 ID로 통과시킨다(공백 없고 30자 이하일 때만). 서술형 문장이 들어오면 API를 400 내는 대신 안내 문자열을 반환한다
  - `observation_end`를 `curr_date`로 고정해 미래 관측치가 새지 않는다. 기본 조회 창은 365일, 표는 최근 40행까지, 타임아웃 30초
  - `FRED_API_KEY`가 없으면 `FredNotConfiguredError`(`VendorNotConfiguredError` 파생)를 던져 라우팅 계층이 “벤더 미가용”으로 처리한다
- Polymarket(`dataflows/polymarket.py`)
  - Gamma 공개 API(`https://gamma-api.polymarket.com`)의 `public-search`만 쓴다. **API 키·인증 불필요**
  - `closed`가 true거나 `endDate`가 과거인 마켓은 제외한다(`active`는 정산된 마켓에서도 true라 신뢰하지 않는다)
  - 거래대금(`volumeNum`) 내림차순으로 기본 6개를 뽑아, `outcomePrices[0]`을 내재확률로, 1주 변동(`oneWeekPriceChange`)과 정산일을 함께 표기한다
  - 네트워크 실패 시 예외 대신 “Polymarket data is currently unavailable …” 문자열로 degrade한다

이 포크의 애널리스트 4종은 context-service 번들을 읽는 bundle-only 그래프라 live tool을 바인딩하지 않는다(`graph/analyst_execution.py`의 `uses_tools=False`, `graph/setup.py`가 `uses_tools=True`인 spec을 만나면 `ValueError`로 거부). 그래서 `agents/utils/macro_data_tools.py`의 `get_macro_indicators`와 `agents/utils/prediction_markets_tools.py`의 `get_prediction_markets`는 `@tool`로 정의되어 `agent_utils`의 `__all__`에 올라와 있어도 **어떤 애널리스트 프롬프트에도 노출되지 않는다**(도구 경로는 CLI/직접 호출용).

**FRED는 2026-07-27부터 번들 경로로 배선됐다.** context-service가 `adapters/us_macro_fred.py`(FRED 시계열 페처)와 `adapters/kr_macro_linkage.py`(정렬 + 상관/베타 계산)로 미국 매크로를 직접 수집해 국장 뉴스 번들의 `analyst_blocks.news.us_macro_linkage_block`으로 내리고, 뉴스 분석가 KR 분기가 이를 전용 섹션으로 읽는다(§5.7 참조). 즉 **도구 바인딩이 아니라 번들 주입**이다. 아래 2026-08-20 재편에서 미장 FRED와 예측시장/ZQ도 같은 번들 주입 방식으로 이어졌다.

**2026-08-20 재편 이후 런타임은 더 나아갔다.** 미장 FRED는 `us_macro_regime_block`에도 주입되고, raw series-map은 날짜와 실제 FRED series ID를 포함한 900초 캐시로 중복 호출을 합친다. 예측시장은 CFTC 정식 인가 제도권인 Kalshi 공식 Trade API(`trading-api.kalshi.com`)를 우선 venue로, Polymarket Gamma `public-search` + `outcomePrices`/`bestBid`/`bestAsk`를 보조 venue로 보존해 `prediction_markets_block`과 토픽별 구조 metadata에 내려간다. 각 토픽과 venue의 실제 `fetched_at`을 본문에도 출력해 analyst가 확률의 관측 시각을 직접 읽을 수 있다. Polymarket CLOB 호가 엔드포인트는 CFTC 합의 및 글로벌 도박/파생 규제로 인해 특정 지역 IP에 대해 HTTP 451(Unavailable For Legal Reasons)을 반환하므로 24시간 negative circuit으로 격리하며, 지역 제한 우회 없이 완전 공개된 Gamma 인덱서 API(200 OK) 기반의 Synthetic Midpoint 및 확률을 안전하게 소비한다. ZQ 12개월 기간구조는 `rate_expectations_block`에 분리된다. 두 신호는 국장·미장 뉴스 분석가가 실제 소비하지만 보조 신호라 실패해도 뉴스 그룹이나 번들을 강등하지 않는다. 위 `dataflows/polymarket.py` 도구는 여전히 미바인딩이며, **실제 배선은 context-service 어댑터**라는 구분이 중요하다. 선택 후보 `KXFOMCDISSENTCOUNT`는 analyst 토픽 레지스트리와 분리된 관측 전용 레지스트리에서 ET 16:30의 유동성 원자료만 불변 저장하며, 7개의 유효 운영 관측과 숫자 임계가 확정되기 전에는 analyst 토픽이나 확률 블록으로 노출하지 않는다.

**2026-08-29 현행 교정:** Gamma와 CLOB는 독립 회로이고, Gamma 값은 유한·0~1 및
spread≤0.10인 BBO midpoint → last trade → Yes outcome 순서의 파생값으로 항상
`degraded_price=true`다. Kalshi와의 비교 숫자는 수집 시차≤60초, 동일 bucket,
target-range/EFFR·발표처·반올림·만기 정산 의미, 양방향 호가·양수 유동성을 모두 통과할 때만
`comparison_quality=gamma_derived` 경고와 같은 typed object에 들어간다. CLOB 451 기능은
Gamma 경로로 대체 완료됐고 CLOB 200이나 Gamma 재검증은 제품 완료 조건이 아니다.

#### 2026-08-20 미장 런타임 소스 재편

- Alpha Vantage는 context-service 라이브 경로에서 철거했다. `tradingagents/dataflows/alpha_vantage_*.py`는 업스트림 병합을 위해 남아 있지만 분석가에 바인딩되지 않아 런타임 소스가 아니다
- 회사 개요는 Finnhub `profile2 + metric`, 회사/글로벌 뉴스는 Finnhub `company-news + news`, 브로커 추천·실적 서프라이즈와 내부자·대체데이터도 Finnhub가 담당한다. HTTP 403/429와 정상 빈 결과를 구분한다. 회사 뉴스·metric과 `/news?category=general` 글로벌 뉴스는 900초 메모리 캐시, 저빈도 경로는 1일/7일 원자 파일 캐시를 쓰며 유효 stale 파일은 출처 시각과 stale 표시를 보존한 채 장애 시 사용할 수 있다. `/news`의 다른 category는 general 정책에 묶지 않는다
- 미장 재무 이력의 기준 원장은 SEC `companyfacts`다. 명시한 약 50개 표준계정 후보만 매핑하고 dimension 사실값을 버리며 항등식이 깨진 기간은 비운다. Finnhub `financials-reported`는 구조·회사 라벨·`acceptedDate`·불일치 진단만 제공하고 SEC 값을 덮지 않는다. SEC 호출은 설정된 연락처 포함 선언형 `SEC_API_USER_AGENT`가 없거나 브라우저를 사칭하면 네트워크 전에 거부한다. 전송은 표준 `requests`에 `{company name} {contact email}`·`Accept-Encoding: gzip, deflate`·대상별 `Host`만 명시하고 브라우저 TLS/헤더를 사칭하지 않는다. **(2026-08-28 실측 검증)** SEC 앞단 Akamai WAF는 `@naver.com` 등 특정 국내 무료 이메일 도메인을 봇 필터로 차단(403 `Request Rate Threshold Exceeded` 반환)하므로, `@gmail.com`, `@outlook.com`, `@kakao.com` 또는 자체 도메인 이메일을 지정해야 한다. 모든 SEC HTTP 시작은 프로세스 재기동과 동시 caller가 공유하는 영속 파일 잠금으로 직렬화하며 기본 1.1초 간격을 둔다. 403/429는 최소 24시간(`Retry-After`가 더 길면 그 값), transport/5xx는 5초부터 최대 5분까지 지수 backoff한다. 임의 일일 총량은 없고 운영 간격 1초 미만은 발신 전에 거부한다. ticker-map은 5,000건 이상만 인정하며 companyfacts 3.7MB급 원본은 CIK별 7일 파일 캐시로 중복 다운로드를 막는다. 403/429는 cookie를 제외한 응답 헤더·본문 분류/해시/4KiB bounded excerpt·HTTP 버전·UA 해시를 0640 원장에 남기며 `undeclared automated tool` 같은 구체 사유를 generic rate 제목보다 먼저 분류한다. 실제 SEC HTTP는 context-service 한 곳만 소유하며 TradingAgents의 구 `sec_sources.py` live helper는 전송 전에 명시 오류로 닫힌다. maintenance probe 문맥은 provider thread pool까지 전파되고 drain 실패 시 lease를 발급하지 않는다
- 미장 기술지표 OHLCV는 open-trading-api `/api/markets/overseas/candles/{symbol}`의 캔들스토어에서 받는다
- yfinance는 `us_microstructure.py`의 옵션/기관·펀드 보유/상향하향과 `rates_futures.py`의 CME ZQ 월물에만 의도적으로 남긴다

### 3.2 국장 전용 공식/로컬 데이터 계층

국장만 추가되는 핵심 수집원은 다음과 같다.

- OpenDART
  - 회사 개요
  - 최근 공시 목록
  - 재무제표 상세 line item
  - 최근 정기보고서 본문
  - 내부자/주요주주 활동
  - 주석 우선순위 섹션
- KRX OpenAPI
  - 공식 거래 snapshot
  - 상장 메타데이터
  - 등록된 KRX 서비스 단건 조회
- 한국 로컬 미디어/커뮤니티
  - 네이버 금융 기업뉴스
  - 네이버 종토방
  - ThinkPool 종목토론
  - ThinkPool 이슈/리포트/수급 스냅샷
  - Toss 커뮤니티
  - DCInside·FMKorea·Clien 파서는 호환용으로 남아 있지만 실제 번들에서는 의도적으로 제외
- 한국 정책/거시
  - 한국은행(BOK)
  - 기획재정부(MOFE)
  - 산업통상자원부(MOTIE)
  - ECOS 주요 통계

핵심 구현 파일:

- `dataflows/opendart.py`
- `dataflows/krx_openapi.py`
- `dataflows/korea_sources.py`

### 3.3 미장 전용 공식/커뮤니티 데이터 계층

미장만 추가되는 핵심 수집원은 다음과 같다.

- SEC EDGAR / SEC XBRL
  - 최신 `10-K/10-Q/8-K` 본문
  - `10-K/10-Q` note section
  - `companyfacts` 기반 공식 재무 line item
- 소셜/투자자 커뮤니티
  - StockTwits 심볼 스트림
  - Reddit 금융 서브레딧 검색

핵심 구현 파일:

- `dataflows/sec_sources.py`
- `dataflows/stocktwits.py`
- `dataflows/reddit.py`

## 4. 분석가별 실제 사용 비교

### 4.1 Market Analyst

주 구현 파일:

- `agents/analysts/market_analyst.py`
- `agents/utils/core_stock_tools.py`

공통으로 가져오는 데이터:

- 일봉 가격 데이터
- 기술적 지표
- 옵션 체인 분석
- 실시간 quote / orderbook
- 기관/브로커 흐름
- 공매도/숏 데이터
- market microstructure overview

국장 추가 수집:

- `get_market_snapshot_krx()`
  - KRX 공식 종가, 거래대금, 시총 등 일별 스냅샷
- `context-service` market bundle의 `short_loan_summary`
  - LS `t1927` 선택 종목 공매도 일별 추이
  - LS `t1941` 선택 종목 대차 일별 추이
  - 별도 전종목 fan-out/ranking은 없음
- `context-service` market bundle의 `derivatives_summary`
  - KRX `eqsfu_stk_bydd_trd`
  - KRX `eqkfu_ksq_bydd_trd`
  - KRX `eqsop_bydd_trd`
  - KRX `eqkop_bydd_trd`
- `context-service` market bundle의 `market_microstructure`
  - LS `t9943` 국내선물 master
  - LS `t2111/t2112/t2424` 현재가·호가·미결제

미장 추가 수집:

- `context-service` market bundle의 `market_microstructure`
  - 사내 LS GSC/GSH Redis의 QQQ/SPY 등락률(방향·모멘텀 전용, 절대가격·volume·VWAP 없음)
  - 기준점은 `16:00 ET Regular Market Close`; ET deadzone·주말·하루 전체 휴장 stale 경고
  - LS `o3101/o3105/o3106`은 별도 observer 진단에만 남고 분석 bundle은 소비하지 않음
  - CFTC TFF Futures Only 표준 E-mini 주간 포지션(`NQ=209742`, `ES=13874A`)

의미:

- 미장과 국장 모두 차트/호가/옵션/수급 성격 데이터는 가져오지만
- 국장은 여기에 KRX 공식 snapshot과 LS 선택종목 공매도·대차, LS 국내선물옵션, KRX stock futures/options 일별 snapshot이 한 층 더 들어간다
- 미장은 QQQ/SPY 방향 프록시와 CFTC 주간 포지션을 같은 bundle 체인으로 받는다. QQQ/SPY가 없으면 가격 블록을 사유와 함께 비우며 KIS 선물이나 다른 가격 소스로 폴백하지 않는다. Nasdaq Trader listing은 별도 master parity 단계이며 분석 bundle의 시세 폴백이 아니다
- CFTC 주간 포지션의 `as_of_date`는 보고 기준일이고 fetch 시각과 다르다. 일반 bundle은 cache/stale만 읽으며, 외부 갱신은 NQ/ES·명시 확인·`isolated_probe:` origin을 요구하는 운영 라우트에서만 허용되고 sent/skipped 원장에 기록된다. 한 공식 파일에서 exact NQ·ES를 함께 원자 갱신하며, 구 회차 200은 30분 간격·release당 12회, transport/5xx/불완전 payload는 별도 3회 backoff, 429는 `Retry-After`, 403은 고정 24시간을 만들지 않는 `source_blocked`로 영속 관리한다. 실패 때는 기존 cache와 `stale_fallback`을 사용하고 raw 포지션과 분모가 명시된 net/gross/OI 비율을 함께 전달한다
- 데스크용 보강 데이터는 TradingAgents bundle과 별도 경계다. 국내 hero는 LS `t1102+t3320+t1926`, 국내선물 다종목 현재가는 `t8434`, 미장 hero 상세는 `g3101`을 쓰며 누락을 KIS로 채우지 않고 partial/unavailable로 표시한다

### 4.2 News Analyst

주 구현 파일:

- `agents/analysts/news_analyst.py`
- `agents/utils/news_data_tools.py`

공통으로 가져오는 데이터:

- 종목 뉴스
- 글로벌/매크로 뉴스

국장 추가 수집:

- OpenDART 공시 목록
- 네이버 금융 기업뉴스
- 한국 정책 feed
- OpenDART 내부자/주요주주 활동

미장 쪽 특징:

- 종목 뉴스와 글로벌 뉴스는 공용 vendor 계층으로 가져오지만
- 국장처럼 정부 부처/중앙은행 피드를 별도로 더하지는 않는다

의미:

- 뉴스 analyst는 국장에서 훨씬 풍부한 “정책/공시/로컬 미디어” 조합을 본다
- 미장은 상대적으로 공용 뉴스 공급자 의존도가 높다

### 4.3 Fundamentals Analyst

주 구현 파일:

- `agents/analysts/fundamentals_analyst.py`
- `agents/utils/fundamental_data_tools.py`

공통으로 가져오는 데이터:

- 기본 펀더멘털 요약
- balance sheet / cashflow / income statement 표형 데이터
- filing body
- note sections
- broker reports
- fundamental deep-dive bundle

국장 추가 수집:

- OpenDART 회사 개요
- KRX 상장 메타데이터
- OpenDART 재무제표 상세
- OpenDART 최근 정기보고서 본문

미장 추가 수집:

- SEC `companyfacts` 기반 공식 재무제표 상세·다기간 표형 이력
- Finnhub 내부자 거래·심리, 로비·정부계약·특허·H-1B·FDA, 추천 추이·실적 서프라이즈

의미:

- 국장은 기존 DART 표형 경로를 유지하고, 미장은 SEC companyfacts를 표형 이력의 기준 원장으로 쓴다
- 미장 SEC 표형 이력은 `financials` scope/group에서만 생성한다. `market`·news·다른 panel
  요청은 범위를 넓혀 SEC를 암묵 호출하지 않는다
- 하지만 공식 원문/line item은 국장=OpenDART, 미장=SEC XBRL로 각자 따로 보강한다
- 국장은 회사 개요와 상장 메타데이터까지 더 풍부하다
- 미장은 SEC 본문/주석과 Finnhub 내부자·대체데이터·브로커 맥락의 조합이 강하다. 미장 earnings-call 블록은 제거했다

### 4.4 Sentiment Analyst

주 구현 파일:

- `agents/analysts/sentiment_analyst.py`

공통으로 가져오는 데이터:

- 기본 종목 뉴스

미장 추가 수집:

- StockTwits
- Reddit

국장 추가 수집:

- 네이버 금융 기업뉴스
- 네이버 종토방
- ThinkPool 종목토론
- ThinkPool 이슈/리포트/수급 스냅샷
- Toss 커뮤니티
- OpenDART 공시 목록
- Reddit fallback

의미:

- 미장은 “소셜 투자자 담론” 중심이다
- 국장은 “게시판 + 앱 커뮤니티 + 공시”를 함께 본다
- 국장 sentiment 입력원이 훨씬 많고 로컬 투자자 체감과 가깝다

## 5. 범주별 상세 비교

### 5.1 가격/기술 지표

공통:

- `get_stock_data()`
- `get_stockstats_indicator()`
- `get_stock_stats_indicators_window()`

구현:

- `yfinance` OHLCV (`pyproject.toml` 기준 `yfinance>=1.4.1`)
- `stockstats` 기반 SMA/EMA/MACD/RSI/Bollinger/ATR/VWMA/MFI 계산

특징:

- 시장별 계산식 차이는 거의 없고, 원천 OHLCV를 공용 벤더에서 받는다
- 따라서 가격/기술지표는 미장/국장 간 차이가 가장 적은 층이다

#### 심볼 정규화(`dataflows/symbol_utils.py`)

가격 경로에 들어가기 전 `normalize_symbol()`이 사용자/브로커 심볼을 Yahoo 규칙으로 바꾼다. 해석 순서는 “별칭표 → 크립토 규칙 → FX 규칙 → 대문자 그대로”이고, 순수 문자열 처리라 네트워크 호출이 없다.

- 별칭표: 귀금속(`XAUUSD`/`GOLD`→`GC=F`, `XAGUSD`/`SILVER`→`SI=F`, `XPTUSD`→`PL=F`, `XPDUSD`→`PA=F`), 에너지(`USOIL`/`WTI`→`CL=F`, `UKOIL`/`BRENT`→`BZ=F`, `NATGAS`→`NG=F`, `COPPER`→`HG=F`), 지수 CFD(`SPX500`/`US500`→`^GSPC`, `NAS100`/`US100`→`^NDX`, `US30`→`^DJI`, `GER40`→`^GDAXI`, `UK100`→`^FTSE`, `JP225`→`^N225`, `FRA40`→`^FCHI`, `EU50`→`^STOXX50E`, `HK50`→`^HSI`)
- 크립토: `BTC`/`ETH`/`SOL`/`XRP` 등 등록된 base가 `USD`/`USDT`/`USDC`로 호가되면 모두 `<BASE>-USD`로 모은다
- FX: 여섯 글자가 두 개의 ISO 통화코드면 `PAIR=X`
- 브로커 CFD 접미 `+`는 매칭 전에 떼어낸다

**국장 티커는 이 표에 걸리지 않는다.** `005930.KS` 같은 값은 별칭도 아니고, 크립토 base도 아니며, 여섯 글자 FX 규칙도 통과하지 않으므로(`005`는 통화코드가 아니다) 대문자화 외에는 그대로 지나간다. 6자리 숫자 코드도 마찬가지다.

호출 지점은 `dataflows/y_finance.py`, `dataflows/stockstats_utils.py`의 `load_ohlcv()`, `dataflows/yfinance_news.py`, `cli/utils.py`의 `normalize_ticker_symbol()`, `graph/trading_graph.py`, `agents/utils/agent_utils.py`(종목 신원 해석)이다.

정규화 경로가 하나로 모이지 않은 지점 두 곳은 운영상 기억해 둘 값이 있다.

- web 런타임의 `tradingagents/tickers.py::normalize_ticker_symbol()`은 아직 `strip().upper()`만 한다. 즉 CLI와 web은 정규화 강도가 다르다(국장 티커에는 양쪽 모두 no-op이라 차이가 드러나지 않는다)
- `dataflows/advanced_market_data.py`는 옵션 체인, 미장 기관/브로커 수급, 숏 인터레스트 경로에서 `yf.Ticker(ticker.upper())`로 직접 호출한다. 여기는 `normalize_symbol()`을 거치지 않는다

#### yfinance 1.4.1 상향에 따른 동작 변화

- **end date 포함**: `yfinance`의 `end`는 배타적이라 요청한 마지막 날 행이 빠졌다. `get_YFin_data_online()`과 `load_ohlcv()`는 `end`를 하루 더해 요청해 요청 구간이 실제로 닫힌 구간이 되게 한다
- **무데이터 시 예외**: 빈 프레임이면 프로즈 대신 `NoMarketDataError(symbol, canonical, detail)`을 던진다. 라우터가 이를 `NO_DATA_AVAILABLE:` 센티넬로 바꿔주므로 에이전트가 값을 지어낼 여지가 줄어든다
- **stale 프레임 거부**: `stockstats_utils._assert_ohlcv_not_stale()`이 최신 행 날짜와 요청일의 간격을 보고 `MAX_OHLCV_STALE_DAYS = 10`을 넘으면 `NoMarketDataError`를 던진다. 기준은 거래일이 아니라 **달력일**이므로, 국장 장기 연휴 구간에서는 이 경계에 가까워질 수 있다는 점을 감안해야 한다
- `load_ohlcv()`는 5년치를 심볼별로 캐시하고 `curr_date` 이후 행을 잘라 룩어헤드를 막는다. 당일 분석이면 캐시가 5분보다 오래됐을 때 갱신하고, 갱신이 빈 응답으로 돌아오면 마지막 정상 캐시를 계속 쓴다(포크 고유 동작)

국장 전용 수집 모듈(`korea_sources*.py`, `opendart.py`, `krx_openapi.py`)은 `yfinance`를 전혀 import하지 않는다. 즉 위 변화는 국장에서도 **공용 가격/지표 계층을 탈 때만** 적용된다.

#### 수치 검증 스냅샷(`dataflows/market_data_validator.py`)

LLM이 볼린저 밴드 값이나 “과거에 검증된 지지선 반등” 같은 숫자를 지어내는 문제를 막으려고, 결정론적(LLM 미개입) 스냅샷을 만든다.

- `load_ohlcv()`로 받은 뒤 `Date <= curr_date` 필터를 방어적으로 한 번 더 적용한다
- 지표는 매 런 같은 모양이 되도록 11종으로 고정한다: `close_10_ema`, `close_50_sma`, `close_200_sma`, `rsi`, `boll`, `boll_ub`, `boll_lb`, `macd`, `macds`, `macdh`, `atr`
- 출력은 “최신 확정 OHLCV 행 표 + 지표 표 + 최근 종가 표(최대 30행)”이고, 마지막에 “이 스냅샷을 exact 수치의 source of truth로 쓰고, 다른 도구 출력과 어긋나면 조정값을 만들지 말고 불일치를 보고하라”는 지시가 붙는다
- 지표 하나가 실패해도 `N/A (ExceptionName)`으로 채우고 스냅샷 전체는 살린다

국장에서 볼 때 주의점:

- 포매터가 float를 소수 2자리로 고정하므로 원 단위 정수 가격이 `71300.00` 형태로 렌더된다. 실제 호가 단위와 무관한 소수부이니 그대로 인용하지 않는 편이 좋다
- 스냅샷에 통화 필드가 없다. 미장(USD)과 국장(KRW) 출력이 형식상 구분되지 않으므로, 여러 시장 리포트를 나란히 볼 때는 티커로 통화를 판단해야 한다
- 이 스냅샷을 노출하는 `agents/utils/market_data_validation_tools.py::get_verified_market_snapshot`는 아직 어떤 애널리스트에도 바인딩되지 않는다(bundle-only 그래프라 live tool 미사용)

### 5.2 공식 재무제표와 공시

미장:

- `SEC_API_USER_AGENT` 기반 SEC EDGAR 접근
- `get_latest_sec_filing_body()`
- `get_latest_sec_10k_10q_note_sections()`
- `get_financial_statement_details_sec()`

국장:

- `OPENDART_API_KEY` 기반 OpenDART 접근
- `get_recent_disclosures_dart()`
- `get_financial_statement_details_dart()`
- `get_recent_periodic_report_body_dart()`
- `get_prioritized_note_sections_dart()`
- `get_normalized_insider_activity_dart()`

핵심 차이:

- 미장은 SEC filing narrative와 XBRL line item이 중심
- 국장은 공시 목록, 정기보고서 본문, 내부자 활동까지 한 공급자에서 더 촘촘히 본다

### 5.3 거래소/시장 메타데이터

국장:

- `KRX_OPENAPI_KEY`
- `get_market_snapshot_krx()`
- `get_listing_info_krx()`
- `list_supported_krx_services()`
- `get_krx_service_data()`

미장:

- 프로젝트 안에 동일 급의 “공식 미국 거래소 snapshot/listing metadata” 계층은 현재 없다

핵심 차이:

- 국장은 공식 거래소 데이터 편입이 강함
- 미장은 SEC와 외부 시장 데이터 브리지 중심

### 5.4 뉴스/매크로

공통:

- 종목 뉴스는 `yfinance` 또는 configured vendor

미장:

- 글로벌 뉴스도 `yfinance.Search` 기반
- 쿼리는 `default_config.py`의 미국장용 글로벌 뉴스 키워드 사용

국장:

- 글로벌 뉴스는 Google News RSS 한국어/한국 지역 설정 사용
- 한국 정책 feed가 추가됨
- 네이버 금융 기업뉴스가 추가됨

핵심 차이:

- 미장은 글로벌 투자자 관점 macro/news
- 국장은 여기에 국내 정책/금융당국/언론 맥락이 중첩된다

### 5.5 커뮤니티/소셜 감성

미장:

- StockTwits
- Reddit

국장:

- 네이버 종토방
- ThinkPool 종목토론
- ThinkPool 이슈/리포트 스냅샷
- Toss (2026-07-28부터 분석 번들에서도 수집. 이전에는 `bundle` 스코프가 `toss_defer_*`로 생략해 감성 분석가가 "수집 지연"만 받고 소스 하나를 통째로 잃고 있었다. 공개 API 경로는 단독 실측 0.09~0.17초라 생략할 이유가 없었고, 실제로 비싼 건 수집이 아니라 표시용 토픽 라벨을 얻는 yfinance `.info` 조회(0.4~1.2초)여서 그쪽만 `toss_resolve_company_query=False`로 끈다. 번들은 다른 15개 태스크와 경합하므로 상한 4초 안에서 게시물 1~3건을 받고, 초과하면 받은 만큼만 싣는다)
- 필요 시 Reddit fallback

핵심 차이:

- 국장은 리테일 투자자 게시판 밀도가 높고, ThinkPool 이슈/리포트 같은 반정형 로컬 신호까지 함께 본다
- 미장은 API/웹 fetch 안정성 측면에서 StockTwits/Reddit 의존도가 높다

Reddit(`dataflows/reddit.py`) 수집 방식이 바뀐 점:

- 기본 경로가 공개 Atom 검색 피드(`https://www.reddit.com/r/{sub}/search.rss`)다. 더 풍부한 JSON 검색 엔드포인트(`_fetch_subreddit_json`)는 코드에 남아 있지만 기본 경로에서는 호출하지 않는다(WAF가 막고, 실패 재시도가 per-IP 한도를 소진해 RSS까지 429를 유발했다)
- **RSS에는 score와 댓글 수가 없다.** 해당 필드는 `None`으로 두고 포스트에 `source="rss"` 태그를 붙이며, 리포트 헤더에 `(via RSS feed; scores/comments unavailable)`가 명시된다. 감성 강도를 upvote 수로 가중하던 해석은 이제 성립하지 않는다
- 429를 받으면 `Retry-After` 헤더(최대 30초)를 존중해 한 번 백오프한 뒤 재시도한다. 서브레딧 간 요청도 `inter_request_delay`로 페이싱한다

StockTwits(`dataflows/stocktwits.py`):

- 크립토는 StockTwits 표기인 `<BASE>.X`로 조회한다(`BTC-USD`는 404라 `BTC.X`로 변환). base 판정은 `symbol_utils.crypto_base()`를 공유하고, 그 외 심볼은 대문자화만 해서 통과시킨다
- 전송은 Cloudflare 챌린지를 우회하기 위해 `curl_cffi`를 먼저 쓰고 실패 시 표준 라이브러리 `urllib`로 폴백하는 2단 구조다(이 폴백은 포크 고유 동작)
- `OSError` / `http.client.HTTPException` / `json.JSONDecodeError`를 함께 잡아, 응답이 끊기는 전송 오류에서도 감성 수집만 비고 런 전체는 살아남는다

#### 국장 커뮤니티 3곳 제외 계약 (2026-08-24)

`korea_sources_community.py`에는 DCInside·FMKorea·Clien 파서가 호환용으로 남아 있지만,
세 함수 패밀리는 production `context-service`의 `kr_task_registry.py`에 등록돼 있지 않고
TradingAgents 런타임 호출자도 없다. **현재 국장 번들의 커뮤니티 정본은 종목 단위로
조회되는 네이버 종토방·ThinkPool·Toss 세 곳**이다. 아래는 삭제 누락이 아니라 의도적
제외이며, 기존 사용자 결정을 문서로 고정한 것이다.

- **제품 적합성**: 세 제외 소스는 광역 게시판을 제목·본문 문자열로 종목에 매칭한다.
  동명 회사·짧은 종목명·은어에서 오탐을 피할 공급자 종목 ID가 없고, 익명 범용 게시판을
  더 보탠다고 공시·시세의 신뢰도가 올라가지 않는다. 반면 현행 세 소스는 종목 페이지나
  종목코드를 출발점으로 하며 패널에 출처와 원문 링크를 유지한다.
- **권리·운영 경계**: 저장소에는 세 사이트의 공식 API 계약·콘텐츠 재사용 허락·제휴
  증거가 없다. 특히 [DCInside 현행 이용약관](https://sign.dcinside.com/join/agree)은
  제16조에서 robots.txt 허용 범위 밖 크롤링과 사전 합의 없는 AI 학습 이용을 금지한다.
  2026-08-24 재확인에서 FMKorea robots 요청은 429, Clien robots/약관 열람은 robots
  정책으로 거절됐다. 이 관측은 사이트별 법률 결론이 아니라, 허용 범위를 추측해
  production 수집기를 켜지 않는 운영 근거다.
- **신뢰성·안전**: 익명 게시물은 수정·삭제되고 작성자·이해관계·사실성을 검증할 수
  없다. 본문 900자 복제는 링크만 제공하는 것보다 저작권·개인정보·명예훼손 노출도도
  크다. 따라서 분석 입력에 자동 편입하지 않고, 현재의 종목 전용 소스도 투자 판단의
  사실 근거가 아니라 낮은 신뢰도의 분위기 신호로만 취급한다.

재활성화하려면 (1) 공식 API/robots 허용 또는 서면 제휴, (2) 공급자 종목 ID 기반 매칭,
(3) permalink·수집시각·삭제 대응 provenance, (4) 최소 인용·개인정보 제거 정책,
(5) 오탐률과 추가 신호가치를 재현한 평가를 모두 갖춰 별도 결정한다. 파서가 존재한다는
사실만으로 이 게이트가 열리지는 않는다.

**실제 런타임 경로는 context-service 쪽이다.** 애널리스트 4종이 live tool을 바인딩하지 않으므로 위 두 모듈은 CLI/직접 호출 경로에서만 쓰이고, 리포트에 실리는 소셜 블록은 `apps/context-service/service/providers/adapters/{us_reddit,us_stocktwits}.py`가 만든다. 이 둘은 tradingagents 어댑터를 복사해 포크한 별개 파일이라 위 변경을 **2026-07-27에 함께 미러링**했다(`us_symbols.py`에 `crypto_base`를 복제해 공유). 한쪽만 고치면 리포트 품질은 그대로이므로, 이후 어느 쪽을 바꾸든 양쪽을 같이 갱신해야 한다.

미러링 시 측정된 제약(2026-07-27, 운영 호스트):

- 미러링 **전**에는 context-service의 Reddit이 사실상 죽어 있었다. `api.reddit.com` 1차와 `www.reddit.com/search.json` 폴백이 3개 서브레딧 모두 `403 Blocked`라, sentiment 프롬프트에는 `<no Reddit posts found ...>` 플레이스홀더만 들어가고 있었다. RSS 전환 후 실제 포스트가 들어온다
- 다만 Reddit 공개 RSS 검색은 **IP당 창 예산** 방식이다. 충분히 쉰 뒤 단발 요청은 200이지만 한 번들 빌드에서 3개 서브레딧을 치면 2·3번째가 429이고, 요청 간격을 2s/5s/10s로 늘려도 결과가 같으며 `Retry-After` 헤더도 오지 않는다. 즉 커버리지는 부분적일 수 있고, 막힌 서브레딧은 각자 플레이스홀더 줄로 degrade한다. 근본 해결(OAuth app-only 토큰 등)은 `docs/backlog.md`의 "TradingAgents 0.3.1 후속" F1a에 등록돼 있다
- StockTwits 크립토는 미러링 전 `BTC-USD`로 조회해 404였고, `<BASE>.X` 매핑 후 정상 수집된다

### 5.6 실시간/마이크로스트럭처

공통 도구:

- `get_realtime_quote_orderbook()`
- `get_institutional_broker_flow()`
- `get_short_interest_data()`
- `get_market_microstructure_overview()`
- `get_options_chain_analysis()`

특징:

- 둘 다 `advanced_market_data.py`에서 open-trading-api 브리지를 활용한다
- 국장은 국내 호가와 수급 쪽 세부값이 상대적으로 더 촘촘하다
- 국장은 `context-service`가 LS 공매도·대차, LS 국내선물옵션, KRX 파생 일별 snapshot까지 묶어 `TradingAgents market bundle`로 내려준다
- 미장은 옵션/숏/커뮤니티에 사내 QQQ/SPY 방향 프록시와 CFTC 주간 포지션이 broad-market derivatives context를 보강한다

### 5.6.1 애널리스트 번들과 데스크 카드는 market 블록 조합이 다르다 (2026-07-28)

`get_market_microstructure_overview()`는 6개 하위 블록(10단계 호가창 / 옵션체인 / LS 선물옵션·CFTC / KRX 파생 스냅샷 / 기관·브로커 수급 / 공매도)을 하나로 이어 붙인다. 예전에는 이 병합 문자열을 `microstructure_block` · `orderbook_summary` · `derivatives_summary` **세 키에 그대로** 담아서, 시장 분석가 프롬프트에 같은 5KB 블록이 세 번 실렸다.

지금은 소비처별로 나눈다:

- **데스크 카드(`market_summary_cards`)**: 예전 그대로 병합 블록 사용 — 호가창 포함. UI에서는 실시간으로 보는 값이라 의미가 있다.
- **애널리스트 번들(`analyst_blocks.market`)**: 섹션 단위로 재조립한다.
  - `orderbook_summary` **키 자체를 내리지 않는다.** 분석 런은 수십 분이 걸려 결정 시점에는 이미 낡은 스냅샷이고, 장 시작 전에 실행하면 전 레벨이 0으로 와서 분석가가 "데이터 부재"로 신뢰도만 깎았다.
  - `microstructure_block` = 호가창·파생 제외(기관/브로커 수급 + 공매도)
  - `derivatives_summary` = 옵션체인 + 선물옵션 보드 + KRX 파생 스냅샷
  - 분해는 `kr_microstructure.split_microstructure_sections()` / `select_microstructure_sections()`가 담당하고, 헤딩 상수는 블록을 생성하는 같은 모듈이 소유한다. 헤딩 없는 오류 플레이스홀더(`<orderbook unavailable: ...>`)는 버리지 않고 보존한다.

### 5.7 US→KR 매크로 링키지 (국장 전용, 2026-07-27 추가)

국장이 미국 매크로에서 자유로울 수 없으므로, **미국 매크로와 국장 지표를 같은 날짜축에 정렬하고 상관·베타·민감도까지 코드로 계산해** 뉴스 분석가에게 넘긴다. LLM에게 표를 눈대중으로 읽히지 않는 것이 설계 목적이다.

- 구현: `context-service/service/providers/adapters/us_macro_fred.py`(FRED 시계열 페처, `tradingagents/dataflows/fred.py`의 쌍둥이 — 한쪽이 바뀌면 양쪽 갱신) + `.../kr_macro_linkage.py`(정렬·통계·렌더)
- 배선: KR 태스크 `us_macro_linkage`(news 그룹) → 번들 키 `analyst_blocks.news.us_macro_linkage_block` → `news_analyst` KR 분기 전용 섹션. `macro_catalysts`에는 합치지 않는다(합치면 같은 표가 프롬프트에 두 번 실린다)

| 계열 | 소스 | 비고 |
|---|---|---|
| UST10Y, DXY, VIX, 2s10s, 정책금리, CPI/core PCE | FRED | `FRED_API_KEY` 필요. `observation_end`를 기준일로 고정해 룩어헤드 차단 |
| KOSPI, KOSDAQ | yfinance `^KS11` / `^KQ11` | KRX OpenAPI `kospi_dd_trd`는 `basDd`로 하루씩만 조회돼 1년치에 250요청이 필요하므로 쓰지 않는다 |
| USDKRW | BOK ECOS `StatisticSearch` `731Y001` / `0000001` | 원/미국달러(매매기준율), 일별 |
| 국고채 10년 | BOK ECOS `817Y002` / `010210000` | 3년물은 `010200000` |

계산·표기 규칙:

- 정렬은 **국장 거래일 축**. 미국 변수는 **1거래일 시차**를 준다 — 국장 t일 세션(15:30 KST)은 t일 미국 세션(t+1일 05:00 KST 마감)을 알 수 없으므로 동시점 정렬은 전달 경로를 거꾸로 세운다
- 상관/베타는 **일별 시리즈만** 사용한다. 월별(CPI·core PCE·정책금리)을 일별 축에 채우면 대부분의 날이 변화 0이라 상관은 0으로 눌리고 베타가 발산하므로, 월별은 수준·YoY 참고로만 싣는다
- 표본 `n < 20`이면 숫자를 내지 않고 '표본 부족'으로 표기. 롤링 창 자체가 20 미만이면 롤링 범위도 함께 숨긴다
- 금리 베타는 **+1.00%p(=100bp)** 기준이라 하루 10bp로 환산하려면 10으로 나눈다
- 발표 지연 시리즈(예: FRED `DTWEXBGS` 달러지수는 약 7일 지연)는 헤더에 "최신 관측 지연"으로 명시해 표의 직전값 채움을 '횡보'로 오독하지 않게 한다
- 소스 하나가 죽어도 나머지로 진행하고, 전부 실패하면 `<US-KR macro linkage unavailable: ...>` 한 줄로 degrade한다
- **종목 무관(market-wide)** 블록이라 같은 (기준일, 창) 이면 TTL 메모로 재사용한다. 없으면 종목마다 외부 10요청이 반복돼 유니버스 스캔에서 레이트리밋에 걸린다

## 6. 환경변수 비교

공통적으로 자주 중요한 값:

- `OPEN_TRADING_API_BASE_URL`
- LLM API 키들
- 기본 vendor 설정값

미장 쪽에서 특히 중요한 값:

- `SEC_API_USER_AGENT`
- `FINNHUB_API_KEY` — 회사 개요·뉴스·추천/실적·내부자·대체데이터와 SEC 보조 대조에 사용
- `FRED_API_KEY` 선택사항 — 미국 매크로 시계열. 없으면 `macro_data` 벤더가 “미구성”으로 처리되어 조용히 건너뛴다

`ALPHA_VANTAGE_API_KEY`는 2026-08-20 재편에서 배포 `.env`와 context-service
라이브 경로에서 제거했다. 업스트림 병합을 위해 보존한 미바인딩 direct dataflow
모듈만 이 이름을 알고 있으며, 현재 번들 실행에는 필요하지 않다.

국장 쪽에서 특히 중요한 값:

- `OPENDART_API_KEY`
- `KRX_OPENAPI_KEY`
- `BOK_ECOS_API_KEY`
- `FRED_API_KEY` **필수(국장 매크로 링키지용)** — context-service `us_macro_linkage` 태스크가 이 키로 미국 매크로 시계열을 받아 KOSPI/KOSDAQ·USDKRW와 정렬한다. 없으면 링키지 블록이 해당 시리즈를 '누락'으로 표기하고 degrade한다

키가 필요 없는 값:

- Kalshi 공식 Trade API와 Polymarket 공개 Gamma/CLOB API는 별도 키가 없다

의미:

- 국장은 공식/정책 데이터가 늘수록 키 의존성도 늘어난다
- 미장은 핵심 공식 공시만 보면 `SEC_API_USER_AGENT`만으로도 상당 부분 동작한다
- 매크로/예측시장 키는 `OPTIONAL_CATEGORIES`로 분류되어 있어, 빠져 있어도 분석 런 자체는 실패하지 않는다

## 7. 비대칭과 운영상 해석

현재 구조에서 눈에 띄는 비대칭은 다음과 같다.

1. 국장은 로컬 데이터 종류가 훨씬 많다.
   - 공시
   - 거래소 메타데이터
   - 정책 feed
   - 여러 커뮤니티

2. 미장은 공식 내러티브 공시 품질이 강하다.
   - SEC filing body
   - SEC note sections
   - SEC XBRL line items

3. 국장은 “국내 리테일 심리 + 정책 + 공시”를 함께 읽도록 설계되어 있다.

4. 미장은 “공식 공시 + 글로벌 뉴스 + 공개 투자자 커뮤니티” 조합에 가깝다.

5. 거래소 공식 데이터 편입은 국장이 더 강하다.
   - KRX 전용 도구가 있음
   - 같은 급의 미국 거래소 공식 메타데이터 계층은 현재 없음

## 8. 실무적으로 보면 어떤 차이가 나는가

같은 종목 분석 그래프를 돌려도, 실제 프롬프트 컨텍스트는 아래처럼 달라진다.

### 미장 분석 시

- 가격/지표
- 기본 뉴스
- 글로벌 macro 뉴스
- SEC 공식 공시 본문과 note
- SEC XBRL 재무 line item
- StockTwits / Reddit 반응
- 옵션/숏/실시간 호가 맥락
- 사내 LS GSC/GSH Redis의 QQQ/SPY 등락률 전용 프록시와 CFTC NQ/ES 주간 포지션

### 국장 분석 시

- 가격/지표
- 기본 뉴스
- 네이버 금융 기업뉴스
- OpenDART 공시/정기보고서/재무 상세/내부자 활동
- KRX 공식 snapshot 및 listing metadata
- 한국 정책/거시 feed
- 네이버 종토방, ThinkPool 종목토론/이슈/리포트, Toss 반응
- 실시간 호가/수급/마이크로스트럭처
- LS 국내선물옵션(`t9943/t2111/t2112/t2424`)
- KRX stock futures/options 일별 snapshot

즉 국장은 “국내 로컬 정보망”이 강하고, 미장은 “공식 공시와 글로벌 투자자 담론”이 강하다.

## 9. 코드 추적 포인트

비교를 다시 추적할 때 먼저 보면 좋은 파일:

- 시장 판별: `tradingagents/dataflows/market_profile.py`
- 기본 설정: `tradingagents/default_config.py`
- 공용 라우팅: `tradingagents/dataflows/interface.py`
- 벤더 오류 계층: `tradingagents/dataflows/errors.py`
- 심볼 정규화: `tradingagents/dataflows/symbol_utils.py`, `cli/utils.py`, `tradingagents/tickers.py`
- 수치 검증 스냅샷: `tradingagents/dataflows/market_data_validator.py`
- 공용 매크로/예측시장: `tradingagents/dataflows/fred.py`, `tradingagents/dataflows/polymarket.py`
- 공용 시장 데이터: `tradingagents/dataflows/advanced_market_data.py`
- 국장 로컬 데이터: `tradingagents/dataflows/korea_sources.py`
- 국장 공식 공시: `tradingagents/dataflows/opendart.py`
- 국장 거래소 데이터: `tradingagents/dataflows/krx_openapi.py`
- 미장 공식 공시: `tradingagents/dataflows/sec_sources.py`
- 미장 커뮤니티: `tradingagents/dataflows/stocktwits.py`, `tradingagents/dataflows/reddit.py`
- 분석가 소비 지점:
  - `agents/analysts/market_analyst.py`
  - `agents/analysts/news_analyst.py`
  - `agents/analysts/fundamentals_analyst.py`
  - `agents/analysts/sentiment_analyst.py`

## 10. 결론

TradingAgents는 “미장용 프로젝트에 국장 지원을 덧붙인 수준”을 이미 넘어섰다. 현재 코드 기준으로는:

- 공용 가격/기술/기초 펀더멘털 계층은 시장 공통
- 미장은 SEC와 글로벌 투자자 커뮤니티 중심
- 국장은 OpenDART, KRX, 네이버/커뮤니티, 정책 피드까지 포함한 로컬 정보망 중심

따라서 미장과 국장은 같은 그래프를 타더라도, 실제 입력 컨텍스트의 성격과 깊이가 상당히 다르다. 운영 관점에서는 이 차이를 이해하고, 특정 분석 결과가 어느 시장의 어떤 정보층에 더 많이 의존했는지 함께 보는 편이 안전하다.

추가로 2026-08-26 기준 현재 구현에서는 양 시장 모두 `context-service -> StockInfoHub -> TradingAgents market bundle` 체인으로 파생 맥락이 직접 주입된다. 국장은 `LS t1927/t1941 / t2111/t2112/t2424 / KRX 파생 일별 snapshot`, 미장은 `LS o3101/o3105/o3106 + CFTC TFF Futures Only`를 사용하며 어느 쪽도 KIS 시장데이터로 자동 폴백하지 않는다.

2026-07-27 업스트림 `v0.3.1` 병합(`0.3.1+kr`)으로 소스 계층에 더해진 변화는 다음과 같이 요약된다.

- 공용 벤더 카테고리가 둘 늘었다: `macro_data`(FRED), `prediction_markets`(direct tool은 Polymarket). live tool 경로는 bundle-only 구조라 미노출이지만, context-service가 **FRED를 국장 linkage/미장 regime에, Kalshi 우선·Polymarket 보조 예측시장과 ZQ를 양 시장의 별도 뉴스 슬롯에 배선했다**(2026-08-20)
- 심볼 정규화(`symbol_utils.py`)와 벤더 오류 계층(`errors.py`)이 생겨, 데이터 미가용이 프로즈가 아니라 `NO_DATA_AVAILABLE` / `DATA_UNAVAILABLE` 센티넬로 일관되게 내려온다. 국장 티커는 정규화 대상이 아니라 이 층에서 실질 변화가 없다
- 가격 층은 `yfinance>=1.4.1` 기준으로 end date 포함·stale 프레임 거부·무데이터 예외가 추가됐다. 국장 전용 수집기는 `yfinance`를 쓰지 않으므로 공용 가격 경로에서만 영향을 받는다
- 소셜 층은 Reddit이 RSS 우선으로 바뀌며 score/댓글 수가 사라졌고, StockTwits는 크립토 `<BASE>.X` 조회와 전송 오류 포착이 추가됐다. 국장 커뮤니티(네이버/ThinkPool/Toss) 경로는 그대로다
