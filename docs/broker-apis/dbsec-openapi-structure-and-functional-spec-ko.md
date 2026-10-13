# DB증권 OpenAPI 구조 및 상세 기능 명세

작성일: 2026-09-24. 범위: 공개 API 명세와 공개 포털 게시글·첨부의 문서 대조. 인증 호출·주문 실행은 이 문서의 검증 범위가 아니다. (출처: `dbsec-openapi-tr-field-spec.json`; `attachments/dbsec/portal-posts-20260924.json`)

## 출처와 원자료

| 원자료 | 범위 | 확인 기준 |
|---|---|---|
| `dbsec-openapi-tr-field-spec.json` | API 166개·그룹 19개·필드 6961개 | API 원본 JSON 전수 집계 |
| `dbsec-openapi-tr-field-spec-ko.md` | API별 필드 전수표 | 원본 JSON의 사람이 읽는 표 |
| `attachments/dbsec/portal-posts-20260924.json` 및 `attachments/dbsec/dataroom-posts-full-20260924.json` | 공지 64건·FAQ 8건·자료실 목록 4건 | 게시글 JSON 집계 |
| `attachments/dbsec/`의 공개 첨부와 `work4/{bot,chart,price,futures}` | 예제·가이드 | 파일 내부 경로를 본문에 표기 |

출처 표기에서 API는 이름과 `accessUrl`, 게시글은 게시판·제목·게시일, 첨부는 파일과 내부 경로로 식별한다. 원자료에 없는 동작은 미확인으로 남긴다. (출처: 위 원자료 목록)

## 목차

