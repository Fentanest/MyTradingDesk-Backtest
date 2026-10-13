# Kiwoom REST API 구조도 및 상세 기능서

동결 영문판: [Kiwoom REST API Structure And Functional Spec](./kiwoom-rest-api-structure-and-functional-spec.md) (2026-06-04 동결; 현행 정본은 이 문서)

> **현행 명세 기준 (2026-09-24 수집본):** [`getApiInfoListAjax-20260924.json`](./attachments/kiwoom/getApiInfoListAjax-20260924.json), SHA-256 `f9abfed50b82dfd9a04091bda1a434378644c848c6200205fa291fd2eac010a0`. 비교 기준은 [2026-09-19 수집본](./attachments/kiwoom/getApiInfoListAjax.json), SHA-256 `5ea01be3d8848dd54e16a4b6d614b0d99f608e171d98bc0246c7485f03061e73`. 두 사본 모두 API ID 345개이며 아래 날짜별 기록 중 9/24 변경은 이 사본을 우선한다.

> **라이브 포털 재검증 (2026-06-30, Claude):** `https://openapi.kiwoom.com/guide/apiguide` 를 headless Chrome 로 렌더해 카탈로그 구조 확인 — OAuth(접근토큰발급 au10001/폐기), 국내주식(계좌·신용주문·시세·**주문**·차트·조건검색·종목정보…), ELW/ETF 본 문서와 일치. 운영 `https://api.kiwoom.com`, 모의 `https://mockapi.kiwoom.com`(**KRX만 지원** — 모의는 NXT 불가). 포털이 **API 명세서 엑셀/PDF 다운로드** 제공(= 1차 권위 소스). 주문(kt10000/kt10001) `dmst_stex_tp ∈ {KRX, NXT, SOR}` 재확인. **`trde_tp` 정확 코드표 추출 완료**(리포 동봉 [`./kiwoom-rest-api.xlsx`](./kiwoom-rest-api.xlsx)에서, §5.3 표 참조): 0 보통·3 시장가·61 장전시간외·81 장후시간외·62 시간외단일가·28 스톱지정가(+cond_uv)·IOC/FOK/중간가. → 세션 라우팅 키움분 구현 가능. **키움 실계좌 — 코드는 확정됐으나 live 주문 테스트는 여전히 금지**([[order-session-routing]]).

> **라이브 포털 재검증 (2026-08-10 포털 라이브 검증, Claude):** 공식 포털 라이브 대조 결과 **`미국주식` 카테고리 신설 확인** — 주문(`ust20000`~`ust20003` + `ust31490`, `POST /api/us/ordr`)·계좌·시세·차트·실시간시세·환전 등 완비(→ §9 신설). 리포 동봉 xlsx(2026-06-30 추출본)에는 미국주식 API가 전무하므로 **로컬 원본 워크북이 낡음** — 포털 엑셀/PDF 명세서 재다운로드 필요. 미국주식 주문 4종 모두 **세션(주간거래/프리/애프터) 지정 파라미터 없음** → API 세션 커버리지 미문서화(§9.3). 국내 주문 kt10000/kt10001 `dmst_stex_tp ∈ {KRX, NXT, SOR}` 및 모의(`mockapi.kiwoom.com`) **KRX만 지원**은 라이브 명세에서 재검증 완료(§5.3).

> **명세 재대조 (2026-08-31, Gemini 조사·Claude 검증):** 미국주식 135개 표면은 변경 없음. 로컬 워크북의 기존 ka01300/ka01301 시트에는 필드 추가·삭제 없이 `api-id` 설명의 길이만 7자리→8자리로, ka01300 `nofi`와 ka01301 `nofj`의 Type만 `LIST`→`List<Map>`으로 정정했다. 실계좌 API 호출은 수행하지 않았다.

## 범위

이 문서는 로컬 소스 묶음과 키움 공식 라이브 가이드 페이지를 함께 점검한 결과를 기준으로 작성했습니다.

| 출처 | 역할 |
| --- | --- |
| [`./kiwoom-rest-api.xlsx`](./kiwoom-rest-api.xlsx) | 시트 단위의 공식 명세 원본(리포 동봉, 210시트; 도커 빌드에서는 `.dockerignore` 화이트리스트로 제외) |
| `../kiwoom/kiwoom-rest-api` | 표면을 `KiwoomAPI`로 노출하는 Python 래퍼 |
| `../kiwoom/KiwoomRestApi.Net` | 강타입 enum, DI 지원, 기간 조회 헬퍼를 가진 .NET 래퍼 |
| `https://openapi.kiwoom.com/guide/apiguide?dummyVal=0` | 공식 라이브 가이드 셸, 명세 다운로드 진입점, TR 메타데이터 로더 |
| `https://openapi.kiwoom.com/intro/serviceInfo` | 공식 온보딩 및 서비스 신청 안내 |
| `https://openapi.kiwoom.com/m/guide/index?dummyVal=0` | REST/WebSocket 예제 코드를 포함한 공식 시작하기 가이드 |

이 문서의 목적은 홍보성 설명을 반복하는 것이 아니라, 워크북과 두 SDK에 공통으로 드러나는 실제 전송 모델, 리소스 버킷, API 개수, 기능 인벤토리를 구조적으로 고정해 두는 데 있습니다.

공식 웹 페이지와 Ajax 메타데이터 엔드포인트는 2026년 5월 27일(KST)에 다시 확인했으며, 이후 2026-06-30과 2026-08-10에 라이브 포털을 재검증했습니다(상단 갱신 이력 참조).

> **라이브 포털 재검증 (2026-08-28 라이브 크롤링 검증, Gemini):** `/guide/getApiInfoListAjax` 및 `/errorcode/getErrorCodeListAjax` 실시간 전수 크롤링 결과, 총 API 엔트리는 **347개**(REST 316개 + WebSocket 31개)로 집계 완료. 대분류는 **OAuth 인증 2개**, **국내주식 210개**, **미국주식 135개**로 구성되며, 공식 에러 코드는 **37건**으로 최신화됨.

## 1. 빠른 요약

| 항목 | 개수 | 비고 |
| --- | ---: | --- |
| 라이브 가이드 총 API 엔트리 수 | **347** | `/guide/getApiInfoListAjax` 실시간 전수 (국내 210 + 미국 135 + OAuth 2) |
| HTTP (REST) 동작 수 | **316** | 국내주식 184+26 = 210, 미국주식 104+27 = 131 (대부분 `POST`) |
| WebSocket 동작 수 | **31** | 국내 실시간/조건검색 23종 + 미국 실시간 8종 |
| OAuth 동작 수 | 2 | `au10001` (발급), `au10002` (폐기) |
| 공식 오류코드 수 | **37** | `/errorcode/getErrorCodeListAjax` (기존 33건 + 4건 신설) |
| 대분류 카테고리 | 3 | OAuth 인증, 국내주식, 미국주식 |
| 국내주식 논리 카테고리 수 | 16 | 계좌, 종목정보, 시세, 순위, 차트, 주문, 신용, ELW, ETF, 테마, 업종, 기관/외국인, 공매도, 대차거래, 조건검색, 실시간 |
| 미국주식 논리 카테고리 수 | 7 | 계좌, 시세/현재가, 호가, 차트(틱/분/일/주/월), 순위(조회순위/관심등록), 실시간, 주문/환전 |

키움 API의 핵심 구조적 특징은 적은 수의 URL 버킷 뒤에 많은 기능을 모아 두고, 실제 어떤 기능을 수행할지는 `api-id` 헤더로 선택한다는 점입니다.

## 2. 소스 인벤토리

### 2.1 공식 워크북

- 이 로컬 집합에서 가장 권위 있는 구조 명세는 워크북입니다.
- `API 리스트` 2행이 정규 컬럼 집합을 정의합니다: `API ID`, `API 명`, `대분류`, `중분류`, `URL`
- 각 호출 가능 시트는 동일한 섹션 반복 구조를 가집니다.
  - `API 정보`
  - `기본정보`
  - `Request`
  - `Response`
  - `Request Example`
  - `Response Example`
- 마지막 시트는 호출 API가 아니라 `오류코드` 카탈로그입니다.

### 2.2 Python 래퍼

`../kiwoom/kiwoom-rest-api`는 표면을 아래처럼 나눕니다.

- `auth.py`: OAuth 토큰 발급/폐기
- `base.py`: HTTP 클라이언트, `api-id` 헤더 생성, `cont-yn` / `next-key` 연속조회, `request_all()`
- `websocket.py`: 실시간 subscribe/unsubscribe 클라이언트와 조건검색 전송 헬퍼
- `domestic/*.py`: 논리 기능 묶음별 모듈
- `rate_limiter.py`: 선택형 토큰 버킷 제한기

최상위 facade는 `KiwoomAPI`이며, `account`, `stock_info`, `market`, `chart`, `order`, `ranking`, `theme`, `condition_search`, `elw`, `etf` 같은 서브모듈을 lazy-load합니다.

### 2.3 .NET 래퍼

`../kiwoom/KiwoomRestApi.Net`는 같은 버킷 구조를 따르면서도 아래 보강 기능을 추가합니다.

- 강타입 enum 파라미터
- `CancellationToken` 지원
- `CreateAsync()` 초기화
- `PagingDelay`
- `GetDailyChartsByRangeAsync()` 같은 기간 조회 헬퍼
- DI 등록 헬퍼
- 타입화된 서비스명을 가진 전용 WebSocket 클라이언트

### 2.4 공식 웹 가이드 포털

`openapi.kiwoom.com`의 라이브 가이드는 워크북을 그대로 렌더링한 정적 페이지가 아닙니다.

- 화면에 보이는 TR 상세는 `/guide/apiGuideContents`를 통해 동적으로 로드됩니다.
- 엑셀/PDF 다운로드 버튼은 같은 백엔드 메타데이터를 이용해 `키움 REST API 문서.xlsx`, `키움 REST API 문서.pdf`를 생성합니다.
- `/guide/getApiInfoListAjax`는 `apiInfo`, `commonHeader`, `apiTrIo`를 담은 347개 메타데이터 객체를 반환합니다. (전체 미국주식 135개, 국내주식 210개, OAuth 2개 TR의 입출력 `apiTrIo` 상세 필드 스펙이 모두 공개/추가됨)
- `apiInfo`에는 `jobRealDomain`, `jobSimulateDomain`, `jobDevDomain`, `jobMethod`, `jobFormat`, `jobContentType`, `svcUri`, `svcTransTp`가 포함됩니다.
- `/errorcode/getErrorCodeListAjax`는 공식 오류코드 33건을 반환합니다.
- 라이브 가이드의 카테고리 ID도 워크북 분류와 맞물립니다: `a1`, `a2`, `01`부터 `17`까지.

## 3. 표면 구조

```mermaid
flowchart TD
    A[OAuth<br>/oauth2/token<br>/oauth2/revoke] --> B[HTTP POST 버킷]
    B --> B1[/api/dostk/acnt]
    B --> B2[/api/dostk/stkinfo]
    B --> B3[/api/dostk/mrkcond]
    B --> B4[/api/dostk/chart]
    B --> B5[/api/dostk/ordr]
    B --> B6[/api/dostk/rkinfo]
    B --> B7[/api/dostk/elw]
    B --> B8[/api/dostk/etf]
    B --> B9[/api/dostk/sect]
    B --> B10[/api/dostk/frgnistt]
    B --> B11[/api/dostk/shsa]
    B --> B12[/api/dostk/slb]
    B --> B13[/api/dostk/thme]
    B --> B14[/api/dostk/crdordr]
    A --> C[WebSocket<br>/api/dostk/websocket]
    C --> C1[실시간 19종]
    C --> C2[조건검색 4종]
```

### 3.1 워크북 기준 URL 버킷

