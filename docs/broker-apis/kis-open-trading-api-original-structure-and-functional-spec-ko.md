# KIS Open API 원본 저장소 구조도 및 상세 기능서

동결 영문판: [KIS Open API Original Repository Structure And Functional Spec](./kis-open-trading-api-original-structure-and-functional-spec.md) (2026-06-04 동결; 현행 정본은 이 문서)

> **라이브 포털 재검증 (2026-06-30, Claude):** 공식 개발자센터 `https://apiportal.koreainvestment.com/apiservice-summary` 를 headless Chrome 로 렌더해 카탈로그 구조 확인 — OAuth(접근토큰발급(P)/폐기(P)/실시간 접속키), [국내주식] 주문/계좌(주식주문(현금)·(신용)·(정정취소)…), 시세 등 본 문서 구조와 일치. **주문 코드 필드값은 repo `examples_llm/` + `tr_registry.json`(KIS 공식 GitHub 포팅분)이 1차 권위 소스**. 세션 라우팅용 확정값(2026-06-30): `order-cash` `ORD_DVSN` 00 지정가·01 시장가·05 장전시간외·06 장후시간외·07 시간외단일가, `EXCG_ID_DVSN_CD` KRX/NXT/SOR(필수), `CNDT_PRIC` 스탑지정가 조건가격 — [[order-session-routing]]에 반영·라이브 검증(APBK0952). 잔여 deep pass: 신용주문·정정취소 등 TR별 필드 전수 대조.

## 범위

이 문서는 `../open-trading-api-original` 로컬 저장소를 다룹니다. 이 저장소는 현재 프로젝트가 포팅하고 확장해 온 한국투자증권 원본 샘플 워크스페이스입니다.

주요 근거 소스는 아래와 같습니다.

| 출처 | 역할 |
| --- | --- |
| `../open-trading-api-original/README.md` | 최상위 의도, 레이아웃, 지원 도메인 |
| `../open-trading-api-original/examples_llm/` | 기능 1개당 폴더 1개 형태의 API 카탈로그 |
| `../open-trading-api-original/examples_user/` | WebSocket 헬퍼까지 묶인 사용자 지향 grouped wrapper |
| `../open-trading-api-original/examples_llm/kis_auth.py` | 공통 인증, 전송, 페이지네이션, WebSocket 런타임 |
| `../open-trading-api-original/strategy_builder/README.md` | UI 기반 전략 실행 파이프라인 |
| `../open-trading-api-original/backtester/README.md` | Lean 기반 백테스트 파이프라인 |
| `../open-trading-api-original/MCP/README.MD` | MCP 기반 AI 도구 계층 |

## 1. 빠른 요약

### 1.1 저장소의 성격

이 저장소는 단순한 API 래퍼가 아닙니다.

실제로는 아래 요소를 함께 가진 결합형 샘플 플랫폼입니다.

- 코드 우선 Open API 카탈로그
- 사용자용 grouped 예제
- legacy 참고 자료
- 마스터 데이터 유틸리티
- 시각적 전략 빌더
- 백테스터
- AI 에이전트용 MCP 도구

### 1.2 `examples_llm` 기준 기능 수

이 저장소에서 가장 분명한 호출 가능 인벤토리는 `examples_llm`입니다. 보통 각 기능이 폴더 하나, 호출 파일 하나, 체크 파일 하나 형태로 들어 있습니다.

| 카테고리 | REST | WebSocket | 합계 |
| --- | ---: | ---: | ---: |
| `auth` | 1 | 1 | 2 |
| `domestic_stock` | 130 | 25 | 155 |
| `domestic_bond` | 15 | 3 | 18 |
| `domestic_futureoption` | 23 | 20 | 43 |
| `elw` | 21 | 3 | 24 |
| `etfetn` | 5 | 1 | 6 |
| `overseas_stock` | 46 | 4 | 50 |
| `overseas_futureoption` | 31 | 4 | 35 |
| **합계** | **272** | **61** | **333** |

즉, 원본 저장소는 Kiwoom 로컬 소스셋보다 훨씬 넓은 멀티자산 표면을 노출합니다.

## 2. 저장소 구조

### 2.1 최상위 레이아웃

