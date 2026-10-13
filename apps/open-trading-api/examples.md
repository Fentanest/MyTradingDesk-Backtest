# KIS Open Trading API — `examples_llm` 호출 예제 분석

> 본 문서는 `examples_llm/` 폴더 내 한국투자증권(KIS) Open Trading API 호출 예제(총 332개 + 인증 2개)를 자동 분석하여 명칭·역할·작동방식을 정리한 레퍼런스입니다.


## 0. 공통 구조 (모든 예제에 적용)


### 0.1 폴더 구조


각 예제는 `examples_llm/<카테고리>/<api_name>/` 형태로 구성되며 두 개의 파일을 포함합니다.

| 파일 | 역할 |
| --- | --- |
| `<api_name>.py` | API 호출 본체 함수. REST는 `pd.DataFrame` 반환, WebSocket은 `(msg dict, columns list)` 튜플 반환. |
| `chk_<api_name>.py` | 호출 테스트(샘플 실행) 스크립트. `ka.auth()` 또는 `ka.auth_ws()` 후 위 함수를 호출하고, 결과 컬럼을 한글로 매핑해 `print` 한다. |

두 파일 모두 `sys.path.extend(['../..', '.'])` 로 상위 디렉터리의 [`kis_auth.py`](examples_llm/kis_auth.py)를 import 합니다.

### 0.2 `kis_auth.py` — 공통 인증·호출 헬퍼


`examples_llm/kis_auth.py` 는 모든 예제가 공유하는 인증/HTTP/WebSocket 헬퍼입니다.

주요 객체:

| 심볼 | 설명 |
| --- | --- |
| `auth(svr='prod', product=...)` | OAuth 접근토큰 발급(또는 캐시된 토큰 로드). 루트 `.env` 의 `KIS_*` 값을 사용하고, 토큰은 `KIS_TOKEN_DIR` 또는 기본 경로 `~/.kis/KISyyyymmdd` 에 저장. |
| `auth_ws(svr='prod', ...)` | WebSocket `approval_key` 발급. `_base_headers_ws['approval_key']` 에 보관. |
| `getTREnv()` | 앱키·시크릿·계좌·HTS ID·도메인 등을 담은 `KISEnv` namedtuple 반환. 모든 `chk_*.py` 에서 `trenv.my_acct`, `trenv.my_prod` 형태로 사용. |
| `_url_fetch(api_url, ptr_id, tr_cont, params, postFlag=False)` | REST 호출 공통 래퍼. `tr_id` 에 따라 실전(`T/J/C` 시작)→모의(`V…`) 자동 변환, `tr_cont` 헤더로 연속조회 지원. `APIResp`(성공) 또는 `APIRespError`(실패) 반환. |
| `data_fetch(tr_id, tr_type, params)` | WebSocket 구독/해지 메시지(`{header, body.input}`) 생성. `tr_type='1'` 등록, `'0'` 해제. |
| `KISWebSocket(api_url)` | WebSocket 매니저 — 다중 구독, 자동 PINGPONG 응답, AES-CBC 복호화, `on_result(ws, tr_id, df, meta)` 콜백. 최대 41개 미만 구독. |
| `APIResp` | `getBody().output / output1 / output2`, `isOK()`, `getHeader().tr_cont` 등 응답 접근자. |

### 0.3 REST 호출 패턴


```python
API_URL = "/uapi/.../endpoint"

def my_api(param1, param2, ...):
    tr_id = "TTTC0801R"   # 실전 코드. 모의면 _url_fetch 내부에서 V0801R 로 변환
    params = {"PARAM1": param1, "PARAM2": param2}
    res = ka._url_fetch(API_URL, tr_id, tr_cont='', params=params, postFlag=False)
    if res.isOK():
        return pd.DataFrame(res.getBody().output)   # 또는 output1/output2
    res.printError(API_URL)
    return pd.DataFrame()
```

- **조회(GET)**: `postFlag=False`, `tr_id` 끝자리 `R`.
- **주문(POST)**: `postFlag=True`, `tr_id` 끝자리 `U`(매수/매도/정정/취소).
- **연속조회**: 응답 헤더의 `tr_cont == 'M'` 이면 다음 페이지가 있고, 후속 호출 시 `tr_cont='N'`, `CTX_AREA_FK*/CTX_AREA_NK*` 파라미터에 직전 응답값을 그대로 넣음. 대부분의 `chk_*.py` 가 `while` 루프로 자동 페이징하며 결과 DataFrame을 누적한다.

### 0.4 WebSocket 호출 패턴


```python
def my_realtime(tr_type: str, tr_key: str) -> tuple[dict, list[str]]:
    tr_id = "H0STCNT0"            # 실시간 TR id
    params = {"tr_key": tr_key}   # 종목코드/계좌 등
    msg = ka.data_fetch(tr_id, tr_type, params)
    columns = ["MKSC_SHRN_ISCD", "STCK_CNTG_HOUR", ...]
    return msg, columns

# 사용
kws = ka.KISWebSocket(api_url='/tryitout')
kws.subscribe(request=my_realtime, data=['005930', '000660'])
kws.start(on_result=lambda ws, tr_id, df, meta: print(df))
```

- 실시간 응답은 `|` 구분, 본문은 `^` 구분 CSV 라인. `KISWebSocket.__subscriber` 가 `pd.read_csv` 로 컬럼 매핑한다.
- 체결통보(`H0STCNI0`, `H0IFCNI0`, `H0GFCNI0` 등)는 본문이 AES-CBC base64 암호화 → 시스템 응답으로 받은 `key/iv` 로 자동 복호화.

### 0.5 모의투자 자동 매핑


`ka.auth(svr='vps')` 로 인증하면 `_isPaper=True` 가 되어, REST 호출 시 `_url_fetch` 가 자동으로 첫 글자가 `T/J/C` 인 `tr_id` 를 `V` 로 바꾼다(예: `TTTC0802U → VTTC0802U`). 따라서 모든 예제는 실전 코드 기준으로 작성되어 있어도 모의투자로 그대로 동작한다.

---

## 1. 인증 (Auth)  — `auth/` (2개)

OAuth 접근토큰 및 WebSocket 접속키 발급 관련 인증 API.

### 1.1 기타

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`auth_token`](examples_llm/auth/auth_token/auth_token.py) | OAuth 접근토큰 발급 | REST | `/oauth2/tokenP` | `` |
| [`auth_ws_token`](examples_llm/auth/auth_ws_token/auth_ws_token.py) | WebSocket 웹소켓 접속키 발급 | REST | `/oauth2/Approval` | `` |


## 2. 장내채권 (Domestic Bond)  — `domestic_bond/` (18개)

국내 장내채권 주문/계좌, 기본시세, 실시간시세 API.

### 2.1 기본시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`avg_unit`](examples_llm/domestic_bond/avg_unit/avg_unit.py) | 기본시세 > 장내채권 평균단가조회 [국내채권-158] | REST | `/uapi/domestic-bond/v1/quotations/avg-unit` | `CTPF2005R` |
| [`inquire_asking_price`](examples_llm/domestic_bond/inquire_asking_price/inquire_asking_price.py) | 기본시세 > 장내채권현재가(호가) [국내주식-132] | REST | `/uapi/domestic-bond/v1/quotations/inquire-asking-price` | `FHKBJ773401C0` |
| [`inquire_ccnl`](examples_llm/domestic_bond/inquire_ccnl/inquire_ccnl.py) | 기본시세 > 장내채권현재가(체결) [국내주식-201] | REST | `/uapi/domestic-bond/v1/quotations/inquire-ccnl` | `FHKBJ773403C0` |
| [`inquire_daily_itemchartprice`](examples_llm/domestic_bond/inquire_daily_itemchartprice/inquire_daily_itemchartprice.py) | 기본시세 > 장내채권 기간별시세(일) [국내주식-159] | REST | `/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice` | `FHKBJ773701C0` |
| [`inquire_daily_price`](examples_llm/domestic_bond/inquire_daily_price/inquire_daily_price.py) | 기본시세 > 장내채권현재가(일별) [국내주식-202] | REST | `/uapi/domestic-bond/v1/quotations/inquire-daily-price` | `FHKBJ773404C0` |
| [`inquire_price`](examples_llm/domestic_bond/inquire_price/inquire_price.py) | 기본시세 > 장내채권현재가(시세) [국내주식-200] | REST | `/uapi/domestic-bond/v1/quotations/inquire-price` | `FHKBJ773400C0` |
| [`issue_info`](examples_llm/domestic_bond/issue_info/issue_info.py) | 기본시세 > 장내채권 발행정보 [국내주식-156] | REST | `/uapi/domestic-bond/v1/quotations/issue-info` | `CTPF1101R` |
| [`search_bond_info`](examples_llm/domestic_bond/search_bond_info/search_bond_info.py) | 기본시세 > 장내채권 기본조회 [국내주식-129] | REST | `/uapi/domestic-bond/v1/quotations/search-bond-info` | `CTPF1114R` |

### 2.2 실시간시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`bond_asking_price`](examples_llm/domestic_bond/bond_asking_price/bond_asking_price.py) | 실시간시세 > 일반채권 실시간호가 [실시간-053] | WS | `WebSocket` | `H0BJASP0` |
| [`bond_ccnl`](examples_llm/domestic_bond/bond_ccnl/bond_ccnl.py) | 실시간시세 > 일반채권 실시간체결가 [실시간-052] | WS | `WebSocket` | `H0BJCNT0` |
| [`bond_index_ccnl`](examples_llm/domestic_bond/bond_index_ccnl/bond_index_ccnl.py) | 실시간시세 > 채권지수 실시간체결가 [실시간-060] | WS | `WebSocket` | `H0BICNT0` |

### 2.3 주문/계좌

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`buy`](examples_llm/domestic_bond/buy/buy.py) | 주문/계좌 > 장내채권 매수주문 [국내주식-124] | REST | `/uapi/domestic-bond/v1/trading/buy` | `TTTC0952U` |
| [`inquire_balance`](examples_llm/domestic_bond/inquire_balance/inquire_balance.py) | 주문/계좌 > 장내채권 잔고조회 [국내주식-198] | REST | `/uapi/domestic-bond/v1/trading/inquire-balance` | `CTSC8407R` |
| [`inquire_daily_ccld`](examples_llm/domestic_bond/inquire_daily_ccld/inquire_daily_ccld.py) | 주문/계좌 > 장내채권 일별체결조회 [국내주식-127] | REST | `/uapi/domestic-bond/v1/trading/inquire-daily-ccld` | `CTSC8013R` |
| [`inquire_psbl_order`](examples_llm/domestic_bond/inquire_psbl_order/inquire_psbl_order.py) | 주문/계좌 > 장내채권 매수가능조회 [국내주식-199] | REST | `/uapi/domestic-bond/v1/trading/inquire-psbl-order` | `TTTC8910R` |
| [`inquire_psbl_rvsecncl`](examples_llm/domestic_bond/inquire_psbl_rvsecncl/inquire_psbl_rvsecncl.py) | 주문/계좌 > 채권정정취소가능주문조회 [국내주식-126] | REST | `/uapi/domestic-bond/v1/trading/inquire-psbl-rvsecncl` | `CTSC8035R` |
| [`order_rvsecncl`](examples_llm/domestic_bond/order_rvsecncl/order_rvsecncl.py) | 주문/계좌 > 장내채권 정정취소주문 [국내주식-125] | REST | `/uapi/domestic-bond/v1/trading/order-rvsecncl` | `TTTC0953U` |
| [`sell`](examples_llm/domestic_bond/sell/sell.py) | 주문/계좌 > 장내채권 매도주문 [국내주식-123] | REST | `/uapi/domestic-bond/v1/trading/sell` | `TTTC0958U` |


## 3. 국내선물옵션 (Domestic Futures & Options)  — `domestic_futureoption/` (43개)

국내 선물·옵션(지수/상품/야간) 주문/계좌, 시세, 호가, 실시간 체결/호가/통보 API.

