# 캔들 저장소 후속 원장

> **2026-12-02 부터 살아 있는 후속·부채는 GitHub 이슈로 관리한다**: https://github.com/Fentanest/MyTradingDesk-Backtest/issues (사용자 지시). 이 파일은 그 시점 기록으로 동결한다 — 새 항목을 여기에 쓰지 말고 이슈로 등록한다. 추적 ID → 이슈 대응표는 팀 기록 `.team/reviews/GH-ISSUES-20261202/REPORT.md`.


## BT 묶음의 살아 있는 후속 — 2026-10-25 Codx

기준 `bt-int` 5640cd8d(C1~C5·P1~P3·P2-F1~F6·AU-B 병합). 근거는 `plan-bt-collect-20261022/review-BT-C4*-opus.md`·review-BT-C3-F1·review-BT-C5와 아래 기존 원장이다. P4는 문서 정리이며 이 항목을 구현·운영 적용하지 않는다. 출고 담당은 최종 후보·실제 운영 입력에서 다시 확인한다.

| 후속 | 현재 근거·담당 범위·종료 조건 |
| --- | --- |
| C4 비차단 1 — LS 자격증명 반복 경고 | 자격증명 없음+재적재 대기에서 30초마다 `no_ls_credentials` 경고. C3/수집 담당이 상태 변화 경고·요약으로 제한. 키 부재 선점검·진행 불소모는 F2 수리 완료와 구별 |
| C4 비차단 2 — 공통 즉시 실패 런 비용 | 자격증명은 있으나 coordinator 공통 장애면 1초×전 레그 순회가 남음. 수집 담당이 공통 원인 시 중단/재개 의미를 정한 뒤 최소 수리·판별. 현재 backoff를 장애 해소로 쓰지 않음 |
| C4 비차단 3 — NXT 건너뛰기 저장 | 국장 백필 로스터 밖 키마다 대기 없이 약 460KB `_progress.json` 재기록(기존 C3 영역). 수집 담당이 건너뛰기 정산 내구성 유지하며 쓰기 묶음 필요성 판단 |
| `trash()` 잠금 아래 전체 훑기 | 저장 목록은 잠금 밖 집계+30초 캐시로 수리했지만 삭제의 inventory 전체 훑기는 TARGETS_LOCK 아래 남음. 대량 종목 삭제 지연을 확인한 범위에서 개선 |
| 저장 목록 캐시 만료·동시 조회 | 미장 12,503종 첫 22.8초·캐시 0.15초, 서버 동시 miss 묶음 없음·Gateway 30초 제한. C5는 브라우저 Promise 공유·조작 잠금으로 대응. 서버 동시 사용자/콜드 조회 여유는 후속 관측 |
| 복제본 ② 실제 미장 재개 미확인 | 정지 중 목록 전환의 재적재 기록·campaign_started:false만 확인. LS 부재로 목록 전환 후 실제 캠페인 재개는 미확인. 승인된 격리 입력/대역 또는 별도 승인 운영 인수에서 닫음. ①③④⑤ 통과로 대체 금지 |
| 장시간 기동·출고 인수 | 복제본 45.3~47.7분은 300초 유예 초과. 출고 담당이 실제 복구 진행·startup admission·drained/writers/inflight/us_campaigns·달력 재결속·resume 뒤 다음 레그를 확인. healthcheck 조정은 별도 제품 작업 |
| 출고 설정 잔류 | LS 비밀 파일 존재/권한·미장 갱신/딥닝 스위치, 폐기 env와 keepalive cron 잔류 확인. 초기 시드 약 15일·일일 약 9시간 예상이므로 시각만으로 출고 창 판정 금지. 문서 정리는 운영 정리를 수행한 증거가 아님 |
| 기존 관측 시험 전역 상태 | C3-F1 검수의 `n7s9_2f_deferred` 간헐 실패는 기존 UPDATE_RUNNING 전역 플래그 격리 문제. 시험 담당이 독립 상태로 분리할 후속이며 P4 문서 검사에서 제품/시험을 바꾸지 않음 |
| 최종 통합·검수 | P4 Astra 정식 검수, 최종 통합 후보 validate-all --full·이미지/운영 게이트·Claude 감사는 지정 통합 담당이 회수. 브랜치별 검수를 통합 통과로 승격하지 않음 |

종결/이력: C4 종목 토큰 광역 삭제·stop/drain 누락·history 500·일일 pending 소실·LS 비밀 부재 밀집 루프는 F1/F2 수리·Opus 통과다. 국장 재적재 부분 런 소모는 C3-F2에서 수리했다. 복원 종목 재적재 제외 제안은 철회됐다. P2-F3 모바일 조건은 F4에서 해소됐고 F4~F6은 Astra 통과했다. 삭제된 WTS feed/Redis/주문·빌더·공개 KIS 사본 복원은 후속이 아니다.

## 이전 원장 — 당시 상태·서명 보존

아래 기록의 WTS 전용 feed·Redis·주문·계좌·TradingAgents·strategy_builder 항목은 현재 캔들 실행 범위에서 제외됐다. 해당 경로를 현재 미완료 기능이나 실행 지침으로 해석하지 않는다. 공통 원장·달력·백테스트·운영 데이터 후속은 기존 범위를 보존하며 위 BT 수리로 해소된 항목만 위 판정을 우선한다. 과거 실측·기각·서명은 지우지 않는다.

