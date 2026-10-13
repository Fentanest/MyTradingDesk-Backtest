# 토스증권 비공식 웹 내부 API 재사용 구조서

## 범위

이 문서는 **공식 Open API 문서에 없는** 토스증권 웹(WTS)의 내부 API를 정리합니다. 토스 공식 spec 은 좁은 REST 표면(20 엔드포인트)만 노출하지만, 토스 웹 프런트엔드는 그보다 훨씬 넓은 내부 API 위에서 동작합니다. 이 내부 표면 중 **재사용 가능한 부분**을 식별해, 우리 프로젝트에서 토스 데이터를 끌어올 때의 카탈로그로 씁니다.

| 출처 | 역할 |
| --- | --- |
| `../tossinvest-cli/docs/reverse-engineering/rpc-catalog.md` | 공개/인증 내부 엔드포인트 카탈로그 (read 중심) |
| `../tossinvest-cli/docs/trading/rpc-catalog.md` | 인증 거래(주문) RPC — prepare/create/correct/cancel 체인 |
| `../tossinvest-cli/docs/trading/order-state-machine.md` | 주문 상태기계(관찰 기반) |
| `../tossinvest-cli/docs/reverse-engineering/push-events.md` | 실시간 푸시 (SSE) 이벤트 모델 |
| `../tossinvest-cli/docs/reverse-engineering/auth-notes.md` | 세션·쿠키·토큰 수명 |
| `../tossinvest-cli/README.md` · `docs/migration/open-api.md` | 명령 표면 매핑 + 공식 vs 비공식 포지셔닝 |

> ⚠ **법적/안정성 경고:** 아래 내부 API 는 토스 공식 제품이 아닙니다. 토스 웹 내부 API 를 비공식으로 사용하는 것은 토스증권 이용약관(ToS) 위반에 해당할 수 있고, 예고 없이 변경/차단될 수 있습니다. 이 문서는 `tossinvest-cli`(JungHoonGhae)가 공개 웹 트래픽·페이지 네비게이션으로 리버싱한 결과를 구조화한 것이며, **읽기 전용·합법성 민감 시 공식 API 우선** 원칙을 따릅니다. 거래(금융) mutation 은 별도의 영속/런타임 안전 게이트 뒤에서만 다룹니다.

`tossinvest-cli` 캡처 기준일: 읽기 카탈로그 2026-03-11 ~ 2026-06-04, 거래 체인 2026-03-11 ~ 03-13, push 2026-04-23, auth 2026-03-11 ~ 2026-05-05.

---

## 1. 호스트 구조

공식은 단일 호스트(`openapi.tossinvest.com`)지만, 내부 웹은 역할별로 호스트가 갈립니다.

| 호스트 | 역할 | 비고 |
| --- | --- | --- |
| `wts-api.tossinvest.com` | 코어 웹 런타임·세션 부트스트랩 | 로그인·유저설정·시간·거래내역 |
| `wts-info-api.tossinvest.com` | 시장·UI 데이터 | **읽기 시세·종목 상세의 주력** (인증 불필요 다수) |
| `wts-cert-api.tossinvest.com` | 인증/민감 read + 거래 mutation | 대시보드·주문·관심종목·코멘트 |
| `sse-message.tossinvest.com` | 실시간 푸시(SSE) | `/api/v1/wts-notification` |
| `cdn-api.tossinvest.com` | 정적/refresh 조정 | CLI 가치 낮음 |
| `tuba-static.tossinvest.com` | 정적 변수 | CLI 대상 아님 |
| `log.tossinvest.com` | 텔레메트리 | **호출 금지** (`blocked`) |

상태 범례: `public`(로그인 불필요) · `guest`(브라우저 부트스트랩 의존) · `auth`(로그인 세션 필요) · `blocked`(범위 제외).

---

## 2. 재사용 가능 — 공개(public) 읽기 API ★ 우리 프로젝트에 바로 유용

이들은 **로그인 없이** 동작하고, **공식 API 에 없는 데이터**라서 우리 트레이딩 데스크에 가장 가치가 큽니다.

