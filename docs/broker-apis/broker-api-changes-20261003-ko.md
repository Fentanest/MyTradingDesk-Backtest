# 브로커 API 재대조 (2026-10-03)

공개 포털의 정적 명세·공지·샘플 압축본을 2026-10-03 전경 실행으로 재수집해 2026-09-24 첨부와 전수 비교했다. 수집 URL·시각·바이트·SHA-256은 [첨부 목록](./attachments/MANIFEST.md)에 기록했다. (출처: `attachments/MANIFEST.md`; `broker-api-changes-20260924-ko.md`)

## 변경 사항 요약

| 증권사 | 항목 | 9/24 | 10/03 | 우리 영향(코드 경로) |
|---|---|---|---|---|
| Toss | OpenAPI JSON | OpenAPI 1.2.17 | OpenAPI 1.2.19 (421,342바이트) | 스키마 엔드포인트 변경 없음; `modifyConditionalOrder` 설명에 본문 파라미터(`type`·`quantity`·`orderType`·`expireDate`) 명시, `POST /oauth2/token` 400 에러 응답 및 예제 4종 상세화 (출처: `attachments/toss/openapi-20261003.json`) |
| Toss | AsyncAPI JSON | 9/24 스냅샷 | SHA-256 동일 (41,523바이트) | 웹소켓 명세 변경 없음 (출처: `attachments/toss/asyncapi-20261003.json`) |
| Kiwoom | API ID·필드 | API ID 345개 | API ID 345개 유지; 12개 API 변경 (차트 6종 신규 필드 추가) | 국내 차트 6종(`ka10081`·`ka10082`·`ka10083`·`ka10094`·`ka10080`·`ka10079`)에 `upd_rt`(수정비율)·`upd_stkpc_tp`(수정구분자) 응답 필드 추가; `usa20590`(미국주식 일별주가) `trde_prica` 단위 오류 정정(`1000USD`→`USD`); `usa20100` 설명 보강, `00` 수수료/세금 필드명 변경, `ust21150` 시간 표기 보강, `ka10099`·`kt00001` 배열 순서 변경 (출처: `attachments/kiwoom/getApiInfoListAjax-20261003.json`) |
| Kiwoom | 샘플 코드 | 9/24 `main.zip` | SHA-256 동일 (1,824,824바이트) | 샘플 저장소 변경 없음 (출처: `attachments/kiwoom/main-20261003.zip`) |
| Kiwoom | 공지·첨부 | 공개 호출 실패(미확보) | 공지 50건 및 주요 공지(seqid 59~63) 본문, 첨부파일 2건 전수 확보 | 9/24 이후 신규 공지 없음(최신 9/21 seqid 63); seqid 28 HTS-REST 매칭 엑셀·PDF 첨부 확보 (출처: `attachments/kiwoom/noticeList-20261003.json`, `notices-detail-20261003.json`, `kiwoom_tr_matching_251106-20261003.xlsx`·`pdf`) |
| LS증권 | API 그룹·TR | 41그룹·364 TR | 41그룹·368 TR (+4 TR 추가) | `[해외주식] 시세` 그룹에 `g3111`(해외주식API인기TOP50)·`g3112`(해외주식API시세순위)·`g3116`(해외주식API테마별미국ETF)·`g3117`(해외주식API테마설명) 신규 추가 (출처: `attachments/ls/apis-public-20261003.json`) |
| LS증권 | 공지 및 TR 필드 | 9/23 유량제어 공지 | 9/28 공지(10/3 시행) 확인; 표본 TR 10종 해시 동일 | 9/28 공지에서 해외주식 4 TR 추가 및 옵션전광판(`t2301`·`t8460`) `jisuconv` 6.2→10.2 변경 예고. 포털 `property` 실측치는 현재 6.2 유지 중(포털 DB 반영 지연); 기존 10종 표본 TR 필드 키 동일 (출처: `attachments/ls/notice-20260928-20261003.json`, `ls_*_property_20261003.json`) |
| KIS | 전체 문서 엑셀 | 360시트 (1,329,293바이트) | 360시트 (1,329,348바이트); 2개 시트 셀 값 변경 | `선물옵션 실시간체결통보`에 `CNTG_ISNM40`(체결종목명) 응답 필드 추가; `해외주식 실시간지연체결가` `시장구분` 설명 정정(`1: 프리, 2: 정규, 3: 애프터`) (출처: `attachments/kis/kis_api_collection-20261003.xlsx`) |
| KIS | 샘플 코드 | 9/24 `main.zip` | 11개 파일 수정 (6,895,956바이트) | 국내주식 웹소켓(KRX/NXT/통합 체결 및 호가) 예제 코드 보강 (출처: `attachments/kis/main-20261003.zip`) |
| KIS | 공개 공지 | 9/16 유량제한(비공개) | 9/24 이후 신규 공지 없음(0건) | 공지 목록 100건 확인, 신규 게시물 없음 (출처: `attachments/kis/notices-20261003.json`) |

## 상세 확인

### Toss

1. `openapi-20261003.json`의 버전이 `1.2.17`에서 `1.2.19`로 판올림됐다. 스키마 경로 및 컴포넌트 모델의 추가·삭제는 0건이다.
2. `POST /api/v1/conditional-orders/{conditionalOrderId}/modify`의 description 문구가 본문 전체 재설정 파라미터(`type`·`quantity`·`orderType`·`expireDate`·`first`/`second`)를 구체적으로 열거하도록 보강됐다.
3. `POST /oauth2/token`의 400 `invalid_request` 응답 설명이 대폭 보강되었으며, 기존 단일 예제에서 `missingClientSecret`, `missingGrantType`, `malformedCredentials`, `unsupportedGrantType` 4개 세부 예제로 분리되어 `error_description` 형식이 상세화됐다.
4. `asyncapi-20261003.json`의 SHA-256은 9/19·9/24 수집본과 동일하다 (`13025105...`). (출처: `attachments/toss/openapi-20261003.json`, `asyncapi-20261003.json`)

