# dry-run·live-order 자동매매 워치봇 동작 설명

기준일: `2026-08-31`

이 문서는 통합 `workspace-ui`의 dry-run 워치봇과 별도 `watch-bot-live-ui`의 live-order 워치봇이 현재 코드 기준으로 실제 무엇을 하는지 설명합니다.

대상 화면:

- `http://<host>:8080/trading/watch-bot`
- `http://<host>:8080/watch-live/watch-bot`

(직결 UI 포트 publish는 폐기됐고, 접근은 web-gateway `8080` 하위 경로가 유일합니다.)

관련 환경 변수:

- `WATCH_BOT_DEFAULT_LIMIT_BASIS`
- `WATCH_BOT_DEFAULT_LIMIT_AMOUNT`
- `WATCH_BOT_DEFAULT_LIMIT_RATIO_PCT`
- `API_GATEWAY_INTERNAL_URL`
- `LS_PROD_ACCOUNT` / `LS_PROD_WS_URL`
- `KIWOOM_PROD_ACCOUNT` / `KIWOOM_PROD_APP_KEY` / `KIWOOM_PROD_SECRET_KEY`

관련 핵심 코드:

- Go 게이트웨이 자동매매 라우트: [apps/open-trading-api/api-gateway-go/handlers/auto_trading.go](/home/better0101/projects/mytradingdesk/apps/open-trading-api/api-gateway-go/handlers/auto_trading.go)
- Rust 워치 봇 런타임: [apps/open-trading-api/core-engine-rust/src/watch_bot.rs](/home/better0101/projects/mytradingdesk/apps/open-trading-api/core-engine-rust/src/watch_bot.rs)
- 라이브 체결 소스: [apps/open-trading-api/core-engine-rust/src/watch_bot/fill_runtime.rs](/home/better0101/projects/mytradingdesk/apps/open-trading-api/core-engine-rust/src/watch_bot/fill_runtime.rs)
- Rust 라우트 등록: [apps/open-trading-api/core-engine-rust/src/main.rs](/home/better0101/projects/mytradingdesk/apps/open-trading-api/core-engine-rust/src/main.rs)
- 공통 작업공간: [apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotWorkspacePage.tsx](/home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotWorkspacePage.tsx)
- 작업 상세: [apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotJobPage.tsx](/home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotJobPage.tsx)
- 종목 상세: [apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotStockPage.tsx](/home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotStockPage.tsx)
- 공통 작업 편집 폼: [apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotJobForm.tsx](/home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotJobForm.tsx)
- 성과 분석 패널: [apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotAnalyticsPanel.tsx](/home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotAnalyticsPanel.tsx)

## 한 줄 결론

현재 자동매매 워치봇은 폐기된 1회 수동 `/execute` 화면과 달리,

- 전략 + 종목 세트를 저장하고
- 백그라운드 루프로 주기적으로 다시 평가하며
- `dry-run` 또는 실제 주문 접수까지 이어질 수 있는

지속 실행형 자동매매 런타임입니다.

## 폐기된 수동 실행 화면과 무엇이 다른가

| 질문 | 폐기된 1회 수동 실행 | 현재 자동매매 워치봇 |
| --- | --- | --- |
| 평가 시점 | 사용자가 `시그널 생성` 버튼을 눌렀을 때 1회 | 저장된 작업이 `interval_seconds`마다 반복 평가 |
| 전략/종목 저장 | 프런트 설정과 실행 목록만 저장 | 작업 단위로 전략/종목/주기/주문정책을 저장 |
| 주문 방식 | 사용자가 모달에서 수동 확정 | `dry-run`이면 기록만, live면 조건 충족 시 자동 주문 |
| 청산 | 사용자가 직접 주문 | `auto_sell=true`면 SELL 신호 시 자동 청산 가능 |
| 안전장치 | 수동 확인 모달 | `dry_run`, `live_confirmed`, `kill switch`, `cooldown`, `pending/holding` 체크 |

수동 `/execute` UI는 S5에서 삭제했습니다. 전략 편집은 `/trading/builder`, 반복 평가와 주문 정책은 `/trading/watch-bot` 또는 `/watch-live/watch-bot`에서 관리합니다.

## 무엇을 저장하나

워치 작업은 사용자/모드별 JSON 파일에 저장되며, dry-run 과 live-order 가 아예 다른 경로를 씁니다.

- dry-run 경로: `data/core-engine/auto-trading/watch-jobs-dry-run/u-<user-id UTF-8 lowercase hex>/<mode>.json`
- live-order 경로: `data/core-engine/auto-trading/watch-jobs-live-order/u-<user-id UTF-8 lowercase hex>/<mode>.json`
- legacy 단일 경로: `data/core-engine/auto-trading/watch-jobs/<user>/<mode>.json`
  현재 부팅 시 `watch-jobs-migrating/u-<raw user hex>`로 먼저 원자 이동한 뒤 `dry_run` 플래그
  기준으로 새 두 경로에 분리 저장하고 원본을 회수합니다. 중간 종료 때는 다음 부팅이 동일 내용의
  이미 저장된 대상을 확인한 뒤 나머지를 이어서 이관하므로 구·신 사본의 중복 key로 잠기지 않습니다.