### 2.1 시세·종목 상세 (`wts-info-api`)

| 메서드 · 경로 | 용도 | 응답 핵심 |
| --- | --- | --- |
| `GET /api/v2/stock-infos/{code}` | 종목 메타데이터 | `symbol`,`name`,`market`,`currency`,`isinCode`,`status` |
| `GET /api/v1/stock-detail/ui/{code}/common` | 종목 상세 UI 메타 | `symbol`,`name`,`badges`,`notices`,`memoCount` |
| `GET /api/v1/product/stock-prices?meta=true&productCodes=...` | **다건 현재가(벌크)** | `productCode`,`base`,`close`,`currency`,`exchange`,`volume` |
| `GET /api/v1/c-chart/kr-s/{code}/day:1?...` | 캔들 차트 | `candles`,`exchange`,`exchangeRate`,`nextDateTime` (분봉 다종 지원) |
| `GET /api/v2/stock-prices/{code}/ticks?viewType=krx_all&investMode=krx&count=N` | **체결 틱** | `time`,`price`,`base`,`volume`,`tradeType`(BUY/SELL),`cumulativeVolume`. KR=`krx_all`/`krx`, 그 외=`unified`/`unified` |
| `GET /api/v2/stock-prices/{code}/upper-lower` | 상/하한가 | `date`,`upperLimit`,`lowerLimit` |
| `GET /api/v1/stock-infos/{code}/wts-badges` | 매수 유의 배지 | badge 객체 배열(정상 종목은 빈 배열). shape 동적 → type/title/text/level 매핑 + raw 보존 |

### 2.2 ★ 공식에 전혀 없는 고유 데이터

| 메서드 · 경로 | 호스트 | 용도 | 응답 핵심 |
| --- | --- | --- | --- |
| `GET /api/v1/rankings/realtime/stock?size=N` | wts-info-api | **실시간 인기 순위** | `result.data[]` (순위순 stock-info) |
| `GET /api/v1/stock-infos/trade/trend/trading-trend?productCode=&size=N` | wts-info-api | **수급(투자자별 순매수)** | `baseDate`,`net{Individuals,Foreigner,Institution}BuyVolume` (KRX 전용) |
| `GET /api/v1/dashboard/wts/overview/indicator/index?market=kr` | wts-cert-api | **시장 지수** | `majorIndicatorInfos[]`(코스피·나스닥·VIX 등): `displayName`,`nation`,`price.{latestPrice,basePrice}` |
| `GET /api/v2/reasoning-contents/interest` | wts-info-api | **토스 AI 시그널** | `label`,`data[]`: `assetName`,`title`,`keyword`,`fluctuationPhrase` |
| `GET /api/v2/screener/presets/common?useCustom=true` | wts-cert-api | **조건검색 프리셋** | `id`,`name`,`description`,`filters` |
| `POST /api/v2/screener/screen` | wts-cert-api | **조건검색 실행** | body `{pagingParam,filters,nation}` → `stocks[]`,`totalCount` |
| `GET /api/v1/dashboard/wts/overview/exchange-rates` | wts-info-api | 환율 요약 | `.result` |
| `GET /api/v2/system/trading-hours/integrated` | wts-api | **장 운영 시간(통합)** | `kr`/`us` × `{prevBizDay,today,nextBizDay}` × `{startTime,endTime,...}`. `today=null`=휴장 |

> 이 8행이 곧 공식 API 의 §9 "한계" 를 메우는 부분 — 수급·지수·인기순위·AI 시그널·조건검색은 공식에 없습니다.

### 2.3 부트스트랩/런타임 (참고용)

| 경로 | 호스트 | 용도 |
| --- | --- | --- |
| `GET /api/v3/init?tabId=...` | wts-api | 탭 부트스트랩 (`.result`=true) |
| `GET /api/v1/time` | wts-api | 서버 시간(freshness/서명) |
| `GET /api/v1/user-setting` | wts-api | 유저/게스트 설정 |
| `GET /api/v4/comments?subjectType=STOCK&subjectId=...` | wts-cert-api | 커뮤니티 코멘트 (정체성·모더레이션 우려로 제외 권장) |

