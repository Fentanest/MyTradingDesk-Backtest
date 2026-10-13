# 토스 vs 키움 vs LS vs KIS(한투) 세부 비교서

> 📌 **통합 안내:** 본 문서는 2026-08-28 부로 최신 라이브 크롤링 메타데이터가 반영된 **[4대 증권사 OpenAPI 종합 정밀 비교서](./4-broker-detailed-comparison-ko.md)**로 통합 및 고도화되었습니다. 상세 비교 및 최신 스펙은 통합 정본 문서를 참조하십시오.

## 범위와 집계 기준

이 비교서는 실제로 점검한 로컬 산출물과 공식 spec 을 기준으로 만들었습니다. 네 증권사의 **공식 API** 를 비교하며, 토스만 추가로 **비공식 web 표면** 열을 둡니다(공식 표면이 좁아 실제 데이터 폭은 web 이 메우기 때문).

| 브로커 | 기준 소스 |
| --- | --- |
| 토스(공식) | `developers.tossinvest.com` + `openapi.tossinvest.com/.../openapi.json` (OpenAPI 3.1, v1.1.1, 20 endpoints) — [구조서](./toss-open-api-structure-and-functional-spec-ko.md) *(정정 — 2026-08-10 포털 라이브 검증: 최신 spec 은 **v1.2.13 · 32 경로**로 증가. 조건부주문·수급·시장지표 등 신설, §5 참조)* |
| 토스(비공식 web) | `../tossinvest-cli` reverse-engineering 카탈로그 — [재사용 구조서](./toss-internal-web-api-reusable-structures-ko.md) |
| 키움 | `키움 REST API 문서.xlsx`, `../kiwoom/*`, 공식 가이드 — [구조서](./kiwoom-rest-api-structure-and-functional-spec-ko.md) |
| LS | `https://openapi.ls-sec.co.kr` apiservice — [구조서](./ls-sec-openapi-structure-and-functional-spec-ko.md) |
| KIS | `../open-trading-api-original/*`, examples — [구조서](./kis-open-trading-api-original-structure-and-functional-spec-ko.md), [Kiwoom vs KIS 비교](./kiwoom-vs-kis-detailed-capability-comparison-ko.md) |

집계 주의: 각 소스의 성격이 달라(공식 워크북 vs OpenAPI spec vs 가이드 사이트) **순수 개수는 서로 다른 성격의 수치**입니다. 기능 관점 비교는 정확합니다.

---

## 1. 핵심 요약

- **토스 공식**은 네 곳 중 **가장 좁고 가장 현대적**입니다. REST only · RESTful 경로 · OAuth2 Client Credentials · 20 엔드포인트 *(정정 — 2026-08-10 검증: v1.2.13 은 32 경로)* · KR+US 주식만. 헤더 기반 동작 선택자가 **없는** 유일한 API.
- **키움**은 국내 중심, 버킷형 경로 + `api-id` 헤더 선택자. 국내주식/순위/조건검색/금현물 강함.
- **LS**는 xingAPI 계승. `tr_cd` 헤더 선택자 + InBlock/OutBlock. 선물/옵션·해외 폭이 넓고 TR별 rate limit 명시.
- **KIS(한투)**가 **가장 넓은 멀티자산**. 경로 + `tr_id` 헤더. 해외/채권/선물옵션/ELW/연금/기업행위까지. 333개 표면.
- **실시간**: 키움·LS·KIS 는 **WebSocket**. 토스 공식 OpenAPI도 WebSocket 실시간 스트리밍 지원 (v1.2.15). 비공식 web 은 **SSE**.
- **데이터 폭의 역설**: 토스는 *공식만 보면 가장 좁지만*, 비공식 web 까지 합치면 **수급·시장지수·AI 시그널·조건검색·거래내역·관심종목** 등 타사 공식에도 잘 없는 고유 데이터를 가집니다.

---

## 2. 표면 개수 비교

| 브로커 | REST/HTTP | 실시간 | 합계(근사) | 동작 선택자 |
| --- | ---: | ---: | ---: | --- |
| 토스(공식) | 20 endpoints (동작 21) *(정정 — 2026-08-10 검증: v1.2.13 은 **32 경로**)* | 0 (REST only) | ~20 → ~32 | **경로 자체** (헤더 선택자 없음) |
| 토스(비공식 web) | 수십 종 (read+거래 체인) | SSE 이벤트 8종 | — | RESTful 경로 |
| 키움 | 184 | 23 (실시간 19 + 조건검색 4) | 207 | `api-id` 헤더 |
| LS | ~170+ TR | ~80+ TR | ~250+ | `tr_cd` 헤더 |
| KIS | 272 | 61 | 333 | 경로 + `tr_id` 헤더 |