사용자 ID는 앞뒤 공백을 제거한 raw 문자열을 메모리 identity로 쓰며, workspace·task key는
user/mode/kind/job 필드를 가진 구조체입니다. 저장 디렉터리의 `u-...` 표현은 그 ID의 UTF-8 바이트를
가역적으로 인코딩하므로 `a@b.com`·`a.b.com`·`a_b_com`과 비ASCII·`::` ID가 서로 충돌하지 않습니다.
옛 손실 치환 디렉터리는 그 안의 모든 JSON 본문이 같은 raw ID를 증명하고 새 대상이 비어 있을 때만
디렉터리 단위로 원자 이행합니다. 손상·혼재·대상 충돌이면 구/신 alias를 unavailable로 잠그고 원본
바이트를 보존합니다.

한 작업에는 아래가 들어갑니다.

- 작업 이름
- 전략 id / 전략 이름 / 전략 종류
- 파라미터 override
- 로컬 전략일 경우 `builder_state`
- 감시 종목 목록
- 감시 주기(`interval_seconds`)
- BUY 수량(`quantity_per_trade`)
- 전략 캔들 기준(`signal_timeframe`: `daily` 또는 `minute`)
- 한도 기준(`position_limit_basis`)
- 종목 한도금액(`position_limit_amount`)
- 종목 한도 비중(`position_limit_ratio_pct`)
- `paper_starting_cash`
- `dry_run`
- `auto_sell`
- `cooldown_seconds`
- runtime 상태
- 종목별 최근 신호 / 가격 / 보유수량 / 미체결 / 최근 주문 상태
- 작업별 계좌 스냅샷 / 성과 요약 / 자산곡선 / 체결·주문 이력
- 종목별 job-owned provenance·provider/profile/account/currency scope와 소유권 진단
- 최근 이벤트 로그

live job-owned provenance의 wire 값은
`fill | operator_confirmed | config_inferred | unknown`입니다. 권위 있는 broker ownership·주문 scope로
쓸 수 있는 값은 실제 체결에서 온 `fill`과 완전한 scope를 운영자가 확인한 `operator_confirmed`뿐입니다.
`config_inferred`는 호환을 위해 예약됐지만 현행 producer는 0건이며, `unknown`과 임의의 미지 값도
모두 비권위로 fail-closed합니다. 새 `config_inferred` producer는 별도 schema migration과 근거 없이
추가하지 않습니다.

소유권 원장을 포함한 잡 전체 저장은 잡별 단조 `state_revision`을 비교하는 CAS를 통과해야 합니다.
평가 시작 뒤 설정·position·주문·체결·이벤트가 바뀌었거나 잡이 삭제·재생성되면 이전 snapshot은
저장하지 않고 유계 백오프로 최신 상태에서 다시 평가합니다. 같은 mismatch 값의 새 관측시각·관측 ID와
event-source 상태 같은 freshness telemetry는 business revision을 올리지 않으며, 평가 결과를 합칠 때도
현재 telemetry와 진단 축을 보존합니다. 실행 scope 무결성과 broker 수량 불일치는 서로 지우지 않는 두
진단 축이며, workspace 단위 reducer가 실행 중이 아닌 잡까지 함께 갱신합니다.

| 영속 필드 묶음 | 단일 소유 writer | 평가 CAS revision |
| --- | --- | --- |
| `runtime.event_sources` 상태·거부 telemetry | quote/fill source supervisor | 올리지 않음, 평가 commit이 현재 map 보존 |
| position `scope_*` 전체 tuple | `apply_position_scope_axis`(workspace semantic reducer, migration/operator lifecycle) | 의미 변경 시 올림 |
| position `mismatch_*` 상태·수량·귀속 판정 | workspace broker-observation reducer | 의미 변경 시 올림 |
| observation id·최근 관측시각 freshness | workspace broker-observation reducer | 올리지 않음, 평가 commit이 현재 telemetry 보존 |
| 설정·ownership position·주문·fill·평가 결과 | API/operator/evaluation의 각 reducer | strict equality CAS 유지 |

workspace 파일을 읽지 못하거나 경로 identity가 내용과 다르거나 같은 key가 중복되면 해당
workspace는 unavailable로 남습니다. 조회·변경 API는 명시 오류를 내며 빈 workspace로 덮어쓰지
않습니다. 저장 실패도 메모리 상태를 직전 durable snapshot으로 복원하고, 새 잡을 기동하거나 성공
응답을 내지 않습니다. 종류 전체를 열거할 수 없으면 그 종류의 알려진 잡도 자동 기동하지 않습니다.
인코딩된 사용자 디렉터리 안의 mode 열거가 실패하면 종류 전체가 아니라 복원한 그 사용자의 prod·vps만
unavailable로 좁힙니다. emergency stop은 exact task를 먼저 중지한 뒤 workspace 비활성화를 내구
저장합니다. 그 저장이 실패하면
`auto-trading/watch-job-stop-intents/<kind>/<encoded-user>/<mode>/<encoded-job>.json`에 fsync된
stop-intent를 남기며, 다음 bootstrap은 잡 시작 목록을 만들기 전에 이를 적용합니다. 비활성 상태가
durable해진 뒤에만 intent를 회수합니다. 두 저장이 모두 실패하면 현재 task 정지는 유지하지만 다음
프로세스 차단을 약속하지 않고 해당 workspace를 치명 오류/unavailable로 표시합니다.

