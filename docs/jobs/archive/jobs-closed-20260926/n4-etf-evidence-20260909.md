# N4-ETF 오프라인 근거 대조 — Codx, 2026-09-09

E0/E1 구현 인수를 위한 조사 기록이다. E3/E4 활성화 판정이 아니다. 원본 추출은 Gemini, 아래 실제 대조는 Codx가 수행했다. runtime adapter/capability/호출 등록 변경0, 키움·LS API 호출0.

## E1' 보존 원본 대조

추적된 원본 세 파일을 실제 SHA256으로 검사했고 Gemini의 값과 일치했다.

- `docs/broker-apis/kiwoom-rest-api.xlsx`: `44ff18fdc0d36a40854edb8cfd63807fce66b670289a0b68929ee46e49e83473`.
- `docs/broker-apis/ls-sec-openapi-tr-field-spec.json`: `914f3ccdc587d7c281ad990490b68f569d81027766b0328aa6c5f115d68e8e27`.
- `docs/broker-apis/ls-sec-openapi-tr-field-spec-ko.md`: `e6ab48cdf5a4ec3e9b8465909a8b669bb418c5903fc7f3ae549fc70031659792`.

workbook의 실제 relationship을 따라 `ETF전체시세요청(ka40004)`/sheetId124/rId127 → `xl/worksheets/sheet124.xml`을 열었다. 44행 `txbs`는 과표기준/String/선택/20이며 설명은 빈값. A55 응답 예제3행 모두 `txbs=""`를 exact 대조했다. 같은069500의 KOSPI100/KOSPI200 상충도 보존하며 종목명으로 값을 보정하지 않는다.

LS JSON `[15].trs[0]`의 TR=`CDPCQ04700`을 assert했다. `props[72]`의 원문 필드명은 `&nbsp;&nbsp;-BoaAmt`, `[77]`은 `&nbsp;&nbsp;-TaxchrBasePrc`; 각각 길이16/20.1, requireYn=Y, description=null이다. field-code 위치 검색 때 HTML 장식을 제거하는 것과 과표 값 자체를 변환하는 것은 구별한다. `resExample.CDPCQ04700OutBlock3=[]`를 assert했다. 거래내역 예제의 계좌 원문을 별도 산출물로 복제하지 않았다.

재현 출력은 `/tmp/todo-execution-20260909/n4-offline-source-verification.json`. 이 예제로 현재 과표 값·기준시각·단위·취득 lot 계보를 입증할 수 없으므로 **E2 판정은 미입증 유지**다. API 전체의 제공 불가 판정으로 확대하지 않는다.

## E5 공개 자료 조사 인수 — 제품 요율은 전행 미확인

Gemini 1차의20행 누락0은 조사 대상 열거만 증명한다. 상세 공식URL/실제 원문 없이 홈페이지와 기존 계약의 `effective_from=2026-09-05`·절사값을 복사한 '공식 확인' 판정은 기각했다. 현 계약은 source_url/verified_at=null, resolution_status=unverified이므로 자기 검증 근거가 될 수 없다.

1차 원출력은 보존하고 상세 공식 URL·실제 조회·원문 SHA·시행/절사 각각의 확인 상태를 요구해 재조사를 진행한다. 전 행 실계좌 적용은 미확인, 제품 요율 변경0이다. E0 차단은 현재 구현 예정이며, 아직 배포된 것으로 보고하지 않는다.


재조회 원문 11개 파일의 실제 SHA256 일치, 계약 고정 row_id20개/predicate/원값20개 전부 일치를 Codx가 확인했다. `pdftotext -layout`으로 KIS 원본 PDF의 뱅키스 표를 직접 추출했고, 키움 공개 약관 JSON의 `chngDt`와 본문을 분리했다. 토스 공지 원문에서는 주문건당 $10 조건·0.01달러 절사·시행일을 별도로 대조했다. 공개 자료만 읽었으며 인증·계좌·주문 호출은 없다.

2차 Gemini 산출물도 그대로 인수하지 않았다. KIS 설명서 개정일(2026-01-02)과 키움 페이지 변경일(8/13·8/20)은 요율 시행일 증거가 아니므로 시행일을 null/미확인으로 정정했다. KIS 해외주식 페이지1783~1784행의 원화 기준 절사는 USD 절사 근거가 아니므로 미확인으로 정정했다. 토스 JSON 요약에서 `$10`이 `0`으로 손상된 문구도 원문으로 바로잡았다. 구 산출물은 보존한다.

인수 산출물: `/tmp/todo-execution-20260909/n4-e5-root-verified.json`, SHA256 `6cb37c9c3c6a5872e39bfbdd9abe8268b54b8bc728dbaadd038fdbf09d3bc1b0`. 원문 manifest11개·20행·판정 수정 근거를 포함한다. 전행 실계좌 적용은 미확인이며 contract mutation0, resolver eligibility 변경0이다. E5 조사에서 공개 근거가 부족한 행은 미확인으로 종결하며 E0·E2·E3/E4 게이트는 그대로 적용한다.

## 2026-09-13 E2 가용성 판정 조사 종결 — Codx

Gemini Flash가 원 정본 §2-B/§2-C의 종료 조건을 대조했고 Codx가 해당 문구와 기존 원증거를 확인했다. 기존 오프라인 원본3개 SHA는 현재도 동일하며 빈 txbs3건·LS 빈 OutBlock3의 보존 결과를 재사용한다. 정본의 ‘의미 입증 자료 없음은 E2 미입증/E3 미확정이라는 정상 종료’에 따라 **E2 조사 산출물을 미입증으로 종결**한다. API 전체의 제공 불가를 증명한 것은 아니다. 재현/인수 기록은 `/tmp/todo-execution-20260909/n4-e2-closure-20260913.json`.

E0/E1은 이미 배포한 계약을 유지한다. E3/E4 계산 활성화는 필요한 분류·현재/취득 과표·계보·계좌 지위·단위/절사 근거가 갖춰질 때까지 보류이며 ‘영구 차단’이라는 Gemini 표현은 채택하지 않는다. 기존 적격 opaque_total 계약도 그대로다. E5 조사는 기존20행 unverified 유지 종료를 인수하며 요율 활성화 완료로 세지 않는다. 이번 변경은 문서 판정뿐, 새API/제품/요율/배포 변경0이다.

## 현재 정본의 발행 범위 종결

정본 §7은 E0→E1→E1′→E2와 독립E5를현재발주로정하고, E3/E4는E2입증뒤**별도정본화**하도록명시한다. E0/E1구현·독립검수·실제배포, E1′원본대조, E2미입증정상종료, E5전20행미확인허용종료를모두인수했으므로 **N4 현재 정본 발행 범위는 완료**다. 세후계산활성화/실제4사계좌요율검증완료를뜻하지않는다. E3/E4는새근거와후속정본화가필요한조건부후속으로남기며이번구현누락으로혼동하지않는다.