### 3.1 기본시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`display_board_callput`](examples_llm/domestic_futureoption/display_board_callput/display_board_callput.py) | 기본시세 > 국내옵션전광판_콜풋[국내선물-022] | REST | `/uapi/domestic-futureoption/v1/quotations/display-board-callput` | `FHPIF05030100` |
| [`display_board_futures`](examples_llm/domestic_futureoption/display_board_futures/display_board_futures.py) | 기본시세 > 국내옵션전광판_선물[국내선물-023] | REST | `/uapi/domestic-futureoption/v1/quotations/display-board-futures` | `FHPIF05030200` |
| [`display_board_option_list`](examples_llm/domestic_futureoption/display_board_option_list/display_board_option_list.py) | 기본시세 > 국내옵션전광판_옵션월물리스트[국내선물-020] | REST | `/uapi/domestic-futureoption/v1/quotations/display-board-option-list` | `FHPIO056104C0` |
| [`display_board_top`](examples_llm/domestic_futureoption/display_board_top/display_board_top.py) | 기본시세 > 국내선물 기초자산 시세[국내선물-021] | REST | `/uapi/domestic-futureoption/v1/quotations/display-board-top` | `FHPIF05030000` |
| [`exp_price_trend`](examples_llm/domestic_futureoption/exp_price_trend/exp_price_trend.py) | 기본시세 > 선물옵션 일중예상체결추이[국내선물-018] | REST | `/uapi/domestic-futureoption/v1/quotations/exp-price-trend` | `FHPIF05110100` |
| [`inquire_asking_price`](examples_llm/domestic_futureoption/inquire_asking_price/inquire_asking_price.py) | 기본시세 > 선물옵션 시세호가[v1_국내선물-007] | REST | `/uapi/domestic-futureoption/v1/quotations/inquire-asking-price` | `FHMIF10010000` |
| [`inquire_daily_fuopchartprice`](examples_llm/domestic_futureoption/inquire_daily_fuopchartprice/inquire_daily_fuopchartprice.py) | 기본시세 > 선물옵션기간별시세(일/주/월/년)[v1_국내선물-008] | REST | `/uapi/domestic-futureoption/v1/quotations/inquire-daily-fuopchartprice` | `FHKIF03020100` |
| [`inquire_price`](examples_llm/domestic_futureoption/inquire_price/inquire_price.py) | 기본시세 > 선물옵션 시세[v1_국내선물-006] | REST | `/uapi/domestic-futureoption/v1/quotations/inquire-price` | `FHMIF10000000` |
| [`inquire_time_fuopchartprice`](examples_llm/domestic_futureoption/inquire_time_fuopchartprice/inquire_time_fuopchartprice.py) | 기본시세 > 선물옵션 분봉조회[v1_국내선물-012] | REST | `/uapi/domestic-futureoption/v1/quotations/inquire-time-fuopchartprice` | `FHKIF03020200` |

### 3.2 실시간시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`commodity_futures_realtime_conclusion`](examples_llm/domestic_futureoption/commodity_futures_realtime_conclusion/commodity_futures_realtime_conclusion.py) | 실시간시세 > 상품선물 실시간체결가[실시간-022] | WS | `WebSocket` | `H0CFCNT0` |
| [`commodity_futures_realtime_quote`](examples_llm/domestic_futureoption/commodity_futures_realtime_quote/commodity_futures_realtime_quote.py) | 실시간시세 > 상품선물 실시간호가[실시간-023] | WS | `WebSocket` | `H0CFASP0` |
| [`fuopt_ccnl_notice`](examples_llm/domestic_futureoption/fuopt_ccnl_notice/fuopt_ccnl_notice.py) | 실시간시세 > 선물옵션 실시간체결통보[실시간-012] | WS | `WebSocket` | `H0IFCNI0` |
| [`futures_exp_ccnl`](examples_llm/domestic_futureoption/futures_exp_ccnl/futures_exp_ccnl.py) | 실시간시세 > 주식선물 실시간예상체결 [실시간-031] | WS | `WebSocket` | `H0ZFANC0` |
| [`index_futures_realtime_conclusion`](examples_llm/domestic_futureoption/index_futures_realtime_conclusion/index_futures_realtime_conclusion.py) | 실시간시세 > 지수선물 실시간체결가[실시간-010] | WS | `WebSocket` | `H0IFCNT0` |
| [`index_futures_realtime_quote`](examples_llm/domestic_futureoption/index_futures_realtime_quote/index_futures_realtime_quote.py) | 실시간시세 > 지수선물 실시간호가[실시간-011] | WS | `WebSocket` | `H0IFASP0` |
| [`index_option_realtime_conclusion`](examples_llm/domestic_futureoption/index_option_realtime_conclusion/index_option_realtime_conclusion.py) | 실시간시세 > 지수옵션 실시간체결가[실시간-014] | WS | `WebSocket` | `H0IOCNT0` |
| [`index_option_realtime_quote`](examples_llm/domestic_futureoption/index_option_realtime_quote/index_option_realtime_quote.py) | 실시간시세 > 지수옵션 실시간호가[실시간-015] | WS | `WebSocket` | `H0IOASP0` |
| [`krx_ngt_futures_asking_price`](examples_llm/domestic_futureoption/krx_ngt_futures_asking_price/krx_ngt_futures_asking_price.py) | 실시간시세 > KRX야간선물 실시간호가 [실시간-065] | WS | `WebSocket` | `H0MFASP0` |
| [`krx_ngt_futures_ccnl`](examples_llm/domestic_futureoption/krx_ngt_futures_ccnl/krx_ngt_futures_ccnl.py) | 실시간시세 > KRX야간선물 실시간종목체결 [실시간-064] | WS | `WebSocket` | `H0MFCNT0` |
| [`krx_ngt_futures_ccnl_notice`](examples_llm/domestic_futureoption/krx_ngt_futures_ccnl_notice/krx_ngt_futures_ccnl_notice.py) | 실시간시세 > KRX야간선물 실시간체결통보 [실시간-066] | WS | `WebSocket` | `H0MFCNI0` |
| [`krx_ngt_option_asking_price`](examples_llm/domestic_futureoption/krx_ngt_option_asking_price/krx_ngt_option_asking_price.py) | 실시간시세 > KRX야간옵션 실시간호가 [실시간-033] | WS | `WebSocket` | `H0EUASP0` |
| [`krx_ngt_option_ccnl`](examples_llm/domestic_futureoption/krx_ngt_option_ccnl/krx_ngt_option_ccnl.py) | 실시간시세 > KRX야간옵션 실시간체결가 [실시간-032] | WS | `WebSocket` | `H0EUCNT0` |
| [`krx_ngt_option_exp_ccnl`](examples_llm/domestic_futureoption/krx_ngt_option_exp_ccnl/krx_ngt_option_exp_ccnl.py) | 실시간시세 > KRX야간옵션실시간예상체결 [실시간-034] | WS | `WebSocket` | `H0EUANC0` |
| [`krx_ngt_option_notice`](examples_llm/domestic_futureoption/krx_ngt_option_notice/krx_ngt_option_notice.py) | 실시간시세 > KRX야간옵션실시간체결통보 [실시간-067] | WS | `WebSocket` | `H0EUCNI0` |
| [`option_exp_ccnl`](examples_llm/domestic_futureoption/option_exp_ccnl/option_exp_ccnl.py) | 실시간시세 > 주식옵션 실시간예상체결 [실시간-046] | WS | `WebSocket` | `H0ZOANC0` |
| [`stock_futures_realtime_conclusion`](examples_llm/domestic_futureoption/stock_futures_realtime_conclusion/stock_futures_realtime_conclusion.py) | 실시간시세 > 주식선물 실시간체결가 [실시간-029] | WS | `WebSocket` | `H0ZFCNT0` |
| [`stock_futures_realtime_quote`](examples_llm/domestic_futureoption/stock_futures_realtime_quote/stock_futures_realtime_quote.py) | 실시간시세 > 주식선물 실시간호가 [실시간-030] | WS | `WebSocket` | `H0ZFASP0` |
| [`stock_option_asking_price`](examples_llm/domestic_futureoption/stock_option_asking_price/stock_option_asking_price.py) | 실시간시세 > 주식옵션 실시간호가 [실시간-045] | WS | `WebSocket` | `H0ZOASP0` |
| [`stock_option_ccnl`](examples_llm/domestic_futureoption/stock_option_ccnl/stock_option_ccnl.py) | 실시간시세 > 주식옵션 실시간체결가 [실시간-044] | WS | `WebSocket` | `H0ZOCNT0` |

### 3.3 주문/계좌

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`inquire_balance`](examples_llm/domestic_futureoption/inquire_balance/inquire_balance.py) | 주문/계좌 > 선물옵션 잔고현황[v1_국내선물-004] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-balance` | `CTFO6118R` |
| [`inquire_balance_settlement_pl`](examples_llm/domestic_futureoption/inquire_balance_settlement_pl/inquire_balance_settlement_pl.py) | 주문/계좌 > 선물옵션 잔고정산손익내역[v1_국내선물-013] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-balance-settlement-pl` | `CTFO6117R` |
| [`inquire_balance_valuation_pl`](examples_llm/domestic_futureoption/inquire_balance_valuation_pl/inquire_balance_valuation_pl.py) | 주문/계좌 > 선물옵션 잔고평가손익내역[v1_국내선물-015] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-balance-valuation-pl` | `CTFO6159R` |
| [`inquire_ccnl`](examples_llm/domestic_futureoption/inquire_ccnl/inquire_ccnl.py) | 주문/계좌 > 선물옵션 주문체결내역조회[v1_국내선물-003] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-ccnl` | `TTTO5201R` |
| [`inquire_ccnl_bstime`](examples_llm/domestic_futureoption/inquire_ccnl_bstime/inquire_ccnl_bstime.py) | 주문/계좌 > 선물옵션 기준일체결내역[v1_국내선물-016] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-ccnl-bstime` | `CTFO5139R` |
| [`inquire_daily_amount_fee`](examples_llm/domestic_futureoption/inquire_daily_amount_fee/inquire_daily_amount_fee.py) | 주문/계좌 > 선물옵션기간약정수수료일별[v1_국내선물-017] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-daily-amount-fee` | `CTFO6119R` |
| [`inquire_deposit`](examples_llm/domestic_futureoption/inquire_deposit/inquire_deposit.py) | 주문/계좌 > 선물옵션 총자산현황[v1_국내선물-014] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-deposit` | `CTRP6550R` |
| [`inquire_ngt_balance`](examples_llm/domestic_futureoption/inquire_ngt_balance/inquire_ngt_balance.py) | 주문/계좌 > (야간)선물옵션 잔고현황 [국내선물-010] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-ngt-balance` | `CTFN6118R` |
| [`inquire_ngt_ccnl`](examples_llm/domestic_futureoption/inquire_ngt_ccnl/inquire_ngt_ccnl.py) | 주문/계좌 > (야간)선물옵션 주문체결 내역조회 [국내선물-009] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-ngt-ccnl` | `STTN5201R` |
| [`inquire_psbl_ngt_order`](examples_llm/domestic_futureoption/inquire_psbl_ngt_order/inquire_psbl_ngt_order.py) | 주문/계좌 > (야간)선물옵션 주문가능 조회 [국내선물-011] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-psbl-ngt-order` | `STTN5105R` |
| [`inquire_psbl_order`](examples_llm/domestic_futureoption/inquire_psbl_order/inquire_psbl_order.py) | 주문/계좌 > 선물옵션 주문가능[v1_국내선물-005] | REST | `/uapi/domestic-futureoption/v1/trading/inquire-psbl-order` | `TTTO5105R` |
| [`ngt_margin_detail`](examples_llm/domestic_futureoption/ngt_margin_detail/ngt_margin_detail.py) | 주문/계좌 > (야간)선물옵션 증거금 상세 [국내선물-024] | REST | `/uapi/domestic-futureoption/v1/trading/ngt-margin-detail` | `CTFN7107R` |
| [`order`](examples_llm/domestic_futureoption/order/order.py) | 주문/계좌 > 선물옵션 주문[v1_국내선물-001] | REST | `/uapi/domestic-futureoption/v1/trading/order` | `TTTO1101U` |
| [`order_rvsecncl`](examples_llm/domestic_futureoption/order_rvsecncl/order_rvsecncl.py) | 주문/계좌 > 선물옵션 정정취소주문[v1_국내선물-002] | REST | `/uapi/domestic-futureoption/v1/trading/order-rvsecncl` | `TTTO1103U` |


## 4. 국내주식 (Domestic Stock)  — `domestic_stock/` (156개)

국내주식(KRX/NXT/통합), 업종, ETF/ETN, ELW, 시장 통계, 신용/대차/공매도, 호가/체결/주문, 실시간 데이터 등 가장 광범위한 카테고리.

### 4.1 ELW시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`inquire_elw_price`](examples_llm/domestic_stock/inquire_elw_price/inquire_elw_price.py) | ELW시세 > ELW 현재가 시세 [v1_국내주식-014] | REST | `/uapi/domestic-stock/v1/quotations/inquire-elw-price` | `FHKEW15010000` |

### 4.2 국내주식

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`overtime_volume`](examples_llm/domestic_stock/overtime_volume/overtime_volume.py) | 국내주식 > 국내주식 시간외거래량순위[국내주식-139] | REST | `/uapi/domestic-stock/v1/ranking/overtime-volume` | `FHPST02350000` |

