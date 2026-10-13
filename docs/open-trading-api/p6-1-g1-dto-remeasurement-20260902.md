# P6-1 G1 정규화 DTO 재측정 판정서

> 판정 시점: 2026-09-02 KST  
> 기준: P5 최종 `95053028`, G0 `0ea09028`, G1 `6f80b5fc`  
> 범위: Track G0+G1 결과와 G2~G4 공식 체크인 명세의 대조만 수행. G2 구현은 시작하지 않는다.

## 판정

**조건부 유지(기존 G1 계약은 유지, G2~G4 전에 additive 보정 필요)**다.

- `market-data.v1` envelope, `broker/product/operation/symbol`, 문자열 decimal, operation별
  optional payload 구조는 유지한다. G1 route/응답을 깨는 이름 변경은 필요 없다.
- 현재 `snapshot/orderbook/instrument_detail/nav/components/derivative_metrics`는 G1을
  표현하기에 충분하다.
- G2~G4는 현 DTO와 광역 product/operation 이름만으로 구현하면 부분 지원을 포괄 지원으로
  오분류한다. 아래 보정을 정본 계획에 반영하고 Claude 판정 뒤 P6-2에서 구현해야 한다.

## G0/G1 실측 결과

KIS generated raw 호환 라우트는 국내채권 8 + 국내파생 9 + 해외파생 20 + ELW 21 +
ETF/ETN 5 = **63개**이며 변경하지 않았다. 신규 표면은
`GET /api/market-data/capabilities`와
`GET /api/market-data/:product/:operation?broker=...&symbol=...`다.

현 매트릭스는 4 broker × 상품별 exact operation **136셀**이다. G1 지원 26셀,
G1 공식 근거 부재 42셀, G2~G4 재측정 보류 68셀이다. `available`은 product-family
boolean이 아니라 각 셀에만 존재한다.

기호: S=snapshot, O=orderbook, D=instrument_detail, N=nav, C=components,
M=derivative_metrics, `—`=공식 체크인 명세/replay 근거 없음.

| broker | ETF (S/O/D/N/C) | ETN (S/O/D/N/C) | ELW (S/O/D/M) | warrant (S/O/D) | 공식 근거 |
| --- | --- | --- | --- | --- | --- |
| KIS | S/—/D/N/C | S/—/D/N/C | —/—/D/— | —/—/— | `FHPST02400000`, `CTPF1002R`, `FHPST02440000`, `FHKST121600C0` |
| LS | S/—/D/N/C | —/—/—/—/— | S/O/D/M | —/—/— | `t1901`, `t1904`, `t1950`, `t1971` |
| Kiwoom | S/—/D/N/— | —/—/—/—/— | S/—/D/M | —/—/— | workbook `ka40007`, `ka40002`, `ka40009`, `ka30012` |
| Toss | —/—/D/—/— | —/—/D/—/— | —/—/—/— | —/—/D | `/api/v1/stocks`의 exact `securityType` enum |

Toss의 `ETF|FOREIGN_ETF`, `ETN`, `STOCK_WARRANTS`는 각각 독립 셀이다.
`STOCK_WARRANTS`를 ELW로 취급하지 않는다. `/prices`와 `/orderbook`의 일반 주식 예제만으로
ETF/ETN/warrant 시세 지원을 추론하지 않았다. Kiwoom `ka40002` 응답의 `etntxon_type`도
ETN 입력 허용을 증명하지 않으므로 Kiwoom ETN 셀을 열지 않았다.

지원 셀은 `apps/open-trading-api/tests/fixtures/product-market-data/`의 공식 응답 예제 또는
공식 schema replay로 정규화한다. 모든 fixture의 `broker_egress=false` provenance와 selector를
검사한다. 미지원 셀은 422 `market_data_unsupported`, 재측정 보류 셀은 501
`market_data_not_implemented`이고 둘 다 adapter call 0이다.

## G2~G4 대조 결과

### G2 국내 파생

- KIS raw 9개에는 현재가 `FHMIF10000000`, 호가 `FHMIF10010000`, 일/주/월/년
  `FHKIF03020100`, 분봉 `FHKIF03020200`, 옵션 전광판/월물 표면이 있다.
- LS 공식 명세에는 국내 파생 50 REST가 있고 현재가 `t2111`, 호가 `t2112`, 지수선물
  master `t9943`, 상품선물 투자자 `t2541/t2545`, E2b chart
  `t2216/t8461/t8464/t8465/t8466`가 서로 다른 product 범위를 가진다.
- Kiwoom workbook의 211개 API 목록과 Toss 33경로에는 국내 선물/옵션 REST category가 없다.

따라서 `domestic_future_option` 하나에 `investor_flow=true` 같은 판정을 둘 수 없다.
최소한 `domestic_index_future`, `domestic_index_option`, `domestic_stock_future`,
`domestic_stock_option`, `domestic_commodity_future`로 나눈 exact 셀 재측정이 필요하다.
특히 투자자 표면은 LS 상품선물 근거를 다른 국내 파생에 전파하면 안 된다.