---

## 3. 재사용 가능 — 인증(auth) 읽기 API

로그인 세션이 필요하지만 비금융·읽기라 비교적 안전.

### 3.1 계좌·자산·주문 조회

| 메서드 · 경로 | 호스트 | 용도 | 응답 핵심 |
| --- | --- | --- | --- |
| `GET /api/v1/account/list` | wts-api | 계좌 목록·primary key | `accountList`,`primaryKey` |
| `GET /api/v3/my-assets/summaries/markets/all/overview` | wts-cert-api | 총자산·손익 요약 | `accountNo`,`totalAssetAmount`,`evaluatedProfitAmount`,`profitRate`,`overviewByMarket` |
| `GET /api/v1/my-assets/summaries/markets/kr/withdrawable-amount` | wts-api | KRW 출금가능 | `amount0..3`,`date0..3` |
| `GET /api/v1/my-assets/summaries/markets/us/withdrawable-amount` | wts-api | USD 출금가능 | 동일 |
| `GET /api/v1/dashboard/common/cached-orderable-amount` | wts-cert-api | 주문가능 매수력 | `orderableAmountKr`,`orderableAmountUs` |
| `GET /api/v1/trading/orders/histories/all/pending` | wts-cert-api | 미체결 주문 전체 | list |
| `POST /api/v2/dashboard/asset/sections/all` | wts-cert-api | 대시보드 섹션 v2 | **body `{"types":["SORTED_OVERVIEW"\|"WATCHLIST"\|...]}` 필수** (2026-05-13부터 빈 `{}` 는 빈 섹션 반환) |

### 3.2 ★ 거래내역 ledger (공식에 없음)

| 메서드 · 경로 | 용도 | 핵심 |
| --- | --- | --- |
| `GET /api/v3/my-assets/transactions/markets/{market}` (wts-api) | **거래내역(매매·입출금·배당·입출고)** | `body[]`: `type`,`transactionType.{code,displayName}`,`stockCode`,`stockName`,`quantity`,`amount`,`commissionAmount`,`totalTaxAmount`,`balanceAmount`,`date`,`settlementDate`,`compositeKey` |
| `GET /api/v3/my-assets/transactions/markets/{market}/overview` (wts-api) | 시장별 현금 overview | `orderableAmount`,`withdrawableAmount.amount0..3`,`depositAmount`,`estimateSettlementAmount.day1..2` |

- `market` = `kr` / `us`. 쿼리 `size`,`filters`(0=전체,1=매매,2=현금/배당,3=입출고,6=대체현금; 4/5/7 은 500),`range.from`,`range.to`.
- **주의(클라이언트가 흡수해야 할 서버 quirk):** `size` 만 존중, `range.from`·`number` 는 무시(서버는 `range.to` 꼬리에서 `size`만큼 반환). 항목은 `type` ASC → 그룹 내 `dateTime`/`date` DESC. US `type=1` 은 `settlementDate`(T+2)만 채워져 client 가 `compositeKey.orderDate` 로 보정. 페이징은 가장 이른 날짜를 새 `range.to` 로 재요청 + SortKey 디듀프. 최대 200일(클라이언트 가드).

### 3.3 ★ 관심종목 관리 (공식에 없음, 쓰기 가능)

쓰기에 `X-XSRF-TOKEN`(= `XSRF-TOKEN` 쿠키값) 필요. 비금융·되돌림 가능이라 거래 게이트와 별개(가벼운 scope).

| 메서드 · 경로 (wts-cert-api) | 용도 | body |
| --- | --- | --- |
| `GET /api/v1/new-watchlists?includePrice=&lazyLoad=` | 폴더+종목 목록 | — |
| `POST /api/v1/new-watchlists/groups` | 폴더 생성 | `{"name":"..."}` |
| `PATCH /api/v1/new-watchlists/groups/{id}` | 폴더 리네임 | `{"name":"..."}` |
| `DELETE /api/v1/new-watchlists/groups/{id}` | 폴더 삭제 | — |
| `POST /api/v1/new-watchlists/items` | 종목 추가 | `{"watchlistId":id,"items":[{"code":"A005930","itemType":"STOCK"}]}` |
| `POST /api/v1/new-watchlists/items/remove` | 종목 제거 | 동일 |