> 토스 공식 20 vs KIS 333 — **표면 폭은 16배 차이.** 토스는 "주식 거래에 필요한 최소 핵심"만 정제한 설계, KIS 는 "전 자산군 망라" 설계. *(정정 — 2026-08-10 검증: 토스 v1.2.13 은 32 경로로 확대됐으나 "최소 핵심 정제" 설계 판단 자체는 유효.)*

---

## 3. 아키텍처·프로토콜 비교

| 주제 | 토스(공식) | 키움 | LS | KIS |
| --- | --- | --- | --- | --- |
| 경로 철학 | **RESTful 의미 경로** (`/holdings`, `/orders/{id}/cancel`) | 거친 버킷형 | 소수 버킷 + TR | 기능 의미 경로군 |
| 동작 선택자 | **없음** (경로+메서드) | `api-id` 헤더 | `tr_cd` 헤더 | 경로 + `tr_id` 헤더 |
| 조회 메서드 | **GET** (REST 규약 준수) | 워크북상 거의 전부 POST | 대개 POST | 조회 GET / 쓰기 POST |
| 페이로드 모델 | JSON, **BFF envelope** `{result}` / `{error}` | `return_code`/`return_msg` | `{tr_cd}InBlock`/`OutBlock` | `rt_cd`/`msg_cd`/`msg1` |
| 페이지네이션 | `cursor`+`limit`(주문) / `before`+`nextBefore`(캔들) | `cont-yn`,`next-key` | 연속조회 키 | `tr_cont` 헤더 재귀 |
| 인증 방식 | **OAuth2 Client Credentials** (앱 자격증명) | OAuth2 (app key/secret) | OAuth2 (app key/secret) | OAuth2 (app key/secret) |
| 토큰 엔드포인트 | `/oauth2/token` | `/oauth2/token`,`/oauth2/revoke` | 토큰 발급/폐기 | `/oauth2/tokenP`, WS `/oauth2/Approval` |
| refresh token | **없음** (재발급) | 명시적 폐기 있음 | — | approval key 별도(WS) |
| 계좌 지정 | **`X-Tossinvest-Account` 헤더** | 본문 계좌 필드 | 본문/계좌등록 | 본문 `CANO`+`ACNT_PRDT_CD` |
| 실시간 | **없음** | WebSocket `REG/REMOVE` | WebSocket | WebSocket `approval_key`/`tr_type` |
| 멱등성 | **`clientOrderId`(10분)** | 미명시 | 미명시 | 미명시 |
| 모의 환경 | **spec 미공개** | `mockapi`/`is_mock` | 별도 모의서버+키 | `vps`/`vops` paper key |

**실무 함의:** 토스 공식은 표준 REST/OAuth2 에 가장 충실해 **클라이언트 구현이 가장 단순**(헤더 선택자·연속조회 헤더 불필요, 멱등성 키 내장). 반대로 키움/LS/KIS 는 각자 다른 헤더 선택자·envelope·연속조회 모델이라 **브로커별 request builder + 정규화 envelope** 가 필수입니다.

---

## 4. 자산군·기능 커버리지

✅ 지원 · ❌ 미지원 · 🔸 부분 · ❔ 미확인