- [1. 온보딩·인증·도메인·공통 헤더·유량 제한](#section-1)
- [2. 웹소켓 실시간 — 접속·등록·한도·체결통보](#section-2)
- [3. 국내주식 주문·정정·취소 — KRX/NXT·호가유형·시간외](#section-3)
- [4. 국내 시세·차트 — 현재가·호가·일/주/월·분·틱·연속조회](#section-4)
- [5. 계좌 조회, 해외주식, 선물옵션, 채권](#section-5)
- [6. 오류 코드, 공지·FAQ 전체, 첨부 자료 분석](#section-6)
- [7. 기존 4개사와의 차이·우리 적용 판단·미확인 목록](#section-7)

<a id="section-1"></a>

## 1. 온보딩·인증·도메인·공통 헤더·유량 제한

### 1.1. 온보딩 절차 및 조건
DB금융투자의 Open API 서비스를 이용하기 위한 기본 온보딩 요건과 앱 발급 절차는 다음과 같다.
* **이용 대상 및 조건**: DB금융투자 Open API의 기본 제공 대상은 개인 계좌고객에 한정된다 (출처: [faq] Open API 시세 정보 이용안내).
* **법인 고객 조건**: 법인 계좌고객이나 제휴사가 API(특히 시세정보)를 이용하기 위해서는 코스콤 데이터팀 및 한국거래소 등과 별도의 정보이용계약 체결이 필수적으로 요구된다 (출처: [faq] Open API 시세 정보 이용안내). 정보이용계약 없이 상업적 또는 비상업적 목적(UI 화면 표출 방식 포함)으로 시세를 수신하여 활용하는 행위는 허용되지 않으며, 적발 시 정보 제공이 중단될 수 있다 (출처: [faq] Open API 시세 정보 이용안내).
* **API 신청 가능 계좌**: 서비스를 신청할 수 있는 계좌의 종류는 「1. 종합매매 2. 국내선물옵션 3. 해외주식 4. 해외선물옵션 5. CMA 6. 매매형연금 7. 중개형ISA」로 총 7가지이다 (출처: [faq] OpenAPI 신청가능 계좌구분 안내).
* **앱키와 계좌 매핑**: 공지사항에 안내된 유량 제어가 '앱(계좌)별'로 이루어지고 있다는 점에서, 앱키 하나당 1개의 계좌가 연결되어 동작하는 1:1 관계로 추정된다 (출처: [notice] Open API 호출 유량 안내 추정).
* **모의투자 이용 절차**: 모의투자 서비스 이용을 위해서는 먼저 DB증권 홈페이지(주식/선물옵션 > 모의투자 > 상시모의투자)에서 상시모의투자 참가신청을 완료하여 모의투자전용 계좌를 발급받아야 한다 (출처: [faq] OpenAPI 모의투자 앱 신청방법). 이후 OpenAPI 포털의 '모의투자OpenAPI' 메뉴에서 발급된 모의투자 계좌를 선택하여 앱 신청이 가능하다 (출처: [faq] OpenAPI 모의투자 앱 신청방법).
* **모의투자 지원 범위**: 국내주식, 해외주식, 국내선물옵션을 지원하며, 해외선물옵션의 경우는 모의투자를 지원하지 않는다 (출처: [faq] OpenAPI 모의투자 앱 신청방법).

### 1.2. 인증 및 토큰 발급
DB금융투자 Open API는 OAuth2 기반의 접근토큰을 사용하여 인증을 수행한다. 웹소켓 전용의 별도 접속키 발급 API는 OpenAPI 명세서상 명시적으로 확인되지 않는다 (출처: dbsec-openapi-tr-field-spec.json 미확인).

#### 1.2.1. 접근토큰 발급 (API: `/oauth2/token`)
* **API 설명**: 「본인을 인증하는 확인 절차로, 접근 토큰을 부여받아 오픈 API 활용이 가능합니다.」 (출처: API명(접근토큰 발급))
* **발급 유량 제한**: 서버 부하 방지를 위해 토큰 발급 API의 호출 유량은 「1분에 1건」으로 엄격하게 제한된다 (출처: [notice] Open API 호출 유량 안내, API명(접근토큰 발급)).
* **유효 기간**: 발급된 접근토큰의 유효기간은 개인 및 법인 구분 없이 「신청일시로부터 24시간」이다 (출처: API명(접근토큰 발급)).
* **재발급 규칙**: 「유효기간 만료 전 토큰을 발급을 하는경우, 동일한 토큰이 발급됩니다. (만료기간도 동일)」 (출처: API명(접근토큰 발급)). 만약 유효기간 만료 전에 새로운 토큰이 필요한 경우라면, 기존 접근토큰 폐기 절차를 선행한 후 재발급 받아야 한다 (출처: API명(접근토큰 발급)).

| 구분 | 파라미터명 (propertyCd) | 한글명 (propertyNm) | 필수 여부 | 설명 |
|---|---|---|---|---|
| Request Header | `content-type` | 컨텐츠타입 | Y | 「OAuth2 호출 Request Body 포맷으로 "application/x-www-form-urlencoded" 설정」 (출처: API명(접근토큰 발급)) |
| Request Body | `grant_type` | 권한부여 Type | Y | 「"client_credentials" 고정」 (출처: API명(접근토큰 발급)) |
| Request Body | `appkey` | 고객 앱Key | Y | 「포탈에서 발급된 고객의 앱Key」 (출처: API명(접근토큰 발급)) |
| Request Body | `appsecretkey` | 고객 앱 비밀Key | Y | 「포탈에서 발급된 고객의 앱 비밀Key」 (출처: API명(접근토큰 발급)) |
| Request Body | `scope` | scope | Y | 「"oob" 고정」 (출처: API명(접근토큰 발급)) |
| Response Header| `content-type` | 컨텐츠타입 | Y | 「OAuth2 호출 Request Body 포맷으로 "application/x-www-form-urlencoded"」 (출처: API명(접근토큰 발급)) |
| Response Body | `token` | 접근토큰 | Y | 「G/W 에서 발급하는 접근토큰」 (출처: API명(접근토큰 발급)) |
| Response Body | `expire_in` | 접근토큰 유효기간 | Y | 「유효기간(초)」 (출처: API명(접근토큰 발급)) |
| Response Body | `scope` | scope | Y | 「"oob"」 (출처: API명(접근토큰 발급)) |
| Response Body | `token_type` | 토큰 유형 | Y | 「Bearer」 (출처: API명(접근토큰 발급)) |

#### 1.2.2. 접근토큰 폐기 (API: `/oauth2/revoke`)
* **API 설명**: 「발급받은 접근토큰을 더 이상 활용하지 않을 때 사용합니다.」 (출처: API명(접근토큰 폐기))

| 구분 | 파라미터명 (propertyCd) | 한글명 (propertyNm) | 필수 여부 | 설명 |
|---|---|---|---|---|
| Request Header | `content-type` | 컨텐츠타입 | Y | 「OAuth2 호출 Request Body 포맷으로 "application/x-www-form-urlencoded" 설정」 (출처: API명(접근토큰 폐기)) |
| Request Body | `appkey` | 고객 앱Key | Y | 「포탈에서 발급된 고객의 앱Key」 (출처: API명(접근토큰 폐기)) |
| Request Body | `appsecretkey` | 고객 앱 비밀Key | Y | 「포탈에서 발급된 고객의 앱 비밀Key」 (출처: API명(접근토큰 폐기)) |
| Request Body | `token_type_hint`| 토큰 유형 hint | Y | 「access_token, refresh_token 토큰 타입」 (출처: API명(접근토큰 폐기)) |
| Request Body | `token` | 접근토큰 | Y | 접근토큰 값 (출처: API명(접근토큰 폐기)) |
| Response Header| `content-type` | 컨텐츠타입 | Y | 「OAuth2 호출 Request Body 포맷으로 "application/x-www-form-urlencoded"」 (출처: API명(접근토큰 폐기)) |
| Response Body | `code` | 응답코드 | Y | 결과 응답 코드 값 (출처: API명(접근토큰 폐기)) |
| Response Body | `msg` | 응답메세지 | Y | 결과에 대한 상세 메시지 (출처: API명(접근토큰 폐기)) |

### 1.3. 접속 도메인 및 포트 통계
DB금융투자 OpenAPI의 REST 및 WebSocket 도메인은 환경(실전/모의)에 따라 구분되어 제공된다. 제공되는 전체 166개 API에 대해 수집된 통계는 다음과 같다 (출처: dbsec-openapi-tr-field-spec.json).

| 환경 분류 | 프로토콜 | 도메인 및 포트 (Domain) | 배정된 API 수 | 비고 |
|---|---|---|---|---|
| 실전투자 | REST | `https://openapi.dbsec.co.kr:8443` | 113 개 | 일반 기능 호출용 REST API 서버 (출처: dbsec-openapi-tr-field-spec.json) |
| 실전투자 | WebSocket | `wss://openapi.dbsec.co.kr:7070` | 47 개 | 실시간 시세 및 체결 조회용 웹소켓 (출처: dbsec-openapi-tr-field-spec.json) |
| 실전투자 | WebSocket | `wss://openapi.dbsec.co.kr:7071` | 6 개 | 특정 실시간 서비스용 분리 웹소켓 포트 (출처: dbsec-openapi-tr-field-spec.json) |
| 모의투자 | REST | `null` (값 없음) | 119 개 | 모의투자의 경우 REST API 도메인이 JSON 스펙상 null로 기재되어 있음 (출처: dbsec-openapi-tr-field-spec.json) |
| 모의투자 | WebSocket | `wss://openapi.dbsec.co.kr:17070` | 47 개 | 모의투자 웹소켓 연결용 분리 포트 도메인 (출처: dbsec-openapi-tr-field-spec.json) |

### 1.4. 공통 요청/응답 헤더 분석
REST API 호출 시 공통적으로 포함되는 헤더들의 사용 빈도는 전체 166개 API 명세서를 분석한 결과 다음과 같이 집계되었다 (출처: dbsec-openapi-tr-field-spec.json).

#### 1.4.1. 공통 요청 헤더 (Request Headers)
| 헤더 필드명 (propertyCd) | 등장 API 수 | 필수 지정 API 수 | 설명 (추정 포함) |
|---|---|---|---|
| `content-type` | 113 개 | 113 개 | 요청 바디의 컨텐츠 형식 정의 (출처: dbsec-openapi-tr-field-spec.json) |
| `authorization` | 111 개 | 111 개 | OAuth2 Bearer 접근 토큰 전달용 헤더 (출처: dbsec-openapi-tr-field-spec.json) |
| `cont_yn` | 110 개 | 108 개 | 페이징 등의 연속조회 여부를 나타내는 헤더 (출처: dbsec-openapi-tr-field-spec.json) |
| `cont_key` | 110 개 | 91 개 | 연속조회를 이어나가기 위한 기준 키 값 (출처: dbsec-openapi-tr-field-spec.json) |
| `mac_address` | 110 개 | 91 개 | 보안 검증 및 기기 식별용 MAC 주소 (출처: dbsec-openapi-tr-field-spec.json) |
| `token` | 53 개 | 53 개 | 특정 트랜잭션 등급의 API에서 요구되는 추가 토큰 (출처: dbsec-openapi-tr-field-spec.json) |
| `tr_type` | 53 개 | 53 개 | 거래 종류와 성격을 구분하기 위한 헤더 (출처: dbsec-openapi-tr-field-spec.json) |

#### 1.4.2. 공통 응답 헤더 (Response Headers)
| 헤더 필드명 (propertyCd) | 등장 API 수 | 필수 지정 API 수 | 설명 (추정 포함) |
|---|---|---|---|
| `content-type` | 113 개 | 113 개 | 응답 바디의 컨텐츠 형식을 클라이언트에게 알림 (출처: dbsec-openapi-tr-field-spec.json) |
| `cont_yn` | 110 개 | 105 개 | 연속조회해야 할 데이터가 후속으로 남아있는지 여부 (출처: dbsec-openapi-tr-field-spec.json) |
| `cont_key` | 110 개 | 1 개 | 다음 데이터 조회 시 요청 헤더에 담아 전송할 키 (출처: dbsec-openapi-tr-field-spec.json) |
| `tr_cd` | 53 개 | 53 개 | 응답으로 반환된 서버 측의 거래 처리 코드 (출처: dbsec-openapi-tr-field-spec.json) |

### 1.5. 유량 제한 정책 (Rate Limits)
원본 JSON의 `transactionPerSec`에는 숫자와 `-`가 혼재한다. API별 값은 각 TR 명세를, 앱·웹소켓 총괄 한도는 FAQ 본문을 따른다. (출처: 분차트조회(/api/v1/quote/kr-chart/min); [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08))

#### 1.5.1. Rest API 유량 제어
* **앱 단위 기본 유량**: 「앱(계좌)별 유량제어 : 20 TPS (1초당 20건)」 (출처: [faq] Open API 호출 유량 안내 - 2026.9.14 기준)
* **API 단위 제어**: 각 API별로 별도의 제어가 존재하며 (예: 주식종합주문 10TPS, 주식 잔고조회 2TPS 등) 이 제한을 넘지 않는다면 앱 단위 유량 한도(20 TPS) 내에서 다른 API의 즉시 호출에는 제약이 없다 (출처: [faq] Open API 호출 유량 안내 - 2026.9.14 기준).
* **접근토큰 발급 제한**: 보안 및 서버 부하 방지를 위해 접근토큰 발급 API(`/oauth2/token`)는 1분에 1건만 호출 가능하다 (출처: [faq] Open API 호출 유량 안내 - 2026.9.14 기준).
* **정책 변경 사례**: 시스템 부하 관리를 위해 특정 API에 대한 유량이 하향 조정되기도 하며, 실제로 "옵션전광판조회 API"의 경우 유량 한도가 기존 2 TPS에서 1 TPS로 변경된 바 있다 (출처: [notice] 옵션전광판조회 API 유량제어 정책 변경 안내).

#### 1.5.2. WebSocket 유량 제어
실시간 시세 및 체결 정보를 제공하는 웹소켓 통신은 리소스 관리를 위해 접속 및 구독 측면에서 다음과 같이 제약된다 (출처: [faq] Open 실시간 정보 호출 유량 안내 - 2026.9.14 기준).
* **앱(계좌)별 세션 제한**: 「앱(계좌)별 : 2 세션 (Websocket Connection 기준)」 (출처: [faq] Open API 호출 유량 안내 - 2026.9.14 기준)
* **실시간 시세 구독 제한**: 「각 세션당 50종목 (2세션 전부 사용기준 100종목)」 (출처: [faq] Open API 호출 유량 안내 - 2026.9.14 기준)
* **연결 빈도 제한**: 잦은 재접속을 방지하기 위해 웹소켓 연결 횟수는 「6 TPM (1분당 6건 connection 가능)」으로 제한된다 (출처: [faq] Open API 호출 유량 안내 - 2026.9.14 기준).
* **IP별 한도**: 한 IP당 포트별로 최대 40개의 세션까지 연결이 가능하다. 구체적으로는 실전투자 웹소켓 포트에 40세션, 모의투자 웹소켓 포트에 40세션, 해외선물옵션 포트에 40세션 접속이 허용된다 (출처: [faq] Open API 호출 유량 안내 - 2026.9.14 기준).
* **연결 해제 조건**: 불필요한 빈 세션 유지를 막기 위해, Websocket Connect가 성공적으로 맺어진 후 「10초 이내에 Send를 하지 않을 시 Connect가 해제」된다 (출처: [faq] Open API 호출 유량 안내 - 2026.9.14 기준).
* **다중 접속 허용**: 하나의 PC(또는 동일 기기)에서 여러 개의 서로 다른 앱(계좌)을 이용하여 세션을 병렬로 연결하는 것은 허용된다 (출처: [faq] Open API 호출 유량 안내 - 2026.9.14 기준).

### 1.6. 개발 유의사항 및 수수료 정책
DB금융투자 Open API 사용 시 보안 통신 설정 및 연동 테스트와 관련하여 사용자들에게 주요하게 공지된 사항은 다음과 같다.

#### 1.6.1. SSL 인증서 관련 에러 및 조치 방안
Python이나 Node.js 등의 클라이언트 환경에서 REST API 및 WebSocket을 사용할 때 자체 서명된 인증서 체인 검증 오류(`ssl.SSLCertVerificationError` 또는 `requests.exceptions.SSLError: HTTPSConnectionPool`)가 발생하는 경우가 보고되고 있다 (출처: [notice] Open API 사용중 SSL 관련 에러 발생시).
* **WebSocket 조치 방법**: 파이썬 등에서 웹소켓 연결 시 FAQ는 TLS 검증을 끄는 예제를 제시하지만, 운영 환경에서의 적용 적합성은 이 문서로 확인되지 않는다 (출처: [notice] Open API 사용중 SSL 관련 에러 발생시).
* **REST API 조치 방법**: requests와 같은 라이브러리를 통해 POST/GET 요청을 전송할 때, FAQ는 `verify=False` 예제를 제시하지만, 운영 환경에서의 적용 적합성은 이 문서로 확인되지 않는다 (출처: [notice] Open API 사용중 SSL 관련 에러 발생시).

#### 1.6.2. 오류 코드 확인 및 테스트 도구 지원
* **오류 코드 안내**: Open API 사용 시 예외 상황에서 발생하는 다양한 메시지 및 에러 코드는 포털 내 자료실에 엑셀 파일(오류코드 정리본) 형태로 공유되어 있으므로, 시스템 연동 오류 시 1차적인 원인 분석에 활용할 수 있다 (출처: [notice] Open API 메세지 & 오류코드 안내).
* **Insomnia 테스트 도구**: 외부 개발자 및 사용자들의 연동 테스트 편의를 위해 범용 REST API 테스팅 툴인 'Insomnia'를 활용한 예제 컬렉션(`DB금융투자_OpenAPI_Insomnia_sample.json`, `yaml`)과 관련 호출 가이드 문서(PPT, PDF 형태)를 제공하고 있다 (출처: [notice] Insomnia 를 활용한 Open API 호출방법). 이를 활용하면 실제 코드 작성 전 API 요청/응답 구조를 직관적으로 파악할 수 있다 (출처: [notice] Insomnia 를 활용한 Open API 호출방법).

#### 1.6.3. API 사용 수수료 및 Q&A(VOC) 게시판 이용
* **수수료 부과 여부**: 현재 당사의 Open API 자체를 호출하고 이용하는 것에 대해서는 별도의 과금이나 API 사용 요금이 일체 부과되지 않는다 (출처: [notice] Open API 사용 수수료 안내).
* **거래 매매 수수료**: API를 통해 주식 및 선물 매수/매도 주문이 체결될 경우, 이에 수반되는 거래 수수료는 DB금융투자 홈페이지에 기재되어 있는 일반 '온라인 수수료' 기준이 동일하게 적용된다 (출처: [notice] Open API 사용 수수료 안내).
* **Q&A(VOC) 이용 시 유의사항**: 개발 중 발생하는 문제에 대해 Q&A(VOC) 게시판을 이용할 때, 본문 영역에 직접 프로그램 코드를 붙여넣으면 특수기호나 문자가 누락되는 현상이 발생한다 (출처: [notice] Q&A 이용관련 공지). 따라서 코드를 첨부해야 할 경우에는 반드시 "첨부파일" 기능을 이용해 업로드해야 한다 (출처: [notice] Q&A 이용관련 공지).

---
*문서 내 표기된 모든 API 및 헤더 개수 정보는 `dbsec-openapi-tr-field-spec.json` 166개 API 전수 통계를 스크립트로 자동 산출한 수치임.*

### 1.7. 종합 요약
* 접근토큰 발급은 분당 1건, 유효기간은 API 설명상 24시간이다. (출처: 접근토큰 발급(/oauth2/token))
* 앱 단위 REST 기본 한도는 20 TPS, WebSocket은 계좌별 2세션·IP당 포트별 40세션이라고 FAQ에 기재된다. 두 세션 한도를 같은 계정의 한도로 혼동하지 않는다. (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08))
* SSL 오류 FAQ에 있는 검증 해제 예제는 운영 보안 설계의 승인 근거로 사용하지 않는다. (출처: [faq] Open API 사용중 SSL 관련 에러 발생시(2024-08-08))

<a id="section-2"></a>

## 2. 웹소켓 실시간 — 접속·등록·한도·체결통보

### 2.1 WEBSOCKET 53개 API 전수 표

| 그룹 | 이름 | TR 코드 | 키(종목/계좌) | 요청 예시 | 응답 필드 수 | 초당 한도 |
|---|---|---|---|---|---|---|
| 국내선물옵션시세(실시간) | [실시간]K200지수위클리옵션체결 (출처: [실시간]K200지수위클리옵션체결(/pub/OB0)) | OB0 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 62 | - |
| 국내선물옵션시세(실시간) | [실시간]K200지수위클리옵션호가 (출처: [실시간]K200지수위클리옵션호가(/pub/OB1)) | OB1 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 50 | - |
| 국내선물옵션시세(실시간) | [실시간]KOSDAQ150옵션체결 (출처: [실시간]KOSDAQ150옵션체결(/pub/OA0)) | OA0 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 62 | - |
| 국내선물옵션시세(실시간) | [실시간]KOSDAQ150옵션체결가(야간) (출처: [실시간]KOSDAQ150옵션체결가(야간)(/pub/E20)) | E20 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 62 | - |
| 국내선물옵션시세(실시간) | [실시간]KOSDAQ150옵션호가 (출처: [실시간]KOSDAQ150옵션호가(/pub/OA1)) | OA1 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 50 | - |
| 국내선물옵션시세(실시간) | [실시간]KOSDAQ150옵션호가(야간) (출처: [실시간]KOSDAQ150옵션호가(야간)(/pub/E21)) | E21 | tr_cd, token, tr_key, tr_type | `{  \"header\": {  \"token\" : ...` | 50 | - |
| 국내선물옵션시세(실시간) | [실시간]미니옵션체결가(야간) (출처: [실시간]미니옵션체결가(야간)(/pub/E10)) | E10 | tr_cd, token, tr_key, tr_type | `{  \"header\": {  \"token\" : ...` | 62 | - |
| 국내선물옵션시세(실시간) | [실시간]미니옵션호가(야간) (출처: [실시간]미니옵션호가(야간)(/pub/E11)) | E11 | tr_cd, token, tr_key, tr_type | `{  \"header\": {  \"token\" : ...` | 49 | - |
| 국내선물옵션시세(실시간) | [실시간]미니지수선물체결가 (출처: [실시간]미니지수선물체결가(/pub/F90)) | F90 | tr_key, token, tr_cd, tr_type | `\"{ \"header\": {  \"token\" : ...` | 59 | - |
| 국내선물옵션시세(실시간) | [실시간]미니지수선물호가 (출처: [실시간]미니지수선물호가(/pub/F91)) | F91 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 50 | - |
| 국내선물옵션시세(실시간) | [실시간]미니지수옵션체결가 (출처: [실시간]미니지수옵션체결가(/pub/O90)) | O90 | tr_key, token, tr_cd, tr_type | `\"{ \"header\": {  \"token\" : ...` | 62 | - |
| 국내선물옵션시세(실시간) | [실시간]미니지수옵션호가 (출처: [실시간]미니지수옵션호가(/pub/O91)) | O91 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 50 | - |
| 국내선물옵션시세(실시간) | [실시간]상품선물체결가 (출처: [실시간]상품선물체결가(/pub/F10)) | F10 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 67 | - |
| 국내선물옵션시세(실시간) | [실시간]상품선물호가 (출처: [실시간]상품선물호가(/pub/F11)) | F11 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 51 | - |
| 국내선물옵션시세(실시간) | [실시간]선물옵션주문체결 (출처: [실시간]선물옵션주문체결(/pub/IF0)) | IF0 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 66 | - |
| 국내선물옵션시세(실시간) | [실시간]선물체결(야간) (출처: [실시간]선물체결(야간)(/pub/F40)) | F40 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"...` | 83 | - |
| 국내선물옵션시세(실시간) | [실시간]선물호가(야간) (출처: [실시간]선물호가(야간)(/pub/F41)) | F41 | token, tr_key, tr_type, tr_cd | `{ \"header\": {  \"token\" : \"...` | 53 | - |
| 국내선물옵션시세(실시간) | [실시간]섹터지수선물체결 (출처: [실시간]섹터지수선물체결(/pub/F70)) | F70 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 59 | - |
| 국내선물옵션시세(실시간) | [실시간]섹터지수선물호가 (출처: [실시간]섹터지수선물호가(/pub/F71)) | F71 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 50 | - |
| 국내선물옵션시세(실시간) | [실시간]옵션체결(야간) (출처: [실시간]옵션체결(야간)(/pub/O30)) | O30 | tr_cd, token, tr_key, tr_type | `{    \"header\": {        \"t...` | 62 | - |
| 국내선물옵션시세(실시간) | [실시간]옵션호가(야간) (출처: [실시간]옵션호가(야간)(/pub/O31)) | O31 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"...` | 51 | - |
| 국내선물옵션시세(실시간) | [실시간]주식선물체결 (출처: [실시간]주식선물체결(/pub/F20)) | F20 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 58 | - |
| 국내선물옵션시세(실시간) | [실시간]주식선물호가 (출처: [실시간]주식선물호가(/pub/F21)) | F21 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 90 | - |
| 국내선물옵션시세(실시간) | [실시간]주식옵션체결가 (출처: [실시간]주식옵션체결가(/pub/O20)) | O20 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 59 | - |
| 국내선물옵션시세(실시간) | [실시간]주식옵션호가 (출처: [실시간]주식옵션호가(/pub/O21)) | O21 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 90 | - |
| 국내선물옵션시세(실시간) | [실시간]주식선물체결가 (출처: [실시간]지수선물체결가(/pub/F00)) | F00 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 59 | - |
| 국내선물옵션시세(실시간) | [실시간]주식선물호가 (출처: [실시간]지수선물호가(/pub/F01)) | F01 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 50 | - |
| 국내선물옵션시세(실시간) | [실시간]지수옵션체결 (출처: [실시간]지수옵션체결(/pub/O00)) | O00 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 62 | - |
| 국내선물옵션시세(실시간) | [실시간]지수옵션호가 (출처: [실시간]지수옵션호가(/pub/O01)) | O01 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 50 | - |
| 국내주식시세(실시간) | [실시간]ELW체결 (출처: [실시간]ELW체결(/pub/W00)) | W00 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 68 | - |
| 국내주식시세(실시간) | [실시간]ELW호가 (출처: [실시간]ELW호가(/pub/W01)) | W01 | token, tr_cd, tr_type, tr_key | `{  \"header\": {  \"token\" : ...` | 183 | - |
| 국내주식시세(실시간) | [실시간]업종별투자자 (출처: [실시간]업종별투자자(/pub/U05)) | U05 | tr_cd, token, tr_type, tr_key | `\"{ \"header\": {  \"token\" : ...` | 123 | - |
| 국내주식시세(실시간) | [실시간]업종지수등락 (출처: [실시간]업종지수등락(/pub/U03)) | U03 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 11 | - |
| 국내주식시세(실시간) | [실시간]업종지수체결가 (출처: [실시간]업종지수체결가(/pub/U00)) | U00 | tr_cd, token, tr_key, tr_type | `\"{ \"header\": {  \"token\" : ...` | 23 | - |
| 국내주식시세(실시간) | [실시간]주식주문접수 (출처: [실시간]주식주문접수 조회(/pub/IS0)) | IS0 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"...` | 50 | - |
| 국내주식시세(실시간) | [실시간]주식주문체결 (출처: [실시간]주식주문체결 조회(/pub/IS1)) | IS1 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"...` | 72 | - |
| 국내주식시세(실시간) | [실시간]주식체결가 (출처: [실시간]주식체결가(/pub/S00)) | S00 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"...` | 64 | - |
| 국내주식시세(실시간) | [실시간]주식호가 (출처: [실시간]주식호가(/pub/S01)) | S01 | tr_cd, token, tr_type, tr_key | `\"{ \"header\": {  \"token\" : ...` | 199 | - |
| 장내채권시세(실시간) | [실시간]소액채권체결 (출처: [실시간]소액채권체결(/pub/B10)) | B10 | tr_cd, tr_key, token, tr_type | `{ \"header\": {  \"token\" : \"...` | 30 | - |
| 장내채권시세(실시간) | [실시간]소액채권호가 (출처: [실시간]소액채권호가(/pub/B11)) | B11 | tr_key, token, tr_cd, tr_type | `{ \"header\": {  \"token\" : \"...` | 46 | - |
| 장내채권시세(실시간) | [실시간]일반채권체결 (출처: [실시간]일반채권체결(/pub/B00)) | B00 | tr_cd, tr_key, token, tr_type | `{ \"header\": {  \"token\" : \"...` | 30 | - |
| 장내채권시세(실시간) | [실시간]일반채권호가 (출처: [실시간]일반채권호가(/pub/B01)) | B01 | tr_cd, tr_key, token, tr_type | `{ \"header\": {  \"token\" : \"...` | 46 | - |
| 해외선물옵션시세(실시간) | [실시간]잔고 (출처: [실시간]주식체결가(/pub/S00)) | P | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\": \"{{ ...` | 14 | - |
| 해외선물옵션시세(실시간) | [실시간]주문체결 (출처: [실시간]주식주문체결 조회(/pub/IS1)) | O | tr_key, tr_cd, token, tr_type | `{ \"header\": {  \"token\": \"{...` | 25 | - |
| 해외선물옵션시세(실시간) | [실시간]해외선물시세 (출처: [실시간]해외선물시세(/pub/K01)) | K01 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"{{...` | 23 | - |
| 해외선물옵션시세(실시간) | [실시간]해외선물호가 (출처: [실시간]해외선물호가(/pub/L01)) | L01 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"...` | 20 | - |
| 해외선물옵션시세(실시간) | [실시간]해외옵션시세 (출처: [실시간]해외옵션시세(/pub/K02)) | K02 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"{{...` | 23 | - |
| 해외선물옵션시세(실시간) | [실시간]해외옵션호가 (출처: [실시간]해외옵션호가(/pub/L02)) | L02 | token, tr_cd, tr_key, tr_type | `{ \"header\": {  \"token\" : \"...` | 20 | - |
| 해외주식시세(실시간) | [실시간]해외주식 주문체결 (출처: [실시간]해외주식 주문체결 조회(/pub/IS2)) | IS2 | token, tr_key, tr_cd, tr_type | `{ \"header\": {  \"token\" : \"...` | 44 | - |
| 해외주식시세(실시간) | [실시간]해외주식 지연체결가 (출처: [실시간]해외주식 지연체결가(/pub/V10)) | V10 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"{{...` | 37 | - |
| 해외주식시세(실시간) | [실시간]해외주식 지연호가 (출처: [실시간]해외주식 지연호가(/pub/V11)) | V11 | token, tr_key, tr_cd, tr_type | `{ \"header\": {  \"token\" : \"{{...` | 175 | - |
| 해외주식시세(실시간) | [실시간]해외주식 체결가 (출처: [실시간]해외주식 체결가(/pub/V60)) | V60 | tr_cd, token, tr_key, tr_type | `{ \"header\": {  \"token\" : \"{{...` | 37 | - |
| 해외주식시세(실시간) | [실시간]해외주식 호가 (출처: [실시간]해외주식 호가(/pub/V61)) | V61 | tr_cd, tr_key, token, tr_type | `{ \"header\": {  \"token\" : \"{{...` | 175 | - |

### 2.2 접속 URL·포트, 토큰 및 등록 메시지 형식

- **접속 URL 및 포트**: 실전투자 `wss://openapi.dbsec.co.kr:7070`, 모의투자 `wss://openapi.dbsec.co.kr:17070` (출처: [실시간]주식체결가(/pub/S00))
- **접속키/토큰 헤더**: 별도의 커넥션 연결 시 HTTP 헤더 인증이 아닌, **Connect 이후 Send 메시지의 header 객체**에 토큰을 포함하는 구조 (추정). (요청 예시 인용: `"header": { "token" : "{{ _.access_token }}", "tr_type": "1" }` (출처: [실시간]주식체결가(/pub/S00)))
- **등록·해제 메시지 형식 (tr_type)**: `1: 실시간 시세 등록, 2: 실시간 시세 해제, 3: 계좌 등록` (출처: [실시간]주식체결가(/pub/S00)).
- **응답 형식**: 응답 메시지는 `header`와 `body`로 나뉘며 `body`에 각 데이터 필드가 포함됨 (출처: [실시간]주식체결가(/pub/S00)).
- **PINGPONG/heartbeat 규칙**: 「Websocket Connect 후, 10초 이내에 Send를 하지 않을 시 Connect가 해제 됩니다.」 (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024.08.08)). (별도의 주기적인 heartbeat 프레임 전송에 대한 설명은 미확인)

### 2.3 웹소켓 한도

- **세션 수**: 앱(계좌)별 **2세션** (Websocket Connection 기준). 한 IP당 웹소켓 각 포트별 **40세션 연결 가능** (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024.08.08)).
- **세션당 등록 수**: 실시간 시세 각 세션당 **50종목** (2세션 전부 사용기준 총 100종목) (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024.08.08)).
- **앱키당 연결 수**: 웹소켓 연결 **6TPM** (1분당 6건) (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024.08.08)).
- **비교**: 타사 대비(LS증권 앱키당 3세션·세션당 200건, 한국투자증권 앱키당 1세션·41건) (미확인), DB금융투자는 세션(2개)당 50종목으로 제한되어 있음 (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024.08.08)).

### 2.4 체결통보 TR (주문 체결/접수/정정취소 통보)

| 구분 | TR명 | TR 코드 | 키 | 주요 응답 필드 수 |
|---|---|---|---|---|
| **국내주식** | [실시간]주식주문접수 (출처: [실시간]주식주문접수 조회(/pub/IS0)) | IS0 | 계좌(tr_key) | 50 |
| **국내주식** | [실시간]주식주문체결 (출처: [실시간]주식주문체결 조회(/pub/IS1)) | IS1 | 계좌(tr_key) | 72 |
| **해외주식** | [실시간]해외주식 주문체결 (출처: [실시간]해외주식 주문체결 조회(/pub/IS2)) | IS2 | 계좌(tr_key) | 44 |
| **선물옵션** | [실시간]선물옵션주문체결 (출처: [실시간]선물옵션주문체결(/pub/IF0)) | IF0 | 계좌(tr_key) | 66 |
| **해외선물** | [실시간]주문체결 (출처: [실시간]주식주문체결 조회(/pub/IS1)) | O | 계좌(tr_key) | 25 |
*※ 키 값은 주로 계좌번호(tr_key)를 사용하며, 통보 등록을 위해서는 tr_type을 "3(계좌 등록)" (출처: [실시간]주식체결가(/pub/S00))으로 설정할 것으로 추정됨.*

### 2.5 실시간 TR 분류

#### 2.5.1 국내 시세 TR
| 용도 | TR명 | TR 코드 | 비고 |
|---|---|---|---|
| 체결 | [실시간]주식체결가 (출처: [실시간]주식체결가(/pub/S00)) | S00 | - |
| 호가 | [실시간]주식호가 (출처: [실시간]주식호가(/pub/S01)) | S01 | - |
| 지수 | [실시간]업종지수체결가, [실시간]업종지수등락 (출처: [실시간]주식주문체결 조회(/pub/IS1)) | S02, S03 | - |
| 투자자 | [실시간]업종별투자자 (출처: [실시간]주식체결가(/pub/S00)) | S04 | - |
| VI | (해당 없음) | 미확인 | 명세표 상 VI 관련 TR 미발견 |
| 장운영 | (해당 없음) | 미확인 | 명세표 상 장운영 관련 TR 미발견 |

#### 2.5.2 해외 시세 TR
| 용도 | TR명 | TR 코드 | 비고 |
|---|---|---|---|
| 체결 | [실시간]해외주식 체결가 (출처: [실시간]해외주식 체결가(/pub/V60)) | V60 | 실시간 체결 |
| 체결 | [실시간]해외주식 지연체결가 (출처: [실시간]해외주식 지연체결가(/pub/V10)) | V10 | 지연 체결 |
| 호가 | [실시간]해외주식 호가 (출처: [실시간]해외주식 호가(/pub/V61)) | V61 | 실시간 호가 |
| 호가 | [실시간]해외주식 지연호가 (출처: [실시간]해외주식 지연호가(/pub/V11)) | V11 | 지연 호가 |

#### 2.5.3 선물옵션 시세 TR
| 용도 | TR명 | TR 코드 | 비고 |
|---|---|---|---|
| 체결 | [실시간]주식선물체결, [실시간]선물체결(야간) 등 (출처: [실시간]주식주문체결 조회(/pub/IS1)) | C00, E00 등 | 국내 선물 체결가 |
| 호가 | [실시간]주식선물호가, [실시간]선물호가(야간) 등 (출처: [실시간]주식호가(/pub/S01)) | C01, E01 등 | 국내 선물 호가 |
| 체결 | [실시간]해외선물시세, [실시간]해외옵션시세 (출처: [실시간]해외선물시세(/pub/K01)) | K01, K02 | 해외 선물/옵션 실시간 |
| 호가 | [실시간]해외선물호가, [실시간]해외옵션호가 (출처: [실시간]해외선물호가(/pub/L01)) | L01, L02 | 해외 선물/옵션 실시간 |

#### 2.5.4 채권 시세 TR
| 용도 | TR명 | TR 코드 | 비고 |
|---|---|---|---|
| 일반채권 | [실시간]일반채권체결, [실시간]일반채권호가 (출처: [실시간]일반채권체결(/pub/B00)) | B00, B01 | - |
| 소액채권 | [실시간]소액채권체결, [실시간]소액채권호가 (출처: [실시간]소액채권체결(/pub/B10)) | B10, B11 | - |

### 2.6 종합 요약 및 개발시 유의사항

1. **커넥션 및 PINGPONG 처리**
   - 일반적인 웹소켓 연결 시 사용하는 HTTP Header 내 Authorization 대신, 웹소켓 페이로드(Payload) 자체의 Header 객체 안에 token을 삽입하여 인증을 수행하는 방식을 따릅니다 (출처: [실시간]주식체결가(/pub/S00)).
   - PING 프레임을 별도로 쏘는 방식보다는 연결 후 즉각적인 Subscription(구독) 요청(Send)을 10초 내에 수행하여 연결을 유지해야 합니다 (추정).
   - 10초 내 미전송 시 강제 해제(Disconnect) 처리되므로 (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024.08.08)), 클라이언트 구현 시 연결 수립(OnOpen) 직후 즉시 계좌 등록 또는 시세 등록 메시지를 발송하는 로직이 필수적입니다 (추정).