## 어떤 전략을 가져오나

dry/live 워치봇은 전략 빌더와 같은 전략 소스를 씁니다.

1. 서버 템플릿 기본 전략
2. 사용자 볼륨에 저장된 `내 전략`

즉 `/trading/builder`에서 만든 로컬 전략을 워치봇에서 그대로 선택할 수 있고, 로컬 전략은 `builder_state`까지 같이 저장돼 Rust 워커가 같은 조건식으로 평가합니다.

## 실제 실행 루프

작업이 `enabled=true`로 시작되면 Rust `WatchBotManager`가 loop를 띄웁니다.

작업 1회 cycle에서 하는 일:

1. 감시 종목별 candle history를 읽습니다.
2. 영속 candle store가 부족하면 같은 시장의 context cache와 LS 차트 경로까지만 조회합니다. 모두 부족하면 해당 종목 평가를 `unavailable`로 끝냅니다.
3. 전략 조건을 평가해 `BUY / SELL / HOLD`를 계산합니다.
4. 같은 시그널이 이미 처리됐는지 `last_processed_signal_key`로 막습니다.
5. 최근 시도 시각이 `cooldown_seconds` 안이면 건너뜁니다.
6. 게이트웨이 batch quote로 현재가를 읽습니다. LS `recv_ts`가 10초 이내인 종목만
   실시간으로 인정하고, 오래됐거나 비어 있으면 KIS batch로 보완하지 않고 해당 live BUY를
   차단합니다.
7. live workspace는 게이트웨이를 통해 현재 보유 수량, 미체결 주문, 계좌 요약을 읽습니다.
   같은 정확한 provider/profile/account/currency 범위의 stopped 잡까지 job-owned 수량을 합산해
   broker quantity와 비교합니다. 성공한 빈 응답, 조회 실패, 접근할 수 없는 과거 scope는 서로
   다른 상태이며 조회 실패는 직전 진단을 지우지 않습니다.
8. dry-run workspace는 실제 계좌 대신 `paper_starting_cash` 기반 가상 현금/가상 포지션 원장을 씁니다.
9. `pending_qty > 0`이면 중복 주문을 막습니다.
10. `BUY`면 `quantity_per_trade`를 기본값으로 삼되, 설정된 `한도금액/비중` 안에서 수량을 자동 축소하거나 차단합니다.
11. `SELL`이고 `auto_sell=true`이며 작업 소유 수량이 있으면 청산 후보를 만듭니다. dry-run은
    가상 작업 원장의 소유 수량만 사용하고, live는 그 수량을 브로커 매도가능 수량으로 한 번 더
    줄입니다. live 계좌에서 해당 종목을 확인하지 못하면 0주로 단정하지 않고 별도 사유로 차단합니다.
    position의 권위 scope가 현재 실행 scope와 다르거나 불명확하면 같은 종목의 다른 계좌 보유를
    추측하지 않고 BUY와 SELL을 모두 차단합니다.
12. `dry_run=true`면 주문을 내지 않고 가상 체결/가상 현금/가상 포지션/손익/자산곡선을 즉시 갱신합니다.
13. live면 provider/account/profile과 제출 수량을 가진 client intent를 외부 주문 호출 **전에** 원자 파일에 fsync합니다.
14. KIS 직접 주문 또는 4사 Gateway 주문 어댑터로 접수한 뒤 broker order id를 같은 intent에 즉시 결합합니다. 응답이 불명확하면 주문이력 대사 전 재전송을 막습니다.
15. KIS `H0STCNI0/H0GSCNI0`, LS `SC1/AS1`, 키움 국내 `00`·미장 `F5` 네이티브 체결통보와 4사 주문이력 누적 cursor가 잡 소유 주문의 실제 증분 체결만 공통 사건으로 만들고, 원장·현금·평단·전략 수량을 먼저 갱신한 뒤 그래프를 평가합니다. 토스는 push가 없어 `OPEN+CLOSED` cursor 폴링이 권위 소스이며 지연될 수 있습니다.

평가 snapshot의 terminal fill fold는 provenance·accounting만 갱신하고 scope를 스스로 판정하지 않습니다.
평가 저장 경계가 현재 resolved broker account를 workspace semantic reducer에 넘겨 완전한 scope tuple을
같은 fsync에 만들므로, 오래된 clone이 더 높은 revision의 잘못된 `authoritative` 값으로 계좌 mismatch를
지우지 못합니다. 평가 CAS 경합 예산이 소진돼도 160ms 반복으로 들어가지 않고 설정된 poll 주기로
물러나며, `runtime.event_sources["evaluation-contention"]`에 non-error `degraded` 상태와 재시도 수를
남깁니다.