---

## 4. 실시간 푸시 (SSE) — 공식엔 없는 실시간 채널

토스 웹은 **WebSocket 을 쓰지 않습니다.** 서버→클라 푸시는 단일 long-lived HTTP GET 의 **SSE(Server-Sent Events)** 로 전달됩니다.

- 엔드포인트: `GET https://sse-message.tossinvest.com/api/v1/wts-notification`
- 헤더: `Accept: text/event-stream`, `Cache-Control: no-cache`. 인증=세션 쿠키(아래 §6 와 동일 세트).
- 응답: `text/event-stream; charset=UTF-8`, chunked. 연결 시 `retry: 3600000` 디렉티브 + `:heartbeat` 코멘트 교대.
- 프레임: 표준 SSE (`id:` 32-hex, `data:` 단일행 JSON, 최소 `type`+`key`).

**이벤트 타입:**

| `data.type` | 트리거 | 페이로드 |
| --- | --- | --- |
| `pending-order-refresh` | 미체결 목록 변동(prepare/create/cancel/amend) | `{"key":"1"}` |
| `purchase-price-refresh` | 매수력/평단 변동 | `{"msg":{"stockCode":"..."},"key":"1"}` |
| `share-holdings` | 체결 후 보유 델타 | `{"msg":{"stockCode":"..."}}` |
| `web-push` | 사람용 알림(주문 성공 등) | `{"msg":{"title","message","iconUrl","buttonInfo":{name,url},"contentId"}}` |
| `order-refresh`/`price-refresh`/`icon-refresh`/`setting-refresh` | 각종 변경 | 라이브 미캡처 |

- **thin notification 모델:** 이벤트는 "뭔가 바뀜, 해당 리소스 re-fetch" 신호일 뿐 페이로드를 싣지 않음(`web-push` 만 사람용 완성형). 소비자는 이벤트별로 REST 후속 호출 필요.
- **`event: connection-close`:** 토스가 몇 분마다 named 이벤트로 graceful 핸드오프. 이 프레임을 받으면 **backoff 없이 즉시 재연결**(무시하면 빠른 disconnect/reconnect 루프).
- 별도 OS Web Push(VAPID): `GET /api/v1/personalize/wts/browser-push/vapid` + subscribe POST (in-CLI 리스너 범위 외).

---

## 5. 거래 RPC 체인 (인증, 안전 게이트 뒤) — `wts-cert-api`

공식의 단순 `POST /orders` 와 달리, 웹 내부 거래는 **`prepare → mutation → reconcile`** 2-페이즈 체인입니다. (모두 `wts-cert-api.tossinvest.com`)

### 5.1 주문 진입/프리뷰 (read)

| 경로 | 용도 |
| --- | --- |
| `GET /api/v3/trading/order/{code}/trading-status` | 종목 거래 상태 |
| `GET /api/v2/trading/order/{code}/prerequisite` | 주문 진입 사전조건 (매도 전환 시 재fetch) |
| `GET /api/v1/trading/orders/calculate/{code}/orderable-quantity/sell` | 매도가능 수량 |
| `GET /api/v2/trading/orders/calculate/{code}/cost-basis-elements` | 평단·매도 기준 |
| `GET /api/v1/trading/orders/calculate/{code}/average-price` | 평균가 |
| `POST /api/v1/trading/orders/calculate/order-data` | 매수 프리뷰 계산 (body `{stockCode,market,orderPrice,orderVolumeRate,currencyMode,isFractional}`) |

### 5.2 주문 생성 (mutation)