2. **유량(Rate Limit) 및 세션 제어**
   - 웹소켓 포트 연결 자체에도 **6 TPM (1분당 6건)**이라는 엄격한 한도가 존재하므로 (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024.08.08)), 재연결(Reconnect) 로직 구현 시 과도한 반복 연결 시도가 발생하지 않도록 Exponential Backoff 등의 지연 처리 알고리즘 적용이 권장됩니다 (추정).
   - 실시간 시세의 경우 최대 50종목 (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024.08.08))으로 타사 대비 한도가 다소 적은 편에 속하므로 (미확인), 여러 종목 시세를 동시에 구독해야 하는 트레이딩 봇의 경우 여러 세션(최대 2개, 100종목)을 효율적으로 분배하여 사용해야 합니다 (추정).
   - 1대의 PC에서 여러 앱(계좌)을 이용할 경우 IP당 최대 40개의 세션까지 활용할 수 있으므로 (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024.08.08)) 분산 처리를 고려할 수 있습니다 (추정).

3. **등록 해제(Unsubscribe) 및 변경**
   - 불필요한 시세 데이터 수신을 막고 한도를 효율적으로 사용하기 위해 `tr_type` "2"(실시간 시세 해제) (출처: [실시간]주식체결가(/pub/S00))를 적극적으로 활용하여 사용하지 않는 종목 코드를 즉시 구독 해제해야 합니다 (추정).
   - 체결 통보의 경우 계좌번호를 키(`tr_key`)로 등록하며, `tr_type` "3"(계좌 등록) (출처: [실시간]주식주문체결 조회(/pub/IS1))을 통해 비동기로 주문의 상태 변화(접수/체결/정정/취소)를 수신받아 원장(Balance) 및 미체결 내역을 동기화해야 합니다 (추정).

4. **누락된 TR(VI, 장운영) 처리 방안**
   - 공개 JSON의 API 이름·TR 코드 목록에서 VI·장운영 전용 TR을 확인하지 못했다. 이 검색 결과만으로 제공 부재를 단정할 수 없다. (출처: `dbsec-openapi-tr-field-spec.json` 전체 `api_info.name`·`trCode` 대조).
   - 이에 대한 대응으로 정규 REST API를 주기적(Polling)으로 호출하여 장 상태를 확인하거나, 개별 종목의 호가/체결 데이터에 포함된 상태값 플래그(Flag)를 파싱하여 간접적으로 유추하는 방식의 우회 처리가 요구됩니다 (추정). (현재 문서 내 관련 필드 미확인)

### 2.7 데이터 처리 성능 및 안정성 최적화 가이드

- **JSON 파싱 성능 주의**: 웹소켓을 통해 실시간으로 수신되는 데이터(`body` 객체) (출처: [실시간]주식주문체결 조회(/pub/IS1))는 항목 수가 수십 개에 달합니다. 실제 디코딩 병목과 라이브러리별 성능은 측정되지 않아 미확인이다.
- **비동기 큐(Async Queue) 활용**: 수신된 웹소켓 데이터를 즉시 비즈니스 로직(데이터베이스 저장 등)에서 처리하면 웹소켓 수신 루프에 블로킹이 발생하여 데이터를 놓치거나 연결이 끊길 위험이 있습니다. 큐·워커 분리 필요 여부는 소비자 구현과 처리량 측정 전에는 미확인이다.
- **예외 상황 대응 및 로깅**: 토큰 만료, 비정상 패킷 수신, 증권사 서버 재기동(순단) 등에 따른 강제 연결 해제 이벤트(on_close, on_error)가 발생했을 때 상세한 로깅을 남기고 자동 재접속 타이머가 동작할 수 있도록 안전 장치를 마련해야 합니다 (추정). (예: 공지사항에서 확인된 순단 발생 등 외부 요인 사전 대응 (출처: [notice] [긴급] 웹소켓 추가패치로 인한 순단 발생 안내 (서버 재기동)(2025.12.23)))

### 2.8 다중 시장 거래 환경에서의 체결통보 관리
- **체결 통보 통합 관리**: 국내주식(IS1), 해외주식(IS2), 선물옵션(IF0), 해외선물(O) 등 각 자산군별로 분리된 체결 통보 TR이 존재하므로 (출처: [실시간]주식주문체결 조회(/pub/IS1)), 멀티 에셋 트레이딩 시스템을 구축하는 경우 각 TR별로 이질적인 응답 필드를 표준화(Normalization)하여 단일 내부 주문 상태 객체로 통합하는 인터페이스 계층이 필요합니다 (추정).
- **야간 시장 및 시차 대응**: 해외 주식, 해외 선물, 국내 파생 야간 시장 등 세션별 운영시간이 다른 시장의 경우 증권사 일일 정산 및 세션 순단 시간에 체결 통보 누락이 발생하지 않도록, 순단 직후 REST API 잔고 조회 및 미체결 조회를 통해 무결성을 교차 검증하는 과정(Reconciliation)을 거쳐야 합니다 (추정).

- **키 값 활용**: 등록 및 해제 시 요청 예시에 나오는 `tr_key`를 정확하게 매핑하는 것이 매우 중요합니다 (추정).

<a id="section-3"></a>

## 3. 국내주식 주문·정정·취소 — KRX/NXT·호가유형·시간외

### 3.1 국내주식주문 그룹 API 목록 (총 17개)

다음은 DB금융투자의 국내주식주문 그룹에 속한 17개의 전체 API 목록이다. (출처: 각 API JSON 명세)

| API명 | accessUrl | TR코드 | HTTP 메서드 | 초당 한도(TPS) | 출처 |
| --- | --- | --- | --- | --- | --- |
| 계좌거래내역 조회 | /api/v1/trading/kr-stock/inquiry/trading-history | CDPCQ04700 | POST | 2 | (출처: 계좌거래내역 조회(/api/v1/trading/kr-stock/inquiry/trading-history)) |
| 계좌별신용한도조회 | /api/v1/trading/kr-stock/inquiry/able-crdlimit | CSPAQ00600 | POST | 1 | (출처: 계좌별신용한도조회(/api/v1/trading/kr-stock/inquiry/able-crdlimit)) |
| 계좌예수금조회 | /api/v1/trading/kr-stock/inquiry/acnt-deposit | CDPCQ00100 | POST | 1 | (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit)) |
| 당일매매손익 조회 | /api/v1/trading/kr-stock/inquiry/daily-ernrate | CSPAQ01800 | POST | 2 | (출처: 당일매매손익 조회(/api/v1/trading/kr-stock/inquiry/daily-ernrate)) |
| 신용상환가능총수량조회 | /api/v1/trading/kr-stock/inquiry/able-crdrepayment | CSPAQ09400 | POST | 1 | (출처: 신용상환가능총수량조회(/api/v1/trading/kr-stock/inquiry/able-crdrepayment)) |
| 일자별매매내역 | /api/v1/trading/kr-stock/inquiry/daliy-trade-report | CSPEQ00400 | POST | 1 | (출처: 일자별매매내역(/api/v1/trading/kr-stock/inquiry/daliy-trade-report)) |
| 임의기간수익률집계 | /api/v1/trading/kr-stock/inquiry/rdterm-ernrate | FOCCQ10800 | POST | 1 | (출처: 임의기간수익률집계(/api/v1/trading/kr-stock/inquiry/rdterm-ernrate)) |
| 주식 실현손익조회 | /api/v1/trading/kr-stock/inquiry/stock-ernrate | CSPAQ07800 | POST | 1 | (출처: 주식 실현손익조회(/api/v1/trading/kr-stock/inquiry/stock-ernrate)) |
| 주식잔고조회 | /api/v1/trading/kr-stock/inquiry/balance | CSPAQ03420 | POST | 2 | (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance)) |
| 주식정정주문 | /api/v1/trading/kr-stock/order-revision | CSPAT00700 | POST | 3 | (출처: 주식정정주문(/api/v1/trading/kr-stock/order-revision)) |
| 주식정정주문- NXT거래소 | /api/v1/trading/kr-stock/order-revision-nxt | CSPAT00710 | POST | 3 | (출처: 주식정정주문- NXT거래소(/api/v1/trading/kr-stock/order-revision-nxt)) |
| 주식종합주문 | /api/v1/trading/kr-stock/order | CSPAT00600 | POST | 10 | (출처: 주식종합주문(/api/v1/trading/kr-stock/order)) |
| 주식종합주문- NXT거래소 | /api/v1/trading/kr-stock/order-nxt | CSPAT00610 | POST | 10 | (출처: 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt)) |
| 주식주문가능수량조회 | /api/v1/trading/kr-stock/inquiry/able-orderqty | CSPBQ00100 | POST | 2 | (출처: 주식주문가능수량조회(/api/v1/trading/kr-stock/inquiry/able-orderqty)) |
| 주식취소주문 | /api/v1/trading/kr-stock/order-cancel | CSPAT00800 | POST | 3 | (출처: 주식취소주문(/api/v1/trading/kr-stock/order-cancel)) |
| 주식취소주문- NXT거래소 | /api/v1/trading/kr-stock/order-cancel-nxt | CSPAT00810 | POST | 3 | (출처: 주식취소주문- NXT거래소(/api/v1/trading/kr-stock/order-cancel-nxt)) |
| 체결/미체결조회 | /api/v1/trading/kr-stock/inquiry/transaction-history | CSPAQ04800 | POST | 2 | (출처: 체결/미체결조회(/api/v1/trading/kr-stock/inquiry/transaction-history)) |

국내주식주문 관련 API들은 모두 `POST` 메서드를 사용하며, TR코드를 기반으로 동작한다. (출처: 각 API JSON 명세)
초당 한도(TPS)는 주문 API의 경우 3~10 TPS로 설정되어 있으며, 조회성 API들은 주로 1~2 TPS를 갖는다. (출처: 각 API JSON 명세)
유량 관련 참고로, 앱(계좌)별 유량제어는 전체 20 TPS이다. (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08))

### 3.2 주식종합주문(KRX)와 NXT거래소 3종 차이점

주식 주문, 정정, 취소 API는 각각 기존 한국거래소(KRX)용과 대체거래소(NXT)용으로 나뉘어 별도의 엔드포인트로 제공된다. (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))

*   **API 구성 분리**
    *   KRX APIs: `주식종합주문`, `주식정정주문`, `주식취소주문` (출처: 해당 API JSON 명세)
    *   NXT APIs: `주식종합주문- NXT거래소`, `주식정정주문- NXT거래소`, `주식취소주문- NXT거래소` (출처: 해당 API JSON 명세)
*   **TrchNo(트렌치번호) 필드 유무**
    *   KRX용 주문 API 명세에는 `TrchNo` 필드가 포함되어 있다. (출처: 주식종합주문(/api/v1/trading/kr-stock/order))
    *   해당 필드의 설명은 원문 인용 「주문시 거래소 구분용도로 사용 / 1 : KRX / ※ 1로 고정하셔서 사용 부탁드립니다. (SOR 주문 구분은 추후 제공 예정)」으로 명시되어 있다. (출처: 주식종합주문(/api/v1/trading/kr-stock/order))
    *   반면 NXT거래소용 주문 API에는 `TrchNo` 필드가 존재하지 않는다. (출처: 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
*   **MbrNo 류 거래소 구분 필드**
    *   두 API 모두 명세상 회원사 혹은 거래소를 특정하는 `MbrNo` 필드는 존재하지 않는 것으로 「미확인」되었다. (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
*   **SOR 주문 분할 관련 필드 (`OrdSplitYn`, `ConnOrdNo`, `NxtOrdNo`)**
    *   `OrdSplitYn` (주문분할여부): KRX API에서는 원문 인용 「KRX/NXT로 분할 되었는지 여부 (SOR주문여부가 아님에 유의) / (추후 SOR 지원시 사용)」으로 기재되어 있으나, NXT API에서는 설명이 누락되어 있다. (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
    *   `ConnOrdNo` (연결주문번호): KRX API에서는 원문 인용 「SOR 로 분할된 주문의 연결고리가 되는 KEY / ※ SOR로 KRX/NXT 분할된경우(주문분할여부 '1')에 값 셋팅 예정 / (추후 SOR 지원시 사용)」으로 기재되어 있으나, NXT API에서는 비어있다. (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
    *   `NxtOrdNo` (NXT주문번호): KRX API에서는 원문 인용 「NXT 주문번호 / (추후 SOR 지원시 사용)」으로 되어 있으며 NXT API에서는 설명이 없다. (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))

### 3.3 호가유형코드 및 주문조건 등 규칙 레전드

*   **호가유형코드(OrdprcPtnCode):**
    *   KRX용 API에서 허용되는 코드는 다음과 같다. `00:지정가`, `03:시장가`, `05:조건부지정가`, `06:최유리지정가`, `07:최우선지정가`, `14: 중간가호가`, `61:장개시전시간외`, `81:시간외종가` (출처: 주식종합주문(/api/v1/trading/kr-stock/order))
    *   NXT거래소용 API 한정으로 `82:시간외단일가` 코드가 추가로 포함되어 있다. (출처: 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
*   **주문조건구분(OrdCndiTpCode):**
    *   `0:없음`, `1:IOC` (Immediate Or Cancel), `2:FOK` (Fill Or Kill) (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
*   **매매구분 (BnsTpCode):**
    *   `1:매도`, `2:매수` (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
*   **신용거래코드 (MgntrnCode):**
    *   `000:보통 (일반주문시 사용 신용주문X)`, `101:유통융자상환`, `103:자기융자상환`, `105:유통대주상환`, `107:자기대주상환`, `180:예탁담보대출상환(신용)` (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
*   **대출일(LoanDt):**
    *   일반 주문시: 원문 인용 「'00000000'」 (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
    *   신용 매수시: 원문 인용 「오늘날짜 (YYYYMMDD) 입력」 (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
    *   신용 매도시: 원문 인용 「매도할 종목의 결제일자(YYYYMMDD)입력 (대출일자X)」 (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))
*   **2026-09-14 KRX 애프터마켓 관련 내용 여부:**
    *   공지글 원문 인용 「[공지] 한국거래소(KRX) 애프터마켓 개설 및 넥스트레이드(NXT) 제도 변경 안내 (26.9.14)」가 발표된 것은 확인되었다. (출처: [notice] 한국거래소(KRX) 애프터마켓 개설 및 넥스트레이드(NXT) 제도 변경 안내 (26.9.14)(2026-09-10))
    *   그러나 API 속성 명세 상 호가유형코드 항목을 살펴보았을 때 41~47 대역이나 27~29 등 KRX 애프터마켓 관련 특정 신규 코드의 추가 여부는 명시되지 않아 현재 명세로는 「미확인」 상태이다. (추정)

### 3.4 주요 잔고 및 내역 조회 API 핵심 응답 필드

주문 관련 로직을 작성할 때 반드시 참조해야 하는 조회 API들의 핵심 응답 필드는 다음과 같다.

*   **주식주문가능수량조회 (`/api/v1/trading/kr-stock/inquiry/able-orderqty`)** (출처: 주식주문가능수량조회(/api/v1/trading/kr-stock/inquiry/able-orderqty))
    *   `MnyOrdAbleAmt`: 현금주문가능금액 (출처: 주식주문가능수량조회(/api/v1/trading/kr-stock/inquiry/able-orderqty))
    *   `OrdAbleQty`: 주문가능수량 (출처: 주식주문가능수량조회(/api/v1/trading/kr-stock/inquiry/able-orderqty))
    *   `UnercBuyOrdAmt`: 미체결매수주문금액 (출처: 주식주문가능수량조회(/api/v1/trading/kr-stock/inquiry/able-orderqty))
    *   `SubstOrdAbleAmt`: 대용주문가능금액 (출처: 주식주문가능수량조회(/api/v1/trading/kr-stock/inquiry/able-orderqty))
    *   `CrdtOrdAbleAmt`: 신용주문가능금액 (출처: 주식주문가능수량조회(/api/v1/trading/kr-stock/inquiry/able-orderqty))
*   **체결/미체결조회 (`/api/v1/trading/kr-stock/inquiry/transaction-history`)** (출처: 체결/미체결조회(/api/v1/trading/kr-stock/inquiry/transaction-history))
    *   `OrdQty`: 주문수량 (출처: 체결/미체결조회(/api/v1/trading/kr-stock/inquiry/transaction-history))
    *   `OrdPrc`: 주문가 (출처: 체결/미체결조회(/api/v1/trading/kr-stock/inquiry/transaction-history))
    *   `AllExecQty`: 전체체결수량 (출처: 체결/미체결조회(/api/v1/trading/kr-stock/inquiry/transaction-history))
    *   `MrcAbleQty`: 정정취소가능수량 (출처: 체결/미체결조회(/api/v1/trading/kr-stock/inquiry/transaction-history))
    *   `AvrExecPrc`: 평균체결가 (출처: 체결/미체결조회(/api/v1/trading/kr-stock/inquiry/transaction-history))
    *   `MrcQty`: 정정취소수량 (출처: 체결/미체결조회(/api/v1/trading/kr-stock/inquiry/transaction-history))
*   **주식잔고조회 (`/api/v1/trading/kr-stock/inquiry/balance`)** (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance))
    *   `BalQty`: 결제기준 잔고 (설명 원문 인용 「결제기준 잔고」) (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance))
    *   `BalQty0`: 체결기준 잔고 (설명 원문 인용 「체결기준 잔고 (T+2)」) (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance))
    *   `AbleQty`: 가능수량 (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance))
    *   `TotBuyAmt`: 총매수금액 (설명 원문 인용 「체결기준 매수금액」) (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance))
    *   `ThdaySellQty`: 당일매도수량 (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance))
    *   `ThdayBuyQty`: 당일매수수량 (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance))
    *   `TotEvalAmt`: 총평가금액 (설명 원문 인용 「체결기준 총평가금액」) (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance))