### Kiwoom

1. `resp_data[].apiId` 집합은 345개로 동일하다 (추가·삭제 0건).
2. 변경된 API는 12개다:
   - **국내 차트 6종 신규 필드 추가**: `ka10081`(일봉), `ka10082`(주봉), `ka10083`(월봉), `ka10094`(년봉), `ka10080`(분봉), `ka10079`(틱)의 응답 레코드에 `upd_rt`(수정비율, String)와 `upd_stkpc_tp`(수정구분자, String, `,`구분 복수 출력 가능 `1:유상증자, 2:무상증자, 4:배당락, 8:액면분할, 16:액면병합, 32:기업합병, 64:감자, 256:권리락`)가 추가되었고, `apiInfo.rsltData` 예시에도 반영됐다.
   - **미국주식 일별주가(`usa20590`) 단위 정정**: `trde_prica`(누적금액)의 단위 설명이 `단위: 1000USD`에서 `단위: USD`로 정정됐다.
   - **미국주식 현재가 종목정보(`usa20100`)**: `trd_susp_tp`(거래정지여부) 설명에 `0:정상 <br/> ※ 거래정지 종목은 조회되지 않아 사실상 0고정값 입니다.` 문구가 추가됐다.
   - **실시간 주문체결(`00`)**: 응답 필드명 `당일매매수수료` → `매매수수료`, `당일매매세금` → `매매세금`으로 명칭이 일반화됐다.
   - **미국주식 일별 주문체결내역(`ust21150`)**: `ord_dt`에 `자정이 아닌 애프터마켓 종료 후에 다음날로 변경 됩니다.` 안내가 추가되고 시간 필드에 `한국 시간(KST)` 표기가 정합화됐다.
   - **`ka10099`(종목정보 리스트) 및 `kt00001`(예수금상세현황)**: 필드 키 추가/삭제 없이 배열 내 순서만 조정됐다.
3. 9/24에 비대화 환경 오류로 미확보 상태였던 공지 목록(`noticeList-20261003.json`, 50건)과 주요 공지 본문(`notices-detail-20261003.json`, seqid 59~63) 및 seqid 28 첨부파일(`kiwoom_tr_matching_251106-20261003.xlsx`·`pdf`)을 전수 확보했다. 9/24 이후 신규 공지는 0건이다. (출처: `attachments/kiwoom/getApiInfoListAjax-20261003.json`, `attachments/kiwoom/noticeList-20261003.json`)

### LS증권

1. 공개 그룹은 41개로 동일하며, 총 TR은 364개에서 368개로 4개 증가했다.
   - 신규 추가 TR: `g3111`(해외주식API인기TOP50, `57b9123b...`), `g3112`(해외주식API시세순위, `0078b003...`), `g3116`(해외주식API테마별미국ETF, `bb40eefc...`), `g3117`(해외주식API테마설명, `e1311d61...`)가 `[해외주식] 시세` 그룹에 추가됐다.
2. 9/28 공지(`[공지] 해외주식TR 추가 및 옵션전광판 TR 필드 사이즈 변경 공지 (10/3)`)가 확인됐다:
   - 10/3 09:00 예정으로 상기 해외주식 4 TR 추가와 `t2301OutBlock1.jisuconv` 및 `t8460OutBlock1/2.jisuconv`(지수환산) 필드 크기를 `6.2` → `10.2`로 변경한다고 공지했다.
   - 그러나 10/3 15:12 포털 `property/{trId}` 실측 API 응답에서는 `t2301`과 `t8460`의 `jisuconv`가 여전히 `propertyLength: 6.2`로 조회되어 포털 가이드 DB 반영이 지연된 상태임이 확인됐다.
3. 9/24에 수집했던 10종 표본 TR(`t8451`·`t8412`·`t8409`·`t8436`·`CSPAT00601`·`CSPAT00701`·`CSPAT00801`·`SC1`·`AS1`·`t1511`)의 property JSON은 SHA-256이 9/24 사본과 100% 동일하다. (출처: `attachments/ls/apis-public-20261003.json`, `attachments/ls/notice-20260928-20261003.json`, `attachments/ls/ls_*_property_20261003.json`)

### KIS

1. 전체 문서 엑셀(`kis_api_collection-20261003.xlsx`)은 360시트를 유지하며, 2개 시트에서 셀 내용 차이가 발생했다:
   - `선물옵션 실시간체결통보`: 입력 예시 `예:101S12` → `HTS ID`로 수정, 응답 필드 `CNTG_ISNM40`(체결종목명, string, 40) 추가.
   - `해외주식 실시간지연체결가`: `시장구분` 설명이 `1:장중,2:장전,3:장후`에서 `1: 프리, 2: 정규, 3: 애프터`로 실제 세션 규격에 맞게 정정됨.
2. 공식 GitHub `main.zip`(`main-20261003.zip`)에서 11개 파일이 수정됐다. 모두 국내주식 실시간 WebSocket 체결 및 호가(KRX/NXT/통합) 예제 코드(`examples_llm/domestic_stock/ccnl_*`, `asking_price_*`) 보강이다.
3. 공개 공지 목록 100건 중 9/24 이후 신규 등록된 게시물은 0건이다. (출처: `attachments/kis/kis_api_collection-20261003.xlsx`, `attachments/kis/main-20261003.zip`, `attachments/kis/notices-20261003.json`)
