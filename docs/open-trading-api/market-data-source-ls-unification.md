# 시장데이터 소스 경계 — 과거 store-only · live LS/공식 원천

> BT-P4 범위 정정 (2026-10-25 Codx): LS 단일 원천 전환 당시 WTS 이력이다. 현재 캔들 equity 원천은 국장=한투·미장=LS이며, 아래 LS 국내 원천·feed/Redis·안전창 설명은 현행 계약이 아니다. 현재 캔들 구조는 루트 `PROJECT_STRUCTURE_AND_SERVICES.md`가 정본이다.

목적은 일반 시세·차트·호가·지수·분석·백테스트의 KIS 자동 소비를 없애고,
아래 사용자 승인 예외와 명시 선택한 주문·계좌·잔고·체결통보·수동 호환 표면만 남기는 것이다.

## 불변 계약

- 과거 가격은 canonical candle store만 읽는다. 결손은 E1 durable store-miss 요청과 typed
  unavailable로 끝나며 소비자가 LS/KIS/Toss/Alpha/yfinance로 동기 폴백하지 않는다.
- 당일 실시간·현재 시세와 비가격 데이터는 `cache → LS/해당 데이터의 직접 공식 원천`
  순서이며, 같은 source의 stale 외에 다른 broker 가격으로 바꾸지 않는다.
- LS 장애·누락·freshness 실패는 same-source `stale` 또는 `unavailable`로 끝낸다. KIS로
  자동 폴백하지 않는다.
- 모든 LS REST 전송은 `ls-coordinator`의 TR별 rate table과 lane을 거친다. 과거 500+100,
  600, 설정상 1,200은 실행 충돌 회피 상한의 이력이지 LS 일 quota가 아니다.
- coordinator는 동일 cursor 12회·5분 무진전·예상시간 3배만 30초 circuit으로 막고 정상
  총 작업량은 자르지 않는다. 원장 회전·권한과 재시작 뒤 마지막 grant의 잔여 TR 간격을
  복원하며, caller는 coordinator 재시작과 LS throttle/transport/5xx에 backoff+jitter한다.
- 사용자 2026-09-02 P3R-B v3 결정으로 NQ/ES 분석의 KIS CME 예외를 철회했다.
  사내 QQQ/SPY 등락률 프록시가 1차이며 실패는 빈 섹션+사유로 닫는다.
- `generated_*`, explorer, MCP, 예제와 `docs/open-trading-api/openapi.yaml`의 registry-backed
  KIS quote 표면은 수동 호환 자산이다. UI·worker·TradingAgents·백테스트의 자동 소비자가 아니다.
- 주문·계좌 요청은 provider를 명시해야 한다. 누락/unknown을 KIS로 바꾸지 않는다.

## 현재 원천

| 데이터 | 정본 원천·경로 |
|---|---|
| 국내 실시간 체결·호가·VI·장운영 | LS WS `S3_/K3_/NS3/US3`, `H1_/HA_/NH1/UH1`, `VI/JIF` → Redis `md:*` |
| 미국 실시간 체결·호가 | LS WS `GSC/GSH` → Redis `md:*` |
| 국내 현재가·펀더멘털 | Redis → LS `t1102/t3320/t1926`; 누락 시 unavailable |
| 국내·미국 캔들/백테스트 | 파일 candle store only; writer만 LS `t8451/t8452/g3203/g3204` 사용 |
| 국내 지수 | live catalog/quote는 LS `t8424/t1511`, 가격 시계열은 `index/krx` store; writer만 한투 `FHKUP03500100/FHKUP03500200`(현행 원천표: 국장=한투, 코어 `provider_for`), 연봉은 로컬 fold |
| 미국 지수·beta/alpha | `index/us` store only; writer만 LS `t3518` 사용 |
| 시장 투자자 | 장중 LS `t1602`/BMT·NBT·UBT, 기간 LS `t1665` |
| 종목 투자자·회원사 | LS `t1702/t1752`; 장중 종목별 추정곡선은 미지원 |
| 선택 종목 공매도·대차 | LS `t1927/t1941`; 전종목 공매도 ranking fan-out은 만들지 않음 |
| 국내 선물옵션 | LS `t9943/t8434/t2111/t2112/t2424` |
| NQ/ES | LS GSC/GSH Redis QQQ/SPY 등락률 전용 프록시; 포지션은 CFTC TFF Futures Only 주간 자료. LS `o3101/o3105/o3106`은 observer 진단 전용 |
| NPS 평가 | LS realtime snapshot + candle store bulk join |
| 국내 종목 master | LS `t8436(gubun=0)`; ETF/ETN·`bu12gubun`·SPAC 메타데이터 보존 |
| 미국 종목 master | Nasdaq Trader `nasdaqlisted.txt` + `otherlisted.txt` parity 중. 통과 전 KIS 공개 파일은 읽기 전용 안전망 |