| URL | 개수 | 의미 |
| --- | ---: | --- |
| `/oauth2/token` | 1 | OAuth 토큰 발급 |
| `/oauth2/revoke` | 1 | OAuth 토큰 폐기 |
| `/api/dostk/acnt` | 33 | 계좌, 잔고, 예수금, 실현손익, 금현물 계좌성 조회 |
| `/api/dostk/stkinfo` | 31 | 국내주식 종목정보 |
| `/api/dostk/mrkcond` | 25 | 시세 및 시장 상태 표면 |
| `/api/dostk/chart` | 21 | 주식, 업종, 금현물 차트 |
| `/api/dostk/rkinfo` | 23 | 순위 및 상위 리스트 |
| `/api/dostk/ordr` | 8 | 현금주식 및 금현물 주문 |
| `/api/dostk/crdordr` | 4 | 신용 주문 |
| `/api/dostk/elw` | 11 | ELW |
| `/api/dostk/etf` | 9 | ETF |
| `/api/dostk/sect` | 6 | 업종 |
| `/api/dostk/frgnistt` | 4 | 외국인/기관 |
| `/api/dostk/slb` | 4 | 대차거래 |
| `/api/dostk/thme` | 2 | 테마 |
| `/api/dostk/shsa` | 1 | 공매도 |
| `/api/dostk/websocket` | 23 | 실시간 19종 + 조건검색 4종 |

### 3.2 이 구조가 뜻하는 것

- 키움은 기능마다 경로가 따로 있는 모델이 아닙니다.
- 리소스 경로는 대략적인 버킷만 식별합니다.
- 실제 동작 선택자는 `api-id`입니다.
- 연속조회도 `cont-yn`, `next-key`라는 헤더 중심 모델입니다.
- 워크북 관점에서는 시세/차트 같은 읽기조차 대부분 `POST`입니다.

이 점은 URL 자체가 훨씬 더 많은 의미를 갖는 KIS와 본질적으로 다릅니다.

## 4. 인증, 환경, 공통 헤더

### 4.1 환경 분기

| 항목 | 실전 | 모의 | 개발 메타데이터 |
| --- | --- | --- | --- |
| REST 호스트 | `https://api.kiwoom.com` | `https://mockapi.kiwoom.com` | `https://apidev.kiwoom.com` |
| WebSocket 호스트 | `wss://api.kiwoom.com:10000` | `wss://mockapi.kiwoom.com:10000` | `wss://apidev.kiwoom.com:10000` |
| 범위 메모 | n/a | 워크북과 README 모두 `KRX만 지원가능` 명시 | 라이브 가이드 JSON 메타데이터에만 드러나며, 화면 설명에는 운영 정책이 별도로 적혀 있지 않음 |

### 4.2 공통 HTTP 헤더 계약

워크북은 대부분의 시트에서 같은 헤더군을 반복합니다.

| 헤더 | 의미 |
| --- | --- |
| `api-id` | `ka10001`, `kt10000` 같은 구체 동작 선택자 |
| `authorization` | `Bearer <token>` |
| `cont-yn` | 다음 호출용 연속조회 플래그 |
| `next-key` | 연속조회 커서 |

### 4.3 응답 엔벨로프

워크북과 Python 래퍼는 아래 기본 관례에서 잘 맞습니다.

- 비즈니스 성공은 `return_code = 0`
- 메시지 텍스트는 `return_msg`
- 연속조회 메타데이터는 응답 헤더에 실림
- 페이로드 필드명은 `stk_cd`, `cur_prc`, `for_exh_rt` 같은 축약형 소문자 중심

### 4.4 구현상 주의점: 시크릿 필드명 불일치

교차 대조 중 눈에 띄는 불일치가 하나 있었습니다.

| 소스 | 토큰 발급 body 필드명 |
| --- | --- |
| 워크북 `접근토큰 발급(au10001)` | `secretkey` |
| 라이브 가이드 `getApiInfoListAjax`의 `au10001` | `secretkey` |
| .NET 래퍼 `KiwoomRestApiClientOAuth.cs` | `secretkey` |
| Python 래퍼 `auth.py` | `appsecretkey` |

공식 라이브 가이드도 워크북/.NET 쪽과 같은 해석을 확인해 주므로, 이 지점에서 Python 래퍼가 예외입니다. 추후 연동 실패가 Python 경로에서만 난다면, 가장 먼저 볼 후보가 이 필드명 차이입니다.

## 5. 대표 명세 패턴

### 5.1 OAuth 토큰 발급 - `au10001`

워크북 `접근토큰 발급(au10001)` 시트 기준:

- 메서드: `POST`
- URL: `/oauth2/token`
- body: `grant_type`, `appkey`, `secretkey`
- 응답: `expires_dt`, `token_type`, `token`, `return_code`, `return_msg`

관찰 포인트:

- 워크북은 토큰 시트에도 공통 헤더 표를 재사용합니다.
- 하지만 Python 래퍼는 최초 발급 시 `Content-Type`과 JSON body만 전송합니다.
- 그리고 라이브 가이드 JSON도 토큰 시트에 공통 헤더군을 계속 노출합니다.
- 따라서 워크북의 헤더 블록은 “항상 그대로 보내야 하는 literal 집합”보다는 “전역 템플릿”로 읽는 쪽이 더 자연스럽습니다.

### 5.2 주식기본정보요청 - `ka10001`

워크북 `주식기본정보요청(ka10001)`은 단순 조회 하나도 얼마나 조밀한지 보여줍니다.

- 요청 body는 사실상 `stk_cd` 하나뿐입니다.
- 하지만 응답은 정체성, 밸류에이션, 유동성, 연중 범위, 250일 범위, 시가/고가/저가/상하한, 현재 체결 스냅샷을 함께 섞어 담습니다.

눈여겨볼 점:

- `stk_cd`는 `039490`, `039490_NX`, `039490_AL` 같은 거래소 접미형을 허용합니다.
- 응답에는 `per`, `pbr`, `roe` 같은 밸류에이션 지표와 `cur_prc`, `pred_pre`, `flu_rt`, `trde_qty` 같은 라이브 시세 필드가 함께 들어옵니다.
- 일부 밸류 지표는 외부 벤더 제공이라 실시간이 아니라는 경고도 시트에 명시됩니다.

### 5.3 주식 현금 매수주문 - `kt10000`

워크북 `주식 매수주문(kt10000)` 기준:

- URL 버킷: `/api/dostk/ordr`
- 거래소 선택자: `dmst_stex_tp`
- 종목코드: `stk_cd`
- 수량/가격: `ord_qty`, `ord_uv`
- 주문형태 선택자: `trde_tp`
- 선택형 조건가격: `cond_uv`

중요한 연동 포인트:

- `dmst_stex_tp`(국내거래소구분, **필수**)는 `KRX`, `NXT`, `SOR`를 지원합니다(거래소 라우팅 = 이 필드). **2026-08-10 포털 라이브 검증**으로 재확인 — 라이브 명세도 kt10000/kt10001 모두 `String, Required, Length 3, 'KRX,NXT,SOR'`이며 응답 Body에도 `dmst_stex_tp`(KRX, NXT, SOR)가 반환됩니다.
- `trde_tp`(매매구분, **필수**) **정확한 코드표**(리포 동봉 `kiwoom-rest-api.xlsx`의 `주식 매수주문(kt10000)` 시트, 2026-06-30 추출):

  | 코드 | 의미 | | 코드 | 의미 |
  | --- | --- | --- | --- | --- |
  | `0` | 보통(지정가) | | `28` | **스톱지정가**(브로커 잔류 스톱 — `cond_uv`와 함께) |
  | `3` | 시장가 | | `29` | 중간가 |
  | `5` | 조건부지정가 | | `30` | 중간가(IOC) |
  | `6` | 최유리지정가 | | `31` | 중간가(FOK) |
  | `7` | 최우선지정가 | | `61` | **장시작전시간외**(장전 시간외) |
  | `10` | 보통(IOC) | | `62` | **시간외단일가** |
  | `13` | 시장가(IOC) | | `81` | **장마감후시간외**(장후 시간외) |
  | `16` | 최유리(IOC) | | `20` | 보통(FOK) |
  | `23` | 시장가(FOK) | | `26` | 최유리(FOK) |

- `cond_uv`(조건단가): `trde_tp=28`(스톱지정가) 등 조건부 주문에서 조건가격. → 키움도 KIS `CNDT_PRIC`처럼 **브로커 잔류 스톱(B2)** 가능.
- **세션 라우팅 매핑**(→[[order-session-routing]]): 정규/NXT연속 = `0`(지정)/`3`(시장) + `dmst_stex_tp` KRX·NXT·SOR / 장전시간외 = `61` / 장후시간외종가 = `81` / 시간외단일가 = `62`. 모의(`mockapi.kiwoom.com`)는 **KRX만** 지원(NXT 모의 불가). **2026-08-10 포털 라이브 검증** — 라이브 명세에도 모의투자 'KRX만 지원가능'이 명기돼 있어 **SOR/NXT 모의 테스트 경로 없음**(실계좌 주문 테스트도 금지이므로 SOR 실검증 경로 부재). `dmst_stex_tp=SOR` 선택 시 `trde_tp` 조합 제약(시간외 61/81/62·IOC/FOK·중간가와의 병용 가능 여부)은 여전히 미문서화.
- 성공 응답은 의도적으로 작고, 핵심은 `ord_no`와 표준 성공 필드입니다.

### 5.4 WebSocket 호가잔량 - `0D`

워크북 `주식호가잔량(0D)`은 실시간 구조를 가장 잘 보여주는 시트 중 하나입니다.

요청 형태:

```json
{
  "trnm": "REG",
  "grp_no": "1",
  "refresh": "1",
  "data": [
    {
      "item": ["005930"],
      "type": ["0D"]
    }
  ]
}
```

핵심 특징:

- 전송 URL은 `/api/dostk/websocket`
- 등록은 `REG`, 해지는 `REMOVE`
- 실시간 수신 프레임은 `trnm = REAL`
- 실제 데이터는 `values` 아래의 필드코드 맵으로 전달됨

시트에서 중요한 페이로드 묶음:

- 10호가 매도/매수 가격
- 10호가 매도/매수 수량
- 총 매도/매수 잔량
- 예상체결가/예상체결량
- LP 수량
- KRX 전용 잔량 합계
- NXT 전용 잔량 합계
- KRX/NXT 중간가 관련 필드

즉, 이 실시간 표면은 단순 최우선 호가 수준이 아니라, 꽤 풍부한 오더북 추상화를 만들 수 있을 정도의 구조를 이미 싣고 있습니다.

### 5.5 공식 시작하기 가이드의 WebSocket 세션 흐름

공식 시작하기 페이지는 워크북만 봐서는 덜 분명한 세션 제어 층을 추가로 보여줍니다.

- 전체 샘플 URI: `wss://api.kiwoom.com:10000/api/dostk/websocket`
- 샘플 전송 라이브러리: Python `websockets`
- 연결 직후 `{"trnm":"LOGIN","token":ACCESS_TOKEN}`를 먼저 전송
- 서버가 `PING`을 보내면 같은 payload를 그대로 반사 송신
- 그 다음 `grp_no`, `refresh`, `data[].item/type`를 담은 `REG` 메시지로 실시간 등록

연동 시사점:

- 프로덕션 어댑터는 `LOGIN`, `PING`을 일반 업무 이벤트가 아니라 세션 제어 트래픽으로 취급해야 하고
- 호스트/포트만 따로 저장하는 대신 경로가 포함된 WebSocket URI 형태도 함께 보존하는 편이 안전합니다.

## 6. 기능 인벤토리

### 6.1 카테고리별 분해

