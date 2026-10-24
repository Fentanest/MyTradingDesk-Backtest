# 포트폴리오 read model·자동 일별 TWR 운영 계약

> BT-P4 범위 정정 (2026-10-25 Codx): WTS 계좌·포트폴리오의 보존 문서다. 캔들 저장소에는 계좌·주문 서비스가 없다. 현재 캔들 구조는 루트 `PROJECT_STRUCTURE_AND_SERVICES.md`가 정본이다.

## HTTP 경계와 호출표

`/trading/portfolio`는 설정된 KIS·키움·LS·토스 production 계좌를 한 화면에
모으는 조회 전용 화면이다. 사용자 승인에 따라 키움을 포함한 잔고 조회는 페이지
진입 시 자동 실행한다. 주문·정정·취소 API는 이 흐름에서 호출하지 않는다.

| method/path | 인증 | 동작 |
| --- | --- | --- |
| `GET /api/portfolio/snapshots` | 없음 | 영속 Overview cache를 즉시 반환하고 `fast_balance`를 백그라운드 시작/합류 |
| `GET /api/portfolio/overview` | 없음 | 같은 `fast_balance` singleflight에 합류한 뒤 최신 cache 반환 |
| `GET /api/portfolio/performance` | 없음 | 최신 Overview cache와 저장 snapshot으로 페이지 DTO 생성 |
| `GET /api/portfolio/public-performance` | 없음 | 저장 snapshot만 읽어 날짜·전체 상대수익률 전용 기존 DTO 반환 |
| `GET /api/portfolio/pricing/settings` | 없음 | 비용 기본 계약·계좌별 현재 적용 값·opaque account 목록 반환 |
| `POST /api/portfolio/projection` | 없음 | 마지막 성공 Overview와 요청 SSE 가격만으로 가정 청산 비용/수익률 계산 |
| `POST /api/portfolio/snapshots/capture` | operator bearer + one-shot challenge | `daily_full`과 종가/환율 finality를 확인해 수동 snapshot 저장 |
| `PATCH/DELETE /api/portfolio/pricing/settings/...` | operator bearer + one-shot challenge | 숫자 leaf sparse patch·행/전체 복원·계좌 요율 profile 저장 |

네 GET은 모두 `200`과 `Cache-Control: no-store`를 사용한다. cache가 없거나 broker
갱신이 실패해도 공개 오류 좌표만 가진 빈/stale DTO로 응답한다. `POST capture`는
token 부재·불일치 시 `401`이고 operation class/scope는
`portfolio_snapshot_capture`/`portfolio-global`이다. 설정 쓰기는
`pricing_settings_update`와 `pricing:<account_ref>:<row_id|__all__|__profile__>`
RequestID scope를 쓴다. `X-User-Id`를 actor나 KIS
token-cache identity로 사용하지 않는다.

페이지 GET의 `data` exact-key는 다음뿐이다.

```text
schema_version, as_of, next_refresh_at, stale,
holdings, valuations, twr, period_returns_pct, broker_errors
```

`holdings`는 broker/label/opaque `account_ref`, 종목, 수량, 가격, 평가액, 손익,
가격수익률만 가진다. `valuations`는 KRW NAV와 상태/종목 수/조정 상태만 가진다.
`twr`는 날짜와 비율만 가진다. 현금, transaction, cash flow, 실계좌번호, profile,
broker 원문 오류는 필드 자체가 없다. `public-performance`의 기존 exact-key
`schema_version/as_of_date/status/curve/period_returns_pct`도 바꾸지 않는다.

web-gateway의 LAN 주소로 접속한 브라우저에도 같은 무토큰 읽기 계약이 적용된다.
Gateway CORS는 credential 없이 `Allow-Origin: *`이며 bearer를 요구하지 않는다.
따라서 이 DTO는 LAN 공개 정보로 취급해야 한다. API Gateway의 `2997`(호스트 게시 `3097`)은
`127.0.0.1`에만 bind하고 외부/LAN 진입점은 web-gateway 하나로 유지한다.

## 계좌 식별과 저장 경계

계좌번호는 DTO·URL·snapshot 경로에 쓰지 않는다. 시작 때 읽은 32바이트 이상
HMAC key와 broker/계좌 identity로 `acct_...` ref를 만든다. key는
`/run/secrets/api-gateway/portfolio-account-hmac-key`에서 읽고 symlink·짧은 파일을
거부한다. 회전하면 기존 계보와 ref가 달라지므로 백업·이관 계획 없이 회전하지 않는다.
설정 저장소는 `settings/pricing-key-fingerprint.json`에 domain-separated key 지문을
최초 기동 시 원자 기록한다. 이후 지문이 다르면 읽기는 허용하지만 모든 설정 쓰기를
잠근다. 계좌번호·마스킹 계좌번호는 설정 DTO에도 없다.

Overview cache는 아래 두 파일로 분리해 tempfile write, file `fsync`, atomic rename,
directory `fsync`로 저장한다.