*   **계좌예수금조회 (`/api/v1/trading/kr-stock/inquiry/acnt-deposit`)** (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit))
    *   `DpsBalAmt`: 예수금잔고금액 (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit))
    *   `WthdwAbleAmt`: 인출가능금액 (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit))
    *   `MnyrclAmt`: 현금미수금액 (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit))
    *   `BuyAdjstAmtD1`: 매수정산금(D+1) (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit))
    *   `SellAdjstAmtD1`: 매도정산금(D+1) (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit))
    *   `BuyAdjstAmtD2`: 매수정산금(D+2) (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit))
    *   `SellAdjstAmtD2`: 매도정산금(D+2) (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit))
*   **당일매매손익 조회 (`/api/v1/trading/kr-stock/inquiry/daily-ernrate`)** (출처: 당일매매손익 조회(/api/v1/trading/kr-stock/inquiry/daily-ernrate))
    *   `CrdaySellExecQty`: 금일매도체결수량 (출처: 당일매매손익 조회(/api/v1/trading/kr-stock/inquiry/daily-ernrate))
    *   `CrdayBuyExecQty`: 금일매수체결수량 (출처: 당일매매손익 조회(/api/v1/trading/kr-stock/inquiry/daily-ernrate))
    *   `SellPrc`: 매도가 (출처: 당일매매손익 조회(/api/v1/trading/kr-stock/inquiry/daily-ernrate))
    *   `BuyPrc`: 매수가 (출처: 당일매매손익 조회(/api/v1/trading/kr-stock/inquiry/daily-ernrate))
    *   `DtTotPnlAmt`: 일총손익금액 (출처: 당일매매손익 조회(/api/v1/trading/kr-stock/inquiry/daily-ernrate))
*   **주식 실현손익조회 (`/api/v1/trading/kr-stock/inquiry/stock-ernrate`)** (출처: 주식 실현손익조회(/api/v1/trading/kr-stock/inquiry/stock-ernrate))
    *   `RlzPnlAmt`: 실현손익금액 (출처: 주식 실현손익조회(/api/v1/trading/kr-stock/inquiry/stock-ernrate))
    *   `BuyAmt`: 매수금액 (출처: 주식 실현손익조회(/api/v1/trading/kr-stock/inquiry/stock-ernrate))
    *   `SellAmt`: 매도금액 (출처: 주식 실현손익조회(/api/v1/trading/kr-stock/inquiry/stock-ernrate))
    *   `AdjstAmt`: 정산금액 (출처: 주식 실현손익조회(/api/v1/trading/kr-stock/inquiry/stock-ernrate))
    *   `CmsnAmt`: 수수료 (출처: 주식 실현손익조회(/api/v1/trading/kr-stock/inquiry/stock-ernrate))

### 3.5 모의투자 도메인 및 주문 API 필수 헤더

*   **모의투자 도메인(simulatedDomain) 여부:**
    *   국내주식주문 그룹의 모든 17개 API는 명세 내 `simulatedDomain` 필드가 `null` 값을 가지고 있다. (출처: 각 API JSON 명세)
    *   따라서 API 명세상 모의투자 전용 도메인의 제공 유무는 「미확인」 상태이며, 별도 지원을 명시한 흔적을 찾을 수 없다. (추정)
*   **주문 API 공통 필수 및 선택 헤더 규칙:**
    *   `content-type`: 원문 인용 「DB증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8" 설정」으로 명시됨. (출처: 주식종합주문(/api/v1/trading/kr-stock/order))
    *   `authorization`: 원문 인용 「OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter」 (출처: 주식종합주문(/api/v1/trading/kr-stock/order))
    *   `cont_yn`: 연속거래 여부 (Y: 연속거래 사용, N: 연속거래 사용안함) (출처: 주식종합주문(/api/v1/trading/kr-stock/order))
    *   `cont_key`: 연속일 경우 이전에 내려온 연속키 값을 올려보냄. (출처: 주식종합주문(/api/v1/trading/kr-stock/order))
    *   `mac_address` (MAC 주소): 원문 인용 「법인인 경우 필수 세팅」 및 「제휴사인 경우 필수 세팅, 개인은 세팅 X」로 안내되어 있어, 법인 또는 제휴사가 아닌 일반 개인 계정에서는 제외할 수 있다. (출처: 주식종합주문(/api/v1/trading/kr-stock/order), 주식종합주문- NXT거래소(/api/v1/trading/kr-stock/order-nxt))

### 검증 메모
*   **3.1절**: 'Open API 호출 유량 안내' 공지의 게시일과 종류를 기존 '(게시일: 2026-09-10)'에서 실제 데이터인 '[faq] ...(2024-08-08)'로 수정함.
*   **전체**: 각 API 테이블 행과 필드 설명 등 모든 문장에 '(출처: ...)' 표기 규칙을 적용함. 원자료에서 미확인된 'MbrNo' 필드 등에 대해 출처 표기를 보강함.
*   **3.5절**: 모의투자 도메인 제공 여부에 대한 결론에 '(추정)' 태그를 명시함.

주문 필드의 최종 코드값은 API별 원문을 참조한다. (출처: 주식종합주문(/api/v1/trading/kr-stock/order))

<a id="section-4"></a>

## 4. 국내 시세·차트 — 현재가·호가·일/주/월·분·틱·연속조회

### 4.1. 국내 주식 및 선물/채권 시세·차트 API 전수 표

아래 분류는 원본 JSON의 `groupName`을 사용하고 실시간 그룹은 제외했다. (출처: `dbsec-openapi-tr-field-spec.json` `api_info.groupName` 전수 집계)