| 카테고리 | 개수 | 전송방식 | 비고 |
| --- | ---: | --- | --- |
| OAuth 인증 | 2 | HTTP | 토큰 발급/폐기 |
| 계좌 | 33 | HTTP | 잔고, 예수금, 실현손익, 금현물 계좌성 조회 |
| 종목정보 | 31 | HTTP | 국내주식 핵심 조회 표면 |
| 시세 | 25 | HTTP | 시세판, 투자자 흐름, 체결강도, 시장 스냅샷 |
| 순위정보 | 23 | HTTP | 등락/거래량/외인/증권사/시간외 순위 |
| 차트 | 21 | HTTP | 주식, 업종, 금현물 |
| 실시간시세 | 19 | WebSocket | 국내 실시간 피드 |
| ELW | 11 | HTTP | ELW 시세 및 순위 |
| ETF | 9 | HTTP | ETF 시세 및 NAV 관련 |
| 주문 | 8 | HTTP | 현금주식 및 금현물 주문 |
| 업종 | 6 | HTTP | 업종 단위 시장 뷰 |
| 기관/외국인 | 4 | HTTP | 투자자 흐름 뷰 |
| 대차거래 | 4 | HTTP | 대차 추이와 내역 |
| 신용주문 | 4 | HTTP | 신용 주문 입력 |
| 조건검색 | 4 | WebSocket | 목록, 일반검색, 실시간검색, 해제 |
| 테마 | 2 | HTTP | 테마 그룹/구성종목 |
| 공매도 | 1 | HTTP | 공매도 추이 |

### 6.2 SDK 쪽에서 명시하는 표면

Python README의 테이블은 위 워크북 개수와 맞아 떨어집니다.

- `api.account`: 33
- `api.stock_info`: 31
- `api.market`: 25
- `api.chart`: 21
- `api.ranking`: 23
- `api.order`: 8
- `api.credit_order`: 4
- `api.sector`: 6
- `api.foreign_institution`: 4
- `api.short_selling`: 1
- `api.slb`: 4
- `api.theme`: 2
- `api.condition_search`: 4
- `api.elw`: 11
- `api.etf`: 9
- 실시간 타입: 19

.NET 래퍼도 `ApiEndpoint.DomesticStock.*`를 통해 같은 버킷 구조를 따르며, 아래처럼 전용 클라이언트 클래스로 쪼개 둡니다.

- `KiwoomRestApiClientDomesticStockAccount`
- `KiwoomRestApiClientDomesticStockChart`
- `KiwoomRestApiClientDomesticStockOrder`
- `KiwoomRestApiClientDomesticStockMarketCondition`
- `KiwoomRestApiClientDomesticStockWebSocket`

### 6.3 라이브 가이드 JSON이 다시 확인해 주는 점

공식 라이브 포털은 같은 구조를 기계적으로 한 번 더 검증할 수 있게 해줍니다.

- `getApiInfoListAjax`는 정확히 347개 API 엔트리를 반환하며, 워크북의 호출 가능 시트 수와 일치합니다. (미국주식 135개, 국내주식 210개, OAuth 2개에 대한 `apiTrIo`가 모두 포함됨)
- `svcTransTp` 분포는 `REST = 184`, `WEBSOCKET = 23`으로 깔끔하게 갈립니다.
- `jobMethod`는 347개 전부 `POST`입니다.
- `jobTpCode`별 개수도 워크북 분류와 정확히 맞습니다.

## 7. SDK 추상화 메모

### 7.1 Python 래퍼

장점:

- `KiwoomAPI`라는 단순 facade
- 선택형 토큰 버킷 `RateLimiter`
- `request_all()` 자동 페이지네이션
- callback 기반 websocket 클라이언트
- 스크립트에 빠르게 끼워 넣기 좋은 경량성

트레이드오프:

- 파라미터 타이핑이 상대적으로 느슨함
- 토큰 발급 필드명이 워크북/.NET과 다름
- 구현 범위가 워크북과 마찬가지로 국내주식 중심이며, 더 넓은 멀티자산 확장을 시도하지 않음

### 7.2 .NET 래퍼

장점:

- 요청 선택자 다수에 대한 강타입 enum
- 전 구간 `CancellationToken` 지원
- DI 훅과 커스텀 `HttpClient` 주입
- 차트 히스토리용 반복 페이지네이션 헬퍼
- 명시적인 `PagingDelay`

트레이드오프:

- 더 높은 수준의 추상화를 전제함
- 워크북 필드 목록뿐 아니라 wrapper 타입 체계도 함께 이해해야 함

## 8. 이 프로젝트 관점의 통합 메모

향후 Kiwoom 지원을 KIS 포팅 계열과 같은 런타임 축으로 추상화하려면 아래 포인트가 중요합니다.

- 키움은 국내주식 중심이지만 KRX만 있는 것은 아닙니다. 워크북 요청/예제에서 `NXT`, `SOR`가 이미 드러납니다. *(정정, 2026-08-10 포털 라이브 검증: 라이브 포털에는 미국주식 표면도 신설됨 — §9)*
- 동작 선택 단위는 URL이 아니라 `api-id`입니다.
- 실시간 구독은 하나의 WebSocket 엔드포인트와 공통 `REG/REMOVE` 봉투로 묶입니다.
- 조건검색은 논리 카탈로그상 같은 그룹에 있어도 일반 REST와 구조가 다릅니다.
- 금현물은 계좌, 차트, 주문, 투자자 뷰에서 일급 기능으로 다뤄집니다.
- 모의투자 범위는 실전보다 좁고, KRX 편향으로 보는 편이 안전합니다.
- 공식 포털에서 실전투자용과 모의투자용 App Key는 별도로 관리됩니다.
- App Key를 쓰기 전에 IP 등록이 필수이며, 공식 이용안내 기준 허용 IP는 최대 10개입니다.
- 계좌 등록은 IP 허용 이후 별도 단계이며, 실전 20개 + 모의 20개까지 등록 가능하다고 안내됩니다.
- App Key와 App Secret 다운로드는 공식 포털에서 1회만 가능하므로, 발급 즉시 안전한 저장소로 보관하는 절차가 필요합니다.
- 접근 토큰은 24시간 유효하며, 공식 안내도 매 24시간 재발급을 요구합니다.
- 공식 오류코드 목록은 **37개**(`/errorcode/getErrorCodeListAjax` 라이브 전수)이며, 연동상 특히 중요한 코드는 아래와 같습니다:
  - `1501`: API ID 누락
  - `1504`: 해당 URI에서 미지원 API ID
  - `1687`: 재귀 호출 발생 제한
  - `1700` / `1701` / `1702`: 초당/전체/그룹 호출량(Rate limit) 초과
  - `1901` ~ `1903`: 시장 코드 / 종목 정보 / 거래소 구분 오류
  - `8001` ~ `8005`: App Key / Secret Key / Token 유효성 검증 실패
  - `8010`: **Token 발급 IP와 요청 IP 불일치** (가장 빈번한 인프라 오류)
  - `8030` / `8031`: **실전/모의 App Key 및 Token 혼용 불일치**
  - `8040` / `8050`: 단말기 / 지정단말기 인증 실패
  - `8104`: **모의투자에서 지원하지 않는 API** (예: 모의 환경에서 미지원 TR 호출 시 발생)
  - `8200`: 법인 고객 미지원 API

| 오류코드 | 사용자오류코드 | 오류 메시지 | 연동 시 대응 |
| --- | --- | --- | --- |
| `1501` | 2 | API ID가 Null이거나 값이 없습니다 | 요청 헤더 `api-id` 누락 점검 |
| `1504` | 1 | 해당 URI에서는 지원하는 API ID가 아닙니다 | URL 버킷과 `api-id` 매핑 점검 |
| `1505` | 2 | 해당 API ID는 존재하지 않습니다 | TR 코드 오타 점검 |
| `1511` | 2 | 필수 입력 값에 값이 존재하지 않습니다 | 요청 바디 필수 파라미터 점검 |
| `1512`~`1516` | 2 | Http Header / Authorization 형식 오류 | Bearer 토큰 및 공통 헤더 포맷 점검 |
| `1700` | 5 | 허용된 API 요청 개수를 초과하였습니다 (유량 초과) | 토큰 버킷 속도 제한(Throttle/Backoff) 실행 |
| `1701` | 5 | 허용된 전체 요청 개수를 초과하였습니다 | 전체 호출량 일시 일시정지 |
| `1702` | 5 | 허용된 그룹 요청 개수를 초과하였습니다 | 해당 카테고리 호출 속도 조절 |
| `8001`~`8002` | 3 | App Key와 Secret Key 검증 실패 | 자격증명 설정값 확인 |
| `8005` | 3 | Token이 유효하지 않습니다 | `/oauth2/token`으로 재발급 |
| `8010` | 3 | Token을 발급받은 IP와 서비스를 요청한 IP가 동일하지 않음 | 고정 IP 및 방화벽/NAT 확인 |
| `8030`~`8031` | 2 | 투자구분(실전/모의)이 달라서 Appkey/Token 사용 불가 | 실전/모의 엔드포인트와 키 일치 점검 |
| `8104` | 2 | 모의투자에서 지원하지 않는 API 입니다 | 실전 전용 TR 여부 확인 |

## 9. 미국주식 API (2026-08-10 포털 라이브 검증 — 로컬 xlsx 2026-06-30 추출본에는 부재)

> 이 섹션 전체는 2026-08-10 공식 포털 라이브 대조(`/guide/apiGuideContents?jobTpCode=38&apiId=ust20000` 등 직접 조회 + WebFetch 재확인)를 근거로 작성했으며, §9.4의 계좌·시세·차트·실시간·환전 필드 상세는 2026-08-11 포털 라이브 수집으로 보강했습니다. 리포 동봉 워크북([`./kiwoom-rest-api.xlsx`](./kiwoom-rest-api.xlsx), 2026-06-30 추출)에는 미국주식 API가 전혀 없으므로, **이 섹션에 한해 1차 권위 소스는 로컬 워크북이 아니라 라이브 포털**입니다. 정확한 공개 시점은 미확인(2026-06-30 이후 추정)이며, 포털의 엑셀/PDF/JSON 명세서를 재다운로드해 로컬 원본을 갱신할 필요가 있습니다.

### 9.1 카테고리 구성

포털 메뉴 트리에 `미국주식` 대분류(FS_JOB_TP)가 신설되어 있으며, 하위 카테고리는 다음과 같습니다(2026-08-10 확인).

- 계좌(jobTpCode 32) / 시세(33) / 차트(36) / 주문(38) / 실시간시세(40) / 환전(41)
- 그 외 관심종목, 순위정보, 업종, 조건검색, 종목정보, 투자정보

국내주식과 같은 "소수 URL 버킷 + `api-id` 선택자" 모델을 그대로 따릅니다. 주문 버킷은 `/api/us/ordr`, 실시간은 국내와 별도 WebSocket `/api/us/websocket`입니다.

### 9.2 주문 — `POST /api/us/ordr` (2026-08-10 포털 라이브 검증, WebFetch 재확인)

운영 `https://api.kiwoom.com`, 모의 `https://mockapi.kiwoom.com` 표기(단, 미국주식의 모의 지원 범위는 미확인 — §9.5). Format `JSON`, Content-Type `application/json;charset=UTF-8`. 공통 헤더는 국내와 동일합니다(`authorization`, `api-id`, `cont-yn`, `next-key`).

| api-id | 이름 | 비고 |
| --- | --- | --- |
| `ust20000` | 미국주식 매수 주문 | |
| `ust20001` | 미국주식 매도 주문 | 매도 한정 `trde_tp`(MOC/STOP/STOP LIMIT) 추가 |
| `ust20002` | 미국주식 정정 주문 | |
| `ust20003` | 미국주식 취소 주문 | |
| `ust31490` | 미국주식 주문가능수량 | 조회성이지만 같은 주문 버킷 |