```text
data/api-gateway/portfolio/overview/fast_balance.json
data/api-gateway/portfolio/overview/daily_full.json
```

재시작 뒤 두 파일 중 완료 시각이 최신인 유효 cache를 cold-start 화면에 사용한다.
같은 mode 요청은 process-global singleflight로 합치고 완료 뒤 hard cooldown을 둔다.
`fast_balance`는 30초, `daily_full`은 5분이며 query나 수동 호출로 우회할 수 없다.
두 mode는 서로 결과를 공유하지 않지만 같은 broker transport는 직렬화한다.

## 브로커 read와 rate 계약

| broker | `fast_balance` | `daily_full` 추가 작업 | TWR 조정 |
| --- | --- | --- | --- |
| KIS | `GET inquire-balance/TTTC8434R`, `GET overseas inquire-balance/TTTS3012R`, `GET inquire-present-balance/CTRP6504R` | 없음 | `unadjusted` |
| 키움 | `kt00018`, `kt00001(qry_tp=3)`, `ust21070`, `ust21160` | `kt00015` 전 continuation page | 입금·출금이 완전하면 `adjusted` |
| LS | `t0424 charge=0`, `t0424 charge=1`, `COSOQ00201` | 없음 | `unadjusted` |
| 토스 | holdings, commissions | 없음 | `unadjusted` |

KIS 자동 계좌 조회의 origin은 `portfolio_read`다. 이 이름만으로 허용하지 않고 위
세 method/path/TR tuple을 Go client가 정확 일치로 검사한다. broad `manual` origin은
사용하지 않는다. Rust core KIS는 execution-only라 `portfolio_read`도 거부한다.

키움 `kt00018.prsm_dpst_aset_amt`는 총자산 성격이라 현금에 쓰지 않고
`kt00001.d2_entra`만 KRW 현금으로 쓴다. 누락/비수치/실제 0원을 분리하며 관측된
미수·융자·대주/대출 잔액이 0이 아니면 snapshot을 막는다. 1700/1701/1702는 각각
지수 backoff, 전역 cooldown, TR-group cooldown으로 처리한다. retry는 위 조회
tuple에만 최대 3회이고 mutation은 첫 오류를 그대로
종료한다. Toss process-global 시작 간격은 다음과 같다.

- `ACCOUNT`: 1/s
- `ASSET`: 5/s
- `ORDER_INFO`: 6/s, 단 09:00–09:10 Asia/Seoul에는 3/s
- `MARKET_INFO`: 3/s

Toss의 `X-RateLimit-Limit/Remaining/Reset`을 관측하며 `429`에서는
`Retry-After`를 최우선으로 적용한다. GET만 제한 재시도하고 mutation은 재시도하지
않는다. LS `charge=0`의 gross `appamt`와 `sunamt1`만 NAV/TWR에 쓰고 `charge=1`은
종목·수량·가격이 일치한 broker projection 전용이다. projection 호출 실패는 gross
NAV를 실패시키지 않는다. 토스 `cashBuyingPower`는 주문 직전 매수가능금액이라
현금에 쓰지 않는다. 별도 cash/liability 계약이 없어 계좌는 partial로 보존된다.
잔고 차이·체결 내역으로 현금을 역산하지 않는다.

## 비용 계약·설정·projection

기본 계약은 이미지의 `/app/contracts/cost-pricing-defaults.json`이고 네 배열을 분리한다.
`market_charges`는 세금/SEC/TAF, `broker_pricing`은 증권사 수수료,
`broker_cost_sources`는 observed field의 covered/opaque descriptor,
`fx_pricing`은 환전 비용만 소유한다. component registry, predicate/effective range 겹침,
descriptor union, `unverified+resolver_eligible`를 기동 시 fail-closed한다. 계산은 Go
`math/big.Rat` exact decimal이고 행별 rate/min/cap/round 순서와 increment를 따른다.

국내 거래세는 2026-01-02 시행 KOSPI 0.05%+농특세 0.15%, KOSDAQ 0.20%다.
FINRA TAF와 4사 수수료 후보는 값은 보이되 `미검증 · 계산 미사용`이다. 사용자가
계좌별 행을 확인/편집하면 서버가 `user_asserted`로 승격한다. 한투 BanKIS는 계좌
profile 확인 뒤 그 profile 기본 행을 적용한다. 통합축은 KRX/NXT를 같은 입력으로
금액 계산한 후 큰 금액을 쓰며 한쪽이 없으면 `unavailable(incomplete_venue_pair)`다.

오버레이는 `data/api-gateway/settings/accounts/<opaque-ref>/cost-pricing-overrides.json`의
`row_id+patch`만 저장한다. 행 복원은 해당 patch 삭제, 전체 복원은 overrides 전건
삭제다. 세금/축/근거/시행일은 수정할 수 없다. revision은 정렬 canonical 계약 내용,
NUL, 정렬 canonical 유효 overlay 내용을 SHA-256한 값이다.

