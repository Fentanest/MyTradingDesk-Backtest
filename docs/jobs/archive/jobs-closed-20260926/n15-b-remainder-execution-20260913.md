# N15-B 호환 구현 착수 지시서 — 2026-09-13 Codx

상태: **정본 발행, Astra 구현 착수**. 기존 N15 v12 승인 범위를 실행한다. 독립 wire 검토 이견0이며 새 사용자 정책은 선택하지 않는다. 아래 보존 초안의 미발주/준비 상태는 당시 이력이고 이 발행 상태가 우선한다.

## 발행 기준·소유권

- 구현 담당: n18a0_implementation_astra, 사용자 최신 지시에 따라 복잡한 코딩은 gpt-6-astra. 작업공간 `/tmp/mytradingdesk-n15-b-remainder-20260913` 하나의 Codex 작성자.
- 검수·배포까지 인수된 기준 HEAD: `ca1b251a8cbe71c0b1aa2653e81d3cfdad3fd874`.
- 상속 index tree: `eaa7371bbb2eca276904f1c05eb2ee7c3ed15067`. 추가52파일은 N13 Stage3 검수 후보이며 전체 검사 진행 중이라는 상태를 보존한다. source manifest는 `/tmp/todo-execution-20260909/seventh-batch-source-freeze-attempt2.json` SHA `cc1e46ee8f8e4fae9f53b4349292d40b94e05610e735f260cb21cdf869b38ac7`. N15 구현 결과로 이52개를 다시 제출하지 않는다.
- 읽기 입력45개: inputs.json SHA `c9e385b61486fcdf5129d911add20ab86117e030ad997651e2958aed7ec42612`. 실제 작업사본45SHA 일치. 주요 N15 제품표면과 Stage3 own 변경은 교집합0이며 BoardShell 접근성/runner 등 상속본을 보존한다.
- N15 v12 §1/§5.2~3은 N16-0·U11 실제 인수와 공유표면 직렬화를 요구한다. N13 Stage3 full종료는 독립 N15 코딩 선행이 아니다(독립 Astra 확인). 최종 통합 때 Stage3 확정 SHA 및 공유 delta를 재대조한다. 부모 N13의 4a 순서와 혼동하지 않는다.
- 입력 도면 execution-draft.md SHA `03777ae0a78e075f63a44a240dc6c471a6a3d915aaf2cf9a3a09467de773e270`, wire v2 SHA `d349ec1238cd0014e49097b3b7e7a588dda0af96dd9d582e56b3774727bf2eb3`, 독립 검토 SHA `817a19c694184e12a512880a89ed7df46f42c1a655a635f9a4233be585e8a85c`. 아래 두 보존 설계 내용을 이 지시서에 포함한다. wire v2 §8의 구체화가 모호한 이전 문장보다 우선한다.
- 열린 계획 목록은 issuance-open-plans.txt. N13 Stage3 상속만/N13 4a 별도/M2 새writer 및 C1 미통합별도/N17 기한·N16 raw 계약 유지로 충돌을 분리한다. index 의미 미정과 실제 주문은 이번 작업 대상이 아니다.

## 실행·완료와 인계

기존 작업서 및 아래 실행표의 B-1/B-2/B-3를 한 호환 단위로 구현한다. view=desk_all_sessions_v1, desk_chart schema1, NAS는 무선택 공통달력 transport만이다. 사용자에게 보여 줄 미정 표시와 실제 controller·chart·cache·raw 소비자를 함께 완성한다. unknown 원천을 증명된 봉으로 승격하지 않는다. C 전체slotrenderer/E 새영구정책/F D 자체표시·저장guard 및 M2/C1을 묵시 구현하지 않는다. 기존 주문/전략 명시세션/KR 경로는 보존한다.

제품·관련 단위/경계·호환 fixture 및 실제 선택 manifest 작성은 Astra가 맡는다. 관련4TZ+UTCcontrol을 실시하고, 목록·실행·skip·exit·첫실패/수리·명령/입력/binary/SHA를 보존한다. 전체 validate-all 및 Docker/배포는 root 최종 통합에서 회수하며 작성자는 중복 실행하지 않는다. E2E spec/fixture와 정확한 선택명·예상 캡처를 준비하되 브라우저 실행은 root가 발행한 고정 사본에서 Gemini Flash, 실제 화면 열람은 Gemini Pro가 맡는다. 원격/브로커/운영/실주문 테스트0. 기존 mock deny 환경을 사용한다.

새 영역 헤더와 기각 근거를 먼저 읽고 결론을 남긴다. 생성물은 입력/등록부로만 수정한다. 제품 범위를 바꾸는 새 문제는 근거/대안을 root에 보내고 관련 부분만 보류한다. 원51 상속과 자체변경을 diff로 분리하며 structure/runner 공용파일은 자체delta를 별도 제공한다. 산출물은 `/tmp/todo-execution-20260909/n15-b-remainder-implementation-20260913`에 source manifest/own patch/focused 결과/검사선택/E2E intake/완료보고를 동결한다. 작업자 commit/push/배포0, root가 한국어커밋·승인 배포 및 운영 게이트를 수행한다.

---
## 인수 설계 A — 실행 표면·완료 기준 (보존 초안)

# N15 B 잔여 호환 구현 실행서 초안 — Codx/Astra, 2026-09-13

기존 N15 v12의 B-1 UI 연결+B-2/B-3 차트 전용 읽기·집계·현재 틱을 한 호환 단위로 마치는 실행 준비다. 제품 작성·시험·운영조회는 아직0이다. 탭만 먼저 제거해 배포하지 않는다. 새 사용자 정책 질문은 발견하지 않았다. 아래 기술 binding을 root/독립 검토자가 확정한 뒤 격리 구현을 발행할 수 있다. 원천 증거 부재/native 미검증은 해당 unavailable의 정상 결과이며 N16/C0/C1 전체 완료 대기로 바꾸지 않는다.

## 1. 기준과 상속