**공통 거래소 선택자 `stex_tp`(거래소구분)**: `NA` = AMEX, `ND` = NASDAQ, `NY` = NYSE. 주문 4종에서 필수(`ust31490`만 선택). 국내 `dmst_stex_tp`(KRX/NXT/SOR)와 달리 **SOR류 통합 라우팅 값이 없고**, KIS 주간거래용 별도 거래소코드(`BAQ/BAY/BAA` 상당)도 없습니다.

#### `ust20000` 매수 주문 Request Body

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `stex_tp` | 거래소구분 | String | Y | 2 | `NA`: AMEX, `ND`: NASDAQ, `NY`: NYSE |
| `stk_cd` | 종목코드 | String | Y | 12 | 예: `NVDA` |
| `ord_qty` | 주문수량 | String | Y | 12 | |
| `ord_uv` | 주문단가 | String | N | 12 | `trde_tp`가 00(지정가)·30(LOC) 등 지정가 유형이면 필수, 시장가 유형이면 빈 값 |
| `trde_tp` | 해외매매구분 | String | Y | 2 | `00` 지정가 / `03` 시장가 / `26` VWAP지정가 / `27` TWAP지정가 / `30` LOC / `36` VWAP시장가 / `37` TWAP시장가 |

응답 Body: `stk_nm`(종목명), `ord_no`(주문번호), `fc_entra`(외화예수금), `tdy_rebuy_useda`(금일재매수사용금액), `pred_rebuy_useda`(전일재매수사용금액), `trst_prof_ch`(사용증거금).

#### `ust20001` 매도 주문 — 매수와의 차이

- `trde_tp`에 **매도 한정 코드 3종 추가**: `33` MOC / `34` STOP LIMIT / `35` STOP (그 외 00/03/26/27/30/36/37은 매수와 동일)
- `stop_pric`(STOP가격, String, 선택, 12): `trde_tp`가 34(STOP LIMIT) 또는 35(STOP)인 경우 필수
- 응답 Body: `stk_nm`, `ord_no`, `poss_qty`(보유수량), `tdy_resel_usedq`(금일재매도사용수량), `pred_resel_usedq`(전일재매도사용수량)

→ 키움 미국주식도 **브로커 잔류 스톱(STOP/STOP LIMIT)** 이 매도 방향에 한해 API로 가능합니다(국내 `trde_tp=28` 스톱지정가와는 별개의 코드 체계).

#### `ust20002` 정정 / `ust20003` 취소

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `orig_ord_no` | 원주문번호 | String | Y | 9 | 주문 응답으로 받은 `ord_no` 지정 |
| `stex_tp` | 거래소구분 | String | Y | 2 | NA/ND/NY |
| `stk_cd` | 종목코드 | String | Y | 12 | |
| `mdfy_uv` | 정정단가 | String | N | 12 | 정정(`ust20002`) 전용 |
| `stop_pric` | STOP가격 | String | N | 12 | 정정 전용 — 원주문 `trde_tp`가 34/35인 경우 필수 |

- 정정 응답: `acnt_nm`, `stk_nm`, `ord_no`, `fc_entra`, `tdy_rebuy_useda`, `pred_rebuy_useda`, `trst_prof_ch`, `mdfy_ord_qty`
- 취소 요청은 `orig_ord_no`/`stex_tp`/`stk_cd` 3필드뿐이며, 응답은 `stk_nm`, `ord_no`, `cncl_ord_qty`(취소주문수량)
- 요청에 수량 필드가 없고 응답에만 `mdfy_ord_qty`/`cncl_ord_qty`가 있어, 부분 정정·취소 지원 여부는 명세에 기재돼 있지 않습니다.

#### `ust31490` 주문가능수량

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `stex_tp` | 거래소구분 | String | N | 2 | NA/ND/NY |
| `stk_cd` | 종목코드 | String | Y | 12 | |
| `uv` | 매수가격 | String | Y | 12 | |

응답: 증거금률 50%/100%/최소 기준별 주문가능금액·수량(`ord_alowa_50`/`ord_alowq_50`/`ord_alowa_100`/`ord_alowq_100`/`min_ord_alowa`/`min_ord_alowq` …), 원화주문 관련(`krw_ord_rqst_yn` 원화주문요청여부, `krw_ord_alowa_*`/`krw_ord_alowq_*`, `krw_entra`), 외화(`fc_entra` 외화예수금, `fc_uncl_amt`), `crnc_code`(통화코드) 등. → 응답 필드로 보아 원화주문/증거금률 차등 개념이 존재하나 상세 규정은 미조사(§9.5).

#### 주문 공통 유의사항 (포털 원문)

> "주문 TR의 경우 영웅문 Global [2000] 해외주식 주문 종합 화면에서 미국 주식 주문 유형별 유의사항을 확인 후 주문해주시기 바랍니다."

주문 유형별 세부 규정(허용 세션·시간대 포함)을 REST 명세가 아니라 HTS 화면에 위임하고 있다는 점이 연동 관점에서 중요합니다.

### 9.3 세션(주간/프리/애프터) 파라미터 부재 — API 세션 커버리지 미문서화 (2026-08-10 포털 라이브 검증)

2026-08-10 라이브 명세 기준, **미국주식 주문 4종(`ust20000`~`ust20003`) 어디에도 세션(주간거래/프리마켓/정규장/애프터마켓)을 지정하는 필드가 없습니다.**

- `stex_tp`는 `NA/ND/NY` 정규 거래소 코드뿐이며, KIS의 주간거래용 별도 거래소코드(`BAQ/BAY/BAA` 상당) 같은 장치도 없습니다.
- 키움 브로커 차원에서는 미국주식 21시간 거래(주간 10:00~18:00 KST + 프리 18:00~23:30 + 정규 23:30~06:00 + 애프터 06:00~07:00)를 제공한다고 알려져 있으나(2023년 보도 기준), **REST API가 어느 세션까지 주문을 접수하는지는 미문서화**입니다. 접수 시각 기준 자동 배분인지, 정규장 한정인지도 명세만으로는 알 수 없습니다.
- 실시간 체결가(`FE`)에 `290 장구분` 필드가 있으나 **값 코드표가 미기재**(Description 공란)라 세션 판별 코드도 확인할 수 없습니다(§9.4).
- 실계좌라 실주문 테스트 검증도 불가하므로, 미장 세션 분리 요건(주간/프리/정규/애프터 세션별 표시·주문) 관점에서 **키움 경로는 현재 문서 근거만으로는 세션 지정 주문을 구현할 수 없는 상태**입니다.