시장 데스크의 주문 활동 패널은 이 REST 폴과 별도로 KIS 체결통보 WS를 수신합니다.
국장은 `H0STCNI0/9`, 미장은 `H0GSCNI0/9`를 계좌 HTS ID로 구독하며, 비정상
close/error에는 1초부터 최대 30초까지 지수 백오프로 같은 문맥을 재구독합니다.
로그아웃·시장/브로커 전환·숨김 탭 cleanup은 연결과 예약 재시도를 함께 취소합니다.

추가로 현재 구현은 `blocked` 상태를 저장만 해두고 끝내지 않습니다.

- `cash_blocked`
  - 다음 cycle에서 가상/실계좌 가용 현금이 다시 주문 가능 수준이 되면 자동으로 `retry_ready`로 풀고 같은 cycle에서 다시 평가합니다.
- `limit_blocked`
  - 다음 cycle에서 종목 한도금액/비중, 보유수량, 가격 조건이 다시 만족되면 자동으로 `retry_ready`로 풀고 다시 계산합니다.
- 수동 `run-now`나 `공통 설정 저장 후 실행 중 작업 반영`
  - 여전히 blocked reset을 같이 수행하지만, 이제는 그 버튼을 누르지 않아도 조건이 풀린 뒤 다음 틱에서 자동 재시도가 가능합니다.

### 시장·VI 안전 게이트

- 국장 잡은 국내 캔들·계좌·주문만, 미장 잡은 `candle-store/us`·해외 계좌·해외 주문만 사용합니다. 한 잡에 두 시장을 섞거나 미장 결손을 국내 경로로 채우지 않습니다. 미장 조회 거래소 `BAQ/BAY/BAA`는 주문 경계에서 `NASD/NYSE/AMEX`로 바꿉니다.
- 국장 live BUY 전에는 게이트웨이 `/api/markets/realtime/status`가 LS 핵심 shard 전부
  연결을 보고하는지 확인하고, `/vi`의 active 종목과 `/market-status`의 명시적
  sidecar/circuit `on`을 읽습니다. 확인 실패·부분 연결·VI·시장 halt 중에는 신규 진입을
  차단합니다.
- 위 게이트는 `dry-run`과 SELL 청산을 막지 않습니다.
- 지정가 live 주문의 기준 가격은 LS `recv_ts`가 10초 이내여야 합니다. LS가 일부
  종목만 신선해도 나머지를 종가나 KIS batch로 조용히 채우지 않고,
  신선한 가격을 못 얻으면 해당 지정가 주문을 차단합니다. 시장가와 dry-run의 기존
  정책은 이 수리에서 바꾸지 않았습니다.

## 어떤 캔들을 참조하나

현재 워치 봇의 전략 평가는 작업별 `signal_timeframe` 설정을 따릅니다.

- `daily`
  - 국장/미장 각 시장의 영속 candle store를 먼저 읽고 허용된 시장별 보완 경로만 사용합니다.
  - signal evaluation: 최근 완료 일봉 시계열의 마지막 bar
- `minute`
  - 영속 분봉과 같은 시장의 live feed를 병합합니다.
  - signal evaluation: 현재 거래일의 최근 완료 분봉
- live price overlay: 같은 cycle 안에서 게이트웨이 batch quote 현재가를 읽어 주문 금액과 평가손익 계산에 반영

기본 `bar_close`와 세션 사건은 polling 경계에서, `quote_tick`과 fill 계열은 실제 라이브 사건에서 평가됩니다. polling 값이나 주문 접수를 체결/틱 사건으로 꾸미지 않습니다.

여섯 평가 시점(`bar_close`, `session_open`, `session_close`, `quote_tick`,
`order_fill`, `position_closed`)은 한 graph plan에 함께 둘 수 있다. timer loop는 앞의
세 주기 entrypoint만 열고 quote/fill source는 뒤의 live 사건을 exact dispatch한다.
`position_closed`는 작업 소유 SELL fill이 전략 수량을 양수에서 0으로 바꾼 경우에만
`order_fill`에서 파생한다. 이 전체 배선은 `watch_bot::cycle`의 단일 통합 테스트가
loopback capability fixture만으로 함께 검증한다.

## 공통 실행 설정은 어떻게 쓰나

대시보드 최상단에는 작업별 설정과 별도로 `공통 실행 설정` 카드가 있습니다.

- `3003 dry-run`
  - `가상 시작 자금`
  - `수수료`
  - `거래세`
  - `슬리피지`
- `3004 live-order`
  - `실계좌 예수금 / 평가금액 / 매입금액 / 총자산`
  - `수수료`
  - `거래세`
  - `슬리피지`

이 설정은 workspace 공통값이라 새 작업과 기존 작업이 같이 참조합니다.

