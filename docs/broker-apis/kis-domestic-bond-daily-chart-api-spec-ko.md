# KIS 장내채권 기간별시세(일) 호출 명세

> 최종 원본 대조: 2026-09-02 · 대상 TR `FHKBJ773701C0`

## 결론

장내채권 일봉 조회는 아래 두 query만 사용한다. 날짜 범위나 기간 구분 필드는 현행 공식
사용자 예제의 함수 인자와 요청 파라미터에 없으므로 추가하지 않는다.

| 구분 | 값 |
| --- | --- |
| Method | `GET` |
| Path | `/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice` |
| TR ID | `FHKBJ773701C0` |
| `FID_COND_MRKT_DIV_CODE` | `B` (채권) |
| `FID_INPUT_ISCD` | 장내채권 표준코드/ISIN, 예: `KR2033022D33` |

공식 예제는 첫 응답 header의 `tr_cont`가 `M`이면 다음 요청 header에 `tr_cont: N`을
넣어 이어 읽으며 최대 10페이지에서 멈춘다. 로컬 gateway도 이 계약대로 페이지를 합친 뒤
core-engine에 한 응답으로 전달한다. `tr_cont`는 query가 아니다.

## 원본 근거

- [KIS API 서비스 — 장내채권 기간별시세(일)](https://apiportal.koreainvestment.com/apiservice-summary)
- [KIS 공식 open-trading-api 사용자 예제](https://github.com/koreainvestment/open-trading-api/blob/main/examples_user/domestic_bond/domestic_bond_functions.py)

공식 예제에서 확인한 호출은 `inquire_daily_itemchartprice("B", "KR2033022D33")`이며,
request parameter는 위 두 필드뿐이다. 응답 행은 `output` 배열로 제시된다. 로컬 파서는
공식 `output`과 과거 fixture 호환용 `output2`를 모두 읽되, 신규 호출은 공식 키를 그대로
유지한다.

## 2026-09-02 실응답 확인

`KR2033022D33` 실조회는 `rt_cd=0`, `msg_cd=MCA00000`, `output` 8행을 반환했다. 필드명은
`stck_bsop_date`, `bond_oprc`, `bond_hgpr`, `bond_lwpr`, `bond_prpr`, `acml_vol`로 공식
응답과 일치했다. 당일 무거래 행은 open/high/low와 volume이 0인 반면 `bond_prpr`만 직전
가격을 유지했다. 이는 시장 봉이 아니므로 가격을 합성하지 않고 typed skip으로 분류하며,
행 원문을 `_quarantine/skipped-provider-rows`에 기록한 뒤 나머지 7행만 적재한다.

## 로컬 안전 경계

- 자동 호출 origin은 `ingestion`만 허용한다.
- 허용 tuple은 위 Method·Path·TR ID의 완전 일치뿐이다.
- 주문·계좌·주식·파생 TR은 이 origin으로 호출할 수 없다.
- KIS `rt_cd` 오류, 비 JSON, 10페이지 초과는 적재 성공으로 바꾸지 않는다.
- 실계좌 주문 호출이나 주문 테스트는 이 명세 범위에 없다.