> **정정 — 주간거래는 공식 공지로 확정 (2026-08-10 추가 조사):** 포털 공지사항 **"REST API 서비스 미국주식 신규 지원 안내"(2026-07-03, seqid=48**, https://openapi.kiwoom.com/board/Board0101View?seqid=48 )가 다음을 명문화:
> - "■ 오픈일 - 2026년 07월 02일 (목)" / "■ 거래 가능 시간 - **미국주식 주간거래 및 정규거래** (MTS, HTS 거래 가능시간과 동일)" / "■ 이용 방법 - 기존 REST API 고객: 추가 신청없이 이용 가능" / "■ **모의투자 - 지원**"
> - 따라서 **주간거래(데이마켓)·정규장 주문은 REST API로 접수 가능 — 확정**. 세션 지정 파라미터가 없는 것은 여전하므로 접수 시각 기준 서버 자동 배분으로 해석된다(라우팅 방식 자체는 미문서 — 추론임을 명시).
> - **프리마켓/애프터마켓은 위 공지에 열거되지 않아 여전히 미확정** — "(MTS, HTS 거래 가능시간과 동일)"이 21시간 전체를 의미하는지 열거된 두 세션만인지 문구상 판정 불가.
> - 보강 근거: 순위정보 카테고리에 **주간거래 전용 시세 TR `usa24290`/`usa24291`(주간거래 괴리율 상위)** 라이브 등재 — API 서비스가 주간거래 세션을 상품 범위로 다룸.
> - **미국주식은 모의투자 지원이 명시**되어(국내 `mockapi`는 KRX만이던 것과 대조) 실계좌 리스크 없이 미장 주문 배선을 모의로 검증할 경로가 존재한다.

### 9.4 계좌·시세·차트·실시간·환전 — 필드 상세 포함(2026-08-11 포털 수집)

> 종전에는 "필드 상세는 주문 버킷 5종(§9.2)만 재확인한 ID·이름 수준 인벤토리"였으나, S4 미장 어댑터 구현을 위해 **2026-08-11 포털 라이브 수집**(`/guide/apiGuideContents?jobTpCode={32,33,36,40,41}&apiId=…` WebFetch)으로 계좌·시세·차트·실시간·환전의 필드 상세를 채웠습니다. 아래 필드표에서 **설명 칸이 빈 필드는 포털 Description 자체가 공란**인 것입니다(지어내지 않고 그대로 둠).

REST 버킷 4종은 전부 `POST`/JSON(Content-Type `application/json;charset=UTF-8`)이고, 도메인(운영 `https://api.kiwoom.com`, 모의 `https://mockapi.kiwoom.com`)·공통 요청 헤더(`authorization`, `api-id`, `cont-yn`, `next-key`)·응답 헤더(`cont-yn`/`next-key`/`api-id`) 규약은 국내와 동일합니다.

| 카테고리(jobTpCode) | URL 버킷 | 필드 상세 수록 api-id |
| --- | --- | --- |
| 계좌(32) | `POST /api/us/acnt` | `ust21050` / `ust21070` / `ust21150` / `ust21160` (+ 인벤토리 28종) |
| 시세(33) | `POST /api/us/mrkcond` | `usa20100` / `usa20101` / `usa20150` |
| 차트(36) | `POST /api/us/chart` | `usa06010`~`usa06016` 7종 |
| 실시간시세(40) | `wss://…:10000/api/us/websocket` | `F4` / `F5` / `FE` |
| 환전(41) | `POST /api/us/exchange` | `ust31300` / `ust31301` / `ust31302` |

#### 계좌(jobTpCode 32) 전체 인벤토리 — 2026-08-11 카테고리 목록 수집

카테고리 페이지에서 확인된 계좌 TR 28종입니다(`usa` 접두 6종은 수익률현황 계열, `ust` 접두 22종은 원장 계열). 필드 상세는 이 중 미체결/잔고/일별 주문체결/예수금 상세 4종을 아래에 수록했습니다.

| api-id | 이름 | api-id | 이름 |
| --- | --- | --- | --- |
| `usa21670` | 미국주식 일별계좌수익률현황 | `ust21150` | 미국주식 일별 주문체결내역 ▼상세 |
| `usa21680` | 미국주식 월별계좌수익률현황 | `ust21160` | 미국주식 예수금 상세 ▼상세 |
| `usa21690` | 미국주식 연도별계좌수익률현황 | `ust21170` | 미국주식 당일 종목별 실현손익 |
| `usa21730` | 미국주식 일별종목수익률현황 | `ust21180` | 미국주식 기간별 주문내역 |
| `usa21731` | 미국주식 월별종목수익률현황 | `ust21510` | 미국주식 당일 주문체결 확인 |
| `usa21732` | 미국주식 연도별종목수익률현황 | `ust21530` | 미국주식 실현손익 |
| `ust21050` | 미국주식 원장 미체결 ▼상세 | `ust21610` | 미국주식 당일매매 |
| `ust21070` | 미국주식 원장잔고확인 ▼상세 | `ust21620` | 미국주식 당일매매정리 |
| `ust21100` | 미국주식 거래내역 | `ust21630` | 미국주식 당일 실현손익 |
| `ust21110` | 해외주식 예수금 | `ust21640` | 미국주식 일별 종목별 실현손익 |
| `ust21111` | 원화출금가능 금액 조회(원화대용 포함) | `ust21650` | 미국주식 기간별 수익률 현황 |
| `ust21120` | 통화별 예수금 및 증권 평가금현황 | `ust21660` | 미국주식 일별 실현손익 |
| `ust21121` | 해외증권 원장 평가금액현황 | `ust21661` | 미국주식 월별 실현손익 |
| `ust21131` | 해외증권 특정일 평가금액 | `ust21132` | 특정일 통화별 예수금 및 증권 평가금 |

#### `ust21050` 미국주식 원장 미체결 — `POST /api/us/acnt`

Request Body:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `ord_dt` | 주문일자 | String | N | 8 | 미입력시 오늘 날짜로 조회 |
| `slby_tp` | 매도매수구분 | String | N | 1 | `0`:전체(기본값), `1`:매도, `2`:매수 |
| `stex_tp` | 거래소구분 | String | N | 2 | 미입력시 전체. `ND`:NASDAQ, `NY`:NYSE, `NA`:AMEX |
| `stk_cd` | 종목코드 | String | N | 12 | 미입력시 전체 |

Response Body — `result_list`(List\<Map\>) 반복 필드:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `ord_cntr_tp` | 주문종류 | String | N | 2 | `10`:원주문, `11`:정정주문, `12`:취소주문 |
| `ord_no` | 주문번호 | String | N | 9 | |
| `orig_ord_no` | 원주문번호 | String | N | 9 | 원 주문이 없는 경우 `000000000` |
| `stex_nm` | 거래소명 | String | N | 30 | |
| `crnc_code` | 통화코드 | String | N | 3 | USD |
| `stk_cd` | 종목코드 | String | N | 12 | |
| `frgn_stk_nm` | 종목명 | String | N | 50 | |
| `frgn_trde_tp` | 매매구분 | String | N | 2 | `00`:지정가, `03`:시장가, `11`:Enhanced Limit Order … (포털 Description이 축약 수집됨 — 전체 코드표는 포털 원문 참조) |
| `frgn_trde_nm` | 매매구분명 | String | N | 40 | 위 코드의 명칭 |
| `slby_tp` | 매도매수구분 | String | N | 1 | `1`:매도, `2`:매수 |
| `slby_tp_nm` | 매도매수구분명 | String | N | 20 | |
| `ord_qty` | 주문수량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `ord_uv` | 주문단가 | String | N | 12 | 단위 USD, 소수점 넷째 자리까지 |
| `stop_pric` | STOP가격 | String | N | 12 | 단위 USD, 소수점 넷째 자리까지 |
| `cntr_qty` | 체결수량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `cntr_uv` | 체결단가 | String | N | 12 | 단위 USD, 소수점 넷째 자리까지 |
| `mdfy_qty` | 정정수량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `mdfy_uv` | 정정단가 | String | N | 12 | 단위 USD, 소수점 넷째 자리까지 |
| `cncl_qty` | 취소수량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `ord_remnq` | 주문잔량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `ord_time` | 주문시간 | String | N | 8 | HH:mm:ss |
| `ord_resp_time` | 주문응답시간 | String | N | 8 | HH:mm:ss |
| `ord_stat` | 주문상태명 | String | N | 25 | |
| `rsrv_tp` | 예약주문구분 | String | N | 12 | `0`:일반, `1`:예약 |
| `natn_nm` | 국가명 | String | N | 40 | |

#### `ust21070` 미국주식 원장잔고확인 — `POST /api/us/acnt`

Request Body:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `stex_tp` | 거래소구분 | String | N | 2 | `ND`:NASDAQ, `NY`:NYSE, `NA`:AMEX |
| `stk_cd` | 종목코드 | String | N | 12 | 미입력시 전체 |

Response Body — 최상위 합계:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `crnc_code` | 통화코드 | String | N | 3 | USD |
| `tot_evlt_amt` | 총평가금액 | String | N | 15 | |
| `tot_prch_amt` | 총매입금액 | String | N | 15 | |
| `tot_pl_amt` | 총손익금액 | String | N | 15 | |
| `tot_pl_rt` | 총수익율 | String | N | 8 | |
| `tdy_book_amt` | 당일실현손익매입금액 | String | N | 15 | |
| `tdy_pl_amt` | 당일실현손익 | String | N | 15 | |
| `tdy_pl_rt` | 당일실현손익율(%) | String | N | 8 | |
| `tot_evlt_amt_krw` | 총평가금액(원) | String | N | 15 | |
| `tot_prch_amt_krw` | 총매입금액(원) | String | N | 15 | |
| `tot_pl_amt_krw` | 총손익금액(원) | String | N | 15 | |
| `tdy_book_amt_krw` | 당일실현손익매입금액(원) | String | N | 15 | |
| `tdy_pl_amt_krw` | 당일실현손익(원) | String | N | 15 | |

Response Body — `result_list`(List\<Map\>) 종목별 반복 필드:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `stex_nm` | 거래소명 | String | N | 30 | |
| `crnc_code` | 통화코드 | String | N | 3 | |
| `stk_cd` | 종목코드 | String | N | 12 | |
| `frgn_stk_nm` | 종목명 | String | N | 50 | |
| `qty` | 결제기준수량 | String | N | 12 | |
| `poss_qty` | 보유수량 | String | N | 12 | |
| `sell_alowq` | 매도가능수량 | String | N | 12 | |
| `pred_cntr_sellq` | 전일매도수량 | String | N | 12 | |
| `pred_cntr_buyq` | 전일매수수량 | String | N | 12 | |
| `tdy_cntr_sellq` | 금일매도수량 | String | N | 12 | |
| `tdy_cntr_buyq` | 금일매수수량 | String | N | 12 | |
| `frgn_stk_book_uv` | 매입단가 | String | N | 12 | |
| `now_pric` | 현재가 | String | N | 12 | |
| `evlt_amt` | 평가금액 | String | N | 12 | |
| `pl_amt` | 손익금액 | String | N | 12 | |
| `pl_rt` | 손익율(%) | String | N | 8 | |
| `evlt_amt_krw` | 평가금액(원) | String | N | 12 | |
| `pl_amt_krw` | 손익금액(원) | String | N | 12 | |
| `natn_nm` | 국가명 | String | N | 40 | |
| `exch_rate` | 환율 | String | N | 12 | |
| `frgn_stk_book_uv_krw` | 매입단가(원) | String | N | 12 | |
| `now_pric_krw` | 현재가(원) | String | N | 12 | |
| `frgn_stk_book_amt` | 매입금액 | String | N | 12 | |
| `frgn_stk_book_amt_krw` | 매입금액(원) | String | N | 12 | |

#### `ust21150` 미국주식 일별 주문체결내역 — `POST /api/us/acnt`

Request Body:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `ord_dt` | 주문일자 | String | N | 8 | 미입력시 오늘 날짜로 조회, **한국 시간(KST)** |
| `query_tp` | 조회구분 | String | Y | 1 | `1`:주문순, `2`:주문역순, `3`:미체결주문순, `4`:미체결역순, `5`:체결주문순, `6`:체결역순 |
| `slby_tp` | 매도수구분 | String | Y | 1 | `0`:전체, `1`:매도, `2`:매수 |
| `stex_tp` | 거래소구분 | String | N | 2 | `ND`:NASDAQ, `NY`:NYSE, `NA`:AMEX |
| `stk_cd` | 종목코드 | String | N | 12 | 미입력시 전체 |
| `oppo_trde_tp` | 반대매매구분 | String | N | 1 | `%`:전체, `0`:일반, `1`:반대매매 |
| `fr_ord_no` | 시작주문번호 | String | N | 9 | |

Response Body — `result_list`(List\<Map\>) 반복 필드:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `ord_no` | 주문번호 | String | N | 9 | |
| `crnc_code` | 통화코드 | String | N | 3 | |
| `stk_cd` | 종목코드 | String | N | 12 | |
| `isin_code` | 국제표준코드 | String | N | 12 | |
| `frgn_trde_tp` | 매매구분 | String | N | 40 | |
| `ord_qty` | 주문수량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `cntr_qty` | 체결수량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `mdfy_qty` | 정정수량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `cncl_qty` | 취소수량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `frgn_msg_code` | 해외메세지코드 | String | N | 8 | |
| `rsrv_tp` | 예약구분 | String | N | 12 | |
| `oppo_trde_tp_nm` | 반대매매구분명 | String | N | 20 | |
| `comm_ord_tp_nm` | 통신주문구분명 | String | N | 20 | |
| `ord_time` | 주문시간 | String | N | 8 | HH:mm:ss, **한국 시간(KST)** |
| `crnc_nm` | 통화코드명 | String | N | 20 | |
| `stex_nm` | 거래소코드명 | String | N | 20 | |
| `frgn_stk_nm` | 종목명 | String | N | 50 | |
| `slby_tp_nm` | 매도매수구분명 | String | N | 4 | |
| `ord_uv` | 주문단가 | String | N | 12 | 단위 USD, 소수점 넷째 자리까지 |
| `stop_pric` | STOP가격 | String | N | 12 | 단위 USD, 소수점 넷째 자리까지 |
| `cntr_uv` | 체결단가 | String | N | 12 | 단위 USD, 소수점 넷째 자리까지 |
| `mdfy_uv` | 정정단가 | String | N | 12 | 단위 USD, 소수점 넷째 자리까지 |
| `ord_remnq` | 주문잔량 | String | N | 12 | 단위 1주, 좌측 0-padding 12자리 |
| `ord_stat_nm` | 주문상태명 | String | N | 25 | |
| `text1` | 거부사유 | String | N | 80 | |
| `inpt_chnl_tp` | 입력매체구분명 | String | N | 20 | |
| `ord_resp_time` | 주문응답수신시간 | String | N | 8 | HH:mm:ss |
| `cntr_time` | 체결시간 | String | N | 8 | |

#### `ust21160` 미국주식 예수금 상세 — `POST /api/us/acnt`

Request Body 없음 — 빈 JSON `{}` 전송(포털 명세에 요청 Body 필드표 자체가 없음).

Response Body — 원화/공통:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `won_entr` | 원화 예수금 | String | N | 15 | 단위 원, 좌측 0-padding 부호 포함 15자리 |
| `won_dfr_amt` | 미수금 | String | N | 15 | 단위 원, 좌측 0-padding 부호 포함 15자리 |
| `won_etc_loana` | 기타 대여금 | String | N | 15 | 단위 원, 좌측 0-padding 부호 포함 15자리 |
| `krw_ord_set_amt` | 해외원화주문설정금 | String | N | 12 | 단위 원, 좌측 0-padding 부호 포함 12자리 |
| `usd_exch_rate` | 매도환율(USD) | String | N | 12 | 세자릿수 콤마, 소수점 둘째 자리까지 |

Response Body — 결제일 스케줄(D0~D4). D0은 3필드, D1~D4는 각 6필드로 `d{n}_` 접두 반복 구조:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `d0_setl_dt` | D0 국내결제일자 | String | N | 8 | YYYYMMDD |
| `d0_won_conv_alow_ch` | D0 원화환산추정인출가능금 | String | N | 15 | 단위 원, 좌측 0-padding 부호 포함 15자리 |
| `d0_usd_fx_entr` | D0 외화예수금(USD) | String | N | 15 | |
| `d{n}_setl_dt` (n=1~4) | Dn 국내결제일자 | String | N | 8 | YYYYMMDD |
| `d{n}_won_conv_alow_ch` (n=1~4) | Dn 원화환산추정인출가능금 | String | N | 15 | 단위 원, 좌측 0-padding 부호 포함 15자리 |
| `d{n}_usd_fx_entr` (n=1~4) | Dn 외화예수금(USD) | String | N | 15 | |
| `d{n}_usd_exct_amt` (n=1~4) | Dn 해외정산금(USD) | String | N | 15 | |
| `d{n}_usd_buy_excta` (n=1~4) | Dn 해외매수정산금(USD) | String | N | 15 | |
| `d{n}_usd_sell_excta` (n=1~4) | Dn 해외매도정산금(USD) | String | N | 15 | |

#### `usa20100` 미국주식 현재가 종목정보 — `POST /api/us/mrkcond`

Request Body(시세 3종 공통 — `usa20100`/`usa20101`/`usa20150` 동일):

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `stex_tp` | 거래소구분 | String | Y | - | `NA`:AMEX, `ND`:NASDAQ, `NY`:NYSE |
| `stk_cd` | 종목코드 | String | Y | - | |

Response Body(시세·차트 버킷은 포털 Length가 미기재 `-`):

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `stex_tp` | 거래소구분 | String | N | - | `NA`:AMEX, `ND`:NASDAQ, `NY`:NYSE |
| `stk_cd` | 종목코드 | String | N | - | |
| `stk_nm` | 종목명 | String | N | - | |
| `stk_enm` | 종목영문명 | String | N | - | |
| `52wk_hgst_pric` | 52주 최고가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `52wk_hgst_pric_pre_rt` | 52주 최고가 대비율 | String | N | - | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `52wk_hgst_pric_dt` | 52주 최고가일 | String | N | - | YYYYMMDD |
| `52wk_lwst_pric` | 52주 최저가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `52wk_lwst_pric_pre_rt` | 52주 최저가 대비율 | String | N | - | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `52wk_lwst_pric_dt` | 52주 최저가일 | String | N | - | YYYYMMDD |
| `stk_cnt` | 주식수 | String | N | - | 단위 1주 |
| `mac` | 시가총액 | String | N | - | 단위 천USD |
| `setl_mm` | 결산월 | String | N | - | |
| `lg_inds_cd` | 대업종구분 | String | N | - | |
| `sm_inds_cd` | 소업종구분 | String | N | - | |
| `cur_prc` | 현재가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `pred_pre_sig` | 전일대비기호 | String | N | - | `1`:상한가, `2`:상승, `3`:보합, `4`:하한가, `5`:하락 |
| `pred_pre` | 전일대비 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `flu_rt` | 등락률 | String | N | - | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `acc_trde_qty` | 누적거래량 | String | N | - | 단위 1주 |
| `oyr_hgst` | 연중최고가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `oyr_hgst_dt` | 연중최고가일 | String | N | - | YYYYMMDD |
| `oyr_hgst_pre_rt` | 연중최고가 대비율 | String | N | - | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `oyr_lwst` | 연중최저가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `oyr_lwst_dt` | 연중최저가일 | String | N | - | YYYYMMDD |
| `oyr_lwst_pre_rt` | 연중최저가 대비율 | String | N | - | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `pre_open_pric` | 전일시가 | String | N | - | 단위 USD, 소수점 넷째 자리까지 |
| `pre_high_pric` | 전일고가 | String | N | - | 단위 USD, 소수점 넷째 자리까지 |
| `pre_low_pric` | 전일저가 | String | N | - | 단위 USD, 소수점 넷째 자리까지 |
| `base_close_pric` | 전일종가 | String | N | - | 단위 USD, 소수점 넷째 자리까지 |
| `upl_pric` | 상한가 | String | N | - | 단위 USD, 소수점 넷째 자리까지 |
| `lst_pric` | 하한가 | String | N | - | 단위 USD, 소수점 넷째 자리까지 |
| `trde_qty_unit` | 매매수량단위 | String | N | - | |
| `uncert_lv` | 불확실성 | String | N | - | |
| `comp_adv_tp` | 경쟁우위 | String | N | - | |
| `curr_unit` | 통화단위 | String | N | - | |
| `open_pric` | 시가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `high_pric` | 고가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `low_pric` | 저가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `trd_susp_tp` | 거래정지여부 | String | N | - | |
| `base_exrt` | 환율 | String | N | - | 소수점 둘째 자리까지 |

#### `usa20101` 미국주식 현재가 10호가 — `POST /api/us/mrkcond`

Request Body는 `usa20100`과 동일(`stex_tp`/`stk_cd` 필수). Response Body — 단일 필드 + 10단계 호가 반복(`{n}`=1~10):

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `stex_tp` / `stk_cd` / `stk_nm` / `stk_enm` | 거래소구분/종목코드/종목명/종목영문명 | String | N | - | |
| `cur_prc` | 현재가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `pred_pre` | 전일대비 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `pred_pre_sig` | 전일대비기호 | String | N | - | `1`:상한가, `2`:상승, `3`:보합, `4`:하한가, `5`:하락 |
| `flu_rt` | 등락률 | String | N | - | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `trde_qty` | 거래량 | String | N | - | 단위 1주 |
| `trde_prica` | 거래대금 | String | N | - | 단위 천USD |
| `open_pric` / `high_pric` / `low_pric` | 시가/고가/저가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `bid_tm` | 호가시간 | String | N | - | HH:mm |
| `dt` | 일자 | String | N | - | YYYYMMDD |
| `fpr_sel_bid` / `fpr_buy_bid` | 최우선매도호가/최우선매수호가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `pre_trde_rt` | 전일거래대비 | String | N | - | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `trde_tern_rt` | 거래회전율 | String | N | - | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `sel_{n}bid` / `buy_{n}bid` | 매도/매수 n호가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `sel_{n}bid_req` / `buy_{n}bid_req` | 매도/매수 n호가잔량 | String | N | - | 단위 1주 |
| `sel_{n}bid_jub_pre` / `buy_{n}bid_jub_pre` | 매도/매수 n호가직전대비 | String | N | - | |
| `buy_1th_pre_req_pre` | 매수1차선잔량대비 | String | N | - | |
| `tot_sel_req` / `tot_buy_req` | 총매도잔량/총매수잔량 | String | N | - | 단위 1주 |
| `sel_bid_tot_req_jub_pre` / `buy_bid_tot_req_jub_pre` | 매도/매수호가총잔량직전대비 | String | N | - | |
| `netprps_req` / `netslmt_req` | 순매수잔량/순매도잔량 | String | N | - | 단위 1주 |
| `upl_pric` | 상한가 | String | N | - | 단위 USD, 소수점 넷째 자리까지 |
| `base_pric` | 기준가 | String | N | - | 단위 USD, 소수점 넷째 자리까지 |

#### `usa20150` 미국주식 상세 체결내역 — `POST /api/us/mrkcond`

Request Body는 `usa20100`과 동일(`stex_tp`/`stk_cd` 필수). Response Body — `result_list`(List\<Map\>) 반복 필드:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `cur_prc` | 현재가·종가 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `pred_pre` | 전일대비 | String | N | - | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `flu_rt` | 등락률 | String | N | - | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `trde_qty` | 거래량 | String | N | - | 단위 1주, 부호 포함 |
| `cntr_tm` | 체결시간 | String | N | - | HHmmss |
| `pred_pre_sig` | 전일대비기호 | String | N | - | `1`:상한가, `2`:상승, `3`:보합, `4`:하한가, `5`:하락 |

#### 차트 7종 — `POST /api/us/chart` (jobTpCode 36)

| api-id | 이름 | 요청 특이사항 |
| --- | --- | --- |
| `usa06010` | 미국주식 틱 차트 | `tic_scope`(틱범위) 사용, `strt_dt` 없음, `stk_cd` 필수 Y |
| `usa06011` | 미국주식 분 차트 | `tic_scope`(XX분봉) + `strt_dt` 사용 |
| `usa06012` | 미국주식 일 차트 | |
| `usa06013` | 미국주식 주 차트 | |
| `usa06014` | 미국주식 월 차트 | |
| `usa06015` | 미국주식 년 차트 | |
| `usa06016` | 미국주식 분기 차트 | ID 순서가 년(06015) 뒤에 분기(06016) — 포털 원문 그대로 |

> 종전 인벤토리의 "usa06010~usa06016 = 틱~년"은 부정확했습니다. 실제 구성은 **틱/분/일/주/월/년/분기** 7종입니다(2026-08-11 포털 수집으로 교정).

Request Body(공통 골격 — 틱/분만 `tic_scope` 추가, 틱은 `strt_dt` 없음):

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `stex_tp` | 거래소구분 | String | Y | - | `NA`:AMEX, `ND`:NASDAQ, `NY`:NYSE |
| `stk_cd` | 종목코드 | String | N | - | 틱 차트(`usa06010`)만 필수 Y — 분~분기 차트는 포털 원문이 N 표기(명세 오기 가능성 있으나 원문 그대로 수록) |
| `strt_dt` | 시작일자 | String | N | - | YYYYMMDD (틱 차트에는 없음) |
| `tic_scope` | 틱범위 / XX분봉 | String | N | - | 틱(`usa06010`)·분(`usa06011`)만 존재 |
| `upd_stkpc_tp` | 수정주가구분 | String | N | - | `0`:미적용, `1`:적용 |
| `exrt_appl_tp` | 환율적용구분 | String | N | - | `0`:미적용, `1`:적용 |

Response Body — `result_list`(List\<Map\>) 반복 필드(주기별 차이):

| 필드 | 한글명 | 타입 | 수록 주기 | 설명 |
| --- | --- | --- | --- | --- |
| `cur_prc` | 현재가(종가) | String | 전체 | 단위 USD, 소수점 넷째 자리까지 |
| `open_pric` / `high_pric` / `low_pric` | 시가/고가/저가 | String | 전체 | 단위 USD, 소수점 넷째 자리까지 |
| `trde_qty` | 거래량 | String | 틱·분 | |
| `cntr_tm` | 체결시간 | String | 틱·분 | 분봉은 YYYYMMDDHHmmss (시간대(KST/ET) 여부는 명세 미기재) |
| `bus_dt` | 영업일자 | String | 틱·분 | YYYYMMDD |
| `acc_trde_qty` | 누적거래량 | String | 일~분기 | |
| `acc_trde_prica` | 누적거래대금 | String | 일~분기 | |
| `pred_pre` | 전일대비 | String | 일만 | 단위 USD, 부호 포함 소수점 넷째 자리까지 |
| `flu_rt` | 등락률 | String | 일만 | 단위 %, 부호 포함 소수점 둘째 자리까지 |
| `dt` | 일자 | String | 일~분기 | YYYYMMDD |
| `upd_stkpc_tp` | 수정주가구분 | String | 전체 | |
| `upd_rt` | 수정비율 | String | 전체 | |

차트 요청에도 **세션 구분 필드는 없습니다**(§9.3과 동일 맥락) — 주간거래/프리/애프터 봉이 응답에 포함되는지, 어떤 시간대 기준인지 명세에 기재가 없습니다.

#### 실시간 WebSocket — `/api/us/websocket` (jobTpCode 40)

실시간(WebSocket)은 국내(`/api/dostk/websocket`)와 **별도 엔드포인트**를 씁니다(2026-08-11 포털 재수집).

- 운영 `wss://api.kiwoom.com:10000/api/us/websocket`, 모의 `wss://mockapi.kiwoom.com:10000/api/us/websocket`
- 등록 봉투(`F4`/`F5`/`FE`/`FT` 공통):

| 필드 | 한글명 | 타입 | 필수 | 설명 |
| --- | --- | --- | --- | --- |
| `trnm` | 서비스명 | String | Y | `REG`:등록, `REMOVE`:해지 |
| `grp_no` | 그룹번호 | String | Y | |
| `refresh` | 기존등록유지여부 | String | Y | `0`:기존 그룹의 item/type 전체 해지 후 등록, `1`:기존 그룹에 추가·삭제. REMOVE 시 값 불필요 |
| `data` | 등록 파라미터 배열 | List\<Map\> | **Y** | `F4`/`F5`/`FE`/`FT` 모두 요청 Body의 필수 필드(2026-09-19 빈값 → 2026-09-24 `Y`) |
| `data[].item[]` | 실시간 등록 요소 | List\<Map\> | N | `F4`/`F5`는 전체 종목 수신: `"item": [""]`. `FE`/`FT`는 종목코드·거래소코드 Map, 예) `[{"jmcode":"NVDA","stex_tp":"ND"}]` |
| `data[].type` | 실시간 항목 | String | Y | TR명(`F4`/`F5`/`FE`/`FT`) |