`t1702`는 비실시간 일별 추정/집계이며 확정·장중 ranking으로 부르지 않는다. `t1602` 장중
시장 축, `t1665` 기간 시장 축, 종목별 장중 곡선 미지원은 서로 다른 의미다.

국내 hero의 52주·시총·외인비율·PER/PBR/EPS/BPS·신용은 core
`/api/ls/domestic-fundamentals/:code`의 `t1102+t3320+t1926`, 미장 hero 상세는
`/api/ls/overseas-quote/:symbol`의 `g3101`을 쓴다. 국내선물 master 표본은 `t9943` 뒤
`t8434` 다종목 현재가로 보강한다. 0404 일별 시장 투자자는 gateway
`/api/markets/investor-daily-trend`가 `t1665`의 실제 응답 거래일을 그대로 basis date로
내린다. 어느 필드도 없으면 mock 숫자나 KIS 과거 캐시로 채우지 않고 partial·unsupported·
unavailable을 구분한다.

국내 fundamentals cold 조회는 125ms·250ms backoff로 최대 3회 시도하고 마지막 실패에서만
24시간 stale cache를 검토한다. 프론트 hero도 HTTP 성공 안의 `fundamentals_unavailable`을
400ms·800ms 두 번 재조회하되, 마지막 사유는 그대로 표시한다. 어느 단계도 KIS로 폴백하지 않는다.

## 서비스 경계

- `ls-market-feed`: 실시간 WS와 `t8436` 국내 universe. `LS_FEED_INCLUDE_NONCOMMON=1`로
  거래 가능한 ETF·ETN·우선주·스팩까지 정본에 남긴다.
- `api-gateway`: Redis/store 응답 정규화, LS REST 프록시, execution provider gate.
- `core-engine-rust`: LS ingestion·live 지수/미세구조·master와 Rust backtest/watch-bot.
  `/api/candles/history/:asset/:market/:symbol`은 broker client 없는 store-only reader다.
- `context-service`: TradingAgents가 소비하는 단일 수집 경계. KR 미세구조는 LS,
  US NQ/ES는 사내 QQQ/SPY 방향 프록시+CFTC이며 선물 절대가격·호가를 합성하지 않는다.
- `TradingAgents`: `scope=market` context bundle만 소비하며 별도 KIS REST/WS 구현이 없다.
- `lean-backtester`: read-only mounted candle store를 직접 투영한다. DB·gateway·broker
  fallback이나 KIS credential을 요구하지 않는다.

데스크 계좌의 보유 수량·평균단가·주문가능수량은 명시 실행 브로커의 30초 REST
스냅샷이 계속 권위다. 보유 코드는 워치리스트와 같은 LS quote SSE 한 연결의 구독
합집합에 들어가며, 선택 탭과 자기서술 축이 정확히 같은 틱만 현재가·평가금액·평가손익·
수익률에 반영한다. 국장은 J/NX/UN, 미장은 ET daytime/premarket/regular/after 축을
교차 사용하지 않는다. 총 평가는 보유평가액 delta만 반영해 현금·기타 자산을 보존한다.

## KIS에 남는 것

- 사용자가 `provider=kis`로 고른 국내·해외 주문/정정/취소
- 활성 KIS 계좌·잔고·미체결·주문이력과 KIS 주문 감시용 체결통보 WS
- KIS 주문 티켓에 필요한 휴장·결제·주문가능 metadata
- 사용자가 직접 호출하는 generated API·explorer·MCP·예제
- Nasdaq parity 완료 전의 공개 US master 파일(인증 없는 임시 읽기 전용 안전망)

KIS 시장시세용 `KISDataProvider`와 가격 WebSocket은 import 호환 stub만 남고 네트워크 전에
fail-closed한다. 체결통보 구독은 execution 경계 안에서 계속 허용한다.

Gateway KIS REST는 `execution` 또는 `manual` origin이 없는 `unclassified` 요청을 네트워크
전에 거부한다. tokenP metric TR label은 Gateway와 core 모두 `oauth2/tokenP`로 맞춘다.
market trend recorder는 한 30초 tick의 같은 종목 묶음을 prod/paper·사용자 config 사이에서
한 번만 `BatchLast`하고, 빈 watchlist config는 백그라운드 기록 대상에서 제외한다.

## 미국 master parity 게이트

`POST /api/us-symbols/nasdaq-parity`는 공식 디렉터리 두 건만 받아
`nasdaq-master/{us-master-latest,parity-latest}.json`을 만든다. `otherlisted`의 `A`와 `N`만
각각 AMEX/NYSE로 정규화하며 NYSE Arca(`P`), Cboe/BATS(`Z`), IEX(`V`)를 AMEX로
재명명하지 않는다. count/symbol/exchange/ETF/핵심 표본과 LS 실제 구독 표본이 전부
일치하기 전에는 `promotion_allowed=false`이며 기존 `us-symbols.json`을 덮지 않는다.