- `3003`의 기본 `가상 시작 자금`은 이제 `1억원`입니다.
- dry-run 의 `paper_starting_cash` 는 새 작업과 기존 dry-run 작업 설정에 공통 반영됩니다.
- 수수료/거래세/슬리피지는 `3003`, `3004` 모두 동일하게 주문 금액·손익·비용 분석에 반영됩니다.
- 실행 중 작업이 있을 때 저장하면 대시보드가 즉시 해당 작업들을 다시 평가해 변경값이 바로 반영되도록 설계했습니다.
- 이 재평가 직전에는 기존 `cash_blocked`, `limit_blocked` 상태를 함께 초기화합니다. 즉 `공통 설정 저장 후 실행 중 작업 반영`은 더 이상 막혀 있던 BUY를 같은 signal key / cooldown 때문에 그대로 방치하지 않고, 재평가 가능 상태로 되돌린 뒤 다시 계산합니다.
- live-order 에서는 이 즉시 반영이 실제 주문으로 이어질 수 있으므로 `live_confirmed` 확인이 필요합니다.

## 장중 값은 얼마나 자주 갱신되나

프런트 대시보드와 상세 화면은 현재 주기적 재조회를 같이 사용합니다.

- 대시보드(`/watch-bot`)
- 작업 상세(`/watch-bot/jobs/:jobId`)
- 종목 상세(`/watch-bot/jobs/:jobId/stocks/:stockCode`)

위 세 화면은 약 `15초`마다 다시 조회하고, 브라우저 탭이 다시 보이거나 포커스를 되찾을 때도 즉시 한 번 더 새로 읽습니다.

백엔드 현재가 갱신도 장 상태를 고려합니다.

- watch-bot batch 현재가 조회는 `UN -> NX -> J` 순으로 동일 LS 세션 축만 시도합니다. LS 수신시각이
  10초를 넘은 종목과 LS가 일부만 반환한 경우의 누락 종목은 KIS batch로 보완하지 않고
  stale/unavailable로 남깁니다.
- 따라서 오전/오후 NXT가 열려 있는 구간에서는 이전보다 `최근가 / 미실현손익 / 누적 수익률`이 `J` 종가에만 머물지 않고, 통합/NXT 쪽 값을 먼저 반영하려고 시도합니다.

## 새 워치 작업 등록은 어떻게 하나

이제 새 작업 등록은 인라인 폼이 아니라 `우하단 플로팅 버튼`으로 여는 팝업에서 수행합니다.

- 플로팅 버튼: `새 워치 작업`
- 팝업 안에서 설정:
  - 작업 이름
  - 전략
  - 감시 종목
  - 주기
  - BUY 수량
  - 한도 기준 / 한도금액 / 한도비중
  - 쿨다운
  - SELL 자동 청산
  - `저장 후 즉시 시작`

`저장 후 즉시 시작`을 누르면:

1. 작업을 저장하고
2. 워커를 시작하며
3. 같은 요청 흐름 안에서 `run-now`를 다시 호출해
4. 사용자가 “저장했는데 바로 시작 안 된 것처럼 보이는” 지연을 줄입니다.

즉 현재 구현은 “저장만 하고 다음 스케줄까지 기다리는 방식”이 아니라, 체크되어 있으면 즉시 1회 평가까지 이어집니다.

## 실행 중 작업은 어디서 수정하나

작업 상세(`/watch-bot/jobs/:jobId`)는 이제 읽기 전용이 아니라 `실행 중 작업 편집 화면`입니다.

수정 가능한 항목:

- 작업 이름
- 전략
- 파라미터 값
- 감시 종목
- 주기
- BUY 수량
- 한도 기준 / 한도금액 / 한도비중
- 쿨다운
- SELL 자동 청산

저장 시 동작:

1. 같은 `job_id`로 작업 설정을 덮어써 저장
2. 작업이 `enabled=true`면 워커를 다시 확인
3. 이어서 `run-now`를 호출해 변경사항을 즉시 적용

즉 “실행 중인 작업을 바꾸면 다음 사이클에 언젠가 반영”이 아니라, 저장 직후 바로 한 번 다시 계산하는 흐름입니다.

## 현재 상태에서 어떤 시그널이 나올지 볼 수 있나

작업 상세 우측에는 `실시간 시그널 프리뷰`가 있습니다.

- 전략
- 파라미터
- 감시 종목

을 바꾸면 debounce 후 기존 `3000` 전략 실행 엔진을 재사용해 현재 상태 기준 `BUY / SELL / HOLD`를 다시 계산합니다.

여기서 보이는 것은:

- 종목별 시그널 액션
- 신호 강도
- 이유
- 최근 프리뷰 로그

입니다.

즉 작업 저장 전에도 “지금 이 값이면 어떤 시그널이 나올지”를 바로 확인할 수 있습니다.

## 작업 상태는 언제 저장하나

워치 봇은 상태를 메모리에만 두지 않고, 주요 단계마다 바로 JSON workspace 파일에 저장합니다.