- 응답 봉투(4종 공통): `return_code`(int — 등록/해지 요청시에만, `0`:정상 `1`:오류, 실시간 수신시 미전송), `return_msg`, `trnm`(실시간 수신시 `REAL`), `data[].type`/`data[].name`/`data[].item`(종목코드).

`F4` 미국주식 실시간 주문 확인 — 수신 필드:

> 2026-09-24 명세에서 응답 `data`의 `stexTp`(거래소구분)가 삭제됐다. 아래 수신 필드에는 포함하지 않는다.[^kiwoom-f4-stextp]

| 필드번호 | 이름 | 타입 | 설명 |
| ---: | --- | --- | --- |
| `9201` | 계좌번호 | String | |
| `9203` | 주문번호 | String | |
| `9001` | 종목·업종코드 | String | |
| `904` | 원주문번호 | String | |
| `905` | 주문구분 | String | `10`:원주문, `11`:정정주문, `12`:취소주문 |
| `907` | 매도수구분 | String | `01`:매도, `02`:매수 |
| `900` | 주문수량 | String | |
| `901` | 주문가격 | String | |
| `906` | 매매구분 | String | |
| `913` | 주문상태 | String | |
| `908` | 주문/체결시간 | String | |
| `50810` | 주문STOP가격 | String | |
| `8043` | 통화코드 | String | |
| `50841` | 예약구분 | String | |
| `55190` | (재무)국가코드 사용 | String | |
| `1091` | 국가명 | String | |
| `302` | 종목명 | String | |
| `50072` | 매도수구분명 | String | |
| `50073` | 매매구분명 | String | |