| 기능 | 토스(공식) | 토스(web) | 키움 | LS | KIS |
| --- | :--: | :--: | :--: | :--: | :--: |
| 국내주식 시세/주문 | ✅ | ✅ | ✅ | ✅ | ✅ |
| 미국주식 | ✅ | ✅ | 🔸→✅※ | ✅ | ✅ |
| 해외주식(미국 외) | ❌ | ❌ | ❌ | ✅ | ✅ |
| 채권 | ❌ | ❌ | ❌ | 🔸 | ✅ |
| 선물/옵션(국내) | ❌ | ❌ | ❌ | ✅ | ✅ |
| 해외 선물/옵션 | ❌ | ❌ | ❌ | ✅ | ✅ |
| ELW / ETF·ETN | 🔸(ETF/ETN 종목정보) | 🔸 | ✅ | 🔸 | ✅ |
| 소수점 주문 | ✅(US 금액기반) | ✅ | ❌ | ❌ | 🔸 |
| 캔들 | 🔸(1분·일봉만) | ✅(다종 분봉) | ✅ | ✅ | ✅ |
| 호가/체결/상하한가 | ✅ | ✅ | ✅ | ✅ | ✅ |
| 수급(투자자별 순매수) | ❌→✅※ | ✅ | ✅ | ✅ | ✅ |
| 시장지수 | ❌→✅※ | ✅ | ✅ | ✅ | ✅ |
| 조건검색(스크리너) | ❌ | ✅ | ✅ | 🔸 | 🔸 |
| AI 시그널 | ❌ | ✅ | ❌ | ❌ | ❌ |
| 거래내역 ledger | ❌ | ✅ | ✅ | ✅ | ✅ |
| 관심종목 관리 | ❌ | ✅ | ❔ | ❔ | ❔ |
| 실시간 푸시 | ✅(WS, v1.2.15) | ✅(SSE) | ✅(WS) | ✅(WS) | ✅(WS) |
| 연금/재무/기업행위 | ❌ | ❌ | 🔸 | 🔸 | ✅ |

요지: **공식 표면 폭** KIS > LS > 키움 ≫ 토스. **AI 친화 데이터(시그널·llms.txt)** 는 토스가 독보적. **web 까지 합친 토스**는 수급·지수·조건검색·ledger·관심종목·실시간을 모두 갖춰 키움/LS/KIS 공식과 견줄 만하나 ToS·안정성 리스크를 안습니다.

> ※ **정정 (2026-08-10 포털 라이브 검증):**
> - **키움 미국주식 🔸→✅** — 공식 포털에 "미국주식" 카테고리(계좌/시세/주문/차트/실시간/환전 등)가 신설돼 주문 `ust20000~ust20003`(POST `/api/us/ordr`)까지 완비. 로컬 xlsx(2026-06-30 추출)에는 전무했으므로 그 이후 공개된 표면 — 로컬 키움 구조서도 이 부분이 낡은 상태.
> - **토스(공식) 수급·시장지수 ❌→✅** — spec v1.2.13(32 경로)에 `/api/v1/stocks/{symbol}/investor-trading`(수급), `/api/v1/market-indicators/*`(시장지표) 가 신설됨. 그 외 랭킹(`/rankings`)·공매도·신용·프로그램매매·조건부주문(`/conditional-orders`, SINGLE/OCO/OTO)도 신설 — "공식엔 수급·지수 없음" 전제의 위 요지 문단은 그만큼 완화됨.

---

## 5. 국장 SOR / 미장 주문 지원 매트릭스 (2026-08-10 포털 라이브 검증)

4사 **공식 포털을 2026-08-10 라이브로 재대조**한 결과입니다. 근거 = 키움 `apiGuideContents` 라이브 명세(kt10000·ust20000~3), LS apiservice 필드표 백엔드 JSON(CSPAT00601·COSAT00301 계열), 토스 canonical `openapi.json` v1.2.13, KIS 공식 spec/GitHub 샘플(`excg_id_dvsn_cd="SOR"`).

