# Korea Official Market Data Capabilities

> BT-P4 범위 정정 (2026-10-25 Codx): WTS TradingAgents의 당시 자료다. 캔들 저장소에는 해당 분석·feed·Redis 런타임이 없다. 현재 국장 캔들=한투·미장=LS와 수집 대상 계약은 루트 서비스 구조·저장 계약을 따른다.

이 문서는 현재 통합 저장소 기준으로, 국장 분석에서 쓸 수 있는 “공식 소스” 중 대차, 공매도, 선물, 옵션 관련 거래정보가 어디까지 이미 확보되어 있는지 정리한 운영 문서다.

> **2026-08-26 런타임 경계:** 아래 KIS 절은 generated API·예제의 보유 capability
> 인벤토리다. TradingAgents의 실제 market bundle은 선택 종목 공매도·대차에 LS
> `t1927/t1941`, 국내선물에 LS `t9943/t2111/t2112/t2424`를 사용하며 KIS로 자동
> 폴백하지 않는다. 공매도 전종목 ranking과 종목별 장중 투자자 추정곡선은 미지원이다.
> KIS generated quote는 사용자의 수동 호환 호출에만 남는다.

범위는 두 축이다.

1. `open-trading-api`가 KIS Open API에서 이미 노출하는 공식 경로
2. `context-service`가 수집해 `TradingAgents` bundle에 넣는 LS·KRX 공식 경로

핵심은 “가져올 수 있는가”와 “이미 TradingAgents 프롬프트에 연결돼 있는가”를 구분해서 보는 것이다.

## 1. 한눈에 보는 결론

가능하다.

- 대차: 이미 가능
- 공매도: 이미 가능
- 국내 선물/옵션 시세/체결/호가: 이미 가능
- 해외 선물/옵션 시세/체결/호가: 이미 가능
- KRX 일별 파생 매매 데이터: 이미 가능

다만 모든 원시 경로를 contract-level로 다 쓰는 것은 아니고, 현재는 분석 친화적 요약 블록 중심으로 연결돼 있다.

- 이미 적극 사용 중:
  - OpenDART
  - KRX 종가/상장 메타데이터
  - open-trading-api 브리지 기반 LS 실시간 호가/주문장
- 이제 `context-service -> TradingAgents market bundle`까지 직접 주입되는 영역:
  - LS `t1941` 대차 일별 추이
  - LS `t1927` 공매도 일별 추이
  - LS `t9943/t2111/t2112/t2424` 국내선물옵션 요약
  - KRX stock futures / stock options 일별 snapshot
- 아직 “공식 데이터는 있으나 TradingAgents 분석 프롬프트에 직접 주입되지는 않는” 영역:
  - generated KIS 선물/옵션의 더 깊은 contract-level 원시 시세(수동 호환 전용)
  - KRX 파생 일별매매정보의 더 깊은 계약별 상세 필드

## 2. KIS Open API에서 이미 확보된 공식 경로

`open-trading-api` 포팅본은 KIS 공식 샘플 레포를 기준으로 생성된 REST/WS 핸들러를 이미 포함한다.

### 2.1 대차

국내주식 대차 관련 공식 REST 경로가 이미 있다.

- `daily-loan-trans`
  - 의미: 종목별 일별 대차거래 추이
  - 현재 코드:
    - `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_stock_quote.go`
    - `apps/open-trading-api/examples_user/domestic_stock/domestic_stock_functions.py`

이 경로는 “대차 잔고/추이” 성격의 공식 데이터를 가져오는 기반으로 볼 수 있다.

### 2.2 공매도

국내주식 공매도 관련 공식 REST 경로도 이미 있다.

- `daily-short-sale`
  - 의미: 종목별 공매도 일별 추이
- `short-sale`
  - 의미: 공매도 상위 종목

현재 코드:

- `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_stock_quote.go`
- `apps/open-trading-api/examples_user/domestic_stock/domestic_stock_functions.py`

즉 “공매도 컨텍스트를 공식 소스에서 못 받는다”가 아니라, 현재는 `context-service`가 `daily-short-sale`, `short-sale`, `daily-loan-trans`를 함께 요약해서 `TradingAgents market bundle`로 넘기고, 남은 미연결 영역은 파생 상세라는 쪽에 더 가깝다.

### 2.3 국내 선물/옵션