### 4.3 기본시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`after_hour_balance`](examples_llm/domestic_stock/after_hour_balance/after_hour_balance.py) | 기본시세 > 국내주식 시간외잔량 순위[v1_국내주식-093] | REST | `/uapi/domestic-stock/v1/ranking/after-hour-balance` | `FHPST01760000` |
| [`exp_closing_price`](examples_llm/domestic_stock/exp_closing_price/exp_closing_price.py) | 기본시세 > 국내주식 장마감 예상체결가[국내주식-120] | REST | `/uapi/domestic-stock/v1/quotations/exp-closing-price` | `FHKST117300C0` |
| [`frgnmem_trade_trend`](examples_llm/domestic_stock/frgnmem_trade_trend/frgnmem_trade_trend.py) | 기본시세 > 회원사 실 시간 매매동향(틱)[국내주식-163] | REST | `/uapi/domestic-stock/v1/quotations/frgnmem-trade-trend` | `FHPST04320000` |
| [`inquire_asking_price_exp_ccn`](examples_llm/domestic_stock/inquire_asking_price_exp_ccn/inquire_asking_price_exp_ccn.py) | 기본시세 > 주식현재가 호가/예상체결[v1_국내주식-011] | REST | `/uapi/domestic-stock/v1/quotations/inquire-asking-price-exp-ccn` | `FHKST01010200` |
| [`inquire_ccnl`](examples_llm/domestic_stock/inquire_ccnl/inquire_ccnl.py) | 기본시세 > 주식현재가 체결[v1_국내주식-009] | REST | `/uapi/domestic-stock/v1/quotations/inquire-ccnl` | `FHKST01010300` |
| [`inquire_daily_indexchartprice`](examples_llm/domestic_stock/inquire_daily_indexchartprice/inquire_daily_indexchartprice.py) | 기본시세 > 국내주식업종기간별시세(일_주_월_년)[v1_국내주식-021] | REST | `/uapi/domestic-stock/v1/quotations/inquire-daily-indexchartprice` | `FHKUP03500100` |
| [`inquire_daily_itemchartprice`](examples_llm/domestic_stock/inquire_daily_itemchartprice/inquire_daily_itemchartprice.py) | 기본시세 > 국내주식기간별시세(일/주/월/년)[v1_국내주식-016] | REST | `/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice` | `FHKST03010100` |
| [`inquire_daily_overtimeprice`](examples_llm/domestic_stock/inquire_daily_overtimeprice/inquire_daily_overtimeprice.py) | 기본시세 > 주식현재가 시간외일자별주가[v1_국내주식-026] | REST | `/uapi/domestic-stock/v1/quotations/inquire-daily-overtimeprice` | `FHPST02320000` |
| [`inquire_daily_price`](examples_llm/domestic_stock/inquire_daily_price/inquire_daily_price.py) | 기본시세 > 주식현재가 일자별[v1_국내주식-010] | REST | `/uapi/domestic-stock/v1/quotations/inquire-daily-price` | `FHKST01010400` |
| [`inquire_investor`](examples_llm/domestic_stock/inquire_investor/inquire_investor.py) | 기본시세 > 주식현재가 투자자[v1_국내주식-012] | REST | `/uapi/domestic-stock/v1/quotations/inquire-investor` | `FHKST01010900` |
| [`inquire_member`](examples_llm/domestic_stock/inquire_member/inquire_member.py) | 기본시세 > 주식현재가 회원사[v1_국내주식-013] | REST | `/uapi/domestic-stock/v1/quotations/inquire-member` | `FHKST01010600` |
| [`inquire_overtime_asking_price`](examples_llm/domestic_stock/inquire_overtime_asking_price/inquire_overtime_asking_price.py) | 기본시세 > 국내주식 시간외호가[국내주식-077] | REST | `/uapi/domestic-stock/v1/quotations/inquire-overtime-asking-price` | `FHPST02300400` |
| [`inquire_overtime_price`](examples_llm/domestic_stock/inquire_overtime_price/inquire_overtime_price.py) | 기본시세 > 국내주식 시간외현재가[국내주식-076] | REST | `/uapi/domestic-stock/v1/quotations/inquire-overtime-price` | `FHPST02300000` |
| [`inquire_price`](examples_llm/domestic_stock/inquire_price/inquire_price.py) | 기본시세 > 주식현재가 시세[v1_국내주식-008] | REST | `/uapi/domestic-stock/v1/quotations/inquire-price` | `FHKST01010100` |
| [`inquire_price_2`](examples_llm/domestic_stock/inquire_price_2/inquire_price_2.py) | 기본시세 > 주식현재가 시세2[v1_국내주식-054] | REST | `/uapi/domestic-stock/v1/quotations/inquire-price-2` | `FHPST01010000` |
| [`inquire_time_dailychartprice`](examples_llm/domestic_stock/inquire_time_dailychartprice/inquire_time_dailychartprice.py) | 기본시세 > 주식일별분봉조회 [국내주식-213] | REST | `/uapi/domestic-stock/v1/quotations/inquire-time-dailychartprice` | `FHKST03010230` |
| [`inquire_time_indexchartprice`](examples_llm/domestic_stock/inquire_time_indexchartprice/inquire_time_indexchartprice.py) | 기본시세 > 업종 분봉조회[v1_국내주식-045] | REST | `/uapi/domestic-stock/v1/quotations/inquire-time-indexchartprice` | `FHKUP03500200` |
| [`inquire_time_itemchartprice`](examples_llm/domestic_stock/inquire_time_itemchartprice/inquire_time_itemchartprice.py) | 기본시세 > 주식당일분봉조회[v1_국내주식-022] | REST | `/uapi/domestic-stock/v1/quotations/inquire-time-itemchartprice` | `FHKST03010200` |
| [`inquire_time_itemconclusion`](examples_llm/domestic_stock/inquire_time_itemconclusion/inquire_time_itemconclusion.py) | 기본시세 > 주식현재가 당일시간대별체결[v1_국내주식-023] | REST | `/uapi/domestic-stock/v1/quotations/inquire-time-itemconclusion` | `FHPST01060000` |
| [`inquire_time_overtimeconclusion`](examples_llm/domestic_stock/inquire_time_overtimeconclusion/inquire_time_overtimeconclusion.py) | 기본시세 > 주식현재가 시간외시간별체결[v1_국내주식-025] | REST | `/uapi/domestic-stock/v1/quotations/inquire-time-overtimeconclusion` | `FHPST02310000` |
| [`inquire_vi_status`](examples_llm/domestic_stock/inquire_vi_status/inquire_vi_status.py) | 기본시세 > 변동성완화장치(VI) 현황[v1_국내주식-055] | REST | `/uapi/domestic-stock/v1/quotations/inquire-vi-status` | `FHPST01390000` |
| [`quote_balance`](examples_llm/domestic_stock/quote_balance/quote_balance.py) | 기본시세 > 국내주식 호가잔량 순위[국내주식-089] | REST | `/uapi/domestic-stock/v1/ranking/quote-balance` | `FHPST01720000` |

### 4.4 순위분석

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`bulk_trans_num`](examples_llm/domestic_stock/bulk_trans_num/bulk_trans_num.py) | 순위분석 > 국내주식 대량체결건수 상위[국내주식-107] | REST | `/uapi/domestic-stock/v1/ranking/bulk-trans-num` | `FHKST190900C0` |
| [`credit_balance`](examples_llm/domestic_stock/credit_balance/credit_balance.py) | 순위분석 > 국내주식 신용잔고 상위 [국내주식-109] | REST | `/uapi/domestic-stock/v1/ranking/credit-balance` | `FHKST17010000` |
| [`disparity`](examples_llm/domestic_stock/disparity/disparity.py) | 순위분석 > 국내주식 이격도 순위 [v1_국내주식-095] | REST | `/uapi/domestic-stock/v1/ranking/disparity` | `FHPST01780000` |
| [`dividend_rate`](examples_llm/domestic_stock/dividend_rate/dividend_rate.py) | 순위분석 > 국내주식 배당률 상위[국내주식-106] | REST | `/uapi/domestic-stock/v1/ranking/dividend-rate` | `HHKDB13470100` |
| [`exp_trans_updown`](examples_llm/domestic_stock/exp_trans_updown/exp_trans_updown.py) | 순위분석 > 국내주식 예상체결 상승_하락상위[v1_국내주식-103] | REST | `/uapi/domestic-stock/v1/ranking/exp-trans-updown` | `FHPST01820000` |
| [`finance_ratio`](examples_llm/domestic_stock/finance_ratio/finance_ratio.py) | 순위분석 > 국내주식 재무비율 순위[v1_국내주식-092] | REST | `/uapi/domestic-stock/v1/ranking/finance-ratio` | `FHPST01750000` |
| [`fluctuation`](examples_llm/domestic_stock/fluctuation/fluctuation.py) | 순위분석 > 등락률 순위[v1_국내주식-088] | REST | `/uapi/domestic-stock/v1/ranking/fluctuation` | `FHPST01700000` |
| [`hts_top_view`](examples_llm/domestic_stock/hts_top_view/hts_top_view.py) | 순위분석 > HTS조회상위20종목[국내주식-214] | REST | `/uapi/domestic-stock/v1/ranking/hts-top-view` | `HHMCM000100C0` |
| [`market_cap`](examples_llm/domestic_stock/market_cap/market_cap.py) | 순위분석 > 국내주식 시가총액 상위 [v1_국내주식-091] | REST | `/uapi/domestic-stock/v1/ranking/market-cap` | `FHPST01740000` |
| [`market_value`](examples_llm/domestic_stock/market_value/market_value.py) | 순위분석 > 국내주식 시장가치 순위[v1_국내주식-096] | REST | `/uapi/domestic-stock/v1/ranking/market-value` | `FHPST01790000` |
| [`near_new_highlow`](examples_llm/domestic_stock/near_new_highlow/near_new_highlow.py) | 순위분석 > 국내주식 신고_신저근접종목 상위[v1_국내주식-105] | REST | `/uapi/domestic-stock/v1/ranking/near-new-highlow` | `FHPST01870000` |
| [`overtime_fluctuation`](examples_llm/domestic_stock/overtime_fluctuation/overtime_fluctuation.py) | 순위분석 > 국내주식 시간외등락율순위[국내주식-138] | REST | `/uapi/domestic-stock/v1/ranking/overtime-fluctuation` | `FHPST02340000` |
| [`prefer_disparate_ratio`](examples_llm/domestic_stock/prefer_disparate_ratio/prefer_disparate_ratio.py) | 순위분석 > 국내주식 우선주_괴리율 상위[v1_국내주식-094] | REST | `/uapi/domestic-stock/v1/ranking/prefer-disparate-ratio` | `FHPST01770000` |
| [`profit_asset_index`](examples_llm/domestic_stock/profit_asset_index/profit_asset_index.py) | 순위분석 > 국내주식 수익자산지표 순위[v1_국내주식-090] | REST | `/uapi/domestic-stock/v1/ranking/profit-asset-index` | `FHPST01730000` |
| [`short_sale`](examples_llm/domestic_stock/short_sale/short_sale.py) | 순위분석 > 국내주식 공매도 상위종목[국내주식-133] | REST | `/uapi/domestic-stock/v1/ranking/short-sale` | `FHPST04820000` |
| [`top_interest_stock`](examples_llm/domestic_stock/top_interest_stock/top_interest_stock.py) | 순위분석 > 국내주식 관심종목등록 상위[v1_국내주식-102] | REST | `/uapi/domestic-stock/v1/ranking/top-interest-stock` | `FHPST01800000` |
| [`traded_by_company`](examples_llm/domestic_stock/traded_by_company/traded_by_company.py) | 순위분석 > 국내주식 당사매매종목 상위[v1_국내주식-104] | REST | `/uapi/domestic-stock/v1/ranking/traded-by-company` | `FHPST01860000` |
| [`volume_power`](examples_llm/domestic_stock/volume_power/volume_power.py) | 순위분석 > 국내주식 체결강도 상위[v1_국내주식-101] | REST | `/uapi/domestic-stock/v1/ranking/volume-power` | `FHPST01680000` |
| [`volume_rank`](examples_llm/domestic_stock/volume_rank/volume_rank.py) | 순위분석 > 거래량순위[v1_국내주식-047] | REST | `/uapi/domestic-stock/v1/quotations/volume-rank` | `FHPST01710000` |