- 작업 저장
- 시작 요청
- 중지 요청
- kill switch on/off
- cycle 시작
- cycle 평가 중
- dry-run 가상 체결 직후
- live 주문 접수 직후
- live 주문 실패 직후
- 다음 실행 시각 예약
- cycle 완료

저장 함수는 임시 파일에 먼저 쓰고 `sync_all` 후 rename 하는 방식이라, `중지`나 `주문 결과` 같은 운영상 중요한 상태가 최대한 즉시 디스크에 남도록 맞춰져 있습니다.

## 성과 차트에는 무엇이 보이나

현재 워치봇 분석 패널은 `3001` 백테스터보다 덜한 축소판이 아니라, 워치봇 운영용 정보를 더 얹은 차트입니다.

- 전략 자산곡선
- 감시 종목 곡선
  - 번호만이 아니라 `종목명(코드)` 기준 legend를 표시합니다.
- `KOSPI`, `KOSDAQ` benchmark curve
  - 감시 종목에 해당 시장 종목이 하나라도 있으면 같이 그립니다.
- `BUY / SELL` 체결 마커
- Drawdown 패널
- hover tooltip
  - 날짜/시간
  - 전략 자산
  - benchmark 값
  - 종목별 가격
  - 낙폭
  - 같은 시점 근처 체결 내역

또한 자산곡선과 Drawdown 패널 사이 간격을 넓혀, curve와 낙폭을 겹쳐 읽을 때 답답하지 않게 조정했습니다.

## 비정상 종료 뒤 복구는 어떻게 보나

프로세스가 비정상 종료되더라도, 다음 부팅에서 enabled 작업은 바로 `recovering` 상태로 올립니다.

- `last_checkpoint_at`
- `last_checkpoint_phase`
- `last_checkpoint_message`
- `recovery_note`

이 네 값으로 “어느 단계까지 저장됐는지”를 대시보드와 작업 상세에서 먼저 확인할 수 있습니다.

예를 들어:

- `cycle_evaluating`
  시그널/주문 판단 중 마지막 저장이 남은 상태
- `sleep_scheduled`
  이번 cycle은 끝났고 다음 실행 시각까지 저장된 상태
- `stop_requested`
  사용자가 중지를 눌러 즉시 저장한 상태
- `bootstrap_recovery`
  재기동 후 이전 enabled 작업을 다시 올리는 중인 상태

## 한도금액/비중 옵션은 어떻게 쓰나

dry/live 워치봇의 BUY 정책에는 두 가지 추가 제한을 걸 수 있습니다.

1. `종목 한도금액`
   - 예: `3,000,000원`
2. `종목 한도 비중`
   - 예: `10%`

둘 다 `한도 기준`과 함께 동작합니다.

- `평가금액 기준`
  - 현재 종목 평가금액과 계좌 총 평가자산 기준으로 계산합니다.
- `매입금액 기준`
  - 현재 종목 매입금액과 계좌 원가성 자산 기준으로 계산합니다.

BUY 신호가 나왔을 때 봇은:

1. 기본 `quantity_per_trade`
2. 현재 보유금액
3. 현재 계좌 총 기준금액
4. 마지막 가격 기준 예상 주문금액

을 같이 보고, 설정된 한도 안에 들어오는 최대 수량으로 주문을 줄입니다.

적용 순서는 아래처럼 보면 됩니다.

1. 시작 수량은 `quantity_per_trade`
2. `position_limit_amount`가 있으면 남은 금액 한도 안으로 1차 축소
3. `position_limit_ratio_pct`가 있으면 남은 비중 한도 안으로 2차 축소
4. 둘 중 더 엄격한 값이 최종 수량
5. `3003`은 마지막에 가상 현금(`paper_starting_cash` 기반)을 다시 보고 BUY 가능 수량을 한 번 더 줄이거나 차단
6. `3004`는 실제 계좌 잔액/보유 기준으로 같은 검사를 수행

즉 상하관계는:

- 기준 수량: `BUY 수량`
- 수량을 줄이는 제한: `종목 한도금액`, `종목 한도 비중`
- 마지막 실행 가능성 검사: `3003 가상 현금` 또는 `3004 실제 계좌 가용 자금`

예를 들어 `BUY 수량=10`, `평가금액 기준 한도금액=1,000,000원`, 현재가가 `120,000원`이면 실제 주문은 `8주`로 자동 축소될 수 있습니다.

반대로 이미 한도에 도달했다면:

- 주문을 보내지 않고
- `limit_blocked` 상태와 이벤트 로그만 남깁니다.

## 모의/실전 루트

모드 전달은 기존 구조를 그대로 따릅니다.

- 프런트는 기존 auth mode 헤더를 사용합니다.
- Go 게이트웨이는 현재 `mode(c)`와 `user(c)`를 자동매매 라우트에 주입합니다.
- Rust 워커는 같은 `vps / prod` 자격증명과 계좌 정보를 사용합니다.

