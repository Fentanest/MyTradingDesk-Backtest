# 브로커 API 재대조 (2026-09-24)

공개 포털의 정적 명세·공지·샘플 압축본을 `curl`로 수집해 2026-09-19 첨부와 비교했다. 수집 URL·시각·바이트·SHA-256은 [첨부 목록](./attachments/MANIFEST.md)에 기록했다. (출처: `attachments/MANIFEST.md`; `broker-api-changes-20260919-ko.md`)

## 변경 사항 요약

| 증권사 | 항목 | 9/19 | 9/24 | 우리 영향(코드 경로) |
|---|---|---|---|---|
| Toss | OpenAPI·AsyncAPI JSON | 9/19 스냅샷 | 두 파일 모두 SHA-256 동일 | 명세 변경 없음; 두 원본 해시 비교 (출처: `attachments/toss/openapi.json`·`openapi-20260924.json`, `asyncapi.json`·`asyncapi-20260924.json`) |
| Kiwoom | API ID·필드 | API ID 345개 | API ID 345개; ID 추가·삭제 없음, 83개 API의 `apiTrIo` 변경 | F4·F5 응답 필드 삭제와 F4·F5·FE·FT 입력 필수화; 현재 api-gateway-go의 해당 TR 소비자 없음 (출처: `attachments/kiwoom/getApiInfoListAjax.json`·`getApiInfoListAjax-20260924.json` 차분, [한국어 정본](./kiwoom-rest-api-structure-and-functional-spec-ko.md)) |
| Kiwoom | 샘플 코드 | 9/19 `main.zip` | SHA-256 동일 | 샘플 변경 없음 (출처: `attachments/kiwoom/main.zip`·`main-20260924.zip`) |
| Kiwoom | 공지 | 9/19 공지 목록 | 공개 목록 재수집 실패 | 9/19 이후 공지 여부 미확인 (출처: `attachments/MANIFEST.md` 미확보 표) |
| LS증권 | API 그룹·TR | 41그룹·364 TR | 41그룹·364 TR; 집합 추가·삭제 없음 | API 목록 변경 없음 (출처: `ls-sec-openapi-tr-field-spec.json`·`attachments/ls/apis-public-20260924.json` 집합 대조) |
| LS증권 | 표본 TR 필드 | 기존 필드 정본·t8451 9/19 첨부 | 표본 10 TR의 필드 키 집합 동일(공백 정규화 기준); t8436 설명 보강 | 필드 키 변경 없음; t8436의 설명·공백 차분만 별도 확인 (출처: `ls-sec-openapi-tr-field-spec.json`·`attachments/ls/ls_*_property_20260924.json` 대조) |
| LS증권 | 9/19 이후 공지 | 기준일 이후 공지 없음 | 9/21·9/23 공지 확인; 10/1 유량제어 시행 예고 | WebSocket 세션·구독 예산 계획 점검 필요 (출처: `attachments/ls/notice-20260923-20260924.html` 공지 목록·본문) |
| KIS | 전체 문서 엑셀 | 360시트 | 360시트; 시트명 집합·전체 셀 값 동일 | API 셀 내용 변경 없음 (출처: `attachments/kis/kis_api_collection.xlsx`·`kis_api_collection-20260924.xlsx` openpyxl 대조) |
| KIS | 샘플 코드 | 9/19 `main.zip` | SHA-256 동일 | 샘플 변경 없음 (출처: `attachments/kis/main.zip`·`main-20260924.zip`) |
| KIS | 공개 공지 | 9/16 비공개 유량제한 공지 | 9/19 이후 게시글 없음; 9/16 본문 재조회 400 | 유량제한 본문 미확보 (출처: `attachments/kis/notices-20260924.json`; 상세 GET 400 응답 기록은 `attachments/MANIFEST.md` 미확보 표) |

## 상세 확인

### Toss