국내 선물옵션 관련 공식 REST/WS 경로는 이미 대량 포팅돼 있다.

주요 REST 범주:

- 전광판/기초자산 시세
- 호가
- 현재가
- 일/주/월/년 봉
- 분봉
- 예상체결 추이
- 잔고/체결/주문/정산손익/평가손익

주요 코드:

- `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_futureoption_quote.go`
- `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_futureoption_account.go`
- `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_futureoption_order.go`
- `apps/open-trading-api/core-engine-rust/src/ws_generated.rs`
- `apps/open-trading-api/examples_user/domestic_futureoption/`

의미:

- 선물/옵션 “현재가/호가/체결/차트/주문/잔고”는 이미 KIS 공식 소스로 충분히 받을 수 있다.
- 현재는 `context-service`가 `display-board-top`, `display-board-futures`를 이용해 `Official KIS domestic futureoption board summary`를 만들고, 이를 `market_microstructure` 블록을 통해 `TradingAgents market analyst` 프롬프트에 직접 주입한다.
- 따라서 남은 것은 API 존재가 아니라, contract-level option series나 더 세밀한 WS overlay를 얼마나 더 깊게 요약할지다.

### 2.4 해외 선물/옵션

해외선물옵션도 공식 KIS 경로가 이미 포팅돼 있다.

주요 범주:

- 현재가
- 상세 계약정보
- 호가
- 일/주/월/틱 체결
- 옵션 현재가/상세/호가/틱 체결
- 투자자 미결제 추이
- 주문/정정취소/체결조회

주요 코드:

- `apps/open-trading-api/api-gateway-go/handlers/generated_overseas_futureoption_quote.go`
- `apps/open-trading-api/api-gateway-go/handlers/generated_overseas_futureoption_account.go`
- `apps/open-trading-api/api-gateway-go/handlers/generated_overseas_futureoption_order.go`
- `apps/open-trading-api/core-engine-rust/src/ws_generated.rs`
- `apps/open-trading-api/examples_user/overseas_futureoption/`

## 3. TradingAgents가 직접 가진 KRX OpenAPI 공식 경로

`TradingAgents`는 KRX OpenAPI 래퍼도 이미 포함한다.

핵심 파일:

- `apps/tradingagents/tradingagents/dataflows/krx_openapi.py`

여기에는 파생 일별매매정보 서비스가 등록돼 있다.

- `fut_bydd_trd`
  - 선물 일별매매정보
- `eqsfu_stk_bydd_trd`
  - 주식선물(유가) 일별매매정보
- `eqkfu_ksq_bydd_trd`
  - 주식선물(코스닥) 일별매매정보
- `opt_bydd_trd`
  - 옵션 일별매매정보
- `eqsop_bydd_trd`
  - 주식옵션(유가) 일별매매정보
- `eqkop_bydd_trd`
  - 주식옵션(코스닥) 일별매매정보

즉 `TradingAgents` 단독 기준으로도 “국장 파생 일별 거래정보”는 공식 KRX 소스에서 받을 수 있다.

## 4. 지금 실제로 어디까지 연결돼 있나

### 4.1 이미 연결된 것

- `get_market_snapshot_krx()`
  - KRX 공식 일별 스냅샷
- `get_listing_info_krx()`
  - KRX 상장 메타데이터
- `open-trading-api` 브리지 기반 국내 호가/실시간 일부
- `context-service`의 `get_short_interest_data()`
  - `open-trading-api -> KIS daily-short-sale`
  - `open-trading-api -> KIS short-sale`
  - `open-trading-api -> KIS daily-loan-trans`
  - 이 요약이 `analyst_blocks.market.short_loan_summary`로 저장되어 `TradingAgents market analyst` 프롬프트에 직접 주입됨
- `context-service`의 `get_derivatives_daily_snapshot_krx()`
  - `KRX eqsfu_stk_bydd_trd` / `eqkfu_ksq_bydd_trd`
  - `KRX eqsop_bydd_trd` / `eqkop_bydd_trd`
  - 이 요약이 `market_microstructure` 블록에 합쳐지고 `analyst_blocks.market.derivatives_summary`로 `TradingAgents market analyst` 프롬프트에 직접 주입됨