`inputs.json`의 actual HEAD/index와 45파일 SHA/bytes가 읽기 기준이다. 원 Gemini 입력은 UI13(제품9+규칙/작업서4), 서버9이며 전부 현재SHA 일치한다(`source-gates.json`). Stage3 제품/검사51은 현재 freeze3 e37eb83d…와 일치한다. 준비 중 freeze2→3은 캡처 spec1만 달라진 전이다. 원 controller/hook/page/types/차트 등 frontend9와 Stage3 own51의 교집합은0이고 frontend9의 staged/unstaged 변경0이다. 기존 인테이크의 ‘Stage3가 controller/types를 바꿀 수 있음’은 가능성에 불과했으므로 실제 충돌로 세지 않는다. 공용 BoardShell의 aria-label과 포트폴리오 변경은 그대로 상속한다. E2E runtime/selection/구조문서는 root가 누적 합친다.

기구현 인수: A1 UTC 날짜 라벨, B1 Rust/Go authority 및 TS decoder·단조 high-water 수명, N15-D 페이지/절단/취득 경계, N16-0a unknown/typed unavailable·UTF8/raw transport, U7 목록/nullable, U11 KR today, U9 FRONT, N17 절대기한. B1 `us_session_authority::evaluate/windows`의 단일 snapshot·override/자정·최종 is_current 검증을 새로 발명하지 않는다. 정본 규칙15는 이미 v12 의미로 정정됐다. 구 N15 §5의 full+strict 중복 명령은 최신 PROJECT_RULES에 따라 full내 strict1회로 대체한다.

M2 writer와 C1 runtime은 이번 편집 제외다. 특히 `us_candle_store::read_for_timeframe`의 공용 전략 의미를 고치지 않는다. read-only 인수 SHA가 뒤에 바뀌면 root는 해당파일만 재인수한다. Stage3 최종 commit/실행 index는 제품 발주 때 literal로 갱신하며 지금 primary에 구현하지 않는다.

## 2. 실제 수정 표면과 연결

R=core-engine-rust/src, G=api-gateway-go, F=strategy_builder/frontend/src, D=F/components/markets/shared/desk. 모든 실제 해시는 inputs.json의 전체 경로에 있다.

| 표면 | 현행 실제 조건 | 이번 연결 |
|---|---|---|
| D/useDeskController.ts:98~120,159/164/248 | Date.now→usSessionAt로 최초 세션 자동선택, U7의 현재성도 로컬시계 의존 | SessionAuthorityLifetime를 controller 하나가 bootstrap/갱신/만료/숨김복귀에 소비. symbol/period 미선택에도 동작. KR session state는 그대로. open 외에는 regular 기본값 없이 nullable current authority. |
| F/lib/api/session-authority.ts:46~94 | RTT차감·clock anomaly·high-water·늦은 응답 거부는 완성, caller 부재 | 기존 helper 그대로 인수. 짧은 수명을 각 폴에서 연장하지 않고 value() 만료를 실제 UI 상태에 반영. hidden 복귀 즉시 확인/갱신, cleanup·superseded 응답은 새 identity를 덮지 못함. |
| D/live/us-watchlist.ts:34~57 | U7 original ET쌍은 검증하지만 current를 usSessionAt(now)로 계산 | 원문 자체 ET쌍/선언 일치 검증은 유지하고 목표 세션·거래일·현재상한은 서버 authority/단조수명에서 받음. 목록 구성·선택·stale/empty/nullable를 시세 실패와 분리 유지. |
| D/live/us.ts:598/710,922/936/953 | 상세·당일 두 filterBarsBySession, 당일 slice(-130), HH:mm만 point key | 상세 기존 기간/limit/탐색 보존. 당일은 서버가 발행한 거래일 전체 창/UTC ts/ts_end/as_of로 잘라 전체 요청응답을 표시. 130절단 제거, 시간 라벨은 키가 아님. |
| D/live/useDeskLiveData.ts:515~552,953~956 | session변경이 intraday/history/evidence 삭제와 candles 재요청을 발생 | 현재 quote/book/tape/spark와 F identity만 새 인스턴스로 바꿈. 동일 거래일의 candle/indicator/range/today는 유지. symbol·서버거래일·요청창 변경 시 교체. 실패는 같은identity 과거rows+stale 사유 보존. KR reset/TodayResponseFence 불변. |
| D/live/us.ts:1350~1365, D/live/stream.ts:264~296 | quote필터 뒤 동일 tick stream만 도착; ts=recv_ts, Date.now 폴백 | 같은 원 스트림의 quote필터 전 chart 입력 분기. 새 EventSource/세션 구독0. chart와 quote 판정을 별개로 전달. unknown quote가 raw stream 전체를 끊지 않음. |
| D/live/types.ts:290~355, D/live/chart-bar.ts, D/DeskChartPanel.ts:663~725/827~ | axis=null이면 price-only, recv ts로 버킷검사·OHLCV merge | 새 명시 all-minute chart policy·검증된 chart tick 타입. symbol/request generation/체결시각·세션/서버 forming[ts,ts_end)/가격basis 모두 일치할 때만 기존 봉 가격 갱신. 거래량 서버값 유지/첫틱 새봉0/final·다음bucket 거절. 캔버스와 헤더 같은 gate 사용. |
| D/live/us.ts:1390~1431 및 current spark store | 세션 레코더 없으면 전세션 legacy fallback | 현재 spark는 현재 세션의 실제 기록만. 미확보는 빈값/사유이며 legacy를 current로 대체하지 않음. 명시 과거 recorder의 날짜·축·예산은 보존. |
| D/presentation.ts:85/109, D/DeskPage.tsx:317~352, 모바일 호출부 | sessions.map으로 US4탭 렌더 | 데이터 연결 완료와 함께 US탭 제거/서버 상태 표기. KR3축과 전략·워치봇의 picker는 보존. 주문 controller의 session 인수는 데이터조회 문맥 변경이며 주문 TR/라우팅 정책은 수정하지 않음. |
| R/ls_overseas_chart.rs:1508, R/us_candle_store.rs:721~750 | chart가 공용 read_for_timeframe 호출; 60약수면1m 합성(60포함) | chart 호출점에 전용 dispatch. 원 공용 reader/전략 호출은 그대로. R/store_routes/today.rs는 KR전용이므로 US today 구현을 끼워 넣지 않음. |
| R/intraday_adapter.rs:197~333 | begin_us가 요청분으로 expected_slots 호출, us_chart는 session하나/unknown price_basis·source generation null/codec.unknown | N16 unknown은 source complete 증거가 아님. all-session 요청/10m를 이 helper의 기존 단일세션 양성으로 가장하지 않음. 기존 v1 codec/schema와 unavailable transport를 그대로 소비. |
| G/handlers/market_overseas_chart.go:509~521/741, F/lib/api/overseas-market.ts:599~658/1001~1145 | Extract→CheckIdentity→Attach, N17 cache expiry·N15D 필드와 raw 보존 | 새 chart 응답 부가 문맥을 실제 cache/decoder/overlay까지 연결. 기존 evidence 원문·companion·source 사실 보존, 만료 시 현재 권위만 철회. N17의 새 TTL/positive raw 부활 금지. |