즉 dry/live 워치봇도 기존 모의/실전 분기 위에서 동작합니다. 차이는 컨테이너가 고정하는 workspace kind뿐입니다.

## dry와 live 작업공간의 차이

| 항목 | `/trading/watch-bot` | `/watch-live/watch-bot` |
| --- | --- | --- |
| workspace kind | `dry-run` | `live-order` |
| 저장 경로 | `watch-jobs-dry-run/...` | `watch-jobs-live-order/...` |
| 새 작업 저장 시 `dry_run` | 항상 `true`로 고정 | 항상 `false`로 고정 |
| 자금 원본 | 사용자가 입력하는 `paper_starting_cash` | 실제 계좌 잔액(`/api/domestic-stock/account/balance`) |
| 보유/성과 원본 | 가상 포지션 원장 + 가상 체결 + 자산곡선 | 실제 계좌 보유 + 주문 제출 레코드 + 실제 체결 정산 원장 + 자산곡선 |
| 실전 확인 UI | 없음 | `prod` 모드에서 `live_confirmed` 확인 필요 |
| 목적 | 주문 없이 신호/예정 주문/리스크 차단 로그 검증 | 실제 자동 주문 루프 운영 |

## 안전장치

현재 들어간 안전장치는 아래와 같습니다.

1. `dry_run`
   - 주문 없이 시그널과 예정 주문 이벤트만 남깁니다.
2. `live_confirmed`
   - 실전 모드에서 `dry_run=false`로 시작/즉시실행할 때 명시 확인이 필요합니다.
3. `kill switch`
   - 전역 중지 스위치를 켜면 시그널은 보더라도 주문은 건너뜁니다.
4. `pending / holding` 체크
   - 미체결이 있으면 중복 주문을 만들지 않습니다.
   - SELL은 작업 소유 수량이 있을 때만 시도합니다. dry-run에는 브로커 수량을 합성하지 않으며,
     live는 작업 소유 수량과 브로커 매도가능 수량 중 작은 값까지만 허용합니다.
   - BUY는 한도 옵션이 없으면 기존처럼 사실상 첫 진입 1회 성격으로 동작하고, 한도 옵션이 있으면 설정 범위 안에서 추가 진입 수량을 계산할 수 있습니다.
5. `cooldown`
   - 같은 종목/신호를 너무 짧은 간격으로 반복 처리하지 않게 막습니다.
6. `last_processed_signal_key`
   - 같은 signal action + candle timestamp에 대한 중복 처리 방지 키입니다.

## `cash_blocked` / `limit_blocked`는 지금 어떻게 풀리나

이전에는 BUY가 가상 현금 부족(`cash_blocked`)이나 종목 한도 초과(`limit_blocked`)로 막혀도,

- 같은 signal key가 이미 처리된 것으로 남고
- 최근 시도 시각이 cooldown 안에 남아
- 공통 설정을 바꾸거나 즉시 실행을 눌러도
  바로 다시 진입 판단을 못 하는 경우가 있었습니다.

현재는 아래처럼 바뀌었습니다.

1. `cash_blocked`, `limit_blocked`는 `retryable blocked state`로 취급합니다.
2. 공통 설정 저장 후 실행 중 작업 반영을 누르면 각 작업의 blocked 상태를 먼저 초기화합니다.
3. 대시보드/상세에서 `즉시 실행`을 눌러도 같은 초기화를 먼저 수행합니다.
4. blocked 시도는 더 이상 `last_processed_signal_key`를 확정 처리하지 않습니다.

즉 사용자가

- `가상 시작 자금`을 늘리거나
- 수량/한도 설정을 바꾸거나
- 수동 `즉시 실행`을 눌렀을 때

기존에 막혀 있던 BUY가 그 자리에서 다시 평가될 수 있게 맞췄습니다.

## 분봉 전략 해석 문서

`signal_timeframe=minute`일 때 기존 전략이 어떤 의미로 적용되는지는 별도 문서에 정리했습니다.

- [watch-bot-minute-timeframe-strategy.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/watch-bot-minute-timeframe-strategy.md)

## 대시보드에서 볼 수 있는 것

`/watch-bot` 대시보드에는 아래가 있습니다.

- 등록 작업 수 / 실행 중 수 / dry-run 수 / 감시 종목 수
- `3003` 가상 자금/성과 요약 또는 `3004` 실제 계좌 잔액 요약
- 최상단 공통 실행 설정 카드
- 작업 카드
- 종목 집계 표
- 글로벌 kill switch
- live 작업의 소유권 scope 확인·수량 감액·`not_owned` 처리와 불일치 진단
- 우하단 플로팅 버튼 기반 새 작업 등록 팝업

## 작업 상세에서 추가로 볼 수 있는 것

작업 상세는 단순 요약 카드 외에 아래를 함께 제공합니다.