| 브로커 | 국장 SOR | 국장 거래소 지정 | 미장 주문 API | 미장 세션 지정 |
| --- | :--: | --- | --- | --- |
| KIS | ✅ | `EXCG_ID_DVSN_CD` ∈ {KRX, NXT, SOR} | ✅ 현금주문 `TTTT1002U`(매수)/`TTTS1002U`(매도) + **주간거래 전용** `TTTS6036U/6037U` | ✅ **세션 명시 지원 유일** — 주간거래 별도 TR. 주간 시세·조회는 `BAQ/BAY/BAA`, 주간 주문 본문은 `NASD/NYSE/AMEX`(내부 정규 표기 `NAS/NYS/AMS`) |
| 키움 | ✅ | `kt10000/kt10001` 필수 필드 `dmst_stex_tp` ∈ {KRX, NXT, SOR} — 단 **모의(mockapi)는 KRX만** | ✅ `ust20000`(매수)/`ust20001`(매도)/`ust20002`(정정)/`ust20003`(취소), POST `/api/us/ordr`, `stex_tp` NA(AMEX)/ND(NASDAQ)/NY(NYSE) | ❌ 세션 파라미터 없음 |
| LS | ❌ | `CSPAT00601` `MbrNo` 허용값 KRX/NXT 뿐 — 레전드 "공백을 포함한 그외 입력값은 KRX로 처리"(SOR 을 넣어도 **KRX 강제**). 정정 `CSPAT00701`/취소 `CSPAT00801`엔 MbrNo 자체가 없음 | ✅ `COSAT00301`(미국시장주문)/`COSAT00311`(정정)/`COSMT00300`(매도상환)/`COSAT00400`(예약, TWAP/VWAP), `OrdMktCode` 81 뉴욕/82 NASDAQ — **AMEX 불명** | ❌ 세션 파라미터 없음 |
| 토스 | ✅ **강제형** | 주문 파라미터에 거래소 필드 자체가 없음 — **계좌 설정 '투자자지시 거래소=통합(SOR)' 전제**(미설정 시 422 `investor-exchange-not-integrated`), 주문 단위 KRX/NXT 선택 불가 | ✅ 별도 해외 API 없이 동일 endpoint(`POST /api/v1/orders`)가 US 티커로 처리 — `CLS`(=LOC, US+LIMIT만)·소수점 매도(US MARKET SELL만)·금액주문(US MARKET만, 정규장 마감 1시간 전까지) 특칙 | ❌ 주문 파라미터에 세션 없음 — `GET /api/v1/market-calendar/US`가 4세션(주간거래 dayMarket/프리/정규/애프터) 시간표 제공, 접수 여부는 서버 시간검증(422 `order-hours-closed` + `retryAfterAt`) |

**미장 확장 세션(주간거래/프리/애프터) API 접수 판정 — 2026-08-10 추가 조사:**

| 브로커 | 주간거래(데이마켓) API | 프리/애프터 API | 근거 |
| --- | --- | --- | --- |
| KIS | ✅ 확정 (전용 TR, 주문 본문 `NASD/NYSE/AMEX`; 시세·조회 `BAQ/BAY/BAA`) | ✅ 확정 (문서화) | 공식 스펙·공식 샘플 |
| 키움 | ✅ **확정** — 공지 "REST API 미국주식 신규 지원"(2026-07-03, seqid=48): "거래 가능 시간 - **미국주식 주간거래 및 정규거래**". 미국주식은 **모의투자 지원** 명시(국내 모의 KRX만과 대조) | ⚠️ 미확정 — 공지에 미열거 | 포털 공지 48 + 주간거래 전용 시세 TR `usa24290/24291` 등재 |
| LS | ❌ **불가 — 사실상 확정** — 포털 **전수 재검증(2026-08-10: API 그룹 41개·TR 364개·공지 44건 본문 전량)**에서 주간거래/블루오션/ATS 표현 TR·코드·문구 부재, 주간거래 전용 시세 TR(키움 usa24290 대응물) 부재 + 재개 공지(2025-11-04)가 거래 매체를 "HTS, MTS, WTS"로만 명시 + `OrdMktCode`로 ATS 지정 불가. 명시적 "API 불가" 문구는 없음(부재 기반 판정). 리테일 채널로는 4세션 전부 제공(홈페이지 주문가능시간 표) | ⚠️ 무언급(미확정) — 같은 81/82 파이프라 개연 있음(추론) | 포털 전수 수집(41그룹/364TR/공지44 본문) + LS 홈페이지 국가별안내 + 재개 공지 board_seq=14381215 |
| 토스 | ✅ 사실상 확정 — `market-calendar/US`의 `dayMarket` 09:00–16:50 '토스증권' 라벨 + 서버 시간검증 | ✅ 개연 높음 — 금액·소수점만 '정규장 한정' 명시(반대해석), 명문 규정은 없음 | openapi.json v1.2.13 |

**미확인 사항 (포털 미문서화 — 추측 금지):**

- **키움 프리/애프터, LS 프리/애프터** API 접수 여부 — 명문 규정 없음(키움 국내는 실계좌 검증 불가이나 **미국주식은 모의투자 지원이 명시돼 모의 검증 경로 존재**, LS는 모의서버 실측 필요).
- **토스 '투자자지시 거래소' 설정** 을 조회/변경하는 Open API 엔드포인트 부재 — 앱/WTS 설정으로 추정만 가능하며, 통합(SOR) 미설정 계좌는 국장 주문이 422로 실패하는 리스크.
- **LS AMEX 상장 종목** 주문 시장코드 미기재(`OrdMktCode` 81/82 뿐) — AMEX 종목 주문 가능 여부 불명. `COSAT00400` 예약주문의 실행 세션도 미기재.
- **키움 `dmst_stex_tp=SOR` 과 `trde_tp` 조합 제약**(시간외 61/81/62·IOC/FOK·중간가 등) 미문서화.