## 3. 발주할 최소 기술 binding (정책 추가 아님)

### Authority와 요청 identity

공통 US 달력 transport의 NAS/NYS/AMS는 listing 판정과 별개다(B1 response-contract §1). 미선택 bootstrap은 이 공통 권위의 지원 exchange 한 값을 사용할 수 있지만, 그 값을 미선택 종목의 거래소로 기록하거나 quote원문에 대입하지 않는다. 선택 종목의 실제 원 거래소가 있으면 그 값으로 호출하며 unsupported 값은400/unknown을 그대로 표시한다. root 발주에는 bootstrap transport값을 명시해 구현자의 NAS listing fallback 재사용을 막는다.

두 identity를 분리한다. 현재 = authority_generation/trading_date/active_session/session_start_ts. 전세션 차트 = symbol/period/request range/trading_date/가격·source·calendar·slot 세대. actual 세션 변경은 전자를 바꾸고, 단순 요청시각 갱신은 둘의 내용 세대를 무조건 새로 만들지 않는다. 같은 daytime ET자정은 둘 다 유지한다. 20시 다음 거래일은 서버 응답으로만 교체한다. 과거 명시 to/include_today=false에 current/F를 붙이지 않는다.

### 기존 차트 route의 opt-in 경계와 응답

구 reader 소비자를 바꾸지 않도록 기존 LS chart route에 **desk 전용 opt-in**을 두는 binding을 권고한다(예: `view=desk_all_sessions_v1`; 최종 이름은 root가 발행). 별도 공급자 endpoint는 추가하지 않는다. Go core request/cache key와 Rust chart dispatch에 같은 opt-in 값을 전달하고 일반 caller의 기존 의미를 유지한다. cache는 view·symbol/원exchange·period·요청창·generation을 분리하되 같은 세션전환으로 별도 candle cache를 만들지 않는다. warm hit의 candle HTTP추가0을 실제 검증한다.

기존 응답의 additive `desk_chart` 문맥(이름은 binding 제안)에 schema_version/state/reason, 요청 identity, 서버 UTC as_of/valid_until, trading_date, 요청 from/to, 같은 snapshot의 실제 session windows(start/end/session/start identity), calendar/slot/response generation을 담는다. rows의 ts/ts_end/원문라벨·OHLCV/출처·명시 native/own 구분·forming/final·가격basis/귀속unconfirmed를 보존한다. 이미 있는 N16 intraday_evidence를 다른 증명 DTO로 재정의하지 않는다. 필드 부재/구서버는 새 chart capability unavailable이며 기존base rows의 뜻을 바꾸지 않는다.

상세는 기존 days/limit·과거 탐색을 유지한다. 당일 3m는 같은 서버 거래일 창과 as_of가 요청 범위를 고정한다. 서버 metadata만 바뀌고 old rows가 따라오면 새 세대 완전값으로 결합하지 않는다. N17 deadline=min 기존source/retry/cache 경계를 유지한다. 서버전체창이 없는 기존 now_session만으로 브라우저가 D-1 20시 창을 복원하는 안은 기각한다.

### 차트 자체 집계와 native

`DeskMinuteDispatch={Own(1,3,5,10,15,30), Native(other)}`를 명시한다. Own은 같은 snapshot의1m 슬롯 및 N16 검증 입력을 받는 pure producer이다. 10은 기존 expected_slots(10m)에 직접 넘기지 않고1m10개를 같은 세션 안에서 묶는다. 각 원자 슬롯은 같은 종목/창/가격·달력·원천·증거세대에서 verified_trade/no_trade 정확히1번. 동일원문 중복1회/상충conflict, missing·unavailable·가격불명은 정상 OHLCV0, 전부no_trade는 가격없는 상태, 마지막미완분은 증명된prefix만forming이다. 미래슬롯은 요구하지 않는다.

직접 native 원문 봉의 실제 bucket/label/capability 검증과 이 완전성 집계는 별도다. 정규화에 ncnt숫자가 통과한다는 사실이나 60약수격자는 native proof가 아니다. 60및그외native의 미입증은 unavailable; 1m합성으로 native를 만들지 않는다. 기존 source rows는 원 native라는 인수 근거가 있을 때만 관측봉으로 보존하며, unavailable evidence를 raw행 자체가 없다는 사실로 바꾸지 않는다. 반대로 원문 행 존재를 자체 집계 완전성으로 승격하지 않는다.

N10의 native60 fixture는 **KRX 특정날짜**이고 미장 positive mapping 증거가 아니다. 현재 디스크 native60 전수조회0이다. 구 N15의 ‘CSV0’은 당시보존실측 인용일 뿐 현재 측정이 아니다. 신규 provider ncnt10 지원을 Gemini의 범위밖 reqExample 진술만으로 승인하지 않는다. Own10은 기존1m 입력만 사용하므로 이 외부사실을 새 선행으로 요구할 필요가 없다.

### quote/book/tape/current spark와 chart tick

기존 raw Quote는 G/marketdata/client.go:49~54에서 kor_date/kor_time과 ET date/trade_time/tz를 보유하며 market_redis SSE는 Quote JSON을 보낸다. FE LsTickFrame/정규화 타입이 한국쌍을 버리고 recv_ts만 남기는 지점을 수리한다. 한국 원문쌍의 명시 KST→UTC 환산을 ET 원문쌍·session과 대조한 절대체결시각만 chart tick으로 전달할 수 있다. 한쌍 불명/모순은 증명불가이며 recv_ts로 메우지 않는다. 이는 원문 시각 변환이고 브라우저가 활성세션/거래일을 결정하는 코드가 아니다. 기존 canonical price basis와 forming basis를 검증할 수 없으면 틱은 거부하되 서버봉은 유지한다.