### G3 해외 파생

- KIS raw 20개는 해외선물/해외옵션의 현재가·호가·상세·일/주/월/틱/분 차트를 분리한다.
- LS는 해외선물 master/current/orderbook `o3101/o3105/o3106`과 E2b chart
  `o3103/o3108/o3117/o3139`를 제공한다.
- Kiwoom과 Toss에는 해외 선물/옵션 REST category가 없다.

`overseas_future_option`은 `overseas_future`와 `overseas_option`으로 분리해야 한다.
거래소·현지 세션·계약월·승수·tick size와 open interest를 현재 `Instrument`/`Snapshot`만으로
손실 없이 표현할 수 없다.

### G4 채권

- KIS raw 8개는 `bond_security` 현재가 `FHKBJ773400C0`, 5단계 호가
  `FHKBJ773401C0`, 체결, 발행/기본정보 `CTPF1101R/CTPF1114R`, 일봉
  `FHKBJ773701C0`를 제공한다. 표면이율·현재수익률·상환/이자 방식·duration 계열은
  주식/ETF DTO에 넣으면 의미가 흐려진다.
- Toss는 `bond_yield_indicator`의 `KR_BOND_2Y/3Y/5Y/10Y/20Y/30Y` 현재가와
  일봉만 지원한다. 공식 명세가 국채 분봉을 400으로 거부하고 investor-trading을
  KOSPI/KOSDAQ로 제한하므로 채권 분봉·투자자는 unsupported다.
- LS 명세와 Kiwoom workbook에는 G4 개별채권 REST category가 없다.
- E2b 실측에서 `bond_security` canonical seed는 KIS 503으로 0행이므로 일봉 계약이 있어도
  G4 chart availability gate는 아직 닫혀 있다. `bond_yield_indicator`도 상품별 seed 완료를
  별도로 확인해야 한다.

`bond_security`와 `bond_yield_indicator` 분리는 그대로 유지한다. 두 상품 사이 fallback은 없다.

## P6-2 전 필수 보정 목록

| ID | 보정 | 판정 이유 |
| --- | --- | --- |
| G-DTO-01 | `ChartPayload`와 `ChartPoint` 추가: `timeframe`, IANA/fixed timezone, `ts`, OHLCV, optional `value/open_interest/settlement_price`, finality | 파생 OHLCV와 금리 단일값을 같은 필드로 위장하지 않기 위해 필요 |
| G-DTO-02 | operation `chart`를 최소 `chart_1d`/`chart_intraday`로 분리 | KIS 채권과 Toss 국채금리는 일봉만 지원하며 정본의 셀 단위 예시도 이 분리를 요구 |
| G-DTO-03 | `InvestorFlowPayload`를 고정 3주체가 아닌 `participant/buy/sell/net/unit/updated_at` 행 목록으로 추가 | LS 상품선물과 향후 시장별 분류 차이를 보존해야 함 |
| G-DTO-04 | 파생 계약 메타 추가: `underlying`, `contract_month`, `expiry/last_trade`, `strike`, `option_type`, `multiplier`, `tick_size`, `exchange`; snapshot에 `open_interest/settlement/basis` 추가 | G1 ELW Greeks만으로 국내/해외 futures/options 계약을 표현할 수 없음 |
| G-DTO-05 | `BondMetrics` 추가: `price_type`, `yield/yield_type`, `coupon_rate`, `accrued_interest`, `face_value`, `duration`, `convexity`, 이자/상환 방식 | 채권 가격과 수익률 지표의 단위·의미 혼합 방지 |
| G-DTO-06 | `IndicatorMetrics` 또는 chart `series_kind=indicator` 추가: `tenor`, `unit`, `value` | Toss `KR_BOND_*`는 거래 가능한 bond security가 아닌 금리 지표 |
| G-DTO-07 | 과거 chart 실행을 broker adapter에서 분리한 `HistoricalProductMarketReader`로 제공하고 source에 `transport=candle_store`, ingestion provider/selector를 병기 | E3 store-only 원칙과 Track G broker egress 0/소비자 동기 fallback 금지 유지 |
| G-CAP-01 | 국내/해외 파생 product taxonomy를 위 세부 product로 분리한 뒤 모든 broker×product×operation 셀 재작성 | LS 투자자/마스터와 KIS 옵션/선물 근거의 과잉 전파 방지 |
| G-CAP-02 | capability와 availability를 분리하고 `unavailable_reason=seed_gate`를 추가 | 공식 API 지원과 E2b canonical seed 완료는 다른 사실 |

모든 보정은 `market-data.v1`의 기존 G1 필드를 삭제·변경하지 않는 additive 확장으로 가능하다.
단 product/operation 신규 이름은 G2~G4의 아직 공개되지 않은 pending 셀에만 적용한다.

## 정지 조건

이 문서 작성 시점에 G2 adapter, route, fixture, matrix 활성화는 0건이다. Claude가 위
G-DTO/G-CAP 보정을 판정하고 P6-2 정본 작업지시서를 주기 전에는 G2를 시작하지 않는다.
