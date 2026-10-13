# Finnhub API 명세 — 무료/유료 구분 (2026-08-19 수집)

> **근거는 추측이 아니라 공식 스펙 파일이다.** 문서 페이지(`finnhub.io/docs/api/introduction`)는
> SPA 라 HTML 에 본문이 없어 사람 눈으로 훑을 수 없다. 대신 그 페이지가 싣는
> **`https://finnhub.io/static/swagger.json`**(Swagger 2.0 · 588KB · 116 경로)을 받아 그대로 읽었다.
> 무료/유료 판정은 내 해석이 아니라 **스펙의 `premium` 필드 유무**다.
>
> **교차 검증**: 공식 Go 클라이언트(`~/projects/mytradingdesk-refer/finnhub-go`, 2026-06-22)가
> 구현한 경로 109개와 대조했다 — 결과는 §"스펙과 클라이언트가 어긋나는 곳".

## 왜 이 문서가 있나

처음 수집 당시 `.env`의 `FINNHUB_API_KEY`는 참조 0곳이었지만, **2026-08-20부터
context-service 라이브 경로가 실제 사용한다.** 아래 표의 `✅ context-service 배선` 표시는
`service/providers/adapters/us_finnhub.py` 또는 SEC 보조 대조 경로에서 호출되는 엔드포인트다.
유료 전용 경로를 코드에 넣으면 개발 중엔 조용하고 운영에서 데이터가 비는 형태로만
드러나므로, HTTP 403·429와 정상 빈 결과를 구분하는 계약도 함께 둔다.

## 접속 규약

| 항목 | 값 |
| --- | --- |
| 베이스 | `https://finnhub.io/api/v1` |
| 인증 | **쿼리 파라미터 `token`** (`securityDefinitions.api_key` = `in: query`, `name: token`) |
| 유량 | **모든 플랜 공통 `30 API calls/second`** — 플랜별 분당 한도와 **별개로** 걸린다 |
| 초과 | HTTP **`429`** |

원문: *"If your limit is exceeded, you will receive a response with status code `429`.
On top of all plan's limit, there is a 30 API calls/ second limit."*

> **플랜별 분당 한도는 이 스펙에 없다.** 가격 페이지 소관이라 여기 적지 않는다 — 확인 안 한
> 숫자를 적으면 그게 근거로 굳는다.

**엔드포인트 116개 · 무료 29 · 유료 87**

## 무료 키로 쓸 수 있는 것 (29개)

붙일 수 있는 건 이것뿐이다. 나머지는 플랜을 사야 200 이 온다.

| 섹션 | 경로 | 이름 | 필수 파라미터 | 비고 |
| --- | --- | --- | --- | --- |
| Stock Price | `/quote` | Global Stocks, Forex, Crypto price | `symbol` | 고사용 |
| Stock Fundamentals | `/calendar/ipo` | IPO Calendar API | `from`, `to` | 신규 |
| Stock Fundamentals | `/company-news` | Real-time Global Company News API | `symbol`, `from`, `to` | **무료 범위 제한**: 1 year of historical news and new updates · ✅ context-service 배선 |
| Stock Fundamentals | `/news` | Real-time Market News API | `category` | ✅ context-service 배선 |
| Stock Fundamentals | `/search` | Global Stocks Search | `q` | — |
| Stock Fundamentals | `/stock/filings` | Real-time SEC Filings API | — | 신규 |
| Stock Fundamentals | `/stock/financials-reported` | Financials As Reported \| Stock API | — | ✅ SEC companyfacts 보조 진단(덮어쓰기 금지) |
| Stock Fundamentals | `/stock/insider-sentiment` | Insider Sentiment API | `symbol`, `from`, `to` | ✅ context-service 배선 |
| Stock Fundamentals | `/stock/insider-transactions` | Insider Transactions | `symbol` | ✅ context-service 배선 |
| Stock Fundamentals | `/stock/market-holiday` | Global Stock Market Holiday API | `exchange` | 신규 |
| Stock Fundamentals | `/stock/market-status` | Global Market Status API | `exchange` | 신규 |
| Stock Fundamentals | `/stock/metric` | Global Company Basic Financials \| P/E, EPS, Market cap, Shares Outstanding | `symbol`, `metric` | ✅ 회사 개요 배선 |
| Stock Fundamentals | `/stock/peers` | Company Peers | `symbol` | — |
| Stock Fundamentals | `/stock/profile2` | Global Company Profile 2 | — | ✅ 회사 개요 배선 |
| Stock Fundamentals | `/stock/symbol` | Stock Symbols By Exchange | `exchange` | — |
| Stock Estimates | `/calendar/earnings` | Earnings Calendar API \| Finnhub Stock API | — | **무료 범위 제한**: 1 month of historical earnings and new updates · 신규 |
| Stock Estimates | `/stock/earnings` | Global Company EPS Surprises | `symbol` | **무료 범위 제한**: Last 4 quarters · ✅ 브로커 블록 배선 |
| Stock Estimates | `/stock/recommendation` | Analysts Recommendation Trends | `symbol` | ✅ 브로커 블록 배선 |
| Forex | `/forex/exchange` | List Forex Exchanges | — | — |
| Forex | `/forex/symbol` | Forex Symbols By Exchange | `exchange` | — |
| Crypto | `/crypto/exchange` | Crypto Exchanges | — | — |
| Crypto | `/crypto/symbol` | Crypto Symbols By Exchange | `exchange` | — |
| Economic | `/country` | Country List | — | — |
| Alternative Data | `/covid19/us` | Real-time COVID-19 data API | — | 고사용 |
| Alternative Data | `/fda-advisory-committee-calendar` | FDA Calendar \| Finnhub | — | ✅ 대체데이터 블록 배선 |
| Alternative Data | `/stock/lobbying` | Senate and House lobbying data from public companies | `symbol`, `from`, `to` | ✅ 대체데이터 블록 배선 |
| Alternative Data | `/stock/usa-spending` | USA Spending \| Government contracts API | `symbol`, `from`, `to` | ✅ 대체데이터 블록 배선 |
| Alternative Data | `/stock/uspto-patent` | USPTO Patents | `symbol`, `from`, `to` | ✅ 대체데이터 블록 배선 |
| Alternative Data | `/stock/visa-application` | H1-B Visa Application API for public companies | `symbol`, `from`, `to` | ✅ 대체데이터 블록 배선 |