### 4.5 시세분석

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`capture_uplowprice`](examples_llm/domestic_stock/capture_uplowprice/capture_uplowprice.py) | 시세분석 > 국내주식 상하한가 포착 [국내주식-190] | REST | `/uapi/domestic-stock/v1/quotations/capture-uplowprice` | `FHKST130000C0` |
| [`comp_program_trade_daily`](examples_llm/domestic_stock/comp_program_trade_daily/comp_program_trade_daily.py) | 시세분석 > 프로그램매매 종합현황(일별)[국내주식-115] | REST | `/uapi/domestic-stock/v1/quotations/comp-program-trade-daily` | `FHPPG04600001` |
| [`comp_program_trade_today`](examples_llm/domestic_stock/comp_program_trade_today/comp_program_trade_today.py) | 시세분석 > 프로그램매매 종합현황(시간) [국내주식-114] | REST | `/uapi/domestic-stock/v1/quotations/comp-program-trade-today` | `FHPPG04600101` |
| [`daily_credit_balance`](examples_llm/domestic_stock/daily_credit_balance/daily_credit_balance.py) | 시세분석 > 국내주식 신용잔고 일별추이[국내주식-110] | REST | `/uapi/domestic-stock/v1/quotations/daily-credit-balance` | `FHPST04760000` |
| [`daily_loan_trans`](examples_llm/domestic_stock/daily_loan_trans/daily_loan_trans.py) | 시세분석 > 종목별 일별 대차거래추이 [국내주식-135] | REST | `/uapi/domestic-stock/v1/quotations/daily-loan-trans` | `HHPST074500C0` |
| [`daily_short_sale`](examples_llm/domestic_stock/daily_short_sale/daily_short_sale.py) | 시세분석 > 국내주식 공매도 일별추이[국내주식-134] | REST | `/uapi/domestic-stock/v1/quotations/daily-short-sale` | `FHPST04830000` |
| [`exp_price_trend`](examples_llm/domestic_stock/exp_price_trend/exp_price_trend.py) | 시세분석 > 국내주식 예상체결가 추이[국내주식-118] | REST | `/uapi/domestic-stock/v1/quotations/exp-price-trend` | `FHPST01810000` |
| [`foreign_institution_total`](examples_llm/domestic_stock/foreign_institution_total/foreign_institution_total.py) | 시세분석 > 국내기관_외국인 매매종목가집계[국내주식-037] | REST | `/uapi/domestic-stock/v1/quotations/foreign-institution-total` | `FHPTJ04400000` |
| [`frgnmem_pchs_trend`](examples_llm/domestic_stock/frgnmem_pchs_trend/frgnmem_pchs_trend.py) | 시세분석 > 종목별 외국계 순매수추이 [국내주식-164] | REST | `/uapi/domestic-stock/v1/quotations/frgnmem-pchs-trend` | `FHKST644400C0` |
| [`frgnmem_trade_estimate`](examples_llm/domestic_stock/frgnmem_trade_estimate/frgnmem_trade_estimate.py) | 시세분석 > 외국계 매매종목 가집계 [국내주식-161] | REST | `/uapi/domestic-stock/v1/quotations/frgnmem-trade-estimate` | `FHKST644100C0` |
| [`inquire_daily_trade_volume`](examples_llm/domestic_stock/inquire_daily_trade_volume/inquire_daily_trade_volume.py) | 시세분석 > 종목별일별매수매도체결량 [v1_국내주식-056] | REST | `/uapi/domestic-stock/v1/quotations/inquire-daily-trade-volume` | `FHKST03010800` |
| [`inquire_investor_daily_by_market`](examples_llm/domestic_stock/inquire_investor_daily_by_market/inquire_investor_daily_by_market.py) | 시세분석 > 시장별 투자자매매동향(일별) [국내주식-075] | REST | `/uapi/domestic-stock/v1/quotations/inquire-investor-daily-by-market` | `FHPTJ04040000` |
| [`inquire_investor_time_by_market`](examples_llm/domestic_stock/inquire_investor_time_by_market/inquire_investor_time_by_market.py) | 시세분석 > 시장별 투자자매매동향(시세)[v1_국내주식-074] | REST | `/uapi/domestic-stock/v1/quotations/inquire-investor-time-by-market` | `FHPTJ04030000` |
| [`inquire_member_daily`](examples_llm/domestic_stock/inquire_member_daily/inquire_member_daily.py) | 시세분석 > 주식현재가 회원사 종목매매동향 [국내주식-197] | REST | `/uapi/domestic-stock/v1/quotations/inquire-member-daily` | `FHPST04540000` |
| [`intstock_grouplist`](examples_llm/domestic_stock/intstock_grouplist/intstock_grouplist.py) | 시세분석 > 관심종목 그룹조회 [국내주식-204] | REST | `/uapi/domestic-stock/v1/quotations/intstock-grouplist` | `HHKCM113004C7` |
| [`intstock_multprice`](examples_llm/domestic_stock/intstock_multprice/intstock_multprice.py) | 시세분석 > 관심종목(멀티종목) 시세조회 [국내주식-205] | REST | `/uapi/domestic-stock/v1/quotations/intstock-multprice` | `FHKST11300006` |
| [`intstock_stocklist_by_group`](examples_llm/domestic_stock/intstock_stocklist_by_group/intstock_stocklist_by_group.py) | 시세분석 > 관심종목 그룹별 종목조회 [국내주식-203] | REST | `/uapi/domestic-stock/v1/quotations/intstock-stocklist-by-group` | `HHKCM113004C6` |
| [`investor_program_trade_today`](examples_llm/domestic_stock/investor_program_trade_today/investor_program_trade_today.py) | 시세분석 > 프로그램매매 투자자매매동향(당일) [국내주식-116] | REST | `/uapi/domestic-stock/v1/quotations/investor-program-trade-today` | `HHPPG046600C1` |
| [`investor_trade_by_stock_daily`](examples_llm/domestic_stock/investor_trade_by_stock_daily/investor_trade_by_stock_daily.py) | 시세분석  > 종목별 투자자매매동향(일별)[종목별 투자자매매동향(일별)] | REST | `/uapi/domestic-stock/v1/quotations/investor-trade-by-stock-daily` | `FHPTJ04160001` |
| [`investor_trend_estimate`](examples_llm/domestic_stock/investor_trend_estimate/investor_trend_estimate.py) | 시세분석 > 종목별 외인기관 추정가집계[v1_국내주식-046] | REST | `/uapi/domestic-stock/v1/quotations/investor-trend-estimate` | `HHPTJ04160200` |
| [`mktfunds`](examples_llm/domestic_stock/mktfunds/mktfunds.py) | 시세분석 > 국내 증시자금 종합 [국내주식-193] | REST | `/uapi/domestic-stock/v1/quotations/mktfunds` | `FHKST649100C0` |
| [`overtime_exp_trans_fluct`](examples_llm/domestic_stock/overtime_exp_trans_fluct/overtime_exp_trans_fluct.py) | 시세분석 > 국내주식 시간외예상체결등락률 [국내주식-140] | REST | `/uapi/domestic-stock/v1/ranking/overtime-exp-trans-fluct` | `FHKST11860000` |
| [`pbar_tratio`](examples_llm/domestic_stock/pbar_tratio/pbar_tratio.py) | 시세분석 > 국내주식 매물대/거래비중 [국내주식-196] | REST | `/uapi/domestic-stock/v1/quotations/pbar-tratio` | `FHPST01130000` |
| [`program_trade_by_stock`](examples_llm/domestic_stock/program_trade_by_stock/program_trade_by_stock.py) | 시세분석 > 종목별 프로그램매매추이(체결)[v1_국내주식-044] | REST | `/uapi/domestic-stock/v1/quotations/program-trade-by-stock` | `FHPPG04650101` |
| [`program_trade_by_stock_daily`](examples_llm/domestic_stock/program_trade_by_stock_daily/program_trade_by_stock_daily.py) | 시세분석 > 종목별 프로그램매매추이(일별) [국내주식-113] | REST | `/uapi/domestic-stock/v1/quotations/program-trade-by-stock-daily` | `FHPPG04650201` |
| [`psearch_result`](examples_llm/domestic_stock/psearch_result/psearch_result.py) | 시세분석 > 종목조건검색조회 [국내주식-039] | REST | `/uapi/domestic-stock/v1/quotations/psearch-result` | `HHKST03900400` |
| [`psearch_title`](examples_llm/domestic_stock/psearch_title/psearch_title.py) | 시세분석 > 종목조건검색 목록조회[국내주식-038] | REST | `/uapi/domestic-stock/v1/quotations/psearch-title` | `HHKST03900300` |
| [`tradprt_byamt`](examples_llm/domestic_stock/tradprt_byamt/tradprt_byamt.py) | 시세분석 > 국내주식 체결금액별 매매비중 [국내주식-192] | REST | `/uapi/domestic-stock/v1/quotations/tradprt-byamt` | `FHKST111900C0` |

### 4.6 실시간시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`asking_price_krx`](examples_llm/domestic_stock/asking_price_krx/asking_price_krx.py) | 실시간시세 > 국내주식 실시간호가 (KRX) [실시간-004] | WS | `WebSocket` | `H0STASP0` |
| [`asking_price_nxt`](examples_llm/domestic_stock/asking_price_nxt/asking_price_nxt.py) | 실시간시세 > 국내주식 실시간호가 (NXT) | WS | `WebSocket` | `H0NXASP0` |
| [`asking_price_total`](examples_llm/domestic_stock/asking_price_total/asking_price_total.py) | 실시간시세 > 국내주식 실시간호가 (통합) | WS | `WebSocket` | `H0UNASP0` |
| [`ccnl_krx`](examples_llm/domestic_stock/ccnl_krx/ccnl_krx.py) | 실시간시세 > 국내주식 실시간체결가(KRX) [실시간-003] | WS | `WebSocket` | `H0STCNT0` |
| [`ccnl_notice`](examples_llm/domestic_stock/ccnl_notice/ccnl_notice.py) | 실시간시세 > 국내주식 주식체결통보 [실시간-005] | WS | `WebSocket` | `H0STCNI0` |
| [`ccnl_nxt`](examples_llm/domestic_stock/ccnl_nxt/ccnl_nxt.py) | 실시간시세 > 국내주식 실시간체결가 (NXT) | WS | `WebSocket` | `H0NXCNT0` |
| [`ccnl_total`](examples_llm/domestic_stock/ccnl_total/ccnl_total.py) | 실시간시세 > 국내주식 실시간체결가 (통합) | WS | `WebSocket` | `H0UNCNT0` |
| [`exp_ccnl_krx`](examples_llm/domestic_stock/exp_ccnl_krx/exp_ccnl_krx.py) | 실시간시세 > 국내주식 실시간예상체결 (KRX) [실시간-041] | WS | `WebSocket` | `H0STANC0` |
| [`exp_ccnl_nxt`](examples_llm/domestic_stock/exp_ccnl_nxt/exp_ccnl_nxt.py) | 실시간시세 > 국내주식 실시간예상체결 (NXT) | WS | `WebSocket` | `H0NXANC0` |
| [`exp_ccnl_total`](examples_llm/domestic_stock/exp_ccnl_total/exp_ccnl_total.py) | 실시간시세 > 국내주식 실시간예상체결(통합) | WS | `WebSocket` | `H0UNANC0` |
| [`index_ccnl`](examples_llm/domestic_stock/index_ccnl/index_ccnl.py) | 실시간시세 > 국내지수 실시간체결 [실시간-026] | WS | `WebSocket` | `H0UPCNT0` |
| [`index_exp_ccnl`](examples_llm/domestic_stock/index_exp_ccnl/index_exp_ccnl.py) | 실시간시세 > 국내지수 실시간예상체결 [실시간-027] | WS | `WebSocket` | `H0UPANC0` |
| [`index_program_trade`](examples_llm/domestic_stock/index_program_trade/index_program_trade.py) | 실시간시세 > 국내지수 실시간프로그램매매 [실시간-028] | WS | `WebSocket` | `H0UPPGM0` |
| [`market_status_krx`](examples_llm/domestic_stock/market_status_krx/market_status_krx.py) | 실시간시세 > 국내주식 장운영정보 (KRX) [실시간-049] | WS | `WebSocket` | `H0STMKO0` |
| [`market_status_nxt`](examples_llm/domestic_stock/market_status_nxt/market_status_nxt.py) | 실시간시세 > 국내주식 장운영정보(NXT) | WS | `WebSocket` | `H0NXMKO0` |
| [`market_status_total`](examples_llm/domestic_stock/market_status_total/market_status_total.py) | 실시간시세 > 국내주식 장운영정보(통합) | WS | `WebSocket` | `H0UNMKO0` |
| [`member_krx`](examples_llm/domestic_stock/member_krx/member_krx.py) | 실시간시세 > 국내주식 실시간회원사 (KRX) [실시간-047] | WS | `WebSocket` | `H0STMBC0` |
| [`member_nxt`](examples_llm/domestic_stock/member_nxt/member_nxt.py) | 실시간시세 > 국내주식 실시간회원사 (NXT) | WS | `WebSocket` | `H0NXMBC0` |
| [`member_total`](examples_llm/domestic_stock/member_total/member_total.py) | 실시간시세 > 국내주식 실시간회원사 (통합) | WS | `WebSocket` | `H0UNMBC0` |
| [`overtime_asking_price_krx`](examples_llm/domestic_stock/overtime_asking_price_krx/overtime_asking_price_krx.py) | 실시간시세 > 국내주식 시간외 실시간호가 (KRX) [실시간-025] | WS | `WebSocket` | `H0STOAA0` |
| [`overtime_ccnl_krx`](examples_llm/domestic_stock/overtime_ccnl_krx/overtime_ccnl_krx.py) | 실시간시세 > 국내주식 시간외 실시간체결가 (KRX) [실시간-042] | WS | `WebSocket` | `H0STOUP0` |
| [`overtime_exp_ccnl_krx`](examples_llm/domestic_stock/overtime_exp_ccnl_krx/overtime_exp_ccnl_krx.py) | 실시간시세 > 국내주식 시간외 실시간예상체결 (KRX) [실시간-024] | WS | `WebSocket` | `H0STOAC0` |
| [`program_trade_krx`](examples_llm/domestic_stock/program_trade_krx/program_trade_krx.py) | 실시간시세 > 국내주식 실시간프로그램매매 (KRX)  [실시간-048] | WS | `WebSocket` | `H0STPGM0` |
| [`program_trade_nxt`](examples_llm/domestic_stock/program_trade_nxt/program_trade_nxt.py) | 실시간시세 > 국내주식 실시간프로그램매매 (NXT) | WS | `WebSocket` | `H0NXPGM0` |
| [`program_trade_total`](examples_llm/domestic_stock/program_trade_total/program_trade_total.py) | 실시간시세 > 국내주식 실시간프로그램매매 (통합) | WS | `WebSocket` | `H0UNPGM0` |