- **[차단: U30·전체 캠페인] 제공된 주봉 이력 제외·완료 오판정(2026-10-16, Codx):** 요청은 completed·42 attempts·Settled 1·unreceived 0이지만, 84개 proof 문서/42개 distinct response hash에 있는 요청 범위 날짜 2180개(19850104~20261006) 중 560개만 저장됐다. 미저장 1620개는 2016년 이전 1619개와 unknown 20251229 1개다. `fetch_queue`의 `BoundaryPlan::completed_periods` 필터 뒤 cursor finished가 `RequestedRangeCovered`/완료로 이어지는 결함이며 공급 이력 부재가 아니다. 원 2176행 백업의 주 버킷은 raw에 모두 있으나 2002-12-30·2003-12-29·2008-12-29의 연도 교차 주는 provider 날짜 라벨이 복수여서 가격·전체 버킷 유효성은 아직 입증되지 않았다. 별도 달력 적격성·완료 판정과 보호된 raw 복구 검수가 필요하다. 원 백업·현재 CSV·raw/proof를 유지한다. 이 차단이 해소되기 전에는 confirm-release/cleanup/bulk를 실행하지 않는다. 임의 달력 추정·주봉 합성·receipt 조작으로 통과시키지 않는다. 근거: [깊이 원인](<repo>/.git/agent-ops/resume-20261016/execute/u30/history-depth-root-cause.json), [주 버킷 대조](<repo>/.git/agent-ops/resume-20261016/execute/u30/raw-week-bucket-comparison.json).
- **integ-21 후속(2026-10-04, Claude):** ① FLAKY-BLOCKPARSER 비차단(Astra) — `us_candle_store/cal0k_tests.rs` 58행 dispatch 프로파일(`parser_busy_on_dispatch_ms`) 650ms 수면 잠금 시간 의존 잔존, 부하 시 간헐 위험 ② integ-21(31260c6e) 은 validate-all --full exit 0·운영 복제본(ready·pending 0·CSV 불변) 통과 뒤 1차 출고 중 사용자 10/4 「운영 스택 내리고 분리 시작」 결정으로 출고 중단·스택 종료(데이터 보존) ③ 분리 기준 태그 `split-base-20261004` — 캔들·백테스트 분리 계획(`docs/jobs/todo/split-*`)이 정본.
- **integ-14 후속(2026-09-28, Claude):** ① MK-2 배포 뒤 국장 1 캠페인 처리량 전후 비교(배포 전 MK-1 만으로 분당 약 32좌표)·오류율·GenerationBusy 증가 상한 ② MK-2 비차단 N1~N14(중단 사유 구분, 관측 행 범위, 상한 설정 compose·문서 미노출, 재기동 저널 전체 재생 cold 3.3s, 관측 화면 snapshot 지연 최대 약 64좌표, 좌표 완료마다 상태 복사 비용, 외부 소비자 즉시 재대기 시 캠페인 밀림, 캠페인 시작 정리 async 동기 삭제 약 0.2s, 정리 실패 관측 지표 없음 등 — opus-review-MK-2.md) ③ 건강 키 0 복구는 다른 소비자 요청에 의존(결정 (b)).
- **integ-13 후속(2026-09-28, Claude):** ⓪ ls-coordinator TestMK1SlowTokenPreparationDoesNotBurst 타이밍 여유 1ms(40ms 간격을 서버 도착 시각 39ms 로 판정) — 9/28 integ-13 full 에서 load 20 하에 1회 실패, 단독 30·패키지 5회 재실행 통과(코드 무변경) → 송신 시각 기준 측정 또는 여유 확대 ⑤ core 달력 live snapshot is_current/generation 이 KIS-KR 재생 의존성 누락(기존 결함, Astra CALPERF-RS r1 차단 1 → 비차단 판정) ① 원장 변경 직후 첫 재생 약 13초 — 변경 감지 시 백그라운드 사전 계산(single-flight) 검토 ② 미장 달력 원장 누락 날짜(GPRO D 2012-01-16 등) 원인 조사·보충과 격리 좌표 전용 경보, 과거 달력 구멍 대량 시 연속 격리 breaker ③ N13-R6 동시호가 인수 — 9/28 장 시작은 피드 세션 불명으로 불가, 배포 뒤 장 마감 동시호가에서 재확인 ④ 국장 W/M 은 9/27 캠페인이 CAL-0f 배포 전 계획(boundary_wait_calendar)이라 미갱신 — 다음 캠페인 재계획에서 해소 확인.
- **integ-12 후속(2026-09-28, Claude):** ① MK 활성화 게이트 — 배포 직후 두 키 교대 송신·LS 첫 REST 토큰 갱신 전후 피드 WS 끊김·국장 캠페인 처리량(기준 분당 약 10좌표, 9/28 01:05) 관측 ② MK-1 비차단 N1~N8·N11·N12(구세대 401/403 격리, 탐색 플래그 고정, 미송신 주문 outcome_unknown 복원, fsync 3회 증가, IGW00121 등급, LS 403 의미 미확인, 복구 탐색 토큰 발급, key_id 메트릭 라벨, OAuth 200 본문 실패 미확인, 미장 LS 시도 한도 2) ③ MK-4 비차단 4~8(만료 10분 전 대체 없음, Rust 임시 파일 첫 시도 실패, 구 VTS 캐시 미이관, materializer 덮어쓰기 없음, backtester tokenP 운영 여부) ④ 운영 `GET /api/market-calendar` 1건이 25~30초 걸리며 core health timeout·503 — 핸들러 동기 실행(spawn_blocking·비용 상한 필요), 호출처는 게이트웨이 프록시뿐(프런트 소스 검색 미발견) ⑤ MK-2 국장 bounded 병렬(계획 D5)은 MK-1 운영 관측 뒤.
- **integ-11 후속(2026-09-27, Claude):** ① 폐기 비상 스위치 `N1_KR_CALENDAR_KIS_FIRST_ROW_EMERGENCY` 의 `docker-compose.yml`·`.env.example` 잔존 줄 제거(no-op, 설정 변경이라 배정 절차 필요, 소유 Sol) ② CAL-0f 첫 배포 과도기 — kis-kr 참조 구 원장 항목은 재생 proof 가 달라져 Unverified 로 재생되므로 배포 인수 때 기동 재조정 성공 로그 확인(Opus 비차단 #2) ③ Go/Rust KIS 응답 키 대소문자 파리티 차이(이론상, Opus 비차단 #3) ④ UC-3 헤더 주석 정정 1(Astra r9 비차단) ⑤ core 기동 WAL 복구가 WAL 마다 metadata 페이지를 다시 읽어 WAL 4,687개에서 기동 약 10분(integ-10 배포 때 헬스체크 유예 375초를 넘겨 의존 컨테이너가 Created 로 멈춤 → 재실행으로 복구) — 정착된 WAL 정리 또는 복구 비용 축소 필요.
- **archive 추적 커밋(2026-09-27, Claude):** `.git/info/exclude` 는 `docs/jobs/archive/` 를 로컬 오프라인 보관으로 제외하는데 9/26 보관 두 커밋(950cfc8e·4b132386)이 강제 추가로 추적에 넣었다 — 저장소 공개 전 점검(추적 archive 정리)에 합류. 9/27 보관(jobs-closed-20260927)은 커밋하지 않음.
- **integ-10 후속(2026-09-27, Claude):** ① KR-BUSY N01 — expected-coordinates Query 파서 error_class 허용목록에 generation_busy 없음(owner=kr_incremental&error_class=generation_busy → invalid_query) ② KR-BUSY N02 — `wf1_sidecar_interruption_and_before_prepare_never_publish` UTC 1회 OwnerBusy(flock OWNER.lock) 불안정 ③ **KRX 16:10 정산 취급 vs 9/14 이후 애프터마켓 16~20시**(N18-R1 에서 확인) — 16시 이후 당일 봉 있으면 분봉 라이브 조회 생략·일봉 확정, N18 §4~§8 사실 게이트에서 결정.
- **integ-9 후속(2026-09-27, Claude):** ① CAL-0c r7b P2 — `kis_request_range` 에 W/M/Y frozen target 포함 guard(비차단 판정, review-notes) ② listing 중 남는 retained 예산 us 16MB·kr 28MB — series 증가·동시 view 고정 시 재발 가능, M2 예산 판단 ③ 공유 CARGO_TARGET_DIR 로 worktree 간 비교 금지(이전 바이너리 재사용).
- **integ-8 후속(2026-09-27, Claude):** ① CAL-0c 배포 뒤 첫 실행은 구 상태 파일에 coverage 기록이 없어 최신 확정일로 1회 catch-up(종목 수×(D+15m) LS 호출) — 규모·소요 관찰 ② NXT 는 원장 확정 NXT 날짜가 30일 안에 있으면 1회 catch-up(watermark 우회 없음, 운영 watermark 값 미확인) ③ 거래정지 종목은 대상일 누락이 반복돼 포기(3회) 경로 — 실제 응답 모양 미확인 ④ KIS 보충 from 이 30일보다 이를 때 Go 게이트웨이 처리 미확인 ⑤ 성공 좌표마다 store tail 읽기 비용 미측정 ⑥ UC-2 비차단 N-3·N-4·N-6~N-10·N-12(opus-review-UC-2.md) ⑦ UC-4 는 N-1(burst 4)·N-2·N-5 를 범위로 가짐(계획 변경 기록).
- **integ-7 비차단 후속(2026-09-27, Claude):** ① WF1-N1: 게시 intent·후보·generation 예약이 APPLIED·PREPARE 전 실패 뒤에도 남고 청소 경로 없음 ② WF2-R2-N2: hot 슬롯·projection lock 을 staging·fsync 동안 유지해 부하 시 `GenerationBusy` 증가 가능 — typed 분류 후속 ③ CAL-0a F2: 주말 proof 적용기간이 움직이는 커버리지 창이라 horizon(KR 20261231) 미연장 시 주말 proof ID 가 매일 함께 바뀜 ④ CAL-0b: 규칙 투영 파일이 없으면 조용히 원장 항목으로 폴백(표시 없음), 날짜 확정 KRX 호출이 원장 전체를 매번 읽어 약 91ms ⑤ 격리 스모크 overlay `tests/compose/track-d-container-paths.yml` 에 게이트웨이 nxt-archiver 마운트 없음 ⑥ CAL-0d 원인 확정·수리는 배포 뒤 KST 04:00~09:00 창 계측으로 판정(계획 H5 분기).
- **integ-6 비차단 후속(2026-09-27, Claude):** ① OS-1 새 TSX 단위 테스트(`desk-orderbook-auction-failure.test.tsx`)가 기본 `npm test` 선택 대상이 아님(OSA-N1) ② UC-1: 무시되는 기존 미장→한투 pin 을 자동 배정 선택으로 바로 해제할 수 없음(UC1-R2-N1) ③ 피드 demand plan sessions 로그가 미개설 ls:0 세션도 집계(UC1-R2-N2).
- **N15-R3 통합 보류 — N16 증거 생산자 대기(2026-09-26 사용자 결정, Claude):** R3-4·1·2·3·5·6 정식 검수 전부 통과, 후보 `w-n15r3` `76f547ef`(기준 main 이전 integ 계열, 통합 시 최신 main 에 병합·전체 검사 필요). 지금 통합하면 정규·애프터 형성 일봉은 서버 권위(공급자 D)로, 프리마켓·주간거래 형성 일봉은 운영 N16 증거 생산자가 없어 unavailable 이 되므로 보류. N16 생산자 준비 시 재개.
- **INC-WAL-1 후속(2026-09-26, Claude, Opus r3 비차단):** ① 새 좌표 첫 커밋 직후 게시 단계 저장 I/O 실패는 여전히 영구 pending·readiness 전역 실패(R12 이월 — 새 좌표 redo 가 전체 metadata scan 과 충돌, 계획 검토 필요, 수동 복구 절차 런북 기재 권고). ② 좌표 하나만 redo 불가여도 series_ledger readiness 전역 실패(F-6, M2 §7-1 과 어긋남). ③ 부하 시각 PREPARE 전 거절 증가 가능·호출자 재시도 미확인(R2-N2). ④ reconcile 경로의 새 표기 전용 테스트 없음(R2-N3). ⑤ 36k 행 1m redo 예약 여유 약 30MB.
- **`store_routes::tests::n7s9_2f_h_routes_kr_daily_minute_and_today_call_actual_handler` 전체 실행 시 불안정(2026-09-24, Claude 실측, 소유 Sol, 비차단):** `w-ruff-baseline` 에서 `validate-all --baseline` 의 core 전체 테스트(기본 병렬) 중 1회 실패(`left (false,…)` vs `right (…,true,…)` — 호출된 핸들러 플래그 불일치), main 에서 단독 실행은 통과. 공유 정적 상태에 의존하는 호출 플래그로 추정 — 격리(테스트별 상태) 필요. 로그 scratchpad `ruff-baseline/validate-baseline-main-env-2.log:2182`, `main-n7s9-2f-h-test.log`.
- **키움 REST 명세 9/24 영향 대조 완료(2026-09-24, Sol):** 9/19·9/24 `getApiInfoListAjax` 원본 비교에서 API ID 345개 동일, 변경 API 83개(F4·F5·FE·FT 4개와 설명 변경 중심 79개)를 확인했다. F4·F5 응답 `stexTp` 삭제, 네 TR 요청 `data` 필수화(빈값→`Y`)를 반영했다. **대조 완료: 코드 영향 없음, 명세 문서 갱신 `0a6a5285`** — `api-gateway-go`에 해당 실시간 TR 문자열·`stexTp` 소비자 0건(2026-09-24 검색). 상세 `docs/broker-apis/kiwoom-rest-api-structure-and-functional-spec-ko.md`.
- **STOP5 ② Python 이벤트 계약 — 조사 종결(2026-09-24, Claude/Gemini):** Python 전수 조사에서 서비스 간 pub/sub 이벤트·schema/version 페이로드 없음(21 호출은 외부 KIS WS 구독·threading.Event·LLM 지시). 계약 확장 불필요. Go Redis `md:*` 계약은 F1/F2 정본. 원문 `docs/jobs/todo/track-inventory-20260924/stop5-2-events.md`.
- **✅ LS 피드 영수증 결함 수리·재기동(2026-09-23 22:05, `b9a9ef2b`, Claude, Astra 검수 대기):** 원인은 LS 등록 ACK 에 `tr_key` 가 없어 ACK 활성화가 건너뛰어진 것 — 첫 체결 프레임에서 활성화. 재기동은 축소 설정(셸 env `LS_FEED_OVERSEAS_UNIVERSE=off LS_FEED_MARKETS=none`)으로 했다. **F1 A0-min 피드가 배포되면 이 셸 env 없이 평소 `.env` 로 띄워야 한다** — 새 피드에서 `LS_FEED_MARKETS` 는 국장 종목 조회 필터라 `none` 이면 국장 관심종목을 못 찾는다. 권한 원장은 61,994 에서 멈췄고 옛 레코드는 은퇴 26시간 뒤 정리된다.
- **✅ 운영 .env 이관 — 폐기 키 정리(2026-09-24, Claude):** 스크리너·특수 티커·옛 샤드 설정 키 9개(`SCREENER_*` 5·`UNIVERSE_DEFAULT_CAP`·`WATCH_BOT_UNIVERSE_SCAN_CAP`·`LS_FEED_SYMBOLS_PER_SOCKET`·`LS_FEED_OVERSEAS_SYMBOLS_PER_SOCKET`)를 운영 `.env`·`.env.example` 에서 지웠다(146키, 보존 미참조 0). 피드의 `ShardSymbols`·`MergeOverseasUniverse`·샤드 설정 필드도 삭제(`w-feed-a2`). ⚠️ `w-feed-a2` 배포 전까지 main 의 env 검사는 155 를 기대해 실패한다 — a2 를 함께 배포한다.
- **피드 `md:ticks:*` 발행 — 소비자 없음(2026-09-24):** 유일한 소비자였던 스크리너를 지웠다. 발행은 N17 쓰기 권한 원자 스크립트의 키 목록(`redisbus.go:752`)에 묶여 있어 이번에는 남겼다. 권한 스크립트를 고칠 때 함께 뺀다. 소유 Sol.
- **LS SC1/AS1 칸 실측(10/1 이후):** LS #2 키로 한 세션에 200건 등록 뒤 SC1 등록 → 거절이면 체결통보도 200칸에 셈. 한 연결 공유 설계의 LS 예산(195→193) 확정용.
- **한투·LS 주문 키 한 연결 공유(2026-09-24):** 공식 예제처럼 한투 #1(LS #1) 연결 하나에 시세와 체결통보(H0STCNI0·H0GSCNI0)를 함께 싣고 한쪽이 다른 쪽에 넘긴다 — 지금은 실전 한투 봇이 돌면 #1 구독이 양보한다. 주문 체결 경로 변경이라 `!계획!`·Astra 검수 필요.
- **F1 남은 일(2026-09-24, 저녁 갱신):** LS 등록 단위 해제·LS 호가 B·IP 등록 속도 제한·한투 주문 키 양보 구현(`w-feed-a3`). KIS 최소화 제거 결정 → 한투 REST 봉 수집 경로는 계획 필요. 병렬 수집 효과는 두 번째 LS 키 실측 필요. 이전 항목: ① ~~코어 LS 체결통보 소켓 공유~~ 구현(`w-feed-a2`, 9/24 `ls_fill_hub.rs`) ② ~~쓰기 권한 원장 재설계~~ 구현(`w-feed-a2`, 9/24 저널·비활성 소유자 정리·종료 사유 분리). 남은 한계: 활성 소유자는 26시간 보관이라 전체 재접속 약 7회/26h(키 4개 기준)를 넘으면 영수증 4 MiB 에 닿는다 — 75% 경고로 감시 ③ ~~B 단계 한투 실시간 어댑터~~ 구현(`w-feed-a2`, 9/24) — 남은 것: 한투 키 실연결 확인(사용자가 `KIS_WS_*` 입력 뒤), 한투 미장 주간거래(R 접두 키) 미수신, 한투 거래대금 단위 실측, 앱키당 세션 수 공식 원문, ~~데스크 호가 예약칸 배정~~(9/24 구현) ④ `claude-verify` 사용자의 특수 티커 봇 `verify_universe` 워크스페이스(9/7 재부팅 뒤 읽기 불가, 격리 중) 보관 이동 — 권한 분류기가 운영 데이터 이동을 막아 사용자 판단 필요.
- **🔴 F1 실시간 시세 앱키 풀 전환 — `plan-only` 정본 v2, 구현 대기(2026-09-23 사용자 `!계획만!`, Claude·Opus·Gemini 반박 1+1 종료):** LS 가 **2026-10-01(목)** 부터 실시간을 「앱키당 세션 3·세션당 구독 200(TR×종목)」으로 제한한다(공지 9/23 게시, 9/27 12~15시 시스템 작업). 현재 피드는 국장 전 종목+미장 매니페스트를 57 소켓으로 받아 **그대로면 10/1 시세 중단**. 정본 `docs/jobs/todo/feed-keypool-plan-20260923.md`(gitignored). 단계: S0 지금 응급(설정 축소, 사용자 결정) → **A0-min 9/29 판정·9/30 배포**(키 1개·정적 세션 상한·관심종목 국장+미장·봇 수요 파일·전 종목 구독 제거·등록 전 한도 검사) → A1(다중 키·연결 단위 임대·해제·스크리너/특수 티커 제거·봇 2개 삭제·「실시간 키 현황」 UI) → B(한투 실시간, 공식 한도 확인 뒤). 사용자 질문 Q1~Q4 대기. 구현은 명시 지시 뒤 Sol.
- **🔴 국장 종목 일봉이 2026-09-05 이후 한 번도 갱신되지 않았다 — 사용자 결정 대기(2026-09-23 16:40 점검에서 발견, Claude 실측·Gemini `kr-stall-0923` 대조, 소유 결정 사용자·구현 Sol):** **→ 2026-09-24 복구 구현(계획 `kr-daily-recovery-plan-20260924.md` 정본 v4, KR-A `2dc503ad`·KR-B 구현, Astra 정식 검수·배포 대기, 10/5 이전 배포 필수, 첫 복구 거래일 9/28). 설계 한계: 국장 휴장 `ConfirmedClosed` 경로 부재 → 휴장 포함 W/M/Y 버킷 대기 잔존(별도 계획: KIS N 행 채택 또는 KRX 연간표 승격), 9/4~9/23 지수 행은 t8429 provisional. KIS 첫 줄 비상 스위치 `N1_KR_CALENDAR_KIS_FIRST_ROW_EMERGENCY`(기본 OFF) 존재.**
  - **현상**: `data/candle-store/equity/krx/**` 최신 수정 2026-09-05, 삼성전자 D 마지막 봉 2026-09-04. 코어 `/api/candles/005930` 이 `axis_stale_days: 19` 를 보고한다. 9/23 16:10 갱신은 `total 0`·`stopped_because boundary_wait_calendar`·`boundary:krx:{D,W,M,Y}` 가 `calendar_incomplete`. NXT 종목 CSV 도 최신 9/05. NXT 달력은 `nextrade:independent-calendar` 확정이 9/13 에서 멈췄고 `data/nxt-archiver/calendar-evidence.json` 도 9/13 20:35 이후 갱신이 없다. **9/23 20:30·20:35 실측으로 확정(`evidence/integ-5/nxt-2030-watch.log`)**: ① NXT 달력 아카이버가 `scripts/nxt_calendar.py:121` `walk()` 에서 `RuntimeError: duplicate/stalled NXT calendar page`(넥스트레이드 달력 페이지 반복)로 exit 1 → 30분 뒤 재시도(최대 3회). 그래서 `calendar-evidence.json` 이 9/13 이후 갱신되지 않는다. ② NXT 일봉 갱신(20:30)은 `candle daily update venue:nxt blocked: roster_unavailable` 와 `boundary_wait_calendar` 로 0건. **Gemini 의 두 추정(`krx_calendar.refresh()` 에서 막힘, KRX 전역 락 점유)은 모두 기각.** 미장은 매일 정상.
  - **원인(순서 모순)**: 갱신기(16:10)는 N7-G(9/6) 이후 `candle_expectations/calendar.rs:149` 에서 **오늘 포함 과거 날짜가 `ConfirmedOpen/Closed` 여야** 호출한다. 국장 날짜를 확정하는 근거는 ① LS 지수 001·101·301 D 의 3중 교집합(`data_integrity_ledger.rs:531`) ② KIS CTCA0903R 인데, ②는 응답이 항상 `tr_cont=M` 이라 설계상 미채택(`api-gateway-go/handlers/market_calendar.go:749`, 코어 테스트가 미확인을 명시 요구, N14-A 페이지 조회 캠페인은 운영 OFF). ①의 지수 봉은 **16:20 이후, 그것도 누가 그 지수를 조회해 `consumer_store_miss` 가 생겨야** 들어온다. 날짜 전진(`advance_index_periods_to_confirmed_date`)은 오늘이 확정돼야 돌아 교착이다. 코스피200(101)은 9/3 이후 조회가 없어 멈췄고(`101.csv` 마지막 9/3), 그래서 9/4 이후 모든 날짜가 미확정이다. 국장 쪽은 이 대기를 경보·로그로 알리지 않는다(US 는 `report_index_us_advance_error` 가 있음).
  - **영향**: 국장 차트·백테스트·워치봇·TradingAgents 국장 데이터가 9/4 에서 멈춤. 갱신기는 최근 약 30일 D 창을 다시 덮으므로 **10/5 경 전에 풀려야 자동 복구**된다(그 뒤는 백필 필요).
  - **선택지(결정 필요)**: (a) KIS 기록의 **요청 날짜 첫 줄만** 확정 근거로 채택 — 저장된 9/4~ 기록 20건에 소급돼 즉시 풀림, 대신 「한투는 보험」 결정과 코어 테스트를 바꾼다 (b) 달력 증거 지수 3개 D 를 16:20 승격에서 **소비자 없이도 매일 요청**하고, 국장 갱신기를 그 확정 뒤로 재시도 — 설계 유지, 변경 범위 큼 (c) N14-A 페이지 조회 캠페인 운영 활성화 — 종료 응답 원본 확보가 선행. **권장: (b) + 경보 추가, 급하면 (a) 를 임시로.** 거래일·저장 데이터 계약 변경이므로 Astra 검수 필수(Codex 한도 복구 9/26 22:35 이후).
- **지수 수집 전반이 9/2~9/3 에서 멈춰 있다(2026-09-23 18:30 화면·저장소 실측, Claude, 소유 Sol):** 지수 워크벤치 카드가 국내 전부 「차트 마지막 저장일 2026-09-03」, 미국 전부 「마지막 저장일 2026-09-02」. 저장소 실측: `index/us/D/SPI@SPX.csv`·`DJI@DJI.csv` 마지막 봉 9/02(수정 9/03), `index/krx/1m/001.csv` 마지막 9/03 15:30, `index/krx/D/001.csv`·`301.csv` 만 9/22(소비자 조회로 갱신). 미국 D 는 오늘 13시 배포한 `w-idxus`(지수 거래일 전진)가 고치는 대상이라 **9/24 새벽 미장 마감 뒤 전진 여부를 관찰**한다. 국내는 위 🔴 교착과 같은 뿌리로 본다.
- **N16-C1 지수 관측이 9/23 장중 0건(2026-09-23, Claude 실측, Gemini `n16c1-0923` 조사 중):** `data/shared/index-observations/ticks-v1.jsonl`·`gaps-v1.jsonl` 이 첫 배포(10:41) 이후 0바이트, 피드 health `indexticks 0`·`passive_transport.store.accepted 0`. 18:19 재배포 전 로그는 소실. 설정 문제인지 코드 결함인지 미확정.
- **포트폴리오 자동 스냅샷 9/22분 4사 중 3사 부분 수집(2026-09-23 12:57 실행, Claude 실측):** 키움 complete, KIS `partial/source_unavailable`, LS `partial/partial_valuation`(`COSOQ00201` rsp_cd `02679` `broker_read_unavailable`), 토스 `partial/partial_valuation`. 원인 미조사. 소유 Sol.
- **애프터마켓 거래량이 16:10 일봉에 빠질 수 있다(2026-09-23 Gemini `krx-am-fact-0923`, 미실측):** Toss OpenAPI 1.2.17 명세는 「당일 누적 거래량은 애프터마켓 포함」이라고 적는다. KRX 공식 원문(`rule.krx.co.kr`)은 503 으로 미확보, 종가는 15:30 정규장 종가 유지로 추정. 국장 갱신이 복구되면 같은 날짜 D 봉의 거래량을 16:10 적재분과 20:00 이후 재조회분으로 비교 실측한다. 소유 Claude(실측)·Sol(적재 시각 조정 시).
- **`ingestion_observability::timeout_singleflight_and_warm_gets_do_not_start_new_reads` 부하 의존 불안정(2026-09-23, Claude):** `validate-all --full` 의 엔진 TZ 행렬 중 America/New_York 1회 실패(`:1787` workers_started≠1), 같은 커밋에서 단독 6회 모두 통과. 100ms 지연·10ms 마감·120ms sleep 에 기대는 시간 경쟁이며 이번 변경과 무관(파일 마지막 변경 `41ba8e01`). 소유 Sol, 비차단. → 2026-09-26 C-6: 워커 지연 경쟁은 `89885438` WorkerGate 로 해소, warm-cache 5초 TTL 벽시계 의존 잔존 → C6-4a(`ops-c6-plan-20260926.md`).
- **TradingAgents 테스트가 저장소 경로에 관측 로그를 남긴다(2026-09-23, Claude, 소유 Sol, 비차단):** w-ta-sync3 에서 `pytest` 실행 뒤 `apps/tradingagents/data/tradingagents/state/credential-observations.{jsonl,lock}`(opendart `http_failure` 관측, 비밀 없음)이 생겨 커밋에 섞일 뻔했다(커밋에서 제거, 파일은 scratchpad `ta-test-leak/` 보관). `runtime_state.tradingagents_state_dir()` 기본값은 `~/.tradingagents/state` 라 상대 경로가 어디서 오는지 미확정. 테스트가 `TRADINGAGENTS_STATE_DIR` 를 tmp 로 고정하거나 경로를 gitignore 해야 한다. → 2026-09-26 C-6: 격리는 `19a28131` 에 구현됨, 잔여 누수 실측·`test_cli_prefs` 예외 → C6-3.
- **KIS 공식 저장소 추가 반영 없음(2026-09-23, Claude):** 참조 레포 `open-trading-api` 신규 커밋 7건 중 보안 수정(`899ada7`·`2302615`·`b4e6249`)은 8/31 `a14c02ff` 선별 반영에 이미 들어 있고, 나머지(Windows stdio·모의 TR·NPM 패키지)는 우리 경로와 무관하다.
- **STOP 5건 계획 초안 작성(2026-09-23, Claude):** 정본 계획이 없어 구현하지 않았다. 결정 질문·권장안은 `docs/jobs/todo/stop5-plan-drafts-20260923.md`. 항목별 `!계획!`/`!계획만!` 대기.
- **✅ M2 이관 완료(2026-09-23 14:17, Claude, `m2p`)** — `selection=New`·`write=new`. 막았던 셋: `data/shared` 미마운트(증명 빈 값), 좌표마다 달력 재적재로 verify 600초 초과(수리 `101be466`: 이관 명령은 달력 1회 적재, full 통과), redo 가 이미 반영된 WAL 을 현재 달력으로 재투영해 `calendar_proof_id` 5,849건 갱신(**사용자 결정 A 로 §6-4 예외 허용**, 빈 값 0). **후속**: ① Astra 사후 검수(`101be466` + 판정 예외) ② 런타임 투영(`project_wal_coordinate`)도 WAL 마다 달력을 재적재한다 — 성능 관찰 대상(소유 Sol) ③ redo 가 이미 반영된 WAL 의 기존 증명을 보존할지 설계 판단(소유 Sol).
- **M2 이관 필수 마운트 — `data/shared` 를 `<data-root>/shared` 로(2026-09-23 실측, Claude, 소유 Claude 문서):** 도구 컨테이너에 없으면 투영이 달력을 못 읽고 `.ok()` 로 조용히 `None` → redo 좌표의 **`calendar_proof_id` 전부 빈 값**(`m2k` 에서 784 좌표·1,381,754 날짜). 9/22 Sol 명령도 같은 누락이었다. 정본 §6-3 에 반영함. 별도로 **`.ok()` 로 달력 실패를 삼켜 증명 필드를 비우는 코드**는 fail-closed 로 바꿀지 판단 필요(소유 Sol).
- **⚠️ M2 되돌리기 경로의 날짜 상한 2,000,000(2026-09-23, Claude, 소유 Claude 판정·Sol 구현):** 이관은 1,976,614 건에서 완료했다. 전환 뒤 legacy JSON 은 갱신되지 않으므로 legacy 로 되돌리려면 **export 가 필수**인데 export 가 `max_date_entries` 2,000,000 에 걸린다 — 하루 약 10만 건 증가라 **며칠 안에 되돌리기 불가**. 정본 §10 대로 실측 기반 재판정이 필요하다(1.19 GB·197만 건에서 import 554초·verify 228초·export 126초 실측).
- **코어 compose healthcheck `start_period` 10초가 기동 복구(약 3분 반)보다 짧다(2026-09-23 배포 실측, Claude, 소유 Sol):** 전체 배포에서 core 가 unhealthy 로 판정돼 의존 서비스(api-gateway·UI 5개)가 `created` 로 남았다. 재실행으로 복구. 배포 게이트에서 반복될 것. → ✅ 2026-09-26 C-6 종결: 설정 `start_period: 300s`(`docker-compose.yml:88`). 9/25 배포 healthy 는 그 시점 실측.
- **이미지 빌드가 검증 게이트에 없다(2026-09-23, Claude, 소유 Sol):** `validate-all --full` 통과 후보(`ed437d06`)가 core Dockerfile 에 `domestic-session-contract.json` 복사가 빠져(`32864e35`, 9/21) **이미지 빌드 실패**. 9/12 이후 아무도 빌드하지 않아 4차 통합 배포에서 처음 드러남(`b68c9cd0` 수리). 최종 후보 검사에 `deploy-compose.sh --build-only` 포함 여부 결정 필요. → ✅ 2026-09-26 C-6 결정: 빌드 게이트는 배포 단계(`--build-only` 필수, 런북 정본 실행 경로), `validate-all` 에는 넣지 않음.
- **LS 피드 UID 65532 전환의 배포 선행 조건(2026-09-23 실측, Claude, 런북 반영함):** 새 피드는 root 가 아니다. ① `data/ls-feed-authority` 0700·`data/shared/writer-authority` 0755·`data/shared/index-observations` 0700 을 65532 소유로 생성 ② `data/shared/last-known-quotes` chown ③ `authority-init` 1회 ④ **coordinator 키 `data/secrets/ls-coordinator/ls-coordinator-market-feed.key` 그룹을 65532 로**(1000:65532 0640) — 없으면 `last_error_class=configuration` 으로 연결 0.
- **✅ worktree·브랜치 정리 완료(2026-09-23, Claude):** worktree 0, 로컬 브랜치 `main` 하나. 삭제 전 무시 파일 64개는 `~/mtd-worktree-archive-20260923/worktree-ignored-files.tar.gz` 에 보관(비밀값 사본 제외).
- **⚠️ 저장소 공개 전 필수 점검 — 2026-09-22 Claude 실측 완료, 처리 대상 3건:** 사용자가 **이 저장소를 나중에 공개할 계획**이라고 밝혔다(계좌번호는 교체 예정이므로 이력은 그대로 둔다는 결정). 2026-09-19 전수 점검 **이후 137커밋**(`d2b51ebb..main`)을 Claude 가 직접 훑었다.
  - **깨끗함**: 자격증명 패턴 0건(`sk-`·`AIza`·`ghp_`·`AKIA`·PEM 개인키), 계좌번호 형태 0건, 이메일 0건, 내부 IP 0건. 긴 숫자는 전부 `333333333333` 류 테스트 픽스처와 유닉스 타임스탬프였다.
  - **처리 ①**: **`docs/jobs/archive/` 는 추적 대상이다.** `.gitignore:95-96` 은 `todo/**`·`done/**` 만 제외한다. 추적 68파일 6.7 MB 가 공개되면 함께 나간다. **Claude 가 지시서마다 「`docs/jobs/**` 는 gitignored」라고 적어온 것은 부정확했다.**
  - **처리 ②**: 그 추적 archive 에 **`/home/<user>` 경로가 3파일 5곳**(`m1-measure-20260907/limited-NJKJHG/environment.json`, `limited-rs7faP/environment.json`, `n14b0-20260908/report.md`). 툴체인 경로(`~/.cargo/bin/cargo`)라 비밀은 아니나 **사용자명이 드러난다.** 9/19 점검이 `docs/reviews/` 사본에서는 가렸으나 이 경로는 남았다.
  - **✅ 처리 ③ 수리(2026-09-23 `9aed9e78`, Claude)**: `CONTEXT_SERVICE_DATABASE_URL` 을 `${POSTGRES_USER}`·`${POSTGRES_PASSWORD}`·`${POSTGRES_DB}` 로 조립하고 env 계약 기대값을 맞췄다. 현재 `.env` 기준 렌더 결과는 기존 문자열과 같음(값 비교만). 비밀번호에 URL 예약 문자를 쓰지 말 것을 `.env.example` 에 적었다. ①(archive 추적 제외)·②(사용자명 경로)는 사용자 결정 대기 — ②는 해시로 묶인 증거 파일(`raw-file-sha256.txt:5690`)이라 가리면 증거가 깨지고, 이력에는 어차피 남는다.
  - **처리 ③(2026-09-22 정정)**: `POSTGRES_PASSWORD` 는 **노출이 아니라 「바꿀 수 없음」이 문제다.** 앞서 적은 「추적 파일 6곳」은 문자열 등장 횟수였고 그중 둘은 이 backlog 와 review-notes 의 내 메모다 — 부정확했다. 기본값 `mytradingdesk` 가 실제 비밀번호 자리에 들어간 곳은 셋이다: `.env.example:154`, `docker-compose.yml:657`(`${POSTGRES_PASSWORD:-mytradingdesk}`, 치환됨), **`docker-compose.yml:121`(`CONTEXT_SERVICE_DATABASE_URL: postgresql://mytradingdesk:mytradingdesk@postgres:5432/mytradingdesk` — 치환 없는 고정 문자열)**. 게다가 `scripts/verify-env-contracts.py:242` 가 그 고정 문자열을 `FIXED_COMPOSE_WIRING` 기대값으로 박아뒀다. 따라서 `.env` 에서 비밀번호만 바꾸면 **postgres 는 새 비밀번호로 뜨고 context-service 는 옛 비밀번호로 접속해 인증 실패**하며, 121줄을 고치면 이번에는 env-contract 검사가 깨진다. **세 곳을 함께 고쳐야 한다**(설정 변경이므로 Sol 몫). **노출 자체는 아니다** — postgres 는 `127.0.0.1:${POSTGRES_PORT:-5432}` 로만 바인딩하며 운영 컨테이너에서 `127.0.0.1:5432->5432/tcp` 로 실측 확인했다. `tests/compose/track-d-container-paths.yml:126` 은 다른 값(`track_d_path_audit`)이라 무관하다.
  - **오탐 기록**: `39063057-30` 은 `raw-file-sha256.txt` 의 SHA256 문자열 내부, `user@1000.service` 는 systemd 유닛명이다. 계좌·이메일이 아니다.
  - **미해결(사용자 결정)**: 옛 커밋 CHANGELOG 의 LS 계좌번호 두 개. 교체 완료 확인이 공개 게이트다.
  - `.env`·`data/` 는 추적 파일 0개로 gitignore 가 실제로 막고 있음을 확인했다. 소유 Claude, **공개 시점에 한해 차단.**
- **M2 이관 절차의 미문서화 요건 셋(2026-09-22 실측·정정, Claude):** ① **work-dir 는 컨테이너 안에서 `/app/data` 와 같은 바인드 트리에 있어야 한다** — 첫 activation 이 `EXDEV`·`exit 3` 실패했다. **호스트에서는 저장소·`data/`·`/tmp` 가 모두 같은 파일시스템이므로**(단일 `/` 마운트) 이는 호스트가 아니라 컨테이너 마운트 차이 문제다. ② **work-dir 는 저장소 작업 트리 밖이어야 한다** — 저장소 루트에 만든 `.m2g-migration-work-*` 의 root 소유 하위 디렉터리가 `n13_f1_raw_consumer_contracts.py` 의 repo-wide `rg` 스캔을 죽여 `validate-all --full` 이 8건 실패했다. **①과 ②를 동시에 만족하는 곳은 `data/m2-migration-work/`** 다(`data/**` 가 gitignore 와 소스 스캔 제외 양쪽에 이미 있다). ③ **frozen source 파일의 UID 가 도구 실행 UID 와 맞아야 한다** — import 가 `OwnerMismatch` 로 즉시 거절됐다. 둘 다 Sol 이 원본을 바꾸지 않고 우회했으나 정본 `m2-series-ledger-incremental-store-20260909.md` §6-3 CLI 절에 요건으로 없다. 다음 이관 전에 추가한다. 소유 Claude(문서), 비차단.
- **코어 엔진 종료 경로가 오래 걸린다 — 창 연장으로 풀리지 않는다(2026-09-22 재확인, Claude):** M2 이관의 quiesce 가 **60초에서 세 번, 180초에서 한 번 모두 창을 전부 소비하고 `exit 137`**(SIGKILL)로 끝났다. 실측 `60.266`·`60.275`·`60.20`·`180`초. **창을 3배로 늘려도 같다는 것은 종료 경로 자체가 오래 걸린다는 뜻이다.** 단순 창 연장이 아니라 **무엇이 종료를 막는지 조사**해야 한다. 부수 비용: 재시작 시 legacy WAL 복구가 약 6분 걸리고 그동안 원장이 커진다(이번에 40.8 MB 증가). 소유 Sol, 비차단.
## 2026-09-20 게이트웨이 마운트 유실 사고 후속 — Claude

> **✅ 해소 확인(2026-09-21 17:1x, Claude 실측).** 게이트웨이 컨테이너 `mytradingdesk-api-gateway-1` 이 2026-09-20 18:41 KST 에 재시작되면서 **중첩 바인드 6개가 모두 정상 마운트됐다** — `/app/data/shared`, `/app/data/candle-store`(ro), `/app/data/investor-flow-store`(ro), `/app/data/diagnostics`, `/app/data/backtester`, `/app/data/strategy-builder`. `HostConfig.Binds` 선언과 실제 `Mounts` 가 일치한다. 데이터 경로도 확인했다: 컨테이너 안에서 `/app/data/shared/market-calendar/market-ledger.json` 이 **7,230,825 바이트·2026-09-21 17:07 갱신본**으로 보인다(이전에는 ENOENT 였다). 따라서 지수 워크벤치 빈 차트의 원인 ② (운영 API 503·ENOENT)는 해소됐다. **원인 ① (초기 「당일」 화면이 의도적으로 빈 계열을 두고 「마지막 저장일 보기」를 눌러야 표시)은 제품 의미 결정 사안으로 남는다** — W-IDX-FIX ①, 사용자 결정 대기.



- **NXT 컷오버 롤백 스크립트가 Go 선택 건수를 강제하지 않음(2026-09-21, W-F2 일괄 검수 Astra 권고, Claude):** `scripts/verify-nxt-cutover-rollback.sh`가 Go 실행 결과의 선택 건수를 직접 확인하지 않는다. 현재 fixture 이름은 일치해 6단계 모두 PASS(`/tmp/w-f2-cutover-rollback.log`, selected=6)이나, 테스트 이름이 바뀌면 0건 선택이 조용히 성공으로 읽힌다. 후속: 선택 건수 0을 실패로 만드는 가드 추가. 소유 Sol, 비차단.
- **N7S9 관측 계약 테스트의 fixture 자기 단언 4줄(2026-09-21, W-N7S9-O, Claude 지적·Astra 확인):** `strategy_builder/frontend/src/lib/api/ingestion-observability.test.ts` 191~194줄의 단언 4개가 fixture 리터럴을 그대로 다시 읽어 제품 코드를 통과하지 않는다. 무해하지만 계약 증거로 세지 않는다. 같은 테스트의 나머지 4개(`decodeIngestionObservability`·`observationPresentation` 경유)가 유효 증거다. 후속: 자기 단언을 생산자 계약 검증으로 바꾸거나 제거. 소유 Sol, 비차단.
- **W-N15 Rust 4TZ 로그에 명령 placeholder 잔존(2026-09-21, 일괄 검수 Astra 미확인 항목, Claude):** 기존 4TZ 원로그의 명령 줄이 실제 실행 명령이 아니라 placeholder로 남아 있어 그 로그만으로는 재현 명령을 복원할 수 없다. 대상 SHA·tree 바이트 일치는 확인돼 결과 재사용은 유효 판정. 후속: 다음 실행에서 명령 전문을 기록. 소유 Sol, 비차단.
- **N7S9 §9-L·§9-R·§9-H 미착수(2026-09-21 재확인, Claude):** §9-L(전 기대 좌표 증거 목록)은 **M2가 logical coordinate reader를 제공한 뒤**에만 착수한다. §9-R(수동 좌표 재시도)·§9-H(차트 persistence metadata)도 `docs/jobs/todo/n7s9-ingest-observability-contract-20260909.md`가 계속 소유한다. §9-O는 종결(브랜치 w-n7s9-o `5126371d` 통과).
- **N17 권위 철회와 메타데이터 손상이 같은 사유 문자열로 합쳐짐(2026-09-21, 2차-c full 실패 판정 부산물, Claude):** `n7s9-lrh.ts`의 `persistenceIdentity` 강화 뒤, Go stale handler 가 권위 철회로 내보내는 **빈 identity**와 실제로 **깨진 메타데이터**가 둘 다 `invalid_metadata` 로 분류된다. 강화 이전에는 전자가 `identity_mismatch` 였다. 안전 등급은 같고(둘 다 `unavailable`) 권위 만료의 정확한 사유는 `intradayEvidence.verdict.reason = cache_authority_expired` 가 들고 있어 차단은 아니다. 다만 진단 해상도가 한 단계 줄었다. 후속 후보: 철회를 `identity: null` 로 보내고 디코더가 `authority_withdrawn` 같은 별도 사유를 내게 한다. Go·TS·계약 문서가 함께 움직여야 하므로 N17 범위에서 다룬다. 소유 Sol, 비차단.
- **캔들 캐시 historical 메타데이터 과소 계상(2026-09-21, W-F4-r Astra N1, Claude 비차단 판정):** `historical_reader.rs:412`의 `2*key_bytes+512`가 표본에서 540 B를 과금하는데 실제 보유 메타데이터 하한은 963 B다(inline entry 656 + 키 2사본 28 + proof 경로 capacity 87 + content SHA 64 + 콜백 inline 128). **최소 423 B가 빠진다.** HashMap 여유 버킷·allocation Arc·resident 맵·allocator 메타데이터는 하한에 미포함. RSS 실측이 아니라 size_of/capacity 관찰이다. **예산 계기값을 실제 메모리 상한으로 읽으면 사용량을 낮게 본다.** 소규모 봉을 많이 보관할수록 상대 오차가 커진다. 총량이 예산에 비례해 유계라 차단은 아니다. 후속: `bookkeeping_bytes`의 추정 범위를 명시하고 구조체·closure·proof 경로·digest 보유 비용을 반영하는 크기 검증을 추가한다. **`R_limit` 정본화와 함께 다루는 것이 자연스럽다**(W-F4가 발명 금지로 null 유지 중). 소유 Sol, 비차단.
- **N13-F4 하네스 warm 시간의 해석 한계(2026-09-21, W-F4-r Astra 권고, Claude):** 하네스의 warm 구간은 proof 검증을 우회한다. 그 수치를 실제 historical 조회 성능으로 확대 해석하면 안 된다. 계측 보고에 이 한계를 함께 적는다. 소유 Sol, 비차단.
- **N9 기동 소켓 오류 판정 전환(2026-09-20, W-N9I):** 원인은 공급자 야간·주말 상태(코드 결함 아님). N9-10 「기동 오류 0」은 평일 장중 또는 07:55 KST 직전 기동에서만 판정. 권고 후속(비차단): `ls-market-feed/wsmanager.go:168` `maxReconnectBackoff` 30초 고정 → 서버 장기 무응답(주말 점검 등) 시 최대 300초까지 점진 확대(9/19 토 낮 dial 재시도 ≈5,000건/2시간 관측); 기동 stagger 창 안 조기 실패 샤드의 즉시 재시도 억제(선택). 매일 06:10 KST LS `close 1000 Bye` 일괄 종료는 정상 관측 항목으로 대시보드 표기 후보. — Claude
- **backtester 계약 테스트가 gitignored 검증 증거에 의존(2026-09-21, 통합 1차-b 실측, Claude):** `apps/open-trading-api/backtester/tests/test_intraday_document_*`·evidence traceability 9종이 `.gitignore`(`reports/`) 대상인 `backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`을 읽어 clean checkout·새 worktree에서 `validate-all.sh --full` 첫 단계가 실패한다(297/306). 제품 회귀 아님. 임시로 주 작업 공간의 `validation/reports/`(2.3 MB)를 통합 worktree에 복사해 진행. 후속: 최소 증거 fixture를 커밋하거나 증거 부재 시 사유 있는 skip으로 바꾸기(0건 통과 위장 금지) — Sol 소유, 계획 게이트 불요(검증 환경 수리).
- **워치봇 persistence byte-chain 검증의 저장당 비용(2026-09-21, W-R04-b Astra 권고, Claude):** chain 360 저장 1회 131.5ms(비최적화 빌드, W-R04 tail 검증 11.9ms·구 full replay 1,609.8ms 대비). 파일 총 221 KB를 저장 전후 두 번 읽는 근사 처리량 ≈3.4 MB/s로, SHA 처리량(≈1.4 GB/s)과 차이가 커서 byte 해시 필연 비용이 아니라 레코드별 파싱·canonical 재직렬화·clone·저장 전후 재open(`persistence.rs:130/201/1429`)이 지배적일 가능성. 일반 상태 저장은 manager mutex 안 동기 실행(`cycle.rs:731`)이라 저장당 지연이 사용자 요청·다른 잡에 영향 가능. 후속: release 빌드·운영 저장 빈도 계측 뒤 중복 파싱/재직렬화 제거(체인 의미 불변). 소유 Sol, 비차단.
- **워치봇 persistence 복구(replay) 중 다음 저장 삽입 경합 테스트 부재(2026-09-21, W-R04-c Astra 권고, Claude):** 게시 실패→디스크 replay 복구 구간에 다음 저장을 직접 삽입하는 테스트가 없다(현 증거는 잠금 구조 분석+복구 완료 뒤 저장 테스트). 코드상 commit guard가 복구까지 유지돼 차단 결함은 아님. 후속: 복구 중간 gate를 둔 경합 회귀 1건 추가. 소유 Sol, 비차단.
- **N14-D 수동 Y 재시도의 LS throttle 분기 동적 증거(2026-09-21, W-D-g Astra 권고, Claude):** 연결 mock이 coordinator HTTP 503만 반환(`coordinate_retry.rs:640`). HTTP 200 envelope 안 broker `status=503` 사례와 요청 `max_physical_attempts==1` assertion을 추가하면 `ls_rest.rs:1235` throttle 차단까지 직접 검증 가능. 소스 분기는 확인됨(차단 아님). 소유 Sol, 비차단.
- **N14-E0 최대 조합 계측 테스트의 판정 빈틈(2026-09-21, W-E-c Astra 권고, Claude):** `marketdata/n14_e0_measure_test.go:547`이 `limitExceeded==0`일 때만 비정상 결과를 실패시켜 제한 결과와 `redis_error`가 섞이면 PASS 가능. `unexpectedResults!=0`을 제한 발생과 독립적으로 실패시키도록 보완. 이번 표본은 전부 ok. **정책 초기값(200종목·1,560봉·64MiB·5s·동시성 2)은 미채택 유지(503 유지)** — 응답 여유 6.03%(60.14/64 MiB), 동시 최대 요청 2·Rust 포함 전체 경로 지연·메모리 미측정. 채택 전 그 계측이 필요. 소유 Sol, 비차단.
- **`validate-all.sh --full`이 clean worktree에서 완주하지 못함(2026-09-21, 통합 1차-b/c 실측, Claude):** gitignored 검증 증거(`backtester/validation/reports/`), gateway `u11-raw` fixture, worktree 내부 Python 경로 하드코딩(backtester), context-full·agents-full 의존성(`.venv-tests`) 때문에 통합 worktree에서 4스위트가 환경 사유로 실패. 통합 full은 주 작업 공간 detached checkout으로 우회(1차-d). 후속: full이 필요로 하는 gitignored 입력 목록을 `docs/verification-guide.md`에 명시하고, 가능하면 최소 fixture 커밋 또는 `MTD_TEST_ROOT`류 경로 매개변수화로 worktree 실행 가능하게. 소유 Sol, 비차단.
- **N160a 4TZ matrix가 기존 exact-cache-key 결함으로 실패(2026-09-21, W-N7S9 2단계 실측, Claude):** w-d 최종 38362763(기준 HEAD)에서도 동일 실패를 재현했으므로 W-N7S9 2단계 변경과 무관한 기존 결함. W-R03가 N160a 테스트 키 드리프트를 수리했다고 기록됐으나(9/21) 4TZ matrix 경로에서는 잔존. 후속: 실패 테스트명·exact-cache-key 기대값을 고정 커밋에서 대조해 드리프트/제품 결함 분류 뒤 수리. 소유 Sol, 비차단(최종 통합 full에서 (a)로 분류 예정).
- **N7S9 재시작 복구의 별도 프로세스 재현(2026-09-21, W-N7S9-2f Astra 권고, Claude 강등):** `coordinate_retry.rs:1843`의 재시작 반례는 같은 프로세스에서 서버 task를 중단하고 `EngineState`·`CandleIngestionService`를 재생성한다. journal 재독·revision 복원·다음 dispatch 완료(CSV·proof·queue)는 실제로 거치므로 디스크 왕복은 증명되지만, ledger owner와 전역 상태는 유지된다. 후속: 별도 OS 프로세스 재기동 뒤 동일 retry ID·revision의 최종 완료를 확인하는 통합 검사. 소유 Sol, 비차단.
- **원인 조사**: 2026-09-15 10:39 호스트 재부팅 뒤 컨테이너 일괄 재시작에서 `api-gateway`만 compose 중첩 바인드 6개를 잃은 경위(docker 데몬 로그·journal·재시작 순서). 코어엔진·피드는 정상이었다. 조치 전 증거는 `/tmp/ops-gw-recreate-20260920/report.md`와 review-notes 9/20.
- **검증 강화**: `scripts/deploy-compose.sh --verify`와 healthcheck에 컨테이너 안 `/proc/1/mountinfo`의 선언 마운트 대조와 `market-ledger.json`·`nxt-cutover.json` 가시성 검사를 추가한다(런북 배포 게이트 항목으로).
- **소유자 정리**: docker가 root로 만든 `data/shared/last-known-quotes`는 N14-B(W-B) 배포 시 피드 writer UID로 맞춘다.
- **NXT 쓰기 없는 검증 실행 권한**: 운영 data root 읽기 권한이 없는 실행자는 런북 절차를 완주하지 못한다. 실행자 권한 또는 검증 스크립트의 최소 읽기 경로를 정한다.

## 2026-09-13 여섯 번째 묶음 전체 검증 — Codx (이전 진행 상태보다 우선)

U7 미국 관심종목 시세와 가격 표시 최종22경로를 통합했다. 전체 검사 exit0, 내부 전체 strict·Rust1036/기존제외2·프런트632 PASS이며 검사 전후 소스·입력은 불변이다. Gemini의 실제12장 검수에서 발견한 가격 잘림은 수리 뒤 E2E2건과 새4장 실제 열람으로 회수했다. 정본 배포·NXT는 이어 수행한다.

직전 제품4424fb3c는 정본 배포/verify,13이미지·컨테이너, 실제 N18 bundle 및 NXT 같은C20260905 재결속까지 완료했다. 첫10분 EOF42·그 밖 오류0, 동일CID/restart0/OOMfalse·57/57 회복이며 N9 오류0 기준은 미달이다. 최초접속2000ms와9/13·9/14 07:55 예약 관측은 유지한다.

원16개 중 N4 현재 발주 범위·N16-A0 진단·N7-§9-O 관측 공개 계약3개를 원검수·소스·실행 증거로 종결했다. N4 E2 미입증/E5 계좌 적용 미확인은 정본이 허용한 조사 종료이며 E3/E4는 증거 확보 후 별도 발주다. 부모의 full-capture와 운영 coverage 완료로 확대하지 않는다.

N13 stage3(U1/U3/U8/U12), M2 도구/이관 준비, C1 실제 입력·복구·송신 경로는 격리 Astra 구현 중이다. 화면·단순검증은 Gemini로 위임하며 지수 관측 의미 선택·N18 시험 조건·M1 보호tmp5 처분은 사용자 결정 대기다. 원16개 전체 완료가 아니다.

## 2026-09-13 다섯 번째 묶음 전체 검증 — Codx (이전 진행 상태보다 우선)

U9 FRONT·N15 B1 R1·N17 Rust R1의 최종41경로를 통합했다. canonical `validate-all.sh --full` exit0, 내부 전체 strict 포함, Rust1036/기존제외2·프런트627 PASS와 입력/소스 불변을 확인했다. B1 시계 역행 및 N17 기존 retry기한 연장 반례는 원실패 보존 후 수리·실제 재검증을 마쳤다. 실제 Docker·NXT는 이어 수행하며 현재 운영은353e7b20이다. U9 stage4a 및 N15 B 전체 활성화는 미완이다.

353e7b20의 네 번째 배포는 최초 feed unhealthy exit1 뒤 같은 컨테이너 자력 회복을 확인하고 쓰기 없는 verify를 재개해13이미지/컨테이너 일치·NXT 같은C20260905 재결속을 완료했다. 첫10분 socket193(I/O64/read15/EOF114), restart0/OOMfalse·57/57 회복이며 N9 오류0 기준은 실패다. 2000ms 설정·아침07:55 관측 예약은 유지한다.

U7은 격리 후보에서 국소65·4TZ·타입/lint·E2E6 PASS이고 Gemini 실제화면12장 검수 중이다. M2 sixCLI/newwriter 및 C1 실제 호환 후보는 별도 Astra 구현 중이다. 지수 최초 체결 관측 원천 공백은 사용자 의미 결정 대기이며 C1 독립 경로는 계속한다. N18 실주문 조건 미정과 M1 보호tmp5개 처분 대기는 유지한다. 원16개 전체 완료가 아니다.

## 2026-09-13 네 번째 묶음 통합 검증 — Codx (이전 진행 상태보다 우선)

M2 reader-first36·N17 Go8·구조1·E5 검사기1을 통합하고 독립 검수와 필수 검사를 마쳤다. 최초 architecture271 PASS/1 FAIL은 원 exit1로 보존했고 정확한 테스트 경로 예외 수리의8 PASS/독립3 PASS로 회수했다. 나머지 정본 전체 구간은 exit0, 소스·입력 전후 불변이다. strict11대상, Rust1015/기존제외2, 프런트608, Go5모듈·타입3종·P0 실제기동·Clippy 신규0을 확인했다. 실제 배포와 NXT 같은C 재결속·N9 2000ms 첫10분 관측은 다음 단계다. 현재 운영 제품은3d863803이다.

C1 준비의 요구량 누락 수리는25파일/국소35·독립3 PASS로 인수했고 실제 호환rollback 후보 제작은 남는다. U9 source11은100개 국소검사 및 실제화면 불변20+새6 PASS 뒤 독립 검수 중이다. N15 B1 API는75+기존17 PASS였으나 독립6 PASS/1 FAIL에서 대기 중 시계 역행을 승인하는 결함이 발견되어 수리 전 통합하지 않는다. N17 Rust는 별도 인수사본에서 실제반환→Go→FE 수리 중이며, M2 도구는 reader-first 실제배포 뒤 착수한다.

원16개 전체 완료가 아니다. N18 감독 실주문 조건 미정, M1 tmp5개 처분 미응답,9/13·9/14 07:55 관측은 미완 상태를 유지한다. 각 원실패·수리·검수와 재사용 근거는 ignored 작업 기록과 검증된 tar 아카이브에 보존한다.

## 2026-09-13 후속 검수·규칙 정정 — Codx (이전 상태보다 우선)

제품3d863803의 실제 배포·13이미지/컨테이너·N18 정책/증거 bundle·NXT C20260905 재결속은 완료했다. 문서 HEAD d6f045a0이며 새 제품은 아직 통합하지 않았다. 첫10분 관측은 EOF42, 그 밖의 연결거부/시간초과/10003/storm0이고 57/57 연결을 유지했으나 N9 오류0 기준은 실패다. 다음 제품 배포용 접속 간격2000ms를 `.env`에 준비했고 현재 프로세스는1000ms다. 07:55 관측은 미래 대기다.

M2 caller 원 후보의 독립 검수는4PASS/2FAIL이다. 실제 WAL 파일과 descriptor 좌표 불일치, symlink 경로 거부 전 폴더 생성이 확인되어 원본을 보존하고 수리 중이다. 수리 직접검사312PASS 뒤 실제 main 기동에서 completion 이관의 추가 쓰기가 발견되어 아직 완료로 세지 않는다. C1 비연결 준비24파일의 작성자120PASS를 인수했으나 독립 표본3PASS/1FAIL에서 지표 요구량 누락의1봉 축소가 재현되었다. 수리·재검수 전에는 두 후보를 통합하지 않는다.

N17 Go 절대기한 캐시 단위를 별도 d6f045a0 사본에서 Astra가 구현하며 Rust는 M2 최종 소스를 기다린다. N13 U9는 격리 사본을 보존하고 M2 수리 뒤 재개한다. N15 B1 초안 검토 완료; 정본 §2가 명시한 PROJECT_RULES 두 미국 데스크 문단만 정정했고 규칙 SHA는8d87f64013ae223239b86376d6792842883a8f5948606aefbdc7056d58bd7feb다. 응답 조합·override 명세와 M2 공유 소스 인수 후 실행서를 발행한다. 화면 정책을 먼저 활성화하지 않는다.

원16개 전체 완료가 아니다. N18 감독 실주문 조건은 사용자 답변 미정, M1 격리tmp5 처분은 미응답이며 그대로 보존한다. 원 실패·검수·수리·배포 근거는 각 작업 기록과 검증된 tar 아카이브에 남겼다.

# MyTradingDesk 살아있는 작업 원장

## 2026-09-13 세 번째 배포·새 관측 — Codx (아래 과거 상태보다 우선)

- **제품3d863803 실제배포 완료:** 정본 --check/기본/--verify 모두exit0. 13이미지/13컨테이너revision·12health·정본설정/N18정책3·증거bundle6파일 일치. C20260905 유지 실제NXT write/새양ready/쓰기없는검증exit0. 0a 실제 연결이 운영에 포함됐으나 창 전체complete 증명은 후속이다.
- **N9 후속:** 새feed01:45:46~01:55:46 KST 첫10분 EOF42, 연결거부/I/O/read timeout/10003/storm0. 같은CID/restart0/OOMfalse로57/57회복했으나오류0기준미달. 정본§10에따라 다음제품배포용 .env 최초접속간격만1000→2000ms, 나머지bytes/mode/owner불변·env검사0. 현재실행값1000과다음적용값2000을구분하며 새로운10분/07:55검증은미완.
- **병행 작업:** M2 caller36파일·집중검사 동결350증거SHA 인수, 독립검수중. N13U9 실행서·source21 사본인수후Astra구현시작. C1 준비 최종검사중. N15B1/N17절대캐시 실행초안검토는각기존계약범위에서진행했으며 실제제품구현/활성화는아직이다. N18 실주문조건미정/M1tmp처분대기는유지한다.

## 2026-09-13 세 번째 제품 묶음 검증 — Codx (아래 과거 상태보다 우선)

- **N16-0a/N9 통합:** 검수된0a 실제 연결87경로·구조문서1개와 N9 수리5개, fetch Response 테스트 수리3개를 통합했다. full의 통과 단계와 불변 입력을 인수했고 원 exit1/프런트55FAIL을 보존한 뒤 최종607PASS/타입0 및 N9 관련architecture21PASS/coordinator전체0으로 회수했다. 실제 배포·NXT·새 피드 첫10분은 다음 단계이며 현재 운영 제품은7f631ad1이다. 0a는 unknown 증거 운반 연결이며 source complete 인증 완료가 아니다.
- **M2/C1/U9:** M2 foundation 독립 검수 PASS, 실제 caller 연결과4TZ는 격리 구현 중이다. C1은 고정 inventory·REQ·영속화·실제 graph/용량의 준비 단위를 구현하며 생산 활성화는 후속이다. N13 U9 날짜/저장일/RS frontend 실행 초안은 독립 검토 차단0으로 인수했고 구현·UI·4a는 미완이다. N18 시험 조건 미정, M1 tmp5개 처분 대기 및 예약된07:55 관측은 그대로다.

## 2026-09-13 배포·후속 인수 — Codx (아래 과거 상태보다 우선)

- **제품 배포 완료:** 7f631ad1의 정본 기본 배포·`--check`·`--verify` exit0. 13이미지/13컨테이너 동일 revision, 12개 healthcheck 정상(archiver는 healthcheck 없음), Rust/Go readiness200. 승인 NXT C=20260905를 유지한 실제 cutover write 및 쓰기 없는 재검증 exit0. N18 정책 SHA·세 DataRoot·0700 증거 경로·내부 secret의 읽기 전용 마운트와 읽기 가능 여부를 확인했다. 비밀 원문과 실주문 경로는 조회·실행하지 않았다.
- **N9 미완:** 새 피드 기동9/13 00:19:17~00:29:17 KST 첫10분에 socket 오류74건(연결거부12/I/O timeout22/read timeout8/EOF32), rate-limit10003·storm0. 동일 프로세스/restart0/OOMfalse로57/57 회복했으나 오류0 기준은 실패다. 9/13·9/14 07:54:50~08:00:10 예약 관측은 대기한다.
- **N16-0a 실제 연결:** freeze5 생산 연결의 교체 재읽기/최종 세대 확인·US hash domain·outer JSON 문법 결함3군을 수리했고 독립 재검수 PASS. 4TZ 집중검사와 실제 브라우저6개 PASS, 외부/브로커/주문 송신0. 새87경로 통합·전체검사·배포는 다음 제품 묶음이며 현재7f 배포에 포함됐다고 세지 않는다.
- **M2/C1:** M2 foundation21파일과 원출력·합성5320파일 SHA 인수 완료, 별도 의미 검수와 실제 reader-first 호출자 연결은 진행 중이다. C1 divergence/bars_since 기술 판정 자료를 인수하며 제품 요구조건 registry·영속화·롤백은 미완이다. N18 감독 실주문 조건은 사용자 답변 ‘미정’, M1 격리tmp5개 처분은 답변 대기를 유지한다.

## 2026-09-12 재개 — Codx (아래 과거 상태보다 우선)

- **기준 인수:** HEAD20dbc926와 검수·통합된U11/N18/0a363파일 SHA는 중단 전과 같다. 이후 수정된 broker 문서5개는 별도 작업본으로 보존하고 이번 staging에 섞지 않는다. C0는 저장 좌표 결속·완료본 재개 문제2군을 수리하고 독립 재검수8개 PASS 뒤5파일을 통합했다. 정확 cfg(test) 예외와 검사기 음성 경계 수리1파일을 더해 제품·준비·검사369파일에 P0 검사 입력과 TS 설정 수리를 추가한371파일의 통합 검증을 마쳤고 실제 배포를 진행한다. 원 full exit1은 유지하며 소스가 같은 통과 결과와 국소수리·잔여 실제 실행을 결합했다. 문서 전용 HEAD8210a073 이동 뒤에도369파일의 source/index SHA 불변을 확인했다.
- **M1 운영 관측:** 9/10 예약 창248표본/오류0·동일revision/restart0/OOMfalse/ready를 확인해 결과 인수를 마쳤다. 최대RSS2.146GiB·마지막1.577GiB이며 운영 대조군이 없어 설정의 개선율은 미확정이다. 원장 비용은M2, 기존tmp5개 최종처분은 답변 대기로 남는다.
- **M2 구 reader 실행물:** 고정20dbc926 구 타입·listing 함수를 사용하는 실제 binary/immutable OCI image를 확보했다. 합성 집중12개·격리컨테이너3개와 root 전field 표본3개가 통과했고 구source8/추출9/의존22 SHA를 대조했다. 원본·이미지·증거115파일을 오프라인 보존했다. 실제 최신 exporter/G1·reader-first 제품·이관은 후속이다.

## 2026-09-09 정본 실행 — Codx (아래 과거 상태보다 우선)

- **N16-A0 / N15-A1 / N7-§9-O / N4 ETF E0·E1:** 구현·집중 검사·독립 Astra 검수 PASS. N7 검수의 조회 실패 뒤 완료 표시 잔존과 상세 오류 enum 누락 수리도 인수했다. 커밋 직전 전체 검사 및 별도 strict 시간대 검사 PASS. 20dbc926 Docker 교체·13image/13container revision·양 NXT ready/같은 C cutover 완료. 최초 feed health 대기 실패는 자력 회복 후 같은 wait를 재개해 통과했다. A0는 진단 사실이며 무손실·N17 authority 완료가 아니다. N15 B/C/E/F와 N16 0a 이후 실행 인수, N7 L(M2 선행)/R/H는 남는다.
- **N4 E2/E5:** 원본 응답3개와 공개 원문11개·수수료 연구20행을 대조했다. ETF 세금 계산 근거는 미입증, 모든 수수료 행의 실제 계좌 적용은 미확인이다. 제품 요율·계약 변경0. E3/E4는 계속 보류한다.
- **N14-A archiver / N14-H:** archiver 누락 이미지를 actual HEAD의 고정 COPY 입력으로 발행하고 정본 Compose의 해당 서비스를 교체했다. 내부 코드 SHA·격리 테스트·mount·readiness·실제 NXT verify-only 통과, 같은 C 유지. 당시 전역 이미지 검사는 기존 backtester-ui revision 차이로 exit1이며 부분 게이트로 따로 기록했다. H는 N10 r3 이견0·정본·원문/소스 재현으로 종결·N10에 인계한다. N10의 production 착수4게이트는 미완이다.
- **N18-A0:** 정본 실행 입력의69파일 구현 뒤 독립 검수가 찾은 HALT 후 전송·손상 증거의 가용 복구·Host 결속 누락3건을 수리했다. 원 반례와 만료/소유 요청/재기동 추가 경계의 독립 재검수 PASS,69개 source SHA 일치로 primary에 통합했다. 전체 검사·실제 Docker/DataRoot·배포는 최종 묶음 단계다. **9/14 감독 실주문 종목·증권사·거래소·수량은 사용자 답변 ‘미정’**이며 §12.4/A0′ 실제 시험은 미완이다. KIS 감독 정정·취소의 원주문 venue 증명 미확인 분기는 닫힌 상태를 유지한다. A1~F 초안은 구현 대상에서 제외한다.
- **N13-U11 / M2:** U11은 정본 보완+r1/r2로 독립 구현 가능하며 N2 전략 엔진·M2 전체 완료 대기가 아니다. 원문 fixture 인수·격리 구현·실제 E2E8개 PASS 뒤 독립 반례5건을 수리했다. 네 시간대100개 focused·새 candidate 화면 E2E8개·독립 재검수12개 PASS 후30파일을 primary에 통합했다. 전체 검사·배포는 최종 통합 후 수행한다. N18과 U11의69/30파일은 겹침 없이 검수본으로 통합했다. M2는 r3 D1닫힘/r4 이견0에서 채택한 32개 수치를 같은 값으로 동결·대조했으므로 ‘수치 미정’으로 전부 막지 않는다. 공유 calendar snapshot/raw reader는 U11이 먼저 소유하고 M2가 최종 SHA를 인수한다. 이후 reader-first 배포→도구6명령→24반례/5격리gate→이관→WRITE=new 순서를 유지한다.
- **N16-0a / C0 / C1:** 0a의 exact numeric·identity·trusted expiry·no_trade 상충·미래필드/필수타입 및 추가 nullable/숫자 동등성 반례를 수리해264파일을 동결했다. 259golden×3언어×4TZ 및 독립 재검수 PASS로264파일을 통합했다. production 연결은 기존 schema를 유지하는 별도 실행서 v2로 Astra가 격리 구현 중이다. 원 준비 adapter34개 중 바뀐9개와 현행 C0 수리 소스를 인수했다. C0는 구 cursor·finished 반례4건 수리와4TZ84 PASS 뒤 독립 검수에서 minute key의 일봉 isolation을 분봉 완료로 오인하는 추가 경계를 재현했다. 검수 반례를 동결한 뒤 실제 저장 좌표·완료본 재개를 수리하여4TZ116개와 독립8개 PASS로 통합했다. C1 Gemini 목록은 source SHA·alias 집합 불일치로 기각했다. 새 원문 대조로 builder67 arms/68 labels·alias38·합집합106·DSL103과 합성158/경계12 측정을 인수했으나 제품 요구조건 registry와 활성화 게이트는 미완이다.
- **N1 / N7 운영:** 첫100 재수집은 completed93/failed7이며 receipt100/raw101 hash는 일치한다. 구 mutable proof라 CSV/WAL/시리즈 날짜의 완전성을 인증하지 않는다. B3 기존 도구의 calendar v2 거부·venue 충돌을 재현했으며 원 결손117좌표의 유계 관측은 complete107/retry9/원장 창 밖 부재1이었다. 읽는 동안 path교체가 있어 읽은 바이트 SHA의 관측으로만 인수했고 현재 calendar proof 직접일치0/116을 오염·116개 재수집 필요로 확대하지 않는다. N7 미장 D/W/M/Y 말행 census는 완료했으나 실백필·AAPL coverage·live 동등성은 미완이다. 조회가 새 적재를 등록할 수 있어 읽기 관측을 무분별한 chart GET로 대체하지 않는다.
- **M1 / N9:** 불완전·열린 handle 없는 고아 tmp5개 628,536,538B를 같은 파일시스템의 `data/archive/m1-orphan-tmp-quarantine-20260909T042218Z/`로 격리하고 inode/SHA/fsync를 기록했다. 삭제0, 사용자 최종 처분 답변 대기. M1의9/10 운영 관측248표본/수집 오류0을 인수했다. 같은 코어에서 restart0/OOMfalse·양 readiness를 유지했고 RSS최대2.146GiB/마지막1.577GiB였다. 동일 부하 대조군이 없어 운영 개선율은 확정하지 않는다. N9의 9/9 16:03:15 기동 첫10분 socket error106건(연결거부9/I/O timeout48/read timeout27/EOF22), rate-limit10003·전체storm0. 새 프로세스는 16:13경57/57로 자력 회복했고 운영값/재기동 추가 변경0이다. 오류0 기준은 미달이므로 초기4초 방화벽 identity 갱신과 이후 timeout/EOF 원인을 구별한 근거 및 다음 기동 개선·관측이 남는다. 기존 health만 읽는9/13·9/14 07:54:50~08:00:10 KST 관측 timer를 등록했고 고유 소켓ID 등8경계를 검수했다. 미래 관측은 미실행이며 재부팅 시 transient timer 재등록이 필요하다.

원래 todo 작업서는16개다. 파생 실행서/검수서를 새 작업서로 재계상하지 않는다. 원출력·원문·소스 manifest는 gitignored `docs/jobs/archive/todo-execution-20260909/`에 보존하고, 진행 중 실행 현황은 `docs/jobs/todo/execution-status-20260909.md`에 기록한다.

## 2026-09-09 인계 판정 — Codx (아래 과거 상태보다 우선)

- **M1-B 메모리 설정 — 배포 완료, 운영 효과 측정 대기:** 인계된 Compose 삭제를 원래 커밋의 `MALLOC_ARENA_MAX=2`로 복원했다. 동일 이미지의 격리 warm 기동 6회와 32MB 원장·미완료 WAL 1건 기동 4회에서 설정의 지연 악화 근거는 없었다. 이전 운영 기동의 약 6분 지연은 listener 전 WAL 복구이며, listener 뒤 체크포인트 스캔 생략과 공존한다. 원장 존재만으로 빠른 기동을 보장한다는 해석은 철회한다. 기존 이미지를 유지한 core-only 배포 후 약411초에 readiness를 회복했고 restart0/OOM false, 실제 NXT gate exit0을 확인했다. 전체 이미지 동일HEAD 검사는 기존 이미지 revision 차이로 exit1이며 서비스별 대체 검증 결과를 배포 보고서에 남겼다. 9월10일 KST04:55~09:05의 읽기 전용 RSS 관측을 system timer 하나로 예약했다(최대251표본/4MiB, 로그아웃 무관). **82.5% 감소는 격리 실험 결과이며 운영 개선은 아직 미측정**이다. 원장 전체 재작성 비용과 증분 저장 전환은 별도 후속이다.
- **N15 미장 데스크 — 정본화 완료, 구현 대기:** r9/r10에서 낡은 실행 문장을 본문 교체하고 이견0으로 정본v12를 발행했다. 세션 탭 폐지·전 세션 분봉·서버 활성 세션의 당일 표시·UTC 날짜 라벨이 현행 범위다. 과거 세션 D/W/M/Y 합성/저장 계획은 폐기 상태다. 19:59 원문 행은 보존하고 귀속 미정으로 표시한다. N16-0은 증거/공통 DTO를, N15는 표시를 소유한다. **A1 날짜 라벨은 독립 착수 가능**하며 N15 전체나 N16 전체 완료 대기로 묶지 않는다.
- **N16 수신·캐시 — 상위 정본화 완료, 단계별 구현 대기:** 중단된 소켓 조사11개를 회수하고 r2~r5 이견0으로 상위 정본v6을 확정했다. 증거 등급·관측창·공통 응답 규약·구 저장본 이관·분봉 캐시64MiB·재시도/변경분 조회 상한을 고정했다. 등록 송신/연결/ACK, 해당 채널 실수신, 저장 수락, 창 전체 완전성은 각각 다른 사실이다. **A0 송신·실수신·첫 봉 저장 시각의 진단 기록만 독립 정본화 완료, 구현 대기.** 기존 complete/보정/OHLCV·재접속 동작은 바꾸지 않는다. 0a/C0/A1/C1/D1/D2는 실제 파일·검증 입력·기준 SHA를 갖춘 별도 발주 준비가 남았다. 상위 정본을 전체 구현 착수 승인으로 쓰지 않는다.
- **워치봇 정책 — 결정 완료, 구현 대기:** 가동 시점과 종목의 유효 trade 수신 시작 중 늦은 시각부터 계산한다. 그 이전은 before_capture이며 REST로 보충하지 않는다. 일반 지표는 기존 관측 입력 기준을 유지하며 legacy partial/수신 무손실 미확인만으로 일괄 차단하지 않는다. 첫 부분 분·중간 재접속 결손을 숨기지 않고 필요 봉수·세션 시가/범위 증거가 없는 **개별 판단**은 unavailable이다. 이를 Null/false로 바꿔 부정 연산에서 매수 신호로 되살리지 않는다. 보유 포지션 보호는 별도 기존 계약을 유지한다. 이 정책은 N15 당일 표시의 **세션 개시부터** 증명 요구를 완화하지 않는다.
- **부분 배포 검사 도구 — 대기:** 현 `deploy-compose.sh --verify`는 전13이미지의 동일HEAD를 강제해 실제 부분배포·기존 이미지 유지와 충돌한다. 이번 M1은 실패를 명시하고 서비스별 immutable image·정본 config/env·양 readiness·실제 NXT gate를 대체검증으로 고정했다. 후속은 scoped immutable-image 검사 지원이며, 라벨 위조나 불필요 전량 교체로 맞추지 않는다.
- **NXT archiver 이미지 발행 누락 — 대기:** `f014b63c`의 `scripts/nxt_calendar.py`는 호스트 cutover뿐 아니라 archiver 이미지에도 COPY된다. 운영 이미지에는 구 버전이 남았다. 현재 projection234행은 모두 rule_projected의 정상 basis이고 양 reader ready여서 현 달력 장애로 단정하지 않는다. 다음 archiver 발행에서 새 모듈을 인수하고 projection/reader를 대조한다. web-gateway의 공용 CSS 차이는 입구 화면이 쓰지 않는 클래스 추가로 확인해 같은 기능 미배포 결함으로 세지 않았다.

인계 실측·배포·검토 원문은 gitignored `docs/jobs/archive/handoff-20260909/`, `m1b-20260909/`, `n15-rebuttal-20260908/`, `n16-rebuttal-20260909/`에 보존한다. 인계 당시 todo18파일은 계획/작업지시13개와 완료/착수보고5개이며 미착수18건이 아니다. 코어 배포 revision부터 HEAD까지4커밋이라는 수 역시 제품 미배포4건이 아니다. 서비스별 Dockerfile COPY 입력과 실제 image revision으로 판정했다.

## 2026-09-09 정본화 인계 — Claude (jobs 상태 감사 후속)

`docs/jobs/archive/jobs-status-20260909/` 의 읽기 감사를 받아 **정본화가 덜 된 것**을 정리했다. 사용자가 고른 범위는 **시스템 핵심 3건 + 당일 봉 심화·ETF 과세 2건**이다.

- **살아 있는 계획서 8건을 현행 HEAD 로 재기준화했다.** N1·N2·N7·N9 는 기준이 `88891fe3` 였고 그 사이 55 커밋·211 파일이 바뀌었다. 각 계획서 머리에 실측 delta 와 **소유가 옮겨간 항목 표**를 박았다. 이제 어느 문서도 "제목이 정본이니 그대로 발주"가 되지 않는다.
- **todo 에 섞여 있던 완료·이력 문서 8건을 회수**해 `archive/jobs-closed-20260909/`(INDEX 포함)로 옮겼다. 회수 전에 각 문서의 살아 있는 후속을 소유 문서에 연결했다. todo 는 계획·지시서만 남는다.
- **새로 정본화하는 5묶음**: 원장 증분 저장(**M2**) · 전략 봉 지정(**N10** 정본화) · 적재 관측 공개 계약(**N7-§9**) · 당일 봉 권위 심화(**N17**) · ETF 과세 확대(**N4-ETF**).
- **N13 U12·U8 매입금액 분모 문구를 사용자 결정에 맞췄다.** 새 결정이 아니라 옛 문장 정리다 — 전 증권사 `평균매입단가 × 수량` 한 식, 증권사 원본은 `broker_purchase_amount` 참고 보존. 현행 코드는 아직 원본으로 덮어쓰며 `broker_purchase_amount` 는 저장소 검색 0건이다.

### 이번 범위에서 뺀 것 — 소유자 없는 위험으로 등록한다

- **KRX 저녁 거래 2026-09-14 시행 — 주문 경로 노출, high · 소유자 미정.** 9/14(월) 16:00 부터 시간외단일가가 폐지되고 16:00~20:00 접속매매로 바뀐다(언론 원문 3건 이상 대조 완료, `archive/ls-tr-change-20260912/claude-verdict.md`). 우리 코드 `core-engine-rust/src/session.rs` 는 KRX 장후를 **`ord_dvsn=07`(시간외단일가) 로 고정**한다 — 그날부터 **없어지는 주문구분을 계속 보낸다.** 한투·키움·토스 모두 신설 주문구분 코드를 공개하지 않았으므로(`archive/krx-aftermarket-broker-apis-20260908/`) **코드값 추측은 금지**이고, 가능한 방어는 **9/14 이전에 그 경로의 전송을 차단**하는 것뿐이다. ETF·ETN 은 애프터마켓에서 제외되므로 종목 유형별 세션 분기도 새로 필요하다. **정본 없음 — 사용자 결정 대기.**
- **LS 국내주식 TR 필드 추가 2026-09-12 12:00 — medium · 소유자 미정.** 파서는 JSON 키 기반이라 깨지지 않는다고 이미 판정했다. 남은 것은 ETF TR 의 신규 입력 `exchgubun` **기본값 동작을 9/12 이후 실응답으로 확인**하고 로컬 명세를 갱신하는 일이다. **정본 없음.**
- **KRX·미장 과거 거래시간 경계 원문과 backfill — 소유자 미정.** N1 에서 분리했다. 휴장 목록 확보(N14-A 완료)와 **경계 이력 확보는 다른 일**이다.
- **레딧 수집기 날짜창 결함 · 커뮤니티 소스 확장** — 사용자가 이번 정본화 범위에서 제외했다. `context-service` 의 `us_reddit.py` 는 조회한 글을 **날짜창 없이 그대로 출력**하고, 쌍둥이 `TradingAgents/dataflows/reddit.py` 에만 창 필터가 있다는 비대칭은 그대로 남는다.

## 2026-09-09 정본화 2차 인계 — Claude (반박 라운드 결과)

`docs/jobs/archive/jobs-status-20260909/` 감사에서 「정본화가 덜 됐다」고 나온 것을 닫았다. **모든 정본은 해당 반박 원문과 함께 정본**이며 원문은 `docs/jobs/archive/<이름>-rebuttal-20260909/` 에 있다. **정본 발행은 상위 계획의 이견 해소이지 구현 완료·배포 승인이 아니다.**

### 새 정본 (착수 게이트는 각 문서 머리에)

| 정본 | 라운드 | 요점 |
|---|---|---|
| **N18 §3 A0 — KRX 저녁 거래 긴급 차단** | r1~r3 | 🔴 **마감 2026-09-14 16:00.** 사용자 결정으로 **전면 거부**(NXT 자동 우회 제거) + **감독 시험 창**(1 건·60 초·사전 승인 wire digest·원문 증거). **A0 만으로 9/14 을 넘길 수 있고 A1~F 를 기다리지 않는다.** **§4~§8 은 아직 초안** |
| **N10 — 전략의 봉 지정** | r1~r3 | **7 라운드 미수렴으로 떼어 놨던 계획.** 착수를 막던 선행 4 건이 **이미 구현 완료**된 사실이 계획서에 없어 멈춰 있었다. **합성 시점**(A 확정과 실행 확정 분리, B 가 A 가 읽는 state 를 쓰면 한 그룹) · **legacy 권위 = 서버 방식**(WASM 기각) · **상한은 계측 준비 단위로 분리** |
| **M2 — 원장 좌표별 분할 저장** | r1~r4 | 좌표별 JSON 분할 + 256 bucket immutable 인덱스. **실측**: 원장 629 MB · 좌표 56,792 · 날짜 946,775 · 좌표당 p50 3.3 KiB/max 2.05 MiB. CLI 6 명령의 **쓰기 범위와 「완료/미공개/공개 불명」 exit code** · readiness 표 · 24 개 반례 ID |
| **N17 — 당일 봉 권위 심화** | r1~r3 | 내구 authority 는 **캐시 Redis 밖 전용 rw mount**(현 FEED 는 `shared:ro` 뿐). commit 결과 **4 분류** — **오류가 났다고 안 써진 것이 아니다**(격리 Redis 실증). **chart-only J 는 철회**(현행 규칙과 충돌하는 낡은 요구) |
| **N7-§9-O — 적재 관측 공개 계약** | r1~r3 | **소유자 없던 고아.** 공개 status 가 `Failed` 를 `terminal` 에 넣어 **전부 실패한 코호트가 `complete:true`·처리율 100%**(실제 handler 로 재현). 범위를 관측 전용으로 좁히고 **§9-L/R/H** 로 잔여를 명명 |
| **N4-ETF — 과세 차단 게이트** | r1~r5 | **「확대」가 아니라 「차단」이다.** 현행 입력으로는 검증된 비과세 ETF 를 식별할 수 없으므로 **국장 ETF 의 component 기반 세후 계산을 전부 막는다.** **E4 계산 활성화 보류**, **E5 가 완료돼도 E0 를 우회하지 않는다** |

### 반박이 찾아낸 현행 결함 — 계획이 아니라 지금 문제다

1. **ETF 세후 수익률이 세금을 0 으로 치고 나올 수 있다.** 과세 정보가 없는 국장 ETF 에 **관측 수수료가 들어오면** `Contract.Resolve` 가 열려 세후 9.967% 를 낸다. 경로는 배선돼 있다(`portfolio_source.go:338` → `pricing.go:394`). **E5 나 N13-U3 가 열리는 순간 화면에 나온다.** → **N4-ETF E0** 소유.
2. **해외 차트 캐시 만료가 저장 때 다시 시작한다.** 조회 전 `now` 로 잰 TTL 을 저장 시점에 다시 더해, 조회가 2 초 걸리면 만료가 2 초 늦는다(`extra_ms=2000` 재현). Rust today cache 도 같다. → **N17 §1-A** 소유.
3. **원장 임시 파일 잔해가 계속 쌓인다.** 5 개·약 628 MB, **3 개가 9/9 에 생겼다**(아레나 설정 배포 이후). 조각은 **전량 직렬화가 중간에 끊긴 앞부분**이다. 정리 코드가 **rename 실패 경로에만** 있다. → **M2 §7** 소유.
4. **KRX 차단의 전송 우회 3 종** → **N18 A0** 소유. ① **LS 의 최종 경계는 `ls-coordinator`** — 15:59:59 허용분이 큐를 지나 16:00 에 나갈 수 있다 ② **토스 「해외」 어댑터가 국내 종목을 최종 POST 까지 전달**(`PDNO:"005930"` 재현) ③ **요청 시작 시각 재사용은 뚫린다** — OAuth·hashkey·큐 대기 사이에 16 시가 된다.
5. **주문이 리다이렉트로 두 번 나갈 수 있다.** `LC/egress.go:193` 의 client 에 `CheckRedirect` 가 없어, 논리 시도 1 회인데 **실제 주문 POST 가 2 회**였다(`deny_redirect=false → physical_order_posts=2`). → **N18 A0** 가 「주문 mutation 은 자동 redirect 를 따라가지 않는다」로 소유. **9/14 감독 시험에서 특히 위험하다.**

### 사용자 결정 (2026-09-09)

- **9/14 이후 국장 저녁 주문 전면 거부.** NXT 자동 우회는 선택지에서 제거.
- **9/14 당일 사용자가 직접 정규·애프터·NXT 에 실주문 시험** → **감독 하 해제 경로 필수.** **발주 전에 무엇을 어느 거래소로 얼마나 보낼지 사용자와 합의**한다.
- **저녁 시간대 워치봇·자동 전략의 주문은 없다**(차단의 체감 피해가 거의 없다).

### KRX 조사에서 새로 확인한 외부 사실

- **LS 전 서비스 중단 2026-09-12(토) 08:00~12:00**(공지 원문 직접 열람). 사유 = 「KRX 애프터마켓 개설 **및 NXT 제도 변경** 반영」 — **NXT 도 함께 바뀐다.** **그 시간대에 조회하지 않는다.**
- **LS 는 틀린 코드를 거부하지 않고 조용히 KRX 로 바꿔 처리한다** — **폐지된 주문구분을 보내면 오류가 아니라 엉뚱한 주문이 나갈 수 있다.**
- **`exchgubun` 미지정은 KRX** → ETF TR 에 입력이 생겨도 **기존 조회의 뜻은 안 바뀐다.**
- **`t1906` 에 NXT 예상체결·중간가 9 필드 추가** — **N13-U10 과 겹치므로 소유를 정해야 한다.**
- **애프터마켓이 공식 일봉의 O/H/L/C/V 에 어떻게 반영되는지는 미확인.** 다음 단서: **`rule.krx.co.kr` 「규정 제·개정예고」의 2026-08-28 자 코스닥시장 업무규정 시행세칙 개정 예고**(이전 조사들이 못 찾은 경로).
- **4 사 신설 주문구분 코드값은 전부 미공개**(한투·키움 게시판 실조회 결과 「미등록」이며 장애가 아님). **한투 게시판은 `?sort=createdDate,desc` 를 붙여야 정상 JSON 이 온다.** **토스는 게시판이 없으므로 명세 파일 버전을 본다.**

### 새 정본이 만든 후속 소유 (이름을 붙여 잃어버리지 않게 한다)

| 후속 | 소유 | 선행 |
|---|---|---|
| **N7-§9-L** 전 기대 좌표 증거 목록 | N7-§9-O 실행서 | **M2 의 logical coordinate reader** |
| **N7-§9-R** 수동 좌표 재시도 | 〃 | E-CTL `request_id` ↔ 캠페인 coordinate 대응 확정 |
| **N7-§9-H** 차트 persistence metadata | 〃 | N16-0 · N17 소유 경계 |
| **M2 / N10 계측 준비 단위** | 각 정본 | **상한 동결 전 구현·활성화 금지** |
| **N4-ETF E3/E4** | N4-ETF | **E2 가 「미입증」인 한 열지 않는다** |
| **N18 A1~F** | N18 | 사실 게이트 통과 후 별도 정본화 |

## 2026-09-09 추가 등록 — 미장 분봉 적재 (Claude 실측)

- **조회가 영구 적재 등록으로 이어져 의도된 상한을 우회한다** ⚠ **N16 에 반드시 반영할 것**
  (2026-10-22 BT-C3: 아래 `scope_minute_symbols`·`US_CANDLE_MINUTE_BACKFILL_ALL` 은 폐기됐다. 분봉 구성원은
  이제 수집 대상 실효 집합이고, 대상 밖 종목의 결손 승격은 C2 입구 판정이 거부한다 — 이 항목의 우회 경로는
  수집 대상 안에서만 열린다.)
  미장 분봉 적재는 `scope_minute_symbols`(`us_candle_store.rs:1481~1484`)가 **active 종목만** 남기고,
  전종목 스위치 `US_CANDLE_MINUTE_BACKFILL_ALL` 은 **기본 꺼짐**이다. 그 주석이 이유를 실측으로 적어 두었다 —
  전 종목 시드만 **약 385,000콜 = 118시간(4.9일) 게이트 독점**이고 "진짜 문제는 시드가 아니라 유지비",
  **"되돌릴 수 없는 상시 부담"**.
  그런데 **읽기 경로가 그 상한을 한 종목씩 우회한다**. 조회가 스토어를 못 맞추면 typed backfill request 를
  남기고(`ls_overseas_chart.rs:1541·1759`, 오류 메시지의 `backfill=equity_us:us:<SYM>:1m`) 적재기가 나중에 채운다.
  **실측**: 2026-09-09 미장 분봉 종목이 25 → 27 로 늘었고, 새로 생긴 `FLEX.csv`(06:43)·`NFLX.csv`(07:43)는
  그날 조회한 종목이다.
  **원인 제공은 Claude 다** — 2026-09-09 N15-D(502) 수리 배포 전에는 조회가 공급자까지 못 가서 이 일이 거의
  일어나지 않았다. 그 문을 열면서 위험이 현실이 됐다.
  **요구사항**: 조회로 채우는 것은 **한 번 쓰고 버리는 캐시**여야 하고 **영구 적재 등록이 되면 안 된다.**
  on-demand admission 과 영구 유니버스 편입을 코드에서 분리해야 한다.

- **미장 분봉 저장소에 거래일 구멍이 있다(종목별)**
  우리 달력이 `confirmed_open` 이라고 확정한 **2026-07-09 와 2026-07-21** 이 일부 종목에서 통째로 비어 있다.
  그때 이미 적재 중이던 13종목 중 **각각 4종목이 그 날을 갖고 있지 않다**(AAPL 은 두 날 다 없음, AMZN·AVGO 도).
  나머지 9종목은 정상이라 **전면 장애가 아니라 종목별 결손**이다.
  **원인(사용자 지적, 커밋 이력으로 확인)**: 그 무렵이 수리 기간이다 —
  7/9 무렵 `38feec58 1분봉 백필 얕음 근본수정`, 7/21 무렵 리팩토링 스윕 1~9.
  **문제는 결손 자체보다 그것을 시스템이 모른다는 것** — 적재 진행 기록의 `truncated` 는 현재 0건이고
  이 구멍은 어디에도 남아 있지 않다. 과거 결손을 탐지·보충하는 경로가 필요하다.
  (참고: 정상일 때 저장 품질은 좋다 — AAPL 하루 봉 수 중앙값 1,166 / 최대 1,278, 이론상 최대 약 1,281.)

## 2026-09-09 등록 — 장중 분봉·수신 증명·메모리 (N16 계획 진행 중)

- **소켓 완전성 표시가 언제나 거짓** — 등록 확인 응답에 종목키가 없어 수신 시작을 기록하는 유일 경로가 죽어 있다.
  Redis 롤업 300키 98,926봉 전수 `complete` 0건(Claude 당시 실측). 보존 명세 §12.1의 BMT/NBT/UBT 실험에서
  종목키 없는 ACK와 음성 대조군의 성공 응답을 확인했다. **12건 모두 틀린 키였다는 설명은 r2에서 철회**했다.
  ACK를 종목 수신 증명으로 쓰지 않으며 모든 TR의 새 실측으로 확대하지 않는다.
  → N16-A 로 편입.
- **워치봇·전략의 당일 분봉이 세션 앞부분을 조용히 잃는다** — 유일 원천이 소켓 롤업이고 REST 폴백이 없다
  (`series_fetch.rs:364~382`). 롤업이 비면 조용히 통과(`:613~615`), 결손 검사가 첫 관측 이후만 본다(`:617~623`).
  `session_start_complete` 가드는 저장소에 없다. **세션 앞부분 검사를 넣으면 미장 표본의 48.7%가 새로 차단**된다
  (r1 실측, 참고 표본이지 운영 중단률 아님). → N16-C 로 편입. 정책은 위 2026-09-09 인계 판정대로 결정 완료이며 구현 대기.
- **코어엔진 메모리 — 응답 원문을 디스크에 쓴 뒤 메모리에서 안 비운다** (2026-09-07 4.6GB OOM 의 원인 후보).
  `candle_ingestion.rs:188` 의 `raw_response: String` 을 `:3174~3176` 이 디스크에 쓰고 경로만 채운 뒤
  **문자열을 비우지 않는다.** `candle_provenance.rs:23·26` 의 task-local Vec 이 scope 내내 들고 있고
  `:83` 이 통째로 clone 한다. **피크 기여량은 미측정** — 새벽 미장 일봉 갱신 창에서 실측 필요.
  원문 `docs/jobs/archive/m1b-20260909/luna-report.md`.
- **소켓 22개가 연결 상태로 60분 이상 마지막 체결이 오래됨** — 이 이상은 **미확정**이다.
  Claude 의 "610종목 4시간 장애" 주장은 r1 에서 철회됐다(등록 건수를 종목 수로 오독, ETN 의 정상 KRX 마감을
  장애로 오독, 체결 전용 시계를 전체 수신 시계로 오독). → N16-B 로 편입, 목적은 전송 생존과 데이터 신선도의 분리.
- **미장 데스크의 보정 호출 경로 진단 오류(Claude)** — 데스크는 `/api/markets/overseas/candles` 를 쓰고
  `hasPartialCapture` 보정은 `/api/markets/realtime/minute-candles` 의 별도 경로다. A 만 고쳐도 데스크
  호출은 줄지 않는다. → N16-E 로 편입.
- **GPT 계열에 상태 감사를 시킬 때 "지금 이 시각 기준으로 명령을 실행해 확인하라" 를 지시서에 박을 것** —
  2026-09-09 테라 감사가 미배포 커밋을 40개(실제 5개), 당일 커밋을 "3주 전" 이라 보고했다. Claude 지시서 흠결.

이 문서는 완료 문서가 다시 실행 계획으로 섞이지 않게 하는 **유일한 추적 backlog 정본**이다.
구현 중 상세 작업서는 `docs/jobs/todo/`, 완료 원문은 오프라인 jobs 아카이브에 보존한다.
상태를 바꿀 때에는 구현 커밋·검증 근거와 함께 이 문서를 먼저 고친다.

2026-08-28 Codx가 todo 9개·done 36개·통합 archive 2개와 과거 대화 세션을 현행 코드에
재대조했다. post-U3와 구현 감사 companion은 각각의 2026-08-29 archive로 회수했고, 여섯
재개방 제품 항목까지 구현한 통합 계획도
`jobs-archive-20260829-remaining-work-final.tar.gz`
(SHA-256 `9019c1872d21f70359a12d825898006ca451abb0113e6c6beed70ec7275cda7b`)로 회수했다.
이어 R1/R2 수리 계획은 `0959c9a0` 구현·검증·배포 뒤
`jobs-archive-20260829-road-repair-followup-final.tar.gz`
(SHA-256 `a73a7b13c084ee88da02bf481e470402f13637b341c1c70f1b1094a4d49ca9e2`)로 회수했다.
소유권·실행 스코프 V1a/V1b도 `2abeda0c`·`0c673802`에서 구현·검증을 마치고 완료 원문을
`jobs-archive-20260829-ownership-mismatch-implementation.tar.gz`
(SHA-256 `abfe5e35582e24f32515e60cb3ac95085c648a00da82ad31aa23e44116da7e04`)로 회수했다. 후속 R1~R5도
2026-08-30 구현·검증을 끝내고 `jobs-archive-20260830-ownership-v1-followup.tar.gz`
(SHA-256 `9e120ebbfbdf775fb8969adddbad164821059a2016382c0125d9d34f36e7e9f5`)로 회수했다. 2026-08-31
R-A~R-F 감사 후속 D1~D9도 구현·전체 검증을 끝내고 원문을 오프라인
`docs/jobs/done/ownership-rarf-followup-workorder-20260831.md`로 회수했다. 이어 파생 E1~E3·E5도
구현·전체 검증·배포를 끝내고
`jobs-archive-20260831-ownership-d1d9-followup.tar.gz`
(SHA-256 `8da9a5903aca020820b87a934e5f96dc9c01adeb697c3c6df1e5a49290669a94`)로 회수했다.
종합 리팩토링 정본과 브로커 포털 대조 산출물은 Phase 5 종결 뒤
`docs/archive/jobs-archive-20260901-refactoring-master-plan.tar.gz`
(SHA-256 `a2e35892895adbc71cb8ba3e8fa78ead6b7575d8257c03fc3a04dd6c65275733`)로 회수했다.
2차 캠페인은 2026-09-02 P7에서 종결했다. 다만 3차 정본이 2차 산출물을 참조하므로 사용자
지시에 따라 `desk-consolidation-plan-20260901.md`·외부 workorder·완료된 UX 묶음 원문을
`docs/jobs/todo/`에 3차 착수 직전까지 그대로 둔다. `phase3-plan-system-status-portfolio-20260901.md`가
다음 구현 정본이며 별도 착수 지시 전에는 실행하지 않는다. 보존된 완료 원문을 다시 실행 목록으로
사용하지 않는다.

상태 어휘는 `대기`·`진행`·`결정 대기`·`게이트 대기`·`완료`·`폐기`만 쓴다. 완료·폐기
항목도 재작업 방지를 위해 지우지 않는다.

### KRX·미장 과거 거래시간 경계 원문 확보 — N1 D-1 후속

2026-09-06 Codx: 외부 원천이 NXT·관공서 공휴일로 제한된 이번 작업에서는 KRX·미장의 권위 있는 조기폐장 이력을 확보하지 못했다. 기존 원장은 KRX 개장 2,451일(2016-09-05~2026-09-03), 미장 개장 3,690일(2012-01-03~2026-09-04)을 증명하지만 거래시간 경계는 증명하지 않는다. 날짜 판정은 보존하고 N2 경계 전용 `market_boundary_entry`/`MarketBoundaryEntry`는 override 없는 해당 축에 `boundary_history_unverified`를 반환한다. 후속은 거래소별 날짜/시각 원문 확보·raw 보존·검토된 override backfill이다. 정상 폐장 시각을 추정하여 채우지 않는다.

2026-09-06 Codx(N1/N2/N6): 현재일 NXT는 규정 투영으로 분리했다. KRX 유가증권시장 업무규정 제5조 원문은 `https://law.krx.co.kr/`·`/las/main.jsp` GET 모두 timeout/수신 0 bytes라 현재 KRX 규정 투영은 unverified다. 후속은 KRX 공식 원문 GET·SHA 보존, 날짜별 유효 규정/휴장 조항과 공지 검토 후 `calendar-evidence.json`의 KRX 근거를 채우는 것이다. 원문을 확보하기 전에는 N6의 그 축을 열지 않는다. 이는 과거 경계 backfill과 별도이며, 투영을 과거 봉 확정으로 승격하지 않는다.

2026-09-06 Codx 후속: **KRX 현재일 규정 투영 원천 연결 완료**. 검증된 `rule.krx.co.kr` 양 시장 제5조 원문·2025/2026/2027 공식 휴장일 raw를 기존 N1에 연결했다. 관공서 공휴일 지평 2026-12-31과 시행일 2026-08-19부터 적용하며, 9/7 KRX는 `rule_projected_open`. 과거 KRX/US 경계 backfill은 여전히 미완이다. **살아 있는 후속**: 거래시간 변경 공지 본문·주식시장 전체 목록의 공식 원천 검증과 수기 boundary 등록, 후속 규정 유효판 검토, 2027 관공서 공휴일 raw 확보. 현 검증 endpoint는 파생상품 포함 제목 첫 20/37건만 제공하므로 raw·제목 변경 경보만 사용한다. 원천/해시/실행 계약은 `docs/open-trading-api/krx-calendar-evidence.md`.

### 대형 시리즈 날짜 원장의 WAL 복구 비용 — N7 후속 관측

2026-09-06 Codx: N1 reader 1단계 재기동에서 기존 401MiB `series-date-ledger.json`의 WAL 3건 재투영이 초기 health 제한을 초과했다. 프로세스는 restart 0으로 계속 진행했고 3건 모두 APPLIED 후 healthy로 회복했다. CSV 전수 스캔은 아니며 기존 N7 복구·원장 형식은 바꾸지 않았다. 대형 원장의 반복 직렬화 비용을 후속 검토한다. 근거: `/tmp/n1d-finish/deployment-stage1.log`, `deployment-stage1-resume.log`, 진행 기록의 프로세스 FD·WAL 상태 실측.

### 자격증명 owner 분리·교체 manager — 교체 manager **폐기**(2026-09-04 사용자 결정) · 잔여 서비스 분리는 대기

**교체 manager 폐기 사유**: 단일 호스트 개인 데스크에 제안서의 착수 조건(다중 호스트/HA·고빈도 회전·비기술 운영자·중앙 RBAC + KMS/Vault 준비)이 하나도 해당하지 않는다. 현행 owner별 0600 read-only secret-file 운영을 정본으로 유지한다. 제안서 원문은 `docs/archive/jobs-archive-20260904-credential-manager-dropped.tar.gz`에 보존하며, 위 조건이 실제로 생기면 그때 재검토한다. **잔여 5서비스 중 4개(lean-backtester·tradingagents-cli·context-service·ls-market-feed)는 2026-09-03 BL-4에서 이미 분리 완료**, core-engine 분리만 고위험으로 남아 대기다.

2026-09-03 V4에서 우선순위 두 서비스 `tradingagents-web`·`api-gateway`는 루트 `.env`
전체 주입을 제거하고 서비스별 filename allowlist·read-only secret-file로 옮겼다. 남은
`.env` 전체 주입 consumer 중 `lean-backtester`는 BL-4 5단계 실측에서 실행 import graph의
credential 소비가 0이고 활성 잡도 0임을 확인해 전체 주입을 제거했다. 별도 빈 secret store는
만들지 않았다. `tradingagents-cli`는 같은 loader와 filename allowlist를 별도 CLI owner
read-only 디렉터리에 적용해 전체 주입을 제거했다. 배치 시점 비가동(profile)과 33개
credential/account 이름 노출을 확인했으며, 대화형 키는 계속 프로세스 메모리에만 남는다.
`context-service`는 정적 소비 6개를 별도 owner allowlist로 이관했다. 원장에서 실제 성공이
관측된 Finnhub/OpenDART/SEC 셋만 남기지 않고 BOK/FRED/KRX도 정적 소비 근거로 보존했으며,
비밀 아닌 현재 override 두 개는 Compose에 명시했다. `ls-market-feed`도 실행 경로가 Compose에
명시된 feed 설정과 coordinator caller HMAC 파일만 소비함을 확인하고 root `.env` 전체 주입을
제거했다. root 주입으로 노출되던 약 40개 credential/account/key 이름은 더 이상 feed process
environment에 없고, LS REST credential 세 값은 중앙 egress 전용 경계를 증명하는 명시적 빈 값으로
유지했다. 별도 빈 secret store는 만들지 않았다. 남은 consumer는 이번 sweep에서 제외한
`core-engine`뿐이다.

쓰기 전용 credential manager는 이번 범위에서 미구현이다. 후속 설계는 반드시
`stage → 제공자별 read-only 검증 → atomic promote → 대상 consumer 명시 reload` 순서와
버전·rollback·동시 회전, actor/credential id/fingerprint/result/reload/rollback의 비밀값 없는
감사를 포함한다. 다중 호스트/HA, 고빈도 회전, 비기술 운영자, 중앙 RBAC가 실제 요구가 되고
KMS/Vault가 준비된 경우에만 전면 UI가 우세하다고 재판정한다. operator token과 portfolio
HMAC key는 이 UI의 교체 대상에서 영구 제외한다. 상세 판정은
`docs/credential-storage-decision-20260903.md`가 소유한다.

BL-7 오프라인 credential manager 제안서는 **현재 `docs/jobs/` 어디에도 없다**(2026-09-09 Claude 실측 — 파일명 재귀 검색 0건). 이 참조는 잘못됐다. 정책 판정의 정본은 `docs/credential-storage-decision-20260903.md` 이며, 제안서 원문이 필요하면 그 문서에서 다시 쓴다. 없는 문서를 근거로 실행 권한을 주장하지 않는다.

### 포트폴리오 자동 스냅샷 첫 자연 마감 관측 — high · 게이트 대기

U2는 키움을 포함한 `fast_balance` 페이지 자동 조회와 America/New_York 16:10
`daily_full` 자동 스냅샷을 구현·격리 검증·배포 대상으로 완결했다. 완료 게이트와 별개로
실제 다음 합집합 거래일 마감은 시간이 도달해야만 관측할 수 있으므로 후속 운영 항목으로
분리한다. 수동 capture나 scheduler 강제 발화로 자연 시각 증거를 대체하지 않는다.

다음 16:10 ET 이후 secret을 출력하지 않고 automation ledger의 당일 intent/result가
정확히 한 쌍인지, result가 `success|market_closed`인지 확인한다. 거래일이면 daily cache의
시작·완료가 cutoff+10분 이후이고 설정된 완전 계좌마다 세 scope가 한 번씩 생성됐는지,
Gateway 재시작 뒤 같은 날짜 source 호출과 snapshot이 늘지 않는지도 확인한다. 실패 시
`error_class`와 retry 간격만 기록하고 broker 원문·계좌번호·token은 열람하거나 보고하지
않는다. 주문·정정·취소 호출은 계속 0이어야 한다.

### 미국 지수 신규 strict 격리 판별 — medium · 완료

BL-3 승인 10건을 기존 17건과 합쳐 Go KIS/Rust LS 양쪽의 논리
`(symbol,period,date)` 27키를 exact 동일하게 고정했고, architecture 회귀가 승인 밖 입력과
SOXX KIS 발신을 차단한다. NASDAQ D 9건은 LS 원문을 다시 받아 strict 격리를 재현했으며,
KIS는 승인된 9개 고유 tuple 안에서만 10회(2014-05-06 1회 재시도) 발신했다. SOXX는 공식
KIS 심볼을 확인하지 못해 빈 값이나 추측 심볼을 보내지 않고 handler에서
`provider_no_data`로 종결했다.

27행 전체 판정은 `(a)=24, (b)=0, (c)=0, (d)=3`, 그중 신규 10행은
`(a)=7, (b)=0, (c)=0, (d)=3`이다. NASDAQ `2013-02-05`는 KIS도 같은 OPEN 범위 위반이라
close-only epsilon 후보 (c)가 아니고, `2014-05-06`은 두 exact 응답 모두 대상일이 없으며,
SOXX `2013-04-15`는 비발신 결측이다. 대상 종료형 D 창은 두 번째 응답이 빈 행이라 기각하고
기존 검증된 대칭 좁은 창을 복원했다. 판정 보고서 SHA-256은
`3159a5d91385941350398bf94918daaad4c6276c438b7771b1c48d62c1844525`이며, generic
validator 완화와 근거 없는 대체 적재는 하지 않았다.

### NXT 최신 거래일 일봉 결손 관측 — high · 완료

2026-09-04 N0 전수조사는 writer를 멈춘 일관 시점에서 NXT raw 369일
(`20250304~20260903`)과 store를 대조했다. 최초 raw 양수 체결 결손 841건 중 현 편입
11종목의 `20260901~03` 33건만 `missing_retryable`, 편출 6종목의 과거 808건은 LS
`t8451/N`이 과거 축을 더 주지 않는 `coverage_unattainable`로 분리했다. 정본 N0가
single-writer 재적재를 명시 승인했으므로 이번에는 NXT D cohort를 한 번 실행했고,
1,000/1,000·오류 1로 12:12:16 KST에 terminal이었다. 오류 종목 `064260`은 재시도
대상 11종목이 아니며 최종 raw 대조 결손 808건으로 33건 전부 수렴했다. raw 값을
canonical store에 직접 넣거나 편출 구간을 합성하지 않았다. 현 결손 게이트는 완료지만,
venue별 진행 원장·우선순위와 terminal 오류 키 영속 개선은 아래 기존 운영 항목에 남긴다.

### 당일 봉 N0 축·권위 계약 — high · 완료

2026-09-04 N0에서 국장 D/W/M/Y를 `J→KRX/K`, `NX→NXT/N`, `UN→unified/U`
exact 축으로 바꾸고 교차 폴백·즉석 K+N 합성을 제거했다. D의 `md:last` seed는 동일
거래일·축·feed·신선도·완전 OHLCV·양수 거래량을 모두 입증할 때만 `md_last_seed`로
표시한다. 미장 D는 16:00 ET regular close를 provisional, 20:00 ET g3204 재확인 뒤를
final로 분리하고 16:05/16:15/16:30~20:00 durable retry, regular에서 확보한 seed만
허용한다. Rust→Gateway→TS/UI 권위 enum과 16/20 경계 cache 만료도 같은 계약으로
고정했다. N0-5 전수조사·격리 결과와 N0-6 4사 SOR delta는 각각
`docs/open-trading-api/n0-candle-integrity-audit-20260904.md`와
`docs/broker-apis/sor-routing-delta-briefing-20260904-ko.md`가 소유한다.

### 당일 봉 Phase B 잔여 권위 계약 — high · 대기

N0가 거래소 축, D quote seed, 미장 D 16/20 finality와 관측 enum까지 닫았다. 아래 항목은
N0 범위를 넓히지 않으며 별도 계획 정본화와 착수 지시 전에는 실행하지 않는다.

- ingress 이전 generation fencing과 Redis 내구 generation 할당자/active 원장: 퇴역 세대
  틱의 `md:last` 변경·publish·observe를 모두 0으로 만든다.
- provider finality: W/M/Y 기간 종료와 조기폐장 `e_time`을 명시 상태로
  판정하고 휴장 달력 부재를 추측으로 메우지 않는다.
- 자체 웹소켓 누적의 세션 개시 완전성 및 Redis 권위 조건, t8452 서버 단위 상한과
  A7 결손 버킷 강제 재조회 계약.
- typed quote seed의 `period_scope`를 D 밖으로 넓힐 수 있는지 별도 판정. 현행 W/M/Y
  seed 금지는 유지하며, 국장 chart-only J 스트림이 생기기 전에는 기간봉 틱 overlay를
  다시 켜지 않는다.

## 최우선 실행 묶음

### ROAD 구현 재감사 후속 — high · 완료

2026-08-29 Claude가 구현 revision `2fd17858..776aeb54`를 재감사했고 Claude·Gemini의 재반박을
Codx가 기준 `aa074df6`에서 cap·cursor·loader 호출 순서까지 다시 대조했고, 후속 F7/F8은
`757914ef`에서 live 소유권 원장, `41716aaf`에서 두 fill 절단 경로·세 protected 소비자·미장
held page-out·event 구독 재절단까지 확인했다. Codx가 2026-08-29 다음 여섯 묶음을 실제 주문
없이 구현·재감사해 완료했다. 종전 “ROAD 전건 완료” 선언은 이 결과로 대체한다.

1. `ROAD-EXEC-1`: bounded 표시 fill과 `ownership.rs`의 job-owned checkpoint를 분리하고 unresolved
   intent는 cap 밖에 보존한다. live SELL은 요청량·job-owned qty·broker available의 최솟값이고,
   dry-run SELL은 브로커 계좌를 합성하지 않고 가상 job-owned qty만 상한으로 사용한다.
   잘린 legacy 소유권은 종목별 수량/평균가 또는 not-owned를 API/UI에서 입장하기 전 fail-closed한다.
2. `ROAD-ALPHA-2`: 증명되지 않은 `session.value` 필터를 제거했다. explicit/protected 종목은 polling·
   local filter·event subscription 전 구간에서 cap 밖에 보존하고 국내 거래소 불일치·미장 page-out·
   master 결손을 같은 exact 보호 경로와 종목별 `master_missing` 진단으로 처리한다.
3. `ROAD-UX-2`: request/result에 market/session을 영속하고 미장 분봉을 ET 네 세션으로 실제 절단한다.
   benchmark 없는 graph도 미국 store/ET bound를 사용하며 일봉 가시성은 ET 16:00이다. overlay는
   market/session이 같고 기록된 결과만 허용한다.
4. `ROAD-BT-6`: gateway `/api/backtest/compare`·Rust job `factsheet.pdf`와 UI 비교/다운로드를 연결했다.
   비교는 동일 assumption contract와 Rust job 두 건에만 열린다.
5. `ROAD-LOOP-3`: 신규 잡은 policy v1/manual이고 dry-run legacy만 기계 승격한다. live legacy는
   manual 또는 기존 automatic 의미를 운영자가 API/UI에서 한 번 고를 때까지 주문 생성을 막는다.
6. `ROAD-UX-1`: 실제 entry/trading/exit operator·operand·AND/OR와 graph edge/loop/expression을 읽어
   부족한 비교·논리·수학·입력·제어 primitive를 추천하고 편집 단계로 이동시킨다.

2026-08-29 Claude 후속 감사의 R1/R2도 Codx가 완료했다. dry-run의 의도된 빈 계좌 맵을 0주
broker ceiling으로 오해해 모든 청산을 막던 회귀를 제거했고, live 계좌 종목 미확인은 실제 0주와
다른 사유로 fail-closed한다. 구 `rebuild_live_strategy_state`와 그 architecture 소비자는 현행
`ownership::rebuild_job_owned_state` 계약으로 교체했으며 watch-bot 전용 미사용 `turnover` 필드와
production에서 죽어 있던 timestamp helper 경고도 정리했다.

감사 F6의 `architecture 330` 미재현 주장은 철회했다. `.venv-tests/bin/python -m pytest tests -q`로
330 passed를 재현했고, 저장소 계약의 `tests/architecture` 175와 backtester 284는 별도 suite다.
TradingAgents 수치만 1,100 passed·1 skipped·113 subtests로 교정한다. 상세 근거는 jobs 감사서
§6~§19를 담은 오프라인
`jobs-archive-20260829-road-execution-audit-rounds.tar.gz`에 보존했고, Claude §18의 최종 수용과
Codx §19 재대조로 설계 이견은 종결했다. 구현 종결 결과는 오프라인 통합 계획 §15와 이 항목이
소유한다.

### ROAD-EXEC 소유권·실행 스코프 무결성 — V1a high / V1b medium-low · 완료

2026-08-29 Claude·Codx 재대조를 단일 V1a/V1b 작업지시서로 정본화했다. V1a는 fill 또는 완전한
operator-confirmed provenance만 권위 scope로 삼고, start/run-now·일반 upsert·bootstrap migration의
scope 변경을 공통 gate로 막는다. config/position scope가 다르면 BUY/SELL을 모두 high-severity로
차단하고 자동 보호 밖임과 해소 통로를 함께 표시한다. live job 삭제와 명시 종목 목록에서 owned/
active 종목을 제거하는 조작도 broker 포지션의 durable 원장·자동 보호를 고아화하므로 귀속 해소 전
거부한다. legacy orphan은 scope가 맞으면 effective 평가 집합에만 복구해 청산 관리를 유지한다.

V1b는 provider별 정확한 scope와 currency/symbol별로 stopped 잡까지 job-owned를 합산하고 broker
`quantity`와 비교한다. 성공-empty/실패·scope_unknown/unavailable을 분리하고, workspace 원자 writer와
실제 시각 기반 suspected→confirmed→clear 전이를 사용한다. 원장은 자동 감액하지 않으며 active
intent가 없는 operator adjustment만 허용하고 synthetic fill·현금·실현손익 대신 non-trade adjustment와
성과 불연속을 남긴다. Codx가 `2abeda0c`에서 V1a와 공통 상태기계·UI·광역 계약을,
`0c673802`에서 exact scope broker 관측과 workspace 원자 진단을 구현했다. Rust 662 pass·1 ignored,
저장소 계약 177+286, 전체 Python 334, 전략 프런트 245, 관련 Go 전체와 두 Next production build를
통과했으며 실제 주문과 키움 실계좌 접촉은 0건이다. 완료 원문은 오프라인
`jobs-archive-20260829-ownership-mismatch-implementation.tar.gz`
(SHA-256 `abfe5e35582e24f32515e60cb3ac95085c648a00da82ad31aa23e44116da7e04`), 감사 왕복은
`jobs-archive-20260829-ownership-mismatch-audit-rounds.tar.gz`
(SHA-256 `cd3dca8475c0caf2134f7ad64a8954c967ec2eed248ae0c02d86cc3d06eae351`)가 소유한다.

2026-08-30 후속 R1~R5에서 소거·고아화 architecture 탐지면, 잡 revision/CAS, 독립 scope/mismatch
진단 축, unreadable workspace와 저장 실패의 fail-closed 처리, delete 최종 gate, 운영자 조정의
서버 원가 보존·파생 상태 동기화·append-only 이력까지 보강했다. 새 scope의 broker 증거 수집기가
없는 현재 `reassign_owned`는 별도 결정으로 명시 거절하며 기존 scope를 바꾸지 않는다. 이 안전
제약을 해제하려면 새 scope 보유 근거의 출처·시각·수량을 검증하고 이전 scope와 함께 감사 이력에
남기는 별도 설계가 먼저 필요하다.

2026-08-31 R-A~R-F 감사 후속 D1~D9에서 fill scope writer, 평가 경합 hot loop, 재기동 시 emergency
stop 되살아남, 모놀리식 legacy 중복 사본, encoded-user 오류 범위와 architecture scanner 사각을
닫았다. 파생 E1~E3에서 scanner의 한 단계 durable alias와 cfg item 구조 토큰, 긴급 정지의
`marker fsync → task stop → workspace disabled save → marker clear` 순서를 보강했다. E5는 actual Git
HEAD를 스스로 검증하는 배포 경로와 Compose source-build 13서비스/12이미지 명시 허용목록으로 잘못된
full-hash OCI provenance의 재발을 막는다. 두 durable 쓰기가 모두 실패하면 다음 프로세스 보장을 하지
않고 unready로 남기는 경계는 유지한다. **D1~D9 종결. 단, D4·D5·D7은 단일 관점(Claude 직접)
확인이며 3렌즈 교차검증을 받지 않았다. 재감사는 선택 사항이고 어떤 게이트도 아니다.** 살아 있는
소유권 후속은 0건이며 소유권 선행 게이트는 해제됐다.

### 종합 리팩토링·업스트림 동기화 — 완료 · 살아있는 후속 이관

13개 Track과 Phase 5 전체 검증을 완료하고 정본 원문을 위 아카이브로 회수했다. 이후 실행 후보는
아래 일곱 항목뿐이며, 별도 제품 결정이나 측정 가능한 workorder 없이 임의 착수하지 않는다.

- **`market_candles` 이관·폐기 — 2026-09-02 완료.** E4-DISP 기준으로 dump 132,864행을 전수 처분한 뒤 route·DDL·client·테이블·dump를 제거했다. 승인 manifest는 `data/operations/`에 보존한다.
- **Toss 매수여력 AccountBroker capability — 완료(현행 재검증).** `AccountBroker.Buyable`은 네
  broker가 구현하고 Toss는 공식 `GET /api/v1/buying-power`의 KRW·USD 경로를 국내/해외 계좌
  표면에서 이미 소비한다. Toss와 capability 집중 Go 테스트가 통과해 중복 capability나 새
  broker 호출을 추가하지 않았다.
- **api-gateway 미호출 TR 라우트군 축소 — 결정 대기(STOP).** 국내채권·국내/해외 선옵·ELW·
  ETF/ETN은 생성 route 11파일·1,360행과 프런트 참조 98곳의 등록 포트 표면이다. 생성물 직접
  수정도 금지돼 deprecation·codegen 입력·registry/OpenAPI 호환 제품 결정 전에는 축소하지 않는다.
- **Python 모델/이벤트 계약 확장 — 결정 대기(STOP).** 세 대상 tree가 Python 1,335파일,
  모델/dataclass/event 후보 31파일, publish/event 호출 21곳이다. schema version과 producer·
  consumer 목록이 없어 광역 계약 변경을 시작하지 않는다.
- **TS/React 데스크 데이터 계층 — 구현 완료·정식 검수 대기.** 정본 v2의 DL-1~7에서
  시장 rules·어댑터 레지스트리·공용 팩토리·세션 overlay와 읽기 결과 골격을
  반영했다(주문 패널 제외). DL-8의 `useDeskController` 권위 폴링은 사용자 결정
  대기이며 구현하지 않았다. DL-5의 시장·세션·exchange 규칙 주입은 미적용이다.
  정본의 주입 문안과 결과 매핑만 공용화·요청 줄 유지 조건이 모순되어 별도 계약
  결정이 필요하다. 정식 검수와 브라우저 검사는 아직 완료 근거가 없다.
- **LS t8409 pagination/cache 효율 — 결정 대기(STOP).** 현 단일 writer는
  `fetch_domestic_index`의 500행 page·durable date/time cursor와 coordinator 1/s pace를 사용한다.
  호출량/지연 baseline·목표·cache ownership이 없어 cursor 또는 호출 계약을 추측 변경하지 않는다.
- **Ruff UP/I·CI 확대 — 결정 대기(STOP).** 현 정본은 TradingAgents F/B만 baseline이다. UP/I
  read-only 실측은 context 398·open-trading-api 4,099·TradingAgents 563, 총 5,060건이라 규칙
  선택·autofix 범위·CI 도입을 별도 계획으로 결정한다.

### KIS 최소화 2차 감사 후속 — high · 게이트 대기

2026-09-04 현재 구조 종결 gate matrix는 다음과 같다. 과거 구현 이력이나 개별 provider 성공을
전체 종결로 확대하지 않는다.

| gate | 현재 판정 | 근거·잔여 |
| --- | --- | --- |
| U3/W2 | 완료 | U3 idle 종결, W2 2,271/2,271(`fixed=2,269`, `preserved=2`, `source_unavailable=0`) |
| CFTC | 완료 | NQ 격리 refresh 1회가 NQ·ES를 함께 갱신, ES cache-only 재검증에서 추가 발신 0 |
| LS caller 운영 증거 | 미완 | Python 실발신은 확인했으나 자연 Gateway caller 증거가 남았고 현 운영 권한으로 추가 입증하지 않음 |
| KIS §8.1 동적 matrix | 미완 | 한 시간 idle 0건은 확인했지만 interactive UI 전 표면을 동적으로 열지 않음 |
| Nasdaq parity | 실패 | 공식 지원 12,757·현 KIS 12,228, missing 739·excess 210·ETF mismatch 365, promotion false |
| live observer(BL-6a) | 미완 | 2026-08-31 결과 `captured={}`·추가 LS 구독 0·`retry_next_us_session` |

완료선은 **승인된 exact `origin/method/path/TR` tuple만 존재하고 `unclassified`·자동 fallback·
승인 밖 market-data 발신이 모두 0**인 상태다. 현 KIS 투자자 예외는 `market_data` origin의
GET 세 tuple(0403 `/uapi/domestic-stock/v1/quotations/inquire-investor-time-by-market`·
`FHPTJ04030000`, 0433 `/uapi/domestic-stock/v1/quotations/frgnmem-pchs-trend`·
`FHKST644400C0`, 0416 `/uapi/domestic-stock/v1/quotations/investor-trend-estimate`·
`HHPTJ04160200`)뿐이며
다른 시세·세션 fallback 권한을 만들지 않는다. BL-6a 다음 관측은 배포 뒤 실제 미장 세션에서만
수행하고 이 sweep에서는 shadow·구독·probe를 새로 만들지 않는다.

2026-08-27 Codx가 정본의 정적 수리와 무외부 회귀를 완료했고, 후속 감사의 Z1·Z3a·Z3c·
N1 의미·auth 방어·광역 gate·revision label·주석 잔여도 수리했다. `KIS 일반 데이터 최소화`의
상시 자동 소비 제거는 유지한다. 후속 재감사에서 확인한 LS 협조형 admission과 SEC 무인증
maintenance 제어면은 2026-08-27 Codx가 중앙 `/v2/execute`·operator-only one-shot으로
정적 수리하고 운영 배포했다. 6차 감사의 host 전수 secret gate, 주문 journal 상한·응답 대칭,
주문 실패 회귀와 Docker 이전 deny-first·신규 IP 우회 0도 2026-08-27 Codx가 수리·격리 검증하고
host에 적용했다. 이어 확인된 H1 매분 table 재생성 창·H4 KIS set 소거·H2 test race와 LS
공통 응답코드 오기도 `c08a7725`에서 수리하고 같은 revision coordinator를 운영 배포했다.
2026-08-28 04:00 KST U3는 고착 없이 04:35:52에 idle로 종결했고 F4 203/203,
W2는 당시 2,263/2,271까지 전진한 뒤 후속 판정에서 최종 2,271/2,271로 종결됐다. 남은 것은
자연 사용자 요청의 Gateway 운영 증거,
그리고 서로 독립인 CFTC·Nasdaq parity 게이트다. CFTC 첫 refresh는 공식
2026-08-28 15:30 ET 발표와 15분 grace 뒤인 **2026-08-29 04:45 KST 이후**다. SEC-W2는 같은 날
14:41 KST의 Gmail 선언형 연락처 one-shot과 아래 artifact·TradingAgents 검증으로 종결됐다.

같은 날 사용자가 exchange ticker-map URL을 Chrome에서 열어 유효 JSON을 확인했으므로
**공인 IP 전체 차단 확정은 철회**했다. 24시간은 원인 설명이 아니라 자동화 발신 안전 바닥이다.
승인된 exact-anchor one-shot으로 선언형 UA HTTP/1.1(12:19), 참조 레포와 같은 `requests` 형상
(13:51), Chrome-compatible TLS·HTTP/2 + 선언형 UA(14:06)를 차례로 판별했지만 모두 첫
ticker-map에서 Akamai `Request Rate Threshold Exceeded` 403이었다. 마지막 발신 뒤 같은 build의
재진입은 영속 gate가 막아 submissions/companyfacts·artifact·TradingAgents 공식 재무 소비는 0이다.
호스트와 컨테이너의 공인 IPv4도 동일하므로 컨테이너 NAT가 별도 공인 IP인 가설은 기각한다.
다만 Chrome 실제 remote endpoint·HTTP/3·header/cookie는 아직 측정하지 않아 단일 원인이나 IP
비관여를 확정하지 않는다. 예외 환경값은 제거했고 recovery 잠금은 유지한다. 다음 안전 바닥은
rate backoff까지 포함해 **2026-08-29 14:06:04.961234 KST 이후**이며, 그 전에는 민감값을 제거한
Chrome HAR/Copy-as-cURL과 실제 전송 형상을 비발신 비교한다.

이 대기 처분은 같은 날 후속 실증으로 폐기됐다. 사용자 제공 참조 레포의 실제 함수는
`MyTradingDesk choiks0515@gmail.com`으로 exchange ticker-map 10,391행을 HTTP 200으로 받았고,
운영 context-service도 Chrome TLS 위장을 제거한 표준 `requests`·같은 Gmail UA로
`ticker_map → submissions → companyfacts` 세 요청을 영속 1.1초 간격 아래 모두 200으로
완료했다. 첫 verdict는 SEC XBRL 섹션 문맥을 못 읽는 내부 parser 때문에 현재 제표만 0으로
오판했으나, parser 수리 뒤 live cache의 현재 제표 3그룹·이력 18그룹·markdown과 artifact 5종,
동일 origin의 200 원장 3건을 재대조해 추가 SEC 발신 없이 recovery를 열었다. 일회성 anchor를
제거하고 재기동해도 `recovery_probe_required=false`, rate gate ready, restart 0이 유지되며,
TradingAgents financials 소비도 status ok·현재 3·이력 18·SEC markdown을 반환했다. 이 마지막
소비 검증의 SEC `sent` 증가는 0이다. 특정 구 운영 UA의 `@naver.com`과 Gmail 사이 판별 차이는
확인했지만 모든 `naver.com` 주소의 영구 차단으로 일반화하지 않는다.

2026-08-28 Codx가 U3 잔여의 정적 준비를 완료했다. KRX 공식 원천으로 2건은
`preserved_no_trade/outside_lifecycle`, 6건은 양수 거래 복구 대상으로 재판정했고, W2
state·plan·불변 v1·공식 fixture·원본 hash를 baseline에 동결했다. coordinator의 t8412는
`repair-w2 + background`만 허용되며 다른 caller는 거부되고, 빈 보조 원천은
`source_unavailable`로 남겨 자동 재호출만 중단한다. 후보 재생성은 07-28 D 행 존재와
1~138분봉을 요구하고, 거래량 0은 후보에 남긴다.
mock/dry-run과 전역 회귀는 green이며 LS/KIS 실호출은 0건이다. 실제 잔여 8건 실전은 정본대로
**2026-08-29 04:00 KST**에만 연다. 최소권한 coordinator는 구현 revision `f42060e9`로
healthy 배포했고 새 identity의 nft exact set·host-running 자격 격리를 재검증했다. 배포 뒤
t8412 원장 기록은 0건이라 시간 게이트는 소비되지 않았다.

후속 감사에서 07-28 후보의 양수 거래량 선필터가 무거래일 32건까지 숨기는 과교정으로
확정돼, 생성 계약을 **D 행 존재 + 1~138분봉**으로 바로잡았다. 거래량 0도 후보에 남기고
W2 partial 지문 범위에서 파싱 가능한 D 행이 없는 경우는 `partial_daily_missing` manifest와
이전 worklist SHA-256으로 분리해 `OPS-KRX-1A/1B`가 store 결손과 lifecycle을 판별한다. 이 manifest는
D 행 부재 전수가 아니다. 사고 전 지문은 일반 후보 658, 범위 안 parseable D 행 부재 1이다.
단계 A의 KRX 근거 수집은 `ksq_bydd_trd` 6개 일자에 대한 HTTP 6건이었고,
이번 교정에서는 새 외부 호출과 현 W2 state·잔여 8건 plan 변경이 없다.

종결 실행 순서는 오프라인 `post-u3-closeout-20260828.md`에 분리했다. 2026-08-25에
blocked된 구 Goal의 S1·U5·U0·J1/J2·J4는 이미 완료됐다. TradingAgents ruff F+B 13건과
방화벽 policy-source fingerprint·확장 v1 rollback·enforcing check·개별 IPv4 회귀는
2026-08-28에 U3 시간 게이트와 분리해 선행 완료했다. 이때 LS exact 목적지 set이 실제 rule에
쓰이지 않던 결함도 source+destination 이중 허용으로 좁혔다. 그러나 후속 live 감사에서
`openapi.ls-sec.co.kr`의 60초 TTL A 두 개가 회전하는데 timer가 매번 단일 DNS snapshot으로
`ls_ipv4`를 exact replace해 반대편 연결을 거부하는 회귀가 확인됐다. 현행 순서는 주소별
180초 관측 합집합까지 적용했지만 60초 singleton 표본이 같은 주소를 연속으로 뽑으면 반대 주소가
prune되는 sampling starvation이 live에서 재발했다. 따라서 D1b의 현행 선행조건은 검증된 두
endpoint의 명시 inventory·unknown DNS fail-closed, 미승인 후보의 영속 증거·health 경보,
구현과 apply/check 호출 배선을 함께 묶는 capability hash+행위 회귀, inventory exact membership과
script 1차선의 hard max 8, rate-limited exact tuple reject log와 host NIC outbound 증거다.
2026-08-29 00:08 KST부터 이 호스트는 OPNsense의 UDP/TCP 53 redirect를 해제하고 DHCP DNS 대신
`1.1.1.1`·`8.8.8.8`을 영속 사용한다. TEST-NET 53 차단과 실제 위임 권위 NS의 `aa` 응답으로
direct public/authority 관측이 독립임을 확인했지만, 어느 DNS/DoH 응답도 자동 승인권으로 쓰지
않는다. inventory는 DNS가 kernel membership을 자동 확장하는 권한만 제거하며 앱 hostname
해석은 계속 DNS를 쓰고 LS TLS hostname 검증은 별도 신원 경계로 유지된다. DNS 신규 주소의
24시간 provisional 자동 허용과 DNS/DoH 응답의 자동 inventory 승격은 금지한다. 이를 02:00 전에
못 닫으면 정확한 U3 cron만 hold한다. 전건 green 뒤 03시대 미승인 후보로 04:00 preflight가
닫히면 worker·호출 0을 유지하고 후보·시각·사유·다음 허용 창을
`ls-repair-deferrals.jsonl`과 유효 idle checkpoint의 additive 필드에 남긴다. 이후에만 U3
unresolved=0 → J3b로 간다.
2026-08-29 00:03 cold boot에서는 bootstrap deny-first 뒤 refresh timer가 이전 boot trigger를
든 채 `active (elapsed) / next=infinity`로 첫 실행을 놓쳤고, 00:12 수동 refresh service
activation이 이후 60초 timer 주기를 만든 뒤에도
coordinator blocked → feed exit → feed IPv4 부재 → refresh `container_identity_failed`의 순환
의존이 확정됐다. timer late activation의 자동 첫 실행·유계 재시도와, coordinator가 아직 blocked일
때 feed가 container identity를 유지하며 token을 재시도하는 계약을 D1b-4로 선행 수리한다. 실제
cold boot에서 수동 apply 없이 coordinator/feed healthy와 연속 두 refresh를 증명하기 전에는
D1b green·LSNQES·04:00 U3를 열지 않는다.
반복 실패의 `existing_policy_valid=true` 경로는 empty deny-first를 매회 재설치하지 않고 blocked
state만 다시 쓴다. 빈 kernel set은 bootstrap 결과이며, 이 분기 교정과 무관하게 성공 apply 0건이라
LS는 계속 fail-closed다. 재부팅은 이 잠복 cold-boot 결함의 발동 계기이지 사용자 과실이나 DNS
변경 결함이 아니다.

2026-09-01 P3R-1에서 위 `container_identity_failed` 분기를 수리했다. 6회×2초의 유계
identity 재시도 뒤에도 컨테이너가 비어 있을 때, 현 boot의 180초 이내 ready state와 실제 kernel
fingerprint·네 exact set이 **모두** 일치한 경우에만 기존 state/kernel을 byte-identical로 보존한다.
따라서 `verified_at`은 갱신되지 않고 자연히 만료하며, stale·다른 boot·set 불일치는 종전대로
blocked/deny-first다. systemd service는 5초 `Restart=on-failure`, 60초당 6회 상한으로 보강했다.
DNS 미승인·policy drift·KIS overlap은 이 예외가 아니며 계속 즉시 닫힌다.
현 Compose의 feed/core → coordinator `service_healthy` 의존은 coordinator가 다시 두 client IP를
요구해 clean Compose 기동에서도 순환한다. 이를 `service_started` 등 비-health ordering으로
교정하되, host reboot의 Docker `restart: unless-stopped` 경로는 Compose 순서를 보장하지 않으므로
feed/core process liveness와 systemd 자동 first refresh를 함께 닫는다. `depends_on` 단독 수리는
완료로 세지 않는다.
완료·승계 원문 44건의 J3a 선행 회수는 사용자의 “시간 게이트 외 post-U3 작업은 지금 전부”
지시로 승인돼 byte-identical archive와 참조 전환까지 끝났고, 살아 있는 post-U3 정본을 닫는
J3b만 U3 뒤에 유지한다. 구 Goal의 500+100/600 정책은 폐기됐으므로 그대로 resume하지 않는다.

- **N1 완료**: LS 주문·정정·취소 5개 TR은 coordinator 허가 뒤 broker outbound를 딱
  한 번만 보내며, 응답 유실·throttle·5xx에도 재전송하지 않는다. 이 상태는
  `result_indeterminate` 구조화 오류와 UI의 주문이력 확인·재주문 금지 안내로 전달한다.
  조회 TR의 유계 재시도는 보존했다.
- **N2 완료**: cursor/progress 전진은 expected 시계를 재기산하고 정상 종결은 work-unit
  progress를 지운다. 동일 cursor 반복·5분 무진전 회로, caller-wide 지수 backoff+jitter,
  shutdown 대기열 거부·재기동 간격·원장 0640 관측을 회귀로 고정했다.
- **N3·SEC provider data path 완료**: bundle·refresh maintenance는 409를 보존한다. 실제
  `registry → provider pool → SEC adapter` mock 종단, 비허용 leg 전송 전 차단, 운영
  JSONL+state 합성 hash 불변, test anchor 무효 판정과 상태 문서 동기화가 통과했다.
- **K00~K23·M1~M2 완료**: execution Notice 10종만 허용하고 일반 KIS REST/WS와
  백테스트·전략의 `tokenP`를 전송 전에 닫았다. investor/선물 의미 상태를 API와 UI에
  전파하고 죽은 `t8434` 소비를 제거했으며, 계좌·주문 읽기는 사용자·모드·브로커·프로필을
  키로 한 짧은 공유 cache/singleflight로 동시 중복을 합친다.
- **후속 정적 방어 완료**: Gateway auth manager가 미분류 tokenP를 cache/network 전에
  거부한다. KIS 광역 금지는 배포 Go tree·Python 자동 소비 tree를 재귀 검사하고 명시
  manual/execution allowlist만 허용한다. `g3190`은 최대 10페이지·동일 cursor 중단을 갖는
  유일한 Gateway pagination 예외로 고정했다. 모든 source-built 이미지에는 구현 커밋
  revision OCI label을 넣어 배포본을 대조한다. 사용자는 2026-08-27 **광역 금지 계약** 규칙을
  승인했고, 실행 가능한 확장자별 repo-wide 재귀 탐색·목적/소유자가 있는 최소 허용목록·
  wildcard/self-generated allowlist 금지를 `AGENTS.md`에 반영했다.
- **LS 유량제어기·network enforcement — 원자 갱신·검증까지 운영 완료, 시간 게이트 대기**:
  coordinator가
  OAuth·TR allowlist·실제
  `/v2/execute` 발신을 소유하고 caller별 HMAC, TR별 lane/aging/backpressure, queue/broker wait
  분위수, readiness/watchdog를 제공한다. 조회는 유계 재시도하지만 주문은 발신을 한 번만 하며
  전송 경계 뒤 오류를 `outcome_unknown`으로 fsync한다. 5개 주문 TR의 terminal은 원문 명세와
  Gateway 실제 소비 필드에 따른 versioned 16 KiB 이하 projection으로 최초·메모리 중복·독립
  journal·공용 원장·재기동 응답을 같게 유지한다. 64 KiB 한 줄 상한을 writer/restore/compact에
  함께 적용하고 계좌·비밀번호·request body와 큰 원응답은 보존하지 않는다. 필수 `OrdNo`가 없는
  성공 응답은 `outcome_unknown`으로 닫고, pre-broker 공용 원장 실패도 broker outbound 0인 채
  같은 request ID를 재기동 뒤 재전송하지 않는다. 원문 명세의 국내 주문 완료 `00040`과 취소
  완료 `00156`도 broker rejection으로 오판하지 않는다.
  core·Gateway·feed·Python repair를 v2로 옮겼고 비-egress LS REST secret, v1 caller, 수동 600과
  스케줄 2,000/10,000 기본 종료조건을 제거했다. LS WS는 feed 시세뿐 아니라 core의 SC1/AS1
  체결통보에도 필요하므로 LS `9443` 허용 주체는 feed+core다. 같은 포트를 쓰는 KIS REST는
  별도 KIS DNS set으로 먼저 허용해 KIS·Toss·Kiwoom 주문을 LS gate에 섞지 않는다. LS/KIS DNS
  set이 겹치면 구분 불가능 상태로 fail-closed하며, 다른 443은 건드리지 않는다. 5차 수리 대상
  context·core·coordinator·workspace·lean 5개는
  `0e0d0a48344ea1ea55f07f92ab3e2db89c3674db` revision으로 healthy 배포했고, 6차 주문·network
  수리의 coordinator·Gateway는 `be0f33e51c34279480c96151c31f0ec95705eb1d` revision으로
  healthy 교체했다. 후속 원자 refresh·엄격 state reader는 `c08a77259cf38a9a5e749a700e7ecdd678a871f7`
  revision coordinator로 다시 교체했고 restart 0·주문 grant 0을 유지한다. runtime gate는
  `docker ps -q`의 host 실행 컨테이너 20개를 자동 전수해 coordinator 정확히 하나만 LS REST
  app/secret/url을 소유하고 다른 Compose·비-Compose 컨테이너는 비어 있음을 값 무출력으로
  확인한다. systemd bootstrap은 nftables/ufw 뒤·Docker보다 먼저 빈 source set의 deny-first를
  설치한다. refresh는 LS/KIS DNS와 coordinator/feed/core identity를 kernel mutation 전에
  준비하고, 정상 table에서는 네 set을 한 transaction으로 exact 교체해 빈 set·table 창을
  만들지 않는다. table 부재·정규화된 static JSON fingerprint drift만 rules+full elements로
  원자 재구축한다. 적용 뒤 실제 fingerprint와 네 set membership을 재조회한 뒤에만 검증 시각·
  정렬 주소 집합이 있는 additive schema v1 state를 ready로 쓰며 coordinator가 fingerprint·
  집합 정규형·자기 identity·LS/KIS 비중첩을 엄격히 다시 검사한다. KIS DNS만 실패하면 새 LS와
  비중첩인 마지막 검증 KIS set을 보존하고, overlap이면 KIS 예외를 닫는다. LS DNS 실패는
  기존 정상 kernel policy를 보존하되 app state를 blocked로 닫는다. container identity 실패는
  유계 재시도 뒤 현 boot·fresh ready state와 kernel exact set이 모두 검증될 때만 원 state를
  무수정 보존하고, 그 외와 table 부재·LS 주소 미확정은 blocked/빈 deny-first로 닫는다. 격리 nft 행렬에서 정상 refresh handle/연결 불변,
  same-count 오주소, post-readback tamper, drift, TOCTOU, table 부재, nftables
  start/reload/stop 등가 flush, rollback/reapply와 다른 443 불변을 검증했다. 실제 host에서도
  script-first 확장 state 뒤 coordinator를 배포하고 수동·timer refresh 전후 table handle
  `125`가 유지됐다. 현 부팅 ID와 3분 freshness를 가진 exact state가 없거나 불일치하면
  coordinator OAuth·REST·WS token을 닫고 systemd OnFailure가 알리며, 1초 boot timer/60초
  refresh가 active다. privileged runtime ruleset flush 직후부터 다음 refresh까지는 bounded
  recovery이지 zero-window 보장이 아니다. 실제 PID kill의
  health RTO는 0.804초이며 운영 원장에는 core background/interactive와 feed `t8436` v2 terminal,
  주문 TR 0건이 남았다. F1~F8 및 6차 정적 수리에서는 5개 주문 TR 응답 유실,
  throttle/http5xx 판별, 큰 escape payload compact/restart, mixed-lane 양보/재진행과
  watchdog/readiness 전 발신 0을 자동 회귀로 닫았다. 실제 주문 없이 주문 grant 0을 유지한다.
  남은 운영 합격은 U3를 통한 Python 실발신과 자연 사용자 요청에서의 Gateway caller 증거다.
- **SEC-W2 — Gmail 선언형 UA로 공식 재무 복구 완료**: 별도 Docker secret의 timing-safe operator
  인증, nonce가 있는 one-shot, worker=1, non-AAPL/financials와
  `ticker_map → submissions → companyfacts` 고정, active build/drain/state↔audit anchor preflight,
  `finally` lease 종료를 구현했다. 일반 TradingAgents **route→builder→SEC adapter** bundle 100건
  `sent=0`, `recovery_required=true`의 context 응답→runtime/serialization→UI 양성 전파, 잘못된
  형상의 transport 0, audit rotation/0640/atomic+fsync를 mock 회귀로 닫았다. legacy
  state/current audit/rotation은 서비스 기동 때 내용·mtime을 바꾸지 않고 `0640`과 운영 gid를
  강제하며 symlink·chmod/chown 실패 시 기동을 거부한다. 운영 재기동에서 state/audit SHA-256과
  actual sent가 불변인 채 `0644→0640`이 된 것을 확인했다. SEC 목적지 IP만 안전하게 고정할
  수 없어 host ACL은 적용하지 않았으며,
  이 부분은 repo-wide direct caller 0과 adapter admission에 의존하는 **application-level 제한**으로
  명시한다. 2026-08-28 11:29:02.874466 KST에 focused mock/control 10건과 운영 preflight를
  통과한 뒤 서버 고정 `MSFT` financials one-shot을 정확히 한 번 실행했다. 실제 외부 발신은
  `ticker_map` 1건뿐이었고 HTTP 403으로 끝나 submissions/companyfacts로 진행하지 못했으며,
  ticker map·CIK·재무 artifact도 생성되지 않았다. nonce는 소비됐고 lease·active build는
  정리됐으며 `recovery_probe_required=true`, state/audit `0640`, context-service healthy를
  유지한다. 정상 SEC-W2의 기존 안전 바닥은 **2026-08-29 11:29:02.874466 KST**였지만, 동일 URL의
  Chrome 성공을 사용자가 확인하고 원인 진단을 명시 승인했다. 이에 정확한 이전 anchor에
  결합되어 1회 사용 뒤 자동 무효화되는 ticker-map 전용 진단만 별도로 수행한다.
  8월 27일 10:11의 비격리 자동 403 뒤
  persistent recovery admission을 추가해 일반 bundle이 이 probe를 소비할 수 없게 했다.
  성공 뒤에는 정상 refresh를 복구하고 TradingAgents 일반 bundle에서 실제 SEC 재무·history가
  안내문이 아닌 값으로 흐르는 것까지 확인한다. 당일 추가 W2 probe는 없다. 실패하면 recovery
  잠금을 유지하고 마지막 실제 `sent`부터 24시간을 다시 기다린다. 이후 참조 레포와 운영
  context-service 양쪽에서 `MyTradingDesk choiks0515@gmail.com`을 사용해 200을 재현했고, 운영
  one-shot은 `ticker_map → submissions → companyfacts` 전건 200, ticker-map 10,391행과 MSFT
  artifact 5종을 생성했다. SEC XBRL 섹션형 markdown의 현재 제표 parser를 고친 뒤 제표 3그룹·
  이력 18그룹·markdown을 검증해 recovery를 열었으며 재기동 뒤에도 열린다. TradingAgents의
  강제 financials bundle도 추가 SEC 발신 없이 동일 값을 소비했다. 운영 권한 판정 경로는 Compose
  bind mount인 `data/context-service/diagnostics`이며, 소스 트리의
  `apps/context-service/data/context-service/diagnostics`는 런타임 증거가 아니다.

원출처(오프라인 아카이브): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/kis-minimization-impl-audit-20260826.md` §2·§3·§12·§13.

### 이벤트 트리거 재구현 — high · 완료

사용자 결정으로 `quote_tick`·`order_fill`·`position_closed`를 다시 구현한다. 과거 제거
커밋은 되돌릴 코드 조각의 근거일 뿐 제품 결론이 아니다. KIS 전용 과거 구현을 그대로
되살리는 작업도 아니다.

완료 상태(2026-08-25, Codx): `S1-0~5` 구현은 `e67e5742`~`e06dd42b`, S1-6 통합 게이트는
본 종결 커밋에서 닫았다. 아래 계약은 미구현 목록이 아니라 구현·회귀 보존 기준이다.

원출처(아카이브):
`jobs-archive-20260828-consolidation.tar.gz::docs/jobs/todo/consolidation-workorder-20260824.md` Ⅴ부,
`jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/trigger-removal-plan-20260824.md`.

#### 지원 계약

- 전략 하나는 `bar_close`·`quote_tick`·`session_open`·`session_close`·`order_fill`·
  `position_closed`를 복수 entrypoint로 가질 수 있다. 현재 사건과 일치하는 trigger에서
  도달 가능한 가지만 평가하며 다른 trigger를 매번 true로 만들지 않는다.
- 작성 가능 여부와 실행 가능 여부를 분리한다. 빌더는 여섯 사건을 작성·왕복 보존하고,
  워치봇은 시장·세션·실행 브로커·자격증명·사건 소스 capability를 검사해 fail-closed한다.
  지원하지 않는 조합을 `bar_close`로 강등하지 않는다.
- 국장 세션은 `정규장/NXT/통합`, 미장 세션은
  `주간거래/프리마켓/정규장/애프터`다. `quote_tick` 잡에는 명시적 세션 선택이 필수이며,
  빈 값을 다른 세션으로 채우거나 시간이 흘렀다고 세션을 바꾸지 않는다. 기존 잡의 세션은
  임의 추측으로 마이그레이션하지 않는다.
- 실제 tick replay가 없는 `quote_tick` 백테스트는 명시 오류로 막는다. OHLC로 틱 순서를
  꾸민 합성 intrabar를 복원하지 않는다. 사건 순서와 same-bar 재귀 계약이 확정되기 전
  `order_fill`·`position_closed`의 dry-run/backtest replay도 라이브 전용으로 표시한다.
- fill 계열 entrypoint만 가진 새 잡도 편집·비활성 저장은 허용한다. 다만 소유 pending 주문이
  없으면 dead start이므로 시작·활성화·즉시 실행을 막는다. 지속된 pending 주문을 가진 재기동
  잡만 fill-only 대기를 허용한다.
- 후속 엔진 확장: `session_open`·`session_close`는 현재 기본 KRX 09:00/15:30(고급 graph의
  명시 값이 있으면 그 값)을 사용한다. 잡이 저장한 시장·세션 계약을 실제 트리거 경계로 선택하는
  배선은 아직 없으므로 지원한다고 표시하지 말고 별도 작업에서 구현·검증한다.

#### 공통 사건 모델과 실행 큐

- 공통 사건 봉투는 최소 `provider`·`profile/account`·`market`·`symbol`·`order_id`·
  `fill_id`·`side`·`fill_qty`·`fill_price`·`event_at`·`received_at`·`source`를 가진다.
  시각의 존은 브로커 원문에 맞춰 코드에 명시한다.
- 조건 소스로 읽기 전용 `event.side`·`event.fill_qty`·`event.fill_price`·`event.order_id`를
  제공한다. `quote_tick`에서는 fill 값이 null이고 이전 사건 값을 재사용하지 않는다.
- 잡마다 선택한 `execution_provider`와 account/profile의 사건만 받는다. fill은 순서대로 전부
  처리하고, `quote_tick`은 밀릴 때 **종목별** latest-value만 coalesce한다.
- 잡별 단일 직렬 큐에서 `지속 원장 반영 → 상태 파생 → 그래프 평가 → 주문 판단` 순서를
  지킨다. polling/session timer·quote SSE·fill source를 동시에 감독하되 각 소스는 독립
  reconnect/backoff를 가진다.
- `(provider, account, order_id, fill_id)` 또는 공급자별 결정적 동등 키를 평가 전에 지속한다.
  실시간 공백은 REST 주문이력 대사로 보완하고 같은 fill을 재연결·재기동에서 중복 평가하지
  않는다.
- 주문 제출 전 intent를 먼저 fsync하고 응답의 broker order id를 즉시 결합한다. 재기동에서는
  주문이력으로 미결 intent를 대사한 뒤 fill trigger를 연다. 이 제출↔원장 사고창 수리는
  아래 `B7+F5`와 같은 high 선결조건이다.

#### `quote_tick` 사건 소스

- 게이트웨이 `/api/markets/realtime/stream`의 LS Redis SSE를 국장·미장 공통 실제 틱 소스로
  사용한다. polling 값이나 재연결 자체를 틱으로 꾸미지 않는다.
- 프레임의 종목·시장·세션·`date/tz`·`recv_ts`가 잡의 명시 문맥과 일치할 때만 소비한다.
  stale·미래시각·종목 불일치는 평가하지 않고 진단 상태에 남긴다.
- 분봉 bucket은 실제 사건시각, 일봉 계열 거래일은 프레임의 명시 timezone으로 계산한 뒤
  저장 계약인 해당 날짜 UTC 자정으로 표현한다. forming 봉 갱신 성공 뒤 그래프를 평가하며
  dedupe 키에 trigger 종류를 넣어 `bar_close`와 서로 삼키지 않게 한다.

구현 상태(2026-08-25, Codx): 위 LS SSE 배선·명시 세션·독립 backoff·거부 진단·실제
사건시각 forming 봉·종목별 OHLCV 보존 coalescing을 완료했고, 워치봇 작성/검토 화면도
세션 선택과 런타임 소스 상태를 이 계약에서 직접 소비한다.

#### 전 브로커 `order_fill` 소스

| 브로커 | 1차 사건 소스 | 공백·재기동 보완 | 사용자 고지 |
|---|---|---|---|
| KIS | 국내 `H0STCNI0`, 해외 `H0GSCNI0` ref-counted hub | KIS 주문이력 대사 | 네이티브 실시간 |
| LS | 국내 `SC1`, 미국 `AS1` 주문체결 WS | LS 주문체결내역 대사 | 네이티브 실시간 |
| 키움 | 국내 `00`, 미장 `F5` 주문체결 채널 | 키움 주문체결내역 대사 | 네이티브 실시간 |
| 토스 | 공식 push 부재 | 잡 소유 주문이력 cursor 대사가 권위 소스 | 폴링 감지·지연 가능 |

LS `SC1/AS1`과 키움 국내 `00`·미장 `F5`의 실제 체결 판별 필드는 로컬 공식 명세로
확정했다. 키움 실계좌 주문과 dry-run 주문 호출은 모두 금지한다. 모든 브로커는 fixture와
mock transport로 검증하며 외부 주문 호출은 0건이어야 한다.

구현 상태(2026-08-25, Codx): 4사 공통 사건 정규화, KIS 공유 hub·LS/키움 독립 WS,
토스 `OPEN+CLOSED` cursor와 전 브로커 REST 공백 대사, provider/account/order 소유권,
부분체결 증분·누적 cursor 교차 중복 억제, 제출 intent 선 fsync·order id 결합·재기동 유일
대사를 완료했다. `position_closed` 파생과 워치봇 작성/상태 UI도 후속 S1-4~5에서 완료했다.

fill 인정 조건은 모두 충족해야 한다.

1. 잡 소유 원장의 `provider + account/profile + order_id`가 일치한다.
2. 증분 체결수량이 0보다 크고 접수·정정·취소·거부 통보가 아니다.
3. 부분 체결은 fill별 증분만 한 번씩 반영한다.
4. 현금·평단·전략 수량을 실제 체결가로 먼저 갱신한 뒤 그래프를 평가한다.
5. 수동 주문, 다른 잡 주문, 같은 계좌의 무관 종목 체결은 평가하지 않는다.

#### `position_closed` 파생

이 잡 소유 주문의 실제 매도 fill이고, 반영 직전 `strategy_qty > 0`, 반영 직후
`strategy_qty == 0`, 같은 파생 키를 아직 처리하지 않았을 때만 정확히 한 번 생성한다.
계좌 전체 수량이나 REST 조회 당시 flat이라는 사실만으로 만들지 않는다. 부분 매도로 수량이
남으면 `order_fill`만, 마지막 부분 체결에서만 `position_closed`를 평가한다.

구현 상태(2026-08-25, Codx): `b47abe36`에서 잡 소유 원장의 실제 양수→0 전이에만 파생하고
마지막 부분 체결 1회·잔량/이미 flat/매수/replay 0회를 지속 dedupe 회귀로 고정했다.

#### 작성·실행 UI

- 전략 빌더의 “평가 시점” 다중 선택에 여섯 값을 모두 노출하고 기본은 `봉 마감` 하나로 둔다.
  사건 의미·forming/confirmed 차이·라이브/백테스트 지원 여부를 표시한다.
- 선택값과 entrypoint별 가지는 저장·복제·preset 복제·YAML import/export·직접 편집 왕복에서
  보존한다. YAML로 들어온 값도 숨기지 않는다. fill 선택 시 사건 조건 소스를 UI에 노출한다.
- 워치봇 생성·수정·검토 화면은 전략의 trigger 전부, 시장별 세션 선택, 실제 사건 소스와
  지연 특성을 표시한다. 자격증명 누락·capability 미구현·세션 불일치·미지원 replay는 실행
  버튼을 비활성화하고 해결 문구를 낸다.
- 실행 상태는 `시세 스트림 대기`·`체결통보 연결됨`·`체결이력 대사 중`처럼 실제 소스를
  보여 준다. 별도 사용자 주문활동 UI 과제(S13)는 이 완료 조건에 합치거나 블로커로 삼지 않는다.

구현 상태(2026-08-25, Codx): 전략 빌더의 여섯 사건·복수 entrypoint·YAML 왕복과 fill 사건
조건 소스는 `e67e5742`·`c0b17c3c`, 워치봇의 전체 trigger·명시 세션·capability 차단·실제
소스 상태 UI는 `e06dd42b`에서 완료했다.

#### 구현·완료 게이트

순서는 `스키마/제거오류 반전 → 다중 dispatch·사건봉투·지속 dedupe·직렬큐 → quote SSE →
KIS/LS/키움/토스 fill 및 대사 → position_closed → 빌더 UI → 워치봇 UI → 통합/TZ/Docker`다.

완료에는 다음 회귀가 모두 필요하다: 사건 종류별 가지 격리, 종목별 tick coalescing,
stale/미래/세션 오염 거부, 4사 fixture 정규화, account/job 격리, 비체결 통보 0회,
부분 체결 N건=N회, reconnect/replay 중복 0회, 마지막 매도 fill의 close 정확히 1회,
intent fsync crash fixture, fill-only dead start 차단, 여섯 UI 값과 복수 선택·세션·YAML 왕복,
기존 bar/session·scale-in/out·원장 대사 무회귀, 명시적 replay 차단, TZ matrix와 Compose health.

게이트 결과(2026-08-25, Codx): Rust 582 passed·1 ignored, Go 전체, frontend 233/233·
TypeScript 오류 0, context 497, backtester 278, architecture 141 및 6개 스위트×4개 TZ matrix가
통과했다. `e06dd42b` 이후 현행 소스로 core-engine·api-gateway·workspace-ui·watch-bot-live-ui와
Compose 의존 이미지를 다시 빌드했고, 13개 healthcheck 서비스가 모두 healthy이며
`nxt-archiver`는 healthcheck 미정의 running임을 확인했다.

### 제출↔원장 fsync 사고창(B7+F5) — 완료

브로커 제출 성공과 잡 소유 원장 기록 사이에서 프로세스가 죽으면 실제 체결을 잡과 매칭하지
못한다. 제출 intent 선기록·즉시 order id 결합·재기동 주문이력 유일 대사를 S1-3에서
구현했고, 미결/모호 intent는 재전송과 fill source를 fail-closed한다. 원출처(오프라인 아카이브): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/improvement-plan-wallstreet-review-20260629.md`,
`jobs-archive-20260828-consolidation.tar.gz::docs/jobs/todo/consolidation-workorder-20260824.md`
S9/S1-3.

## 데이터·런타임 후속

### W3 consumer miss 자동 승격 운영 — 완료 (BL-1, 2026-09-03)

다음 provider-local run의 승격 직전 equity cohort 151건(`completed 32 / failed 55 /
new 23 / queued 40 / running 1`) snapshot을
`data/core-engine/candle-ingestion/promotions/20260903T071026Z-equity_kr-before.json`
(SHA-256 `afb55055189a059dbca4fa3fc239a1ca86185a2d104eb9565de35bcc39c381cf`)로 확정했다.
전체 `consumer_store_miss` 169건의 종결 전 원장은 `completed 46 / failed 122 / new 1`,
물리 coverage 1,588,942행, span/target 충족 각 46건, required start 160건·end 13건,
internal gap 4,216건(요청별 0=47 / 1~10=40 / 11~100=82), missing range 121건
(요청별 0=49 / 1=119 / 복수=1)이다. 전체 정보는
`data/diagnostics/operations/w3-closeout-pre-restart-status-20260903.json`
(SHA-256 `d6256d53f59fa8b6e9a944166e0ed48ad735be0913fa86fccad798207d0e368a`), 요청 원장은
`w3-closeout-pre-restart-ledger-20260903.json`
(SHA-256 `b61f4f38e7b5e133296a482e75e0cdb4ac6aa50d5be625b29fd1a9c32ec8e3cd`)에 불변 보존했다.

실패 122건은 `coverage_unattainable` 59, coordinator identity 불일치 57, strict 격리 7,
coordinator stop 1, `provider_no_data` 2로 분류했다. identity 불일치는 coordinator·core
동시 재배포 후 60초 host firewall refresh보다 core 자동 승격이 먼저 실행된 순서
결함이었다. 배포 경로를 `coordinator 단독 교체 → 현 container firewall healthy 확인 →
전체 교체`로 고정했고 실배포에서 이 순서와 15/15 healthy를 확인했다.

사전 증거에서 확정한 57 `request_id`만 checkpoint restart를 각 1회·11초 간격으로
실행해 57/57 `affected=1`, `state_authority=e_ctl`을 받았다. 사후는 completed 1 /
failed 2(신규 coverage terminal) / running 1 / queued 53, 구 identity 오류 0이며, 사전 비대상
실패 69건은 원장 객체가 모두 불변이다. 즉 broad `all`/`asset` scope로 오재개할
수 있었던 다른 resumable 8건과 비재시도 terminal을 건드리지 않았다. 사후 전체 정보는
`w3-closeout-post-restart-status-20260903.json`
(SHA-256 `aa947c25bfaba29c5d696f17a4461d1b69be2504fffda4ed0f7a17b3e95ccf03`)로 보존했다.
이 항목의 완료선은 큐 성공이 아니라 정본이 정한 관측 종결이다.

### W4 선택 시장·세션 평가 엔진 확장 — 대기

W4는 여섯 평가 시점의 저장/실행 차단과 사실 일치 문구까지 완료했다. 살아 있는 확장은
`session_open/session_close`가 KRX 09:00/15:30 기본 경계만 보지 않고 잡이 고른 시장·세션과
국장/미장 계약 JSON의 실제 경계를 읽도록 하는 엔진 작업이다. 진입 트리거·청산/위험관리의 기존
의미, ET DST, 선택 세션 축을 함께 고정하는 별도 정본 계획 전에는 착수하지 않는다.

### 미장 1분봉 universe·depth 확대 — 결정 대기

현행 canonical candle-store의 미장 1분봉 소비는 25종목 한계가 있어 2차 E3 전환에서 확대를
제외했다. 확대 전 대상 universe, 요구 depth, LS 호출/야간 실행 예산, coordinator 우선순위,
coverage 완료·`coverage_unattainable` 판정과 기존 FIFO의 공존 방식을 먼저 결정한다. 소비자는
계속 candle-store/E1 store-miss만 사용하며 동기 broker fallback을 되살리지 않는다.

### improvement-plan 재분류 원장

원출처(오프라인 아카이브): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/improvement-plan-wallstreet-review-20260629.md`,
`jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/todo-docs-review-20260823.md`,
`jobs-archive-20260828-consolidation.tar.gz::docs/jobs/todo/consolidation-workorder-20260824.md` S9.

- 완료: A1~A7, B1~B8, C2~C9, D1~D6, E1~E7, F1~F6, G1~G7, H1~H4.
- 폐기: C1.
- 완료: B7+F5(제출 intent를 외부 호출 전에 fsync하고 broker order id 결합·재기동 유일
  주문이력 대사·모호 시 재전송 차단까지 S1-3에서 구현).
- 2026-08-29 Codx가 남은 위험·집행·관측·백테스트·학습·유니버스·장기보유·UX·데이터
  품질/PIT 항목을 §4 계약대로 구현했다. 구현 완료와 다음 실제 시장 세션에서만 가능한 LS
  프레임 관측은 구분한다.

### 미장 분봉·스토어 후속 — 진행

2026-08-26 P1에서 과거 500+100/600 일 중단 의미를 폐기했다. schema v1
`nightly-candle-budget.json`은 당시 실행의 불변 감사자료로 동결했다. 현 LS REST caller는
`ls-coordinator`의 중앙 `/v2/execute`가 TR별 slot·우선순위 lane·실패 circuit과 실제 HTTP를
소유하고 append-only `ls-request-ledger.jsonl`에 grant→send→terminal을 함께 기록한다.
야간 F4→W2는 repair-operator HMAC으로 이 경계를 사용하고 schema v2
`ls-repair-checkpoint.json`에서 재개한다.
수동 기본 600과 U0 update/deepen 2,000/10,000을 포함한 숨은 call-count 종료조건은 제거하고,
유한 work queue·coverage bottom·durable cursor 및 상태 기반 runaway circuit로 바꾼다.
실제 P2 재개 순서는
F4 error 2 → W2 잔여 1,910 → U0 coverage queue이며, 외부 복구는 04:00~08:00 KST 창에서만
시작한다.

- U0 코드·원장·P5·첫 예약 실행 완료: completion 48,912건의 compact snapshot+journal 무손실 이관,
  update status/부팅 재개/94일 seed까지 반영했다. 2026-08-25 AAPL·AMD 40콜 probe에서
  g3203의 과거 `edate` 존중을 확인해 `deepen_past_edate_supported=true`로 판정했다. 백필과
  딥닝은 같은 실행 락을 쓰며 실제 시작 여부와 `running`을 상태 API에 표시한다. 8/26 당시
  실행에는 U3 500콜+05:30 KST 딥닝 100콜을 사용했다. 이는 역사 실행 스냅샷이며 현행 기본
  quota가 아니다. 8/26 05:00 정규 증분은 353콜·186 legs·
  오류 0으로 05:06에 끝났고, 05:30 딥닝은 실제 요청 100콜 상한을 정확히 소모해
  05:31:49에 오류 0으로 끝났다. 분봉 최고 시각은 probe 2종 AAPL·AMD와 신규 5종
  AMZN·AVGO·DIA·GE·GOOGL의 7종에서 전진했고 `truncated`·`errors`·
  `deepen_bottomed` 오판은 0건이다. 딥닝·백필·증분의
  core-engine 상한은 성공 페이지가 아니라 0행·throttle 재시도를 포함한 실제 LS 요청 수를
  원자 계량하며, 상한 직전 `truncated+0봉`은 역사 바닥으로 잠그지 않고 다음 런에 재시도한다.
- U1·U2 완료: 게이트웨이 `usMinuteCandles` 로컬 CSV+피드 병합, 콜드 1m 미적재 오류 구분,
  stale-store BUY 차단, 미장 update status와 부팅 증분 재개를 반영했다. LS 호출은 늘지 않는다.
- U3-1 완료: 008500 무손실 격리·재유입 차단·root 실행 후 0644 권한 회복.
- U3-2~4 진행: W2는 8/26 첫 자동 실행에서 297건을 시도해 295건을 추가 수리했고,
  누적 361/2,271 code-day·잔여 1,910건이다. LS 거래건수 초과 2건은 완료에 넣지 않아
  다음 야간에 재시도한다. F1 잔여 11종은 전건 복구 완료했다. F4는 누적 201/203건을
  판별해 공식 NXT 거래량과 정확히 같은 38건만 교체했고, fresh LS 거래량이 다른 163건은
  보존했다. 거래건수 초과 오류 2건은 `examined`에 넣지 않아 다음 야간에 재시도한다.
  8/26 신규 보존 86건은 rejected sidecar 86개와 원장 SHA-256이 전건 일치했다. 판별
  201건을 durable cursor로 건너뛰고, 새 근거가 있을 때만 `--retry-rejected`로 재검사한다.
  보존 77건의 NXT 일봉은 공식 거래량과 69건 일치·8건 상회해 역사 분봉 결손임을 독립
  확인했다. 다음 불일치 응답은 정본을 덮지 않고 rejected sidecar+SHA-256으로 남긴다.
  8/25에 이미 보존 판정한 77건은 sidecar 도입 전 실행이라 fresh 원문이 남지 않은 시효
  사실이며, 현행 코드 결함이나 복구 가능한 원문으로 보지 않는다.
  네트워크·파싱 오류는 판별 완료로 잠그지 않고 다음 야간에 다시 시도한다.
  `run-nightly-candle-repairs.sh`는 04:00 KST에 F4→W2 순으로 실행하고 schema v2 checkpoint로
  durable cursor를 승계한다. 정상 작업량 quota나 같은 날 재실행 차단은 없고, operator가
  명시한 경우에만 run-specific call guard를 적용한다. 기본 안전장치는 유한 목록·cursor·
  무진전/반복·연속 오류·벽시계다. 예산 JSON 손상·필수 counter 유실·state rollback·원자 쓰기 실패는 LS
  client 생성 전에 rc=6으로 닫는다. 8/27 04:00에는 구 워커와 승계기 상한 계약 충돌로
  0콜·rc=2가 발생하고 checkpoint가 `running`에 고착됐다. 수동 reconciliation으로 운영
  checkpoint를 `idle/worker_error`로 정합 복구했고, 하위 워커 오류도 공통 finalize를 거쳐 원래
  rc를 반환하며 다음 실행 continuity를 허용하는 회귀를 추가했다. 복구된 원장은 run
  `20260826T190001Z-3884661`, 시작 `2026-08-27 04:00:01`, 갱신 `11:29:19`, F4 counter
  `406→406`·seen 201, W2 `363→363`·완료 361, `calls_this_run=0`, worker rc=2,
  v1 audit SHA-256 `920fcbe2fa1e991b1ee01c504f8aff0bf0f530db647f36839ca3c7c53ac64ad9`다.
  파일에 남은 `runaway_max_calls=10000`은 이 실패 런의 역사 필드이지 현행 runner 기본값이
  아니다. 자동 실행인 것처럼 `nightly-candle-repairs.log`를 꾸며 쓰지 않았다. 사용자
  crontab에 다음 창 자동 재개를 설치했고, sudo 승격 전 실패도 사용자 소유
  `nightly-candle-cron.log`에 남긴다.
  8/28 04:00 실전은 run `20260827T190001Z-321483`으로 이전 run을 정확히 승계하고
  `04:35:52`에 `idle/checkpoint`로 종결됐다. F4는 203/203, W2는 이번 1,910건 중
  1,902건을 수리해 당시 누적 2,263/2,271이었다. 잔여 8건은 모두 t8452 HTTP 200
  `rsp_cd=00009`("해당 자료가 없습니다")이며 기존 분봉과 cursor는 보존됐다. 이 중 양수
  일봉이 있는 6건 때문에 00009를 전역 정상 빈으로 바꾸지 않는다. 종목 lifecycle/정지와
  후보 생성 규칙을 재판정하고, 공식 의미가 같은 경우에만 LS t8412를 coordinator
  `repair-w2` 최소 허용목록으로 추가해 8건 one-shot 보조 복구한다. KIS fallback은 금지하고,
  근거 있는 보존과 실제 수리를 분리하며 `source_unavailable`은 U3 완료에 넣지 않는다.
  정확한 8건·행 수·일봉 근거·완료선은 `post-u3-closeout-20260828.md` §3.4~3.5가 정본이다.
  Claude 재검토에서 현행 F4가 공용 client 때문에 `repair-w2` caller로 기록된 사실과
  `00000+빈 블록` 분기 보강은 수용했다. 다만 `repair-f4`는 이미 같은
  `repair-operator` HMAC principal/background 허용에 포함돼 새 secret map은 필요 없고,
  F4 203/203이라 다음 8건은 W2만 발신하므로 caller 라벨 정리는 one-shot 선행조건이 아니다.
  t8412도 카탈로그 실재·1/s만 확인됐을 뿐 t8452(K)와 의미 동등성은 미증명이라 포털 대조 전
  fallback을 열지 않는다. 2026-08-28 공식 필드 명세 재대조에서 두 TR의 KRX 날짜·시간·OHLCV·
  연속조회 계약과 1/s가 같고 t8412만 거래소 필드 없는 KRX 전용임을 확인해, 동결 6건에만
  보조 경로를 구현했다. 새 t8412 capability는 `repair-w2 + background`에만 허용하고 다른
  repair/probe/app caller에는 명시 거부한다. KRX 공식 OHLCV 불일치·짧은 분봉은 원본을
  보존하고, `00000+0행` 또는 정확한 자료 없음은 `source_unavailable`로 잠가 매일 재호출하지
  않는다. W2 fixed와 preserved는 별도 cursor이고 nightly checkpoint도 resolved와 unavailable을
  분리한다. 기존 repair caller의 broad 비주문 TR 권한 축소는 U3와 분리해 2026-08-29
  `OPS-LSAUTH-1`에서 완료했다. repo-wide 실행 소비자를 재대조해 `repair-f1→t8451`,
  `repair-f4→t8452`, `repair-w2→t8412/t8452`, `repair-f6→t8451`의 exact background matrix와
  caller 간 교차 음성 회귀를 배포했다. 죽은 `us-backfill` 호환 principal은 제거했고 두 probe
  caller는 WS token만 허용한다. F6의 오표기 caller도 `repair-f6`로 교정했다.
  8/28 오후 정적 보강에서 생성기·F4·W2의 timestamp/OHLCV 파싱을 공용 fail-closed 계약으로
  합쳤다. 목표일 D행의 물리적 부재·귀속 가능 손상·귀속 불가 손상·중복을 분리하고 strict
  JSON만 발행한다. 로컬 손상은 LS 발신 0의 `store_data_invalid`, provider 손상은 raw sidecar와
  2회 유계 재시도 뒤 `provider_payload_invalid`이며 nightly checkpoint가 두 상태를 별도 표시한다.
  첫 payload 오류 뒤 closeout 근거가 사라져 t8452로 역행하던 재개 결함도 disposition 영속화로
  막았다. 운영 plan/state/baseline/v1은 불변이고 다음 실제 창은 계속 8/29 04:00 KST다.
- U3-5 완료: 문서의 `etp_bydd_trd` 오기를 실제 KRX `/etp/etf_bydd_trd`로 바로잡아
  3일 대조를 종결했다. ETF 일봉 초과분은 정규장 1m=KRX 공식인 표본 전건과 대비되는
  장외 포함분이라 보존한다. 국내 마스터는 4,368→4,387종으로 갱신했고, 신규 KOSDAQ
  10종은 t8451 10콜로 기존 파일 덮기 없이 271행을 생성했다.
- U4 진행: W/M/Y 현행 유지 주석과 저장 구조는 반영했다. work-ledger의 최종 실물 수치는
  야간 F-트랙 실행 후 확정한다.

2026-08-25 야간 예산은 P5 40 + F1 281 + F6 10 + F4 203 + W2 66 = 600콜 전량을 썼다.
F1 최초 130콜은 쓰기 권한 오류 뒤 저장되지 않은 비용이므로 네 실행기에 사전 쓰기 권한
게이트를 추가했고 이후 실행도 같은 쓰기 전 fail-closed 계약을 유지한다.

2026-08-26 첫 무인 U3의 F4 203콜+W2 297콜=500콜과 첫 무인 U0 100콜 hard cap은 당시
실행의 사실로만 보존한다. 2026-08-27 U0는 run-specific guard 10,000 아래 실제 402콜을 써
`done=25/25`, `errors=0`, `budget_left=9598`, `stopped_because=finished`로 끝났다. 이 10,000도
일 quota가 아니며, 현행 코드·스케줄은 생략 시 call-count guard 없이 중앙 background lane에서
유한 work queue/source bottom까지 진행한다.

### 국장 일봉 재절단 의심 — 완료(오프라인 폐기 판정, 2026-08-26)

`candle-store.bak-20260730/krx/D`와 현행 `candle-store/krx/D`의 6자리 주식 코드를 전수
대조해 백업 첫 봉보다 현행 첫 봉이 늦은 후보를 42건 재도출했다. 원래 원장에 적힌 40은
확정 훼손 수가 아니라 이 중 **현행 첫 봉이 KIS 코스닥 마스터 상장일과 정확히 같은 40건**을
행 수만 보고 의심한 개수였다. 이 40건의 백업 선행분은 코넥스/이전 시장 생명주기이고,
현행 상장 축에 다시 붙이면 시장 문맥이 섞이므로 전건 폐기한다.

나머지 `036220`과 `101970`도 확정 훼손이 아니다. 백업은 각각 2016-05-04→2024-03-13
(2,870일), 2015-03-16→2025-03-28(3,665일)의 장기 공백 뒤 현 마스터 상장일에 다시
시작한다. 현행 파일은 각각 2018-06-21, 2020-06-08부터 이어져 백업보다 오히려 중간
생명주기를 더 많이 덮고, 현행 첫 봉 이후 백업 timestamp 누락은 두 종목을 포함해 42건
전체에서 0건이다. 이전 법인/시장 구간을 prepend할 근거가 없어 이 둘도 폐기한다.

- 후보 42 · 확정 수리 0 · 폐기 42(상장 전환 40, 이전 생명주기 2).
- F1 확정 11종과 중복 0, A5의 깊이 커버·절반 행수 가드와 락 아래 축소쓰기 거부 회귀 존속.
- 재현 명령: `python3 scripts/audit-daily-recut-candidates.py`(읽기 전용, 외부 호출 0).
- 판정 대상 40: `037030 041920 050860 058970 059120 063760 065370 084650 092870 094360
  122640 123010 124500 142760 148250 149980 156100 173130 180400 185490 186230 189330
  197140 198940 203450 219750 220100 220180 225220 226400 228760 234100 239890 253840
  256940 270660 277880 279600 302550 314130`.

따라서 D1의 fresh LS 재검증·백필 대상은 0건이고, 일괄 t8451 덮어쓰기는 실행하지 않는다.
이 항목은 J3 전 승계를 완료했으며 외부 호출 승인도 소모하지 않았다.

### 국장 증분 장기 실행·KRX/NXT 공유 락 — 원인 판정 완료, 정책 개선 대기

8/26 사후 대조에서 KRX는 8/25 16:10:05~8/26 00:58:28 KST에 4,387종×`D/1m`=
8,774 task를 직렬 처리했고 8,204개 파일을 실제 갱신했다. 전날도 16:35~23:57에 진행됐고
모듈 헤더에는 KRX 런이 다음날 약 03:10까지 갈 수 있다는 기존 실측이 이미 있다. 따라서
원인 미상·이례적 정지가 아니라 대량 task, LS 전역 pace와 네트워크 왕복에 따른 현 설계의
정상 범위 장기 실행으로 판정한다.

NXT 20:30 예약은 단일 `UPDATE_RUNNING`과 `_update.json` 때문에 KRX 종료 뒤 01:00에
시작했고 02:44에 2,000/2,000·오류 0으로 끝났다. 다음 개장과 04:00 U3를 넘기지 않아
데이터 결함은 없다. 락만 분리하면 두 런이 같은 진행 파일을 덮고 LS 전역 pace도 경합하므로
금지한다. 앞으로 우선 실행이 필요해지면 venue별 진행 원장과 KRX 일시정지/NXT 우선 실행을
한 설계로 도입하고, 그 전에는 종료 시각이 04:00 또는 다음 개장을 넘는지만 감시한다.
따라서 `OPS-LSLOCK-1`은 현재 실행이 막힌 구현 과제가 아니라 침범 증거가 생길 때만 여는
dormant contingency다. 발동 전 락 분리는 개선이 아니라 공유 cursor와 유량 경합을 만드는
회귀로 취급한다.

2026-09-03/04 sweep 말미 재확인에서도 KRX는 23:02 KST terminal, 뒤이어 시작한 NXT는
01:26:27 KST에 2,000/2,000으로 terminal이었다. NXT의 오류 11·일봉 결손 22는 위 BL-2
convergence 게이트에 남기되, 종료가 04:00과 다음 개장보다 앞서므로 OPS-LSLOCK의 시간
침범 조건은 성립하지 않는다. 따라서 이 contingency는 계속 dormant이고 락 분리는 열지 않는다.

### 8/26 첫 예약 판정 전 재배포 동결선 — 해제 완료

core-engine은 04:00 U3과 05:30 U0 첫 예약 실행의 실물 판정이 끝날 때까지 재생성·재배포하지
않았다. 당시 `wait_until_next_kst_hhmm` 대기 중 재배포하면 다음 발화가 8/27로 밀릴 수 있었기
때문이다. 8/26 실행의 역사적 U3/U0 guard와 progress를 확인해 08:04 KST에 O4를 해제했다.
이 동결선과 100콜 값은 현행 정책이 아니다.

원출처(오프라인 아카이브): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/work-ledger-desk-data-20260817.md`,
`jobs-archive-20260828-consolidation.tar.gz::docs/jobs/todo/consolidation-workorder-20260824.md`
U0~U4.

### W/M/Y 진행 버킷 — 완료(현행 유지, 재론 조건부)

W는 금요일, M은 월말, Y는 12월에만 확정 저장한다. 진행 중 상위 버킷은 의도적으로
스토어에서 정체시키고 라이브 오버레이가 화면을 메운다. 스토어 직독 소비자가 상위 timeframe을
쓰기 시작할 때만 다시 논의한다. 원출처(아카이브 대상):
`jobs-archive-20260828-consolidation.tar.gz::docs/jobs/todo/consolidation-workorder-20260824.md`
U2/U4, 사용자 결정 D⑤.

### beta/alpha 런타임 지표 — freshness 후속 수리 완료

기존 `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/codex-beta-alpha-runtime-series-design-20260818.md`를 중복 문서 없이 정본화했다.
벤치마크 수치는 LS에서 가져온다. 국장은 t8409 분봉·t8429 일주월을 쓰고, 미장은
LS `t3518`이 이름과 달리 일/주/월/분/틱 지수 시계열과 연속 cursor를 주는 것을 확인했다.
S&P 500·NASDAQ Composite 각각 120 일봉 실측도 통과해 ETF 대체는 필요 없다.

Codx 권고안인 시장별 자동 benchmark+같은 시장 override, alpha `rf=0`·비연율 봉당 %,
timestamp 교집합·forward-fill 금지를 2026-08-25 사용자 승인 뒤 구현했다. Rust graph/live/replay와
2026-08-26 P1에서 부분 seed가 있어도 LS 자기치유를 허용하도록 활성화 gate를 고치고,
국내 benchmark 갱신이 고정 30일 창을 반복하지 않고 저장 최신 KST 날짜를 포함한 증분
범위부터 요청하도록 수리했다. 일봉·분봉·부분 seed 회귀와 Rust 전체 회귀를 통과했다.
Rust backtester, Python 미리보기, LEAN codegen이 같은 population 공분산·분산 계약을 쓰며,
LS-only 지수 store·시장/세션 capability gate·실행 snapshot·룩어헤드 차단을 연결했다. 카탈로그의
`지원 예정` 배지는 해제했고 Python↔Rust↔생성 LEAN 공용 fixture가 `1e-9` 정합을 고정한다.

미장 t3518은 count 제한 경로라 국내의 고정 30일 재조회 문제로 일괄 분류하지 않는다.

원출처(아카이브 대상):
`jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/codex-beta-alpha-runtime-series-design-20260818.md`,
`jobs-archive-20260828-consolidation.tar.gz::docs/jobs/todo/consolidation-workorder-20260824.md` U5.

### live-only/mixed 전략 프리뷰 — 완료

사용자 승인안인 백엔드 명시 거부를 구현했다. Rust backtest와 `/api/strategy/execute`가 같은
live-only trigger 분류를 사용하며, 프리뷰는 `quote_tick`·`order_fill`·`position_closed`가
하나라도 있으면 종목·candle·feed·LS를 읽기 전에 구조화 오류와 전체 트리거 목록을 반환한다.
builder state·저장 strategy와 단일·혼합 회귀를 함께 고정했으며 실제 라이브 watch-bot 사건
처리는 막지 않는다. 개선 로드맵 D3(신뢰도→사이징)와는 별개다.

### 국장 전종목 스크리너 의미 정합화 — 완료

`@KR` global과 `@KOSPI/@KOSDAQ` local qualified pool을 분리해 상대 시장 급등이 시장별
후보를 잠식하지 않는다. 기준선은 프로세스 첫 관측가가 아니라 LS 통합체결 프레임의
`open/opentime`이며, producer의 결정적 rank·finite score가 정본이다. 기존 후보 배열은
유지하고 별도 metadata sidecar와 gateway `prefilter_details`가 criteria·시장/생산자 상태·
요청/실제 cap·qualified/selected/excluded/cut을 전달한다. 장외 0후보와 source unavailable을
같은 성공으로 표시하지 않는다. 미장 기준선과 전략별 일반 prefilter는 `ROAD-ALPHA-2` 범위다.

### fill capability 후속

2026-08-26 K0에서 Gateway·Rust provider 누락/unknown의 KIS 암묵 변환을 제거하고
`unavailable/fill_kind:none`으로 fail-closed했다. 주문·계좌 요청은 provider를 명시해야 하며
provider가 없는 기존 활성 잡은 자동 복구하지 않는다. U0의 구 run-specific 값 이월은 P1에서
수리해 매 실행 `total/periods/current/done/errors/stopped_because`를 초기화하고
`minute_oldest/deepen_bottomed` coverage만 보존한다. 종료 사유는 quota 표현 대신
`runaway_guard` 또는 실제 완료 상태로 기록한다.

#### KIS 최소화 구현 이력(상위 gate matrix의 증거)

이 절은 별도의 살아 있는 backlog가 아니라 상위 `KIS 최소화 2차 감사 후속` 판정의 구현
이력이다.

P1·K0과 K1~K3 구현·정적/회귀 검증을 완료했다. 2026-08-26 후속 수리에서 SEC build
`ContextVar` 전파·drain fail-closed·panel 409, TradingAgents 직접 SEC egress 차단,
KIS 체결통보 Approval allowlist와 광역 default-deny gate를 구현했다. 2026-08-27
2차 감사의 N1~N3·K00~K23·M1~M2 정적 수리도 완료했으며, 구조 종결을 막는 것은 코드가
아니라 위 독립 운영 게이트다. 일반 UI·NPS·지수·투자자·context·
TradingAgents·Rust/LEAN backtester·watch-bot은 `store/cache → LS → 공식 원천`만 쓰며
LS 결손을 KIS 또는 다른 세션으로 메우지 않는다. KIS는 명시한 주문·계좌·체결·주문 metadata와
generated/API explorer/MCP 수동 호출에만 남고 provider 누락·손상값과 KIS outbound의
`unclassified` origin은 네트워크 전에 fail-closed한다.

**2026-09-01 사용자 지시 예외(Codx 구현)**: 위 일반 원칙에서 데스크 투자자 수급
표면만 부분 철회했다. Gateway `market_data` origin은 GET+정확 path+TR가
`FHPTJ04030000`(0403 시장 누적), `FHKST644400C0`(0433 외국계 시간흐름),
`HHPTJ04160200`(외인/기관 4슬롯)의 client allowlist와 모두 맞을 때만 통과한다.
다른 KIS 시세·주문·계좌 권한은 생기지 않으며 배포 Go 트리의 유일 transport 파일도
architecture allowlist로 고정했다. 0403은 시각 이력을 주지 않으므로 KRX 코스피/코스닥
현재 스냅샷을 KST 장중 1분마다 shared 파일에 atomic 저장하고 재기동 때 같은 거래일을
백필한다. NXT/통합·KOSPI200 코드는 공식 예제 근거가 없어 기존 LS 축을 유지한다.
KIS 실패 시 같은 날 KIS 파일만 stale로 허용하고 LS 이력으로 출처를 바꾸지 않는다.
U3 종결 때 비활성화한 investor observer timer는 raw-stream 독자였고 producer가 아니므로
말단 급등과 무관했다. 직접 원인은 프론트 메모리-only 기준선과 feed 재기동/TTL 뒤 장중
이력 백필 부재였다. fixture/persistence/TZ/exact-query 회귀는 코드 커밋에 고정했다.

K2 의미 보존 수리로 국내 hero `t1102+t3320+t1926`, 국내선물 요약
`t2111+t2112+t2424`, 미장 hero `g3101`, 0404 일별 투자자 `t1665`의 실제 기준일을
배선했다. 소비 근거가 없던 `t8434` 다종목 현재가와 0440/0441의 죽은 KIS backfill·stale
cache 복원 표면을 삭제했다. 미지원 절대 매수/매도 수량과 `g3101`의 미지원 시가총액은
`unsupported`, 실제 장애는 `unavailable`로 구분한다. CFTC는 일반 bundle
cache/stale-only이며 명시 격리 refresh만 외부 접촉 원장에 남긴다.

현 coordinator 내부는 동일 cursor·5분 무진전·예상시간 3배 circuit, progress 시계 재기산과 정상
종결 progress 삭제, cross-run state rollback 검사, 50MiB/5세대/0640 원장 회전과 마지막
grant rate 복원, 대기 permit을 명시 거부하는 graceful shutdown, 모든 caller의 유계 지수
backoff+jitter를 갖췄다. Gateway/feed/Rust의 URL 누락은 fail-closed하고 t8451/t8452는
interactive와 background lane을 구분한다. 2026-08-27 후속에서 실제 send와 grant를 중앙
transport에 결합하고 REST 자격증명·egress를 coordinator 하나에만 남겼으며 v1 direct caller를
0으로 만들었다.
30초 trend recorder의 같은 종목 묶음 prod/paper 중복 읽기와 빈 config 기록도 제거했다.

K4의 국내 master는 LS `t8436`으로 전환했다. 2026-08-26 18:25 KST 실수집은 4,306종이고
ETF/ETN 1,537종을 보존했다. 현 Nasdaq Trader parity는 핵심 표본과 listing/routing 축 분리는
통과했지만 공식 지원 12,757종 대 현 KIS 공개 manifest 12,228종, 누락 739·초과 210,
ETF mismatch 365이고 LS 표본 observer도 미완이라 `blocked`다.
따라서 현 KIS 공개 US master는 OAuth 시세와 분리된 읽기 전용 임시 안전망으로 유지한다.
`otherlisted`에서 제외 중인 P 2,716·Z 1,613은 큰 설명 후보지만 P/Z를 상장거래소 `AMS`나
ETP로 일괄 재분류하지 않는다. Nasdaq Trader 원 `listing_exchange`와 LS의 별도
`broker_market/ls_exchcd` routing을 함께 보존한 shadow catalog를 만들고, 실제 P/Z/V·ETF·
클래스주를 LS trade tick으로 검증해 모든 parity gate가 통과할 때만 제거한다. TQQQ는 Nasdaq
상장이라 Z 표본으로 쓰지 않는다. LS `t8409` pagination/cache 비용은 KIS 잔존이 아닌 별도
효율 후속이다.

배포 직후 Gateway·core KIS 계측 baseline은 0이고 t8436/Nasdaq parity 실행 뒤에도 0을
유지했다. 2026-08-26 18:26:29~19:26:31 KST의 한 시간 자연 유휴 관측도 Gateway·core
KIS 전송이 각각 0건이었다. 이는 상시 자동 소비 제거의 동적 증거이며, interactive UI 전
표면을 직접 여는 동적 matrix까지 완료했다는 뜻은 아니다. P2 F4/W2/U0 실물 복구의 v2
정적·mock 검증은 끝났고, 2026-08-27 04:00~08:00 KST 자동 실행의 cross-run
checkpoint·실제 progress·중단 사유는 이 정본과 분리해 운영 원장으로 감사한다.
SEC는 post-U3, CFTC·Nasdaq은 통합 잔여 계획이 소유한다. 원 작업지시서는 2026-08-28
실행 권한을 끝내고 완료 근거로 이동했다.
원출처(오프라인 완료 원장): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/kis-minimization-workorder-20260826.md`.

### TradingAgents 0.3.1 후속

원출처(오프라인 완료 원장): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/tradingagents-0.3.1-followups-20260727.md`.

- Reddit F1a — **외부 시간 대기**. 사용자가 2026-08-28 Reddit Data API/API key 신청을
  완료했고 Reddit의 승인·자격증명 발급을 기다린다. 승인·발급 확인과
  `REDDIT_CLIENT_ID/SECRET/USER_AGENT` 제공 뒤 재개하며, 공개 `.json`·RSS 무인증 경로는
  승인 우회로 쓰지 않는다.
- ruff — **완료**. U3/J3와 기술적으로 독립이라 2026-08-28 선행 실행했다. 프로덕션
  `tradingagents/tradingagents`의 F+B 13건을 전건 수리했고 dev extra에 Ruff 0.16 minor와
  `F/B` 범위를 고정했다. `cli/`·`samples/`·`tests/`는 승인 범위 밖으로 분리하고 광역/per-file
  ignore는 두지 않았다. 전체 회귀는 1,095 passed·1 skipped·113 subtests다. UP/I와 CI 도입은
  0.3.1 병합 diff와 별도 운영 결정이라 이 완료 범위에 포함하지 않는다.
- F7 실런 관찰 4항 — **완료**. 2026-08-29 production run `12f0df69f097`
  (`000660.KS`, 실제 bundle, 정상 4-analyst, LLM 22회)에서 analyst 역할 경계, Bull 첫 턴의
  미래 Bear 주장 0건, `decisive_factor` 원자료 정합, `take_profit`·`price_target`·
  `time_horizon` 구조화를 모두 확인했다. 판정과 운영 artifact hash는
  `docs/tradingagents/ops-ta-f7-live-verdict-20260829.json`에 있다.

### 체결통보 주문활동 UI(S13) — 완료

신 데스크는 국장 `H0STCNI0`, 미장 `H0GSCNI0` 계좌 단위 체결통보 WS를 자동 재연결하고
주문번호로 주문 목록에 병합한다. `DeskOrderActivityPanel`이 미체결과 최근 주문/체결을
분리해 표시하고 체결통보 연결 상태, 이력 조회 실패, 정정·취소 확인까지 제공한다.
15~20초 주문 조회는 재기동·공백 대사로 남고 WS와 중복 체결을 만들지 않는다. 따라서 과거
“같은 마일스톤으로 묶을지” 질문은 현행 구현으로 해소됐다.
원출처(오프라인 아카이브): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/new-desk-kis-audit-20260803.md`, 세션 `3fbc8eef`,
`jobs-archive-20260828-consolidation.tar.gz::docs/jobs/todo/consolidation-workorder-20260824.md` S13.

### 원장 보수(S14) — 완료

2026-08-28 work-ledger 종결 주석에 TZ 4존 재대조, LS 컷오버 상시 KIS 시세 0·중앙 원장,
일봉 응답 범위 제한 `1dce127f`, gzip 전송 `e2f17f6b` 귀속을 기록했다. `61c11a38`은
미장 예약주문 능력 계약이라 두 수리 근거에서 제외했다. LS 소켓은 S8 완료를 유지한다.
원출처(완료 원장):
`jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/work-ledger-desk-data-20260817.md`,
`jobs-archive-20260828-consolidation.tar.gz::docs/jobs/todo/consolidation-workorder-20260824.md` S14.

### KRX 전구간 저장 무결성 감사(C5) — 완료

work-ledger의 C5는 폐기되지 않았으나 improvement-plan의 capacity C5와 ID가 충돌해 원장에서
빠졌다. `OPS-KRX-1A/1B`로 다시 식별한다. 2010년 이후 전수와 8,278콜·2일은 2026-08-17 당시
추산이지 현행 일 quota가 아니다. 1A는 외부 전수 없이 KRX 공식 제한·이용조건과 현재 worklist를
재산정하고 로컬 후보·예상 요청 수·dry-run manifest/hash까지 닫는다. 1B는 그 manifest를 검토한
뒤 필요한 공식 후보 확인만 durable cursor로 실행한다.
W2 생성기의 `partial_daily_missing`을 첫 입력 manifest로 삼되, 이는 **1m CSV가 있고 07-28
KST에 파싱 가능한 timestamp 행이 1~138개이며 정확한 UTC-day의 parseable D 행이 없는** W2
사고 지문 범위일 뿐 D 행 부재 전수가 아니다. 별도 로컬 전수 후보에서 D store 결손과 시장 이동·
상장폐지·재상장·코드 재사용을 구분하고, lifecycle로 확정한 결과만 `ROAD-DATA-1`에 승계한다.
정본: `remaining-work-consolidated-plan-20260828.md` §5.

2026-08-29 `OPS-KRX-1A`를 완료했다. 현행 KRX 약관은 2010년 이후·비상업·재배포 금지·키당
일 10,000회이고, 로컬 D 1,423만 행의 유효 거래일 4,100일×KOSPI/KOSDAQ 주식 2 API는
8,200건이다. plan `1340983c...`은 current master 4,306종, D 4,818파일, master 밖 역사 파일
512종, W2 범위의 D행 부재 `467930` 1건을 묶는다. 1B는 이 manifest만 gzip 원응답·hash·
SQLite cursor로 재개하며 store write는 0이고, 차이는 자동 교정하지 않고 lifecycle/quality
후속 입력으로 분리한다.

1B는 2026-08-29 13:07 KST에 `8,200/8,200` 요청을 종결했다. official 3,677코드·
9,218,113 code-day, exact OHLCV 4,873,372건, local invalid 0건이며 store write는 0이다.
결과는 `data/operations/repair-ledger/ops-krx-result.json`에 있다.

### LS 투자자 실시간 계약 U2/U3 — U2·U3·U6/U7 종결

2026-08-28 Codx가 외부 발신 없이 Redis 당일 6개 series를 재대조했다. KRX는 시장별
532개(`08:45:30.01~18:10:30.01`), NXT는 649/646개, 통합은 각 649개
(`08:00:30.01~20:10:30.01`)였고 slot 12종은 한 형태로 일치했다. `0009/0010/0099`는
0이 아니라 **관측 안 됨**이며 하루 최대 649가 720보다 작아 보존 상한을 유지한다. 이로써
U6/U7은 완료다. U3는 분 단위 last-wins series와 마지막 raw 한 건만 남아 같은 초 원 프레임을
소급할 수 없고, U2는 같은 label의 독립 공식 수량을 보존하지 않아 자기 대조만 가능하다.
U2는 독립 공식 원수량이 없어 새 REST fan-out으로 자기검증하지 않고 금액 전용 UI를 유지하는
`미확정 보존`으로 종결했다. U3는 2026-08-31 09:05~09:20 KST에 기존 WS 원문
`md:investor:raw-stream`만 읽어 BMT/NBT/UBT 코스피·코스닥 여섯 target 각 30건, 총 180프레임을
관측했다. 외부 REST·추가 LS 구독은 0건이고 뒤 2자리는 전건 `01`이었지만 같은 target·HHMMSS 안의
변화를 관측하지 못해 단위는 증명되지 않았다. 따라서 뒤 2자리를 추정하지 않고 앞 6자리 HHMMSS만
소비하는 계약으로 U3를 종결했으며 observer timer는 비활성화했다. 결과는
`data/diagnostics/operations/ls-investor-u3-observation.json`에 있다.
정본: `remaining-work-consolidated-plan-20260828.md`의 `OPS-LSINV-1`.

## 외부 관측 게이트

### FOMC dissent — 완료

유효 관측 **7/7**(ET 2026-08-20~26, 최신 `2026-08-26T20:30:44Z`, lateness 44초)을
충족했고 사용자가 2026-08-27 다음 입장식을 승인했다:
`every child(two-sided AND depth≥5 AND (absolute spread≤0.10 OR relative spread≤0.50)
AND (OI≥100 OR 24h volume≥10))`. child 하나라도 실패하면 event 전체를
`unavailable/market_found=true`로 두고, analyst에는 midpoint가 아니라 bid/ask 구간을 공개한다.
2026-08-27 Codx가 이 admission, child 전체 억제, 최신 admitted immutable snapshot 재사용을
구현했다. 일반 bundle은 이를 위해 Kalshi를 세 번째 호출하지 않으며 mock·context·
TradingAgents·frontend 회귀를 통과했다.
원출처(오프라인 아카이브): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/fomc-dissent-observation-and-admission-20260820.md`,
`jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/kis-minimization-impl-audit-20260826.md` §14.6.

### Kalshi/Polymarket cross-venue — 완료

Gamma/CLOB 공유 circuit은 분리했고 Gamma의 유효한 좁은
two-sided BBO midpoint, last trade, Yes outcome price 순서로 열화 값을 제공하되 각각
`gamma_bbo_mid/gamma_last_trade/gamma_outcome_price`, `degraded_price=true`를 표시한다.
Kalshi BBO를 primary로 유지하고 Kalshi↔Gamma를 현행 제품 비교 경로로 완성한다. 현
`_fetch_topic_venues`의 한 build Kalshi→Polymarket 연속 수집을 paired fetch로 사용하되 각 venue
`fetched_at` 차가 60초를 넘거나 없으면 비교기가 스스로 disabled한다. 같은 FOMC event와
target-range/EFFR 기준, bucket/반올림, 정산 발표처·
만기 시각의 구조적 equivalence를 통과하면 `comparison_status=available`,
`comparison_quality=gamma_derived`로 제공한다. 숫자·quality·degraded 표기는 한 typed object로
소비해 품질 필드가 빠지면 수치도 렌더/프롬프트에 들어가지 않게 한다. CLOB 정상화는 완료 게이트가 아니라 나중의
`clob_bbo` 품질 상향이다. 지역 제한 우회, Gamma=CLOB 99.9% 동일 주장, Goldsky 체결을 resting
BBO로 대체, ZQ `100-close`를 FedWatch 회의별 확률로 부르는 처분은 금지한다.
사용자 결정에 따라 CLOB 451 기능은 위 Gamma 파생 가격 경로로 대체 완료했다. CLOB 200이나
Gamma 재검증을 완료 조건 또는 외부 대기 작업으로 다시 열지 않는다. 2026-08-29 Codx가 이를
`Gamma 451` 게이트로 재개방한 문서는 정본 오류이며, 현 완료 판정과 별도 실행계획의 최신 사용자
정본이 archive의 구 `EXT-POLY-1` 지시보다 우선한다.
원출처(오프라인 아카이브): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/prediction-market-cross-venue-comparison-20260820.md`,
`jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/us-sources-remaining-20260820.md`.

### SEC ticker-map·TradingAgents 공식 재무 복구 — 완료

2026-08-26 02:06:07 UTC의 NVDA financials 요청에 이어, K2 US market 검증이 scope 밖
statement history를 무조건 조립하던 결함 때문에 09:32:51 UTC ticker-map 요청 1회를 보내
403을 받았다. 둘 다 격리된 W2가 아니므로 유효 실패 횟수에는 넣지 않는다. 후자의 직접
원인은 수리했고 panel의 암묵 full-bundle warm도 제거했으며, 재배포 뒤 동일 market 요청에서
SEC 감사 원장이 증가하지 않음을 확인했다. 후속 테스트의 mock/망차단 행이 운영 원장에
섞인 문제도 임시 test data root로 격리하고 오염본 hash를 보존한 뒤 실제 1행/state로
복구했다. 이는 외부 접촉으로 세지 않는다.

2026-08-27 01:11:11.689708 UTC에는 정적 수리 배포 전의 기존 context-service를 소비하던
TradingAgents 일반 bundle이 ticker-map을 다시 보내 403을 받았다. 유효 W2는 아니지만 실제
`sent`이므로 기준점을 갱신한다. 이 사고로 프로세스 메모리 backoff만으로는 재기동과 probe
대기를 지킬 수 없음을 확인해, 실제 state를 읽는 persistent recovery admission을 추가했다.
잠긴 동안 일반 bundle은 전송 전에 cache/unavailable로 끝나고, 24시간 뒤 유효 maintenance
build만 여러 SEC 단계를 이어가며 최종 panel 판정 성공 뒤에만 잠금을 푼다. 다음 probe의 최속
시각은 **2026-08-28 01:11:11.689708 UTC / 10:11:11.689708 KST 이후**이며 마감이 아니다.

2026-08-28 Codx 운영 판정: focused mock/control 10건과 worker/replica=1·active build 0·
maintenance inactive·state↔audit anchor 일치 preflight를 통과한 뒤, 서버 고정 `MSFT`
financials one-shot을 새 nonce로 정확히 한 번 실행했다. 실제 SEC `sent`는
`2026-08-28 02:29:02.874466 UTC / 11:29:02.874466 KST`의 `ticker_map` 한 건이고 HTTP 403
`http_error`로 끝났다. submissions/companyfacts 요청과 ticker map·CIK·재무 artifact 생성은
0건이므로 TradingAgents 공식 재무 복구와 안내문 해제는 실패다. nonce는 소비됐고
maintenance lease·active build는 정리됐으며 `recovery_probe_required=true`와 일반 bundle의
발신 전 차단은 유지된다. 같은 날 두 번째 probe는 실행하지 않으며 다음 최속 시각은
**2026-08-29 02:29:02.874466 UTC / 11:29:02.874466 KST**다.

이 판정 뒤 사용자가 동일 ticker-map URL을 Chrome에서 열어 유효 JSON을 확인하고 1회 원인
진단을 명시 승인했다. `c2177279`의 첫 내부 제어 호출은 tagged build 누락으로 앱 자체에서
차단돼 SEC 발신 0이었고, `db0b4cd5`에서 교정한 뒤 실제 ticker-map 한 건만 보냈다. 결과는
`2026-08-28 03:19:19.651366 UTC / 12:19:19.651366 KST`, HTTP/1.1, AkamaiGHost, 199ms의
403 `Request Rate Threshold Exceeded`였다. 선언형 UA 적용은 hash/길이로 확인했으므로 UA 누락은
원인이 아니지만 Chrome 성공과 공존해 공인 IP 전체 차단도 확정하지 않는다. artifact 0과
recovery 잠금은 유지했고 예외 anchor 설정은 제거했다. 다음 정상 안전 바닥은
**2026-08-29 03:19:19.651366 UTC / 12:19:19.651366 KST**이며, 그 전에 Chrome 성공 요청의
remote address·protocol·header/cookie를 민감값 없이 대조한다. 대조 없이 blind retry하지 않는다.

이후 사용자가 제공한 `sec-edgar-downloader` 5.1.0의 현행 전송을 소스 그대로 대조했다. 이
레포에는 browser spoof·cookie·403 재시도가 없고 `requests`·선언형 `{company} {email}` UA·gzip·
명시 Host와 프로세스 내 10 req/s 제한만 있다. 같은 exchange URL과 요청 형상을 적용한 승인
one-shot도 `2026-08-28 04:51:09.310900 UTC / 13:51:09.310900 KST`에 HTTP/1.1 403으로 끝났다.
따라서 레포가 존재하거나 다른 환경에서 성공한다는 사실은 우리 호스트에서의 우회 근거가 아니다.

마지막으로 자동 browser header를 끈 채 선언형 UA를 유지하고 TLS/HTTP negotiation만 Chrome과
호환시킨 revision `21f9092d`를 배포했다. exact-anchor full one-shot의 실제 발신은
`2026-08-28 05:06:04.464774 UTC / 14:06:04.464774 KST` exchange ticker-map 한 건이며,
HTTP/2·485ms·AkamaiGHost의 동일 403이었다. 첫 실패 뒤 동일 build의 재진입은 발신 전에 차단돼
endpoint sequence는 `[ticker_map]`, submissions/companyfacts와 artifact는 0이다. 별도 비SEC
확인에서 호스트와 컨테이너 공인 IPv4도 같았으므로 별도 NAT 공인 IP 가설은 배제했지만, Chrome
실제 HTTP/3·remote edge·header/cookie는 아직 미측정이다. recovery 잠금과 일반 소비자 차단은
유지하며 추가 probe는 하지 않는다. 영속 rate backoff까지 만족하는 다음 안전 바닥은
**2026-08-29 05:06:04.961234 UTC / 14:06:04.961234 KST 이후**다. 그 전에는 민감값을 제거한
Chrome HAR/Copy-as-cURL을 비발신 비교한다.

2026-08-28 05:41 UTC 후속 종결: 구 `MyTradingDesk better0101@naver.com` 대신
`MyTradingDesk choiks0515@gmail.com`을 선언한 표준 `requests` 경로에서 운영 one-shot의
ticker-map·MSFT submissions·companyfacts가 각각 HTTP 200이었다. ticker-map 10,391행,
AAPL/MSFT CIK, submissions/companyfacts artifact가 모두 유효하다. 최초 내부 verdict의 유일한
실패였던 `statement_groups=0`은 SEC XBRL 항목이 섹션 제목을 재접두하지 않는 형식을 parser가
놓친 제품 결함으로 확인해 수리했다. live cache의 현재 제표 3그룹·이력 18그룹·SEC markdown,
동일 origin 원장 3건을 대조한 뒤 외부 재호출 없이 gate를 열었다. anchor 제거·재기동 뒤에도
`recovery_probe_required=false`, persistent rate gate ready이며 TradingAgents financials
강제 bundle이 추가 SEC 발신 없이 정상 값을 소비한다. 따라서 위 14:06 기준 대기와 HAR 선결
처분은 폐기하고, 이후 갱신은 정상 캐시 TTL과 영속 1.1초 유량 게이트에 맡긴다.

2026-08-28 Codx는 추가 SEC 발신 없이 호출 경계 자체를 보강했다. 기존 프로세스 메모리의
0.25초 간격·10분 회로를 폐기하고, context-service의 모든 SEC HTTP를 `0640` 영속 state와
파일 잠금 하나로 직렬화했다. 기본 시작 간격은 1.1초이고 운영 설정은 1초 미만을 거부한다.
403/429는 최소 24시간(`Retry-After`가 더 길면 그 값), transport/5xx는 5초부터 최대 5분까지
지수 backoff하며, 예약을 실제 전송 전에 fsync해 재기동·동시 caller도 우회하지 못한다.
일일 호출량 상한은 두지 않는다. 이 수리는 다음 probe 시각을 앞당기거나 현재 recovery 잠금을
열지 않으며, 상태 API에 유량 게이트의 간격·차단·마지막 결과를 별도 노출한다.

2026-08-27 Codx는 이 감사에서 확정한 운영 제어면도 정적으로 완료했다. production
maintenance start/end와 one-shot은 별도 SEC ops secret을 timing-safe 검증하고 외부 응답에
lease token을 노출하지 않는다. nonce가 있는 one-shot이 health·worker=1·active build 0·drain·
state/audit anchor·시간을 선검사한 뒤 서버 고정 non-AAPL 종목의 `financials` 한 build만 열며,
허용 endpoint 순서는 ticker-map→submissions→companyfacts다. 판정과 lease end는 `finally`로
묶이고 잘못된 token/ticker/scope/nonce/순서/Archives는 전송 전에 닫힌다. audit rotation chain,
0640, atomic write+fsync, legacy reconciliation과 현재/rotation hash 증거도 구현했다. 일반
TradingAgents bundle 100건의 SEC `sent=0` mock, 구조 상태의 API→TradingAgents→UI 전파까지
통과했다. SEC 목적지 IP를 안전하게 고정할 수 없어 host ACL은 적용하지 않았고, 현 보장은
repo-wide direct caller 0과 context adapter 내부 admission에 의존하는 application-level이다.

실행 시 one-shot이 source-aware maintenance로 신규 register·refresher를 차단하고 inflight를
drain한다. detached full-bundle warm은 제품 코드에서 제거했으므로 다시 전제하거나 복원하지
않는다. operator-only one-shot으로 AAPL이 아닌 서버 고정 한 종목의 `financials` context build를
`force_refresh=true`로 한 번만 실행한다. 한 build에는 ticker-map→submissions→companyfacts의
여러 SEC HTTP leg가 있을 수 있으며 같은 build ID로 전건 계측한다.
성공은 `source_status.financials != empty`, 비어 있지 않은 `statement_groups`와
`statement_history_groups`, 안내문이 아닌 `markdown` 네 항목 및 5,000건 이상 정상
`company_tickers.json`으로 판정한다. 성공하면 정상 refresh와 소비자를 복구하고 TradingAgents
일반 bundle에서 공식 재무·다기간 history가 안내문이 아닌 값으로 흐르는지 확인하되 당일
  추가 정상 SEC-W2 probe는 실행하지 않는다. 승인된 1회 transport 진단도 recovery gate를
  열지 않으며, 실패하면 마지막 실제
`sent`에서 다시 24시간 기다린다. `sent`와 내부 backoff `skipped`는 분리한다.
원출처(통합 정본): `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/kis-minimization-impl-audit-20260826.md` §13~§14.
과거 감사 원문: `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/us-sources-status-audit-20260824.md`.

2026-08-26 Codx data-path 준비 판정: provider thread-pool까지 probe origin/token이 이어지고,
drain 실패 시 lease 미발급, panel 409, TradingAgents 직접 egress 0, mock 원장 격리,
KIS execution Approval allowlist 회귀가 모두 통과했다. 이 판정은 위 최속 시각을 앞당기거나
실제 SEC 성공이나 operator control-plane 완료로 간주하지 않는다. 상세 실행은
`post-u3-closeout-20260828.md` §6을 따르고, 감사 원문
`jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/kis-minimization-impl-audit-20260826.md` §13은 완료 근거로만 본다.

### CFTC NQ/ES 첫 refresh — 완료 (2026-08-29 08:40 KST)

일반 TradingAgents bundle은 CFTC TFF Futures Only의 fresh/stale cache만 읽고 만료만으로
외부 전송하지 않는다. 첫 refresh는 SEC-W2와 독립된 작업으로, `/api/ops/cftc/refresh`에
NQ 또는 ES·`confirm_external_contact=true`·`isolated_probe:` origin을 명시한 refresh만
허용한다. CFTC 공식 2026 schedule의 8월 28일 release는 15:30 ET이고 현 15분 publication
grace까지 반영해 **04:45 KST 이후** 처음 보낸다. 공식 `FinFutWk.txt` 한 GET을 exact
`209742` NQ·`13874A` ES가 모두 존재할 때만
원자 cache에 쓰므로, 이 한 번의 `sent`로 두 상품이 함께 채워지는 것이 계약이다. 즉시 다른
상품을 `allow_refresh=false`로 읽어 `cache_status=fresh`와 추가 `sent=0`을 확인하며 두 번째
상품 때문에 같은 release를 다시 받거나 fresh hit의 `skipped` 원장을 요구하지 않는다. 이는
SEC식 24시간·당일 두 번째 probe 금지가 아니다. transport/HTTP/두 행 불완전은 cache를 교체하지
않고, 두 행이 유효해도 예상보다 구 회차면 30분 만료 보존과 별개로 `publication_delayed`로
완료를 거부한 뒤 유계 재시도한다. 현 route가 이 짧은 만료를 `fresh/ok`와 구분하지 않는 표면을
`expected_as_of/received_as_of/publication_status`로 먼저 수리한다. 보고 기준일(`as_of_date`)·공식
발표 예정·실제 fetch·시장 세션 지연을 분리하고 raw long/short/OI와 분모가 명시된 파생비율을
함께 제공한다. 2026-08-29 08:40:15 KST NQ 격리 refresh 1건이 HTTP 200으로 exact NQ·ES를
모두 `as_of=2026-08-25`, `publication_status=ok`로 원자 갱신했다. 즉시 ES cache-only 검증은
`fresh/ok`였고 CFTC audit `sent`는 1→1로 불변이었다. 이 첫 refresh 운영 게이트는 종결됐으며
이후에는 다음 공식 release와 영속 publication/source gate가 갱신을 관리한다.

### Nasdaq Trader US master parity — shadow 구현 완료·다음 미장 tick 관측

공식 상장소와 국내 broker routing 시장을 한 필드로 합치지 않는다. Nasdaq Trader의 raw
ACT/CQS/Nasdaq symbol과 `listing_exchange` P/Z/V/A/N/Nasdaq, ETF/type을 보존하고 별도
`broker_market/ls_exchcd` normalizer를 둔다. shadow manifest에서 KIS-only/Nasdaq-only와
exchange/ETF mismatch를 전수 설명한 뒤 NAS·NYS·실제 P·실제 Z·V/IEX·클래스주 표본의 실제
LS trade tick과 round-trip을 확인한다. 이 전건이 닫히기 전 KIS 임시 US master는 제거하지 않는다.
listing/routing 분리와 전수 shadow manifest 구현은 완료했다. 기존 feed의 Redis tick만 읽는
observer를 2026-08-31 23:35 KST(10:35 ET)에 설치했으며 새 LS 구독이나 REST 요청은 만들지 않는다.
같은 날 23:55 KST 결과는 `captured={}`·범주별 pass 0·추가 LS 구독 0이라
`retry_next_us_session`이다. BL-6a는 이 기존 결과를 미완으로 판정하며 다음 관측은 배포 뒤 실제
미장 세션 항목으로 남긴다.

### Candle store 첫 전수 품질 관측 — crosswalk 완료·원본 ID 일부 미추적

2026-08-29 `ROAD-DATA-2` read-only monitor가 91,835파일·508,343,612행을 처음 전수했다.
확정 구조 경보는 음수 거래량 199행·음수 가격 4,414행·분봉 OHLC envelope 74행으로 합계
4,687행이다. 분봉 envelope는 KRX 52종목의 2026-06-08 09:37~09:44 KST 구간에 몰려 있고
2026-07-30 백업에도 동일 원값이 있어 이번 구현·배포 회귀는 아니다. 일봉 0가 8,543행과
일봉 envelope 32,901행은 생명주기·수정주가 축을 공식 원천과 대조해야 하는 검토 후보이며,
분봉 gap 1,410,316건도 무체결 분 누락을 구조 손상으로 단언하지 않는 coverage 후보다.
lifecycle jump 후보는 34,334건이다.

제품 store는 한 행도 쓰거나 합성하지 않았다. 일일 timer는 교정된 같은 계약으로 변화를
감시한다. 확정 4,687행도 공식 원응답·종목 lifecycle·조정축 없이 자동 수리하지 않으며,
후속은 `ROAD-DATA-1`이 원본과 대조해 code-day별 보존/격리/복구를 결정한다. 이는 monitor
구현 미완료가 아니라 첫 관측으로 생긴 데이터 보수 원장이다.

BL-6b는 동일 4,687행 합계가 유지된 마지막 ROAD journal의 보존 sample을 E-DQ
격리/복원 manifest에 exact `(path,timestamp)`로 대조했다. ROAD sample 상한 때문에 ID가 남은
274건은 274/274 조인됐고, 그중 60건은 authoritative 재조회 복원, 214건은 격리/절단 상태다.
미추적 4,413건(음수 가격 4,314·음수 거래량 99)은 원 journal에 행 ID가 없고 E-DQ 전에 음수
가격 후보가 162건 추가돼 사후 후보군에서 원본을 고를 수 없다. 추정 crosswalk와 새 store
write는 기각했다. 진단 manifest는
`data/diagnostics/operations/road-data2-edq-crosswalk.json`(SHA-256
`3f6cb4e586325c76e1ea9393318218d5bde52a0a05142ffb270352c849fa16f6`)이며 재현 도구는
`scripts/crosswalk-road-data2-edq.py`다.

## 문서 운영 규칙 개정(J4) — 완료

2026-08-25 사용자 승인 뒤 다음 문안을 `AGENTS.md`와 영구 문서에 반영했다.

1. 리팩토링 문서는 작업 중 `docs/jobs/todo`의 오프라인 문서로 유지하고, 종결 시 핵심 결과와
   살아 있는 후속만 `CHANGELOG.md`와 이 backlog에 반영한 뒤 jobs 원문을 오프라인 아카이브로
   묶는다.
2. 다른 세션의 작업지시서를 실행할 때 문서의 기준 해시와 현행 HEAD를 먼저 대조하고 전제가
   깨졌으면 실행 전에 충돌을 기록·보고한다.
3. 착수 전 `docs/jobs/todo`의 열린 계획서를 스캔해 같은 코드 표면의 상반된 지시가 있는지
   확인한다.

handoff 규약의 AGENTS 승격은 보류하고 아카이브 보존으로 갈음한다. 원출처(아카이브 대상):
`jobs-archive-20260828-consolidation.tar.gz::docs/jobs/todo/consolidation-workorder-20260824.md`
J3/J4와 사용자 결정 D⑥.

## N8 — 미장 거래소 코드 단일 정본화와 조회/주문 타입 분리 (2026-09-04 사용자 결정)

**발단**: "미장 주간거래를 버리면 오류가 줄어드나" 질문에서 갈라져 나온 별건. 주간거래 폐기는 효과가
없다고 판정했고(가드가 막는 것은 `closed`·`daytime`·`premarket` 셋이라 daytime 만 없애도 차단
13.5시간이 그대로다), 대신 실제 복잡도 원천이 거래소 코드임을 실측으로 확인했다.

**실측(2026-09-04)**: `BAQ|BAY|BAA|NASD"|NYSE"|AMEX"` 참조는 실제 코드 47줄 / 주석 9 / 테스트 18.
줄 수보다 중요한 것은 **독립 변환기가 11벌**로 흩어져 있다는 것이다 — Go 7곳
(`market_trends.go:821`, `overseas_broker.go:675`, `order_trid.go:162`, `symbols.go:792`,
`market_overseas_chart.go:259`, `portfolio_source.go:139`, `ls-market-feed/universe.go:315`),
Rust 4곳 (`watch_bot/market.rs:112`, `ls_api.rs:267`, `ls_overseas_chart.rs:332`,
`nasdaq_master.rs:251`). 두 언어에 걸쳐 각자 alias 표를 들고 있다.

**용도별 표기(규칙 15)**: 내부 `NAS/NYS/AMS` · KIS 주간 시세·조회 `BAQ/BAY/BAA` ·
KIS 주간 주문 본문 `NASD/NYSE/AMEX` · LS 차트 TR `81/82`(AMEX 가 NYSE 와 같은 칸으로 접힌다).

**AccountBroker 모듈화 때 왜 안 됐나(사용자 질문에 대한 답)**: `AccountBroker` 의 9 오퍼레이션은
라우트가 전부 `/api/domestic-stock/*` 국내주식이라 해외 거래소 코드는 범위 밖이었다. 해외는
`OverseasAccountBrokerMiddleware`·`brokerFor` 로 절반만 따라갔고 `overseas_broker.go:58`·`:233`
에 `switch provider` 분기가 남아 있으며, 변환기는 모듈 지역 헬퍼라 계약에 오르지 않았다.
**근본 이유**: 변환은 주문(범위 안)과 시세(명시 제외) 양쪽에서 쓰이는데 둘 다 그냥 `string` 이라
어디서 자를지 코드가 표시하지 않았다. 아래 2번이 그 이유 자체를 제거한다.

**작업 항목**

1. **거래소 코드 변환기를 단일 정본으로** — 11벌을 하나로. Rust 정본 + Go 생성물(`generated_*`)
   기존 방식 재사용.
2. **조회 코드와 주문 코드를 다른 타입으로** — 뉴타입/enum. `BAQ` 를 주문 본문에 넣는 것이
   컴파일 에러가 되어야 한다. 규칙 15 의 사람용 경고("조회 코드를 주문에 보내지 않는다")를
   기계 검사로 승격한다. **이 항목이 재발을 실제로 막는다.**
3. **부분일치 추측 제거** — `symbols.go:801`·`overseas_broker.go:701` 이
   `strings.Contains(haystack,"AMEX")` · `strings.Contains(upper,"뉴욕")` 로 종목명에서 거래소를
   추측한다(규칙 10 위반). 마스터 기반 조회로 교체.
4. **주간거래 주문 가능 창을 ET 로 계산** — 현행 기준이 KST 10:00 고정인데 그것은 EDT 에서
   ET 21:00, EST 에서 ET 22:00 이라 **격차가 여름 1시간·겨울 2시간으로 바뀐다**(규칙 15 의
   "KST 고정 오프셋 하드코딩은 서머타임 전환에서 반드시 깨진다"에 정면 해당).
   실측 창: LS ET 20:03~03:21 / KIS BAQ ET 21:00~03:54 (`us_session.rs:104-106`).
   그 사이 구간은 "차트에는 봉이 그려지는데 주문은 거절"이며, 현재는 응답 필드
   `daytime_window_source` 로 고지만 하고 판정에는 쓰지 않는다.

**위험도**: 1·3 은 순수 정리라 낮음. 2 가 본체. 4 는 규칙 15 위반 1건 해소.

**N7 과 분리하는 이유**: N7 은 캔들스토어 표면이고 N8 은 주문 경로까지 닿는다. 주문은 실계좌가
걸려 검증 비용이 다르므로 섞지 않는다. **실주문 0건·키움 접촉 0건은 N8 에서도 유지.**

## 계좌 식별자(HMAC ref) 키 회전 — 전체 계보 이관 (2026-09-05, N4 §12 에서 분리)

**사용자 결정(2026-09-05)**: N4 수수료·설정 작업에서는 **HMAC 키를 불변으로 고정**하고, 키 변경이 감지되면
설정 쓰기를 거부(fail-closed)한다. 계보 이관은 이 후속으로 넘긴다.

**왜 후속인가**: `account_ref`(`acct_…`)는 설정 폴더 이름만이 아니라 **포트폴리오 스냅샷 경로·JSON·TWR 조인 키**이기도 하다
(`portfolio/store.go:42-52`, `handlers/portfolio_page.go:97-140`). 설정만 옮기면 과거 수익률 이력이 새 ref 와 분리된다.

**할 일**: dual-key(old·new 동시 유지) 회전 절차로 `settings/accounts/<old>` + snapshot/overview/TWR 계보를 **원자적으로 이관**하고,
이관되지 않은 것은 고아로 격리. 회전 기간 중 읽기는 양 키, 쓰기는 new 키. 완료 조건: 회전 전후 TWR chain 동일성 회귀.

## N11 — 데스크 상시 생존: 언제 들어와도 국장·미장 데스크가 살아 있어야 한다 (2026-09-06 22:26 사용자 지시)

**발단**: 2026-09-06(일) 22:27 사용자가 국장 데스크(`/trading/markets`)에 들어갔더니 "또 죽어 있었다". "장 시작 전이라서"는 답이 아니다 —
**언제 들어와도 데스크는 살아 있어야 한다.**

**실측 진단(Claude, 22:28~22:33)**
- 컨테이너 15개 전부 healthy, 페이지·정적 청크·API 전부 200. 죽은 것은 서버가 아니라 **화면에 보일 데이터**다.
- 폐장 중 `GET /api/markets/realtime/prices?codes=…&market=UN` 은 모든 종목에 `price:0 · present:false` 를 돌려준다(6종목 응답 213 B).
  데스크는 이걸 5초마다 다시 물어보며 계속 0 을 받는다 → 사이드바·카드·스파크라인이 빈 채로 남는다.
- **마지막 체결가를 보관하는 곳이 없다**: Redis `md:*` 에는 상태 키 5개(`md:session`·`md:feed:status`·`md:market-status`·`md:vi`·`md:screener`)뿐, 시세 키 0개.
  LS 피드는 폐장에 `ticks=0`. `md:session` 은 `KnownClosed`(규정 투영 기준) 로 정확하다.
- 일봉 이상은 캔들스토어에 있지만 데스크의 "지금 값" 표면(시세·등락·호가)은 실시간 버스만 본다.

**요구(사용자)**: 폐장·주말·서버 재기동 직후 어느 때 들어와도 **마지막으로 알려진 값**(종가·마지막 체결 시각·세션 표기)이 즉시 보이고,
장이 열리면 실시간으로 이어진다. 빈 화면·영구 "실시간 동기화 중" 금지.

**설계 방향 후보(계획 단계에서 반박 왕복 대상)**
1. 시세 스냅샷 영속: LS 피드가 마지막 체결·호가를 세션 축별(`krx`/`nxt`/`unified`)로 Redis 에 남기고(재기동 내구화), 폐장에는 `present:false` 대신
   `stale:true · as_of · session` 을 붙여 마지막 값을 돌려준다 — 규칙 14(다른 세션으로 채우지 않는다)·16(세션 문맥 불변)을 지키려면 **같은 축의 마지막 값만**.
2. 콜드 스타트 보정: 스냅샷마저 없으면(첫 기동) 캔들스토어 최근 일봉 종가 + KIS 현재가 조회(`FHKST01010100`, 이미 배선)로 시드하고 출처를 표기(규칙 17-1 의 "보정 시드+출처" 와 같은 규약).
3. 화면 계약: `present:false` 를 "로딩" 으로 그리지 말고 **"폐장 · 마지막 체결 HH:MM"** 상태로 그린다. 5초 폴링은 폐장에 완화.
4. 감시: "데스크가 살아 있는가" 를 사람이 아니라 합성 검사(폐장 시각에 데스크 API 가 값을 내는지)로 잰다.

**부수 발견(같은 시각)**: 포트폴리오 화면 `PortfolioPanel.tsx` 가 `setInterval(1_000)` 으로 **계좌마다 1초에 1회** `POST /api/portfolio/projection`
을 보낸다(2계좌 → 초당 2회, 53초에 106회; 서버 지연 p50 167µs 라 부하는 작지만 낭비이고 모바일에서 배터리·트래픽 문제). N6 "실시간 시세로 계산" 결정의
구현 방식 — 시세 SSE 변화가 있을 때만 재계산하거나 폐장엔 정지하도록 N11 에서 함께 다룬다.

**상태**: 사용자 지시로 등록. 계획 초안은 사용자의 `!계획!` 발화 후 착수(「계획 정본화」 규칙). 모델 역할: 반박=아스트라 · 코딩=SOL · 검수=아스트라.

## N7-F 후속 — 아스트라 4차 검수(2026-09-07 04:44)가 "별도 정본으로 분리" 권고한 2건

원문: `docs/jobs/archive/review-astra-20260907/n7f-fix3-review.md`(오프라인). N7-F 자체의 P1 5건은 3라운드에 걸쳐 전부 닫혔고(커밋 58860409·2c62fccb·7b211023), 아래 둘은 **부모 커밋에도 있던 구조**라 N7-F 범위 밖으로 분리했다. 계획 착수는 사용자의 `!계획!` 후.

- **P1-CACHE-PROOF — 공유 캔들 캐시에 "완료 증명"이 없다.** 공유 캐시가 `Vec<Candle>` 뿐이라, 주 writer 가 재검증에 실패하면 새로 넣지 않을 뿐 **이전의 형성 중 prefix 를 무효화하지 않는다**. 보유종목 상관검사(`evaluation.rs:2014~2030`, `portfolio_risk.rs:620~665`)가 그 값을 그대로 소비해, 원천이 결손인데도 위험 게이트를 통과하는 재현(`astra_round4_held_cache_rejects_invalid_forming_prefix` 실패)이 있다. 수정 방향: source-range proof 의 소유자를 하나로 두고 선택 축·거래일·검증 완료 슬롯/범위·원천 generation 을 캐시 항목에 결합, 형성 표시값과 완료 증명을 분리, 모든 writer/consumer 가 같은 계약을 쓰게 한다.
- **P2-CUTOVER-SHA — NXT cutover 가 계약 SHA 에 묶여 있지 않다.** `nxt-cutover.json` 에 계약 SHA 필드가 없고 reader 가 재로딩 때 SHA 와 cutover 를 대조하지 않는다(발행 당시 일치는 확인됨). 3차 수정 때 cutover 1차 발행이 잘못된 계약 지정으로 실패했던 것도 이 구조 탓. 수정 방향: N1 payload·양 reader 의 SHA identity 를 cutover 산출물에 넣고 기존 저장본 전환 규약을 고정(이미 backlog 에 있던 "cutover 를 이미지 리비전이 아니라 계약 해시로 결합" 항목과 같은 것 — 여기로 합침).

## N7-F 후속 — 아스트라 5차 검수(2026-09-07 08:10) 별도 소견 2건 (정본 밖, P2 후보)

원문: `docs/jobs/archive/review-astra-20260907/n7f-fix4-review.md`. 성능 수리(커밋 f2e052f8)는 **승인**(p95 +4.2/+4.8/+4.4%, CSV open 50회·warm 역사 재독 0, 안전 회귀 30/30).

- **제자리(in-place) CSV 수정은 역사 증명 캐시를 깨지 못한다.** 같은 inode 를 열어 본문만 고치면 부모 디렉터리의 len/mtime/inode/ctime 이 그대로라 이전 Vec 가 재사용된다(재현 테스트 2개 실패, 같은 원인). 단 N7-D §5 의 canonical commit 은 "임시 CSV → atomic rename + 부모 fsync" 로 고정돼 있어 **정본 경로에서는 발생하지 않는 조건**이다. 운영자가 파일을 손으로 고치는 경우가 위험 — 후속: 손수정 금지 규약 문서화 또는 증명에 파일 내용 해시(또는 WAL generation)를 추가.
- **core-engine RSS 약 +39.9 MiB**(78 → 119 MiB, 50종목 fixture) — 역사 Vec 를 증명과 함께 보유하는 비용. 현재 운영 메모리 여유 안이나, 유니버스 확대(N9-7b) 때 상한·축출 정책을 같이 정할 것.


## Reddit 운영 경로 룩어헤드 날짜 창 누락 (2026-09-07, Opus 분석 → Claude 확인)
`apps/tradingagents/tradingagents/dataflows/reddit.py:39-55` 의 `_within_window`(분석 창 밖 게시글 제거, 백테스트 look-ahead 방지)가 **실제 런타임인 context-service `providers/adapters/us_reddit.py` 에는 없다**(`in_window` 사용처 0건, 날짜 인자도 없음). "두 쌍둥이를 함께 갱신"(`us_reddit.py:3-6`) 계약 위반 상태. 소형 수정 지시서 감 — N13 에 얹거나 별도.

## 메모리 사고 단서 — series-date-ledger.json 519 MB 를 매 WAL 적용마다 통째로 읽고 쓴다 (2026-09-07, 아스트라 N13 반박 r1 §15)
`data/core-engine/candle-ingestion/series-date-ledger.json` = 519,172,472 B. `data_integrity_ledger.rs:1995 apply_wal_rows` 가 전역 `SERIES_WRITE_LOCK` 아래 **전체 fs::read → serde parse → 수정 → 정렬 → durable JSON write** 를 수행. 재부팅 직전(00:01:12Z) 452 MB 짜리 `.series-date-ledger.json.<ts>.tmp` 가 쓰다 끊긴 채 남아 있음(이전 tmp 134 MB 도). 08:56 core RSS 4.6 GB·CPU 100%(tokio 워커 1개) 사고의 **1순위 후보**(단독 원인 확정은 아님 — 재현 설계는 r1 §15.2). 소유: N1/N7-D 후속(원장 분할·증분 갱신·mmap/스트리밍). 2순위 N7-F 3차 역사 재독(4차 f2e052f8 로 완화), 3순위 워치봇 잡 2개 중복 작업.

## KRX 애프터마켓(시간외접속매매 16:00~20:00) 2026-09-14 시행 — 세션표·주문구분 갱신 필요 (2026-09-07, 제미나이 조사 → Claude 언론 원문 4건 대조)
**확인된 사실**(근거·URL 은 `docs/jobs/archive/ls-tr-change-20260912/claude-verdict.md`): 9/14(월)부터 KRX 시간외단일가매매(16:00~18:00, 10분 단일가) **폐지** → **시간외접속매매 16:00~20:00**(정규장처럼 즉시 체결, 전일 종가 ±30%, VI 적용·사이드카 정규장만). 장후 시간외종가 15:40~16:00 유지. **ETF·ETN 은 애프터마켓 제외**(유가·코스닥 업무규정 시행세칙 개정). 프리마켓(07:00~07:50)은 **2027년 말로 연기**. LS OpenAPI 는 9/12(토) 12:00 에 t8451/t8452/t8453 OutBlock 끝에 `krx_fm_*`·`krx_am_*`(프리/애프터 시작·종료·동시호가분) 6필드, ETF TR t1901~t1906 에 `exchgubun`·`ex_shcode`·`nxt_vi_gubun` 등을 추가 — 우리 파서(`core-engine-rust/src/ls_rest.rs:1922·1985`)는 `t8451OutBlock1`/`t8452OutBlock1` 을 키로 읽어 **무해**.
**미확인**: 한투·키움 API 의 새 주문구분 코드(포털 미공개, 「브로커 API 원본」 규칙대로 원문 확인 전 반영 금지), 애프터마켓 마감 직전 동시호가 분(`krx_am_dshmin` 실값), 규정 원문 조문.
**9/14 16:00 부터 틀려지는 곳**:
- `core-engine-rust/src/session.rs:12·28·315·350·706` — KRX 장후 = `PostOffhoursSingle` 16:00–18:00, `ord_dvsn=07` 고정(주문 라우팅·세션 라벨).
- `ls-market-feed/sessions.go`(피드 세션 판정)·프론트 `lib/markets/domestic-market-time.ts`·데스크 정규장 탭(18:00 종료 표시)·워치봇 세션 게이트·N2 달력 규정 투영(정규장 09:00~15:30 자체는 불변).
- 종목 유형별 분기 신설: ETF·ETN 은 16:00 이후 KRX 거래 없음(NXT 애프터는 별개).
**후속(계획 게이트 대기)**: ① 9/12 이후 t8451/t8452 실응답 보존 → fixture 갱신(새 응답만)·파서 테스트에 신규 키 fixture 추가·`docs/broker-apis/ls-sec-openapi-tr-field-spec-ko.md` 갱신·t1901/t1904 `exchgubun` 기본값 확인 ② 세션표 갱신(시간외단일가 → 애프터마켓 접속매매, ETF/ETN 제외, 시간외종가 유지)을 N13 2단계 앞에 끼울지 결정 ③ 주문구분 코드는 KIS·키움·LS 포털 명세 게시 후 별도 ④ 9/14(월) 16:00 KRX 축 데스크·워치봇 관측.

## 한투 국장 휴장일 조회(CTCA0903R) 연속조회 미완료 — 원장 증거로 채택되지 않음 (2026-09-07, Claude 원장 실측)
`provider-cache/kis-kr/<date>.json` 에 매일 저장되나 `tr_cont="M"`(다음 페이지 있음)인 채 `completed=false`·`schema_ok=false`·`exact_positive_rows=0` 으로 기록되어, 달력 원장에는 `kis:CTCA0903R/opnd_yn` 출처가 2일·`unverified` 뿐. 국장 판정은 LS 지수 3중 교차(과거)+규정 투영(미래)+넥스트레이드 달력(NXT)이 담당하므로 화면 오류는 없음. 후속: 연속조회를 끝까지 넘겨 24일치 `opnd_yn` 을 보조 증거로 승격하거나, KRX 연간 휴장표(휴장 모듈 작업)로 대체 후 이 호출을 제거. 계획 게이트 대기.

## N14 정본화 완료 — 휴장 달력·데스크 상시 생존·적재 후속·워치봇 상한·계좌 키 회전·봉 지정 반박 재개 (2026-09-08, 반박 5라운드 이견 0)
사용자 `!계획!`(2026-09-07 22:5x)로 아래 항목을 하나의 정본으로 묶었다 — `docs/jobs/todo/n14-calendar-liveness-ingest-plan-20260907.md`.
- **backlog 에서 정본으로 이관**: N11(데스크 상시 생존) → N14-B · N7-E(주말 W/M/Y 큐) → N14-D · N7-A2(미장 영속 1분봉) → N14-C · N9-12(형성 봉 배치) → N14-E · N9-7b(워치봇 상한) → N14-F · HMAC 키 회전 → N14-G · 한투 CTCA0903R 연속조회 → N14-A §2.5 · 휴장 조회 모듈(미장 Finnhub·국장 KRX) → N14-A · N10 반박 잔여 → N14-H. **사용자 신규 제보 2건 추가**: 포트 제세금 반영 `price_missing`(N14-I), 포트 현재가 색 기준(N14-J).
- **사용자 확정 3건**: B 서버 선행 / 한투 보험 유지 / 미장 단축 거래일은 달력 기록까지(세션 시간표는 KRX 애프터마켓과 한 묶음, 별도 지시 대기).
- **반박이 잡은 사실 오류·새 반례**: 포트 현재가에 이미 색 있음 · 미장 `ConfirmedClosed` 는 이미 지원(dual-zero) · 폐장에도 같은 날 값은 남음 · Rust checked 경로는 오류를 보존 · 코호트 500→2000→6000 미구현 · `quote_stale` 은 중단 경로 · 구 writer 왕복 metadata 보존 실측 실패 · 세후 계산이 31초 경과만으로 뒤집힘 · 시세 store 가 늦게 온 옛 값을 채택 · 주말 창이 큐/재시도로 새어나감 · KIS 1회 제한이 redirect 로 2회 송신 · OAuth 대기가 20ms deadline 에도 1.5초 소요.
- **착수 순서**: M1-A 인수 → N14-A → B0 계측 → N14-B(+I·J) → N13 2단계 → E0 → N14-E·F → C0/D0 → N14-C·D → G0 → N14-G. N14-H 반박은 고정 SHA archive 에서 병행.

## M1-A 원장 계측 3회 모두 미완 — 메모리 사고 원인 `unknown` 유지 (2026-09-08, Claude 판정)
`limited-{1eUgi8,rs7faP,NJKJHG}` 세 실행 모두 계측 완료 실패(최종 등급 3, 114 cells 중 성공 14). 519 MB `series-date-ledger.json` 재작성이 2026-09-07 08:56 core 4.6 GB OOM 의 주원인인지 **미확정**. M1-B(수리)는 근거 부재로 미배정이며 N14 진행을 막지 않는다(N14 정본 §9 단계 0).
**후속 제안 M1-A'**: 질문 하나(원장 재작성의 peak RSS)만 재는 축소 실험 — 500 MB fixture·2 사례×3회·1 writer·1시간 예산, `VmHWM`+cgroup `memory.peak` 만 수집. 상세는 `docs/jobs/todo/m1-series-ledger-memory-plan-20260907.md` §11.2. 사용자 지시 대기.

## 코어엔진 메모리 원인 규명 완료 — 원장 스파이크(방아쇠) + 기저 증가(주범) (2026-09-08 06:0x, Claude 실운영 관측)
운영 core-engine `/proc/1/status` **1초 간격 420 표본**으로 확정(`docs/jobs/archive/m1-live-observation-20260908/`, 표본 3벌 총 25분).
1. **원장 재작성은 매번 약 509 MiB 를 문다.** 재작성 2회를 정면 포착 — `05:58:54` Δrss **+520,984 kB**, `06:01:28` Δrss **+521,016 kB**(원장 533 MB 와 일치). **1~2초 유지 후 완전 반납**. 새로 쓸 내용이 25만 바이트일 때도 동일. **누수가 아니라 150초마다 500 MB 의 여유를 잡아먹는 세금.** (앞선 "계단식 잔존" 판정은 20초 표본의 누락이 낳은 착시 — 정정됨.)
2. **기저 상주는 따로 오르고 반납되지 않는다.** RSS 2,029,908 → 2,546,440 kB(20분) 뒤 정체. **05:00 시작 미장 일일 갱신 창과 시간이 겹친다.** 이쪽이 누적의 주범.
3. 관측 최악 3.09 GB(기저 2.57 + 스파이크 0.52), `VmPeak` 4.14 GB. 09-07 08:56 의 4.6 GB 는 **두 요인의 합**으로 설명된다.
**수리 우선순위**: ① M1-B 원장 전체 재작성 → 증분(실측 근거 확보, 범위 좁고 효과 큼) ② 기저 증가 출처 규명(미장 갱신 창 전후 대조) ③ **합성 계측 M1-A 4차는 하지 않는다** — 운영 관측 25분이 4시간×3회가 못 낸 답을 냈다.

**2026-09-09 M1-B 후속(Codx, 새 사용자 수리 지시)**: 원장 실제 반영 경로를 분리한 실험에서 Rust live 약 64KB·RSS 1,007MiB가 `malloc_trim(0)` 뒤 26.5MiB가 되어 glibc 아레나 잔류를 확인했다. Compose의 Core `MALLOC_ARENA_MAX=2` 수리는 동일 부하 종료 RSS를 176MiB로 82.5% 줄였다. 배포와 다음 미장 갱신 창 관측은 Claude 대기. 전체 원장 read/parse/rewrite의 순간 할당·I/O 비용은 남으며 증분 저장 전환은 별도 후속이다. 재현: `scripts/m1-memory-probe.py`; 이번 분리 실험은 종전 M1-A 전 행렬 재실행이 아니다.

## 한투·키움·토스 API 에 KRX 애프터마켓(9/14) 미반영 — 9/11~14 재조사 필요 (2026-09-08, 제미나이 조사 + Claude 직접 확인)
세 곳 모두 개발자 포털에 **9/14 거래시간 변경 API 공지 없음**(LS 만 9/12 12:00 반영 공지). 신설 시간외접속매매 **주문구분 코드값 미공개** — 한투 `ORD_DVSN=07`·키움 `trde_tp=62`(시간외단일가)는 폐지 예정이나 대체 코드 미상. 시세·차트에 세션 필드 추가도 없음. 상세·한계는 `docs/jobs/archive/krx-aftermarket-broker-apis-20260908/claude-verdict.md`(KIS 공지 API 는 HTTP 500, 웹 페이지는 총 0건 — '없음'과 '조회 불가' 구분 불가).
**후속**: ① 9/11~9/14 재조사(기준선: 한투 2026-08-27·키움 2026-08-27·토스 2026-08-06 최신 공지) ② **9/14 이전에 `ord_dvsn=07` 전송 경로 차단**(`session.rs:315·350·706`) ③ ETF·ETN 16:00 이후 주문 자체 차단. ②③은 KRX 애프터마켓 세션표 작업과 한 묶음이며 사용자 지시 대기. **주문구분 코드는 원문 공개 전까지 추측 금지**(키움 실계좌).

## N14-A 게이트웨이 프록시 미구현 — 휴장 조회 API 가 코어에만 있다 (2026-09-08, Claude 배포 후 실측)
정본 §2.6 은 "코어 조회 API + **게이트웨이 프록시**"를 요구했으나 실제로는 코어(`:2998 GET /api/market-calendar`)에만 있고 게이트웨이(`:2997`)에는 라우트가 없다. 구현·검수 모두 이 항목을 놓쳤다(검수 항목에도 없었다). 코어 직접 조회로 네 시나리오 실측 통과 — 미장 20260907 `confirmed_closed`/`full_close`/`explicit_holiday`, 국장 KRX 20260924 `rule_projected_closed`, 20260928 `rule_projected_open`, 미장 20261127 `early_close` 정규종료 13:00·애프터종료 null(계약대로).
**영향 없음(현재)**: 소비자가 아직 없다. 프론트는 N14-B·N13 U7 에서 붙는다. **후속**: N14-B 착수 시 게이트웨이 프록시를 함께 구현하고, 그때 §12.3 A 행에 프록시 경로 검증을 추가한다.

## 미장 일봉 차트의 날짜가 하루씩 앞당겨 찍힌다 — 국장은 무사 (2026-09-08, 사용자 제보 → Claude 규명)
**증상**: 미장 데스크에서 AAPL 일봉의 최신 봉이 9/4(금)인데 화면에는 **9/3** 으로 표시된다. 최신 봉만이 아니라 **모든 미장 일봉이 하루씩 앞당겨진다.**
**데이터는 정상**(실측): 디스크 `candle-store/us/D/AAPL.csv` 마지막 행 ts=1788480000, 코어 `/api/ls/overseas/candles/AAPL?period=D` 와 게이트웨이 `/api/markets/overseas/candles/AAPL` 모두 `trading_date=2026-09-04` 를 정확히 반환하고 응답에 `bar_labeling=utc_midnight_of_local_trading_date` 와 **"되돌림 보정을 하면 안 된다"** 경고까지 싣는다.
**근인**: `DeskChartPanel.tsx:144~156 marketTimeZone`/`timeLabelFormatter` 와 `:163~178 tickMarkFormatterFor` 가 봉 ts 를 미장이면 `America/New_York` 으로 변환해 라벨을 만든다. **일봉 ts 는 절대 시각이 아니라 거래일의 UTC 자정 라벨**(규칙 13)이므로 뉴욕 변환 시 전날 20:00 이 되어 날짜가 하루 밀린다. 국장은 서울(+9) 변환이라 같은 날짜가 유지돼 증상이 없다 — 그래서 지금까지 안 드러났다.
**범위**: 미장 D·W·M·Y 전 주기(같은 ts 규약). 분봉은 진짜 UTC epoch 라 현행 변환이 옳다 — **분봉 포맷터를 건드리면 안 된다.**
**수정 방향**: 일봉 계열 라벨은 응답이 이미 주는 `trading_date`/`local_date` 를 쓰거나, ts 를 UTC 로 포맷한다. 분봉·일봉의 포맷터를 분리한다. 회귀: 미장 일봉 마지막 봉 라벨 == `trading_date`, 국장 일봉 무변경, 미장 분봉 라벨 무변경, 서머타임 경계일 포함. **N14 범위 밖 — 사용자 지시 대기.**

## N15 정본화 완료 — 미장 세션별 봉(저장·표시·범위 선택·전략/백테스트/워치봇) + 일봉 라벨 수리 (2026-09-08, 반박 5라운드 이견 0)
사용자 결정(2026-09-08 13:5x "미장 규칙을 바꾸자" 4항 + 14:5x 결정 2·3 + 15:0x 무체결 표시)을 정본화 — `docs/jobs/todo/n15-us-session-candles-plan-20260908.md`.
- **규칙 정정**: `PROJECT_RULES.md` 규칙 15 의 미장 절("정규장 기준 공식 봉 하나")과 「봉 적재 원칙」(17-2)을 정본화와 함께 고친다. 미장은 세션이 봉의 축이 되고, 비정규 세션·`regular_extended` 의 D·W·M·Y 를 자체 집계한다(명시 예외).
- **사용자 확정**: ② 병합 봉 = 기간 전체의 시간순 첫/마지막 증명 거래 ③ 확장 세션 W/M/Y **포함**(Claude·아스트라의 '제외' 권고를 사용자가 뒤집음) ④ 무체결 분은 `-` 로 표시하되 **증거가 있을 때만**, 결손은 다르게 표시.
- **반박이 규명한 새 결함 2건**: ① **미장 1분봉 API 502 는 수집 문제가 아니라 코드 분기 결함** — 기본 `days=1` 이면 저장소를 안 읽는 최적화의 결과를 "저장 범위 부족"으로 오판해 실시간 leg 평가 전에 반환(`ls_overseas_chart.rs:510~514·561~566·1213~1258`). N15-B0b 로 별도 수리. ② **정규장 D 가 0량이면 그날 분봉 leg 를 통째로 생략**하는 shortcut(`us_candle_update.rs:290~315`)이 프리 체결이 있는 날 프리 분봉을 놓친다.
- **원인 미확정으로 남긴 것**: 애프터마켓 18시 이후 부재 — **원문 두 페이지 모두 `e_time=180000` 이고 18시 이후 행이 원문에 없다**(우리가 버린 것이 아님). 공급 범위 제한이 유력하나 전체 page chain 미확인. N15-B0a 진단이 원문→정규화→WAL/CSV→스케줄을 대조해 판정.
- **착수 순서**: 1 A1(라벨) → 2 scope 계약 → 3 B0a 진단·B0' 계측 → 3-b B0b API 수리 → 4 B 저장·이관 → 5 C·D·A2 → 6 E. 선행: N14-B 표시 호환 → 5, N14-E metadata 합의·E0 → 6. **N14-C 는 N15-B 가 흡수**하므로 N14 정본 재발행이 B 발주의 선행이다.

## 미장 애프터마켓 ET 18:00~20:00 은 LS 공급 창 밖 — 원인 규명 완료 (2026-09-08, Claude 실측 + 제미나이 조사)
LS g3203 공급 창은 **ET 20:00 개시 → 익일 18:00 종료**이며 그 두 시간은 창 밖이다(우리가 버린 것이 아님). 판정 근거 전문 `docs/jobs/archive/us-afterhours-supply-20260908/claude-verdict.md`.
- 시각 규약이 **ET**임을 두 실측으로 확정(원문 `loctime=080400` → 저장 ET 08:03 / 공백 위치 예측 대조). **"헤더가 KST 이고 국내 증권사 정산 사이클" 설명은 기각.**
- 원문 `loctime` 분포: 1759까지 조밀 → **1800 마지막** → **1801~1959 전무** → **2000 재개**.
- 저장소 "19:59 419행" = 원문 `loctime=200000` 이 1분 당겨 저장된 **창 재개 첫 봉**. 요일이 일·월·화·수·목만이고 **금·토 0** 이라 야간 세션 개시일과 일치. 지연 보고·블록딜·사전 호가 가설 전부 기각.
- 미국 거래소는 공식 ET 16:00~20:00 이고 18시 이후에도 체결이 있다(제미나이 §1·§2). 즉 **공급 측 경계**다.
**N15 반영**: ET 18~20시는 `coverage_unattainable` 격리(무한 재수집 금지), 애프터 D·W/M/Y 를 완전 봉으로 승격 금지·화면 명시, `ls_overseas_chart.rs:485~489·2441~2478` 문구 정정.
**신규 미확정**: 원문 `loctime=200000` 을 1분 당겨 19:59 로 저장하면 **주간거래 첫 봉이 애프터마켓 자리에 놓인다**(거래량 5~6,330 이라 개시 직전 1분으로 보기 어렵다). 기존 회귀는 구간 끝 라벨을 못박는다. N15 §3-B4 에 등록, 구현 전 판정.

## 2026-09-13 Codx — N9 재연결 관측 계속

`ca1b251a` 배포 후 첫 10분 EOF/socket 81건으로 오류 0 기준은 미달이다. 설정 2000/300/30ms·07:55를 유지하며 9월 13일·14일 07:54:50 예약 관측에서 동일 컨테이너/연결 상태를 확인한다. 활성 타이머가 참조하는 `docs/jobs/archive/todo-execution-20260909/n9-reconnect-observation-20260912/observe.py`는 보존한다. 시작 지연으로 실패했던 최초 배포는 같은 컨테이너를 유지한 복구와 실제 배포 게이트 통과로 구분 기록했다.
- [ ] **아키텍처 정적 계약(ui_components 국장 리셋)의 실행 경계·반환값 결속** — DL-14d(21e4e31f) TS AST 추출은 미호출 중첩 함수의 호출·삭제를 인정하고 식 문자열만 비교(Astra 4차 P2 2건, `docs/jobs/todo/track-inventory-20260924/astra-review-dl14d.md`). 불변식 1차 가드는 `session-overlay.test.ts`·`market-rules.test.ts` 동작 테스트라 총괄이 비차단으로 종결(2026-09-25). 정적 검사에 도달 가능성·반환 객체 결속을 넣을지 결정 대기.
- [ ] **FLAKY-3: `watch_bot::fill_runtime::tests::f2_fixture_reconcile_loop_fills_gap_on_fifteen_second_tick` 부하 timeout** — 전체 병렬 실행(validate-all --full, KR r1 2026-09-25)에서 `Elapsed` unwrap 1회, 단독 3회·전체 r2 통과. 테스트 내부 timeout 예산·가상 시계 전환 검토(테스트 전용). → C6-4b(논리 시각 0/14/15초 결정화, Opus).
- [ ] **FLAKY-3 형제 패턴: 무시된 F2 E2E 테스트의 정지 시계 위 `timeout(2s)`** — C6-4b(2026-09-26, Opus 5.5 구현 43f93613) 근본 원인 재현: Tokio 정지 시계는 런타임이 idle 일 때마다 다음 타이머로 자동 전진하므로 루프백 TCP 대기 중 `timeout(2s)` 가 실제로는 「몇 번의 idle」 이 된다(11/480 실패, 모두 `fill_runtime.rs:2246`). 같은 패턴이 `#[ignore]` F2 E2E 테스트 `fill_runtime.rs:2798-2804`·`:2876-2882` 에 남아 있다(무시 테스트라 현재 검사 영향 없음). 같은 파일 실시간 2초 대기(:1588·:1598·:1663·:1714·:1732·:1753)는 정지 시계가 아니라 별개. 처분: 해당 테스트를 켤 때 C6-4b `drive_until`·`start_paused` 방식으로 전환. 근거: `.worktrees/w-c6-rust/.sol-logs/C6-4b-report.md`. — Claude
- [ ] **N13-R6 예상체결 — 운영 on 전환 전 수리 3건(Opus 재검수 f64dc214 비차단)** — ① 스위치 on 에서 호가 요청이 실패해도 예상체결 값이 있으면 호가 메타가 합성돼 배지가 「조회 실패」 대신 「REST 폴백」(`useDeskController.ts:391-395`, 282015a5 부터) ② 잠금 밖 쓰기 전환 뒤 Redis 쓰기 실패 시 메모리 상태가 먼저 전진 ③ 테스트 공백: Ready 게이트 제거(M7)·`readAuctions` 권위 재조회 제거(M12)를 잡지 못함. 기본 off 라 현재 운영 영향 없음 — `FEED_AUCTION_INDICATION=on` 승인 전에 처리. 근거 `docs/jobs/todo/track-inventory-20260924/opus-review-N13-R6.md`. — Claude
- [ ] **워치봇 workspace checkpoint 부동소수 재파싱 불일치 — 원인 확정, 수리 사용자 결정 대기** — `watch_bot/persistence.rs:597-611` `publish_workspace_checkpoint` 가 쓴 JSON 을 다시 읽어 원 `Value` 와 비교한다. core-engine 의 serde_json 1.0.149 는 `float_roundtrip` feature 가 꺼져 있어(`core-engine-rust/Cargo.toml:32`, `raw_value` 만) 파싱이 마지막 자리에서 어긋날 수 있다. 총괄 scratch 판별 실험(2026-09-26): 계산된 f64 799,996개 중 **98,857개(약 12%)** 가 쓰기→재파싱 불일치, feature 를 켜면 **0**. N13-R3e/R3f 회귀 작성 중 실제 재현(`holding_ratio_pct`, 보유 평가액 1200 의 `total_return_pct` 0.0012000000000000001). 운영 core 로그 7일 해당 문자열 0건(다른 경로로 삼켜지는지는 미확인). 처분 후보: `float_roundtrip` 켜기(코어 전역 JSON 부동소수 파싱이 정확해지는 대신 모든 해석 결과가 바뀔 수 있어 해시·계약 영향 검토 필요) 또는 검증 비교를 바이트/정규화 비교로 교체. **2026-09-26 사용자 결정: 전역 `float_roundtrip` 켜기** → 작업 WB-FLOAT-1(수리 + 저장 해시 영향 조사 + 회귀). — Claude
- [ ] **N14-R2 코호트 승격 운영 실측(N14R2-M1)** — Astra N14R2 검수 누락 항목: 게이트 코드는 계측 산출물 입력을 요구하지만 동결 membership 기준 pages/day·retry·p95/p99, 다음 단계 g3203 호출 대 5시간(18,000초) 90%, §5 공통 reserve·D 이월 비침식의 **비식별 실측 산출물**은 없다. 현재 승인 stage manifest 가 없고 `create` 런타임 호출자도 없어 승격 제안 자체가 없음 → **첫 500 stage 승격을 제안할 때 총괄 운영 실측 → 산출물 해시와 함께 게이트 입력**. 그 전까지 N14-R2 는 「코드 게이트 완료·실측 미완」. — Claude 2026-12-11 정합(BT #32): P1/C3로 승격 게이트 폐기 → collection_targets.capacity_projection 및 docs/open-trading-api/us-collection-throughput-budget.md 로 대체; 가동 b01ba882 21.5h 원장 실측에서 ls-coordinator는 유휴(queue p99≤2ms)이고 저장소 경합(WF-1/GenerationBusy)이 주 병목이며, LS 2키 물리 상한은 D 전종목 충족·분봉 7주기는 ~2,845~3,658종목(1m 단독 ~8,537+종목)임을 확정.
- **토스 웹 내부 자산 API 후속(OPS-5-TOSS, 2026-09-25):** `/api/v3/my-assets/...`의 출금가능액·총자산은 공식 OpenAPI 현금 대리값과 별도다. 도입 전 세션 쿠키의 보관·만료·갱신 관리 방안과 토스 이용약관 허용 여부를 확인한다. 현재 구현은 공식 `GET /api/v1/buying-power?currency=KRW`와 `currency=USD`를 조회한다. 소유 Claude(도입 결정).
- [ ] **한투 상품군 TR 라우트(국내채권·국내선옵·해외선옵·ELW·ETF/ETN) 유지·확장 방향** — 2026-09-25 사용자 결정으로 STOP5-1 폐기 취소. 향후 4개 증권사 공통 상품군 API 로 확장. ETF/ETN 전용 TR(NAV 비교·구성종목)은 현재 미호출이나 유지. main 의 retired-routes 관측 미들웨어(기본 register)는 범용 계측 전환 또는 제거 결정 대기.
- [x] **(2026-09-26 삭제 완료 — 사용자 「고아 파일 정리해」, 8개 5,613,563,260B, lsof 사용 없음 확인, 기록 docs/jobs/todo/m1-orphan-tmp-deleted-20260926.json; 생성 원인 조사는 남음)** **M1 신규 고아 tmp 8개(root, 2026-09-13~09-23, 합계 약 5.6GB)** — `data/core-engine/candle-ingestion/.series-date-ledger.json.*.tmp` 8개(99MB·427MB·474MB·973MB·763MB·1,147MB·1,098MB·631MB; 정본 원장 1,192MB 9/23 13:46). 9/20 사용자 승인으로 삭제한 격리 5개(`deleted-20260920.json`)와 **별개**의 새 세대. M1 규약대로 자동 삭제 금지: inode·소유·완결성 확인 → 격리 → 사용자 판단. M2 WAL 전환 뒤에도 monolithic writer tmp 가 생기는 원인 확인 필요(2026-09-25 총괄 실측).
- [ ] **데스크 「종목 정보」 상품군 정보 표시(비일반주식)** — 2026-09-25 사용자 결정. 일반 주식이 아닌 종목(ETF/ETN·ELW·국내선옵·해외선옵·채권)을 열면 종목 정보 패널에 상품군 전용 정보를 표시한다. 원천은 **LS TR 우선, LS 에 없으면 한투 TR**(Gemini 대조 `docs/jobs/todo/track-inventory-20260924/gemini-ls-product-tr.md`): ETF/ETN = LS `t1901`(ETF현재가, ETN 제외)·`t1904`(구성종목)·`I5_`(실시간 NAV), 과거 NAV 추이는 한투 `FHPST02440000`류; ELW = LS `t1958`/`t8431`/`t9942`(비교·조회·마스터), 한투 `FHKEW…`; 국내선옵 = LS `t2111`/`t2112`/`t2301`/`t8465`/`t2522`, 한투 `FHMIF…`/`FHPIF…`; 해외선옵 = LS `o3101`/`o3105`/`o3106`/`o3125`/`o3103`(해외옵션 주문은 미확인), 한투 `HHDF…`; 국내채권 = LS 미확인/없음 → 한투 `FHKBJ773400C0` 등. 표시 필드: ETF NAV·괴리율·구성종목·LP 스프레드, ELW 기초자산·행사가·전환비율·만기·패리티·IV, 선옵 기초자산가·결제월·미결제약정·이론가·잔존일·그릭스. 향후 4개 증권사 공통 상품군 API 로 확장. 미사용 한투 TR 라우트 제거 금지(STOP5-1 취소). `!계획!` 대기.
- [ ] **UI 시각 결함 2건(Gemini 캡처 검토 2026-09-25, `track-inventory-20260924/gemini-visual-N15-R1-r4.md`)** — ① 캔들스토어 관측 페이지 최상단 요약 카드 3개의 첫 줄 텍스트가 세로로 잘림(글자 아랫부분만 보임; fullPage 1440×1100 캡처 기준, 실제 브라우저 재현 확인 필요), ② 미장 데스크 좌상단 종목명 옆 정보(「NAS · 프리마켓」·「세션 없음」)가 좁은 영역에 줄바꿈되어 가독성 저하. 기능 영향 없음, UI 검토(ui-review 스킬) 대상.
- [ ] **OPS5B-N1 신규 계좌 카드 SSR 테스트(`desk-cash-display.test.ts`)가 기본 프런트 테스트 glob 에서 빠짐** — Astra OPS5B 비차단(2026-09-25). `npm run test` glob 에 포함되도록 경로·이름 정리.
- [ ] **`candle_wal::tests::crash_after_step_5_commit_ledger_redo` 간헐 실패 후보** — 2026-09-26 N13-R3d 수리 중 전체 cargo test 1차에서 「child exited before stage 5」 1회, 격리 6/6·전체 재실행 통과. 자식 프로세스 crash fixture 타이밍 의존 여부 조사 필요(테스트 전용).
- (2026-09-28, CALREPLAY r4 비차단) 미장 Busy 이월: 명시적 작은 호출 가드에서 현재 좌표에 진행 기회 보장(이월/현재 교대), 공급 공백 조기 반환에서 `busy_retry_count` 초기화(`us_candle_update.rs:793`).
- (2026-09-29, CAL-0h/0i 비차단) 영구 결손 W/M/Y 좌표의 새 기간당 재시도 비용(LS2+KIS1) 축소, 기간 계획의 달력 원장 복제 비용 계측·절감, 레거시 US 주말 항목 Completed 표시가 관측 화면에서 성공으로 집계되지 않는지 확인, W-D-f 수동 재시도 계약 문서(N7S9 R §5.4) 갱신.
- (2026-09-29) 국장 일봉 basis_mismatch 8~9종목(거래정지·상폐 추정, 121850 은 9/4 까지 정상): KIS 보충이 legacy_unattributed 행 하나로 차단(candle_wal.rs:1282-1304). 권고 — KIS 전 legacy preflight 격리 + 공식 KRX 상태로 정지·상폐 분리(research-basis-mismatch-terra-20260928.md), 사용자 결정 대기.
- (2026-09-29, CAL-0j 비차단) 하루에 못 끝나는 미장 캠페인은 다음 날 재개 때마다 대체된다 — 뒤쪽 알파벳 종목이 계속 밀리지 않는지 운영 관찰(병렬 적재 CAL-0k 로 해소 예정). 국장도 날짜를 넘긴 running 체크포인트 재개 시 같은 구조 가능성 — 별도 판단. 게이트웨이 관측 요약에 superseded 정보 미전달.
- (2026-09-29) 미장 D 조회가 NVDA·MSFT 에서 'proved store conversion is empty' 502 — 원인 조사 필요. 미장 일봉 티커 재사용 오염(research-us-ticker-reuse-terra-20260929.md): 8종목 격리 경계, 재사용 확인 17·추정 82·미확인 12, 저장 키를 거래소+티커+유효기간(또는 FIGI 등)으로 — 사용자 결정 대기.
- (2026-09-29) AX-0 1차 실측: g3203 애프터 ET 18:00 까지만 공급, g3204 D 가격=정규·거래량=프리+정규+애프터 → AX 계획 개정 필요.
- (2026-09-29, TR-1 비차단) SCKT 주봉 2012-04-06 은 실거래 4일 합산 봉이지만 비거래일 라벨 규칙으로 격리 — 주봉에 그 주가 빈다(일봉 보존). 미장 저장 키를 거래소+티커+유효기간(또는 FIGI)으로 바꾸는 재발 방지 일반 설계, identity_unverified 94 종목의 CUSIP 대조 확정.
- **HALT-1 r3 비차단(2026-10-03, Opus 5.5, `opus-review-HALT-1-r3.md`):** ① `halt.rs:379-387` 정지 시작일 유예가 호출 단계를 보지 않아, LS 가 401/403(Global)로 끝나 KIS 보충까지 간 좌표가 그날 KIS 도 빈 응답이면 정지 정산 대신 `MissingTerminal`(보수적, HALT-1 이전과 같음) — 유예를 LS 단계에만 적용 권장 ② 회복 중 t1405 수집 중단 시 재기동에서 재관측(조회 전용·상한 있음, decisions.md 의도) ③ N1 회귀 테스트는 Linux inotify 전용.
- **AX-1 Opus r1 비차단(2026-10-03, `opus-review-AX-1.md`, Claude 판정):** N2 공식 본문 stale·달력 일시 오류 때 보존 관측 소거(보수적, 후속 검토) · N5 D 와 W/M/Y 화면이 같은 날 분봉을 따로 조회해 예산 2배(공유 관측 캐시로 합칠 것) · N7 운영 달력이 연초부터 덮는지 미확인(연봉 확장 적격성 영향). N3(서버 보관 관측으로 신규 접속 복원)·N4(미확정 경계 보수적 흡수)는 수용, N1·N6 은 AX-1 수리 1회차에 포함.
- **AX-1 r3 비차단(2026-10-03, `opus-review-AX-1-r3.md`):** NR5 애프터 세션 중 설정을 엄격하게 바꾼 사이 조회가 일시 실패한 뒤 설정을 되돌리면 보존 원문이 지워져 복원 안 됨(정규 봉으로 안전 방향, 다음 성공 조회로 복구 — 계약 39행 원문 보존 문구와 문자 그대로는 어긋남) · NR6 분봉 조회가 중간에 잘려 정규 창 미완주면 `after_ext_basis_unverified` 로 나와 LS 안내 억제(운영상 드묾 — AX-3 문구 정할 때 참고).
- **KH-1 r2 비차단(2026-10-03, `opus-review-KH-1-r2.md`):** ① 재기동·재트리거마다 실행 시간 상한 300초 재생성(총 호출은 영속 상한이 막음, worker 점유만 늘어남) ② target 이 첫 창 밖이면 사전 target 검사 미실행(저널 89일+ 지연 재개 때만) ③ 정산 끝난 좌표에 거부된 pending 잔존(작음). r1 비차단 4(KIS 1m basis·분 라벨)는 KH-2/V44 로 이월.
- **엔진 시험 간헐 실패(2026-10-14, d16d8e3a 전체 검사):** `candle_wal::n15_display_storage_tests::ax_producer_replay_boundaries_restart_and_display_writer_hash_invariance` 가 TZ=Pacific/Kiritimati 전체 묶음에서 1회 `series_ledger_store.rs:127` `open_owner(root).unwrap()` 실패. 단독 3회·엔진 전체 같은 존 2회 통과 → 시간대 결함 아님, 병렬 실행 중 원장 소유 경합 의심. 시간대 행렬 분류기는 이를 「시간대 결함」으로 표시(오분류). 원인 조사·수리 필요(비차단). 로그 WTS docs/jobs/todo/split-review/spl/p8/candle-validate-u10obs.log·candle-engine-kiritimati-rerun.log.*. — Claude
- **K2 r2 비차단(2026-10-16, review-P8-K2-r2):** 기존 WAL 끝이 Abort 인 좌표는 상한 실패(Failed/cap_reached) 뒤 재기동 시 candle_wal.rs:1249 requeue_wal_abort 가 Failed→New·체크포인트·오류 초기화 → 일일 승격으로 다시 Queued. attempt 는 보존돼 송신 전 상한에서 다시 막힘(추가 호출 0, 거짓 완료 없음) — 재기동 때 상태·진단이 한 번 흔들리는 문제. 운영자 복구는 restart_mode=from_scratch. — Claude

## 2026-10-18 정리(Claude)
- **U10 F3 누적 한도 정지(10/18 20:07)** — page_fetch_failed 누적 10(10번째 krx/D/001440 1985~2026). 계속 방식(영구 실패 좌표 제외·일시 오류 분리) 결정 대기 — 진단 P8-U10-F3-DIAG.
- **U10 제외 좌표 원문 정정** — 공급자 OHLC 무결성 제외(cont12 기준 13건, 000020·000080·000100·000220·000270·000320 등) 원문 정정 후속.
- **달력 조회 3초 timeout** — U10 cont10 06:30:44·06:31:09 KST, cont12 19:22(F4 회복). handler/권위 조회 지연 원인 조사, 실패 관측에 venue/target 기록.
- **미장 갱신 공급자 무결성 실패 28좌표(54회 반복)** — ls_g3204 OHLC 범위 위반 17·비양수 가격 2·응답 블록 누락 9(P8-US-STUCK-DIAG F9·F10). 격리 보존 중, 정정 경로 필요.
- **미장 수집 경로가 공용 pause(drain) 미연결** — `us_candle_store/collection_gate.rs` admission 에 pause 검사 없음(maintenance 만). U10 drain 계약과 어긋남 — 미장도 drain 대상으로 할지 결정 후 국소 수리(P8-US-STUCK-DIAG 제안).
- **000240 거래량 충돌(10/17 이월)** — 대조·해소 미착수.
- **공식 달력 새 판 원천 4종 refresh_sources 누락(NXT stale 약 3.7일)** — 자체 달력 생성 폐기·새 달력 저장소 소비 계획에서 정리.


- 2026-10-19 Codx / CALIMP-P3-CANDLE: P4에서 C1·legacy reconcile 수동 경로/시험을 제거할 때 NXT 가격 목록 page-walk 날짜 입력부터 import로 분리한다. P3는 자동 기동만 정지. 출고 전 Opus 5.5 정식 검수·Claude 감사·전체 필수 검사, 승인된 운영 복제본의 동결 범위/기존 reader 원복 및 core 컨테이너의 실제 HTTPS 발신 확인은 통합 담당 이월. 상세 `.sol-logs/CALIMP-P3-CANDLE/report.md`.

- CALIMP-P3-F2 비차단 이월: held 철회 뒤 해당 연도가 묶음에서 빠지면 영구 미확인(외부 재발행 시 복구); 이번 구현 금지·후속 운영 기록. — Codx

- BT-CALENDAR-EXTERNAL 후속: worklazytools의 요청된 2025 이하 과거 연도 공식 일정·세션·근거·manifest 공개 공급(필요 시작 연도 별도 결정)을 추적한다. 공급 뒤에도 소비자의 20260101 하한·동결 이력 우선순위는 별도 검토가 필요하며 파일 발행만으로 과거 지원을 약속하지 않는다(계획 §8, 이번 구현 제외). — Codx