| 경로 | 목적 |
| --- | --- |
| `examples_llm/` | AI/코드 에이전트용 기능 단위 카탈로그 |
| `examples_user/` | 상품군 단위 묶음 예제 |
| `stocks_info/` | 마스터 데이터와 종목코드 리소스 |
| `legacy/` | 구 REST/WebSocket/Postman/VBA 샘플 |
| `strategy_builder/` | 시각적 전략 설계와 실시간 신호/주문 워크플로 |
| `backtester/` | Lean 기반 백테스트 스택 |
| `MCP/` | KIS 코드 검색 및 트레이딩용 AI 도구 연동 |
| `kis_devlp.yaml` | 환경 설정 템플릿 |
| `pyproject.toml`, `uv.lock` | Python 프로젝트 패키징 및 의존성 락 |

### 2.2 왜 이런 구조인가

최상위 README는 이 저장소가 아래 두 사용자를 동시에 겨냥한다고 설명합니다.

- 끝에서 끝까지 예제를 묶어서 보고 싶은 사람
- 작고 단일 목적 파일을 더 잘 다루는 LLM/코드 에이전트

그래서 아래 구조가 자연스럽게 생깁니다.

- `examples_llm`은 매우 잘게 쪼개짐
- `examples_user`는 상품 기준으로 묶임
- `strategy_builder`, `backtester`는 원시 샘플 옆에 함께 존재함

## 3. 표면 구조