호가 HTTP `overseas_index_time.go:95~104`는 실제 book 대신 quote date/time/session을 메타로 노출한다. B에서는 book 자신의 hotime/date/tz/recv provenance와 quote proof를 별도 전달해야 한다. `marketdata.Orderbook`에 GSH 날짜가 원문 부재·수신일파생임이 명시돼 있으므로 그 파생을 체결 원문으로 승격하지 않는다. 실제 current session을 증명할 수 없으면 호가는 unavailable 또는 원시각을 밝힌 stale참고로 유지한다. quote시간을 book에 붙이는 현재 경로를 정상으로 인증하지 않는다. 새 GSH 날짜/새 공급자/추가조회는 만들지 않는다.

상태·배지·매매패널 prefill·계좌재평가까지 current값 소비자를 같은 gate에 연결한다. authority unknown/expired에서 cached asks/bids/tape나 old spark를 LIVE로 남기지 않는다. 필요하면 과거값+원래축/시각+stale사유를 별도 표시하되 주문기준 현재값으로 다시 사용하지 않는다. KR stream/세션별reset/보호가격 계약은 그대로다.

## 4. C/E/F와 완료 한계

- B는 세션 경계 표식 및 19:59/원문3m19:57의 **귀속 미정** 보존을 필요로 한다. market time classification과 display attribution을 분리하고 원 timestamp/OHLCV를 변경하지 않는다. 같은 범위의 관측행을 공급없음 placeholder로 덮지 않는다.
- C의 전체 슬롯·줌·지표 분리 renderer가 이번 배포에 없으면 N15-D truncated를 상세/당일/VWAP/지표에 대한 기존 거절로 유지한다. 실패 기대만 제거하거나 부분봉을 정상으로 표시하는 것은 B완료가 아니다. C까지 함께 여는 경우에는 표시허용+지표차단 및 gap의 logical index/선지표분리를 실제로 검증해야 하므로 별도 명시 발행한다.
- E의 공급부재 정책은 provider/TR/symbol/date/window/evidence revision 유효범위만이다. 이 준비는 새 공급불가 날짜·시간을 발명하지 않는다. 정책 artifact가 없으면 unknown이며 retry/admission을 전계열 non-resumable로 바꾸지 않는다. 실제19:59와 sparse 공백은 공존한다.
- F는 B authority 뒤 별도 전용 표시타입/저장목적·WAL 첫파일전 guard가 필요하다. B준비를 F구현완료로 쓰지 않는다. B배포시 화면은 전세션 분봉·정규기준 확정/기간봉 고지를 정확히 하고, 아직 구현되지 않은 active-session D own prefix를 있다고 광고하지 않는다. 공급자 D의 기존official_regular 지표/틱 입력과 W/M/Y는 유지한다. F가 실제 켜지는 별도 인수까지 own-feed D 합성·저장·전략입력0.
- N16 현재 artifact는 capabilities[]/source null/unknown price_basis인 정상unknown이며 1m수신 완전성의 양성 인수가 아니다. B producer를 만들고 unavailable 경계를 검사할 수 있으므로 C0·A1·N16전체 대기나 임의positive생성 둘 다 불필요하다.

## 5. 실행·검증 인수표 (이번 준비에서 미실행)

| 실제 caller/fixture | 작성/회수 범위 |
|---|---|
| authority helper+controller | 무선택/D미진입/첫진입/모바일/hidden복귀, 30초·경계 equality/RTT·역행·wall불일치, late성공/오류·closed/unknown/구서버. 단조 만료 후값 부활0. B1 기존40은 helper 불변부분 재사용하고 실제 새 caller를 검사. |
| US adapter/hook | 두filter/130삭제, >130응답·동일시각라벨 다른UTC/날짜, 같은daytime자정유지·20시교체·심볼변경·실패보존; warm candle HTTP0/cold 기존cap. KR U11 today/reset/explicit history 보존. |
| raw stream→두consumer→chart/header | quote필터전 분기, chartgeneration/절대tradeTs/basis/서버bucket 일치 양성, 무축/recv-only/지난축/다음bucket/final/noforming 음성, 거래량불변/새봉0; quote unknown에서도 chart증명입력 독립. book시각/quote시각 불일치·legacy current spark 금지. |
| R chart dispatch actual route+Go+FE | own1/3/5/10/15/30; native60미검증; 중복/상충/완전거래+no_trade/전부no_trade/진행prefix/19:59귀속/세션횡단; snapshot교체와range/cap/timeout보존; N16raw·companion roundtrip/old-new·N17 stale/current 동시철회. |
| 정본 fixture 재사용 | F cwd `node --import tsx --test src/components/markets/shared/desk/us-session.test.ts` 실제9개 유지. 원 Gemini의 shared/us-session.test.ts 경로는 틀렸고 desk/가 실제다. F session-authority.test.ts, live/us.test.ts, live/chart-bar.test.ts, live/today-intraday.test.ts, live/us-watchlist 관련 테스트를 영향으로 선택. 탭필터/recvfallback 기대만 새정본으로 바꾸며 주문/ET/DST/KR 기대는 유지. |
| 신규 focused | 정본 F/desk/desk-all-session-minutes.test.ts 및 R `n15_b_`, G `TestN15(SessionAuthority|SlotDTO|Forming)` 중 실제 B route 명명군. 미존재 필터를 이미PASS로 쓰지 않으며 구현후 목록/선택/skip/exit/원실패를 고정. 기존 tz runner n15-b1과 분리된 B 관련그룹을 추가하고4TZ+UTCcontrol. |
| 실제 화면 | 기존 N13 config/3flavor mock-deny. root exact candidate/argv를 발행하고 Gemini Flash --list/실행, Pro 캡처열람. desktop/mobile·양테마·무선택→선택·4경계/unknown·긴당일곡선/차트분봉↔D·US탭부재/KR탭유지·경계/미정표시·현재호가/테이프/spark stale를 선정. 단위반례와 화면사례를 자동 전수곱하지 않음. inner scroll행은 element capture/실측 위치로 보완. |