`F5` 미국주식 실시간 체결 — 수신 필드(주문확인 필드에 체결·잔고·손익 계열 추가):

> 2026-09-24 명세에서 응답 `data`의 `stexTp`(거래소구분)가 삭제됐다. 아래 수신 필드에는 포함하지 않는다.[^kiwoom-f5-stextp]

| 필드번호 | 이름 | 타입 | 설명 |
| ---: | --- | --- | --- |
| `1091` | 국가명 | String | |
| `8046` | 거래소코드 | String | |
| `9001` | 종목코드 | String | |
| `302` | 종목명 | String | |
| `904` | 원주문번호 | String | |
| `9203` | 주문번호 | String | |
| `905` | 주문구분 | String | `10`:원주문, `11`:정정주문, `12`:취소주문 |
| `907` | 매도수구분 | String | `01`:매도, `02`:매수 |
| `908` | 주문/체결시간 | String | |
| `913` | 주문상태 | String | 텍스트값(주문전송, 무효주문, 부분체결, 체결완료 등) |
| `900` | 주문수량 | String | |
| `901` | 주문가격 | String | |
| `902` | 미체결수량 | String | |
| `909` | 체결번호 | String | |
| `910` | 체결가 | String | |
| `911` | 체결량 | String | |
| `930` | 보유수량 | String | |
| `931` | 매입단가 | String | |
| `934` | 당일매도수량 사용 | String | |
| `936` | 당일매수수량 사용 | String | |
| `8004` | 전일매도수량 | String | |
| `8005` | 전일매수수량 | String | |
| `8018` | 손익금액 | String | |
| `8019` | 손익율 | String | |
| `8043` | 통화코드 | String | |
| `8075` | 세금 사용 | String | |
| `9201` | 계좌번호 | String | |
| `13006` | 수수료 사용 | String | |
| `50072` | 매도수구분명 | String | |
| `50073` | 매매구분명 | String | 텍스트값(지정가, 시장가 등) |
| `50724` | 실현손익매입금 사용 | String | |
| `50725` | 환전실현손익매입금액 사용 | String | |
| `50810` | 주문STOP가격 | String | |
| `50841` | 예약구분 | String | |
| `50844` | 환전실현손익금액 사용 | String | |
| `55190` | (재무)국가코드 사용 | String | |

`FE` 미국주식 실시간 체결가 — 수신 필드:

| 필드번호 | 이름 | 타입 | 설명 |
| ---: | --- | --- | --- |
| `10` | 현재가 | String | |
| `11` | 전일대비 | String | |
| `12` | 등락율 | String | |
| `13` | 누적거래량 | String | |
| `14` | 누적거래대금 | String | |
| `15` | 체결량 | String | |
| `16` | 시가 | String | |
| `17` | 고가 | String | |
| `18` | 저가 | String | |
| `20` | 시간 | String | 미국시간(ET), `HHmmss` |
| `22` | 체결일자 | String | |
| `25` | 전일대비기호 | String | |
| `27` | (최우선)매도호가 | String | |
| `28` | (최우선)매수호가 | String | |
| `30` | 전일거래량대비(비율) | String | |
| `228` | 체결강도 | String | |
| `290` | 장구분 | String | **포털 Description 공란 — 값 코드표 미기재**(2026-08-11 재확인, §9.3/§9.5 세션 판별 불가 이슈 그대로) |
| `51020` | 현지 체결시간 | String | 미국시간(ET), `HHmmss` (2026-09-24 설명 보강) |

[^kiwoom-f4-stextp]: `F4` 응답 Body의 `- stexTp`는 2026-09-19 사본에 필수 여부 `N`으로 있었으나 2026-09-24 사본에서 행 자체가 삭제됐다. 요청 `item`의 `stex_tp`와 다른 필드다.
[^kiwoom-f5-stextp]: `F5` 응답 Body의 `- stexTp`는 2026-09-19 사본에 필수 여부 `N`으로 있었으나 2026-09-24 사본에서 행 자체가 삭제됐다. 요청 `item`의 `stex_tp`와 다른 필드다.

#### 환전 3종 — `POST /api/us/exchange` (jobTpCode 41)

카테고리에서 확인된 TR은 3종이며 개별 조회로 각각 실재를 검증했습니다(2026-08-11). `ust31302`는 조회가 아니라 **실제 환전을 일으키는 실행성 API**이므로 어댑터에서 주문류와 동급으로 취급해야 합니다.

| api-id | 이름 |
| --- | --- |
| `ust31300` | 환전 예상 금액 조회 |
| `ust31301` | 환율 조회 |
| `ust31302` | 환전 신청 |

`ust31300` 환전 예상 금액 조회 — Request Body:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `exch_tp` | 환전구분 | String | Y | 1 | `1`:원화(KRW)→달러(USD), `2`:달러(USD)→원화(KRW) |
| `fc_exmn_amt` | 매도통화기준 환전금액 | String | N | 12 | `exch_tp=1`이면 원화를 달러로, `2`면 달러를 원화로 환전 |

`ust31300` Response Body:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `sell_aplc_exrt` | 매도적용환율 | String | N | 12 | USD/KRW (9/24 설명; 소수점 자리수 미기재) |
| `buy_aplc_exrt` | 매수적용환율 | String | N | 12 | USD/KRW (9/24 설명; 소수점 자리수 미기재) |
| `aplc_exrt` | 적용환율 | String | N | 12 | USD/KRW (9/24 설명; 소수점 자리수 미기재) |
| `sell_crnc_entra_nowrm` | 매도통화예수금금잔 | String | N | 17 | 매도통화 예수금; 소수점 자리수 미기재 |
| `sell_crnc_ch_uncla_nowrm` | 매도통화현금미수금금잔 | String | N | 17 | 매도통화 현금미수금; 소수점 자리수 미기재 |
| `sell_crnc_etc_loana_nowrm` | 매도통화기타대여금금잔 | String | N | 17 | 매도통화 기타대여금; 소수점 자리수 미기재 |
| `sell_crnc_exmn_alow_amt` | 매도통화환전가능금액 | String | N | 17 | 매도통화 환전가능금액; 소수점 자리수 미기재 |
| `buy_crnc_entra_nowrm` | 매수통화예수금금잔 | String | N | 17 | 매수통화 예수금; 소수점 자리수 미기재 |
| `buy_crnc_ch_uncla_nowrm` | 매수통화현금미수금금잔 | String | N | 17 | 매수통화 현금미수금; 소수점 자리수 미기재 |
| `buy_crnc_etc_loana_nowrm` | 매수통화기타대여금금잔 | String | N | 17 | 매수통화 기타대여금; 소수점 자리수 미기재 |
| `buy_crnc_exmn_alow_amt` | 매수통화환전가능금액 | String | N | 17 | 매수통화 환전가능금액; 소수점 자리수 미기재 |
| `krw_uncl_amt` | 원화미수금액 | String | N | 15 | 단위 원, 좌측 0-padding 15자리 |
| `sell_expc_amt` | 매도예상금액 | String | N | 17 | 소수점 둘째 자리까지 |
| `buy_expc_amt` | 매수예상금액 | String | N | 17 | 소수점 둘째 자리까지 |

`ust31301` 환율 조회 — Request Body는 `exch_tp`(환전구분, String, Y, 1) 단일 필드. Response Body:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `sell_aplc_exrt` | 매도적용환율 | String | N | 12 | 소수점 둘째 자리까지 |
| `buy_aplc_exrt` | 매수적용환율 | String | N | 12 | 소수점 둘째 자리까지 |
| `aplc_exrt` | 적용환율 | String | N | 12 | 실제 환전에 적용되는 환율. 환전 시점 환율 변동으로 조회 환율과 다를 수 있음(포털 원문 경고) |
| `exrt_tp_nm` | 환율구분명 | String | N | 40 | |
| `spcl_bf_exrt` | 우대율 적용 전 환율 | String | N | 12 | 우대율 적용 전 환율 — 실제 환전은 `aplc_exrt`로 진행 |
| `exrt_spcl_rt` | 환율우대율 | String | N | 12 | |

`ust31302` 환전 신청(실행성) — Request Body:

| 필드 | 한글명 | 타입 | 필수 | 길이 | 설명 |
| --- | --- | --- | --- | ---: | --- |
| `exch_tp` | 환전구분 | String | Y | 1 | `1`:원화(KRW)→달러(USD), `2`:달러(USD)→원화(KRW) |
| `fc_exmn_amt` | 매도통화기준 환전금액 | String | Y | 12 | `exch_tp=1`이면 매도통화 KRW(원화→달러 환전), `2`면 매도통화 USD(달러→원화 환전) |

`ust31302` Response Body — 환율 3필드(`sell_aplc_exrt`/`buy_aplc_exrt`/`aplc_exrt`, 각 String/12) + 원화계정 전잔·금잔(`entra_prerm`/`ch_uncla_prerm`/`etc_loana_prerm`/`entra_nowrm`/`ch_uncla_nowrm`/`etc_loana_nowrm`/`krw_exmn_alow_amt`/`ch_uncl_rpym_amt`/`ch_uncl_dlfe`/`etc_loan_npay_rpym_amt`/`etc_loan_npay_dlfe`, 각 String/15) + 외화계정 대응 필드(`fc_` 접두 동일 구성 11종, 각 String/12) + 환전 결과(`krw_exmn_amt` 원화환전금액 String/15, `sell_fc_amt` 매도외화금액·`buy_fc_amt` 매수외화금액 각 String/17). 전 필드 포털 Description 공란.

### 9.5 미확인 사항 (2026-08-10 기준)