- `context-service`의 `get_domestic_futureoption_market_summary()`
  - `open-trading-api -> /api/domestic-fo/quote/display-board-top`
  - `open-trading-api -> /api/domestic-fo/quote/display-board-futures`
  - sibling `ws_generated.rs` 의 국내선물옵션 realtime family를 함께 문맥화해 `market_microstructure` 블록에 합쳐짐
- OpenDART 공시/재무/내부자 활동

### 4.2 공식 소스는 있지만 아직 더 깊게 구조화할 수 있는 것

- KIS 국내 선물옵션의 contract-level option series
- KIS 국내/해외 선물옵션 WS overlay의 세밀한 ladder/체결 통합
- KRX 파생 일별매매정보의 계약별 deeper fields

### 4.3 현재 코드에서 보이는 명확한 갭

`apps/tradingagents/tradingagents/dataflows/advanced_market_data.py`의 `get_short_interest_data()`는 여전히 국장 공매도 컨텍스트를

- “Naver Finance에 임베드된 KRX short-selling page”

기준 placeholder 성격으로 설명하고 있다.

다만 현재 `TradingAgents`의 실제 기본 분석 경로는 이 direct tool보다 `context-service` bundle을 우선 사용하므로, 메인 market prompt에는 이미 KIS 공매도/대차 요약이 들어간다.

즉 현재 구조는:

- 공식 KIS 공매도/대차 경로는 이미 저장소에 있음
- `context-service`가 이를 먼저 요약해 `TradingAgents` 시장 분석 프롬프트에 넘김
- direct tool fallback(`advanced_market_data.py`)은 아직 placeholder 성격이 남아 있음

으로 이해하는 게 정확하다.

## 5. 실무적으로 무엇을 의미하나

현재 결론은 단순하다.

1. “공식 소스가 없어서 못 한다”는 단계는 이미 지났다.
2. 대차/공매도/선물/옵션 데이터는 공식 KIS 또는 KRX에서 이미 받을 수 있다.
3. 대차/공매도 일별 요약, 공매도 상위 snapshot, KIS 국내선물옵션 보드 요약, KRX stock futures/options 일별 snapshot은 이제 `context-service -> TradingAgents market bundle`로 직접 연결됐다.
4. 남은 일은 국내/해외 선물옵션의 contract-level deeper detail과 KRX 파생 deeper field를 더 넓힐지 결정하는 것이다.

우선순위를 잡으면 보통 다음 순서가 자연스럽다.

1. 국내/해외 선물옵션의 contract-level series를 더 자동 해석할지 결정
2. 필요하면 KRX 파생 일별매매정보의 deeper field를 보조 팩트 레이어로 확장

## 6. 코드 추적 포인트

- KIS 국내주식 quote/ranking generated handlers
  - `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_stock_quote.go`
- KIS 국내선물옵션 generated handlers
  - `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_futureoption_quote.go`
  - `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_futureoption_account.go`
  - `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_futureoption_order.go`
- KIS 해외선물옵션 generated handlers
  - `apps/open-trading-api/api-gateway-go/handlers/generated_overseas_futureoption_quote.go`
  - `apps/open-trading-api/api-gateway-go/handlers/generated_overseas_futureoption_account.go`
  - `apps/open-trading-api/api-gateway-go/handlers/generated_overseas_futureoption_order.go`
- KIS 실시간 TR 정의
  - `apps/open-trading-api/core-engine-rust/src/ws_generated.rs`
- TradingAgents KRX OpenAPI 래퍼
  - `apps/tradingagents/tradingagents/dataflows/krx_openapi.py`
- 현재 `context-service` KIS 공매도/대차 연결 지점
  - `apps/context-service/service/providers/adapters/kr_microstructure.py`
  - `apps/context-service/service/providers/kr.py`
  - `apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/StockInfoHub.tsx`
- 현재 `context-service` KIS 국내선물옵션 보드 연결 지점
  - `apps/context-service/service/providers/adapters/kr_microstructure.py`
  - `apps/open-trading-api/api-gateway-go/handlers/generated_domestic_futureoption_quote.go`
- 현재 `context-service` KRX 파생 snapshot 연결 지점
  - `apps/context-service/service/providers/adapters/kr_krx.py`
  - `apps/context-service/service/providers/adapters/kr_microstructure.py`
  - `apps/context-service/service/providers/kr.py`
- 현재 direct-tool fallback placeholder 지점
  - `apps/tradingagents/tradingagents/dataflows/advanced_market_data.py`