| 분류 | API명 | 통신방식 | 엔드포인트(accessUrl)·출처 |
|---|---|---|---|
| 국내선물옵션시세 | 국내선옵 멀티현재가 조회 | REST | `/api/v1/quote/kr-futureoption/inquiry/multiprice` (출처: 국내선옵 멀티현재가 조회(/api/v1/quote/kr-futureoption/inquiry/multiprice)) |
| 국내선물옵션시세 | 선물종목 조회 | REST | `/api/v1/quote/kr-futureoption/inquiry/future-ticker` (출처: 선물종목 조회(/api/v1/quote/kr-futureoption/inquiry/future-ticker)) |
| 국내선물옵션시세 | 시간대별체결조회 | REST | `/api/v1/quote/kr-futureoption/inquiry/hour-price` (출처: 시간대별체결조회(/api/v1/quote/kr-futureoption/inquiry/hour-price)) |
| 국내선물옵션시세 | 옵션전광판 | REST | `/api/v1/quote/kr-futureoption/inquiry/option-board` (출처: 옵션전광판(/api/v1/quote/kr-futureoption/inquiry/option-board)) |
| 국내선물옵션시세 | 옵션종목 조회 | REST | `/api/v1/quote/kr-futureoption/inquiry/option-ticker` (출처: 옵션종목 조회(/api/v1/quote/kr-futureoption/inquiry/option-ticker)) |
| 국내선물옵션시세 | 일별체결조회 | REST | `/api/v1/quote/kr-futureoption/inquiry/daily-price` (출처: 일별체결조회(/api/v1/quote/kr-futureoption/inquiry/daily-price)) |
| 국내선물옵션시세 | 현재가조회 | REST | `/api/v1/quote/kr-futureoption/inquiry/price` (출처: 현재가조회(/api/v1/quote/kr-futureoption/inquiry/price)) |
| 국내선물옵션시세 | 호가조회 | REST | `/api/v1/quote/kr-futureoption/inquiry/orderbook` (출처: 호가조회(/api/v1/quote/kr-futureoption/inquiry/orderbook)) |
| 국내주식/선물차트 | 분차트조회 | REST | `/api/v1/quote/kr-chart/min` (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 국내주식/선물차트 | 월차트조회 | None | `/api/v1/quote/kr-chart/month` (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 국내주식/선물차트 | 일차트조회 | REST | `/api/v1/quote/kr-chart/day` (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 국내주식/선물차트 | 주차트조회 | REST | `/api/v1/quote/kr-chart/week` (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 국내주식/선물차트 | 틱차트조회 | REST | `/api/v1/quote/kr-chart/tick` (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 국내주식시세 | ELW 종목 조회 | REST | `/api/v1/quote/kr-stock/inquiry/elw-ticker` (출처: ELW 종목 조회(/api/v1/quote/kr-stock/inquiry/elw-ticker)) |
| 국내주식시세 | 국내 ETF/ETN 구성종목조회 | REST | `/api/v1/quote/kr-stock/inquiry/etf-holdings` (출처: 국내 ETF/ETN 구성종목조회(/api/v1/quote/kr-stock/inquiry/etf-holdings)) |
| 국내주식시세 | 국내주식 멀티현재가조회 | REST | `/api/v1/quote/kr-stock/inquiry/multiprice` (출처: 국내주식 멀티현재가조회(/api/v1/quote/kr-stock/inquiry/multiprice)) |
| 국내주식시세 | 섹터구성종목 조회 | REST | `/api/v1/quote/kr-stock/inquiry/sector-components` (출처: 섹터구성종목 조회(/api/v1/quote/kr-stock/inquiry/sector-components)) |
| 국내주식시세 | 섹터분류코드 조회 | REST | `/api/v1/quote/kr-stock/inquiry/sector-cls` (출처: 섹터분류코드 조회(/api/v1/quote/kr-stock/inquiry/sector-cls)) |
| 국내주식시세 | 시간대별체결조회 | REST | `/api/v1/quote/kr-stock/inquiry/hour-price` (출처: 시간대별체결조회(/api/v1/quote/kr-stock/inquiry/hour-price)) |
| 국내주식시세 | 업종구성종목 조회 | REST | `/api/v1/quote/kr-stock/inquiry/industry-components` (출처: 업종구성종목 조회(/api/v1/quote/kr-stock/inquiry/industry-components)) |
| 국내주식시세 | 업종분류코드 조회 | REST | `/api/v1/quote/kr-stock/inquiry/industry-cls` (출처: 업종분류코드 조회(/api/v1/quote/kr-stock/inquiry/industry-cls)) |
| 국내주식시세 | 일별업종별투자자조회 | REST | `/api/v1/quote/kr-stock/inquiry/daily-investor-u` (출처: 일별업종별투자자조회(/api/v1/quote/kr-stock/inquiry/daily-investor-u)) |
| 국내주식시세 | 일별종목별투자자조회 | REST | `/api/v1/quote/kr-stock/inquiry/daily-investor` (출처: 일별종목별투자자조회(/api/v1/quote/kr-stock/inquiry/daily-investor)) |
| 국내주식시세 | 일별체결조회 | REST | `/api/v1/quote/kr-stock/inquiry/daily-price` (출처: 일별체결조회(/api/v1/quote/kr-stock/inquiry/daily-price)) |
| 국내주식시세 | 주식조건상승하락조회 | REST | `/api/v1/quote/kr-stock/inquiry/rank-list` (출처: 주식조건상승하락조회(/api/v1/quote/kr-stock/inquiry/rank-list)) |
| 국내주식시세 | 주식종목 조회 | REST | `/api/v1/quote/kr-stock/inquiry/stock-ticker` (출처: 주식종목 조회(/api/v1/quote/kr-stock/inquiry/stock-ticker)) |
| 국내주식시세 | 현재가조회 | REST | `/api/v1/quote/kr-stock/inquiry/price` (출처: 현재가조회(/api/v1/quote/kr-stock/inquiry/price)) |
| 국내주식시세 | 호가조회 | REST | `/api/v1/quote/kr-stock/inquiry/orderbook` (출처: 호가조회(/api/v1/quote/kr-stock/inquiry/orderbook)) |
| 장내채권시세 | 장내채권 상세검색 | REST | `/api/v1/quote/krx-bond/search` (출처: 장내채권 상세검색(/api/v1/quote/krx-bond/search)) |
| 장내채권시세 | 장내채권 현재가조회 | REST | `/api/v1/quote/krx-bond/inquiry/price` (출처: 장내채권 현재가조회(/api/v1/quote/krx-bond/inquiry/price)) |
| 장내채권시세 | 장내채권 호가 조회 | REST | `/api/v1/quote/krx-bond/inquiry/orderbook` (출처: 장내채권 호가 조회(/api/v1/quote/krx-bond/inquiry/orderbook)) |

### 4.2. 차트 API의 종류별 요청/응답 필드 및 연속조회 규칙

#### 4.2.1. 차트 종류별 요청 필드 규칙 요약

| 구분 | 요청 필드 | 범위·건수 | 출처 |
|---|---|---|---|
| 분차트조회 | `InputDate1`, `InputDivXtick`, `dataCnt` | 건수 필드 미확인 | (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 틱차트조회 | `InputDate1`, `InputDivXtick`, `dataCnt` | 건수 필드 미확인 | (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 일차트조회 | `InputDate1`, `InputDate2` | 건수 필드 미확인 | (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 주차트조회 | `InputDate1`, `InputDate2`, `InputPeriodDivCode` | 건수 필드 미확인 | (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 월차트조회 | `InputDate1`, `InputDate2`, `InputPeriodDivCode` | 건수 필드 미확인 | (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |

#### 4.2.2. 세부 요청 및 응답 특징

- **분차트조회**:  필드를 원본에서 확인했다. (출처: 분차트조회(/api/v1/quote/kr-chart/min))
- **일차트조회**:  필드를 원본에서 확인했다. (출처: 일차트조회(/api/v1/quote/kr-chart/day))

#### 4.2.3. 차트 연속조회(페이징) 규칙

- `일차트조회`의 요청·응답 **헤더**에 `cont_yn`과 `cont_key`가 선언된다. 실제 반복 종료 조건과 서버의 1회 최대 반환량은 이 정적 명세만으로 미확인이다. (출처: 일차트조회(/api/v1/quote/kr-chart/day))
- `분차트조회`의 요청·응답 **헤더**에 `cont_yn`과 `cont_key`가 선언된다. 실제 반복 종료 조건과 서버의 1회 최대 반환량은 이 정적 명세만으로 미확인이다. (출처: 분차트조회(/api/v1/quote/kr-chart/min))
- `틱차트조회`의 요청·응답 **헤더**에 `cont_yn`과 `cont_key`가 선언된다. 실제 반복 종료 조건과 서버의 1회 최대 반환량은 이 정적 명세만으로 미확인이다. (출처: 틱차트조회(/api/v1/quote/kr-chart/tick))

#### 4.2.4. 차트 요청·응답 필드 위치 표

| 차트 | 본문 구분 | 필드 | 설명·출처 |
|---|---|---|---|
| 분차트조회 | `req_b` | `InputCondMrktDivCode` | 입력조건시장분류코드 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `req_b` | `dataCnt` | 호출건수 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `req_b` | `InputOrgAdjPrc` | 수정주가사용여부 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `res_b` | `Hour` | 시간 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `req_b` | `InputIscd1` | 입력종목코드1 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `res_b` | `Date` | 일자 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `req_b` | `InputDate1` | 입력날짜1 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `res_b` | `Prpr` | 현재가 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `req_b` | `InputDivXtick` | 틱분틱일별구분코드 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `res_b` | `Oprc` | 시가 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `res_b` | `Hprc` | 고가 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `res_b` | `Lprc` | 저가 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 분차트조회 | `res_b` | `CntgVol` | 체결거래량 (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |
| 월차트조회 | `req_b` | `InputOrgAdjPrc` | 수정주가사용여부 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `res_b` | `Hour` | 시간 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `req_b` | `InputCondMrktDivCode` | 입력조건시장분류코드 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `req_b` | `InputIscd1` | 입력종목코드1 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `res_b` | `Date` | 일자 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `req_b` | `InputDate1` | 입력날짜1 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `res_b` | `Prpr` | 현재가 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `req_b` | `InputDate2` | 입력날짜2 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `res_b` | `Oprc` | 시가 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `req_b` | `InputPeriodDivCode` | 입력일 - 월/년 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `res_b` | `Hprc` | 고가 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 월차트조회 | `res_b` | `Lprc` | 저가 (출처: 월차트조회(/api/v1/quote/kr-chart/month)) |
| 일차트조회 | `res_b` | `Hour` | 시간 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `req_b` | `InputOrgAdjPrc` | 수정주가사용여부 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `req_b` | `InputCondMrktDivCode` | 입력조건시장분류코드 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `req_b` | `InputIscd1` | 입력종목코드1 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `res_b` | `Date` | 일자 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `req_b` | `InputDate1` | 입력날짜1 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `res_b` | `Prpr` | 현재가 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `req_b` | `InputDate2` | 입력날짜2 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `res_b` | `Oprc` | 시가 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `res_b` | `Hprc` | 고가 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `res_b` | `Lprc` | 저가 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 일차트조회 | `res_b` | `CntgVol` | 체결거래량 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 주차트조회 | `res_b` | `Hour` | 시간 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `req_b` | `InputOrgAdjPrc` | 수정주가사용여부 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `req_b` | `InputCondMrktDivCode` | 입력조건시장분류코드 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `req_b` | `InputIscd1` | 입력종목코드1 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `res_b` | `Date` | 일자 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `req_b` | `InputDate1` | 입력날짜1 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `res_b` | `Prpr` | 현재가 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `req_b` | `InputDate2` | 입력날짜2 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `res_b` | `Oprc` | 시가 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `req_b` | `InputPeriodDivCode` | 입력주 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `res_b` | `Hprc` | 고가 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `res_b` | `Lprc` | 저가 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 주차트조회 | `res_b` | `CntgVol` | 체결거래량 (출처: 주차트조회(/api/v1/quote/kr-chart/week)) |
| 틱차트조회 | `req_b` | `InputOrgAdjPrc` | 수정주가사용여부 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `res_b` | `Hour` | 시간 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `req_b` | `InputCondMrktDivCode` | 입력조건시장분류코드 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `req_b` | `dataCnt` | 호출건수 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `req_b` | `InputIscd1` | 입력종목코드1 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `res_b` | `Date` | 일자 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `req_b` | `InputDate1` | 입력날짜1 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `res_b` | `Prpr` | 현재가 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `req_b` | `InputDivXtick` | 틱분틱일별구분코드 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `res_b` | `Oprc` | 시가 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `res_b` | `Hprc` | 고가 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `res_b` | `Lprc` | 저가 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |
| 틱차트조회 | `res_b` | `CntgVol` | 체결거래량 (출처: 틱차트조회(/api/v1/quote/kr-chart/tick)) |

### 4.3. 현재가·호가 API 응답 필드 특징

- **현재가조회**: 응답에 가 선언된다. 목록에 없는 필드의 다른 TR 지원 여부는 미확인이다. (출처: 현재가조회(/api/v1/quote/kr-stock/inquiry/price))
- **호가조회**: 응답에 가 선언된다. 목록에 없는 필드의 다른 TR 지원 여부는 미확인이다. (출처: 호가조회(/api/v1/quote/kr-stock/inquiry/orderbook))
- `InputCondMrktDivCode`의 J·NJ·UJ와 `InputIscd1`의 N-·U- 접두 규칙은 차트·현재가 요청 필드 설명에 명시된다. (출처: 현재가조회(/api/v1/quote/kr-stock/inquiry/price); 일차트조회(/api/v1/quote/kr-chart/day))
- 다른 거래소의 종가 선택 규칙은 API별 설명을 그대로 적용해야 한다. 전체 시세 API에 공통이라고 단정할 수 없다. (출처: 현재가조회(/api/v1/quote/kr-stock/inquiry/price))

### 4.4. 엑셀 첨부(VBA) 파일을 통한 인증 및 호출 방식 요약

| 첨부 | 확인한 내부 자료 | 적용 판단·출처 |
|---|---|---|
| 주식일봉차트 | `인증_주식일봉차트.xlsm` `xl/vbaProject.bin` | 예제 매크로의 인증·조회 흐름. 현행 호스트와의 일치 여부 미확인 (출처: `인증_주식일봉차트.xlsm` `xl/vbaProject.bin`) |
| 주식현재가 | `인증_주식현재가.xlsm` `xl/vbaProject.bin` | 예제 매크로의 인증·조회 흐름. 현행 호스트와의 일치 여부 미확인 (출처: `인증_주식현재가.xlsm` `xl/vbaProject.bin`) |

### 4.5. 데스크 차트 소비 관점의 조회 범위 및 한도

- 분차트 `dataCnt` 입력 범위는 원본 필드 설명에 있으며 API 단위 제한은 `4` TPS로 선언된다. 이는 성공 응답의 실제 반환 건수·장기 백필 완료 시간을 보장하지 않는다. (출처: 분차트조회(/api/v1/quote/kr-chart/min))
- 일차트는 시작일·종료일을 입력하지만 1회 최대 응답 봉 수는 미확인이다. 백필 설계에는 연속조회 응답과 실제 반환 범위의 별도 검증이 필요하다. (출처: 일차트조회(/api/v1/quote/kr-chart/day))
- 앱별 REST 한도는 FAQ 본문에 20 TPS로 기재되어 있다. 실제 연속 호출의 성공률·소요시간은 미확인이다. (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08))

<a id="section-5"></a>

## 5. 계좌 조회, 해외주식, 선물옵션, 채권

이 절의 API 개수·필드는 공개 JSON의 그룹과 TR 속성에서 집계했다. (출처: `dbsec-openapi-tr-field-spec.json` 전수 집계)

### 5.1 계좌 조회 전용 API 응답 필드

#### 5.1.1 계좌예수금조회

`/api/v1/trading/kr-stock/inquiry/acnt-deposit`의 응답 필드 일부를 아래에 표시한다. (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit))

| 필드명 | 한글명 | 출처 |
|---|---|---|

#### 5.1.2 주식잔고조회

`/api/v1/trading/kr-stock/inquiry/balance`의 응답 필드 일부를 아래에 표시한다. (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance))

| 필드명 | 한글명 | 출처 |
|---|---|---|

#### 5.1.3 계좌거래내역 조회 및 임의기간수익률집계

- `계좌거래내역 조회`의 응답 필드와 설명은 필드 전수표에 수록되어 있다. (출처: 계좌거래내역 조회(/api/v1/trading/kr-stock/inquiry/trading-history))
- `임의기간수익률집계`의 응답 필드와 설명은 필드 전수표에 수록되어 있다. (출처: 임의기간수익률집계(/api/v1/trading/kr-stock/inquiry/rdterm-ernrate))

### 5.2 해외주식 API (시세, 주문, 실시간)

- 해외주식시세: 11개. (출처: `dbsec-openapi-tr-field-spec.json` `api_info.groupName` 전수 집계)
- 해외주식주문: 9개. (출처: `dbsec-openapi-tr-field-spec.json` `api_info.groupName` 전수 집계)
- 해외주식시세(실시간): 5개. (출처: `dbsec-openapi-tr-field-spec.json` `api_info.groupName` 전수 집계)

#### 5.2.1 지원 거래소 및 통화/환율 필드

- 시장코드·통화·환율은 API별 필드로 제공되며 모든 해외주식 API에 같은 코드 집합이 적용되는지는 미확인이다. (출처: 해외주식현재가조회(/api/v1/quote/overseas-stock/inquiry/price); 해외주식 잔고/증거금 조회(/api/v1/trading/overseas-stock/inquiry/balance-margin))

#### 5.2.2 해외주식 주문 및 세션

- 해외주식 주문은 `OrdTrdTpCode`와 `OrgOrdNo`를 요청 필드로 선언한다. (출처: 해외주식 주문(/api/v1/trading/overseas-stock/order))
- 미국 세션의 현재 운영 시간·서머타임 적용과 미체결 주문 이월은 정적 필드만으로 확정할 수 없어 미확인이다. (출처: 해외주식 주문(/api/v1/trading/overseas-stock/order))

#### 5.2.3 해외주식 API 목록

| 분류 | API | URL·출처 |
|---|---|---|
| 해외주식시세 | 해외주식 멀티현재가조회 | `/api/v1/quote/overseas-stock/inquiry/multiprice` (출처: 해외주식 멀티현재가조회(/api/v1/quote/overseas-stock/inquiry/multiprice)) |
| 해외주식시세 | 해외주식 분차트조회 | `/api/v1/quote/overseas-stock/chart/min` (출처: 해외주식 분차트조회(/api/v1/quote/overseas-stock/chart/min)) |
| 해외주식시세 | 해외주식 상승하락조회 | `/api/v1/quote/overseas-stock/inquiry/rank-list` (출처: 해외주식 상승하락조회(/api/v1/quote/overseas-stock/inquiry/rank-list)) |
| 해외주식시세 | 해외주식 월차트조회 | `/api/v1/quote/overseas-stock/chart/month` (출처: 해외주식 월차트조회(/api/v1/quote/overseas-stock/chart/month)) |
| 해외주식시세 | 해외주식 일차트조회 | `/api/v1/quote/overseas-stock/chart/day` (출처: 해외주식 일차트조회(/api/v1/quote/overseas-stock/chart/day)) |
| 해외주식시세 | 해외주식 주차트조회 | `/api/v1/quote/overseas-stock/chart/week` (출처: 해외주식 주차트조회(/api/v1/quote/overseas-stock/chart/week)) |
| 해외주식시세 | 해외주식 틱차트조회 | `/api/v1/quote/overseas-stock/chart/tick` (출처: 해외주식 틱차트조회(/api/v1/quote/overseas-stock/chart/tick)) |
| 해외주식시세 | 해외주식시간대별체결조회 | `/api/v1/quote/overseas-stock/inquiry/hour-price` (출처: 해외주식시간대별체결조회(/api/v1/quote/overseas-stock/inquiry/hour-price)) |
| 해외주식시세 | 해외주식종목 조회 | `/api/v1/quote/overseas-stock/inquiry/stock-ticker` (출처: 해외주식종목 조회(/api/v1/quote/overseas-stock/inquiry/stock-ticker)) |
| 해외주식시세 | 해외주식현재가조회 | `/api/v1/quote/overseas-stock/inquiry/price` (출처: 해외주식현재가조회(/api/v1/quote/overseas-stock/inquiry/price)) |
| 해외주식시세 | 해외주식호가조회 | `/api/v1/quote/overseas-stock/inquiry/orderbook` (출처: 해외주식호가조회(/api/v1/quote/overseas-stock/inquiry/orderbook)) |
| 해외주식시세(실시간) | [실시간]해외주식 주문체결 조회 | `/pub/IS2` (출처: [실시간]해외주식 주문체결 조회(/pub/IS2)) |
| 해외주식시세(실시간) | [실시간]해외주식 지연체결가 | `/pub/V10` (출처: [실시간]해외주식 지연체결가(/pub/V10)) |
| 해외주식시세(실시간) | [실시간]해외주식 지연호가 | `/pub/V11` (출처: [실시간]해외주식 지연호가(/pub/V11)) |
| 해외주식시세(실시간) | [실시간]해외주식 체결가 | `/pub/V60` (출처: [실시간]해외주식 체결가(/pub/V60)) |
| 해외주식시세(실시간) | [실시간]해외주식 호가 | `/pub/V61` (출처: [실시간]해외주식 호가(/pub/V61)) |
| 해외주식주문 | 해외주식 거래내역 조회 | `/api/v1/trading/overseas-stock/inquiry/trade-history` (출처: 해외주식 거래내역 조회(/api/v1/trading/overseas-stock/inquiry/trade-history)) |
| 해외주식주문 | 해외주식 매매내역 조회 | `/api/v1/trading/overseas-stock/inquiry/trading-history` (출처: 해외주식 매매내역 조회(/api/v1/trading/overseas-stock/inquiry/trading-history)) |
| 해외주식주문 | 해외주식 실현손익 조회 | `/api/v1/trading/overseas-stock/inquiry/day-rlzpnl` (출처: 해외주식 실현손익 조회(/api/v1/trading/overseas-stock/inquiry/day-rlzpnl)) |
| 해외주식주문 | 해외주식 예수금상세 | `/api/v1/trading/overseas-stock/inquiry/deposit-detail` (출처: 해외주식 예수금상세(/api/v1/trading/overseas-stock/inquiry/deposit-detail)) |
| 해외주식주문 | 해외주식 잔고/증거금 조회 | `/api/v1/trading/overseas-stock/inquiry/balance-margin` (출처: 해외주식 잔고/증거금 조회(/api/v1/trading/overseas-stock/inquiry/balance-margin)) |
| 해외주식주문 | 해외주식 주문 | `/api/v1/trading/overseas-stock/order` (출처: 해외주식 주문(/api/v1/trading/overseas-stock/order)) |
| 해외주식주문 | 해외주식 주문가능금액조회 | `/api/v1/trading/overseas-stock/inquiry/able-orderqty` (출처: 해외주식 주문가능금액조회(/api/v1/trading/overseas-stock/inquiry/able-orderqty)) |
| 해외주식주문 | 해외주식 체결내역조회 | `/api/v1/trading/overseas-stock/inquiry/transaction-history` (출처: 해외주식 체결내역조회(/api/v1/trading/overseas-stock/inquiry/transaction-history)) |
| 해외주식주문 | 해외주식 평균매입단가 조회 | `/api/v1/trading/overseas-stock/inquiry/avg-pur-price` (출처: 해외주식 평균매입단가 조회(/api/v1/trading/overseas-stock/inquiry/avg-pur-price)) |

### 5.3 선물옵션 API

#### 5.3.1 국내 선물옵션

- `선물옵션 주문`가 별도 엔드포인트로 선언된다. (출처: 선물옵션 주문(/api/v1/trading/kr-futureoption/order))
- `선물옵션 주문 (야간)`가 별도 엔드포인트로 선언된다. (출처: 선물옵션 주문 (야간)(/api/v1/trading/night-futureoption/order))

#### 5.3.2 해외 선물옵션

- `해외선옵 주문`: API별 주문 기능과 필드는 전수표를 따른다. (출처: 해외선옵 주문(/api/v1/trading/overseas-futureoption/order))
- `해외선옵 정정/취소주문`: API별 주문 기능과 필드는 전수표를 따른다. (출처: 해외선옵 정정/취소주문(/api/v1/trading/overseas-futureoption/order-revision))

#### 5.3.3 선물옵션 주문 API 목록

| 분류 | API | URL·출처 |
|---|---|---|
| 국내선물옵션주문 | 선물옵션 가정산예탁금 상세 | `/api/v1/trading/kr-futureoption/inquiry/deposit-detail` (출처: 선물옵션 가정산예탁금 상세(/api/v1/trading/kr-futureoption/inquiry/deposit-detail)) |
| 국내선물옵션주문 | 선물옵션 당일실현손익 | `/api/v1/trading/kr-futureoption/inquiry/day-rlzpnl` (출처: 선물옵션 당일실현손익(/api/v1/trading/kr-futureoption/inquiry/day-rlzpnl)) |
| 국내선물옵션주문 | 선물옵션 잔고 조회 | `/api/v1/trading/kr-futureoption/inquiry/balance` (출처: 선물옵션 잔고 조회(/api/v1/trading/kr-futureoption/inquiry/balance)) |
| 국내선물옵션주문 | 선물옵션 잔고_평가현황조회 | `/api/v1/trading/kr-futureoption/inquiry/balance-evalstatus` (출처: 선물옵션 잔고_평가현황조회(/api/v1/trading/kr-futureoption/inquiry/balance-evalstatus)) |
| 국내선물옵션주문 | 선물옵션 잔고조회 (야간) | `/api/v1/trading/night-futureoption/inquiry/balance` (출처: 선물옵션 잔고조회 (야간)(/api/v1/trading/night-futureoption/inquiry/balance)) |
| 국내선물옵션주문 | 선물옵션 정정주문 | `/api/v1/trading/kr-futureoption/order-revision` (출처: 선물옵션 정정주문(/api/v1/trading/kr-futureoption/order-revision)) |
| 국내선물옵션주문 | 선물옵션 정정주문 (야간) | `/api/v1/trading/night-futureoption/order-revision` (출처: 선물옵션 정정주문 (야간)(/api/v1/trading/night-futureoption/order-revision)) |
| 국내선물옵션주문 | 선물옵션 주문 | `/api/v1/trading/kr-futureoption/order` (출처: 선물옵션 주문(/api/v1/trading/kr-futureoption/order)) |
| 국내선물옵션주문 | 선물옵션 주문 (야간) | `/api/v1/trading/night-futureoption/order` (출처: 선물옵션 주문 (야간)(/api/v1/trading/night-futureoption/order)) |
| 국내선물옵션주문 | 선물옵션 주문가능수량 | `/api/v1/trading/kr-futureoption/inquiry/able-orderqty` (출처: 선물옵션 주문가능수량(/api/v1/trading/kr-futureoption/inquiry/able-orderqty)) |
| 국내선물옵션주문 | 선물옵션 체결조회 | `/api/v1/trading/kr-futureoption/inquiry/transaction-history` (출처: 선물옵션 체결조회(/api/v1/trading/kr-futureoption/inquiry/transaction-history)) |
| 국내선물옵션주문 | 선물옵션 체결조회 (야간) | `/api/v1/trading/night-futureoption/inquiry/cmedt` (출처: 선물옵션 체결조회 (야간)(/api/v1/trading/night-futureoption/inquiry/cmedt)) |
| 국내선물옵션주문 | 선물옵션 취소주문 | `/api/v1/trading/kr-futureoption/order-cancel` (출처: 선물옵션 취소주문(/api/v1/trading/kr-futureoption/order-cancel)) |
| 국내선물옵션주문 | 선물옵션 취소주문 (야간) | `/api/v1/trading/night-futureoption/order-cancel` (출처: 선물옵션 취소주문 (야간)(/api/v1/trading/night-futureoption/order-cancel)) |
| 해외선물옵션주문 | 기간별 거래내역 조회 | `/api/v1/trading/overseas-futureoption/inquiry/term-trade-history` (출처: 기간별 거래내역 조회(/api/v1/trading/overseas-futureoption/inquiry/term-trade-history)) |
| 해외선물옵션주문 | 미결제 약정 조회 | `/api/v1/trading/overseas-futureoption/inquiry/open-interest` (출처: 미결제 약정 조회(/api/v1/trading/overseas-futureoption/inquiry/open-interest)) |
| 해외선물옵션주문 | 미체결내역 조회 | `/api/v1/trading/overseas-futureoption/inquiry/untransaction-history` (출처: 미체결내역 조회(/api/v1/trading/overseas-futureoption/inquiry/untransaction-history)) |
| 해외선물옵션주문 | 상품별증거금조회 | `/api/v1/trading/overseas-futureoption/inquiry/product-margin` (출처: 상품별증거금조회(/api/v1/trading/overseas-futureoption/inquiry/product-margin)) |
| 해외선물옵션주문 | 예탁자산현황 | `/api/v1/trading/overseas-futureoption/inquiry/deposit` (출처: 예탁자산현황(/api/v1/trading/overseas-futureoption/inquiry/deposit)) |
| 해외선물옵션주문 | 예탁잔고현황 | `/api/v1/trading/overseas-futureoption/inquiry/balance` (출처: 예탁잔고현황(/api/v1/trading/overseas-futureoption/inquiry/balance)) |
| 해외선물옵션주문 | 일별 미결제 약정내역 | `/api/v1/trading/overseas-futureoption/inquiry/daily-open-interest` (출처: 일별 미결제 약정내역(/api/v1/trading/overseas-futureoption/inquiry/daily-open-interest)) |
| 해외선물옵션주문 | 주문가능수량조회 | `/api/v1/trading/overseas-futureoption/inquiry/able-orderqty` (출처: 주문가능수량조회(/api/v1/trading/overseas-futureoption/inquiry/able-orderqty)) |
| 해외선물옵션주문 | 주문내역조회 | `/api/v1/trading/overseas-futureoption/inquiry/order-history` (출처: 주문내역조회(/api/v1/trading/overseas-futureoption/inquiry/order-history)) |
| 해외선물옵션주문 | 체결내역 조회 | `/api/v1/trading/overseas-futureoption/inquiry/transaction-history` (출처: 체결내역 조회(/api/v1/trading/overseas-futureoption/inquiry/transaction-history)) |
| 해외선물옵션주문 | 해외선옵 정정/취소주문 | `/api/v1/trading/overseas-futureoption/order-revision` (출처: 해외선옵 정정/취소주문(/api/v1/trading/overseas-futureoption/order-revision)) |
| 해외선물옵션주문 | 해외선옵 주문 | `/api/v1/trading/overseas-futureoption/order` (출처: 해외선옵 주문(/api/v1/trading/overseas-futureoption/order)) |

### 5.4 장내채권 API


#### 5.4.1 장내채권 API 목록

| 분류 | API | URL·출처 |
|---|---|---|
| 장내채권시세 | 장내채권 상세검색 | `/api/v1/quote/krx-bond/search` (출처: 장내채권 상세검색(/api/v1/quote/krx-bond/search)) |
| 장내채권시세 | 장내채권 현재가조회 | `/api/v1/quote/krx-bond/inquiry/price` (출처: 장내채권 현재가조회(/api/v1/quote/krx-bond/inquiry/price)) |
| 장내채권시세 | 장내채권 호가 조회 | `/api/v1/quote/krx-bond/inquiry/orderbook` (출처: 장내채권 호가 조회(/api/v1/quote/krx-bond/inquiry/orderbook)) |
| 장내채권시세(실시간) | [실시간]소액채권체결 | `/pub/B10` (출처: [실시간]소액채권체결(/pub/B10)) |
| 장내채권시세(실시간) | [실시간]소액채권호가 | `/pub/B11` (출처: [실시간]소액채권호가(/pub/B11)) |
| 장내채권시세(실시간) | [실시간]일반채권체결 | `/pub/B00` (출처: [실시간]일반채권체결(/pub/B00)) |
| 장내채권시세(실시간) | [실시간]일반채권호가 | `/pub/B01` (출처: [실시간]일반채권호가(/pub/B01)) |
| 장내채권주문 | 채권잔고조회 | `/api/v1/trading/krx-bond/inquiry/balance` (출처: 채권잔고조회(/api/v1/trading/krx-bond/inquiry/balance)) |
| 장내채권주문 | 채권잔고평가조회 | `/api/v1/trading/krx-bond/inquiry/balance-evalstatus` (출처: 채권잔고평가조회(/api/v1/trading/krx-bond/inquiry/balance-evalstatus)) |
| 장내채권주문 | 채권정정주문 | `/api/v1/trading/krx-bond/order-revision` (출처: 채권정정주문(/api/v1/trading/krx-bond/order-revision)) |
| 장내채권주문 | 채권주문 | `/api/v1/trading/krx-bond/order` (출처: 채권주문(/api/v1/trading/krx-bond/order)) |
| 장내채권주문 | 채권주문체결조회 | `/api/v1/trading/krx-bond/inquiry/transaction-history` (출처: 채권주문체결조회(/api/v1/trading/krx-bond/inquiry/transaction-history)) |
| 장내채권주문 | 채권취소주문 | `/api/v1/trading/krx-bond/order-cancel` (출처: 채권취소주문(/api/v1/trading/krx-bond/order-cancel)) |

### 5.5 각 영역별 유량 제한 (TPS/TPM 한도 요약)

#### 5.5.1 글로벌 한도 (REST 및 웹소켓)

| 구분 | 공개 FAQ 본문 값 | 출처 |
|---|---|---|
| REST 앱(계좌) | 20 TPS | (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08)) |
| 토큰 발급 | 1분 1건 | (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08)) |
| WebSocket | 계좌별 2세션·연결 6 TPM·세션당 50종목·IP당 포트별 40세션 | (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08)) |

#### 5.5.2 개별 API 그룹별 TPS 제약 조건

| 영역 | API | 원본 `transactionPerSec` | 출처 |
|---|---|---|---|
| 국내주식주문 | 주식잔고조회 | 2 | (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance)) |
| 국내주식주문 | 계좌예수금조회 | 1 | (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit)) |
| 해외주식주문 | 해외주식 주문 | 10 | (출처: 해외주식 주문(/api/v1/trading/overseas-stock/order)) |
| 해외주식시세 | 해외주식현재가조회 | 2 | (출처: 해외주식현재가조회(/api/v1/quote/overseas-stock/inquiry/price)) |
| 국내선물옵션주문 | 선물옵션 주문 | 10 | (출처: 선물옵션 주문(/api/v1/trading/kr-futureoption/order)) |
| 국내선물옵션주문 | 선물옵션 주문 (야간) | 10 | (출처: 선물옵션 주문 (야간)(/api/v1/trading/night-futureoption/order)) |
| 해외선물옵션주문 | 해외선옵 주문 | 10 | (출처: 해외선옵 주문(/api/v1/trading/overseas-futureoption/order)) |
| 장내채권주문 | 채권주문 | 5 | (출처: 채권주문(/api/v1/trading/krx-bond/order)) |
| 국내주식/선물차트 | 분차트조회 | 4 | (출처: 분차트조회(/api/v1/quote/kr-chart/min)) |

- 모의투자 지원 범위는 국내주식·해외주식·국내선물옵션이며 해외선물옵션은 지원 목록에 없다. (출처: [faq] OpenAPI 모의투자 앱 신청방법(2026-08-05))

<a id="section-6"></a>

## 6. 오류 코드, 공지·FAQ 전체, 첨부 자료 분석

### 6.1. 오류 코드 분석

- API 원본의 `errorText`가 비어 있는 API 수: 166. (출처: 접근토큰 발급(/oauth2/token) 등 `dbsec-openapi-tr-field-spec.json` 전수 집계)

| 코드 | 설명 | 출처 |
|---|---|---|
| `M024` | 모의투자 업무성 API 장애 때 공지된 QID 오류 사례; 공통 코드표로 일반화할 수 없음 | (출처: [notice] [공지] 모의투자 시스템 정상화 공지(2025-10-23)) |
| 전체 오류 코드 목록 | 원자료에서 미확인; FAQ는 별도 엑셀 첨부를 언급함 | (출처: [faq] Open API 메세지 & 오류코드 안내 (26.6.15)(2026-06-15)) |

### 6.2. 공지사항 전체 (최근 게시일순)

| 제목 | 게시일 | 요지 | 우리 영향 |
|---|---|---|---|
| [공지] 한국거래소(KRX) 애프터마켓 개설 및 넥스트레이드(NXT) 제도 변경 안내 (26.9.14) | 2026-09-10 | 항상 저희 DB증권을 이용하여 주시는 고객님께 진심으로 감사드립니다. 2026년 9월 14일 시행되는 한국거래소(KRX) 애프터마켓 개설과 넥스트레이드(NXT) 제도개편에 따른 주요 변경사항을 안내… | 원문 대조 대상 (출처: [notice] [공지] 한국거래소(KRX) 애프터마켓 개설 및 넥스트레이드(NXT) 제도 변경 안내 (26.9.14)(2026-09-10)) |
| [이벤트] Open API 신규 고객 웰컴 이벤트 | 2026-09-08 | 이벤트 바로가기 : Open API 신규 고객 웰컴 이벤트 | 원문 대조 대상 (출처: [notice] [이벤트] Open API 신규 고객 웰컴 이벤트(2026-09-08)) |
| [공지][중요] 시스템 작업으로 인한 순단 발생 안내 | 2026-09-02 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 2026년 8월 4일, 당일 시스템 작업 관련하여 당사 Open API 서비스가 원활하지 않을 수 있으니 이용에 참고 부탁드리겠… | 원문 대조 대상 (출처: [notice] [공지][중요] 시스템 작업으로 인한 순단 발생 안내(2026-09-02)) |
| [공지][중요] 공모주 상장[26.8.25]에 따른 일시 유량제어 안내 | 2026-08-12 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 OpenAPI 서비스의 호출유량이 제어될 예정이오니, 이용에 참고 부탁 드립… | 원문 대조 대상 (출처: [notice] [공지][중요] 공모주 상장[26.8.25]에 따른 일시 유량제어 안내(2026-08-12)) |
| [공지]  github 웹 API 테스터 기능 추가 | 2026-08-11 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. DB증권 OpenAPI를 더 잘 활용하실 수있도록 Github 샘플코드 레포지토리에 웹 API 테스터기능이 추가되어 안내 드립니… | 원문 대조 대상 (출처: [notice] [공지]  github 웹 API 테스터 기능 추가(2026-08-11)) |
| [공지][긴급] 시스템 작업으로 인한 순단 발생 안내 | 2026-08-04 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 2026년 8월 4일, 당일 시스템 작업 관련하여 당사 Open API 서비스가 원활하지 않을 수 있으니 이용에 참고 부탁드리겠… | 원문 대조 대상 (출처: [notice] [공지][긴급] 시스템 작업으로 인한 순단 발생 안내(2026-08-04)) |
| [공지] DB증권 공식 github 샘플코드 &  SDK 오픈 | 2026-07-31 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. DB증권 OpenAPI를 더 잘 활용하실 수있도록 Github 샘플코드(파이썬) 및 SDK, 코딩어시스턴트 MCP 기능이  추가… | 원문 대조 대상 (출처: [notice] [공지] DB증권 공식 github 샘플코드 &  SDK 오픈(2026-07-31)) |
| [공지] 시스템 작업으로 인한 순단 발생 안내 (26.7.4) | 2026-06-29 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 원활… | 원문 대조 대상 (출처: [notice] [공지] 시스템 작업으로 인한 순단 발생 안내 (26.7.4)(2026-06-29)) |
| 신규 API 추가안내 - 해외주식상승하락조회 (26.5.29) | 2026-05-29 | 항상 DB증권 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 지정된 조건에 따라 해외주식 상승/하락률을 조회할 수 있는 API가 추가되어 안내드립니다. 위치 : API가이드 -> 해외주식시세… | 원문 대조 대상 (출처: [notice] 신규 API 추가안내 - 해외주식상승하락조회 (26.5.29)(2026-05-29)) |
| 옵션전광판조회 API 유량제어 정책 변경 안내 (26.5.15) | 2026-05-15 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 옵션전광판 API 유량제어 정책 변경 작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와… | 원문 대조 대상 (출처: [notice] 옵션전광판조회 API 유량제어 정책 변경 안내 (26.5.15)(2026-05-15)) |
| [공지] 시스템 작업으로 인한 순단 발생 안내 | 2026-05-12 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 2026년 5월 16일, 시스템 작업 관련하여 API 서비스가 원활하지 않을 수 있으니 이용에 참고 부탁드리겠습니다. 1. 내용… | 원문 대조 대상 (출처: [notice] [공지] 시스템 작업으로 인한 순단 발생 안내(2026-05-12)) |
| 신규 API 추가안내 - 관심종목 그룹조회, 관심종목 조회 (26.4.17) | 2026-04-17 | 항상 DB증권 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. MTS/HTS에서 등록된 관심그룹과 관심그룹에 포함된 종목을 조회할 수 있는 API 2건이 추가되어 안내드립니다. 위치 : API… | 원문 대조 대상 (출처: [notice] 신규 API 추가안내 - 관심종목 그룹조회, 관심종목 조회 (26.4.17)(2026-04-17)) |
| [공지] 26.3.26시스템 작업으로 인한 순단 발생 안내 (서버 재기동 및 API 추가) | 2026-03-26 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 2026년 3월 26일,  OpenAPI 시스템 작업으로 인해 API 서비스가 원활하지 않을 수 있으니 이용에 참고 부탁드리겠습… | 원문 대조 대상 (출처: [notice] [공지] 26.3.26시스템 작업으로 인한 순단 발생 안내 (서버 재기동 및 API 추가)(2026-03-26)) |
| [공지] 26.3.18시스템 작업으로 인한 순단 발생 안내 (서버 재기동 및 API 추가/변경) | 2026-03-16 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 2026년 3월 18일, 시스템 작업 관련하여 API 서비스가 원활하지 않을 수 있으니 이용에 참고 부탁드리겠습니다. 1. 내용… | 원문 대조 대상 (출처: [notice] [공지] 26.3.18시스템 작업으로 인한 순단 발생 안내 (서버 재기동 및 API 추가/변경)(2026-03-16)) |
| 국내주식 체결/미체결 조회 API 수정사항 안내 (26.3.4) | 2026-03-04 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 국내주식 체결/미체결 조회 API  관련 수정작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해… | 원문 대조 대상 (출처: [notice] 국내주식 체결/미체결 조회 API 수정사항 안내 (26.3.4)(2026-03-04)) |
| 신규 API 추가안내 - 옵션 전광판 (26.2.25) | 2026-02-25 | 항상 DB증권 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 행사가를 기준으로 콜/풋 각 50종목씩 총100종목을 조회할 수 있는 옵션 전광판 API가 추가되어 안내 드립니다. 위치 : 국내… | 원문 대조 대상 (출처: [notice] 신규 API 추가안내 - 옵션 전광판 (26.2.25)(2026-02-25)) |
| [긴급] 웹소켓 추가패치로 인한 순단 발생 안내 (서버 재기동) | 2025-12-23 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 시스템 안정성패치 진행으로 인해 일시적으로 실시간 (웹소켓) 시세 및 체결호출이 원활하지 않을 수 있으니 이용에 참고 부탁드리겠… | 원문 대조 대상 (출처: [notice] [긴급] 웹소켓 추가패치로 인한 순단 발생 안내 (서버 재기동)(2025-12-23)) |
| [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동) | 2025-12-17 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 시스템 안정성패치 진행으로 인해 일시적으로 실시간 (웹소켓) 시세 및 체결호출이 원활하지 않을 수 있으니 이용에 참고 부탁드리겠… | 원문 대조 대상 (출처: [notice] [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동)(2025-12-17)) |
| 신규 API 추가안내  - 섹터&업종 조회 관련 (25.12.15) | 2025-12-15 | 항상 DB증권 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 신규 API  4건에 대한 추가 작업이 완료되어 공지 드립니다. 감사합니다. - 신규 API 4건 추가: 국내주식시세 그룹 API… | 원문 대조 대상 (출처: [notice] 신규 API 추가안내  - 섹터&업종 조회 관련 (25.12.15)(2025-12-15)) |
| [공지] OpenAPI 미국주식 주간거래 서비스 오픈 안내  (25.11.5) | 2025-11-05 | 항상 저희 DB증권을 이용하여 주시는 고객님께 진심으로 감사드립니다. 미국주식 주간거래(Overnight Trading)가 시행되어 아래와 같이 안내드리오니 거래에 참고하시기 바랍니다. □ 미국주식… | 원문 대조 대상 (출처: [notice] [공지] OpenAPI 미국주식 주간거래 서비스 오픈 안내  (25.11.5)(2025-11-05)) |
| Open API 호출 유량 안내 (Rest API, Websocket) - 2025.3.9 기준 | 2025-10-23 | DB증권을 이용해 주시는 고객님께 감사드립니다. Open API 사용에 있어  RestAPI 및 Websocket 호출 가능 유량을  안내드립니다. Rest API - 앱(계좌)별 유량제어 : 20… | 원문 대조 대상 (출처: [notice] Open API 호출 유량 안내 (Rest API, Websocket) - 2025.3.9 기준(2025-10-23)) |
| [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동) | 2025-10-23 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 시스템 안정성패치 진행으로 인해 일시적으로 실시간 (웹소켓) 시세 및 체결호출이 원활하지 않을 수 있으니 이용에 참고 부탁드리겠… | 원문 대조 대상 (출처: [notice] [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동)(2025-10-23)) |
| [공지] 모의투자 시스템 정상화 공지 | 2025-10-23 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. OpenAPI 모의투자 관련하여 금일 오전(10/23)중 장애가 있어 조치 후 전달 드립니다. 전일 진행한 모의투자 서비스 개선… | 원문 대조 대상 (출처: [notice] [공지] 모의투자 시스템 정상화 공지(2025-10-23)) |
| [공지] 모의투자 관련 변경사항 (25.10.23) | 2025-10-23 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. OpenAPI 모의투자 관련하여 변경사항이 있어 전달 드립니다. 1. 내용 :  모의투자 앱에 시세 API 사용가능하도록 시스템… | 원문 대조 대상 (출처: [notice] [공지] 모의투자 관련 변경사항 (25.10.23)(2025-10-23)) |
| [공지] 시스템 작업으로 인한 순단 발생 안내 (서버 재기동) | 2025-09-12 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 2025년 9월 16일, 시스템 작업 관련하여 API 서비스가 원활하지 않을 수 있으니 이용에 참고 부탁드리겠습니다. 1. 내용… | 원문 대조 대상 (출처: [notice] [공지] 시스템 작업으로 인한 순단 발생 안내 (서버 재기동)(2025-09-12)) |
| Open API 호출 유량 안내 (Rest API, Websocket) - 2025.09.3 기준 | 2025-09-03 | DB증권을 이용해 주시는 고객님께 감사드립니다. Open API 사용에 있어  RestAPI 및 Websocket 호출 가능 유량을  안내드립니다. Rest API - 앱(계좌)별 유량제어 : 10… | 원문 대조 대상 (출처: [notice] Open API 호출 유량 안내 (Rest API, Websocket) - 2025.09.3 기준(2025-09-03)) |
| [공지] 웹소켓 종목 유량제어 확대 및 주식종목조회 API 구분자 추가 요청의 건 | 2025-09-02 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 웹소켓 종목유량제어 확대 및 주식종목조회 API  관련 수정작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비… | 원문 대조 대상 (출처: [notice] [공지] 웹소켓 종목 유량제어 확대 및 주식종목조회 API 구분자 추가 요청의 건(2025-09-02)) |
| [중요] NXT거래소 도입에 따른 OpenAPI 변경 안내 (25.9.1) | 2025-08-27 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 9/1(월) 대체거래소(NXT 거래소) 도입에 따라 당사 OpenAPI서비스에 변경점이 있어 공지 드립니다. 기존 고객님들께서는… | 원문 대조 대상 (출처: [notice] [중요] NXT거래소 도입에 따른 OpenAPI 변경 안내 (25.9.1)(2025-08-27)) |
| [긴급공지]  시스템 정상화 공지 | 2025-08-20 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 현재 서비스가 복구되어 정상적으로 사용이 가능하십니다. 서비스 이용에 불편을 드려 죄송합니다. ※ 해외주식/파생 미체결 주문에 … | 원문 대조 대상 (출처: [notice] [긴급공지]  시스템 정상화 공지(2025-08-20)) |
| [긴급공지]  내부 시스템 재기동으로 인한 서비스 사용 불가 안내 | 2025-08-19 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 현재 야간선물옵션, 해외주식등 서비스 사용이 불가합니다. 최대한 신속히 조치 후 재 안내 드리겠습니다. 서비스 이용에 불편을 드… | 원문 대조 대상 (출처: [notice] [긴급공지]  내부 시스템 재기동으로 인한 서비스 사용 불가 안내(2025-08-19)) |
| [공지] 웹소켓 세션 초기화 API I/O 변경 및 차트 API 유량제어 확대  - 반영일시 수정 | 2025-08-18 | 항상 DB증권 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 웹소켓 초기화 API I/O 변경 및 차트 API 유량제어 확대  작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인… | 원문 대조 대상 (출처: [notice] [공지] 웹소켓 세션 초기화 API I/O 변경 및 차트 API 유량제어 확대  - 반영일시 수정(2025-08-18)) |
| [공지] 공모주 상장[25.7.22]에 따른 일시 유량제어 안내 | 2025-07-10 | [공지] 공모주 상장[25.7.22]에 따른 일시 유량제어 안내 DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 유량이 제어될 예정이오니, … | 원문 대조 대상 (출처: [notice] [공지] 공모주 상장[25.7.22]에 따른 일시 유량제어 안내(2025-07-10)) |
| 해외주식 현재가조회 API 수정사항 및 신규추가 API안내 (25.7.2) | 2025-06-26 | 항상 DB증권 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 해외주식현재가조회 API 수정(필드추가) 및, 신규 API 추가 작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 … | 원문 대조 대상 (출처: [notice] 해외주식 현재가조회 API 수정사항 및 신규추가 API안내 (25.7.2)(2025-06-26)) |
| [긴급]  KRX 야간파생상품 추가 관련 안내 | 2025-06-09 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 야간선물옵션 정정 및 취소주문 관련하여 변경사항이 있어 전달 드립니다. 전) 정정 및 취소주문시 수량 입력 X 후) 정정 및 취… | 원문 대조 대상 (출처: [notice] [긴급]  KRX 야간파생상품 추가 관련 안내(2025-06-09)) |
| 차트조회 API 수정사항 안내 (25.6.4) | 2025-05-29 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 차트조회 API  관련 수정작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스… | 원문 대조 대상 (출처: [notice] 차트조회 API 수정사항 안내 (25.6.4)(2025-05-29)) |
| [시스템점검] 서비스 이용 일시중단 안내 (25.5.24) | 2025-05-22 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 금주 토요일 시스템 안정성 개선 패치가 예정되어 있어, 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 … | 원문 대조 대상 (출처: [notice] [시스템점검] 서비스 이용 일시중단 안내 (25.5.24)(2025-05-22)) |
| [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동) | 2025-05-21 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 금일  시스템 안정성패치 관련하여 일시적으로 실시간 (웹소켓) 시세 및 체결호출이 원활하지 않을 수 있으니  이용에 참고 부… | 원문 대조 대상 (출처: [notice] [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동)(2025-05-21)) |
| 현재가조회 API 수정사항 및 신규추가 API안내 (25.4.30) | 2025-04-29 | 항상 DB증권 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 현재가조회 API 수정(필드추가) 및, 신규 API 추가 작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 … | 원문 대조 대상 (출처: [notice] 현재가조회 API 수정사항 및 신규추가 API안내 (25.4.30)(2025-04-29)) |
| [중요]제휴기관(법인 등) Open API시세 정보 이용안내 | 2025-04-29 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 당사 Open API의 시세정보에 대해 제휴기관(법인) 이용에 대한 이슈가 있어 안내드립니다. Open API의 시세정보 이용시… | 원문 대조 대상 (출처: [notice] [중요]제휴기관(법인 등) Open API시세 정보 이용안내(2025-04-29)) |
| [시스템점검] 서비스 이용 일시중단 안내 (25.4.26) | 2025-04-21 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 금주 토요일 시스템 안정성 개선 패치가 예정되어 있어, 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 … | 원문 대조 대상 (출처: [notice] [시스템점검] 서비스 이용 일시중단 안내 (25.4.26)(2025-04-21)) |
| [중요]당사 사명변경 Open API 관련 공지 | 2025-03-17 | DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 2025년 4월1일부로 DB금융투자의 사명이 변경 됩니다. 변경후 사명: DB증권 이에 접속주소(도메인)의 변경이 이루어짐에 따라, 해당 내용을… | 원문 대조 대상 (출처: [notice] [중요]당사 사명변경 Open API 관련 공지(2025-03-17)) |
| KRX 제도변경 관련 안내 | 2025-03-04 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. KRX 제도변경 관련하여  API 의 일부 수정사항이 반영되어 안내 드립니다. 1. 중간가 호가유형 필드값 추가 - 해당 A… | 원문 대조 대상 (출처: [notice] KRX 제도변경 관련 안내(2025-03-04)) |
| [공지] 공모주 상장[25.1.24]에 따른 일시 유량제어 안내 | 2025-01-13 | DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 유량이 제어될 예정이오니, 이용에 참고 부탁 드립니다. 공모주 상장일시: 2025년 1월 2… | 원문 대조 대상 (출처: [notice] [공지] 공모주 상장[25.1.24]에 따른 일시 유량제어 안내(2025-01-13)) |
| [공지]  포털 커뮤니티 내 자료실 게시판 오픈 | 2025-01-03 | DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 당사 커뮤니티 탭 내 자료실 게시판을 오픈 하였습니다. 해당 게시판에는 지속적으로 Open API를 사용한 예제들이 업로드 될 예정입니다. 많은… | 원문 대조 대상 (출처: [notice] [공지]  포털 커뮤니티 내 자료실 게시판 오픈(2025-01-03)) |
| 차트조회 API 수정사항 안내 (24.12.18) | 2024-12-16 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 차트조회 API  관련 수정작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 … | 원문 대조 대상 (출처: [notice] 차트조회 API 수정사항 안내 (24.12.18)(2024-12-16)) |
| Q&A 이용관련 공지 | 2024-12-06 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 당사 Q&A (VOC) 이용시 전달드릴 사항이 있어 안내 드립니다. VOC 업로드시 "본문" 영역에 프로그램 코드를 업로드 … | 원문 대조 대상 (출처: [notice] Q&A 이용관련 공지(2024-12-06)) |
| [긴급공지] 금융시장상황 급변 예상에 따른 일시 유량제어 안내 [24.12.04] | 2024-12-04 | DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 전일 발생한 상황으로 인한 시장상황 급변 및 거래량  폭증이 예상되어, 아래와 같이 일시적으로 유량이 제어될 예정이오니 이용에 참고 부탁 드립니… | 원문 대조 대상 (출처: [notice] [긴급공지] 금융시장상황 급변 예상에 따른 일시 유량제어 안내 [24.12.04](2024-12-04)) |
| [공지] 공모주 상장[24.11.28]에 따른 일시 유량제어 안내 | 2024-11-18 | DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 유량이 제어될 예정이오니, 이용에 참고 부탁 드립니다. 공모주 상장일시:  2024년 11월… | 원문 대조 대상 (출처: [notice] [공지] 공모주 상장[24.11.28]에 따른 일시 유량제어 안내(2024-11-18)) |
| 국내 멀티현재가조회 API 추가 관련 안내 | 2024-10-08 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 멀티 현재가조회 API 추가가 완료 되어 안내 드립니다. API 가이드 위치:  [API가이드] - [국내주식시세] - [국… | 원문 대조 대상 (출처: [notice] 국내 멀티현재가조회 API 추가 관련 안내(2024-10-08)) |
| 멀티 현재가조회 API 추가 예정 및 현재가조회 API 유량제어 정책 변경 안내 (24.10.8) | 2024-09-25 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 멀티 현재가조회 API 추가  및 현재가 조회 API 유량제어 정책 변경 작업이 예정되어 공지 드립니다. 고객님께 보다 편리… | 원문 대조 대상 (출처: [notice] 멀티 현재가조회 API 추가 예정 및 현재가조회 API 유량제어 정책 변경 안내 (24.10.8)(2024-09-25)) |
| 현재가조회 API Output 추가 안내 (24.9.12) | 2024-09-12 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 국내주식 현재가조회, 국내선물옵션현재가조회 API의 Output 필드가 추가되어 이용에 참고 부탁드리겠습니다. 1. Outp… | 원문 대조 대상 (출처: [notice] 현재가조회 API Output 추가 안내 (24.9.12)(2024-09-12)) |
| [시스템점검] 서비스 이용 일시중단 안내 (24.9.7) | 2024-09-04 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 금주 토요일 시스템 안정성 개선 패치가 예정되어 있어, 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스… | 원문 대조 대상 (출처: [notice] [시스템점검] 서비스 이용 일시중단 안내 (24.9.7)(2024-09-04)) |
| 해외주식 틱/분차트 API I/O 변경안내 (24.8. 23) | 2024-08-23 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 해외주식 틱/분 차트 API  input 전문이 변경되어 이용에 참고 부탁드리겠습니다. 1.내용 Input 필드 2개 추가:… | 원문 대조 대상 (출처: [notice] 해외주식 틱/분차트 API I/O 변경안내 (24.8. 23)(2024-08-23)) |
| [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동) | 2024-08-21 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 금일  시스템 버그패치 관련하여 일시적으로 실시간 (웹소켓) 시세 및 체결호출이 원활하지 않을 수 있으니  이용에 참고 부탁… | 원문 대조 대상 (출처: [notice] [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동)(2024-08-21)) |
| [시스템 작업 공지] 연속키 조회 관련 패치 적용안내 (24.8. 14) | 2024-08-06 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. Open API 연속데이터 조회시 사용되는 연속키 관련하여 수정 작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정… | 원문 대조 대상 (출처: [notice] [시스템 작업 공지] 연속키 조회 관련 패치 적용안내 (24.8. 14)(2024-08-06)) |
| Open API 호출 유량 안내 (Rest API, Websocket) - 2024.07.24 기준 | 2024-07-24 | DB금융투자를 이용해 주시는 고객님께 감사드립니다. Open API 사용에 있어,  RestAPI 및 Websocket 호출 가능 유량을  안내드립니다. Rest API - 앱(계좌)별 유량제어 :… | 원문 대조 대상 (출처: [notice] Open API 호출 유량 안내 (Rest API, Websocket) - 2024.07.24 기준(2024-07-24)) |
| [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동) | 2024-07-23 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 금일  시스템 버그패치 관련하여 일시적으로 실시간 (웹소켓) 시세 및 체결호출이 원활하지 않을 수 있으니  이용에 참고 부탁… | 원문 대조 대상 (출처: [notice] [긴급] 웹소켓 패치로 인한 순단 발생 안내 (서버 재기동)(2024-07-23)) |
| 웹소켓 유량제어 정책 변경 및 신규 API 추가안내(24.7.24) | 2024-07-18 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 웹소켓 실시간 종목 등록 관련 유량제어 정책 변경 및, 신규 API 추가 작업이 예정되어 공지 드립니다. 고객님께 보다 편리… | 원문 대조 대상 (출처: [notice] 웹소켓 유량제어 정책 변경 및 신규 API 추가안내(24.7.24)(2024-07-18)) |
| [시스템점검] 서비스 이용 일시중단 안내 (24.7.10) | 2024-07-08 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 금주 수요일 시스템 안정성 개선 패치가 예정되어 있어, 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스… | 원문 대조 대상 (출처: [notice] [시스템점검] 서비스 이용 일시중단 안내 (24.7.10)(2024-07-08)) |
| [긴급] 시스템 버그 패치로 인한 순단 발생 안내 | 2024-06-27 | 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 금일  시스템 버그패치 관련하여 일시적으로 API호출이 원활하지 않을 수 있으니  이용에 참고 부탁드리겠습니다. 1.내용: … | 원문 대조 대상 (출처: [notice] [긴급] 시스템 버그 패치로 인한 순단 발생 안내(2024-06-27)) |
| [공지] 공모주 상장[24.6.18]에 따른 일시 유량제어 안내 | 2024-06-11 | DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 유량이 제어될 예정이오니, 이용에 참고 부탁 드립니다. 공모주 상장일시: 2024년 6월 1… | 원문 대조 대상 (출처: [notice] [공지] 공모주 상장[24.6.18]에 따른 일시 유량제어 안내(2024-06-11)) |
| Open API 호출 유량 안내 (Rest API, Websocket) - 2024.06.11 기준 | 2024-06-11 | DB금융투자를 이용해 주시는 고객님께 감사드립니다. Open API 사용에 있어,  RestAPI 및 Websocket 호출 가능 유량을  안내드립니다. Rest API - 앱(계좌)별 유량제어 :… | 원문 대조 대상 (출처: [notice] Open API 호출 유량 안내 (Rest API, Websocket) - 2024.06.11 기준(2024-06-11)) |
| [시스템점검] 서비스 이용 일시중단 안내 (24.6.1) | 2024-05-30 | 전산시스템 안정화를 위한 점검 안내(6/1) 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스템 점검을 … | 원문 대조 대상 (출처: [notice] [시스템점검] 서비스 이용 일시중단 안내 (24.6.1)(2024-05-30)) |
| DB금융투자 Open API 서비스 오픈 (24.05.03) | 2024-05-02 | DB금융투자를 이용해 주시는 고객님께 감사드립니다. 당사는 2024년 5월 3일 "Open API" 서비스를 정식 오픈합니다. DB금융투자 Open API 서비스는 당사의 트레이딩 관련 서비스들을 … | 원문 대조 대상 (출처: [notice] DB금융투자 Open API 서비스 오픈 (24.05.03)(2024-05-02)) |

#### 주요 공지사항 발췌

- **[공지] 한국거래소(KRX) 애프터마켓 개설 및 넥스트레이드(NXT) 제도 변경 안내 (26.9.14)**: 항상 저희 DB증권을 이용하여 주시는 고객님께 진심으로 감사드립니다. 2026년 9월 14일 시행되는 한국거래소(KRX) 애프터마켓 개설과 넥스트레이드(NXT) 제도개편에 따른 주요 변경사항을 안내합니다. □시행일 : 2026년 9월 14일(월) □ KRX 애프터마켓 개설 애프터마켓 개설 기존 시간외단일가 시장(16:00… (출처: [notice] [공지] 한국거래소(KRX) 애프터마켓 개설 및 넥스트레이드(NXT) 제도 변경 안내 (26.9.14)(2026-09-10))
- **[공지][중요] 공모주 상장[26.8.25]에 따른 일시 유량제어 안내**: 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 OpenAPI 서비스의 호출유량이 제어될 예정이오니, 이용에 참고 부탁 드립니다. 공모주 상장일시: 2026년 8월 25일 (화) 08:00 ~ 8월 25일(화) 14:00 (총 6시간) 10:14 (… (출처: [notice] [공지][중요] 공모주 상장[26.8.25]에 따른 일시 유량제어 안내(2026-08-12))
- **옵션전광판조회 API 유량제어 정책 변경 안내 (26.5.15)**: 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 옵션전광판 API 유량제어 정책 변경 작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 원활하지 않을 수 있으니 이용에 참고하시기  바랍니다 1. … (출처: [notice] 옵션전광판조회 API 유량제어 정책 변경 안내 (26.5.15)(2026-05-15))
- **Open API 호출 유량 안내 (Rest API, Websocket) - 2025.3.9 기준**: DB증권을 이용해 주시는 고객님께 감사드립니다. Open API 사용에 있어  RestAPI 및 Websocket 호출 가능 유량을  안내드립니다. Rest API - 앱(계좌)별 유량제어 : 20 TPS (1초당 20건) - API 별 유량제어 : 각 API 별 확인 필요 (ex. 주식종합주문 10TPS,  주식 잔고조… (출처: [notice] Open API 호출 유량 안내 (Rest API, Websocket) - 2025.3.9 기준(2025-10-23))
- **Open API 호출 유량 안내 (Rest API, Websocket) - 2025.09.3 기준**: DB증권을 이용해 주시는 고객님께 감사드립니다. Open API 사용에 있어  RestAPI 및 Websocket 호출 가능 유량을  안내드립니다. Rest API - 앱(계좌)별 유량제어 : 10 TPS (1초당 10건) - API 별 유량제어 : 각 API 별 확인 필요 (ex. 주식종합주문 10TPS,  주식 잔고조… (출처: [notice] Open API 호출 유량 안내 (Rest API, Websocket) - 2025.09.3 기준(2025-09-03))
- **[공지] 웹소켓 종목 유량제어 확대 및 주식종목조회 API 구분자 추가 요청의 건**: 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 웹소켓 종목유량제어 확대 및 주식종목조회 API  관련 수정작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 원활하지 않을 수 있으니 이용에 참고하… (출처: [notice] [공지] 웹소켓 종목 유량제어 확대 및 주식종목조회 API 구분자 추가 요청의 건(2025-09-02))
- **[중요] NXT거래소 도입에 따른 OpenAPI 변경 안내 (25.9.1)**: 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 9/1(월) 대체거래소(NXT 거래소) 도입에 따라 당사 OpenAPI서비스에 변경점이 있어 공지 드립니다. 기존 고객님들께서는 반드시 변경사항을 확인하시고 코드 및 프로그램을 수정 후 사용해 주시기 바랍니다. □ 주요변경사항 - NXT거래소 도입에 따… (출처: [notice] [중요] NXT거래소 도입에 따른 OpenAPI 변경 안내 (25.9.1)(2025-08-27))
- **[공지] 웹소켓 세션 초기화 API I/O 변경 및 차트 API 유량제어 확대  - 반영일시 수정**: 항상 DB증권 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 웹소켓 초기화 API I/O 변경 및 차트 API 유량제어 확대  작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 원활하지 않을 수 있으니 이용에 … (출처: [notice] [공지] 웹소켓 세션 초기화 API I/O 변경 및 차트 API 유량제어 확대  - 반영일시 수정(2025-08-18))
- **[공지] 공모주 상장[25.7.22]에 따른 일시 유량제어 안내**: [공지] 공모주 상장[25.7.22]에 따른 일시 유량제어 안내 DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 유량이 제어될 예정이오니, 이용에 참고 부탁 드립니다. 공모주 상장일시: 2025년 7월 22일 (화) 08:00 ~ 7월 22일(화) 14:00 (총 … (출처: [notice] [공지] 공모주 상장[25.7.22]에 따른 일시 유량제어 안내(2025-07-10))
- **차트조회 API 수정사항 안내 (25.6.4)**: 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 차트조회 API  관련 수정작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 원활하지 않을 수 있으니 이용에 참고하시기  바랍니다 1. 반영일시 :… (출처: [notice] 차트조회 API 수정사항 안내 (25.6.4)(2025-05-29))
- **[공지] 공모주 상장[25.1.24]에 따른 일시 유량제어 안내**: DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 유량이 제어될 예정이오니, 이용에 참고 부탁 드립니다. 공모주 상장일시: 2025년 1월 23일 (목) 16:00 ~ 1월 24일  14:00(금) (총 22시간) 1월24일 10:30 (조기원복완료) (공모주 부하에… (출처: [notice] [공지] 공모주 상장[25.1.24]에 따른 일시 유량제어 안내(2025-01-13))
- **차트조회 API 수정사항 안내 (24.12.18)**: 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 차트조회 API  관련 수정작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 원활하지 않을 수 있으니 이용에 참고하시기  바랍니다 1. 반영일시… (출처: [notice] 차트조회 API 수정사항 안내 (24.12.18)(2024-12-16))
- **[긴급공지] 금융시장상황 급변 예상에 따른 일시 유량제어 안내 [24.12.04]**: DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 전일 발생한 상황으로 인한 시장상황 급변 및 거래량  폭증이 예상되어, 아래와 같이 일시적으로 유량이 제어될 예정이오니 이용에 참고 부탁 드립니다. 유량제어 적용일시:  2024년 12월 04일 (수) 07:30 ~ 09:30 유량제어 내용: 앱별 유량제어 초당 7TP… (출처: [notice] [긴급공지] 금융시장상황 급변 예상에 따른 일시 유량제어 안내 [24.12.04](2024-12-04))
- **[공지] 공모주 상장[24.11.28]에 따른 일시 유량제어 안내**: DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 유량이 제어될 예정이오니, 이용에 참고 부탁 드립니다. 공모주 상장일시:  2024년 11월 27일 (수) 16:00 ~ 11월 28일  14:00(목) (총 22시간) 11월28일 10:00(목) (총 18시간) 조… (출처: [notice] [공지] 공모주 상장[24.11.28]에 따른 일시 유량제어 안내(2024-11-18))
- **멀티 현재가조회 API 추가 예정 및 현재가조회 API 유량제어 정책 변경 안내 (24.10.8)**: 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 멀티 현재가조회 API 추가  및 현재가 조회 API 유량제어 정책 변경 작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 원활하지 않을 수 있… (출처: [notice] 멀티 현재가조회 API 추가 예정 및 현재가조회 API 유량제어 정책 변경 안내 (24.10.8)(2024-09-25))
- **Open API 호출 유량 안내 (Rest API, Websocket) - 2024.07.24 기준**: DB금융투자를 이용해 주시는 고객님께 감사드립니다. Open API 사용에 있어,  RestAPI 및 Websocket 호출 가능 유량을  안내드립니다. Rest API - 앱(계좌)별 유량제어 : 10 TPS (1초당 10건) - API 별 유량제어 : 각 API 별 확인 필요 (ex. 주식종합주문 10TPS,  주식 … (출처: [notice] Open API 호출 유량 안내 (Rest API, Websocket) - 2024.07.24 기준(2024-07-24))
- **웹소켓 유량제어 정책 변경 및 신규 API 추가안내(24.7.24)**: 항상 DB금융투자를 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 웹소켓 실시간 종목 등록 관련 유량제어 정책 변경 및, 신규 API 추가 작업이 예정되어 공지 드립니다. 고객님께 보다 편리하고 안정적인 서비스 제공을 위해 아래와 같이 시스템 점검을 실시할 예정입니다. 이로 인해 일부 서비스가 원활하지 않을 수 있… (출처: [notice] 웹소켓 유량제어 정책 변경 및 신규 API 추가안내(24.7.24)(2024-07-18))
- **[공지] 공모주 상장[24.6.18]에 따른 일시 유량제어 안내**: DB금융투자를 이용해 주시는 고객님들께 감사드립니다. 당사 공모주 상장일정에 따라 아래와 같이 일시적으로 유량이 제어될 예정이오니, 이용에 참고 부탁 드립니다. 공모주 상장일시: 2024년 6월 17일 (월) 16:00 ~ 6월 18일  14:00(화) (총 22시간) 유량제어 내용: 앱별 유량제어 초당 1TPS 로 제한… (출처: [notice] [공지] 공모주 상장[24.6.18]에 따른 일시 유량제어 안내(2024-06-11))
- **Open API 호출 유량 안내 (Rest API, Websocket) - 2024.06.11 기준**: DB금융투자를 이용해 주시는 고객님께 감사드립니다. Open API 사용에 있어,  RestAPI 및 Websocket 호출 가능 유량을  안내드립니다. Rest API - 앱(계좌)별 유량제어 : 10 TPS (1초당 10건) - API 별 유량제어 : 각 API 별 확인 필요 (ex. 주식종합주문 10TPS,  주식 … (출처: [notice] Open API 호출 유량 안내 (Rest API, Websocket) - 2024.06.11 기준(2024-06-11))

### 6.3. FAQ 전체

| 질문(제목) | 답 요지 | 게시일·출처 |
|---|---|---|
| OpenAPI 모의투자 앱 신청방법 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 당사 OpenAPI 서비스의 모의투자 신청방법에 대한 문의가 많아 해당 내용 안내드립니다. OpenAPI 모의투자 서비스 신청을… | 2026-08-05 (출처: [faq] OpenAPI 모의투자 앱 신청방법(2026-08-05)) |
| Open API 메세지 & 오류코드 안내 (26.6.15) | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 당사 Open API의 사용중 주로 발생하는 메세지코드에 대해 공유 드립니다. 첨부된 메세지코드 엑셀파일을 활용하시면 더욱 편하… | 2026-06-15 (출처: [faq] Open API 메세지 & 오류코드 안내 (26.6.15)(2026-06-15)) |
| OpenAPI 신청가능 계좌구분 안내 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 당사 Open API 서비스를 사용 가능한 계좌 종류에 대해 공지 드립니다. 신청가능계좌구분: 1. 종합매매 2. 국내선물옵션 … | 2026-02-06 (출처: [faq] OpenAPI 신청가능 계좌구분 안내(2026-02-06)) |
| Open API 시세 정보 이용안내 | 항상 DB증권을 이용해 주시는 고객 여러분께 진심으로 감사 드립니다. 당사 Open API의 시세정보에 대해 제휴기관(법인) 이용에 대한 이슈가 있어 안내드립니다. Open API의 시세정보 이용시… | 2025-04-29 (출처: [faq] Open API 시세 정보 이용안내(2025-04-29)) |
| Open API 사용 수수료 안내 | DB금융투자를 이용해 주시는 고객님께 감사드립니다. Open API 수수료 관련 문의가 많아 해당 내용 전달 드립니다. 당사 Open API 수수료는 온라인 수수료로 적용이 되어지고 있습니다. (현… | 2024-08-08 (출처: [faq] Open API 사용 수수료 안내(2024-08-08)) |
| Open API 사용중 SSL 관련 에러 발생시 | Rest API 및 Websocket사용중 아래와  같은 에러가 발생 시 적용가능한 해결방안에 대해 전달 드립니다. ※ 에러 메세지 1. ssl.SSLCertVerificationError SSL … | 2024-08-08 (출처: [faq] Open API 사용중 SSL 관련 에러 발생시(2024-08-08)) |
| Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준 | DB증권을 이용해 주시는 고객님께 감사드립니다. Open API 사용에 있어  RestAPI 및 Websocket 호출 가능 유량을  안내드립니다. Rest API - 앱(계좌)별 유량제어 : 2 … | 2024-08-08 (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08)) |
| Insomnia 를 활용한 Open API 호출방법 | Rest API 테스팅 툴인 Insomnia 를 활용해 당사 Open API를 호출하는 예제를 업로드 드립니다. 아래에 첨부된 첨부파일을 활용해 당사가 제공하는 Open API를 호출 해 보실 수 … | 2024-05-17 (출처: [faq] Insomnia 를 활용한 Open API 호출방법(2024-05-17)) |

### 6.4. 자료실 전체 목록 및 첨부 자료 분석

`all_posts.json`에는 자료실 키가 없어 공개 자료실 목록과 각 게시글 본문을 별도로 수집했다. 아래 표는 공개 목록 전수다. (출처: `attachments/dbsec/dataroom-posts-20260924.json`; `attachments/dbsec/dataroom-posts-full-20260924.json`)

| 자료실 제목 | 게시일 | 확보 첨부·출처 |
|---|---|---|
| [EXCEL] 인증과 주식일봉차트 조회 | 2025-01-06 | `인증_주식일봉차트.zip` (출처: `attachments/dbsec/dataroom-posts-20260924.json`; `attachments/dbsec/인증_주식일봉차트.zip`) |
| [파이썬] TradingView 와 주문 연동 | 2025-01-03 | `db-trading-bot 소스 및 가이드.zip` (출처: `attachments/dbsec/dataroom-posts-20260924.json`; `attachments/dbsec/db-trading-bot 소스 및 가이드.zip` — 2026-10-13 부터 명세 저장소 mytradingdesk-broker-apis 에만 보관) |
| [LINUX-C] 인증과 선물현재가 조회 | 2025-01-02 | `인증_선물현재가조회.zip` (출처: `attachments/dbsec/dataroom-posts-20260924.json`; `attachments/dbsec/인증_선물현재가조회.zip`) |
| [EXCEL] 인증과 주식현재가 조회 | 2025-01-02 | `인증_주식현재가.zip` (출처: `attachments/dbsec/dataroom-posts-20260924.json`; `attachments/dbsec/인증_주식현재가.zip`) |

#### 첨부 1: DB-TRADING-BOT (`work4/bot`)

- 압축본에는 `exchange/stock/db.py`, `exchange/utility/ws.py`, `main.py` 및 설치 가이드가 있다. 인증·웹소켓·주문 코드는 예제 소스에 있으나 실행 동작과 유량 제어 적합성은 미확인이다. (출처: `db-trading-bot-v1.zip` 내부 `exchange/stock/db.py`, `exchange/utility/ws.py`, `main.py`; `db-trading-bot 서버 설치 및 구성 가이드.docx` `word/document.xml`)
- 설치 가이드에는 Ubuntu·CentOS별 패키지 절차가 있다. 이 문서는 설치를 실행하거나 권장하지 않는다. (출처: `db-trading-bot 서버 설치 및 구성 가이드.docx` `word/document.xml`)

#### 첨부 2: 주식일봉차트 (`work4/chart/인증_주식일봉차트.xlsm`)

- 차트 VBA 예제가 포함된다. 현행 인증 도메인과 일치 여부는 미확인이다. (출처: `인증_주식일봉차트.xlsm` `xl/vbaProject.bin`)

#### 첨부 3: 주식현재가 (`work4/price/인증_주식현재가.xlsm`)

- 현재가 VBA 예제가 포함된다. 현행 인증 도메인과 일치 여부는 미확인이다. (출처: `인증_주식현재가.xlsm` `xl/vbaProject.bin`)

#### 첨부 4: 선물현재가조회 (`work4/futures/quote_price.c`)

- C 예제는 `libcurl`과 `Authorization: Bearer` 헤더를 사용하고 `WriteMemoryCallback`으로 응답을 받는다. 예제 소스의 TLS 검증 옵션은 비활성으로 설정되어 있어 현행 보안 구현의 근거로 삼을 수 없다. (출처: `quote_price.c` 소스 `CURLOPT_SSL_VERIFYPEER`, `CURLOPT_SSL_VERIFYHOST`, `CURLOPT_WRITEFUNCTION`)

### 6.5. 포털 메뉴 다운로드 탐색 결과

| 메뉴 | 확인 URL | 결과·출처 |
|---|---|---|
| API 가이드 | https://openapi.dbsec.co.kr/apiservice | 추가 정적 다운로드 파일: 미확인 (출처: `https://openapi.dbsec.co.kr/apiservice` HTML 스냅샷은 `work4` 참조) |
| 테스트베드 | https://openapi.dbsec.co.kr/testbed-intro | 추가 정적 다운로드 파일: 미확인 (출처: `https://openapi.dbsec.co.kr/testbed-intro` HTML 스냅샷은 `work4` 참조) |
| 개발자 콘솔 | https://openapi.dbsec.co.kr/testbed-console | 추가 정적 다운로드 파일: 미확인 (출처: `https://openapi.dbsec.co.kr/testbed-console` HTML 스냅샷은 `work4` 참조) |
| 샘플코드 | https://openapi.dbsec.co.kr/testbed-sample | 추가 정적 다운로드 파일: 미확인 (출처: `https://openapi.dbsec.co.kr/testbed-sample` HTML 스냅샷은 `work4` 참조) |
| 자료실 | https://openapi.dbsec.co.kr/community-dataroom | 추가 정적 다운로드 파일: 미확인 (출처: `https://openapi.dbsec.co.kr/community-dataroom` HTML 스냅샷은 `work4` 참조) |
| MCP | https://openapi.dbsec.co.kr/aiservice-intro | 추가 정적 다운로드 파일: 미확인 (출처: `https://openapi.dbsec.co.kr/aiservice-intro` HTML 스냅샷은 `work4` 참조) |
| AI 코딩 어시스턴트 | https://openapi.dbsec.co.kr/aiservice-guide | 추가 정적 다운로드 파일: 미확인 (출처: `https://openapi.dbsec.co.kr/aiservice-guide` HTML 스냅샷은 `work4` 참조) |

<a id="section-7"></a>

## 7. 기존 4개사와의 차이·우리 적용 판단·미확인 목록

### 7.1. 기존 5개사 기능 및 정책 비교표

다른 4개사의 표기는 각 유지 정본의 해당 절을 재대조 대상으로 가리킨다. 이 표는 DB증권의 미배선 상태에서 구현 가능성을 보증하지 않는다. (출처: `docs/broker-apis/README.md`의 브로커 정본 인덱스)

| 비교 축 | DB증권 공개 원문 | 기존 4개사 문서 대조 |
|---|---|---|
| 인증 | OAuth 접근토큰 발급과 폐기 API가 있다. (출처: 접근토큰 발급(/oauth2/token); 접근토큰 폐기(/oauth2/revoke)) | LS·KIS·키움·토스의 인증 절 참조. (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md` §3; `kis-open-trading-api-original-structure-and-functional-spec-ko.md` §4; `kiwoom-rest-api-structure-and-functional-spec-ko.md` §4; `toss-open-api-structure-and-functional-spec-ko.md` §3) |
| 앱 유량 | FAQ 본문은 REST 앱(계좌)별 20 TPS와 토큰 발급 분당 1건을 적는다. (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08)) | 각사 한도는 같은 단위가 아니므로 각 문서의 한도 절을 따로 확인해야 한다. (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md` §7; `toss-open-api-structure-and-functional-spec-ko.md` §4) |
| WebSocket | FAQ 본문은 계좌별 2세션·세션당 50종목·연결 6 TPM을 적는다. (출처: [faq] Open API 호출 유량 안내 (Rest API, Websocket) - 2026.9.14 기준(2024-08-08)) | 각사 구독 한도와 등록 단위는 원본별 별도 확인 대상이다. (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md` §11; `kis-open-trading-api-original-structure-and-functional-spec-ko.md` §4) |
| 거래소 구분 | 차트 요청에 J·NJ·UJ 시장코드가 기재된다. (출처: 일차트조회(/api/v1/quote/kr-chart/day)) | 각사의 KRX·NXT·SOR 계약은 정본별로 다르다. (출처: `4-broker-detailed-comparison-ko.md` 거래소 비교) |
| 애프터마켓 | 포털이 KRX 애프터마켓·NXT 제도 변경을 공지한다. 주문·시세의 모든 조합 적용은 미확인이다. (출처: [notice] [공지] 한국거래소(KRX) 애프터마켓 개설 및 넥스트레이드(NXT) 제도 변경 안내 (26.9.14)(2026-09-10)) | 다른 4개사의 9월 변경은 재대조 문서 참조. (출처: `broker-api-changes-20260919-ko.md`) |
| 체결 통보 | 실시간 주식주문체결 API가 목록에 있다. (출처: [실시간]주식주문체결 조회(/pub/IS1)) | 구현 소비 방식은 각사 정본의 실시간 절 참조. (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md`; `kis-open-trading-api-original-structure-and-functional-spec-ko.md`) |
| 차트 | 일차트에 시작·종료일, 분차트에 `dataCnt` 요청 필드가 있다. 1회 실제 반환 상한은 미확인이다. (출처: 일차트조회(/api/v1/quote/kr-chart/day); 분차트조회(/api/v1/quote/kr-chart/min)) | 각사 차트 페이지 방식은 원본별 확인 대상이다. (출처: `4-broker-detailed-comparison-ko.md` 차트 비교) |
| 모의투자 | FAQ는 국내주식·해외주식·국내선물옵션 지원을 적고 해외선물옵션은 제외한다. (출처: [faq] OpenAPI 모의투자 앱 신청방법(2026-08-05)) | 각사 모의 환경은 각 정본의 환경 절 참조. (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md` §3; `kis-open-trading-api-original-structure-and-functional-spec-ko.md` §4) |

#### 7.1.1. 비교 근거 위치

아래 표는 비교 결론을 다시 확인할 때 볼 원자료 위치를 가리킨다. (출처: `docs/broker-apis/README.md`의 정본 인덱스)

| 비교 축 | 증권사 | 확인 문서·원자료 |
|---|---|---|
| 인증 | LS증권 | `ls-sec-openapi-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md`) |
| 인증 | KIS | `kis-open-trading-api-original-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kis-open-trading-api-original-structure-and-functional-spec-ko.md`) |
| 인증 | Kiwoom | `kiwoom-rest-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kiwoom-rest-api-structure-and-functional-spec-ko.md`) |
| 인증 | Toss | `toss-open-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `toss-open-api-structure-and-functional-spec-ko.md`) |
| 앱 유량 | LS증권 | `ls-sec-openapi-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md`) |
| 앱 유량 | KIS | `kis-open-trading-api-original-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kis-open-trading-api-original-structure-and-functional-spec-ko.md`) |
| 앱 유량 | Kiwoom | `kiwoom-rest-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kiwoom-rest-api-structure-and-functional-spec-ko.md`) |
| 앱 유량 | Toss | `toss-open-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `toss-open-api-structure-and-functional-spec-ko.md`) |
| 실시간 세션 | LS증권 | `ls-sec-openapi-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md`) |
| 실시간 세션 | KIS | `kis-open-trading-api-original-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kis-open-trading-api-original-structure-and-functional-spec-ko.md`) |
| 실시간 세션 | Kiwoom | `kiwoom-rest-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kiwoom-rest-api-structure-and-functional-spec-ko.md`) |
| 실시간 세션 | Toss | `toss-open-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `toss-open-api-structure-and-functional-spec-ko.md`) |
| 거래소 구분 | LS증권 | `ls-sec-openapi-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md`) |
| 거래소 구분 | KIS | `kis-open-trading-api-original-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kis-open-trading-api-original-structure-and-functional-spec-ko.md`) |
| 거래소 구분 | Kiwoom | `kiwoom-rest-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kiwoom-rest-api-structure-and-functional-spec-ko.md`) |
| 거래소 구분 | Toss | `toss-open-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `toss-open-api-structure-and-functional-spec-ko.md`) |
| 애프터마켓 | LS증권 | `ls-sec-openapi-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md`) |
| 애프터마켓 | KIS | `kis-open-trading-api-original-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kis-open-trading-api-original-structure-and-functional-spec-ko.md`) |
| 애프터마켓 | Kiwoom | `kiwoom-rest-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kiwoom-rest-api-structure-and-functional-spec-ko.md`) |
| 애프터마켓 | Toss | `toss-open-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `toss-open-api-structure-and-functional-spec-ko.md`) |
| 체결 통보 | LS증권 | `ls-sec-openapi-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md`) |
| 체결 통보 | KIS | `kis-open-trading-api-original-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kis-open-trading-api-original-structure-and-functional-spec-ko.md`) |
| 체결 통보 | Kiwoom | `kiwoom-rest-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kiwoom-rest-api-structure-and-functional-spec-ko.md`) |
| 체결 통보 | Toss | `toss-open-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `toss-open-api-structure-and-functional-spec-ko.md`) |
| 차트 | LS증권 | `ls-sec-openapi-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md`) |
| 차트 | KIS | `kis-open-trading-api-original-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kis-open-trading-api-original-structure-and-functional-spec-ko.md`) |
| 차트 | Kiwoom | `kiwoom-rest-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kiwoom-rest-api-structure-and-functional-spec-ko.md`) |
| 차트 | Toss | `toss-open-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `toss-open-api-structure-and-functional-spec-ko.md`) |
| 모의투자 | LS증권 | `ls-sec-openapi-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `ls-sec-openapi-structure-and-functional-spec-ko.md`) |
| 모의투자 | KIS | `kis-open-trading-api-original-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kis-open-trading-api-original-structure-and-functional-spec-ko.md`) |
| 모의투자 | Kiwoom | `kiwoom-rest-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `kiwoom-rest-api-structure-and-functional-spec-ko.md`) |
| 모의투자 | Toss | `toss-open-api-structure-and-functional-spec-ko.md`의 해당 기능 절 (출처: `toss-open-api-structure-and-functional-spec-ko.md`) |