### 4.7 업종/기타

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`chk_holiday`](examples_llm/domestic_stock/chk_holiday/chk_holiday.py) | 업종/기타 > 국내휴장일조회[국내주식-040] | REST | `/uapi/domestic-stock/v1/quotations/chk-holiday` | `CTCA0903R` |
| [`comp_interest`](examples_llm/domestic_stock/comp_interest/comp_interest.py) | 업종/기타 > 금리 종합(국내채권_금리)[국내주식-155] | REST | `/uapi/domestic-stock/v1/quotations/comp-interest` | `FHPST07020000` |
| [`exp_index_trend`](examples_llm/domestic_stock/exp_index_trend/exp_index_trend.py) | 업종/기타 > 국내주식 예상체결지수 추이[국내주식-121] | REST | `/uapi/domestic-stock/v1/quotations/exp-index-trend` | `FHPST01840000` |
| [`exp_total_index`](examples_llm/domestic_stock/exp_total_index/exp_total_index.py) | 업종/기타 > 국내주식 예상체결 전체지수[국내주식-122] | REST | `/uapi/domestic-stock/v1/quotations/exp-total-index` | `FHKUP11750000` |
| [`inquire_index_category_price`](examples_llm/domestic_stock/inquire_index_category_price/inquire_index_category_price.py) | 업종/기타 > 국내업종 구분별전체시세[v1_국내주식-066] | REST | `/uapi/domestic-stock/v1/quotations/inquire-index-category-price` | `FHPUP02140000` |
| [`inquire_index_daily_price`](examples_llm/domestic_stock/inquire_index_daily_price/inquire_index_daily_price.py) | 업종/기타 > 국내업종 일자별지수 [v1_국내주식-065] | REST | `/uapi/domestic-stock/v1/quotations/inquire-index-daily-price` | `FHPUP02120000` |
| [`inquire_index_price`](examples_llm/domestic_stock/inquire_index_price/inquire_index_price.py) | 업종/기타 > 국내업종 현재지수 [v1_국내주식-063] | REST | `/uapi/domestic-stock/v1/quotations/inquire-index-price` | `FHPUP02100000` |
| [`inquire_index_tickprice`](examples_llm/domestic_stock/inquire_index_tickprice/inquire_index_tickprice.py) | 업종/기타 > 국내업종 시간별지수(초)[국내주식-064] | REST | `/uapi/domestic-stock/v1/quotations/inquire-index-tickprice` | `FHPUP02110100` |
| [`inquire_index_timeprice`](examples_llm/domestic_stock/inquire_index_timeprice/inquire_index_timeprice.py) | 업종/기타 > 국내업종 시간별지수(분)[국내주식-119] | REST | `/uapi/domestic-stock/v1/quotations/inquire-index-timeprice` | `FHPUP02110200` |
| [`market_time`](examples_llm/domestic_stock/market_time/market_time.py) | 업종/기타 > 국내선물 영업일조회 [국내주식-160] | REST | `/uapi/domestic-stock/v1/quotations/market-time` | `HHMCM000002C0` |

### 4.8 종목정보

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`credit_by_company`](examples_llm/domestic_stock/credit_by_company/credit_by_company.py) | 종목정보 > 국내주식 당사 신용가능종목[국내주식-111] | REST | `/uapi/domestic-stock/v1/quotations/credit-by-company` | `FHPST04770000` |
| [`estimate_perform`](examples_llm/domestic_stock/estimate_perform/estimate_perform.py) | 종목정보 > 국내주식 종목추정실적[국내주식-187] | REST | `/uapi/domestic-stock/v1/quotations/estimate-perform` | `HHKST668300C0` |
| [`finance_balance_sheet`](examples_llm/domestic_stock/finance_balance_sheet/finance_balance_sheet.py) | 종목정보 > 국내주식 대차대조표 [v1_국내주식-078] | REST | `/uapi/domestic-stock/v1/finance/balance-sheet` | `FHKST66430100` |
| [`finance_financial_ratio`](examples_llm/domestic_stock/finance_financial_ratio/finance_financial_ratio.py) | 종목정보 > 국내주식 재무비율 [v1_국내주식-080] | REST | `/uapi/domestic-stock/v1/finance/financial-ratio` | `FHKST66430300` |
| [`finance_growth_ratio`](examples_llm/domestic_stock/finance_growth_ratio/finance_growth_ratio.py) | 종목정보 > 국내주식 성장성비율 [v1_국내주식-085] | REST | `/uapi/domestic-stock/v1/finance/growth-ratio` | `FHKST66430800` |
| [`finance_income_statement`](examples_llm/domestic_stock/finance_income_statement/finance_income_statement.py) | 종목정보 > 국내주식 손익계산서 [v1_국내주식-079] | REST | `/uapi/domestic-stock/v1/finance/income-statement` | `FHKST66430200` |
| [`finance_other_major_ratios`](examples_llm/domestic_stock/finance_other_major_ratios/finance_other_major_ratios.py) | 종목정보 > 국내주식 기타주요비율[v1_국내주식-082] | REST | `/uapi/domestic-stock/v1/finance/other-major-ratios` | `FHKST66430500` |
| [`finance_profit_ratio`](examples_llm/domestic_stock/finance_profit_ratio/finance_profit_ratio.py) | 종목정보 > 국내주식 수익성비율[v1_국내주식-081] | REST | `/uapi/domestic-stock/v1/finance/profit-ratio` | `FHKST66430400` |
| [`finance_stability_ratio`](examples_llm/domestic_stock/finance_stability_ratio/finance_stability_ratio.py) | 종목정보 > 국내주식 안정성비율[v1_국내주식-083] | REST | `/uapi/domestic-stock/v1/finance/stability-ratio` | `FHKST66430600` |
| [`invest_opbysec`](examples_llm/domestic_stock/invest_opbysec/invest_opbysec.py) | 종목정보 > 국내주식 증권사별 투자의견[국내주식-189] | REST | `/uapi/domestic-stock/v1/quotations/invest-opbysec` | `FHKST663400C0` |
| [`invest_opinion`](examples_llm/domestic_stock/invest_opinion/invest_opinion.py) | 종목정보 > 국내주식 종목투자의견[국내주식-188] | REST | `/uapi/domestic-stock/v1/quotations/invest-opinion` | `FHKST663300C0` |
| [`ksdinfo_bonus_issue`](examples_llm/domestic_stock/ksdinfo_bonus_issue/ksdinfo_bonus_issue.py) | 종목정보 > 예탁원정보(무상증자일정)[국내주식-144] | REST | `/uapi/domestic-stock/v1/ksdinfo/bonus-issue` | `HHKDB669101C0` |
| [`ksdinfo_cap_dcrs`](examples_llm/domestic_stock/ksdinfo_cap_dcrs/ksdinfo_cap_dcrs.py) | 종목정보 > 예탁원정보(자본감소일정) [국내주식-149] | REST | `/uapi/domestic-stock/v1/ksdinfo/cap-dcrs` | `HHKDB669106C0` |
| [`ksdinfo_dividend`](examples_llm/domestic_stock/ksdinfo_dividend/ksdinfo_dividend.py) | 종목정보 > 예탁원정보(배당일정)[국내주식-145] | REST | `/uapi/domestic-stock/v1/ksdinfo/dividend` | `HHKDB669102C0` |
| [`ksdinfo_forfeit`](examples_llm/domestic_stock/ksdinfo_forfeit/ksdinfo_forfeit.py) | 종목정보 > 예탁원정보(실권주일정)[국내주식-152] | REST | `/uapi/domestic-stock/v1/ksdinfo/forfeit` | `HHKDB669109C0` |
| [`ksdinfo_list_info`](examples_llm/domestic_stock/ksdinfo_list_info/ksdinfo_list_info.py) | 종목정보 > 예탁원정보(상장정보일정)[국내주식-150] | REST | `/uapi/domestic-stock/v1/ksdinfo/list-info` | `HHKDB669107C0` |
| [`ksdinfo_mand_deposit`](examples_llm/domestic_stock/ksdinfo_mand_deposit/ksdinfo_mand_deposit.py) | 종목정보 > 예탁원정보(의무예치일정) [국내주식-153] | REST | `/uapi/domestic-stock/v1/ksdinfo/mand-deposit` | `HHKDB669110C0` |
| [`ksdinfo_merger_split`](examples_llm/domestic_stock/ksdinfo_merger_split/ksdinfo_merger_split.py) | 종목정보 > 예탁원정보(합병_분할일정)[국내주식-147] | REST | `/uapi/domestic-stock/v1/ksdinfo/merger-split` | `HHKDB669104C0` |
| [`ksdinfo_paidin_capin`](examples_llm/domestic_stock/ksdinfo_paidin_capin/ksdinfo_paidin_capin.py) | 종목정보 > 예탁원정보(유상증자일정)[국내주식-143] | REST | `/uapi/domestic-stock/v1/ksdinfo/paidin-capin` | `HHKDB669100C0` |
| [`ksdinfo_pub_offer`](examples_llm/domestic_stock/ksdinfo_pub_offer/ksdinfo_pub_offer.py) | 종목정보 > 예탁원정보(공모주청약일정)[국내주식-151] | REST | `/uapi/domestic-stock/v1/ksdinfo/pub-offer` | `HHKDB669108C0` |
| [`ksdinfo_purreq`](examples_llm/domestic_stock/ksdinfo_purreq/ksdinfo_purreq.py) | 종목정보 > 예탁원정보(주식매수청구일정)[국내주식-146] | REST | `/uapi/domestic-stock/v1/ksdinfo/purreq` | `HHKDB669103C0` |
| [`ksdinfo_rev_split`](examples_llm/domestic_stock/ksdinfo_rev_split/ksdinfo_rev_split.py) | 종목정보 > 예탁원정보(액면교체일정)[국내주식-148] | REST | `/uapi/domestic-stock/v1/ksdinfo/rev-split` | `HHKDB669105C0` |
| [`ksdinfo_sharehld_meet`](examples_llm/domestic_stock/ksdinfo_sharehld_meet/ksdinfo_sharehld_meet.py) | 종목정보 > 예탁원정보(주주총회일정)[국내주식-154] | REST | `/uapi/domestic-stock/v1/ksdinfo/sharehld-meet` | `HHKDB669111C0` |
| [`lendable_by_company`](examples_llm/domestic_stock/lendable_by_company/lendable_by_company.py) | 종목정보 > 당사 대주가능 종목 [국내주식-195] | REST | `/uapi/domestic-stock/v1/quotations/lendable-by-company` | `CTSC2702R` |
| [`news_title`](examples_llm/domestic_stock/news_title/news_title.py) | 종목정보 > 종합 시황/공시(제목) [국내주식-141] | REST | `/uapi/domestic-stock/v1/quotations/news-title` | `FHKST01011800` |
| [`search_info`](examples_llm/domestic_stock/search_info/search_info.py) | 종목정보 > 상품기본조회[v1_국내주식-029] | REST | `/uapi/domestic-stock/v1/quotations/search-info` | `CTPF1604R` |
| [`search_stock_info`](examples_llm/domestic_stock/search_stock_info/search_stock_info.py) | 종목정보 > 주식기본조회[v1_국내주식-067] | REST | `/uapi/domestic-stock/v1/quotations/search-stock-info` | `CTPF1002R` |