- **세션 커버리지**: §9.3 — 프리/애프터/주간거래 주문의 API 접수 가능 여부 미문서화. 유의사항은 영웅문 Global [2000] 화면으로 위임.
- **`FE` `290` 장구분 코드표**: 포털 Description이 비어 있어 세션 판별 코드 확인 불가.
- **미국주식 모의투자 지원 범위**: 명세에 모의 도메인(`mockapi.kiwoom.com`)이 표기돼 있으나, 국내처럼 별도 제약("KRX만 지원가능" 상당)이 있는지 미확인. 실계좌라 실주문 검증도 불가.
- **원화주문/통합증거금**: `ust31490` 응답의 `krw_*` 필드로 개념 존재만 확인, 원화주문 규정 자체는 여전히 미조사. *(정정, 2026-08-11 포털 수집: 환전 카테고리(jobTpCode 41)는 `ust31300`/`ust31301`/`ust31302` 3종의 필드 상세까지 §9.4에 수록 완료 — 미조사로 남은 것은 원화주문·증거금률 차등 규정뿐.)*
- **공개 시점**: 로컬 xlsx(2026-06-30 추출)에 없었으므로 그 이후 추가로 추정되나 확정 근거 없음. 포털 엑셀/PDF/JSON 명세서 재다운로드로 로컬 원본 갱신 필요.

## 10. 결론

로컬 소스 기준 Kiwoom API는 아래 성격을 갖습니다.

- 국내시장 지향이 강하고
- 소수의 거친 URL 버킷 뒤에 `api-id`로 기능을 고르며
- 읽기조차 `POST` 비중이 높고
- 헤더 기반 연속조회를 채택하고
- 국내 미시구조, 순위, 금현물 지원이 풍부하며
- 요청과 실시간 페이로드 양쪽 모두에서 `NXT`/`SOR` 인식을 이미 드러냅니다.

> **정정 (2026-08-10 포털 라이브 검증):** "국내시장 지향"이라는 위 성격 규정은 로컬 소스(2026-06-30 추출본) 기준에서만 유효합니다. 현재 라이브 포털에는 미국주식 표면(주문 `POST /api/us/ordr`, 계좌·시세·차트·실시간·환전 — §9)이 신설되어 키움은 더 이상 국내 전용 API가 아닙니다. 다만 미국주식 주문에는 세션 지정 파라미터가 없어 세션 커버리지가 미문서화 상태(§9.3)라는 한계가 있습니다.

공식 라이브 가이드는 운영 측면도 더 구체화합니다. 포털은 정적 문서가 아니라 Ajax 기반 메타데이터 뷰어이고, 개발 도메인 메타데이터 계층을 따로 노출하며, IP/계좌 등록 워크플로와 `LOGIN`/`PING`이 있는 WebSocket 세션층까지 문서화합니다.

따라서 브로커 어댑터 모델의 한 축으로는 적합하지만, “경로마다 1기능” 식의 순진한 path-to-endpoint 번역층으로 다루기에는 맞지 않습니다.

## 9. 긴급 API 변경사항 (2026-09-14 반영)

### 9.1 현상 기록: 낡은 API 텍스트와 실제 공지 간의 불일치
* 공식 포털 공지(seqid=59)를 통해 9/14 KRX 애프터마켓 및 NXT 제도 개편 시행이 예고되었습니다.
* 그러나 JSON 스펙상에는 여전히 구시대 코드인 `62(시간외단일가)`, `c(시간외 단일가 시작 16:00)` 등이 삭제되지 않고 방치되어 있습니다.
* **권고 사항**: 키움 API는 현재 명세 문서 갱신이 지연되는 과도기 상태이므로, 기존 문서의 호가 코드(`trde_tp`)를 맹신해서는 안 됩니다. 신규 애프터마켓 코드가 명세서에 완전히 릴리즈되거나 모의/실거래 테스트를 거치기 전까지, 16시 이후 애프터마켓 주문은 봇 차원단에서 하드 차단(Block)을 유지하는 것이 매우 안전합니다.

## (2026-09-19 갱신) API Spec JSON 구조 개편
- 기존 `kiwoom-rest-api-spec.json`의 최상위 노드가 `00/apiId` 등 숫자 인덱스 배열/객체 형태에서 `/apis/ELW 이론가(0m)` 등 명시적인 API 경로/이름을 키로 하는 계층형 스키마로 대대적으로 개편되었습니다.
- 비즈니스 로직(거래소 코드 `_NX`, `_AL` 등)은 기존 스키마부터 지원되고 있었으며 신규 변경 사항은 없습니다.

### (2026-09-19 원본 대조) 공식 명세 JSON 기준 확정 변경

`https://openapi.kiwoom.com/guide/getApiInfoListAjax` 응답(2026-09-19 수집, `attachments/kiwoom/getApiInfoListAjax.json`)을 9/11 사본과 대조한 결과다. 위 9.1의 "62가 방치돼 있다"는 관찰은 9/11 시점 기록이며 현재 원본에서는 정리됐다.

* `kt10000` 매수·`kt10001` 매도 `trde_tp`: **62 시간외단일가 삭제**, **40 보통(GTP)·46 최유리(GTP)·47 최우선(GTP)** 추가. 나머지 값 유지.
* API 삭제 2: `ka10087` 시간외단일가요청, `ka10098` 시간외단일가등락율순위요청.
* 실시간 `0s` 장시작시간 장운영구분: **g KRX애프터마켓 시작(16:00)·h KRX애프터마켓 종료(20:00)** 추가.
* 미국주식 실시간 체결가 `FE` 출력 장구분: 0 정규장·1 프리마켓·2 애프터마켓·4 주간거래.
* 포털 엑셀·PDF는 이 JSON으로 브라우저에서 생성되며 서버 첨부는 없다. 상세는 [`broker-api-changes-20260919-ko.md`](./broker-api-changes-20260919-ko.md) §2.

## 2026-09-24 명세 차분

9/19·9/24 `getApiInfoListAjax` 원본의 `resp_data[].apiId`와 `apiTrIo`를 `(headBodyTp, inptOutputTp, itemId)`로 대조했다. API ID는 345개로 동일하고 변경 API는 83개다. 이 중 `F4`·`F5`·`FE`·`FT` 4개는 위 등록·수신 명세에 반영했다. 나머지 79개 API의 설명 변경은 단위·시간·자리수 포맷과 관련된 것만 아래에 반영한다. 9/24 사본의 설명 추가를 실제 응답값 변경으로 단정하지 않는다.

| 변경일 | 범위 | 변경 건수 | 문서 처리 |
| --- | --- | ---: | --- |
| 2026-09-24 | 전체 83개 API의 `itemDc` | 751필드(실시간 4개 172, 그 외 79개 579) | 실시간 요청·응답 변경 및 아래 단위·포맷만 상세 반영; 나머지 설명은 원본 참조 |
| 2026-09-24 | 실시간 `data` 필수 여부 | 4필드 | 9/19 빈값 → 9/24 `Y` |
| 2026-09-24 | `F4`·`F5` 응답 `- stexTp` | 2필드 | 행 삭제; 각 수신 표의 이력 각주 참조 |
| 2026-09-24 | 그 외 메타데이터 | `itemNm` 4필드·`sampData` 1필드 | 원본 참조 |

| API/TR·응답 필드 | 9/19 설명 | 9/24 설명·해석 |
| --- | --- | --- |
| `ka10004` `bid_req_base_tm` | `YYYYMMDD` | `HHmmss` — 날짜가 아닌 시각 포맷 |
| `ka10060` 투자자별 13필드(`bank` 등) | 단위: 백만원 | `amt_qty_tp=1`이면 백만원, `unit_tp=1000`이면 1000주, `unit_tp=1`이면 1주 |
| `usa06011` `cntr_tm`; `usa20101` `bid_tm`; `usa20150`·`usa23100` `cntr_tm` | 시간 포맷만 기재 | 기존 포맷을 유지하면서 **미국시간(ET)** 명시 (`YYYYMMDDHHmmss`·`HH:mm`·`HHmmss`·`HH:mm` 순) |
| `usa20101` `trde_prica`; `usa20590` `- trde_prica` | 단위: 천USD | 단위: 1000USD (표기 명확화) |
| `usa23000` `perf_1d`·`perf_5d`·`perf_1m`·`perf_3m`·`perf_6m`·`perf_ytd`·`perf_1y` | 소수점 둘째 자리 숫자 | **% 단위** 명시, 소수점 둘째 자리 유지 |
| `ust20000`·`ust20001`·`ust20002` 응답 `ord_no` | 취소·정정 주문에 사용 | **주문 번호 9자리** 명시, 취소·정정 용도 유지 |
| `ust31300` 응답 적용환율 3필드 | 소수점 둘째/여섯째 자리 | `USD/KRW`로 설명 변경; 자리수는 9/24 명세에 미기재(§9.4 표 갱신) |
| `ust31300` 응답 매수·매도통화 잔액·환전가능금액 8필드 | 소수점 둘째 자리 | 금액 의미만 기재, 자리수는 9/24 명세에 미기재(§9.4 표 갱신) |

## 코드 영향 (2026-09-24)

`apps/open-trading-api/api-gateway-go`의 Go 파일에서 실시간 TR 문자열 `"F4"`·`"F5"`·`"FE"`·`"FT"` 및 `stexTp` 참조는 `rg` 검색 결과 0건이다. 따라서 현재 이 경로에 위 필수 입력·응답 필드 삭제를 반영할 소비자는 없다. 이후 미국주식 WebSocket 구현 시 `data` 필수화, `F4`·`F5` 전체 종목 등록 방식, 삭제된 응답 `stexTp`를 기준 계약으로 확인해야 한다.

## 2026-10-03 명세 차분

2026-10-03 수집본(`attachments/kiwoom/getApiInfoListAjax-20261003.json`)을 9/24 원본과 대조했다. API ID는 345개로 동일하며 총 12개 API가 변경됐다.

| 구분 | 대상 TR/API | 변경 내용 | 상세 |
|---|---|---|---|
| 신규 응답 필드 | `ka10081` (일봉)<br/>`ka10082` (주봉)<br/>`ka10083` (월봉)<br/>`ka10094` (년봉)<br/>`ka10080` (분봉)<br/>`ka10079` (틱) | `upd_rt` (수정비율)<br/>`upd_stkpc_tp` (수정구분자) | 차트 6종 배열 레코드에 2개 필드 신규 추가. `upd_stkpc_tp`는 `,` 구분 복수 출력 (`1:유상증자, 2:무상증자, 4:배당락, 8:액면분할, 16:액면병합, 32:기업합병, 64:감자, 256:권리락`). `apiInfo.rsltData` 예시에도 반영 |
| 단위 정정 | `usa20590` (미국주식 일별주가) | `trde_prica` (누적금액) | 9/24 `단위: 1000USD` 오기에서 **`단위: USD`**로 공식 정정됨 |
| 설명 보강 | `usa20100` (미국주식 현재가 종목정보) | `trd_susp_tp` (거래정지여부) | `0:정상 <br/> ※ 거래정지 종목은 조회되지 않아 사실상 0고정값 입니다.` 문구 추가 |
| 필드명 변경 | `00` (실시간 주문체결) | `938`, `939` | `당일매매수수료` → `매매수수료`, `당일매매세금` → `매매세금` |
| 설명 보강 | `ust21150` (미국주식 일별 주문체결내역) | `ord_dt`, `ord_time` 등 | `ord_dt`에 `자정이 아닌 애프터마켓 종료 후에 다음날로 변경 됩니다.` 추가, 시간 필드에 `한국 시간(KST)` 명시 |
| 배열 순서 | `ka10099`, `kt00001` | 필드 순서 조정 | 필드 키 추가·삭제 없이 JSON 배열 내 출력 순서만 변경 |

공지사항은 비대화형 Ajax 엔드포인트(`https://bbn.kiwoom.com/bbs/SBbsNoticeNOPAZListAjax`)를 통해 50건 목록 및 주요 본문·첨부파일을 전수 확보했다. 9/24 이후 신규 공지는 0건이다.