`openapi.json`과 `asyncapi.json`의 9/19·9/24 수집본 SHA-256이 각각 같다. 스키마 변경 건수는 0이다. 개발자 페이지의 동적 내용 전체까지 동일하다는 판단은 포함하지 않는다. (출처: `attachments/MANIFEST.md`의 Toss 4행)

### Kiwoom

`resp_data[].apiId` 집합을 비교하면 추가·삭제가 없다. `(headBodyTp, inptOutputTp, itemId)` 기준 필드 키는 F4·F5 응답에서 `- stexTp`가 각각 삭제됐고 추가는 없다. 변경 API는 83개(실시간 F4·F5·FE·FT 4개, 그 외 79개)다. 공통 필드의 `itemDc` 751건(실시간 172·그 외 579), `itemNm` 4건, `esntYn` 4건, `sampData` 1건이 변경됐다. (출처: `attachments/kiwoom/getApiInfoListAjax.json`·`getApiInfoListAjax-20260924.json`의 `resp_data[].apiTrIo` 대조)

`ka10004`의 `bid_req_base_tm` 설명은 `YYYYMMDD`에서 `HHmmss`로 바뀌었다. F4·F5·FE·FT의 입력 `data`는 필수 여부가 빈값에서 `Y`로 바뀌었다. api-gateway-go의 Go 파일에서 해당 실시간 TR 문자열과 `stexTp` 참조는 2026-09-24 검색 결과 0건이다. 이후 WebSocket 구현자는 요청 필수값과 F4·F5의 삭제된 응답 필드를 새 명세로 확인해야 한다. (출처: 같은 두 JSON의 해당 API ID·필드 차분, `apps/open-trading-api/api-gateway-go` 검색)

샘플 저장소 zip 해시는 동일하다. 공지 목록은 공개 호출에서 오류가 반환돼 9/19 이후의 게시 여부를 확인하지 못했다. (출처: `attachments/MANIFEST.md`의 Kiwoom 행과 미확보 표)

### LS증권

공개 `/api/apis/public?size=100` 응답의 그룹명·TR 코드 집합을 기존 JSON과 비교했다. 두 집합 모두 추가·삭제가 없다. 표본 TR 10개는 공개 `property/{trId}` 원본을 다시 받았고 키 집합은 공백 정규화 후 동일하다. `t8436`의 ETF·SPAC·종목구분 설명이 채워지고 `tr_cont`의 HTML 줄바꿈이 텍스트 줄바꿈으로 바뀌었다. (출처: `attachments/ls/apis-public-20260924.json`·`ls-sec-openapi-tr-field-spec.json`; `attachments/ls/ls_t8436_property_20260924.json`)

9/21 「LS증권 API 투자전략센터 오픈 안내」와 9/23 「OPEN API 시스템 작업 및 유량제어 시행 안내」가 9/19 이후 목록에 있다. 9/23 공지는 9/27 작업과 10/1부터 기존 IP당 20세션·무제한 구독을 계좌(앱키)당 3세션·세션당 200구독으로 바꿀 예정이라고 적고, 동일 종목의 다른 실시간 TR을 개별 구독으로 센다고 설명한다. 적용 후 실제 응답은 미검증이다. (출처: `attachments/ls/notice-20260923-20260924.html`의 목록과 9/23 공지 본문)

### KIS

엑셀의 시트명 집합과 각 시트의 셀 값을 `openpyxl`로 대조했다. 시트·셀 차이는 없으며 zip 내부의 `docProps/core.xml`만 다르다. 샘플 저장소 zip은 9/19와 해시가 같다. (출처: `attachments/kis/kis_api_collection.xlsx`·`kis_api_collection-20260924.xlsx`와 두 `main.zip` 대조)

공개 공지 목록에서 9/19 이후 게시글은 확인되지 않았다. 9/16 「[중요] API 유량제한 적용 안내」는 목록의 `isPrivate=true`이며 상세 GET이 400 `post.forum.read 권한이 없습니다`를 반환해 본문을 확보하지 못했다. (출처: `attachments/kis/notices-20260924.json`; `attachments/MANIFEST.md` 미확보 표)