### 4.9 주문/계좌

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`inquire_account_balance`](examples_llm/domestic_stock/inquire_account_balance/inquire_account_balance.py) | 주문/계좌 > 투자계좌자산현황조회[v1_국내주식-048] | REST | `/uapi/domestic-stock/v1/trading/inquire-account-balance` | `CTRP6548R` |
| [`inquire_balance`](examples_llm/domestic_stock/inquire_balance/inquire_balance.py) | 주문/계좌 > 주식잔고조회[v1_국내주식-006] | REST | `/uapi/domestic-stock/v1/trading/inquire-balance` | `TTTC8434R` |
| [`inquire_balance_rlz_pl`](examples_llm/domestic_stock/inquire_balance_rlz_pl/inquire_balance_rlz_pl.py) | 주문/계좌 > 주식잔고조회_실현손익[v1_국내주식-041] | REST | `/uapi/domestic-stock/v1/trading/inquire-balance-rlz-pl` | `TTTC8494R` |
| [`inquire_credit_psamount`](examples_llm/domestic_stock/inquire_credit_psamount/inquire_credit_psamount.py) | 주문/계좌 > 신용매수가능조회[v1_국내주식-042] | REST | `/uapi/domestic-stock/v1/trading/inquire-credit-psamount` | `TTTC8909R` |
| [`inquire_daily_ccld`](examples_llm/domestic_stock/inquire_daily_ccld/inquire_daily_ccld.py) | 주문/계좌 > 주식일별주문체결조회[v1_국내주식-005] | REST | `/uapi/domestic-stock/v1/trading/inquire-daily-ccld` | `CTSC9215R` |
| [`inquire_period_profit`](examples_llm/domestic_stock/inquire_period_profit/inquire_period_profit.py) | 주문/계좌 > 기간별손익일별합산조회[v1_국내주식-052] | REST | `/uapi/domestic-stock/v1/trading/inquire-period-profit` | `TTTC8708R` |
| [`inquire_period_trade_profit`](examples_llm/domestic_stock/inquire_period_trade_profit/inquire_period_trade_profit.py) | 주문/계좌 > 기간별매매손익현황조회[v1_국내주식-060] | REST | `/uapi/domestic-stock/v1/trading/inquire-period-trade-profit` | `TTTC8715R` |
| [`inquire_psbl_order`](examples_llm/domestic_stock/inquire_psbl_order/inquire_psbl_order.py) | 주문/계좌 > 매수가능조회[v1_국내주식-007] | REST | `/uapi/domestic-stock/v1/trading/inquire-psbl-order` | `TTTC8908R` |
| [`inquire_psbl_rvsecncl`](examples_llm/domestic_stock/inquire_psbl_rvsecncl/inquire_psbl_rvsecncl.py) | 주문/계좌 > 주식정정취소가능주문조회[v1_국내주식-004] | REST | `/uapi/domestic-stock/v1/trading/inquire-psbl-rvsecncl` | `TTTC0084R` |
| [`inquire_psbl_sell`](examples_llm/domestic_stock/inquire_psbl_sell/inquire_psbl_sell.py) | 주문/계좌 > 매도가능수량조회 [국내주식-165] | REST | `/uapi/domestic-stock/v1/trading/inquire-psbl-sell` | `TTTC8408R` |
| [`intgr_margin`](examples_llm/domestic_stock/intgr_margin/intgr_margin.py) | 주문/계좌 > 주식통합증거금 현황 [국내주식-191] | REST | `/uapi/domestic-stock/v1/trading/intgr-margin` | `TTTC0869R` |
| [`order_cash`](examples_llm/domestic_stock/order_cash/order_cash.py) | 주문/계좌 > 주식주문(현금)[v1_국내주식-001] | REST | `/uapi/domestic-stock/v1/trading/order-cash` | `TTTC0011U` |
| [`order_credit`](examples_llm/domestic_stock/order_credit/order_credit.py) | 주문/계좌 > 주식주문(신용)[v1_국내주식-002] | REST | `/uapi/domestic-stock/v1/trading/order-credit` | `TTTC0052U` |
| [`order_resv`](examples_llm/domestic_stock/order_resv/order_resv.py) | 주문/계좌 > 주식예약주문[v1_국내주식-017] | REST | `/uapi/domestic-stock/v1/trading/order-resv` | `CTSC0008U` |
| [`order_resv_ccnl`](examples_llm/domestic_stock/order_resv_ccnl/order_resv_ccnl.py) | 주문/계좌 > 주식예약주문조회[v1_국내주식-020] | REST | `/uapi/domestic-stock/v1/trading/order-resv-ccnl` | `CTSC0004R` |
| [`order_resv_rvsecncl`](examples_llm/domestic_stock/order_resv_rvsecncl/order_resv_rvsecncl.py) | 주문/계좌 > 주식예약주문정정취소[v1_국내주식-018,019] | REST | `/uapi/domestic-stock/v1/trading/order-resv-rvsecncl` | `CTSC0009U` |
| [`order_rvsecncl`](examples_llm/domestic_stock/order_rvsecncl/order_rvsecncl.py) | 주문/계좌 > 주식주문(정정취소)[v1_국내주식-003] | REST | `/uapi/domestic-stock/v1/trading/order-rvsecncl` | `TTTC0013U` |
| [`pension_inquire_balance`](examples_llm/domestic_stock/pension_inquire_balance/pension_inquire_balance.py) | 주문/계좌 > 퇴직연금 잔고조회[v1_국내주식-036] | REST | `/uapi/domestic-stock/v1/trading/pension/inquire-balance` | `TTTC2208R` |
| [`pension_inquire_daily_ccld`](examples_llm/domestic_stock/pension_inquire_daily_ccld/pension_inquire_daily_ccld.py) | 주문/계좌 > 퇴직연금 미체결내역[v1_국내주식-033] | REST | `/uapi/domestic-stock/v1/trading/pension/inquire-daily-ccld` | `TTTC2201R` |
| [`pension_inquire_deposit`](examples_llm/domestic_stock/pension_inquire_deposit/pension_inquire_deposit.py) | 주문/계좌 > 퇴직연금 예수금조회[v1_국내주식-035] | REST | `/uapi/domestic-stock/v1/trading/pension/inquire-deposit` | `TTTC0506R` |
| [`pension_inquire_present_balance`](examples_llm/domestic_stock/pension_inquire_present_balance/pension_inquire_present_balance.py) | 주문/계좌 > 퇴직연금 체결기준잔고[v1_국내주식-032] | REST | `/uapi/domestic-stock/v1/trading/pension/inquire-present-balance` | `TTTC2202R` |
| [`pension_inquire_psbl_order`](examples_llm/domestic_stock/pension_inquire_psbl_order/pension_inquire_psbl_order.py) | 주문/계좌 > 퇴직연금 매수가능조회[v1_국내주식-034] | REST | `/uapi/domestic-stock/v1/trading/pension/inquire-psbl-order` | `TTTC0503R` |
| [`period_rights`](examples_llm/domestic_stock/period_rights/period_rights.py) | 주문/계좌 > 기간별계좌권리현황조회 [국내주식-211] | REST | `/uapi/domestic-stock/v1/trading/period-rights` | `CTRGA011R` |


## 5. ELW  — `elw/` (24개)

ELW(주식워런트증권) 종목 조회, 민감도, 변동성, LP 트렌드, 유의 종목 등 ELW 전용 API.

### 5.1 ELW시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`compare_stocks`](examples_llm/elw/compare_stocks/compare_stocks.py) | ELW시세 - ELW 비교대상종목조회[국내주식-183] | REST | `/uapi/elw/v1/quotations/compare-stocks` | `FHKEW151701C0` |
| [`cond_search`](examples_llm/elw/cond_search/cond_search.py) | ELW시세 - ELW 종목검색[국내주식-166] | REST | `/uapi/elw/v1/quotations/cond-search` | `FHKEW15100000` |
| [`expiration_stocks`](examples_llm/elw/expiration_stocks/expiration_stocks.py) | ELW시세 - ELW 만기예정/만기종목[국내주식-184] | REST | `/uapi/elw/v1/quotations/expiration-stocks` | `FHKEW154700C0` |
| [`indicator`](examples_llm/elw/indicator/indicator.py) | ELW시세 - ELW 지표순위[국내주식-169] | REST | `/uapi/elw/v1/ranking/indicator` | `FHPEW02790000` |
| [`indicator_trend_ccnl`](examples_llm/elw/indicator_trend_ccnl/indicator_trend_ccnl.py) | ELW시세 - ELW 투자지표추이(체결)[국내주식-172] | REST | `/uapi/elw/v1/quotations/indicator-trend-ccnl` | `FHPEW02740100` |
| [`indicator_trend_daily`](examples_llm/elw/indicator_trend_daily/indicator_trend_daily.py) | ELW시세 - ELW 투자지표추이(일별)[국내주식-173] | REST | `/uapi/elw/v1/quotations/indicator-trend-daily` | `FHPEW02740200` |
| [`indicator_trend_minute`](examples_llm/elw/indicator_trend_minute/indicator_trend_minute.py) | ELW시세 - ELW 투자지표추이(분별)[국내주식-174] | REST | `/uapi/elw/v1/quotations/indicator-trend-minute` | `FHPEW02740300` |
| [`lp_trade_trend`](examples_llm/elw/lp_trade_trend/lp_trade_trend.py) | ELW시세 - ELW LP매매추이[국내주식-182] | REST | `/uapi/elw/v1/quotations/lp-trade-trend` | `FHPEW03760000` |
| [`newly_listed`](examples_llm/elw/newly_listed/newly_listed.py) | ELW시세 - ELW 신규상장종목[국내주식-181] | REST | `/uapi/elw/v1/quotations/newly-listed` | `FHKEW154800C0` |
| [`quick_change`](examples_llm/elw/quick_change/quick_change.py) | ELW시세 - ELW 당일급변종목[국내주식-171] | REST | `/uapi/elw/v1/ranking/quick-change` | `FHPEW02870000` |
| [`sensitivity`](examples_llm/elw/sensitivity/sensitivity.py) | ELW시세 - ELW 민감도 순위[국내주식-170] | REST | `/uapi/elw/v1/ranking/sensitivity` | `FHPEW02850000` |
| [`sensitivity_trend_ccnl`](examples_llm/elw/sensitivity_trend_ccnl/sensitivity_trend_ccnl.py) | ELW시세 - ELW 민감도 추이(체결)[국내주식-175] | REST | `/uapi/elw/v1/quotations/sensitivity-trend-ccnl` | `FHPEW02830100` |
| [`sensitivity_trend_daily`](examples_llm/elw/sensitivity_trend_daily/sensitivity_trend_daily.py) | ELW시세 - ELW 민감도 추이(일별)[국내주식-176] | REST | `/uapi/elw/v1/quotations/sensitivity-trend-daily` | `FHPEW02830200` |
| [`udrl_asset_list`](examples_llm/elw/udrl_asset_list/udrl_asset_list.py) | ELW시세 - ELW 기초자산 목록조회[국내주식-185] | REST | `/uapi/elw/v1/quotations/udrl-asset-list` | `FHKEW154100C0` |
| [`udrl_asset_price`](examples_llm/elw/udrl_asset_price/udrl_asset_price.py) | ELW시세 - ELW 기초자산별 종목시세 | REST | `/uapi/elw/v1/quotations/udrl-asset-price` | `FHKEW154101C0` |
| [`updown_rate`](examples_llm/elw/updown_rate/updown_rate.py) | ELW시세 - ELW 상승률순위[국내주식-167] | REST | `/uapi/elw/v1/ranking/updown-rate` | `FHPEW02770000` |
| [`volatility_trend_ccnl`](examples_llm/elw/volatility_trend_ccnl/volatility_trend_ccnl.py) | ELW시세 - ELW 변동성추이(체결)[국내주식-177] | REST | `/uapi/elw/v1/quotations/volatility-trend-ccnl` | `FHPEW02840100` |
| [`volatility_trend_daily`](examples_llm/elw/volatility_trend_daily/volatility_trend_daily.py) | ELW시세 - ELW 변동성추이(일별)[국내주식-178] | REST | `/uapi/elw/v1/quotations/volatility-trend-daily` | `FHPEW02840200` |
| [`volatility_trend_minute`](examples_llm/elw/volatility_trend_minute/volatility_trend_minute.py) | ELW시세 - ELW 변동성 추이(분별) | REST | `/uapi/elw/v1/quotations/volatility-trend-minute` | `FHPEW02840300` |
| [`volatility_trend_tick`](examples_llm/elw/volatility_trend_tick/volatility_trend_tick.py) | ELW시세 - ELW 변동성추이(틱)[국내주식-180] | REST | `/uapi/elw/v1/quotations/volatility-trend-tick` | `FHPEW02840400` |
| [`volume_rank`](examples_llm/elw/volume_rank/volume_rank.py) | ELW시세 - ELW 거래량순위[국내주식-168] | REST | `/uapi/elw/v1/ranking/volume-rank` | `FHPEW02780000` |

### 5.2 실시간시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`elw_asking_price`](examples_llm/elw/elw_asking_price/elw_asking_price.py) | 실시간시세 - ELW 실시간호가[실시간-062] | WS | `WebSocket` | `H0EWASP0` |
| [`elw_ccnl`](examples_llm/elw/elw_ccnl/elw_ccnl.py) | 실시간시세 - ELW 실시간체결가[실시간-061] | WS | `WebSocket` | `H0EWCNT0` |
| [`elw_exp_ccnl`](examples_llm/elw/elw_exp_ccnl/elw_exp_ccnl.py) | 실시간시세 - ELW 실시간예상체결[실시간-063] | WS | `WebSocket` | `H0EWANC0` |


## 6. ETF/ETN  — `etfetn/` (6개)

ETF·ETN 현재가, NAV 비교 추이, 구성종목 가격 등 ETF/ETN 전용 시세 API.

### 6.1 기본시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`inquire_component_stock_price`](examples_llm/etfetn/inquire_component_stock_price/inquire_component_stock_price.py) | 기본시세 > ETF 구성종목시세[국내주식-073] | REST | `/uapi/etfetn/v1/quotations/inquire-component-stock-price` | `FHKST121600C0` |
| [`inquire_price`](examples_llm/etfetn/inquire_price/inquire_price.py) | 기본시세 > ETF/ETN 현재가[v1_국내주식-068] | REST | `/uapi/etfetn/v1/quotations/inquire-price` | `FHPST02400000` |
| [`nav_comparison_daily_trend`](examples_llm/etfetn/nav_comparison_daily_trend/nav_comparison_daily_trend.py) | 기본시세 > NAV 비교추이(일)[v1_국내주식-071] | REST | `/uapi/etfetn/v1/quotations/nav-comparison-daily-trend` | `FHPST02440200` |
| [`nav_comparison_time_trend`](examples_llm/etfetn/nav_comparison_time_trend/nav_comparison_time_trend.py) | 기본시세 > NAV 비교추이(분)[v1_국내주식-070] | REST | `/uapi/etfetn/v1/quotations/nav-comparison-time-trend` | `FHPST02440100` |
| [`nav_comparison_trend`](examples_llm/etfetn/nav_comparison_trend/nav_comparison_trend.py) | 기본시세 > NAV 비교추이(종목)[v1_국내주식-069] | REST | `/uapi/etfetn/v1/quotations/nav-comparison-trend` | `FHPST02440000` |