```
POST /api/v2/wts/trading/order/prepare   → 200 (preparedOrderInfo.needExchange 등)
POST /api/v2/wts/trading/order/create    → 200
```
- `prepare` body 예: `{stockCode, market:"NSQ", currencyMode:"KRW", tradeType:"buy", price:0.3395(USD 정밀도), quantity:1, orderAmount:0, orderPriceType:"00", agreedOver100Million:false, marginTrading:false, max:false, allowAutoExchange:true, isReservationOrder:false, openPriceSinglePriceYn:false, withOrderKey:true}`
- `create` body: 동일 + `extra:{close, closeKrw, exchangeRate, orderMethod}`, **단 `withOrderKey` 없음**.
- **패턴: `prepare` 에만 `withOrderKey:true`, 최종 mutation 에선 생략.** 가격은 `currencyMode:KRW` 라도 **USD 정밀도**로 전송(`closeKrw ≈ close × exchangeRate`).

### 5.3 정정/취소 (mutation)

| 동작 | 체인 |
| --- | --- |
| 정정 | `GET /api/v3/trading/order/{n}/available-actions` → `POST /api/v2/wts/trading/order/correct/prepare/{date}/{n}` → `POST /api/v2/wts/trading/order/correct/{date}/{n}` |
| 단건 취소 | `GET .../available-actions` → `POST /api/v2/wts/trading/order/cancel/prepare/{date}/{n}` → `POST /api/v3/wts/trading/order/cancel/{date}/{n}` |
| 전체 취소 | `POST /api/v3/wts/trading/order/bulk-cancel/prepare` → `POST /api/v3/wts/trading/order/bulk-cancel` |

- **정정은 식별자 롤오버:** `correct/.../4` 후 새 `orderNo`(예 14)로 rekey → 정정/취소 성공 후 항상 pending history 재조회로 remap 필요.
- 취소 body: `{isAfterMarketOrder, quantity, stockCode, tradeType, isReservationOrder}` (+ prepare 에만 `withOrderKey`).

### 5.4 FX/적격성 사이드카

| 경로 | 시점 |
| --- | --- |
| `GET /api/v1/account/investment-propensity/eligible/with-contract?...` | prepare 직전 (해외 레버리지 적격성) |
| `GET /api/v1/product-eligibility/overseas-leverage-etp/trading` | prepare 직전 |
| `GET /api/v1/trading/settings/toggle/find?categoryName=GETTING_BACK_KRW` | 확인 다이얼로그 후 |
| `GET /api/v1/exchange/current-quote/for-buy` | FX 모달 직전 (`rateQuoteId`,`usdRate`,유효윈도) |
| `POST /api/v1/trading/settings/toggle` | FX 모달 확인 (`{"categoryName":"EXCHANGE_INFO_CHECK","turnedOn":true}`) |

- **post-prepare FX 분기:** `prepare 200` + `needExchange>0` 이면 web 은 `create` 전에 환전 동의 모달. CLI 는 여기서 멈추고 operator 가이드 후 `accept_fx_consent=true` 일 때만 `create` 진행.

### 5.5 주문 상태기계 (관찰 기반)

```
entered-page → buy-preview → sell-preview → product-risk-ack-required
  → prepare(422 insufficient | 200) → [funding/FX 분기] → create
  → accepted-pending | filled-immediately
  → amend(available-actions → correct/prepare → correct) → pending-reconciled
  → cancel(available-actions → cancel/prepare → cancel) | bulk-cancel
  → filled-and-completed-history-visible
```
- **성공을 pending 만으로 단정 금지** — marketable 주문은 즉시 pending 에서 사라짐. **completed history 까지 확인**해야 reconcile 정확.
- **ambiguous submit(타임아웃/응답 유실)은 자동 재시도 금지**, 반드시 order-history fetch 로 reconcile.
- 정규화 success 모델: `accepted_pending` / `filled_immediately` / `accepted_but_unknown`. 실패 클래스: `insufficient_buying_power` / `funding_required` / `fx_consent_required` / `product_ack_required`.

---

## 6. 세션·인증 (web 쿠키 모델)

공식 OAuth2 와 완전히 다릅니다 — 웹 내부는 **브라우저 로그인 세션** 재사용.