## 전체 목록 (섹션별)

### Stock Price — 7개 (무료 1)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🟢 무료 | `/quote` | Global Stocks, Forex, Crypto price | `symbol` | — |
| 🔒 유료 | `/stock/bbo` | Historical NBBO - Best bid/offer | `symbol`, `date`, `limit`, `skip` | — |
| 🔒 유료 | `/stock/bidask` | Last Bid & Ask | `symbol` | — |
| 🔒 유료 | `/stock/candle` | Global Stocks OHLCV data \| Real-time , Delayed, End-of-day | `symbol`, `resolution`, `from`, `to` | — |
| 🔒 유료 | `/stock/dividend2` | Basic Dividends | `symbol` | — |
| 🔒 유료 | `/stock/split` | Global Stocks Splits API | `symbol`, `from`, `to` | — |
| 🔒 유료 | `/stock/tick` | Global Stocks Tick Data | `symbol`, `date`, `limit`, `skip` | — |

### Stock Fundamentals — 34개 (무료 14)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/ca/isin-change` | ISIN Change API. | `from`, `to` | — |
| 🔒 유료 | `/ca/symbol-change` | Symbol Change API \| Ticker Change calendar. | `from`, `to` | — |
| 🟢 무료 | `/calendar/ipo` | IPO Calendar API | `from`, `to` | — |
| 🟢 무료 | `/company-news` | Real-time Global Company News API | `symbol`, `from`, `to` | **무료 범위**: 1 year of historical news and new updates |
| 🔒 유료 | `/institutional/ownership` | Institutional Ownership. | `symbol`, `cusip`, `from`, `to` | — |
| 🔒 유료 | `/institutional/portfolio` | Institutional Holdings 13-F API. | `cik`, `from`, `to` | — |
| 🔒 유료 | `/institutional/profile` | Institutional Profile API. | — | — |
| 🟢 무료 | `/news` | Real-time Market News API | `category` | — |
| 🔒 유료 | `/news-sentiment` | News Sentiment | `symbol` | — |
| 🔒 유료 | `/press-releases` | Real-time Press Releases API | `symbol` | — |
| 🟢 무료 | `/search` | Global Stocks Search | `q` | — |
| 🔒 유료 | `/sector/metrics` | Get ratios for different sectors and regions/indices (S&P500, Nasdaq 100). | `region` | — |
| 🔒 유료 | `/stock/dividend` | Global Stocks Dividends API | `symbol`, `from`, `to` | — |
| 🔒 유료 | `/stock/executive` | Global Company Executives & Compensation | `symbol` | — |
| 🟢 무료 | `/stock/filings` | Real-time SEC Filings API | — | — |
| 🔒 유료 | `/stock/filings-sentiment` | Sec Filings Sentiment Analysis | `accessNumber` | — |
| 🔒 유료 | `/stock/financials` | Global Company Financial Statements | `symbol`, `statement`, `freq` | — |
| 🟢 무료 | `/stock/financials-reported` | Financials As Reported \| Stock API | — | — |
| 🔒 유료 | `/stock/fund-ownership` | Fund Ownership | `symbol` | — |
| 🔒 유료 | `/stock/historical-employee-count` | Global Historical Employee Count API | `symbol`, `from`, `to` | Accessible with Fundamental 2 or All in One subscription. |
| 🔒 유료 | `/stock/historical-market-cap` | Global Historical Market Cap API | `symbol`, `from`, `to` | Accessible with Fundamental 2 or All in One subscription. |
| 🟢 무료 | `/stock/insider-sentiment` | Insider Sentiment API | `symbol`, `from`, `to` | — |
| 🟢 무료 | `/stock/insider-transactions` | Insider Transactions | `symbol` | — |
| 🟢 무료 | `/stock/market-holiday` | Global Stock Market Holiday API | `exchange` | — |
| 🟢 무료 | `/stock/market-status` | Global Market Status API | `exchange` | — |
| 🟢 무료 | `/stock/metric` | Global Company Basic Financials \| P/E, EPS, Market cap, Shares Outstanding | `symbol`, `metric` | — |
| 🔒 유료 | `/stock/ownership` | Company Ownership | `symbol` | — |
| 🟢 무료 | `/stock/peers` | Company Peers | `symbol` | — |
| 🔒 유료 | `/stock/price-metric` | Price statistics API \| 52-week high/low , YTD return, average volume. | `symbol` | — |
| 🔒 유료 | `/stock/profile` | Global Company Profile | — | — |
| 🟢 무료 | `/stock/profile2` | Global Company Profile 2 | — | — |
| 🔒 유료 | `/stock/revenue-breakdown` | Revenue Breakdown \| Revenue Segment | — | — |
| 🔒 유료 | `/stock/similarity-index` | SEC Filings - Similarity Index Analysis | — | — |
| 🟢 무료 | `/stock/symbol` | Stock Symbols By Exchange | `exchange` | — |