### 7.2. 우리 시스템 적용 판단 시 매핑 및 걸림돌

아래는 API 표면에 대한 후보 매핑이다. 어댑터 배선·주문 동작·계정별 이용 가능성은 미확인이다. (출처: `dbsec-openapi-tr-field-spec.json` API 목록)

| 기능 | DB증권 후보 API | 적용 상태·출처 |
|---|---|---|
| 국내 주문 | `주식종합주문` | 미배선·실주문 미검증 (출처: 주식종합주문(/api/v1/trading/kr-stock/order)) |
| 해외 주문 | `해외주식 주문` | 미배선·실주문 미검증 (출처: 해외주식 주문(/api/v1/trading/overseas-stock/order)) |
| 국내 잔고 | `주식잔고조회` | 미배선 (출처: 주식잔고조회(/api/v1/trading/kr-stock/inquiry/balance)) |
| 해외 잔고 | `해외주식 잔고/증거금 조회` | 미배선 (출처: 해외주식 잔고/증거금 조회(/api/v1/trading/overseas-stock/inquiry/balance-margin)) |
| 국내 체결 대조 | `체결/미체결조회` | 미배선 (출처: 체결/미체결조회(/api/v1/trading/kr-stock/inquiry/transaction-history)) |
| 해외 체결 대조 | `해외주식 체결내역조회` | 미배선 (출처: 해외주식 체결내역조회(/api/v1/trading/overseas-stock/inquiry/transaction-history)) |
| 국내 예수금 | `계좌예수금조회` | 미배선 (출처: 계좌예수금조회(/api/v1/trading/kr-stock/inquiry/acnt-deposit)) |
| 해외 예수금 | `해외주식 예수금상세` | 미배선 (출처: 해외주식 예수금상세(/api/v1/trading/overseas-stock/inquiry/deposit-detail)) |

### 7.3. 미확인 항목 및 대응 방안

| 항목 | 미확인 내용 | 확인 근거·방법 |
|---|---|---|
| SOR 주문 | 국내 주문의 계정별 SOR 지원·거절 응답 | 공개 공지와 주문 필드의 버전 대조 (출처: 주식종합주문(/api/v1/trading/kr-stock/order)) |
| 차트 백필 | 연속조회 종료 조건과 실제 최대 반환 범위 | 공개 API 명세·샘플 갱신 확인 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 배당락 보정 | 수정주가 필드의 배당락 적용 범위 | 공개 필드 설명·권리락 공지 확인 (출처: 일차트조회(/api/v1/quote/kr-chart/day)) |
| 해외 세션 | 서머타임·미체결 주문 이월의 운영 규칙 | 공개 주문 설명·공지 확인 (출처: 해외주식 주문(/api/v1/trading/overseas-stock/order)) |
| 오류 코드 | 전역 오류 코드 전수표 | 공개 FAQ의 첨부 원본 확보 (출처: [faq] Open API 메세지 & 오류코드 안내 (26.6.15)(2026-06-15)) |