- **로그인 플로(Go 로 재구현 금지, Python 브라우저 헬퍼가 수동 로그인 후 상태 추출):**
  `POST /api/v2/login/wts/toss/cert-init` → `.../qr` → 반복 `GET .../status` → `POST .../toss` → `POST /api/v3/login/ticket`
- **쿠키:** `SESSION`,`XSRF-TOKEN`,`UTK`,`LTK`,`FTK`,`BTK`,`deviceId`,`browserSessionId`. **로컬스토리지:** `WTS-DEVICE-ID`,`login-method`(이 둘로 로그인 성공 판정),`qr-tabId`,`WTS-SYNC-SEED`.
- **세션 수명 (두 종류):**

  | SESSION 종류 | idle 타임아웃 | 트리거 |
  | --- | --- | --- |
  | session-scoped (QR 직후 기본) | **≈1시간 sliding**(매 호출마다 now+1h) | `POST /api/v3/login/ticket` |
  | persistent (장기) | 쿠키 idle 면제(Max-Age 1년) | 폰에서 "이 기기 로그인 유지" 확인 후 `POST /api/v1/wts-login-device/check-with-login` |

- **서버측 활동 만료 ~7일** (쿠키 1년과 별개): `GET /api/v1/session/expired-at`. 연장 체인:
  `POST /api/v1/wts-login-extend/doc/request`(폰 푸시) → poll `GET .../{txId}/status`(REQUESTED→COMPLETED) → **`POST /api/v1/wts-login-extend/{txId}/state`(★ 이 finalize 없으면 만료시각 미연장)** → `GET /session/expired-at`.
- **fingerprinting:** 토스는 기본 Go UA(`Go-http-client/1.1`)를 403. 브라우저형 UA(Chrome) 필요.
- **logout 함정:** 일부 2xx 응답이 `Set-Cookie: SESSION=; Max-Age=0`(SameSite=Lax) 를 보냄 → 브라우저/CLI 모두 무시(기존 SESSION 은 SameSite=Strict). **CookieJar 를 순진하게 적용하면 자기 세션을 파괴.** 규칙: `SESSION=; Max-Age=0` delete 지시 절대 적용 금지.

> **무인 운영 비교:** web session 은 `auth extend`(폰 푸시 1탭/~7일)로 연장되나 무인 환경(cron/server)은 그 1탭조차 불가 → 결국 끊김. **무인 시나리오는 공식 OAuth2 토큰(secret 자가갱신)이 정답.** 대화형·넓은표면은 web 이 정답.

---

## 7. 우리 프로젝트 활용 가이드 (어떤 표면을 언제)

| 필요 | 쓸 곳 |
| --- | --- |
| 수급·시장지수·인기순위·AI 시그널·조건검색 | **web public** (§2.2) — 공식에 없음, 로그인 불필요 |
| 다종 분봉·체결강도 등 풍부한 시세 | **web public** (§2.1) — 공식은 1분/일봉만 |
| 거래내역 ledger·관심종목 | **web auth** (§3.2/§3.3) — 공식에 없음 |
| 실시간 알림 | **web SSE** (§4) — 공식은 REST only |
| 계좌·보유·시세·주문(겹치는 기능) | 대화형=web / **무인=공식 OAuth2** / web 장애 시=공식 fallback |
| 합법성·배포·컴플라이언스 민감 | **공식 OAuth2** ([toss-open-api-structure-and-functional-spec-ko.md](./toss-open-api-structure-and-functional-spec-ko.md)) |
| 선물옵션·해외 깊이·채권 | 둘 다 없음 → KIS 검토 |

`tossctl` 명령 ↔ 백엔드 매핑(참고): `quote flows/market index/market ranking/market signals/market screener`, `watchlist *`, `transactions *`, `push listen` 은 **web 전용**. `account/portfolio/quote/orders/order place·amend·cancel/candle` 은 web↔공식 겹침.

---

*작성: Claude. 1차 소스 = `../tossinvest-cli`(JungHoonGhae) reverse-engineering·trading·push·auth 문서. 비공식 표면이라 예고 없이 변경/차단 가능 — 사용 전 ToS 및 최신 캡처 재확인 필수. 점검일 2026-06-17 (KST).*