```mermaid
flowchart TD
    A[OAuth Token<br>/oauth2/tokenP] --> B[REST 네임스페이스]
    A2[WS Approval Key<br>/oauth2/Approval] --> C[WebSocket TR ID]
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

## 4. 전송, 인증, 런타임 모델

### 4.1 환경 모델

`kis_auth.py` 기준:

- 실전 REST base는 `prod`
- 모의 REST base는 `vps`
- 실전 WebSocket base는 `ops`
- 모의 WebSocket base는 `vops`

공통 런타임 객체는 상품코드에 따라 계좌번호도 분기합니다.

- 주식 계좌
- 국내 선물옵션 계좌
- 해외 선물옵션 계좌
- 연금 계좌 계열

### 4.2 토큰 발급과 토큰 캐싱

`kis_auth.py`의 공통 인증 흐름:

- `~/KIS/config/kis_devlp.yaml`을 읽고
- 일일 access token을 `~/KIS/config/KISYYYYMMDD`에 캐시하며
- 아직 유효하면 기존 토큰을 재사용하고
- 필요할 때만 `/oauth2/tokenP`를 다시 호출합니다.

`examples_llm/auth/` 기준 대표 인증 엔드포인트:

| 함수 | URL | 비고 |
| --- | --- | --- |
| `auth_token` | `/oauth2/tokenP` | OAuth access token |
| `auth_ws_token` | `/oauth2/Approval` | WebSocket approval key |

### 4.3 공통 REST 계약

`kis_auth.py`의 `_url_fetch()`는 아래 런타임 규칙을 드러냅니다.

- base URL은 `getTREnv().my_url`
- 읽기는 기본적으로 `GET`
- 쓰기는 `postFlag=True`
- `tr_id`는 헤더로 전달
- `custtype`은 고정 `P`
- `tr_cont`는 연속조회 헤더
- 주문 무결성용 `hashkey`는 `/uapi/hashkey`를 통해 받을 수 있음

이 점은 Kiwoom과 매우 다릅니다.

- KIS는 경로가 먼저 의미를 가짐
- Kiwoom은 버킷 경로 뒤에 `api-id` 선택자가 붙는 구조임

### 4.4 공통 응답 계약

`kis_auth.py`의 `APIResp`는 다음 관례를 정규화합니다.

- 성공은 `rt_cd == "0"`
- 메시지 코드는 `msg_cd`
- 메시지 텍스트는 `msg1`
- 연속조회 정보는 HTTP 헤더에서 읽음
- 다수의 리스트형 조회는 응답 헤더 `tr_cont == "M"`일 때 다음 호출로 이어짐

### 4.5 WebSocket 런타임 모델

WebSocket 헬퍼 계층은 KIS 특유의 아래 동작을 추가합니다.

- approval-key 기반 WebSocket 인증
- 구독별 `tr_id`
- 등록/해제용 `tr_type` 헤더
- 암호화된 통보 payload를 위한 AES-CBC Base64 복호화 지원
- 내부 `open_map`, `data_map` 레지스트리
- `KISWebSocket.start()`를 통한 자동 재구독 시작

특히 체결/통보 계열에서는 이 AES 기반 복호화 경로가 중요합니다.

## 5. 네임스페이스와 기능 인벤토리

### 5.1 국내주식

`examples_llm`에서 가장 큰 카테고리는 `domestic_stock`입니다.

| 서브패스 | 개수 | 예시 |
| --- | ---: | --- |
| `quotations` | 66 | `inquire-price`, `inquire-daily-price`, `news-title`, `market-time`, `program-trade-by-stock` |
| `trading` | 23 | `order-cash`, `order-credit`, `order-rvsecncl`, `inquire-balance`, `inquire-psbl-order` |
| `ranking` | 22 | `after-hour-balance`, `market-cap`, `overtime-volume`, `volume-rank` |
| `finance` | 7 | `balance-sheet`, `income-statement`, `profit-ratio`, `growth-ratio` |
| `ksdinfo` | 12 | `dividend`, `bonus-issue`, `merger-split`, `pub-offer` |
| WebSocket | 25 | `asking_price_krx`, `asking_price_nxt`, `asking_price_total`, `ccnl_krx`, `ccnl_notice` |

눈에 띄는 점:

- 국내주식 표면은 단순 시세와 주문으로 끝나지 않습니다.
- 재무제표, 기업행위/KSD 정보, 연금 계좌 질의, NXT/통합 시세, 다양한 실시간 변형까지 포함합니다.

### 5.2 국내채권

| 서브패스 | 개수 | 예시 |
| --- | ---: | --- |
| `quotations` | 8 | `inquire-price`, `issue-info`, `search-bond-info`, `avg-unit` |
| `trading` | 7 | `buy`, `sell`, `order-rvsecncl`, `inquire-balance`, `inquire-psbl-order` |
| WebSocket | 3 | `bond_asking_price`, `bond_ccnl`, `bond_index_ccnl` |

### 5.3 국내선물옵션

| 서브패스 | 개수 | 예시 |
| --- | ---: | --- |
| `quotations` | 9 | `display-board-top`, `display-board-futures`, `display-board-callput`, `inquire-price` |
| `trading` | 14 | `order`, `order-rvsecncl`, `inquire-balance`, `inquire-daily-amount-fee` |
| WebSocket | 20 | 지수선물/옵션, 상품선물, 주식선물, KRX 야간세션, 체결통보 |

이 카테고리는 실시간 깊이가 특히 큽니다.

### 5.4 ELW

| 서브패스 | 개수 | 예시 |
| --- | ---: | --- |
| `quotations` | 16 | `indicator`, `sensitivity`, `compare-stocks`, `volatility-trend-daily` |
| `ranking` | 5 | `volume-rank`, `quick-change`, `updown-rate` |
| WebSocket | 3 | `elw_asking_price`, `elw_ccnl`, `elw_exp_ccnl` |

### 5.5 ETF/ETN

| 서브패스 | 개수 | 예시 |
| --- | ---: | --- |
| `quotations` | 5 | `inquire-price`, `inquire-component-stock-price`, `nav-comparison-*` |
| WebSocket | 1 | `etf_nav_trend` |

### 5.6 해외주식

| 네임스페이스 | 개수 | 예시 |
| --- | ---: | --- |
| `/uapi/overseas-price/v1/quotations` | 17 | `price`, `price-detail`, `dailyprice`, `news-title`, `inquire-search` |
| `/uapi/overseas-stock/v1/trading` | 18 | `order`, `order-rvsecncl`, `inquire-balance`, `inquire-ccnl`, `inquire-psamount` |
| `/uapi/overseas-stock/v1/ranking` | 10 | `market-cap`, `trade-vol`, `volume-surge`, `updown-rate` |
| WebSocket | 4 | `asking_price`, `delayed_asking_price_asia`, `delayed_ccnl`, `ccnl_notice` |

이 카테고리는 시장데이터와 트레이딩 네임스페이스를 `overseas-price`와 `overseas-stock`으로 명시적으로 분리합니다.

### 5.7 해외선물옵션

| 서브패스 | 개수 | 예시 |
| --- | ---: | --- |
| `quotations` | 20 | `inquire-price`, `daily-ccnl`, `market-time`, `search-contract-detail`, `stock-detail` |
| `trading` | 11 | `order`, `order-rvsecncl`, `inquire-deposit`, `inquire-unpd`, `margin-detail` |
| WebSocket | 4 | `asking_price`, `ccnl`, `order_notice`, `ccnl_notice` |

## 6. `examples_llm` vs `examples_user`

### 6.1 `examples_llm`

설계 목적:

- 기능 하나당 폴더 하나
- 최소 호출 파일
- `chk_*.py` 검사 파일
- LLM과 코드 생성기가 탐색하기 쉬운 배치

### 6.2 `examples_user`

설계 목적:

- 자산군별 grouped 모듈
- 필요 시 자산군별 grouped WebSocket 모듈
- 사람이 훑고 실행하기 쉬운 구성

즉 같은 API 표면을 두 가지 시점으로 제공합니다.

- 기능 우선 시점
- 상품 우선 시점

## 7. API를 사용하는 인접 서브시스템

### 7.1 Strategy Builder

`strategy_builder/README.md`는 아래 성격의 UI 런타임을 설명합니다.

- 시각적 전략 설계
- `.kis.yaml` export
- BUY/SELL/HOLD 신호 생성
- KIS를 통한 모의/실전 주문 실행

여기서 언급하는 백엔드 표면:

- `/api/strategies`
- `/api/strategies/execute`
- `/api/orders/execute`
- `/api/auth/*`
- `/api/market/*`

### 7.2 Backtester

`backtester/README.md`는 두 번째 런타임을 설명합니다.

- `.kis.yaml` import
- Lean 기반 백테스트
- 마스터파일 기반 심볼 검색
- 시세 수집과 준비를 위한 KIS 데이터 사용

### 7.3 MCP

`MCP/README.MD`는 두 가지 AI 표면을 제시합니다.

- KIS Code Assistant MCP: API/코드 탐색
- KIS Trading MCP: 직접 KIS API 호출

즉 이 원본 저장소는 전통적인 SDK 사용만이 아니라, 이미 AI 보조 사용을 전제로 설계돼 있습니다.

## 8. 포팅 관점에서 중요한 구조적 특성

### 8.1 이 저장소는 spec-first가 아니라 code-first다

Kiwoom 공식 워크북과 달리, 여기서는 API 대부분이 실행 가능한 샘플 파일 형태로 표현됩니다.

실무적 함의:

- 최선의 인벤토리 소스는 폴더 트리 자체
- 기능 수는 호출 가능 폴더 수에서 나옴
- 전송 동작은 `kis_auth.py`가 가장 잘 보여 줌

### 8.2 KIS는 시장 세분화가 훨씬 풍부하다

샘플 트리를 따라가면 아래 지원이 명시적으로 드러납니다.

- `KRX`, `NXT`, 통합 국내주식
- 국내채권
- 야간세션을 포함한 국내선물옵션
- 아시아 지연호가를 포함한 해외주식
- 해외선물옵션
- 연금 계좌 질의
- 재무제표 및 KSD 기업행위 데이터

### 8.3 실시간 통보는 운영적으로 더 무겁다

KIS WebSocket 통보는 암호화될 수 있으므로:

- 단순 subscribe/unsubscribe 클라이언트만으로는 부족하고
- approval-key 처리
- 시스템 메시지 파싱
- key/IV 추출
- AES-CBC 복호화

가 함께 필요합니다.

### 8.4 페이지네이션은 헤더 기반이지만 wrapper가 관리한다

샘플 파일들은 보통 아래일 때 재귀적으로 이어집니다.

- 헤더 `tr_cont == "M"`
- 다음 호출은 `"N"` continuation hop으로 전진

이 모델은 Kiwoom의 `cont-yn/next-key`처럼 전 표면에 동일한 버킷 계약으로 강하게 보이지는 않지만, KIS 샘플 곳곳에 반복적으로 나타납니다.

## 9. 결론

`../open-trading-api-original`은 아래 층위를 한 저장소에 함께 담은 다층 KIS 플랫폼으로 보는 편이 맞습니다.

- 원시 기능 카탈로그
- 사용자용 grouped 예제
- 공통 인증 및 websocket 런타임
- AI 지향 MCP 도구
- 전략 실행 UI
- 백테스트 UI

점검한 로컬 소스 기준, 호출 가능 샘플 표면만 해도 333개 기능 폴더에 이르며, 특히 아래 영역의 폭이 큽니다.

- 국내주식
- 해외주식
- 국내선물옵션
- 해외선물옵션
- 채권
- 운영형 실시간 도구

## 10. 긴급 API 변경사항 (2026-09-14 반영)

### 10.1 주식주문 (현금/신용/정정취소) 필드 `ORD_DVSN` 신규 추가
주문 유형코드(`ORD_DVSN`) 값 목록에 다음이 명시적으로 추가되었습니다.

- **KRX 애프터마켓 전용 (16:00~20:00)**: `41` (KRX애프터마켓지정가), `42` (KRX애프터마켓지정가IOC), `43` (KRX애프터마켓지정가FOK), `44` (KRX애프터마켓최유리지정가), `45` (KRX애프터마켓최유리지정가IOC), `46` (KRX애프터마켓최유리지정가FOK), `47` (KRX애프터마켓최우선지정가)
- **NXT 프리마켓 전용 (GTP: Good Till Pre-Market)**: `27` (NXT GTP지정가), `28` (NXT GTP최유리), `29` (NXT GTP최우선) *(참고: 미체결잔량은 프리마켓 종료시점 08:50에 일괄 취소됨)*

> **중요 주의사항**: 애프터마켓 거래 시 ETP(ETF/ETN) 거래는 불가합니다. KRX 애프터마켓은 정규장과 완전히 분리된 시장이므로 반드시 41~47 계열의 전용 호가 유형을 선택해야 합니다.

### 10.2 잔고/손익 조회 API 옵션 변경
* 대상 API: 주식잔고조회_실현손익[v1_국내주식-041], 주식잔고조회[v1_국내주식-006]
* `AFHR_FLPR_YN` (시간외단일가여부) 옵션 값:
  - `N`: KRX정규장종가
  - `X`: NXT
  - `Y`: KRX+NXT 통합시세

### 10.3 실시간 웹소켓(시세/체결) API 변동사항
* `H0STCNT0`, `H0UNCNT0`, `H0NXCNT0`: Output에 `MARKET_CLS_CODE` (장 구분 코드) 추가 (1:프리, 2:정규, 3:애프터, 5:종가)
* `H0UNASP0`: Output에 `ANTC_EXCH_CLS_CODE` (예상체결 거래소구분) 추가 (1: KRX, 2: NXT)
* `H0STASP0`: Output에 `MARKET_CLS_CODE` (장 구분 코드) 추가 (1:프리, 2:정규, 3:애프터, 5:종가)


## 11. 백테스트 보존 경로의 근거 (BT-P2-F4, 2026-10-23)

공식 포털: https://apiportal.koreainvestment.com/apiservice-summary . 아래는
백테스트에 남은 주석·오프라인 분류 보고용 근거이며 외부 참조 폴더를 실행 입력으로 쓰지 않는다.

- OAuth 접근토큰발급(P)의 `access_token_token_expired`는 존 없는 만료 일시 필드다.
  포털의 일시 표기와 저장소의 KST 해석 계약을 구분한다. 게이트웨이는
  `time.ParseInLocation(..., KST)`로 해석하며 파싱 실패·10분 이내 만료는 재사용하지 않는다.
  공식 필드 표: https://apiportal.koreainvestment.com/provider-doc2 .
- 해외주식 종목·지수·환율 기간별시세 `v1_해외주식-012`는
  `/uapi/overseas-price/v1/quotations/inquire-daily-chartprice`, `FHKST03030100`,
  지수 입력 예시 `.DJI`를 제공한다. 2026-10-23 공식 GitHub 원문도 대조했다:
  https://github.com/koreainvestment/open-trading-api/blob/main/examples_llm/overseas_stock/inquire_daily_chartprice/inquire_daily_chartprice.py .
- `dailyprice`의 공식 경로 분류는 이 문서 §5.6 해외 시세 표를 따른다.
  백테스트 gateway의 기존 US equity 수집 호환 경로는 410을 반환하며 외부 요청하지 않는다.