통합 전 실제 selected manifest로 수와 fixture SHA를 확정한다. 지금은 제품 테스트 실행0, source/hash/실제파일·조건의 읽기 대조만 수행했다. full은 root 최종 후보1회(내부strict포함), 변경 reader/service의 실제 배포/NXT gate는 root가 현재배포runbook의 actualimage/revision/watermark로 발행한다. 구 N15 문서의 과거이미지/워터마크를 현상태로 재사용하지 않는다.

## 6. 남은 기술 인수와 차단 분류

1. **기술 인수 필요, 사용자 새정책 아님**: opt-in query와 additive desk_chart 문맥의 exact 필드/nullable/오류/key순서·content generation, bootstrap 공통달력 transport exchange를 root/독립 검토자가 확정한다. 목적은 caller 분리와 기존정본 구현이며 승인 전 제품코딩0.
2. **원천 미완의 정상 결과**: N16 unknown, US native bucket/가격basis·GSH원문날짜 미증명은 unavailable. 실제양성증명을 확보했다고 보고할 수 없지만 B 호환 구현의 전면차단은 아니다. N10 KRXfixture를 US에 복제하거나 source성공을무체결로변환하는 안은 기각.
3. **배포 차단**: 탭만제거, 로컬ET authority잔존, 두분봉필터/130절단 잔존, 공용reader60합성을 native로표시, recv_ts chart판정, oldcurrent book/spark 부활, 세대/만료·불완전지표 계약 미검증은 B 제품배포 전 해소한다.
4. **후속 별도**: C 전체 슬롯 renderer/E 영구admission/F 저장금지D overlay 및 C1 index anchor미정/M2 writer수리를 이 초안에서 새 의미로 구현하지 않는다. 이 범위가 B에 끼어야 하는 실제 공유필드만 root 발주에 명시한다.

---
## 인수 설계 B — exact wire v2

# N15 B 잔여 wire binding 초안 — 2026-09-13

상태: **읽기 전용 기술 binding 제안, 독립 반박/발행 전**. 제품 변경·빌드·테스트·운영 조회 0. root가 확정한 `view=desk_all_sessions_v1`, additive `desk_chart.schema_version=1`, 미선택 authority bootstrap transport `NAS`를 사용한다. 새 공급자·시간표·수신 증명을 추가하지 않는다.

기준은 `inputs.json` 45파일(전량 SHA 일치), `execution-draft.md` SHA `03777ae0a78e075f63a44a240dc6c471a6a3d915aaf2cf9a3a09467de773e270`, N15 v12 §B/B-a/§5다. B1/D/N16-0 인수 artifact를 재사용한다. 아래 이름/직렬화는 기존 의미를 구체화하는 **신규 wire 설계**이며 이미 구현된 필드라고 주장하지 않는다. 생성물/공용 전략 reader를 수정하는 지시가 아니다.

## 1. 요청·호환 경계

| 항목 | exact binding |
|---|---|
| 외부/내부 route | 기존 Go `GET /api/markets/overseas/candles/:symbol`와 core `GET /api/ls/overseas/candles/:symbol` 유지 (`market_overseas_chart.go::RegisterOverseasChart:825`, FE `overseas-market.ts:1002`). |
| 선택 | query `view=desk_all_sessions_v1`; 미지정은 기존 경로/응답/reader/캐시 의미 유지. 다른 view 값은 400. 이 view는 분봉에서만 선택하며 D/W/M/Y 요청에는 보내지 않는다. 명시 view+비분봉은 400으로 구분한다. |
| 거래소 | 차트는 선택 종목의 실제 NAS/NYS/AMS. 권위 bootstrap만 NAS; 미선택 symbol이나 차트 listing으로 NAS를 대입하지 않는다. core의 기존 `default_nasdaq`/cross-axis 추정은 새 chart의 verified listing 근거가 아니다. |
| 기존 selector | symbol/period/days/to/limit/include_today의 기존 normalize·상한·ET `to=YYYYMMDD` 의미 유지. `session=all`을 명시하며 새 view에서 다른 session은 400; FE 현재 quote session을 차트 query에 복사하지 않는다. |
| 당일 | `days=1`, include_today=true, 명시 과거 to 없음. 서버가 same-snapshot trading_date 전체 창을 고정한다. 상세는 기존 days/limit/과거 탐색 유지. 분봉 전체 요청은 응답 범위 전량이지 역사 전체/수신 완전성 보증이 아니다. |
| 두 요청 세대 | wire `request_generation`은 정규화된 요청/해결된 고정 범위의 안정 hash. 브라우저 attempt sequence는 controller 내부 정수로 따로 두며 wire/cache key에 넣지 않는다. 늦은 success/error는 attempt sequence와 request_generation 둘 다 확인한다. |
| 구신 | 새 core→구 Go: additive 문맥이 소실되면 새 FE unavailable. 구 core→새 Go: 필드 부재를 새 capability unavailable로 처리. 새 응답을 구 UI의 정상 권위라고 광고하지 않는다. 일반 caller는 opt-in을 보내지 않아 기존 의미 유지. |

## 2. 공통 scalar와 exact 객체 형태

`Epoch`=JSON 안전 정수 UTC **초**(0 이상·≤9007199254740991), `Date`=실제 유효 YYYY-MM-DD, `Hash`=소문자 SHA256 hex64, `N`=0 이상 안전 정수. 시간 문자열/초·ms 자동추정 금지. `null` 필드는 반드시 명시하며 누락과 동일 정상값으로 채우지 않는다. semantic enum은 닫혀 있고 추가 필드는 보존하되 권위로 사용하지 않는다. 알 수 없는 schema/state는 새 기능 unavailable이다.