### 6.2 실시간시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`etf_nav_trend`](examples_llm/etfetn/etf_nav_trend/etf_nav_trend.py) | 실시간시세 > 국내ETF NAV추이[실시간-051] | WS | `WebSocket` | `H0STNAV0` |


## 7. 해외선물옵션 (Overseas Futures & Options)  — `overseas_futureoption/` (35개)

해외선물·옵션 주문/계좌, 시세, 호가, 체결, 증거금, 실시간 체결/호가/주문통보 API.

### 7.1 기본시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`daily_ccnl`](examples_llm/overseas_futureoption/daily_ccnl/daily_ccnl.py) | 기본시세 > 해외선물 체결추이(일간) [해외선물-018] | REST | `/uapi/overseas-futureoption/v1/quotations/daily-ccnl` | `HHDFC55020100` |
| [`inquire_asking_price`](examples_llm/overseas_futureoption/inquire_asking_price/inquire_asking_price.py) | 기본시세 > 해외선물 호가 [해외선물-031] | REST | `/uapi/overseas-futureoption/v1/quotations/inquire-asking-price` | `HHDFC86000000` |
| [`inquire_price`](examples_llm/overseas_futureoption/inquire_price/inquire_price.py) | 기본시세 > 해외선물종목현재가 [v1_해외선물-009] | REST | `/uapi/overseas-futureoption/v1/quotations/inquire-price` | `HHDFC55010000` |
| [`inquire_time_futurechartprice`](examples_llm/overseas_futureoption/inquire_time_futurechartprice/inquire_time_futurechartprice.py) | 기본시세 > 해외선물 분봉조회[해외선물-016] | REST | `/uapi/overseas-futureoption/v1/quotations/inquire-time-futurechartprice` | `HHDFC55020400` |
| [`inquire_time_optchartprice`](examples_llm/overseas_futureoption/inquire_time_optchartprice/inquire_time_optchartprice.py) | 기본시세 > 해외옵션 분봉조회 [해외선물-040] | REST | `/uapi/overseas-futureoption/v1/quotations/inquire-time-optchartprice` | `HHDFO55020100` |
| [`investor_unpd_trend`](examples_llm/overseas_futureoption/investor_unpd_trend/investor_unpd_trend.py) | 기본시세 > 해외선물 미결제추이 [해외선물-029] | REST | `/uapi/overseas-futureoption/v1/quotations/investor-unpd-trend` | `HHDDB95030000` |
| [`market_time`](examples_llm/overseas_futureoption/market_time/market_time.py) | 기본시세 > 해외선물옵션 장운영시간 [해외선물-030] | REST | `/uapi/overseas-futureoption/v1/quotations/market-time` | `OTFM2229R` |
| [`monthly_ccnl`](examples_llm/overseas_futureoption/monthly_ccnl/monthly_ccnl.py) | 기본시세 > 해외선물 체결추이(월간)[해외선물-020] | REST | `/uapi/overseas-futureoption/v1/quotations/monthly-ccnl` | `HHDFC55020300` |
| [`opt_asking_price`](examples_llm/overseas_futureoption/opt_asking_price/opt_asking_price.py) | 기본시세 > 해외옵션 호가 [해외선물-033] | REST | `/uapi/overseas-futureoption/v1/quotations/opt-asking-price` | `HHDFO86000000` |
| [`opt_daily_ccnl`](examples_llm/overseas_futureoption/opt_daily_ccnl/opt_daily_ccnl.py) | 기본시세 > 해외옵션 체결추이(일간) [해외선물-037] | REST | `/uapi/overseas-futureoption/v1/quotations/opt-daily-ccnl` | `HHDFO55020100` |
| [`opt_detail`](examples_llm/overseas_futureoption/opt_detail/opt_detail.py) | 기본시세 > 해외옵션종목상세 [해외선물-034] | REST | `/uapi/overseas-futureoption/v1/quotations/opt-detail` | `HHDFO55010100` |
| [`opt_monthly_ccnl`](examples_llm/overseas_futureoption/opt_monthly_ccnl/opt_monthly_ccnl.py) | 기본시세 > 해외옵션 체결추이(월간) [해외선물-039] | REST | `/uapi/overseas-futureoption/v1/quotations/opt-monthly-ccnl` | `HHDFO55020300` |
| [`opt_price`](examples_llm/overseas_futureoption/opt_price/opt_price.py) | 기본시세 > 해외옵션종목현재가 [해외선물-035] | REST | `/uapi/overseas-futureoption/v1/quotations/opt-price` | `HHDFO55010000` |
| [`opt_tick_ccnl`](examples_llm/overseas_futureoption/opt_tick_ccnl/opt_tick_ccnl.py) | 기본시세 > 해외옵션 체결추이(틱) [해외선물-038] | REST | `/uapi/overseas-futureoption/v1/quotations/opt-tick-ccnl` | `HHDFO55020200` |
| [`opt_weekly_ccnl`](examples_llm/overseas_futureoption/opt_weekly_ccnl/opt_weekly_ccnl.py) | 기본시세 > 해외옵션 체결추이(주간) [해외선물-036] | REST | `/uapi/overseas-futureoption/v1/quotations/opt-weekly-ccnl` | `HHDFO55020000` |
| [`search_contract_detail`](examples_llm/overseas_futureoption/search_contract_detail/search_contract_detail.py) | 기본시세 > 해외선물 상품기본정보[해외선물-023] | REST | `/uapi/overseas-futureoption/v1/quotations/search-contract-detail` | `HHDFC55200000` |
| [`search_opt_detail`](examples_llm/overseas_futureoption/search_opt_detail/search_opt_detail.py) | 기본시세 > 해외옵션 상품기본정보 [해외선물-041] | REST | `/uapi/overseas-futureoption/v1/quotations/search-opt-detail` | `HHDFO55200000` |
| [`stock_detail`](examples_llm/overseas_futureoption/stock_detail/stock_detail.py) | 기본시세 > 해외선물종목상세[v1_해외선물-008] | REST | `/uapi/overseas-futureoption/v1/quotations/stock-detail` | `HHDFC55010100` |
| [`tick_ccnl`](examples_llm/overseas_futureoption/tick_ccnl/tick_ccnl.py) | 기본시세 > 해외선물 체결추이(틱)[해외선물-019] | REST | `/uapi/overseas-futureoption/v1/quotations/tick-ccnl` | `HHDFC55020200` |
| [`weekly_ccnl`](examples_llm/overseas_futureoption/weekly_ccnl/weekly_ccnl.py) | 기본시세 > 해외선물 체결추이(주간)[해외선물-017] | REST | `/uapi/overseas-futureoption/v1/quotations/weekly-ccnl` | `HHDFC55020000` |

### 7.2 실시간시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`asking_price`](examples_llm/overseas_futureoption/asking_price/asking_price.py) | 실시간시세 > 해외선물옵션 실시간호가[실시간-018] | WS | `WebSocket` | `HDFFF010` |
| [`ccnl`](examples_llm/overseas_futureoption/ccnl/ccnl.py) | 실시간시세 > 해외선물옵션 실시간체결가[실시간-017] | WS | `WebSocket` | `HDFFF020` |
| [`ccnl_notice`](examples_llm/overseas_futureoption/ccnl_notice/ccnl_notice.py) | 실시간시세 > 해외선물옵션 실시간체결내역통보[실시간-020] | WS | `WebSocket` | `HDFFF2C0` |
| [`order_notice`](examples_llm/overseas_futureoption/order_notice/order_notice.py) | 실시간시세 > 해외선물옵션 실시간주문내역통보[실시간-019] | WS | `WebSocket` | `HDFFF1C0` |

### 7.3 주문/계좌

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`inquire_ccld`](examples_llm/overseas_futureoption/inquire_ccld/inquire_ccld.py) | 주문/계좌 > 해외선물옵션 당일주문내역조회 [v1_해외선물-004] | REST | `/uapi/overseas-futureoption/v1/trading/inquire-ccld` | `OTFM3116R` |
| [`inquire_daily_ccld`](examples_llm/overseas_futureoption/inquire_daily_ccld/inquire_daily_ccld.py) | 주문/계좌 > 해외선물옵션 일별체결내역[해외선물-011] | REST | `/uapi/overseas-futureoption/v1/trading/inquire-daily-ccld` | `OTFM3122R` |
| [`inquire_daily_order`](examples_llm/overseas_futureoption/inquire_daily_order/inquire_daily_order.py) | 주문/계좌 > 해외선물옵션 일별 주문내역 [해외선물-013] | REST | `/uapi/overseas-futureoption/v1/trading/inquire-daily-order` | `OTFM3120R` |
| [`inquire_deposit`](examples_llm/overseas_futureoption/inquire_deposit/inquire_deposit.py) | 주문/계좌 > 해외선물옵션 예수금현황 [해외선물-012] | REST | `/uapi/overseas-futureoption/v1/trading/inquire-deposit` | `OTFM1411R` |
| [`inquire_period_ccld`](examples_llm/overseas_futureoption/inquire_period_ccld/inquire_period_ccld.py) | 주문/계좌 > 해외선물옵션 기간계좌손익 일별 [해외선물-010] | REST | `/uapi/overseas-futureoption/v1/trading/inquire-period-ccld` | `OTFM3118R` |
| [`inquire_period_trans`](examples_llm/overseas_futureoption/inquire_period_trans/inquire_period_trans.py) | 주문/계좌 > 해외선물옵션 기간계좌거래내역 [해외선물-014] | REST | `/uapi/overseas-futureoption/v1/trading/inquire-period-trans` | `OTFM3114R` |
| [`inquire_psamount`](examples_llm/overseas_futureoption/inquire_psamount/inquire_psamount.py) | 주문/계좌 > 해외선물옵션 주문가능조회 [v1_해외선물-006] | REST | `/uapi/overseas-futureoption/v1/trading/inquire-psamount` | `OTFM3304R` |
| [`inquire_unpd`](examples_llm/overseas_futureoption/inquire_unpd/inquire_unpd.py) | 주문/계좌 > 해외선물옵션 미결제내역조회(잔고) [v1_해외선물-005] | REST | `/uapi/overseas-futureoption/v1/trading/inquire-unpd` | `OTFM1412R` |
| [`margin_detail`](examples_llm/overseas_futureoption/margin_detail/margin_detail.py) | 주문/계좌 > 해외선물옵션 증거금상세 [해외선물-032] | REST | `/uapi/overseas-futureoption/v1/trading/margin-detail` | `OTFM3115R` |
| [`order`](examples_llm/overseas_futureoption/order/order.py) | 주문/계좌 > 해외선물옵션 주문[v1_해외선물-001] | REST | `/uapi/overseas-futureoption/v1/trading/order` | `OTFM3001U` |
| [`order_rvsecncl`](examples_llm/overseas_futureoption/order_rvsecncl/order_rvsecncl.py) | 주문/계좌 > 해외선물옵션 정정취소주문[v1_해외선물-002, 003] | REST | `/uapi/overseas-futureoption/v1/trading/order-rvsecncl` | `OTFM3002U` |


## 8. 해외주식 (Overseas Stock)  — `overseas_stock/` (50개)

해외주식(미국·아시아) 주문/계좌, 실시간/지연 시세, 호가, 손익/잔고, 종목 검색, 뉴스 등 API.

