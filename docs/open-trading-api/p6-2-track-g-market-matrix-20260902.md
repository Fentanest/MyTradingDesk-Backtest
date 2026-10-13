# P6-2 Track G 상품 시세 매트릭스

> 기준: `94b8861d3439b43a90d2d8da5bfb1b06c9caf6b9`
> 검증 경계: 체크인된 공식 fixture/schema replay와 canonical candle-store replay만 사용한다.
> Track G 브로커 egress와 키움 live 호출은 0이어야 한다.

## 공통 DTO·상태 계약

- 기존 `market-data.v1` envelope와 G1 필드는 유지한다.
- 파생 상품축은 `domestic_index_future`, `domestic_index_option`,
  `domestic_stock_future`, `domestic_stock_option`, `domestic_commodity_future`,
  `overseas_future`, `overseas_option`으로 분리한다.
- 차트 operation은 `chart_1d`와 `chart_intraday`로 분리한다. 실행은
  `HistoricalProductMarketReader` → core-engine canonical candle-store뿐이며 broker fallback은 없다.
- capability `supported`와 현재 `available`을 분리한다. 공식 지원이지만 canonical seed가
  0행인 셀은 `status=supported`, `supported=true`, `available=false`,
  `unavailable_reason=seed_gate`다.
- 미지원은 HTTP 422 `market_data_unsupported`, 미측정 보류는 HTTP 501
  `market_data_not_implemented`, seed gate는 HTTP 503 `market_data_seed_gate`다.

## G2 국내파생 — 완료

표의 operation만 supported다. 빠진 operation과 Kiwoom·Toss 전 셀은 exact unsupported다.

| product | KIS supported | LS supported | 차트 availability |
| --- | --- | --- | --- |
| `domestic_index_future` | snapshot, orderbook, instrument_detail, derivative_metrics, chart_1d, chart_intraday | snapshot, orderbook, instrument_detail, derivative_metrics, chart_1d, chart_intraday | available |
| `domestic_index_option` | snapshot, orderbook, instrument_detail, derivative_metrics, chart_1d, chart_intraday | snapshot, orderbook, instrument_detail, derivative_metrics, chart_1d, chart_intraday | available |
| `domestic_stock_future` | snapshot, orderbook | snapshot, orderbook, instrument_detail, derivative_metrics, chart_1d, chart_intraday | available |
| `domestic_stock_option` | — | snapshot, orderbook, instrument_detail, derivative_metrics, chart_1d, chart_intraday | available |
| `domestic_commodity_future` | — | snapshot, orderbook, instrument_detail, derivative_metrics, investor_flow, chart_1d, chart_intraday | available |

근거 selector는 KIS `FHMIF10000000/FHMIF10010000/FHKIF03020100/FHKIF03020200`,
LS `t2111/t2112/t2541/t8465/t8466`이다. `t2541`은 공식 명세상 상품선물 전용이므로
`investor_flow`를 다른 네 상품에 전파하지 않는다. 투자자 payload는 개인·외국인·기관계 등
12 participant 행의 `buy/sell/net/unit/updated_at`을 보존한다.

차트 seed 게이트 실측은 `derivatives/krx/1m/A0169000.csv` 96,525행 +
`derivatives/krx/D/A0169000.csv` 235행 = **96,760행**이다. 차트 source는
`transport=candle_store`, ingestion `provider=ls`, `selector=t9943,t8465,t8466`을 밝힌다.

## G3 해외파생 — 완료

| product | KIS supported | LS supported | Kiwoom/Toss | 차트 availability |
| --- | --- | --- | --- | --- |
| `overseas_future` | snapshot, orderbook, instrument_detail, chart_1d, chart_intraday | snapshot, orderbook, instrument_detail, chart_1d, chart_intraday | 전 셀 unsupported | seed_gate |
| `overseas_option` | snapshot, orderbook, instrument_detail, chart_1d, chart_intraday | 전 셀 unsupported | 전 셀 unsupported | seed_gate(KIS만 capability) |