```text
DeskChartV1 = {
 schema_version: 1,
 view: "desk_all_sessions_v1",
 state: "available" | "unavailable" | "stale",
 reason: DeskReason,
 request: RequestIdentity,
 request_generation: Hash,
 content_generation: Hash | null,        // unavailable to bind the received content -> null
 as_of: Epoch,                          // core decision time, never trade time
 valid_until: Epoch | null,             // current-use absolute deadline, not historical row TTL
 retry_at: Epoch | null,                // preserve an earlier inherited retry_at
 authority: SessionAuthorityV1,         // exact existing B1 schema, same snapshot/as_of
 windows: SessionWindow[] | null,       // null=unknown; [] only proved closed/empty date
 range: RequestRange | null,
 dispatch: "own" | "native",
 generations: { calendar: Hash|null, slot: Hash|null,
                source: string|null, evidence: string|null, policy: Hash|null },
 rows: DeskMinuteRow[],                  // projected results and explicit no-value rows
 observed_rows: ObservedRowBinding[],    // references to original response candles, not new proof
 forming: FormingBinding | null
}
DeskReason = "verified_aggregate" | "verified_prefix" | "verified_native" |
 "verified_no_trade" | "evidence_unavailable" | "source_incomplete" |
 "price_basis_unverified" | "source_conflict" | "native_unverified" |
 "calendar_unavailable" | "calendar_unknown" | "generation_changed" |
 "desk_chart_missing" | "desk_chart_invalid" | "request_mismatch" |
 "authority_expired" | "calendar_closed" | "outside_session_window" |
 "attribution_unconfirmed" | "historical_request" | "no_observations" |
 "raw_source_observation"
RequestIdentity = {
 symbol: string, exchange: "NAS"|"NYS"|"AMS", period: string,
 days: N|null, to: string|null, limit: positive safe integer, include_today: boolean,
 session: "all", view: "desk_all_sessions_v1"
}
RequestRange = {
 from_ts: Epoch, to_ts: Epoch,           // requested half-open fixed bounds [from,to)
 observed_to_ts: Epoch,                 // min(as_of,to), never a coverage proof
 trading_dates: Date[]                  // actual same-snapshot dates, sorted unique
}
SessionWindow = {
 trading_date: Date, session: "daytime"|"premarket"|"regular"|"after",
 session_start_ts: Epoch, end_ts: Epoch, // [start,end), actual override boundaries
 calendar_generation: Hash, slot_generation: Hash
}
```

`request.days/to` preserve normalized request intent; null means omitted, not a default date supplied by FE. `request.period` is normalized `Nm` and own set is explicit. `range.to_ts` is the fixed requested calendar-window end, **not each poll's now**; the changing reached edge is observed_to_ts. For explicit historical to, the range is historical and no current forming binding is emitted. Missing calendar never gets a timetable-derived date/range/windows in this DTO. A hash of a request is not proof that the request range was observed.

B1 Authority keeps its existing state (`open/closed/unknown/unavailable`), nullable matrix and reasons unchanged. Top-level chart state is separate: historical valid rows can exist while authority is closed, and quote authority open does not prove chart rows. Unknown range/generation values remain null with unavailable reason. Valid_until may already be expired on a stale cache response; that is not a malformed historical record or permission to renew it.

## 3. 같은 snapshot에 결속하는 창과 세대

`us_session_authority.rs::windows` already resolves actual contract day offsets and calendar overrides, merges adjacent daytime_previous/current, and rejects overlapping/DST-ambiguous windows. Reuse that calculation through a crate-private context helper accepting the **same LiveSnapshot**; do not call the B1 HTTP endpoint and combine its later snapshot with old candle rows. B1 public wire stays unchanged. Build authority, requested-date windows, 1m grids and candidate chart against one acquired snapshot/as_of; retain the row receipt/generation from the actual read; check snapshot.is_current after computation and before publication. A changed snapshot returns unavailable/generation_changed and null current forming. Do not relabel old rows with a freshly loaded source generation. No new retry/provider budget is introduced.

- Same daytime ET midnight: one joined window/session_start_ts; request and chart content are not reset by the wall date change. 20:00 new trading date and actual overrides are server-owned.
- Historical days each carry their own calendar generation. `generations.calendar` hashes the ordered date→existing calendar-generation pairs for **this requested range**, not the entire unrelated ledger. Single-day value may equal that day's B1 calendar hash only if the identical domain/input contract is intentionally reused; no silent hash alias.
- `generations.slot` is the actual validated contract hash. source/evidence/policy are copied only from the accepted owner receipt; absent source/evidence remains null. If multiple requested dates have different source/evidence receipts, the envelope summary is null and each projected row retains its own receipt ID; do not mint one new provenance ID from a range hash. **rows hash is not a replacement source/proof generation**.
- Stable request hash domain: `n15-b-request.v1`, version/view, normalized RequestIdentity and resolved range from/to+ordered trading_dates. Exclude browser sequence, request clock/as_of, current active_session.
- Content hash domain: `n15-b-content.v1`, request_generation, calendar/slot/source/evidence/policy, canonical projected row descriptors and original observed-row binding hashes, intrinsic result status/reason. Exclude per-hop served time, deadline countdown and B1 current authority instance. A poll alone does not mutate content generation; changed rows/window/proof/price/finality do. Use existing Rust canonical hashing support with explicit finite scalar validation, not JSON string ordering; frontend treats hashes as opaque.
- Cache expiry overlay (`state=stale`, current forming removed) does not invent a different source/content revision; preserve the underlying content_generation and original as_of/deadline. Decoder validates the downgraded envelope separately.

## 4. 원문 행을 보존하는 typed projection

```text
DeskMinuteRow = {
 ts: Epoch, ts_end: Epoch|null,
 trading_date: Date|null,
 market_session: "daytime"|"premarket"|"regular"|"after"|null,
 attribution: "confirmed"|"unconfirmed",
 kind: "own_minute"|"native",
 state: "final"|"forming"|"no_trade"|"unavailable"|"conflict",
 reason: DeskReason,
 price_basis: string|null,
 o: number|null, h: number|null, l: number|null, c: number|null, v: number|null,
 data_as_of: Epoch|null,
 required_count: N|null, verified_trade_count: N|null, verified_no_trade_count: N|null,
 source_generation: string|null, evidence_generation: string|null,
 origin: string|null
}
ObservedRowBinding = {
 base_index: N, row_content_generation: Hash,
 ts: Epoch, ts_end: Epoch|null,
 market_session: "daytime"|"premarket"|"regular"|"after"|null,
 attribution: "confirmed"|"unconfirmed", reason: DeskReason,
 native_verified: boolean, price_basis: string|null
}
FormingBinding = {
 row_index: N, ts: Epoch, ts_end: Epoch,
 trading_date: Date, session: "daytime"|"premarket"|"regular"|"after",
 session_start_ts: Epoch, price_basis: string,
 request_generation: Hash, content_generation: Hash,
 calendar_generation: Hash, slot_generation: Hash,
 source_generation: string, evidence_generation: string,
 data_as_of: Epoch, valid_until: Epoch
}
```