### 8.1 기본시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`countries_holiday`](examples_llm/overseas_stock/countries_holiday/countries_holiday.py) | 기본시세 > 해외결제일자조회[해외주식-017] | REST | `/uapi/overseas-stock/v1/quotations/countries-holiday` | `CTOS5011R` |
| [`dailyprice`](examples_llm/overseas_stock/dailyprice/dailyprice.py) | 기본시세 > 해외주식 기간별시세[v1_해외주식-010] | REST | `/uapi/overseas-price/v1/quotations/dailyprice` | `HHDFS76240000` |
| [`industry_price`](examples_llm/overseas_stock/industry_price/industry_price.py) | 기본시세 > 해외주식 업종별코드조회[해외주식-049] | REST | `/uapi/overseas-price/v1/quotations/industry-price` | `HHDFS76370100` |
| [`industry_theme`](examples_llm/overseas_stock/industry_theme/industry_theme.py) | 기본시세 > 해외주식 업종별시세[해외주식-048] | REST | `/uapi/overseas-price/v1/quotations/industry-theme` | `HHDFS76370000` |
| [`inquire_asking_price`](examples_llm/overseas_stock/inquire_asking_price/inquire_asking_price.py) | 기본시세 > 해외주식 현재가 1호가[해외주식-033] | REST | `/uapi/overseas-price/v1/quotations/inquire-asking-price` | `HHDFS76200100` |
| [`inquire_daily_chartprice`](examples_llm/overseas_stock/inquire_daily_chartprice/inquire_daily_chartprice.py) | 기본시세 > 해외주식 종목_지수_환율기간별시세(일_주_월_년)[v1_해외주식-012] | REST | `/uapi/overseas-price/v1/quotations/inquire-daily-chartprice` | `FHKST03030100` |
| [`inquire_time_indexchartprice`](examples_llm/overseas_stock/inquire_time_indexchartprice/inquire_time_indexchartprice.py) | 기본시세 > 해외지수분봉조회[v1_해외주식-031] | REST | `/uapi/overseas-price/v1/quotations/inquire-time-indexchartprice` | `FHKST03030200` |
| [`inquire_time_itemchartprice`](examples_llm/overseas_stock/inquire_time_itemchartprice/inquire_time_itemchartprice.py) | 기본시세 > 해외주식분봉조회[v1_해외주식-030] | REST | `/uapi/overseas-price/v1/quotations/inquire-time-itemchartprice` | `HHDFS76950200` |
| [`price`](examples_llm/overseas_stock/price/price.py) | 기본시세 > 해외주식 현재체결가[v1_해외주식-009] | REST | `/uapi/overseas-price/v1/quotations/price` | `HHDFS00000300` |
| [`price_detail`](examples_llm/overseas_stock/price_detail/price_detail.py) | 기본시세 > 해외주식 현재가상세[v1_해외주식-029] | REST | `/uapi/overseas-price/v1/quotations/price-detail` | `HHDFS76200200` |
| [`quot_inquire_ccnl`](examples_llm/overseas_stock/quot_inquire_ccnl/quot_inquire_ccnl.py) | 기본시세 > 해외주식 체결추이[해외주식-037] | REST | `/uapi/overseas-price/v1/quotations/inquire-ccnl` | `HHDFS76200300` |

### 8.2 시세분석

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`brknews_title`](examples_llm/overseas_stock/brknews_title/brknews_title.py) | 시세분석 > 해외속보(제목) [해외주식-055] | REST | `/uapi/overseas-price/v1/quotations/brknews-title` | `FHKST01011801` |
| [`colable_by_company`](examples_llm/overseas_stock/colable_by_company/colable_by_company.py) | 시세분석 > 당사 해외주식담보대출 가능 종목 [해외주식-051] | REST | `/uapi/overseas-price/v1/quotations/colable-by-company` | `CTLN4050R` |
| [`inquire_search`](examples_llm/overseas_stock/inquire_search/inquire_search.py) | 시세분석 > 해외주식조건검색[v1_해외주식-015] | REST | `/uapi/overseas-price/v1/quotations/inquire-search` | `HHDFS76410000` |
| [`market_cap`](examples_llm/overseas_stock/market_cap/market_cap.py) | 시세분석 > 해외주식 시가총액순위[해외주식-047] | REST | `/uapi/overseas-stock/v1/ranking/market-cap` | `HHDFS76350100` |
| [`new_highlow`](examples_llm/overseas_stock/new_highlow/new_highlow.py) | 시세분석 > 해외주식 신고/신저가[해외주식-042] | REST | `/uapi/overseas-stock/v1/ranking/new-highlow` | `HHDFS76300000` |
| [`news_title`](examples_llm/overseas_stock/news_title/news_title.py) | 시세분석 > 해외뉴스종합(제목) [해외주식-053] | REST | `/uapi/overseas-price/v1/quotations/news-title` | `HHPSTH60100C1` |
| [`period_rights`](examples_llm/overseas_stock/period_rights/period_rights.py) | 시세분석 > 해외주식 기간별권리조회 [해외주식-052] | REST | `/uapi/overseas-price/v1/quotations/period-rights` | `CTRGT011R` |
| [`price_fluct`](examples_llm/overseas_stock/price_fluct/price_fluct.py) | 시세분석 > 해외주식 가격급등락[해외주식-038] | REST | `/uapi/overseas-stock/v1/ranking/price-fluct` | `HHDFS76260000` |
| [`rights_by_ice`](examples_llm/overseas_stock/rights_by_ice/rights_by_ice.py) | 시세분석 > 해외주식 권리종합 [해외주식-050] | REST | `/uapi/overseas-price/v1/quotations/rights-by-ice` | `HHDFS78330900` |
| [`search_info`](examples_llm/overseas_stock/search_info/search_info.py) | 시세분석 > 해외주식 상품기본정보[v1_해외주식-034] | REST | `/uapi/overseas-price/v1/quotations/search-info` | `CTPF1702R` |
| [`trade_growth`](examples_llm/overseas_stock/trade_growth/trade_growth.py) | 시세분석 > 해외주식 거래증가율순위[해외주식-045] | REST | `/uapi/overseas-stock/v1/ranking/trade-growth` | `HHDFS76330000` |
| [`trade_pbmn`](examples_llm/overseas_stock/trade_pbmn/trade_pbmn.py) | 시세분석 > 해외주식 거래대금순위[해외주식-044] | REST | `/uapi/overseas-stock/v1/ranking/trade-pbmn` | `HHDFS76320010` |
| [`trade_turnover`](examples_llm/overseas_stock/trade_turnover/trade_turnover.py) | 시세분석 > 해외주식 거래회전율순위[해외주식-046] | REST | `/uapi/overseas-stock/v1/ranking/trade-turnover` | `HHDFS76340000` |
| [`trade_vol`](examples_llm/overseas_stock/trade_vol/trade_vol.py) | 시세분석 > 해외주식 거래량순위[해외주식-043] | REST | `/uapi/overseas-stock/v1/ranking/trade-vol` | `HHDFS76310010` |
| [`updown_rate`](examples_llm/overseas_stock/updown_rate/updown_rate.py) | 시세분석 > 해외주식 상승률/하락률[해외주식-041] | REST | `/uapi/overseas-stock/v1/ranking/updown-rate` | `HHDFS76290000` |
| [`volume_power`](examples_llm/overseas_stock/volume_power/volume_power.py) | 시세분석 > 해외주식 매수체결강도상위[해외주식-040] | REST | `/uapi/overseas-stock/v1/ranking/volume-power` | `HHDFS76280000` |
| [`volume_surge`](examples_llm/overseas_stock/volume_surge/volume_surge.py) | 시세분석 > 해외주식 거래량급증[해외주식-039] | REST | `/uapi/overseas-stock/v1/ranking/volume-surge` | `HHDFS76270000` |

### 8.3 실시간시세

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`asking_price`](examples_llm/overseas_stock/asking_price/asking_price.py) | 실시간시세 > 해외주식 실시간호가[실시간-021] | WS | `WebSocket` | `HDFSASP0` |
| [`ccnl_notice`](examples_llm/overseas_stock/ccnl_notice/ccnl_notice.py) | 실시간시세 > 해외주식 실시간체결통보[실시간-009] | WS | `WebSocket` | `H0GSCNI0` |
| [`delayed_asking_price_asia`](examples_llm/overseas_stock/delayed_asking_price_asia/delayed_asking_price_asia.py) | 실시간시세 > 해외주식 지연호가(아시아)[실시간-008] | WS | `WebSocket` | `HDFSASP1` |
| [`delayed_ccnl`](examples_llm/overseas_stock/delayed_ccnl/delayed_ccnl.py) | 실시간시세 > 해외주식 실시간지연체결가[실시간-007] | WS | `WebSocket` | `HDFSCNT0` |

### 8.4 주문/계좌

| 예제 | 명칭 | 방식 | API URL | TR_ID |
| --- | --- | --- | --- | --- |
| [`algo_ordno`](examples_llm/overseas_stock/algo_ordno/algo_ordno.py) | 주문/계좌 > 해외주식 지정가주문번호조회 [해외주식-071] | REST | `/uapi/overseas-stock/v1/trading/algo-ordno` | `TTTS6058R` |
| [`daytime_order`](examples_llm/overseas_stock/daytime_order/daytime_order.py) | 주문/계좌 > 해외주식 미국주간주문 [v1_해외주식-026] | REST | `/uapi/overseas-stock/v1/trading/daytime-order` | `TTTS6036U` |
| [`daytime_order_rvsecncl`](examples_llm/overseas_stock/daytime_order_rvsecncl/daytime_order_rvsecncl.py) | 주문/계좌 > 해외주식 미국주간정정취소 [v1_해외주식-027] | REST | `/uapi/overseas-stock/v1/trading/daytime-order-rvsecncl` | `TTTS6038U` |
| [`foreign_margin`](examples_llm/overseas_stock/foreign_margin/foreign_margin.py) | 주문/계좌 - 해외증거금 통화별조회 [해외주식-035] | REST | `/uapi/overseas-stock/v1/trading/foreign-margin` | `TTTC2101R` |
| [`inquire_algo_ccnl`](examples_llm/overseas_stock/inquire_algo_ccnl/inquire_algo_ccnl.py) | 주문/계좌 > 해외주식 지정가체결내역조회 [해외주식-070] | REST | `/uapi/overseas-stock/v1/trading/inquire-algo-ccnl` | `TTTS6059R` |
| [`inquire_balance`](examples_llm/overseas_stock/inquire_balance/inquire_balance.py) | 주문/계좌 > 해외주식 잔고 [v1_해외주식-006] | REST | `/uapi/overseas-stock/v1/trading/inquire-balance` | `TTTS3012R` |
| [`inquire_ccnl`](examples_llm/overseas_stock/inquire_ccnl/inquire_ccnl.py) | 주문/계좌 > 해외주식 주문체결내역 [v1_해외주식-007] | REST | `/uapi/overseas-stock/v1/trading/inquire-ccnl` | `TTTS3035R` |
| [`inquire_nccs`](examples_llm/overseas_stock/inquire_nccs/inquire_nccs.py) | 주문/계좌 > 해외주식 미체결내역 [v1_해외주식-005] | REST | `/uapi/overseas-stock/v1/trading/inquire-nccs` | `TTTS3018R` |
| [`inquire_paymt_stdr_balance`](examples_llm/overseas_stock/inquire_paymt_stdr_balance/inquire_paymt_stdr_balance.py) | 주문/계좌 > 해외주식 결제기준잔고 [해외주식-064] | REST | `/uapi/overseas-stock/v1/trading/inquire-paymt-stdr-balance` | `CTRP6010R` |
| [`inquire_period_profit`](examples_llm/overseas_stock/inquire_period_profit/inquire_period_profit.py) | 주문/계좌 > 해외주식 기간손익 [v1_해외주식-032] | REST | `/uapi/overseas-stock/v1/trading/inquire-period-profit` | `TTTS3039R` |
| [`inquire_period_trans`](examples_llm/overseas_stock/inquire_period_trans/inquire_period_trans.py) | 주문/계좌 > 해외주식 일별거래내역 [해외주식-063] | REST | `/uapi/overseas-stock/v1/trading/inquire-period-trans` | `CTOS4001R` |
| [`inquire_present_balance`](examples_llm/overseas_stock/inquire_present_balance/inquire_present_balance.py) | 주문/계좌 > 해외주식 체결기준현재잔고 [v1_해외주식-008] | REST | `/uapi/overseas-stock/v1/trading/inquire-present-balance` | `CTRP6504R` |
| [`inquire_psamount`](examples_llm/overseas_stock/inquire_psamount/inquire_psamount.py) | 주문/계좌 > 해외주식 매수가능금액조회 [v1_해외주식-014] | REST | `/uapi/overseas-stock/v1/trading/inquire-psamount` | `TTTS3007R` |
| [`order`](examples_llm/overseas_stock/order/order.py) | 주문/계좌 > 해외주식 주문 [v1_해외주식-001] | REST | `/uapi/overseas-stock/v1/trading/order` | `TTTT1002U` |
| [`order_resv`](examples_llm/overseas_stock/order_resv/order_resv.py) | 주문/계좌 > 해외주식 예약주문접수[v1_해외주식-002] | REST | `/uapi/overseas-stock/v1/trading/order-resv` | `TTTT3014U` |
| [`order_resv_ccnl`](examples_llm/overseas_stock/order_resv_ccnl/order_resv_ccnl.py) | 주문/계좌 > 해외주식 예약주문접수취소[v1_해외주식-004] | REST | `/uapi/overseas-stock/v1/trading/order-resv-ccnl` | `TTTT3017U` |
| [`order_resv_list`](examples_llm/overseas_stock/order_resv_list/order_resv_list.py) | 주문/계좌 > 해외주식 예약주문조회[v1_해외주식-013] | REST | `/uapi/overseas-stock/v1/trading/order-resv-list` | `TTTT3039R` |
| [`order_rvsecncl`](examples_llm/overseas_stock/order_rvsecncl/order_rvsecncl.py) | 주문/계좌 > 해외주식 정정취소주문[v1_해외주식-003] | REST | `/uapi/overseas-stock/v1/trading/order-rvsecncl` | `TTTT1004U` |