> 함의: **세션을 명시 지정해 미장 주문을 넣을 수 있는 브로커는 KIS뿐**이나, 접수 자체는 주간거래 기준 KIS·키움·토스 3사가 문서/공지 근거로 가능(서버 자동 세션 배분). **LS만 API 주간거래가 사실상 막혀 있어**(리테일 채널 전용) 미장 다사 확장 시 LS×주간거래 조합은 차단+사유 표시가 정직하다. 키움/LS 프리·애프터는 접수 실증 전까지 미검증 취급.

---

## 6. 운영·신청 비교

| 주제 | 토스(공식) | 키움 | LS | KIS |
| --- | --- | --- | --- | --- |
| 진입 마찰 | 사전신청→승인→토큰(24h 재발급) | 포털 신청+IP 허용목록+계좌등록+1회성 secret | 계좌개설+xingAPI 신청+OPEN API 신청(최대 3계좌) | 계좌+app key/secret 발급 |
| 토큰 수명 | 24h, refresh 없음 (**secret 자가갱신→무인 영구**) | 발급/폐기 명시 | Access Token | tokenP + WS approval key |
| rate limit | 그룹별 TPS (ACCOUNT 1/s 등) | 있음 | **TR별 1~10 req/s 명시** | 있음 |
| 법인 | ❔ | ❔ | Prime영업팀 별도 제휴 | ❔ |
| 합법성 | 공식 계약 versioned spec | 공식 | 공식 | 공식 |
| AI/agent 레이어 | **`/llms.txt` + 마크다운 레퍼런스 제공** | ❌ | ❌ | KIS 공식 MCP 존재 |

> **무인 자동화 관점:** 토스 공식 토큰은 `client_secret` 으로 사람 개입 없이 영구 재발급 → cron/agent 친화. 토스 web session 은 ~7일마다 폰 푸시 1탭 필요라 무인 부적합. 키움/LS/KIS 공식도 토큰 자가갱신 가능하나 IP 허용목록·계좌등록 등 초기 마찰이 더 큽니다.

---

## 7. 우리 프로젝트(mytradingdesk) 적용 함의

1. **정규화 envelope 필수.** 네 브로커의 성공/에러 신호가 전부 다름(토스 `{result}`/`{error.code}`, 키움 `return_code`, LS OutBlock, KIS `rt_cd`). 공용 클라이언트는 브로커별 어댑터 + 단일 정규화 모델을 둬야 함.
2. **동작 선택자 추상화.** 토스(경로)/키움(`api-id`)/LS(`tr_cd`)/KIS(`tr_id`)가 모두 달라 request builder 가 브로커별로 갈림.
3. **실시간은 두 패러다임.** WebSocket(키움·LS·KIS) vs SSE(토스 web). 공용 실시간 런타임은 브로커별 상태기계(`REG/REMOVE` vs `approval_key` vs SSE `connection-close`)를 가져야 함.
4. **토스는 "넓은 데이터=web, 안정/무인=공식"의 하이브리드**로만 진짜 가치. 단일 백엔드로 쓰면 한쪽 강점을 버림.
5. **자산 폭이 필요하면 KIS.** 선물옵션·채권·해외 깊이는 토스/키움엔 없음 — KIS(또는 LS)가 유일 경로.
6. **AI 트레이딩 데스크 관점에선 토스 web 의 AI 시그널·수급·조건검색·거래내역 ledger** 가 TradingAgents 입력으로 직접 유용. 단 ToS·차단 리스크를 fallback(공식 subset)로 헤지.

---

*작성: Claude. 소스 = 4개 브로커 공식 spec/가이드 + `../tossinvest-cli` 비공식 카탈로그 + 본 저장소 기존 broker-apis 문서. 점검일 2026-06-17 (KST).*

*갱신 이력: 2026-08-10 (KST) — 4사 공식 포털 라이브 재대조(Claude). §5 「국장 SOR / 미장 주문 지원 매트릭스」 신설, §1·§2 토스 spec v1.1.1→v1.2.13(20→32 경로) 정정 주석, §4 키움 미국주식 🔸→✅·토스 수급/시장지수 ❌→✅ 정정 주석, 기존 §5·§6 을 §6·§7 로 재번호.*