`rows` count is bounded by the normalized existing response limit, and observed_rows count by the actual base candle count. Do not materialize every unavailable historical slot as a new array outside the existing request/payload limits. `windows` count is bounded by the actual requested dates and validated contract windows, not a hardcoded four-session assumption.

All price/volume JSON numbers must be finite; positive OHLC with low/high containment, volume≥0. Existing scalar precision is preserved, not advertised as restored raw decimal precision. No-trade/unavailable/conflict has **all OHLCV null**; never zero-price/zero-volume market data. Actual verified no-trade count may be nonzero but is not a traded row. Own final means settled exact minute aggregation, **not official exchange D/native provenance**. Unknown/native unverified stays unavailable; the free string price_basis must resolve through the existing trusted input's price convention; literal `unknown`, empty string or absent proof cannot be compatible basis.

`observed_rows` references the original base candle array *after the route's existing range/limit selection*. It does not copy/round/relabel original timestamp/OHLCV. Its content hash binds actual typed ts/ts_end/OHLCV/original label+origin values, not a provider authority claim; duplicate index/hash mismatch rejects the new context. Go's existing open→o naming adapter must compute/check the same semantic row tuple, not hash differently spelled object keys. Base candles and the N15-D provenance/truncation fields remain unchanged for legacy transport. 19:59/3m19:57 original rows remain present; market time classification and attribution are separate. Their unconfirmed attribution prohibits use as an own aggregation atom and current forming/tick authority unless an owner proof actually resolves it.

**Not a C renderer backdoor:** original observations and generated complete bars are not merged by preference into one complete series. If the current renderer cannot represent the required unconfirmed/partial distinction, the new display capability is unavailable for that affected series; it does not erase original bytes or claim B deployment complete. Existing truncated rejection remains until separately issued C display+indicator separation. Native observed rows with verified bucket/label may be displayed without claiming no-trade completeness; native proof and own aggregate proof are distinct.

FormingBinding must match one `rows[row_index]` with state forming and exact fields. Null whenever no eligible forming bar, explicit historical to/include_today=false, unknown generation/basis, snapshot replacement or expired deadline. `ts <= data_as_of <= as_of < ts_end`; a final candle has no binding. Binding fields identify the *bar's session window*, not necessarily a guessed current quote session. Do not require client attempt number in a server content hash, and do not include content_generation in its own preimage.

## 5. Own / native와 상태·사유 매핑

| Dispatch/state | Required actual inputs | Result / reason |
|---|---|---|
| Own 1/3/5/10/15/30 | Same snapshot 1m grid; exact symbol/window/price/source/evidence generations; each elapsed atom exactly once verified_trade/no_trade | Verified bucket OHLCV only; final when settled complete, forming only proved elapsed prefix. Reason `verified_aggregate` / `verified_prefix`. |
| Own 10 | Same actual session start and ordered 1m slots; group10 **inside session**, never call expected_slots(10m) | Normal producer result under same proof; no new provider ncnt10 assertion. |
| All atoms verified_no_trade | Counts equal required prefix, no price-bearing atom | state no_trade, all OHLCV null, reason `verified_no_trade`; no invented previous close. |
| Any missing/unknown/cap/timeout/unattainable/unverified price | Existing N16 statuses/transport companion + actual owner receipt | unavailable; reason `evidence_unavailable`, `source_incomplete`, `price_basis_unverified`. Preserve the precise owner reason in the existing N16 companion, not a new successful status. No partial normal OHLCV. |
| Conflicting duplicate | Same atom/window but incompatible values without a proven correction order | conflict/`source_conflict`, OHLCV null; same confirmed duplicate counted once. |
| Native (including60, existing supported remaining Nm) | Direct native row with explicit bucket/label/capability receipt; no generic1m→60 path | native final/forming only if proven; otherwise unavailable/`native_unverified`. Unknown evidence does not mean the raw row never existed. |
| Calendar unavailable/unknown or changed | B1 context/snapshot fence | unavailable/`calendar_unavailable`, `calendar_unknown`, `generation_changed`; unavailable fields null. Do not substitute regular. |
| Transport error/old server/invalid new context | Existing HTTP failure and N16 companion; missing schema or mismatch | unavailable/`desk_chart_missing`, `desk_chart_invalid`, `request_mismatch`; no API error rewritten as successful proof. |
| N17 expiration | actual existing source/fresh/cache/retry deadline reached | stale/`authority_expired`; forming null, current authority withdrawn, historical observations/value bytes preserved. |

The reason set above names new chart errors only. The original N16 reason remains in its existing transport companion; the DeskReason mapping above never converts it into supported capability. No future unknown enum is silently successful. Production currently has capabilities[]/source null/unknown price_basis; its expected own output is unavailable. Positive producer fixtures use the existing trusted N16 harness/receipt ownership, not client-submitted fields or a newly invented proof store.

## 6. Cache·raw·tick 결속

