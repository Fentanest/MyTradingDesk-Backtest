# 4대 브로커 SOR 라우팅 델타 브리핑

> **기준일:** 2026-09-04  
> **결론:** KIS·키움은 주문 body에 SOR 선택자를 명시하고, LS는
> `MbrNo=KRX|NXT`만 받으며 SOR은 없다. 토스는 거래소 field가 없고 계좌가
> 통합(SOR) 설정이 아니면 422를 반환한다. 현 직렬화기와 LS 사전 차단은
> 이 계약과 일치한다. 키움 0건, 실주문 0건으로 검증했다.

## 근거 스냅샷

| 브로커 | 로컬 원본·최종 반영 | SHA-256 | 주문 계약 |
| --- | --- | --- | --- |
| Toss | `toss_openapi.json` v1.2.14, 2026-09-01 | `a7b32ba754401d13fa649ba91eebd212420eb1afab28e9c2c0d6ea8d43055fed` | 거래소 field 없음; 서버 SOR, 비통합 계좌는 422 |
| Kiwoom | `kiwoom-rest-api.xlsx`, 2026-08-31 | `44ff18fdc0d36a40854edb8cfd63807fce66b670289a0b68929ee46e49e83473` | `dmst_stex_tp=KRX|NXT|SOR`; mock 도메인은 KRX만 |
| LS | `ls-sec-openapi-tr-field-spec.json`, 2026-06-30 | `914f3ccdc587d7c281ad990490b68f569d81027766b0328aa6c5f115d68e8e27` | `CSPAT00601.MbrNo=KRX|NXT`; 공백/기타는 KRX 처리, SOR 없음 |
| KIS | 공식 `domestic_stock_functions.py`, 2026-06-04 | `8040003ad8cd5ac6da914f46d1ad9844f167e78de2c9e5e01e55ab02bedd0151` | `EXCG_ID_DVSN_CD`; 공식 신용주문 설명은 `KRX|NXT|SOR`, 현금주문 예제는 KRX |

2026-09-19 조사에서 LS 명세는 t8451 6개 필드 반영으로 SHA-256이 `85c55d8586263636ce346172afa58757912be47b0c33b77c35f01e14d41d11b1`로 바뀌었다. 위 9월 4일 스냅샷 해시는 그대로 보존하며, `$[11].trs[0].resExample`의 t1901 예시는 두 명세에서 동일하다.

KIS hash는 위 표의 파일에 대한 값이다. 현금주문 함수는
`EXCG_ID_DVSN_CD`를 필수 body field로 직렬화하지만 docstring의 예시 범위는
KRX만 명시한다. SOR 실계좌 수락 여부는 실주문 금지에 따라 확인 범위가
아니며, 본 브리핑은 schema·serializer 표면만 판정한다.

## 브로커별 판정

### KIS

- 출력 field: `EXCG_ID_DVSN_CD`.
- 현 직렬화기는 세션 라우팅이 결정한 `KRX|NXT|SOR`를 그대로 넣고,
  빈 값에만 KRX를 기본으로 넣는다.
- 로컬 순수 serializer 캡처:

```json
{"ACNT_PRDT_CD":"01","CANO":"<redacted>","EXCG_ID_DVSN_CD":"SOR","ORD_DVSN":"00","ORD_QTY":"1","ORD_UNPR":"70000","PDNO":"005930"}
```

### Kiwoom

- `kt10000`/매수·`kt10001`/매도 워크북의 `dmst_stex_tp`는 String, 필수,
  길이 3, `KRX,NXT,SOR`로 명시된다.
- mock 도메인은 워크북에 `KRX만 지원가능`으로 반복 명시된다.
- 현 gateway의 로컬 mock transport 캡처:

```json
{"dmst_stex_tp":"SOR","ord_qty":"1","ord_uv":"70000","stk_cd":"005930","trde_tp":"0"}
```

키움은 실계좌만 연결되어 있으므로 운영 호출은 하지 않았다. 위 body는
`httptest` adapter가 수신한 로컬 바이트에서 계좌·비밀번호를 제외해 기록했다.

### LS

- `CSPAT00601InBlock1.MbrNo`는 거래소 선택자로 `KRX|NXT`만 정의된다.
- 공백이나 기타값도 KRX로 처리되므로, SOR을 upstream에 보내면 오류가
  아니라 조용한 KRX 라우팅이 될 수 있다.
- 현 gateway는 SOR 요청을 adapter 호출 전 HTTP 400으로 차단한다. 회귀 검증에서
  coordinator 호출은 0건이었다.
- 로컬 mock transport에서 NXT 요청이 실제로 캡처된 부분:

```json
{"CSPAT00601InBlock1":{"IsuNo":"A005930","MbrNo":"NXT","OrdPrc":70000,"OrdQty":1,"OrdprcPtnCode":"00"}}
```

### Toss

- 공식 주문 schema에 거래소 선택 field가 없다. broker 서버가 SOR를 수행한다.
- 계좌의 투자자지시 거래소가 통합(SOR)이 아니면 공식 422 예제는
  `investor-exchange-not-integrated`를 반환한다.
- UI는 이 코드를 다음 조치 문구로 바꾸고 원본 코드도 표시한다.

> 토스 계좌의 투자자지시 거래소를 통합(SOR)으로 설정해야 주문할 수 있습니다.  
> 오류 코드: `investor-exchange-not-integrated`

## 델타와 조치

| 대상 | 이전 문구/위험 | 조치 |
| --- | --- | --- |
| 4사 비교서 LS 행 | `exch_cd (KRX,NXT,통합)`으로 잘못 기록 | `MbrNo=KRX|NXT`, SOR 없음으로 정정 |
| Toss 버전 | v1.2.13으로 남아 있음 | 로컬 정본 v1.2.14로 정정 |
| LS SOR | 기타값이 KRX로 silent downgrade될 수 있음 | 전송 전 400 차단 + coordinator 0건 회귀 유지 |
| Toss 422 | 원본 code만으로는 조치가 불명확 | SOR 계좌 설정 안내 + 코드 표시 회귀 유지 |

주문 실행 코드는 변경하지 않았다. 검증은 로컬 schema 파싱, 순수 serializer,
mock HTTP transport, 사전 차단 테스트로만 수행했다. 외부 브로커 호출·키움 호출·실주문은
모두 0건이다.

### 🚨 2026-09-14 당일 기습 공지 (KIS) 반영 델타
- **[CRITICAL]** KIS는 `EXCG_ID_DVSN_CD` 지정뿐만 아니라, **KRX 애프터마켓 전용(41~47)** 및 **NXT 프리마켓 전용(27~29 GTP)** 주문유형(호가구분)을 강제합니다. 기존 정규장 지정가(00)를 그대로 사용할 경우 16시 이후 전면 거부(Reject) 처리되므로 Serializer의 호가구분 변환 로직이 필수적으로 요구됩니다.
- **[CRITICAL]** ETP(ETF/ETN) 종목은 애프터마켓(16:00~20:00) 매매가 원천 불가하므로 사전 차단 필터(Hard Block)에 추가해야 합니다.