### Stock Estimates — 16개 (무료 3)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🟢 무료 | `/calendar/earnings` | Earnings Calendar API \| Finnhub Stock API | — | **무료 범위**: 1 month of historical earnings and new updates |
| 🔒 유료 | `/stock/capex-estimate` | Global Company Capex Estimates | `symbol` | — |
| 🔒 유료 | `/stock/dps-estimate` | Global Company DPS Estimates | `symbol` | Go 클라 미구현 |
| 🟢 무료 | `/stock/earnings` | Global Company EPS Surprises | `symbol` | **무료 범위**: Last 4 quarters |
| 🔒 유료 | `/stock/ebit-estimate` | Global Company Ebit Estimates | `symbol` | — |
| 🔒 유료 | `/stock/ebitda-estimate` | Global Company Ebitda Estimates | `symbol` | — |
| 🔒 유료 | `/stock/eps-estimate` | Global Company EPS Estimates | `symbol` | — |
| 🔒 유료 | `/stock/fcf-estimate` | Global Company FCF Estimates | `symbol` | — |
| 🔒 유료 | `/stock/gross-income-estimate` | Global Company Gross Income Estimates | `symbol` | Go 클라 미구현 |
| 🔒 유료 | `/stock/net-income-estimate` | Global Company Net Income Estimates | `symbol` | Go 클라 미구현 |
| 🔒 유료 | `/stock/ocf-estimate` | Global Company OCF Estimates | `symbol` | — |
| 🔒 유료 | `/stock/pretax-income-estimate` | Global Company Pretax Income Estimates | `symbol` | Go 클라 미구현 |
| 🔒 유료 | `/stock/price-target` | Stocks Price Target | `symbol` | — |
| 🟢 무료 | `/stock/recommendation` | Analysts Recommendation Trends | `symbol` | — |
| 🔒 유료 | `/stock/revenue-estimate` | Global Company Revenue Estimates | `symbol` | — |
| 🔒 유료 | `/stock/upgrade-downgrade` | Real-time Stocks Upgrade/Downgrade | — | — |

### Technical Analysis — 4개 (무료 0)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/indicator` | Technical Indicators API for Stocks, Forex, Crypto | `symbol`, `resolution`, `from`, `to`, `indicator` | — |
| 🔒 유료 | `/scan/pattern` | Pattern Recognition API for Stocks, Forex, Crypto | `symbol`, `resolution` | — |
| 🔒 유료 | `/scan/support-resistance` | Support/Resistance Levels API for Stocks, Forex, Crypto | `symbol`, `resolution` | — |
| 🔒 유료 | `/scan/technical-indicator` | Aggregate Indicators/Technical Signal API for Stocks, Forex, Crypto | `symbol`, `resolution` | — |