- 워치봇 전용 자산곡선
- 감시 종목별 정규화 곡선
- Drawdown 그래프
- 3001 백테스터와 유사한 성과 지표 묶음
  - 총 수익률
  - CAGR
  - 최대 낙폭
  - 샤프 비율
  - 소르티노
  - 칼마
  - 알파
  - 베타
  - 정보 비율
  - 추적 오차
  - 연간 표준편차
  - 승률
  - 평균 수익 / 손실
  - 프로핏 팩터
  - 기대값
  - 총 수수료 / 총 거래세 / 총 슬리피지
  - 회전율
  - drawdown recovery 포인트
- 전체 체결/주문 이력 표
  - `submitted_quantity`
  - 실제 체결 수량
  - 잔량
  - `reconciliation_status`
  - 마지막 정산 시각

그래프는 여러 감시 종목이 있을 때 곡선별 이름 라벨을 legend 로 표시하고, 종목 basket 평균도 같이 보여줍니다.

작업 카드에서는:

- 시작
- 중지
- 즉시 실행
- 삭제
- 상세 페이지 이동

을 할 수 있습니다.

## 상세 페이지

### 작업 상세

`/watch-bot/jobs/[jobId]`

여기서는 아래를 봅니다.

- 전략 이름 / 종류
- 주기 / 수량 / 한도 기준 / 한도금액 / 한도 비중 / dry-run 여부 / 가상 시작 자금
- 마지막 체크포인트 단계 / 시각 / 메시지 / 복구 메모
- 누적 cycles / orders / failures / dry-run 횟수
- 현재 자산 / 실현손익 / 미실현손익 / 승률 / 최대낙폭
- 자산곡선 그래프
- 체결/주문 이력
- 감시 종목 목록
- 최근 이벤트 로그

### 종목 상세

`/watch-bot/jobs/[jobId]/stocks/[stockCode]`

여기서는 아래를 봅니다.

- 최근 신호
- 신호 강도
- 최근가
- 보유 수량 / 보유 평가금액 / 보유 매입금액 / 현재 비중 / 미체결
- 전략 수량 / 전략 평균단가 / 전략 원가 / 전략 평가금액
- 전략 실현손익 / 미실현손익 / 종결 트레이드 수
- 이 종목 체결/주문 이력
- 최근 주문 상태 / 메시지
- 종목별 이벤트 타임라인
- 소유권 scope·계좌 합계·broker 수량 불일치 경고와 작업 목록의 해소 통로

live 작업의 실행 provider/profile 변경, 잡 삭제, 명시 종목 제거는 nonzero job-owned position이나
active/submission-unknown intent, 미해소 scope·불일치가 있으면 거부됩니다. legacy orphan은 저장된
종목 목록을 바꾸지 않고 권위 scope가 현재 실행 scope와 같을 때만 평가·시세·체결 구독에 복구됩니다.
불일치 진단은 두 번의 실제 polling 성공과 최소 관측 간격, 마지막 terminal/reconciliation 안정성을
확인한 뒤 `confirmed`가 되며 원장을 자동 감액하지 않습니다. 운영자 감액과 `not_owned`는 active
intent가 없을 때만 허용됩니다. READY 감액은 서버가 저장된 평균원가와 동일 scope를 강제하고,
synthetic fill·현금·실현손익 없이 runtime·성과를 같은 저장에서 맞춥니다. 활성 진단과 append-only
비거래 조정 이력은 별도로 표시되며 반복 `not_owned`는 기존 불연속·감사 기록을 바꾸지 않습니다.
다른 execution scope로의 `reassign_owned`는 별도 결정으로 식별하지만, 새 scope의 broker 보유 근거를
취득·검증하는 경로가 아직 없으므로 현재는 명시적으로 거부합니다.

## 현재 한계

현재 구현 한계도 분명히 있습니다.

1. 국내 종목 감시 기준으로 시작한 런타임입니다.
   - 현재 candle refresh와 주문 경로는 국내 주식 일봉/주문 루트 기준이며, 미국 종목은
     국내 주문 경로로 흘러가지 않도록 fail-closed로 차단합니다.
2. 주문은 시장가(`ord_dvsn=01`) 중심입니다.
3. 포트폴리오 단위 리스크 한도 엔진은 아직 없습니다.
   - 예: 총 노출 제한, 섹터 제한, 일손실 제한
4. 주문 실패 재시도는 `loop 재평가 + cooldown` 수준이지, 정교한 retry policy까지는 아닙니다.
5. 실시간 틱 기반이 아니라 주기적 평가형 워커입니다.
   - 현재는 `interval_seconds`마다 재평가합니다.
6. `minute` 기준도 현재는 `당일 분봉 누적` 범위이며, 다일자 분봉 히스토리/초단타 틱 전략 엔진은 아닙니다.

## 운영 관점 요약

현재 dry/live 워치봇은

- 지속 실행 워커
- 전략/종목 저장
- dry-run / live 분기
- 기본 idempotency
- kill switch
- 작업/종목 대시보드

까지 갖춘 첫 자동매매 런타임입니다.

반대로

- 완전한 포트폴리오 리스크 엔진
- 실시간 틱 기반 초단타 엔진
- 복수 자산군 공통 자동매매 프레임

까지는 아직 아닙니다.