projection 요청의 가격 키는 `(account_ref, market, symbol)`이며 통화는 서버 보유값이
권위다. 응답은 요청 가격 수가 아니라 보유종목과 1:1이고 가격 누락은
`projection_price=null/unavailable(price_missing)`이다. broker projection TTL 30초,
quote stale 10초/future skew 5초, 프런트 호출 최소간격 1초다. 이 endpoint는
`PortfolioRefresh.Latest()`만 읽고 broker refresh·Overview 재조회·지속 저장을 하지 않는다.
미관측 component가 하나라도 있으면 aggregate 수익률은 null이고 확인된 component만
금액을 표시한다. 체크박스 기본은 세전 가격수익률이며 browser-local 표시 선호만 저장한다.

## 16:10 ET 자동 snapshot

Gateway scheduler는 매 반복마다 `America/New_York`의 민간시각 16:10을 새로 만든다.
고정 UTC/KST offset과 `Add(24h)`는 사용하지 않으므로 DST 시작·종료일에도 현지
16:10이 유지된다. 프로세스가 그 시각 뒤 시작했고 당일 성공 기록이 없으면 즉시
catch-up한다. 실패는 5분 뒤 재시도한다.

자동 실행 순서는 다음과 같다.

1. ET 논리일과 16:00 ET global cutoff+10분 finality를 확인한다.
2. Toss KR/US calendar로 합집합 거래일과 종가 확정을 평가하고 cutoff instant의
   USD/KRW `midRate`를 읽는다.
3. `daily_full`을 시작/합류한다. cache의 시작과 완료가 모두 finality 이후여야 한다.
4. 세 scope snapshot을 atomic 저장하고 당일 성공 state를 기록한다.

양 시장 휴장일은 `market_closed` 성공으로 기록해 무한 재시도를 막는다. automation은
operator principal이나 challenge를 위조하지 않고 아래 별도 secret-free 원장만 쓴다.

```text
data/api-gateway/portfolio/automation/state.json
data/api-gateway/portfolio/automation/ledger.jsonl
```

원장은 논리일, intent/result phase, result/error class, snapshot 수만 담는다. token,
challenge, 계좌 identity, broker 원문은 기록하지 않는다. 기본 활성화이며 운영상 잠시
중지할 때만 `DAILY_PORTFOLIO_SNAPSHOT_ENABLED=false`로 재기동한다.

## 평가일·snapshot·TWR

논리 평가일은 ET 달력일이고 `ts`는 그 날짜 UTC 자정이다. 국장 component는 KRX
15:30 KST, 미장 component는 16:00 ET다. 한 시장 휴장 시 cutoff 이하의 최근 확정
종가와 `holiday:true`를 쓴다. 최신 종가가 finality에도 확정되지 않으면 전일로
조용히 대체하지 않는다. 환율은 Toss `midRate`이며 `rate`는 쓰지 않는다.

각 계좌는 다음 세 scope를 모두 저장한다.

```text
data/api-gateway/portfolio/snapshots/<broker>/<opaque-ref>/kr-regular/<YYYY-MM-DD>.v2.json
data/api-gateway/portfolio/snapshots/<broker>/<opaque-ref>/us-regular/<YYYY-MM-DD>.v2.json
data/api-gateway/portfolio/snapshots/<broker>/<opaque-ref>/global/<YYYY-MM-DD>.v2.json
```

v1 `<YYYY-MM-DD>.json`은 삭제·덮어쓰기 없이 보존하지만 총액만 있어 교정할 수 없으므로
v2 history에서 격리한다. 첫 corrected v2는 `nav_basis=corrected_gross_v2`와
`break_before=true`로 `nav_basis_changed` 기준점 0%를 만들고 둘째 v2부터 새 TWR을
계산한다. 계좌별/공개 공통일 합산 모두 같은 경계를 전파한다. 같은 날짜 재실행은
최초 v2 파일을 보존하는 멱등 동작이다. TWR은 입금 기시·출금 기말
비대칭으로 `r_day=(V_end+withdrawals)/(V_begin+deposits)-1`을 계산한다. 분모 0 이하,
수익률 -100% 이하, non-finite 값은 unavailable이다. 최초 물리 snapshot 이전 성과는
복원하지 않는다. 종목 가격수익률은 `(현재가/평균매입가-1)*100` 표시이며 배당,
수수료, FX는 포함하지 않는다.

## 화면의 실시간 가격과 검증 안전

페이지는 기존 `useQuoteOnlyStream`과 시장 adapter를 재사용한다. 보유 수량·평단은
Overview cache를 보존하고 같은 세션의 quote-only 프레임만 현재가/평가액에 덧씌운다.
KR/US 각각 최대 한 연결이며 새 주문 또는 계좌 endpoint는 만들지 않는다.

단위 테스트와 Playwright는 httptest/JSON/SSE fixture만 사용한다. 실제 키움 계좌에
대한 실주문·정정·취소 테스트는 금지한다. 배포 후 health 확인은 서비스 상태와 공개
DTO만 검사하며 broker 원문·credential·계좌번호를 출력하지 않는다.