### ETFs & Indices — 6개 (무료 0)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/etf/allocation` | Global ETFs Allocation | — | — |
| 🔒 유료 | `/etf/country` | Global ETFs Country Exposure Breakdown | — | — |
| 🔒 유료 | `/etf/holdings` | Global ETFs Holdings & Constituents API | — | — |
| 🔒 유료 | `/etf/profile` | Global ETFs profile | — | — |
| 🔒 유료 | `/etf/sector` | Global ETFs Sector Breakdown | — | — |
| 🔒 유료 | `/index/constituents` | Indices Constituents API | `symbol` | — |

### Mutual Funds — 6개 (무료 0)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/mutual-fund/country` | Mutual Funds Country Exposure Breakdown | — | — |
| 🔒 유료 | `/mutual-fund/eet` | Mutual Funds EET Data API | `isin` | — |
| 🔒 유료 | `/mutual-fund/eet-pai` | Mutual Funds EET PAI Data API | `isin` | — |
| 🔒 유료 | `/mutual-fund/holdings` | Global Mutual Funds Holdings & Constituents API | — | — |
| 🔒 유료 | `/mutual-fund/profile` | Mutual Funds profile | — | — |
| 🔒 유료 | `/mutual-fund/sector` | Mutual Funds Sector Breakdown | — | — |

### Forex — 4개 (무료 2)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/forex/candle` | Forex OHLCV API | `symbol`, `resolution`, `from`, `to` | — |
| 🟢 무료 | `/forex/exchange` | List Forex Exchanges | — | — |
| 🔒 유료 | `/forex/rates` | Forex All Rates | — | — |
| 🟢 무료 | `/forex/symbol` | Forex Symbols By Exchange | `exchange` | — |

### Crypto — 4개 (무료 2)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/crypto/candle` | Crypto OHLCV API | `symbol`, `resolution`, `from`, `to` | — |
| 🟢 무료 | `/crypto/exchange` | Crypto Exchanges | — | — |
| 🔒 유료 | `/crypto/profile` | Crypto Profile API | `symbol` | — |
| 🟢 무료 | `/crypto/symbol` | Crypto Symbols By Exchange | `exchange` | — |

### Bonds — 4개 (무료 0)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/bond/price` | Bond price API \| Corporate bonds API | `isin`, `from`, `to` | — |
| 🔒 유료 | `/bond/profile` | Bond Profile & Fundamental Data | — | — |
| 🔒 유료 | `/bond/tick` | Bond Tick data \| FINRA TRACE API \| Corporate bonds API | `isin`, `date`, `limit`, `skip`, `exchange` | — |
| 🔒 유료 | `/bond/yield-curve` | Treasury Bonds Yield Curve | `code` | — |

### Economic — 4개 (무료 1)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/calendar/economic` | Economic Calendar API \| Finnhub | — | — |
| 🟢 무료 | `/country` | Country List | — | — |
| 🔒 유료 | `/economic` | Global Economic Data API | `code` | Accessible with Fundamental data or All in One subscription. |
| 🔒 유료 | `/economic/code` | Economic Codes | — | Accessible with Fundamental data or All in One subscription. |

### Alternative Data — 19개 (무료 6)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/airline/price-index` | Airline Ticket Price Index API | `airline`, `from`, `to` | Accessible with Fundamental data or All in One subscription. |
| 🔒 유료 | `/bank-branch` | Bank Branch API | `symbol` | Accessible with Fundamental or All in One subscription. |
| 🟢 무료 | `/covid19/us` | Real-time COVID-19 data API | — | — |
| 🟢 무료 | `/fda-advisory-committee-calendar` | FDA Calendar \| Finnhub | — | — |
| 🔒 유료 | `/stock/congressional-trading` | Congressional Stock Trades API. | `symbol`, `from`, `to` | — |
| 🔒 유료 | `/stock/earnings-call-live` | Earnings Call Live API \| Stream Live Earnings Calls API | — | — |
| 🔒 유료 | `/stock/earnings-quality-score` | Company Earnings Quality Score API | `symbol`, `freq` | — |
| 🔒 유료 | `/stock/esg` | Company ESG Scores API | `symbol` | — |
| 🔒 유료 | `/stock/historical-esg` | Company Historical ESG Scores API | `symbol` | — |
| 🔒 유료 | `/stock/investment-theme` | Investment Themes (Thematic Investing) | `theme` | — |
| 🟢 무료 | `/stock/lobbying` | Senate and House lobbying data from public companies | `symbol`, `from`, `to` | — |
| 🔒 유료 | `/stock/presentation` | Company Presentation | `symbol` | — |
| 🔒 유료 | `/stock/social-sentiment` | Stocks Social Media Sentiment | `symbol` | — |
| 🔒 유료 | `/stock/supply-chain` | Supply Chain Relationships | `symbol` | — |
| 🔒 유료 | `/stock/transcripts` | Earnings Call Transcripts API \| Finnhub Stock API | `id` | — |
| 🔒 유료 | `/stock/transcripts/list` | List Earnings Call Transcripts | `symbol` | — |
| 🟢 무료 | `/stock/usa-spending` | USA Spending \| Government contracts API | `symbol`, `from`, `to` | — |
| 🟢 무료 | `/stock/uspto-patent` | USPTO Patents | `symbol`, `from`, `to` | — |
| 🟢 무료 | `/stock/visa-application` | H1-B Visa Application API for public companies | `symbol`, `from`, `to` | — |