- Core/gateway cache namespace includes view, symbol, actual exchange, normalized period/days/to/include_today/limit and resolved request range. No active_session in candle key. Cached content stores its request/content generations and raw evidence; actual metadata generation validation fences cache reuse. Query without view cannot hit view cache and vice versa.
- Keep existing singleflight/LS page counts/timeouts/window limits. Own dispatch consumes the same acquired 1m receipt once; do not issue four separate session requests per poll. Warm valid cached candle response adds candle HTTP0. B1 small authority refresh is a different request class and cannot turn into a candle refetch on every boundary.
- `valid_until` = earliest already established applicable source/fresh/cache/retry deadline and same-snapshot B1 authority lifetime/next relevant boundary; missing evidence gives no positive current-use lease. Do not refresh timestamps while forwarding. Preserve earlier retry_at (N17 R1). FE subtracts request RTT, enforces monotonic high-water and equality expiration; do not invoke browser ET timetable to renew the result.
- `intraday_evidence` and companion stay the original N16 owner schema/bytes through Extract→CheckIdentity→Attach. Additive desk_chart must not parse/reencode the evidence subtree to attach new fields. Invalid legacy JSON remains an error; future numeric/Unicode fields keep original bytes. N16 limits4096 slots/1024 proofs/2MiB remain; chart context does not expand evidence capacity or reinterpret request-not-attempted.
- Same raw SSE is split before quote-current filtering. New validated chart tick: `{symbol,request_generation,trade_ts:Epoch,session,price_basis,price,batch_high,batch_low}`. Use original kor_date+kor_time KST→UTC checked against original ET date/time/tz and session. recv_ts remains receipt milliseconds only and is never fallback trade_ts. A batch must share symbol/generation/bucket/basis; mixed buckets are not folded into one authorized update.
- Match tick to nonexpired FormingBinding; canvas and header consume one verdict. Update price/high/low only, keep server volume; no next-bucket/new-first-tick candle. Quote authority unknown does not cut raw stream or itself decide chart acceptance. In current production unknown price basis may correctly reject every chart tick until a trusted compatible input exists.
- Book metadata is its own provenance. Do not publish quote date/time/session as book proof. Add this additive object at the existing orderbook transport boundary:
  `book_time={local_date:string|null,local_time:string|null,timezone:string|null,kor_time:string|null,received_at_ms:nonnegative safe integer|null,date_basis:"receipt_derived"|"unknown",original_date:null}`.
  Current existing GSH gives `local_time=book.Hotime`, `kor_time=book.KorTime`, `local_date=book.Date`, `timezone=book.TZ`, received_at_ms=book.RecvTs. The current producer's date_basis is receipt_derived only when that existing received-date derivation is present; otherwise unknown. No `original` date branch is enabled without an actual input source. Quote's original date/time/session remain a separate object; GSH absent original date is not invented. Current book requires proven own session/time, otherwise stale reference/unavailable and no current prefill/revaluation. Existing KR quote/book paths remain unchanged.

## 7. 발행 전 독립 검토할 기술 항목

No new user policy has been selected. These are the exact technical review points for integration_review_astra/root before code issuance:

1. Request generation uses a fixed resolved window and excludes moving as_of; content generation excludes its own hash/deadline/current quote session. Confirm concrete core/gateway cache lookup/publication order without adding candle requests.
2. `observed_rows` preserves original boundary observations separately from own-normal rows. The minimal B attribution presentation must actually exist before claiming B complete; the draft does not authorize C's whole slot/indicator renderer or truncated display.
3. B1 context helper exposure must reuse the same private windows calculation/LiveSnapshot while keeping its existing public wire/nullable contract. The current 9-file Gemini inspection is supporting evidence, not proof that another producer or a provider capability exists.

Gemini findings on `ncnt10` external example, current native60 disk count and broad producer absence were not adopted. Root confirmed sharedreader generic60 aggregation and the actual LS chart callsite; the new view dispatch goes at that caller. All stated validation remains planned; this document does not report a new runtime PASS.

## 8. 독립 검토 수용 — v2 발행 보완

본 절은 v1의 같은 표면을 구체화하며 충돌하는 모호한 해석에 우선한다. 원 v1 bytes와 manifest는 보존한다. 새 정책이나 C 전체 표시 단위를 추가하지 않는다.

1. **캐시 조회 순서:** FE/Go/core는 응답 전부터 아는 normalized intent(view/symbol/실제 exchange/period/days/to/include_today/limit)로 먼저 후보를 찾는다. 캐시 객체에 보존된 resolved range, request_generation 및 당시 원천·달력 generation을 검증하여 사용한다. 현재 당일 날짜/창이 필요한 검증은 서버 소유 같은 snapshot resolver가 맡으며 브라우저 달력으로 계산하지 않는다. cold miss는 서버가 범위를 먼저 resolve한 뒤 request_generation을 계산하고 원천을 취득해 내용 키에 저장한다. intent→resolved-content 매핑은 별도이며, 아직 응답에 없는 resolved range를 FE 최초 조회 키에서 안다고 가정하지 않는다. B1의 짧은 만료는 현재 가격/형성 권위의 사용을 철회한다. 유효 과거 candle 원문을 삭제하거나 세션 경계마다 무조건 candle fetch하도록 만들지 않는다. 기존 source/cache 만료와 실제 날짜·내용 변경이 candle 재조회 여부를 결정하며 B1 경량 갱신은 분리한다.
2. **B 필수 최소 표시:** 귀속 미정 원행(19:59, 3m 19:57)을 DTO에서 끝내지 말고 실제 차트 소비의 색·배경·tooltip 및 sessionCounts까지 연결한다. 원 시각·OHLCV·출처와 귀속 미정 문구를 표시하고 확정 세션 통계, own atom, 새 자체 정상 지표 입력 및 현재 forming/tick 권위로 승격하지 않는다. 이 최소 surface와 고정 fixture는 B 발주 필수이며 unavailable 반환만으로 B 완료를 대신하지 않는다. 독립 검증된 기존 공식 native 입력의 지표·전략 계약은 그대로 보존한다. C 전체 slot renderer/truncated 표시 확대는 포함하지 않는다.
3. **B1 공유 문맥의 범위:** windows 함수만 노출하지 않는다. 같은 LiveSnapshot에서 validate_live_entry 및 entry.state 판정과 창 계산을 함께 소유하는 내부 context로 분리한다. 검증된 closed는 출력 windows=[], unknown/unavailable은 null이며 default windows 계산 결과가 closed를 open으로 바꾸지 못한다. 공개 B1 Authority DTO의 nullable 필드·기존 generation/hash 입력 및 의미는 변경하지 않는다. chart 전용 복수일 결과는 각 날짜의 같은 검증을 거친다.

근거: 실제 FE loadUsChart/Go chart handler/core 응답 전 cache lookup; B1 windows와 evaluate의 독립 state 판정; 현재 DeskChartPanel에 새 attribution 소비가 아직 없음. 이는 정적 소스 대조이며 새 runtime 실측으로 부르지 않는다. 독립 검토자의 3건은 수용했고 v1 §7의 질문을 이 기술 binding으로 해소한다.