KIS 근거는 보존된 raw 20라우트 중 선물 `HHDFC55010000/HHDFC86000000/HHDFC55010100/`
`HHDFC55020100/HHDFC55020400`과 옵션 `HHDFO55010000/HHDFO86000000/HHDFO55010100/`
`HHDFO55020100`이다. 옵션 일간·분봉은 공식 라우트가 같은 TR ID를 쓰되 서로 다른 API
path/입력을 유지한다. LS는 `o3101` master로 overseas-future 축을 확인하고 exact-symbol
`o3105`를 snapshot/instrument_detail, `o3106`을 orderbook에 사용한다. `o3103/o3108`은
각각 선물 분봉/일주월 capability다. `o3117/o3139`는 NTick 계약이라 D/1m 정규화 셀의
근거로 사용하지 않았고, `o3139`의 API 그룹 이름만으로 LS 옵션 시세를 추론하지 않았다.

실측 파일은 `derivatives/cme/{1m,D}/{NQU26,ESU26}.csv` 네 개이며 모두 **0행**이다.
따라서 공식 차트 capability가 있는 KIS 선물·옵션 4셀과 LS 선물 2셀은
`status=supported`, `supported=true`, `available=false`,
`unavailable_reason=seed_gate`이고 HTTP 503 `market_data_seed_gate`에서 broker adapter와
historical reader를 모두 0회 호출한다. 이를 `unsupported`나 `pending_measurement`로
낮추지 않는다. P3R-B v3에 따라 KIS CME를 새 seed 경로로 되살리지 않는다.

## G4 채권 — 완료

| product | KIS supported | Toss supported | LS/Kiwoom | 일봉 availability |
| --- | --- | --- | --- | --- |
| `bond_security` | snapshot, orderbook, instrument_detail, bond_metrics, chart_1d | 전 셀 unsupported | 전 셀 unsupported | available |
| `bond_yield_indicator` | 전 셀 unsupported | snapshot, indicator_metrics, chart_1d | 전 셀 unsupported | available |

KIS 개별채권 근거는 현재가 `FHKBJ773400C0`, 5단계 호가 `FHKBJ773401C0`, 발행정보
`CTPF1101R`, 기본정보 `CTPF1114R`, 일봉 `FHKBJ773701C0`이다. `BondMetrics`는 공식
필드가 실제 제공하는 현재/만기수익률·표면이율·이자/상환 방식을 보존하고, 선택한 selector에
없는 액면가/duration/convexity/경과이자는 추론해 채우지 않는다. 보존된 KIS raw 8라우트는
변경하지 않았다. 공식 근거가 없는 투자자 흐름과 분봉은 exact unsupported다.

Toss는 공식 심볼 카탈로그의 `KR_BOND_2Y/3Y/5Y/10Y/20Y/30Y`만 허용한다. 현재값은
`GET /api/v1/market-indicators/prices`, 일봉 ingestion 근거는
`GET /api/v1/market-indicators/{symbol}/candles?interval=1d`다. `lastPrice`는 거래 가능한
채권 가격이 아니라 `tenor`, `unit=percent`, `value`인 `IndicatorMetrics`로 함께 표현한다.
명세가 `KR_BOND_*` 분봉을 HTTP 400으로 거부하므로 `chart_intraday`는 unsupported다.

차트 게이트 실측은 `bonds/bond_security/krx/D/KR2033022D33.csv` **7행**, 국채금리 6파일은
2Y 1,841 + 3Y 1,880 + 5Y/10Y/20Y/30Y 각 1,881 = **11,245행**이다. 따라서 두 상품의
`chart_1d`만 available이며 source는 `transport=candle_store`, ingestion은 각각
`kis/FHKBJ773701C0`, `toss/MARKET_INDICATOR_CHART`다. 어느 store miss도 다른 상품이나 broker로
fallback하지 않는다.

G4는 supported **8셀**, unsupported **36셀**, pending **0셀**이다. Track G 전체 292셀은
supported 94(available 88, G3 seed_gate 6), unsupported 198, pending 0으로 확정됐다.