### Global Filings Search — 5개 (무료 0)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/global-filings/download` | Download Global Filings | `documentId` | Go 클라 미구현 |
| 🔒 유료 | `/global-filings/filter` | Search Filter | `field` | Go 클라 미구현 |
| 🔒 유료 | `/global-filings/search` | Global Filings Search API \| Earnings call transcripts | — | Go 클라 미구현 |
| 🔒 유료 | `/global-filings/search-in-filing` | Search In Filing | — | Go 클라 미구현 |
| 🔒 유료 | `/stock/international-filings` | Global Company Filings | — | Access approved on a case by case basis |

### Enterprise data — 3개 (무료 0)

| 등급 | 경로 | 이름 | 필수 파라미터 | 비고 |
| :--: | --- | --- | --- | --- |
| 🔒 유료 | `/ai-chat` | AI Copilot | — | — |
| 🔒 유료 | `/stock/newsroom` | Newsroom API | `symbol` | — |
| 🔒 유료 | `/stock/revenue-breakdown2` | Revenue Breakdown \| Revenue Segment & KPIs | `symbol` | — |

## 유료 등급 문구 분포

`premium` 필드 원문 그대로 센다 — 등급 이름이 문구마다 달라 하나로 뭉치면 정보가 사라진다.

| 원문 | 개수 |
| --- | ---: |
| Premium Access Required | 64 |
| (없음 = 무료) | 29 |
| Premium required. | 14 |
| Accessible with Fundamental data or All in One subscription. | 3 |
| Accessible with Fundamental 2 or All in One subscription. | 2 |
| Premium | 2 |
| Accessible with Fundamental or All in One subscription. | 1 |
| Access approved on a case by case basis | 1 |

## 스펙과 클라이언트가 어긋나는 곳

공식 Go 클라이언트를 그대로 믿고 붙이면 빠지는 게 생긴다.

**스펙에 있으나 Go 클라 미구현 (8)** — 직접 HTTP 로 쳐야 한다:
```
/global-filings/download        /global-filings/filter
/global-filings/search          /global-filings/search-in-filing
/stock/dps-estimate             /stock/gross-income-estimate
/stock/net-income-estimate      /stock/pretax-income-estimate
```

**Go 클라에만 있고 스펙에 없음 (1)** — 폐기 의심:
```
/index/historical-constituents
```

## 붙일 때 주의

- **`premium` 이 없다고 전부 완전 무료는 아니다.** `freeTier` 가 붙은 셋은 **범위가 잘린다** —
  `/company-news`(과거 1년) · `/stock/earnings`(최근 4분기) · `/calendar/earnings`(과거 1개월).
  그 밖을 요청하면 **에러가 아니라 빈 배열**이 온다. 조용한 실패다.
- **한국 종목 지원 여부는 이 스펙으로 알 수 없다.** 심볼 규약과 실제 커버리지는 별도 실측이
  필요하다. 이 문서는 "어떤 엔드포인트가 무료인가"만 답한다.
- 상한이 **초당 30** 이므로 종목 루프를 도는 수집기는 페이싱이 필요하다(이 저장소의
  `ls_rest::pace()` 나 피드 `registerInterval` 과 같은 성격).

## 재현

```bash
curl -sL https://finnhub.io/static/swagger.json -o fh_swagger.json
python3 - <<'EOF'
import json, collections
d = json.load(open("fh_swagger.json"))
rows = [(p, op.get("section"), op.get("premium"))
        for p, item in d["paths"].items() for m, op in item.items() if not m.startswith("x-")]
print(len(rows), "오퍼레이션 ·", collections.Counter("무료" if not r[2] else "유료" for r in rows))
EOF
```
