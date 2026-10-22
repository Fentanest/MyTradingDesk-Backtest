# 프로젝트 구조 및 서비스 작동 구조

이 문서는 현재 `docker-compose.yml`과 실제 디렉터리 기준으로, `mytradingdesk`의 서비스 경계와 파일 배치를 빠르게 파악하기 위한 구조 문서입니다. 구현 이력이나 완료된 계획은 `CHANGELOG.md`에만 남기고, 여기에는 현재 운영에 필요한 구조만 둡니다.

## 1. 전체 개요

`mytradingdesk`는 `TradingAgents`, `open-trading-api`, `context-service`를 하나의 Docker Compose 스택으로 묶은 통합 트레이딩 작업공간입니다.

- `TradingAgents`: LLM 기반 종목 분석, 보고서 생성, 실행 변수 manifest 저장
- `open-trading-api`: store/cache·LS 기반 시세, KIS/키움/LS/토스 명시 주문, 전략 실행, 백테스트 UI, watch-bot UI
- `context-service`: 뉴스, 공시, 커뮤니티, 재무/거래정보를 KR/US bundle과 panel로 정규화하고 공용 DB 캐시를 제공
- `redis`/`postgres`: 실시간 시세 버스와 context-service 정형 저장소

## 2. 현재 디렉터리 구조

```text
mytradingdesk/
├── PROJECT_RULES.md                 # 공통 정책·거래 계약·검증/협업 기준
├── AGENTS.md / CLAUDE.md / GEMINI.md # 역할·모델·위임 책임
├── .agents/skills/                  # 프로젝트 스킬 7종(검증·디버깅·브라우저·React·UI·디자인·거래 계약)
├── .claude/skills/                  # 검증 범위·디자인 스킬의 동일 사본
├── docs/agent-dispatch-runbook.md    # 호출·잡 감시·실패 복구
├── docs/deployment-runbook.md        # 거래 스택 배포·NXT 게이트·운영 확인
├── docs/verification-guide.md        # 변경 영역→기존 검사 진입점·증거 기록
├── docs/skill-installation.md        # 스킬 출처·배치·갱신·인식 상태
├── docs/review-notes.md              # 중요한 판정·기각·실측·운영 교훈
├── apps/
│   ├── context-service/
│   │   ├── service/                    # KR/US bundle, panel, provider adapter, API
│   │   │   ├── credential_observability.py # Finnhub/OpenDART/SEC client identity 5필드 관측 원장
│   │   │   ├── secret_files.py         # 정적 6 credential exact allowlist startup loader
│   │   │   └── providers/adapters/     # _clock.py(KST)·common_yfinance.py(yfinance 파싱/재시도) 경계
│   │   └── tests/                      # provider/cache/API 회귀 테스트. conftest.py 가 격리를 강제한다 —
│   │                                   #   호스트 .env·바깥 망 차단 + 배경 워커(번들 워밍·리프레셔·NPS) 정지
│   ├── open-trading-api/
│   │   ├── api-gateway-go/             # Go/Fiber API gateway, 4사 REST bridge + portfolio cache/NAV·비용 projection/snapshot v2
│   │   │   ├── intraday/              # 공통 증거 codec·raw HTTP 전달·응답 세대 검증
│   │   │   ├── pricing/                # 비용 계약 strict loader·exact decimal resolver·ETF 세무 차단·계좌별 overlay/key fingerprint
│   │   │   ├── handlers/calendar_projection.go # N1 live-date → N2 상태·basis·접수창·확인 범위
│   │   │   ├── handlers/n18_supervised.go # 감독 주문 prepare/challenge/submit·purpose별 issuer RPC
│   │   │   ├── handlers/order_authority.go # N1/N2 주문 세션·동적 capability·무주문 preview/revision 검증
│   │   │   ├── handlers/order_membership.go # t9945 당일 양 시장 완결 snapshot·정정용 fresh t0425 연속조회
│   │   │   ├── handlers/pricing.go     # 캐시 전용 projection·설정 조회와 operator challenge 쓰기 API
│   │   │   ├── handlers/product_market_*.go # Track G 292셀 capability·market-data.v1·store-only chart 경계
│   │   │   ├── handlers/market_minute_today.go # KR 당일 typed 창·coverage·날짜 검증 및 공개 전달
│   │   │   ├── handlers/market_overseas_chart_absolute_test.go # 해외 차트 실제 HTTP의 절대 만료·잠금·지연·원문 보존 검사
│   │   │   ├── handlers/testdata/n17-expired-overseas.json # 실제 지연 응답과 FE decoder가 함께 검증하는 합성 만료 응답
│   │   │   ├── handlers/market_index_time.go # LS t1511 대표지수 현재값 + store 분봉 차트 분리
│   │   │   ├── handlers/ingestion_observability.go # Rust 관측 summary/detail 전달·공개 타입 검증
│   │   │   ├── handlers/candle_ingestion.go # 내부 KIS writer: 국장 FHKST03010100·미장 HHDFS76240000(D/W/M, MODP=1)
│   │   │   ├── kis/client.go           # KIS origin/method/path/TR allowlist + writer-owned retry용 attempt 제한
│   │   │   ├── handlers/system_status.go # 기존 5초 캐시·probe에 워치봇 합계/p50/p95 포함
│   │   │   ├── handlers/system_ops.go # operator challenge·rate·intent fsync·E-CTL/수동 검증 경계
│   │   │   └── credentialstatus/       # Gateway transport 5필드 credential recorder
│   │   ├── contracts/                  # 언어 경계 세션·LS 시장 이벤트·과거 캔들 계약 JSON
│   │   │   ├── intraday-evidence-v1.schema.json # 장중 증거 공통 형식·fixtures/golden 정본
│   │   │   ├── intraday-evidence-bundle.inputs.json # 16입력·6생성물 정책 bundle 등록부
│   │   │   ├── cost-pricing-defaults.json # 시장 부담금·브로커/FX 기본값·broker cost descriptor 4배열
│   │   │   ├── historical-candle-contract.json # CSV v2/legacy·UTC/OHLCV·출처 해시·store-miss 계약
│   │   │   ├── series-ledger-physical-v2.md # M2 단일 물리 형식 계약
│   │   │   ├── fixtures/series-ledger-v2/* # 합성 reader-first 상태·손상·동시성 fixture
│   │   │   └── candle-ingestion-seed-manifest.json # 무호출 load·19 seed·깊이/cadence 정본
│   │   │   ├── domestic-session-contract.json # 국장 named boundary 사실과 venue/desk 파생 상태
│   │   │   └── ls-market-event-contract.json # GSC trade·ACK/reject와 Nasdaq observer 기대 종목
│   │   ├── core-engine-rust/           # Rust/Axum 실시간, 전략 평가, 주문, watch-bot runtime
│   │   │   ├── src/intraday_evidence.rs # 장중 증거 공통 codec·unknown/unavailable 판정
│   │   │   ├── src/intraday_adapter.rs # KR/US 실제 취득·달력 세대 결속 및 최대1회 metadata 재판정
│   │   │   ├── src/intraday_generation.rs # 실제 행·취득 사실의 응답 hash와 생성 정책 bundle 검증
│   │   │   ├── src/historical_reader.rs # 전 자산군 typed reader·store miss 경계
│   │   │   ├── src/candle_ingestion.rs # durable 큐·E-CTL·불변 pre/post 증거·상태 API
│   │   │   ├── src/ingestion_observability.rs # 요청/캠페인 분리 관측·유계 snapshot·cursor
│   │   │   ├── src/candle_csv.rs       # CSV v2/legacy codec·행 내용/최종 해시
│   │   │   ├── src/candle_provenance.rs # 공급자 증거 연결·불변 proof·행 출처 검증
│   │   │   ├── src/candle_wal.rs       # listener 전 old WAL 복구·new WAL 읽기 전용 증거 관측·legacy 쓰기 허가
│   │   │   ├── src/data_integrity_ledger.rs # N1 old 원장 투영·exclusive bootstrap 재확인·new ACTIVE 쓰기 차단
│   │   │   ├── src/series_ledger_store.rs # M2 old/new reader·기동 소유·legacy 쓰기 admission
│   │   │   ├── src/series_ledger_store/{format,owner,paths,reader,tests}.rs # physical2 형식·OS owner/세대 lease·no-follow 경로·receipt 및 호출 경계 검사
│   │   │   ├── src/candle_ingestion_fetch.rs # LS/KIS/Toss 승인 ingestion adapter
│   │   │   ├── src/store_routes/today.rs # KR 1m/3m 당일 창·원천 결손·형성중 상태 응답
│   │   │   ├── src/candle_store/today.rs # 당일 1500행+이전 경계1행 유계 원문 reader
│   │   │   ├── src/data_integrity_ledger/live_snapshot.rs # 동세대 달력·원문 snapshot 검증
│   │   │   ├── src/candle_expectations/live_slots.rs # N2 계약 기반 당일 실피복 슬롯
│   │   │   ├── src/candle_store.rs     # 국장 봉 store + fail-isolate updater/coverage/격리·KIS 보충 상태
│   │   │   ├── src/us_candle_store.rs # 미장 store·D auto 회전·N2 due 전용 전체 콜드 W/M/Y 작업 동결
│   │   │   ├── src/us_candle_store/parallel_update.rs # CAL-0k 좌표 저널·연속 커서·묶음 snapshot, collection_gate.rs 공유 FIFO
│   │   │   ├── src/us_candle_update.rs # 미장 bounded 병렬 실행·좌표 결속 재개·정규0량/전세션 분리·승인 KIS 보충/WAL
│   │   │   ├── src/ls_rest.rs          # LS 통합차트 client + updater 전용 단일-attempt fetch
│   │   │   ├── src/candle_integrity.rs # 가격/거래량/OHLC/ts typed reject·격리 계약
│   │   │   ├── src/util.rs             # 고정 KST offset·날짜·스케줄 공용 헬퍼(ET 세션과 분리)
│   │   │   ├── src/watch_bot/gateway.rs # LS fixed/best/fallback 선택·각 slice/replacement preview/revision 전송
│   │   │   ├── src/order_api.rs        # KIS 기존 resolver를 재사용하는 무부작용 주문 preview와 실행
│   │   │   ├── src/calendar_rules.rs # 현재일 규정 projection 검증·승격/불일치·live-date seam
│   │   │   ├── src/candle_expectations/live_calendar.rs # N1 live-date의 상태·basis 투영 (기간 확정과 분리)
│   │   │   ├── src/session.rs          # 국장 세션 판정과 KIS 주문 코드 매핑
│   │   │   ├── src/n18_supervised.rs # KIS 감독 송신·원문 결속·미확정 결과 재기동 차단
│   │   │   ├── src/kis_rest.rs         # KIS 실행 주문·취소 builder와 필수 mode 호환 입력
│   │   │   ├── src/ws_generated.rs     # tr_registry 기반 WebSocket metadata 생성물(직접 수정 금지)
│   │   │   ├── src/watch_bot/workspace.rs # 구조화 workspace/task identity·잡별 단조 revision/CAS
│   │   │   ├── src/watch_bot/cycle_metrics.rs # 두 시간축·배타적 단계 합·잡당 128×2 인메모리 링·상태 집계
│   │   │   ├── src/watch_bot/cycle/metrics_fixture.rs # 브로커 없는 실제 평가/저장 baseline·할당량 A/B
│   │   │   ├── src/watch_bot/persistence.rs # 가역 사용자 경로·키별 delta·32MiB/1시간 체크포인트·구 체인 검증 정리
│   │   │   ├── src/watch_bot/manager_api.rs # bootstrap 불가용/stop-intent 게이트·task-first emergency stop
│   │   │   ├── src/watch_bot/cycle.rs  # 폴링/지속 사건 직렬 실행·CAS 경합 유계 재시도/정상 주기 복귀
│   │   │   ├── src/watch_bot/ownership.rs # job-owned 원장·scope/mismatch 진단 reducer·base checkpoint
│   │   │   ├── src/watch_bot/market.rs # KRW/USD 도메인·미장 주문 거래소 정규화 경계
│   │   │   ├── src/watch_bot/cycle.rs  # timer + quote/fill source 중재·6 entrypoint 단일 플랜 통합 계약
│   │   │   ├── src/watch_bot/event_runtime.rs # 지속 사건 inbox·유계 틱 coalescing·전략 양수→0 청산 사건 파생
│   │   │   ├── src/watch_bot/quote_runtime.rs # LS SSE 세션 검증·재연결·실제 사건시각 forming 봉
│   │   │   └── src/watch_bot/fill_runtime.rs # 4사 체결통보/주문이력 공통 사건·독립 재연결
│   │   ├── backtester/                 # /backtest UI, Lean backend, MCP, strategy templates
│   │   ├── strategy_builder/           # workspace-ui와 격리 live watch-bot 공용 Next.js source
│   │   │   ├── frontend/src/lib/api/overseas-market-cache-authority.test.ts # 동일 만료 HTTP bytes의 decoder/cache 소비 검사
│   │   │   └── frontend/src/components/ # 캔들·system status·portfolio 세후 projection·비용 설정 보드 + 공용 quote-only store
│   │   ├── frontend-shared/            # 프런트 공용 타입/도구·디자인 토큰·아이콘·전역 네비 경계
│   │   │   ├── src/nav/services.ts     # 서비스 경계와 전역 레일 15화면 등재 정본
│   │   │   ├── src/nav/GlobalNavRail.tsx # desktop 세로/mobile 가로 공용 레일·memo 프레임
│   │   │   └── src/utils/desk-format.ts # 두 Next 앱의 공용 포맷·시장별 분봉 시각/UTC 기간봉 날짜
│   │   ├── ls-coordinator/              # LS REST 중앙 발신·TR별 유량·우선순위·전송/credential 원장
│   │   ├── ls-market-feed/             # LS WebSocket 국내/미장 전종목 실시간 producer
│   │   │   └── observation.go          # 송신·유효 수신·Lua 저장 수락의 독립 시각 진단
│   │   │   └── index_observation.go    # IJ_ 대표지수 3종 측정 전용 틱·결손 sidecar
│   │   ├── order-guard-go/            # 최종 송신 시각 차단·1회 감독 command·HALT·내구 송신 증거
│   │   ├── market-screener/            # Redis tick 기반 급등 랭킹 Go service
│   │   ├── examples_llm/               # KIS 원본 API 단위 예제
│   │   ├── examples_user/              # KIS 사용자 실행 예제
│   │   ├── tests/fixtures/product-market-data/ # 4사 전 상품 공식 응답/schema/canonical store offline replay
│   │   ├── legacy/                     # 원본/레거시 샘플 보존
│   │   └── tools/                      # tr_registry build, codegen, catalog, 유지보수 도구
│   │       ├── n160a-preparation/      # 단일 schema·3언어 golden/원문 왕복 독립 runner
│   │       └── codegen/                # Go/TS/Rust/OpenAPI 생성기(Go/Rust formatter 포함)
│   └── tradingagents/
│       ├── tradingagents/              # Python package: graph, agents, dataflows, llm_clients, web runtime
│       │   ├── credential_observability.py # Alpha/OpenDART 5필드 credential 관측 원장
│       │   ├── secret_files.py         # Web owner credential allowlist·O_NOFOLLOW startup loader
│       │   ├── dataflows/alpha_vantage_transport.py # Alpha 단일 HTTP·잠금 append 원장·비권위 quota
│       │   └── web/_market_clock.py    # 서비스 내부 KR/US 시장 날짜 경계(context-service와 격리)
│       ├── cli/                        # CLI entrypoint
│       ├── scripts/                    # 보조 실행/수집 스크립트
│       └── tests/                      # TradingAgents 회귀 테스트
├── docs/
│   ├── archive/                        # 완료 jobs tar.gz와 basename SHA-256 사이드카의 오프라인 보관 위치
│   ├── broker-apis/                    # 4사·외부 공급자 명세, 비교 문서와 내부 API 진입 인덱스
│   │   ├── README.md                   # broker-apis 21파일 분류·원본 URL·대조일 + context-service 31라우트
│   │   ├── alpha-vantage-api-spec-ko.md # transcript·25회/일·확인불가 quota/reset 계약
│   │   ├── sor-routing-delta-briefing-20260904-ko.md # 4사 국내주문 거래소 field·SOR 지원 차이와 무발신 검증
│   │   └── *.{xlsx,json}               # Kiwoom·LS·Toss 원본 대조 자료(코드 근거로 존치)
│   ├── context-service-source-data-migration-manifest-20260901.md # 소스트리 잔재 17파일 SHA·처분 원장
│   ├── open-trading-api/               # 현재 운영 구조, watch-bot, Lean 백테스터 문서
│   │   ├── system-status-operator-runbook.md # operator token 회전·challenge·수동 검증 계약
│   │   ├── portfolio-read-model-and-snapshots.md # 4사 자동 fan-out·HMAC snapshot·TWR·rate/DST 계약
│   │   ├── n0-candle-integrity-audit-20260904.md # 로컬 9.2만 파일 구조 검사·NXT raw 대조·격리 판정
│   │   ├── p6-1-g1-dto-remeasurement-20260902.md # G1 결과·G2~G4 DTO 보정 판정
│   │   └── p6-2-track-g-market-matrix-20260902.md # Track G 292셀·selector·seed availability 정본
│   └── tradingagents/                  # 프롬프트, 데이터 소스, 저장/환경 문서
├── scripts/                            # 계약 검증 + NXT 원천 갱신 + 복원 가능한 데이터 감사·복구
│   ├── candle_csv_validation.py        # 생성기/F4/W2 공용 timestamp·OHLCV fail-closed 계약
│   ├── scan-candle-integrity.py        # 전 자산군 CSV 재귀 무결성 검사·격리 승인 검증
│   ├── repair-candle-integrity.py      # 이상 행 절단·사유 격리·정확 경로 재수신 복원
│   ├── repair-candle-bucket-duplicates.py # W/M/Y 논리 버킷 중복을 hash·좌표 격리 후 최신 source label로 축약
│   ├── enforce-ls-egress-firewall.sh   # LS 승인 endpoint inventory·DNS 부분집합 감시·nft/readiness 경계
│   ├── repair-f4-nxt-minute-gaps.py    # NXT archive 숫자 검증·F4 복구와 durable 판별 원장
│   ├── regenerate-w2-worklist.py       # W2 후보와 D행 absent/invalid 진단 manifest 재생성
│   ├── repair-w2-kis-lifecycle-gaps.py # LS가 잃은 폐지종목 6 code-day의 KIS 공식 one-shot 복구
│   ├── run-nightly-candle-repairs.sh   # 방화벽 capability preflight 뒤 F4→W2 checkpoint 승계
│   ├── source-build-images.tsv         # Compose source-build 14서비스/13이미지 명시적 허용목록
│   ├── check-generated-drift.py        # Track 9 registry+4 codegen+shared sync·83파일 exact diff+계약 schema
│   ├── observe-ls-live-gates.py        # 예약 세션 전용 LS/Nasdaq 진단(수동 중복 발화 금지)
│   ├── verify-api-spec-index.py         # broker-apis 21파일 허용목록·분류·URL·상호링크 검증
│   ├── verify-context-api-index.py      # context-service 31라우트 AST·문서 목록 분리 검증
│   ├── verify-env-contracts.py          # env 141/45/4키·내부 배선/이미지 금지·미참조 허용목록 검증
│   ├── init-dev-env.sh                  # .env 최초 복사 + Compose bind 실측 생성 + secret 정본 호출
│   ├── provision-runtime-secrets.sh     # LS/SEC/operator/portfolio HMAC secret 최초 생성·권한 보정
│   ├── materialize-owner-secret-files.py # .env allowlisted 값만 네 서비스 owner secret 디렉터리에 원자 이관
│   ├── verify-nxt-archiver-mounts.sh    # network-none 격리 roster RW·equity/CSV RO 실증
│   ├── validate-all.sh                  # baseline/full 전체 검증 오케스트레이터 + env/경고 기준선 판정
│   ├── validation-warning-baseline.json # clippy 181건·TradingAgents Ruff F/B 0건·Ruff UP/I baseline 5,072건(9/24 동결, 새 위반만 실패) 허용목록
│   └── deploy-compose.sh               # actual HEAD build·OCI revision 검증·coordinator firewall-first 기동
├── ops/systemd/                        # LS nft 경계, candle 품질, 세션 한정 live 관측 unit/timer
├── tests/
│   ├── architecture/                   # 서비스·UI 정적 계약. conftest가 설명형 *.py를 디렉터리 실행에서도 수집
│   ├── compose/                        # live bind/egress 없이 실제 mount·entrypoint를 격리 실증하는 overlay
│   └── e2e/                            # 정식 데스크톱·모바일 Playwright 계약
├── data/                               # Compose bind mount 런타임 원장. Git ignore 대상
│   ├── api-gateway/                    # Gateway private state·KIS runtime cache
│   ├── archive/                        # offline backup·실패 cutover 증거·PostgreSQL dump·manifest를 보존한 중단 tmp 격리
│   ├── backtester/                     # template·workspace·Lean cache·MCP
│   ├── candle-store/                   # equity·index·derivatives·bonds·investor-flow 공유 store와 격리
│   ├── context-service/                # context bundle·normalized·NPS·raw
│   ├── core-engine/                    # watch-bot·auto-trading·catalog·KIS runtime cache
│   ├── diagnostics/                    # 서비스 간 read-only 운영 진단
│   ├── nxt-archiver/                   # NXT 원천 archive·calendar-raw·calendar-proofs·calendar-candidate
│   ├── operations/                     # LS coordinator·repair ledger
│   ├── postgres/                       # live PostgreSQL cluster
│   ├── secrets/                        # Compose secret source(앱 데이터 root와 분리)
│   ├── shared/                         # catalog·market-trends·strategies
│   ├── strategy-builder/               # 제품 workspace state
│   └── tradingagents/                  # report·cache·memory·state·Toss export
├── docker-compose.yml                  # 전체 서비스 실행 정의
├── README.md                           # 빠른 시작과 통합 개요
├── PROJECT_RULES.md                    # 전 에이전트 공통 규칙 정본 (19규칙 + 협업 규약 20~25)
├── AGENTS.md                           # Codex 역할 지시 — 코드 유일 작성자·반박자
├── CLAUDE.md                           # Claude 역할 지시 — 오케스트레이터·판정 + 확인 습관
├── GEMINI.md                           # Gemini 역할 지시 — 대규모 분석·UI 검토 + 수치 실측 교훈
└── CHANGELOG.md                        # 작업 이력
```

## 3. Compose 서비스

Compose에서 소스 빌드하는 모든 이미지는 `IMAGE_REVISION` build arg를
`org.opencontainers.image.revision` OCI label로 남깁니다. 배포는 구현 커밋을 먼저 만든 뒤
`scripts/deploy-compose.sh`가 actual `git rev-parse HEAD`를 직접 구하고 commit 존재와 외부 override를
검증해 빌드·재생성합니다. 이미지 문자열 13개는 `docker-compose.yml`의 `x-source-images`가 유일한
정본이고 `scripts/source-build-images.tsv`는 14서비스가 어느 image key를 공유하는지만 기록합니다.
namespace/tag를 바꾸는 유일한 방법은 build/push/deploy 스크립트의 명시적 CLI 인자이며 ambient
`IMAGE_NAMESPACE`/`IMAGE_TAG`/`IMAGE_PULL_POLICY`/`NO_CACHE`는 거절합니다. 실행 source container
label을 기대 해시에 exact 대조하며 외부 base image와 stale local tag는 허용목록 밖으로 분리합니다.

Compose 서비스명·내부 주소·내부 health port와 Next same-origin/proxy 값은 운영자 선택지가 아니므로
Compose에 상수로 둡니다. 루트 env 152키에는 `WEB_GATEWAY_PORT`·`REDIS_PORT`·`POSTGRES_PORT`, MCP,
호스트 bind, 외부 공급자·시크릿·운영 토글만 남습니다. 외부 DB는 현 배포에서 지원하지 않으며
context-service의 Postgres DSN도 Compose 내부 상수입니다.

### 3.0 단일 진입 게이트웨이 (`web-gateway`)

사용자 접근 포트는 **`8080` 하나**입니다. 종전에는 화면마다 포트를 따로 열어
(`2999`/`3000`~`3004`) 어느 포트가 무엇인지 외워야 했습니다. 지금은 nginx
리버스 프록시가 한 포트 아래에서 경로로 가릅니다.

| 경로 | 대상 | 종전 포트 |
| --- | --- | --- |
| `/` | 입구 페이지 — 서비스 카드 목록 | — |
| `/trading` | `workspace-ui`의 시세·주문 데스크 | `3002` |
| `/trading/markets/candle-store` | `workspace-ui`의 전 자산군 적재 현황·등재 화면 | — |
| `/trading/system/status` | `workspace-ui`의 서비스·수집·자격증명·E-CTL 운영 현황 | — |
| `/trading/portfolio` | `workspace-ui`의 무토큰 전 계좌 자동 잔고 cache·실시간 평가·일별 TWR | — |
| `/trading/builder` | `workspace-ui`의 전략 빌더 | `3000` |
| `/backtest` | `backtester-ui` | `3001` |
| `/trading/markets/agents` | `workspace-ui`의 TradingAgents 실행 보드 | `2999` Jinja 대체 |
| `/agents` | 위 실행 보드로 308 호환 이동 | `2999` Jinja 폐기 |
| `/trading/watch-bot` | `workspace-ui`의 dry-run 워치봇 | `3003` |
| `/watch-live` | `watch-bot-live-ui` | `3004` |
| `/api`, `/health` | `api-gateway` (WebSocket `/api/realtime` 포함) | internal `2997` |
| `/core` | `core-engine` | internal `2998` |
| `/context` | `context-service` | internal `8003` |

TradingAgents 실행 보드는 `GET /api/trading-agents/runs`의 상태·메타·진행도·큐
요약만 주기적으로 읽고, 행을 선택했을 때 `GET /api/trading-agents/runs/{runId}`로
상세를 읽는다. Markdown 원문·HTML·보고서 섹션은 상세 응답에만 존재한다.

서비스 경계와 전역 레일의 14개 최상위 화면 등재 단일 진실은
`frontend-shared/src/nav/services.ts`의 `SERVICES`/`GLOBAL_NAVIGATION`이고,
`apps/web-gateway/nginx.conf`와 입구 페이지(`apps/web-gateway/html/index.html`)가
그 값을 따라갑니다. TS를 읽지 못하는 두 곳은 손으로 맞추므로 **바꿀 때 셋 다** 봅니다.

동작 원리에서 중요한 점:

- Next 앱은 `basePath`를 컨테이너 공개 prefix와 같게 **빌드 타임에 심습니다**
  (`NEXT_PUBLIC_BASE_PATH` build arg). `workspace-ui`의 시세·빌더·dry 워치봇은
  `/trading` basePath 하나를 공유하고 실주문만 `/watch-live` 이미지로 갈립니다.
  nginx는 prefix를 **떼지 않고** 그대로 넘깁니다 — 떼면 앱이 요청하는 `/trading/_next/...`와 업스트림이
  기대하는 `/_next/...`가 어긋나 정적 자산이 전부 404 납니다.
- `2999` FastAPI는 실행·보고서 API 런타임으로만 남아 내부에서
  `WEB_BASE_PATH=/agents`에 마운트됩니다. Jinja/정적 UI는 삭제됐고 사용자의
  `/agents` 북마크는 nginx가 `/trading/markets/agents`로 이동시킵니다.
- 프런트의 API 호출은 전부 origin 상대경로(`/api/...`)라 basePath와 무관하게
  게이트웨이 한 곳으로 모입니다. 실시간 WebSocket도 `2997` 직결이 아니라
  같은 포트의 `/api/realtime`을 씁니다(`NEXT_PUBLIC_SAME_ORIGIN_WS=1`).
- 모든 최상위 화면은 `GlobalNavRail`의 같은 등재 목록으로 서로 오갑니다. desktop은
  본문 왼쪽 세로 레일, 900px 이하는 본문 위 가로 레일이며 fixed overlay가 아니라 flex
  sibling이라 본문·주문 CTA와 겹치지 않습니다. 다른 basePath도 있으므로 일반 `<a>`로
  전체 로드하고, 실전 워치봇은 모의 화면과 분리된 danger 항목입니다.
- 직결 host 포트(`2999`, `3000`~`3004`, `8010`, `8011`)는 **폐기**됐습니다.
  웹 접근은 `8080` 하위 경로가 유일하며, 호스트 게시 `3097`(내부 2997)/`3098`(내부 2998)/`3096`(내부 2996)/`6380`(내부 6379)만 호스트
  상주 도구·긴급 진단용으로 `127.0.0.1` 바인딩으로 남습니다(LAN 비노출).
  이 계약은 `tests/architecture/compose_contracts.py`가 단언합니다.

### 3.1 서비스 목록

| 서비스 | 역할 | 접근 경로(호스트 기준) |
| --- | --- | --- |
| `web-gateway` | 단일 진입 nginx 리버스 프록시 + 입구 페이지 | `:8080` (유일한 웹 진입점) |
| `tradingagents-web` | TradingAgents 실행·보고서 API 런타임(Jinja UI 없음) | Gateway 내부 프록시 전용(`2999`) |
| `tradingagents-cli` | `tradingagents` 명령 실행용 profile 서비스(web와 이미지·데이터 공유) | `--profile cli`에서만 생성 |
| `context-service` | KR/US context bundle, stock info panel, source snapshot API, 공용 DB 캐시 API | `:8080/context/` (internal `8003`) |
| `api-gateway` | Go API gateway, 4사 셀 단위 상품시세·주문·계좌 bridge, TradingAgents/context/Lean 프록시 | `:8080/api/` (진단용 `127.0.0.1:3097`, 내부 2997) |
| `core-engine` | Rust 실시간 WebSocket, 전략 실행, 주문, watch-bot runtime, graph/미장 세션 연구 백테스트. Compose의 glibc 아레나 상한 2; `scripts/m1-memory-probe.py`는 격리 원장/증명 메모리 재현 | `:8080/core/` (진단용 `127.0.0.1:3098`, 내부 2998) |
| `lean-backtester` | `.kis.yaml`을 Lean Python/CSV로 변환하고 `quantconnect/lean` 실행 | internal `8002` |
| `workspace-ui` | 시세 보드·전략 빌더·dry-run 워치봇 통합 flavor | `:8080/trading` (internal `3000`) |
| `backtester-ui` | 백테스트 UI | `:8080/backtest` (internal `3000`) |
| `watch-bot-live-ui` | live-order watch-bot UI | `:8080/watch-live` (internal `3000`) |
| `ls-coordinator` | LS REST 자격증명·OAuth·실제 HTTP를 단독 소유하는 TR allowlist/유량/lane/원장 egress | 진단용 `127.0.0.1:3096` (internal `2996`) |
| `ls-market-feed` | LS 국내 전종목(2,697) + **미장 전종목(12,228)** 실시간 체결/호가 Redis publish, 기존 system shard의 `IJ_` 대표지수 3종 측정 기록 | internal `8010` (헬스) |
| `market-screener` | Redis tick 구독 기반 급등 후보 랭킹 | internal `8011` (헬스) |
| `nxt-archiver` | NXT 일별 원천·독립 달력 raw/page walk·달력 후보 생성, 로스터·최근 2거래일 리컨사일(CSV는 RO) | 내부 상주 작업(매일 20:35 KST) |
| `redis` | 실시간 tick/session/screener 버스 | 진단용 `127.0.0.1:6380`(내부 6379) |
| `postgres` | context-service 정형 저장소 | 진단용 `127.0.0.1:5432` |

### 3.2 헬스체크 계약

정책은 **Compose healthcheck=readiness, 프로세스 재시작 감시=liveness**다. 애플리케이션 HTTP
서비스는 `/health/live`와 `/health/ready`를 제공하고, 기존 `/health` 또는 `/api/health`는
호환 alias로 남긴다. `tradingagents-web`은 `WEB_BASE_PATH=/agents`이므로 실제 내부 경로가
`/agents/health/live`·`/agents/health/ready`다.

| 분류 | Compose 서비스 | probe |
| --- | --- | --- |
| readiness | `api-gateway` | `:2997/health/ready` (컨테이너 내부; 호스트 3097) |
| readiness | `core-engine` | `:2998/health/ready` (내부; 호스트 3098) |
| readiness | `lean-backtester` | `:8002/health/ready` |
| readiness | `tradingagents-web` | `:2999/agents/health/ready` |
| readiness | `context-service` | `:8003/health/ready` |
| readiness | `ls-coordinator` | `:2996/health/ready` (내부; 호스트 3096) |
| readiness | `ls-market-feed` | `:8010/health/ready` |
| readiness | `market-screener` | `:8011/health/ready` |
| UI 존치 | `workspace-ui` | `:3000/trading` |
| UI 존치 | `backtester-ui` | `:3000/backtest` |
| UI 존치 | `watch-bot-live-ui` | `:3000/watch-live` |
| proxy 존치 | `web-gateway` | `:8080/` |
| 비HTTP 존치 | `redis` | `redis-cli ping` |
| 비HTTP 존치 | `postgres` | `pg_isready` |

Gateway의 `/health/live`는 자기 프로세스만 확인한다. `/health/ready`와 기존 `/api/health`는
직접 hard dependency인 core-engine·Lean·TradingAgents·context-service·ls-coordinator를 집계하며,
하나라도 준비되지 않으면 503이다. market feed와 screener는 Gateway의 직접 hard dependency가 아니어서
여기서 재집계하지 않고 각자의 Compose readiness가 감시한다. Web Gateway의 `/health/live`·
`/health/ready`는 nginx가 이 최상위 Gateway 경로를 그대로 프록시한다. cold start 실측에서
coordinator는 방화벽 source-set·계약 로드까지 51초, feed는 31-shard 복구까지 146초가 걸렸으므로
Compose `start_period`는 각각 60초·180초다. 이 시간 동안 503은 실패 누적이 아니라 `starting` 상태다.

### 3.3 데이터 볼륨과 운영 마운트

Compose 서비스는 기본 15개와 `cli` profile 1개다. Track D cutover 이후 각 writer는 자기
앱 루트를 `/app/data`로 받고, 필요한 공유 데이터만 exact sub-mount로 받는다. 거대 공용
bind와 구경로 fallback은 없다.

| 호스트 bind 기본값 | 소비 서비스 | 컨테이너 경로·모드 | 역할 |
| --- | --- | --- | --- |
| `${CONTEXT_SERVICE_DATA_DIR:-./data/context-service}` | `context-service` | `/app/data` rw | bundle/cache/NPS/raw/normalized |
| `${TRADINGAGENTS_DATA_DIR:-./data/tradingagents}` | TradingAgents web/CLI | `/app/data` rw | reports/cache/memory/state |
| `${BACKTESTER_DATA_DIR:-./data/backtester}` | `lean-backtester` | `/app/data` rw | template/workspace/cache/MCP |
| `${API_GATEWAY_DATA_DIR:-./data/api-gateway}` | `api-gateway` | `/app/data` rw | Gateway 전용 상태·operator audit·portfolio snapshot |
| `${CORE_ENGINE_DATA_DIR:-./data/core-engine}` | `core-engine` | `/app/data` rw | auto-trading 상태·KIS runtime token |
| `${OPERATIONS_DATA_DIR:-./data/operations}` | coordinator rw, core ro | `/app/data` 또는 `/app/data/operations` | LS 원장·repair checkpoint·firewall state |
| `${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}` | core rw, API/Lean/NXT ro | `/app/data/candle-store` | 국내·미국 주가 캔들; NXT 아카이버의 바깥 RO 층 |
| `${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}/nxt` | `nxt-archiver` | `/app/data/candle-store/nxt` rw | `_roster.json` tmp→rename 원자 교체 전용 overlay |
| `${CANDLE_STORE_DATA_DIR:-./data/candle-store/equity}/nxt/{1m,D,W,M,Y}` | `nxt-archiver` | 같은 이름의 하위 경로 ro | CSV 쓰기를 차단하는 최내곽 재-overlay |
| `${CANDLE_INDEX_DATA_DIR:-./data/candle-store/index}` | core rw, Lean ro | `/app/data/candle-store/index` | LS 기준 국내·미국 benchmark index; 승인된 미국 지수 오염 행만 KIS 증적값 |
| `${CANDLE_DERIVATIVES_DATA_DIR:-./data/candle-store/derivatives}` | core rw | `/app/data/candle-store/derivatives` | LS 국내·해외 파생 캔들 |
| `${CANDLE_BONDS_DATA_DIR:-./data/candle-store/bonds}` | core rw | `/app/data/candle-store/bonds` | KIS 개별 장내채권·Toss 국채금리 지표 캔들 |
| `${INVESTOR_FLOW_DATA_DIR:-./data/candle-store/investor-flow}` | core rw, API ro | `/app/data/investor-flow-store` | 투자자 흐름 스토어 |
| `${SHARED_DATA_DIR:-./data/shared}` | API/core/feed/Lean | `/app/data/shared` | 종목 catalog·market trends·공유 전략 |
| `${DIAGNOSTICS_DATA_DIR:-./data/diagnostics}` | API/context 및 observer | exact child mount | 서비스별 진단·운영 관측 산출물 |
| `${NXT_ARCHIVER_DATA_DIR:-./data/nxt-archiver}` | `nxt-archiver` | `/app/data` rw | NXT 원본 archive·리컨사일 작업 상태 |
| `${STRATEGY_BUILDER_DATA_DIR:-./data/strategy-builder}` | `api-gateway` | `/app/data/strategy-builder` rw | builder/workspace state |
| `${POSTGRES_DATA_DIR:-./data/postgres}` | `postgres` | `/app/data` rw (`PGDATA=/app/data`) | live DB cluster |
| `${TRADINGAGENTS_TOSS_EXPORTS_DIR:-./data/tradingagents/toss-exports}` | TradingAgents web/CLI, context-service | `/app/data/toss-exports` ro | Toss export 입력 |
| 이미지 내 `/app/scripts`·`/app/contracts` | `nxt-archiver` | `IMAGE_REVISION` 빌드로 고정 | 달력 코드·검토된 규정/공지 원문·N2 창 계약 |
| `/var/run/docker.sock` | `lean-backtester` | 동일 경로 rw | 데이터가 아닌 Lean 실행 제어 마운트 |

Redis는 RDB/AOF가 꺼진 비영속 cache이며 image가 선언한 anonymous `/data` mount를 예외로
존치한다. tmpfs 전환은 cutover 위험만 늘려 기각했다. context-service의 소스트리 경로
`apps/context-service/data/context-service/`는 런타임 원장이 아니며 Git ignore로 재생성을
차단한다. 로컬 소스 실행 fallback도 모듈 위치에서 저장소 최상위를 확인한 뒤
`data/context-service`만 선택한다. observer 정본은 `data/diagnostics/operations/`이고
systemd timer의 경로·발화 주기는 Compose와 같은 신규 경로 계약을 쓴다. P4c는 오프라인 SQL
dump 132,864행을 candle store와 전수 대조한 뒤 PostgreSQL `market_candles`와 dump를 제거했다.
승인 disposition·공식 근거·요약은 `data/operations/p4c-e4-*-20260902.*`에 보존한다.

U2 포트폴리오는 무토큰 GET `snapshots/overview/performance`가 동일 exact-key 페이지 DTO를
제공하고 `public-performance`의 날짜·상대수익률 전용 기존 DTO를 보존한다. 페이지 진입은 영속
Overview cache를 먼저 표시한 뒤 키움을 포함한 4사 `fast_balance` singleflight에 자동 합류한다.
페이지 v3는 통화별 native 금액·현금 basis를 제공하고 거래·cash flow·실계좌번호·원문 오류는
노출하지 않는다. 구 page2의 새 항목은 unavailable이며 모든 GET은 `no-store`다.
`POST snapshots/capture`만 startup-loaded operator bearer와 60초 one-shot challenge,
`portfolio_snapshot_capture` 원장을 쓴다. Gateway는 매일 America/New_York 16:10에
`daily_full`을 실행해 별도 secret-free automation ledger와 세 scope snapshot을 남기며 재시작
catch-up·휴장일 dedupe·DST를 처리한다. 저장 경로, KIS `portfolio_read` 3-tuple, broker rate와
TWR 정본은 `docs/open-trading-api/portfolio-read-model-and-snapshots.md`다.
`portfolio/capture.go`는 동일 입력 세 scope intent와 원본 재개를, `capture_day.go`는 날짜별
조회 전 등록 계좌 구성·완전성 증거를 보존한다. `handlers/n13_stage3_review_test.go`는
등록 선저장·쓰기 실패 시 조회 금지와 통화별 결손 격리 반례를 고정한다. `native.go`의 decimal 금액과 `portfolio-contract.ts`의
strict page3/projection2 소비자가 수량×평균단가 가중합계를 공유한다.
PortfolioPanel의 `portfolio.module.css`는 표/모바일 카드를 한 접근성 트리로 표시한다.
`scripts/test-n13-stage3.py`는 실제 저장·HTTP·DTO 회귀 선택을 고정하며 관련 4TZ로 실행한다.

N4 비용 경계는 `cost-pricing-defaults.json`의 `market_charges/broker_pricing/
broker_cost_sources/fx_pricing`을 strict-load하고, 계좌별 파일에는 숫자 leaf patch만
원자 저장한다. `POST /api/portfolio/projection`은 마지막 성공 Overview와 클라이언트의
같은 SSE 가격만 읽어 1초 throttle의 가정 청산 수익률을 내며 브로커 refresh나 TWR
snapshot을 바꾸지 않는다. NAV는 키움 `kt00001.d2_entra`, LS `charge=0+sunamt1`을
사용하고 토스 buying power는 현금에서 제외한다. snapshot v2는 `nav_basis`와
`break_before`로 v1 계보를 끊고 v1 파일을 보존한다.

컨테이너 시작 단계도 같은 경계를 지킨다. TradingAgents entrypoint는 `/app/data` 전체를
재귀 변경하지 않고 `reports/cache/memory/state` 네 RW child만 UID/GID 1000으로 맞춘다.
따라서 nested RO `toss-exports`를 순회하지 않는다. API/core 공용 entrypoint도 각 서비스가
RW로 제공한 `backtester/shared` exact mount 안에서만 디렉터리와 기본 template을 준비한다.

### 3.4 HTTP 오류 응답 계약

HTTP 비-2xx 응답의 공통 형태는 `{"code": string, "message": string, "details": any}`이며
`message`는 반드시 비어 있지 않다. 상태별 code와 서비스별 fixture의 기계 판독 정본은
`apps/open-trading-api/contracts/http-error-contract.json`, 전체 이행표와 제외 사유는
`docs/http-error-contract.md`에 있다. watch-bot의 HTTP 200 in-band 결과, 명시 broker raw
pass-through, core-engine `/api/ls/*`의 broker-origin 502, R4.2 unreadable/R4.3 write failure는
이 1단계의 HTTP transport 정규화 대상이 아니다. 프런트 공용 파서는 표준 `message`를 우선하면서
이행 기간의 `detail`·`error`와 broker code를 함께 읽는다.

## 4. 핵심 실행 경계

### 4.1 백테스터

`3001`의 사용자-facing 백테스트는 요청 의미에 따라 Gateway가 두 엔진으로 분기합니다.

```text
backtester-ui:3001
  -> api-gateway /api/backtest/*
     -> 단순 국장 KRX 단일 시계열: lean-backtester:8002 -> quantconnect/lean
     -> graph·미장·NXT·통합: core-engine Rust backtester
```

`lean-backtester`는 잡마다 `mtd-lean-<job_id>` 이름과 전용 소유 라벨을 붙인 컨테이너를
실행합니다. 기본 자원 상한은 메모리 2GiB·CPU 2·PID 512이고, 서비스 내부 동시 실행은
기본 2개로 제한합니다. 실행 timeout에는 해당 이름의 컨테이너를 정확히 강제 회수하며,
서비스 기동 때는 전용 라벨이 붙은 잔존 컨테이너만 한 번 정리합니다. 잡별 workspace와
상태 원장은 계속 `workspace/lean/`에 영속합니다.

Rust job id는 `bt-*`, Lean job id는 `lean-*`라 상태·결과·삭제가 같은 Gateway 표면에서 결정적으로
분기됩니다. A/B 비교와 결정적 PDF factsheet는 Rust job 전용이며 Gateway
`/api/backtest/compare`, `/api/backtest/:job/factsheet.pdf`와 UI가 소비합니다. 비교는 symbols·기간·
interval·market/session·비용·fill/PIT 등 assumption 전체가 같은 두 결과만 허용합니다.

`/backtest` Lean 변환 경로는 국장 KRX 단일 시계열 `entry`/`exit` 전략만 실행합니다.
`strategy.trading`, `strategy.graph`, `series_target`, `series_timeframe`, `candle_reference`, `action`
처럼 stage-builder 런타임 의미가 필요한 YAML과 미장·NXT·통합 요청은 Rust로 보냅니다.

3001 `lean-backtester`는 공유 `data/candle-store/equity`만 읽어 국내·미국 시세를 잡별 Lean CSV로 투영합니다. 범위 결손은 broker·Postgres·로컬 cache로 보충하지 않고 데이터 부족으로 실패합니다. beta/alpha 벤치마크도 중앙 `data/candle-store/index/{krx,us}/{timeframe}/{target}.csv`를 요청 구간 workspace에 투영합니다. 이 지수 store는 LS를 기준으로 하되 V1a가 독립 KIS 증적으로 `ls_source_corruption`을 확정한 17행만 행 단위 수리하며, 런타임 KIS 폴백이나 더미 계열은 허용하지 않습니다. 데스크와 전략/watch-bot도 같은 파일 기반 candle store를 단일 원장으로 사용합니다.

`backtester/frontend`의 `app/backtest/page.tsx`는 프리셋·YAML, 종목 workspace, 파라미터·기간·시장·
세션·venue·비용, 비동기 job과 12시간 sessionStorage 재연결, 결과·A/B 비교·factsheet 다운로드를
응집합니다. 미장은 `daytime/premarket/regular/after`를 고르고 지원하는 분봉만 보냅니다. Rust
request/result는 market/session을 assumption으로 남기고 미국 store를 ET 범위와 선택 세션으로
실제 절단합니다. benchmark 존재 여부는 시장 판별에 관여하지 않으며 미국 일봉 보조계열은 ET
16:00 이후에만 보입니다. 호출 경계는 `lib/api/backtest.ts -> api-gateway /api/backtest/*`입니다.

### 4.2 전략 빌더와 watch-bot

신규 전략 편집 UI는 알고리즘 드로잉이 아니라 스테이지 기반 폼입니다.

```text
지표 -> 진입 조건 -> 트레이딩 스테이지 -> 청산 조건 -> 리스크 관리 -> 전략 정보
```

- `entry`: 미보유 상태에서 진입 판단
- `trading`: 진입 이후 청산 전까지 추가매수/분할매도 판단
- `exit`: 최종 청산 조건
- `risk`: 손절, 익절, trailing, 시간/레짐 계열 리스크

각 조건은 대상 series, 봉 종류, 현재봉/완성봉 기준을 명시해 watch-bot과 실행 경로가 같은 의미를 보도록 유지합니다.

Rust 실행 엔진의 빌더 지표 배선은 `core-engine-rust/src/indicator_map.rs`가 단일 정본입니다. 이 모듈이 빌더 지표 id·output·이름 있는 파라미터를 `dsl::resolve_series`가 소비하는 런타임 이름과 위치 파라미터로 변환하고, `strategy.rs`의 DSL 문자열 생성과 `graph_runtime/interpreter.rs`의 그래프 평가가 같은 결과를 소비합니다. 그래프 플랜은 `model.rs`에서 `$param` 지표 종류를 먼저 실제 id로 확정한 뒤 이 정본을 조회합니다. 따라서 파라미터는 JSON map의 알파벳 순서가 아니라 지표 함수 시그니처 순서로만 전달되며, 런타임 고유 별칭(`bb_upper`, `macd_signal` 등)도 같은 정본을 역참조합니다. 실행할 수 없는 지표는 조립 단계에서 오류로 막습니다 — 스테이지(레거시 합성) 경로는 `build_plan_from_legacy_strategy`가, `builder_state`와 명시적 `strategy.graph` 경로는 세 경로 공통 관문인 `validate_watch_bot_nodes`가 지표 노드마다 정본을 조회해 판정합니다. 통과시키면 `resolve_series`가 모르는 이름에 전 구간 NaN을 돌려주고 그 별칭을 쓰는 조건이 비교마다 조용히 거짓이 되어 진입·청산이 영원히 안 납니다.

그래프 평가 구현은 `graph_runtime/interpreter.rs`, 지표 계산 구현은 `indicators.rs`에 두고, 큰 회귀 묶음은 각각 `graph_runtime/interpreter_tests.rs`와 `indicator_tests.rs`로 분리합니다. 테스트 모듈은 구현 모듈의 자식으로 포함되어 비공개 함수까지 같은 범위에서 검증하지만 production 구현 파일의 구조와 탐색 경계를 늘리지 않습니다.

beta/alpha는 일반 단일종목 지표가 아니라 `graph_runtime/model.rs`의 노드별 benchmark 요청과 `benchmark_store.rs`의 지수 스토어를 사용합니다. `series_fetch.rs`는 국장 `t8409/t8429`, 미장 `t3518`로 writer가 준비한 시장·세션·주기별 파일만 읽고 정확 timestamp 교집합이 `period+1`개인지 확인합니다. 스토어가 실제 입력 봉의 최종 시각을 덮지 못하거나 최소 봉 수보다 짧으면 E1 durable store-miss 요청을 남기고 실패하며 소비자 안에서 LS 증분 갱신을 시작하지 않습니다. watch-bot은 활성화 전에 같은 capability를 검사해 실제 auto 해석값을 실행 snapshot에 보존하며, 런타임 준비 실패는 HOLD와 경고 이벤트로 표시합니다. Rust replay/backtester와 LEAN projection 모두 평가 종료시각 뒤 봉과 다른 세션 봉을 넣지 않습니다.

Python 빌더 미리보기와 Rust 실행 엔진이 함께 지원하는 일반 지표의 수치 계약은 `apps/open-trading-api/tests/fixtures/indicator-parity/`의 단일 OHLCV CSV와 골든 JSON으로 검증합니다. Python `strategy_builder/tests/test_indicator_parity.py`와 Rust `indicator_tests.rs` 단위 테스트가 같은 파일을 읽으며, Wilder 지표는 `alpha=1/period`뿐 아니라 period-SMA seed와 워밍업 인덱스도 동일해야 합니다. 별도 벤치마크 계열이 필요한 beta/alpha는 `tests/fixtures/beta-alpha-runtime.csv`를 Python·Rust·생성 LEAN 코드가 함께 읽어 population beta와 `rf=0` 봉당 alpha(%)를 `1e-9`로 대조합니다. Builder에만 있고 Rust 실행 배선이 없는 지표는 런타임 구현 전까지 이 교차 실행 계약에 포함하지 않습니다.

전략 빌더는 2026-08-12 S3 승격 이후 다음 구조입니다.

- **신 표현층 `components/board/builder/`**: `BuilderWorkspacePage`가 정식 `/trading/builder`를 구현합니다. `editors/`의 `IndicatorSelector`, `ConditionBuilder`, `RiskManager`, `MetadataEditor`, `PreviewPanel`, `CustomStrategyList`는 기존 BuilderState 편집 로직을 그대로 보존하면서 BoardShell·ds 토큰 표면 안에서 동작합니다. 이전 `components/builder/`, `/builder/wiki`, design-preview 래퍼는 역참조를 끊고 삭제했습니다.
- **상태·저장 경계**: `useStrategyBuilder` 한 reducer가 지표·진입/트레이딩/청산 조건·리스크·알고리즘 상태와 YAML v2를 관리하고, `useLocalStrategies`는 workspace-state 볼륨을 원본으로 localStorage를 병합 캐시로 사용합니다. 기본 전략은 `/api/strategies/templates`의 YAML을 `parseYamlToBuilderState`로 읽으므로 프리뷰 초안 스키마로 축소되지 않습니다.
- **조합 UX**: 163개 지표 카탈로그와 파라미터 편집, 조건별 AND/OR·비교·대상 series·봉 문맥·드래그 순서, 트레이딩 액션을 유지합니다. `lib/builder/primitiveRecommendations.ts`가 실제 entry/trading/exit operator·operand·AND/OR와 graph edge·loop·expression을 읽어 부족한 비교·논리·수학·입력·제어 primitive를 추천합니다. 편집 가능한 항목은 해당 단계로 이동하고, 현 폼이 만들 수 없는 산술 expression은 지원되는 것처럼 자동 삽입하지 않습니다.
- **평가 시점 계약**: `평가 시점` 탭은 `bar_close`·`quote_tick`·`session_open`·`session_close`·`order_fill`·`position_closed` 여섯 값을 복수 선택하고 사건 의미와 라이브/백테스트 지원 범위를 표시합니다. YAML의 `strategy.graph.entrypoints[]`가 정본이며 구 `entry_trigger`는 호환용 단일 mirror입니다. 스테이지 빌더는 선택 entrypoint들을 공통 전략 시작 가지에 연결하고, 고급 graph는 entrypoint별 가지를 보존합니다. fill 계열 entrypoint를 고르면 일반 조건 편집기에 읽기 전용 `event.side`·`event.fill_qty`·`event.fill_price`·`event.order_id`가 나타나며 숫자와 주문 식별 문자열을 YAML 왕복·Rust operand 런타임이 같은 뜻으로 비교합니다. Rust 인터프리터는 현재 `event.kind`와 일치하는 entrypoint에서 도달 가능한 가지만 평가하고 `event.*` 값을 이전 사건과 섞지 않습니다. 전략과 비활성 잡 저장은 여섯 값을 모두 보존하며, 실제 replay가 없는 라이브 전용 사건이 포함되면 시그널 프리뷰·백테스트와 dry-run 잡 시작·활성화·즉시 실행을 공통 사유로 선행 차단합니다. fill-only 잡도 비활성 저장은 허용하고 소유 pending 주문이 없는 시작만 dead-start로 거부합니다.
- **백테스트 경계**: 빌더 안에 실행되지 않는 버튼은 두지 않습니다. `/backtest` 링크가 현재 사용자-facing QuantConnect Lean UI로 이동하며 실제 빌더 전략과 LEAN 지원 범위의 차이는 4.1 계약을 따릅니다.

dry/live watch-bot UI는 같은 `/watch-bot*` 내부 라우트와 새 디자인 표현층을 쓰되, dry는 `workspace-ui`, live는 `watch-bot-live-ui`에 둡니다. API prefix와 런타임 데이터 파일은 계속 분리합니다.

- **신 표현층 `components/board/watch-bot/`**: `WatchBotWorkspacePage`(계좌·성과·잡/종목 표·잡별 조작·킬스위치·dry→live 승격)가 워크스페이스를 조립하고, `WatchBotRiskAlerts`가 킬스위치·오류·복구·신규 서킷 트립과 브라우저 Notification 권한을 한 주의 슬롯에서 관리하며, `WatchBotRiskPanel`이 노출·집중도와 작업별 일일손실/드로다운/연속손절/동시보유 서킷 여유를 항상 표시합니다. 두 리스크 컴포넌트는 `lib/watch-bot/risk.ts`의 순수 계산과 기존 15초 대시보드 폴 결과만 소비해 별도 API 호출을 만들지 않습니다. 그 밖에 `WatchBotJobPage`(`?tab=` 개요/종목/성과분석/설정/이벤트 5탭), `WatchBotStockPage`(종목 손익 히어로·포지션/신호·레짐/주문·체결·이벤트), `WatchBotStockChart`(D/W/M × J/NX/UN, 체결 마커), `WatchBotJobForm`(6단 생성/편집), `WatchBotAnalyticsPanel`로 구성합니다. 이전 `components/watch-bot/` Tailwind 표현 트리와 전용 helper/preset은 역참조를 끊고 삭제했습니다.
- **응집 상태 경계**: `useWatchBotWorkspaceController`가 dashboard/detail cache, 선택 잡, busy/error/message, 마지막 성공 stale 상태, 액션 뒤 강제 재조회, 늦은 응답 무시, live 확인 상태를 한 reducer 경계에서 관리합니다. `useVisiblePolling`은 최초 GET과 15초 폴을 visibility/focus 복귀 규약으로 공유합니다. 설정 폼은 서버 설정을 한 번만 시드하고 `updated_at`이 달라지면 사용자 입력을 덮지 않은 채 명시적 재로딩 배너를 표시합니다.
- **사건 실행 UI**: `WatchBotJobForm`은 선택 전략의 모든 `graph.entrypoints[]`를 표시하고 국장 `J/NX/UN`·미장 `daytime/premarket/regular/after` 명시 세션을 저장합니다. `lib/watch-bot/runtime-events.ts`가 dry/live·시장/세션·브로커 자격증명·fill-only dead-start 게이트와 실제 LS/브로커 소스 설명을 계산하며, 잡 상세는 코어 `runtime.event_sources`의 시세 스트림·체결통보·주문이력 대사 상태를 표시합니다. 실행 불가 조합도 편집·비활성 저장은 허용하고 `모의실행에서는 '실전 전용' 평가 시점이 포함된 잡을 시작할 수 없습니다` 같은 정확한 차단 사유를 시작 표면에 표시합니다.
- **순수 도메인 `lib/watch-bot/`**: `analytics.ts`가 자산곡선·drawdown·벤치마크·종목 오버레이·위험조정 성과·비용/회전율·reconciliation 계산을, `job-payload.ts`가 생성/편집 payload와 BuilderState·nullable 필드 보존을, `format.ts`/`pnl.ts`가 표기 정본을 담당합니다. 폼 reducer·검증·안전 경고는 `components/board/watch-bot/useWatchBotJobFormState.ts`와 같은 경로의 단위 테스트에 있습니다.
- **dry/live API 경계**: `lib/api/watch-bot.ts`의 모든 함수는 `kind`를 필수로 받고 `watchBotWorkspaceEndpoint` 한 곳에서 `/api/auto-trading/dry-run + paper` 또는 `/api/auto-trading/live-order + prod`를 함께 파생합니다. 양쪽 kind를 받는 유일한 동작은 비활성·미확인 payload로 복제하는 dry→live 승격입니다. USD 원장은 Rust 내부에서 1/10,000 고정소수 정수로 유지하고 이 API 경계에서만 표시 달러로 환산합니다. live start/run/save-and-run은 UI 확인과 서버 `live_confirmed`를 함께 요구하며, 조회 실패 때 목업으로 강등하지 않고 마지막 성공 데이터+stale 또는 명시적 무데이터 오류만 표시합니다.
- **그래프 트리거 실행 경계**: 작성 계약은 위 여섯 트리거이며 `graph.entrypoints[]`의 모든 시작점을 보존합니다. completed-bar 폴링은 `bar_close`와 실제 세션 경계만 열고, `quote_tick`·`order_fill`·`position_closed`는 해당 라이브 사건이 들어온 경우에만 정확 사건 evaluator로 실행합니다. `watch_bot/event_runtime.rs`가 브로커 독립 사건 봉투, provider/account/order/fill 지속 dedupe, 재기동 inbox와 종목별 quote coalescing을 맡고, `cycle.rs`의 잡별 단일 runner가 polling과 사건을 직렬 처리합니다. 인그레스·직렬 평가 큐는 모두 상한 1,024로 잠기고 quote 병합과 인그레스 포화를 각각 진단으로 노출하며, fill·position·session은 드롭 대신 backpressure로 FIFO를 보존합니다. accepted 사건은 workspace 파일에 먼저 fsync되고 그래프·원장 결과와 processed 표식은 같은 원자 저장으로 끝납니다. 지원되지 않는 실행 조합은 `bar_close`로 강등하지 않습니다.
- **프리뷰·백테스트 재현 경계**: `/api/strategy/execute`와 Rust backtest는 `live_only_entry_triggers` 한 분류기를 공유합니다. `quote_tick`·`order_fill`·`position_closed`가 하나라도 있으면 종목·candle·feed·LS를 읽기 전에 구조화 오류로 끝내며, 실제 사건 순서를 OHLC Hold 신호로 위조하지 않습니다. 라이브 watch-bot은 이 프리뷰 가드 밖에서 기존 사건 런타임을 그대로 사용합니다.
- **전종목 스크리너 경계**: `ls-market-feed`가 통합체결 `open/opentime`과 `exchname→last_trade_venue`를 Redis tick에 싣고, `market-screener`는 유효한 LS 통합 시가 기준으로 `@KR` global·KOSPI/KOSDAQ local pool을 각각 결정적으로 순위화합니다. `md:screener:candidates` 배열은 호환 보존하고 `md:screener:metadata` sidecar에 criteria revision·시장/생산자 상태·pool별 qualified/selected/cut을 둡니다. Gateway는 producer rank/score를 재계산하지 않으며 sidecar 부재·파싱 실패·장외 0후보를 `prefilter_details`로 구분합니다.
- **watch-bot 유니버스 선필터**: `watch_bot/universe.rs`는 gateway의 cap·pagination 후보를 LS realtime snapshot의 증명 가능한 단순 AND 조건으로 줄이며, 값이 없는 `session.value`는 평가 목록에 없습니다. authored explicit 종목과 `ownership.rs`의 job-owned qty/unresolved intent 보호 집합은 polling·local filter·event subscription 모두에서 필터·cap 밖에 다시 삽입합니다. Gateway도 국내 거래소 필터 밖 이전상장과 미장 page-out을 full master exact lookup으로 보존하고 찾지 못한 코드는 `missing_protected_codes`로 돌려줍니다. master 결손은 종목별 `master_missing`으로 기록해 신규 BUY·추측 route만 막고, 저장된 generation/원 route가 있는 owned SELL과 다른 종목 평가는 계속합니다. 적용·skip·제외·fetch 실패는 watch-bot event에 남습니다.
- **watch-bot 시장·진입 안전 경계**: 한 잡의 금액 도메인은 `watch_bot/market.rs`에서 KRW 또는 USD 하나로 확정하고 혼합 종목과 국장+미장을 합친 `@ALL`은 `@KR`/`@US` 분리를 요구합니다. 국장은 기존 `candle-store/{krx,nxt}`·국내 계좌/주문과 VI·JIF·세션축 호가 가드를 사용합니다. 미장은 `candle-store/us`와 `ls_overseas_chart.rs`의 ET store+live 캔들, LS `GSC/GSH` 시세·호가, 게이트웨이 해외 잔고·미체결·체결·매수가능·주문 계약만 사용하며 국내 캔들/계좌/주문으로 폴백하지 않습니다. 해외 주문의 조회용 `BAQ/BAY/BAA`는 주문용 `NASD/NYSE/AMEX`로 변환하고 세션에 따라 `daytime-order/order`를 고릅니다. 사용자 진입·강제청산 창과 일일손실 거래일·리밸런싱 주기는 미장 ET, 국장 KST이며, 미장 브로커 잔류 스톱은 명시적으로 지원하지 않습니다. KRW/USD 잡이 같은 워크스페이스에 있으면 종목·잡별 값은 표시하되 통화간 계좌·손익·자산곡선 합산은 하지 않습니다.
- **watch-bot 계좌 위험 정본**: `watch_bot/portfolio_risk.rs`가 실현변동성 sizing, provider/profile/account·currency별 gross/net/종목/sector/factor 노출, timestamp 교집합 상관, KST/ET 거래일 주문수와 rolling 거부율을 계산합니다. 설정·사용량·bounded 주문시도는 job workspace에 함께 저장하며 live는 gateway 전체 계좌 보유, dry-run은 잡 가상 원장만 사용합니다. 활성 한도의 분류·시계열 결손은 신규 BUY를 fail-closed하고 SELL은 막지 않습니다. `WatchBotRiskPanel`과 폼은 이 backend schema/snapshot을 그대로 소비해 프런트 위험 계산 정본을 따로 만들지 않습니다.
- **watch-bot 소유권 영속 경계**: `watch_bot/workspace.rs`가 구조화 user/mode/kind/job identity와 잡별 단조 revision/CAS를, `persistence.rs`가 UTF-8 가역 사용자 경로·legacy 원자 이행·전수 load report와 저장 실패 시 메모리 복원을 맡습니다. 고빈도 런타임 checkpoint는 compact workspace JSON 위에 내용 해시 전후조건을 가진 JSON delta를 fsync하고, 직접 설정 저장 또는 사용자별 누적 32MiB/최초 delta 이후 1시간 중 먼저 도달하는 경계에서 전체 snapshot을 다시 씁니다(매 저장 전 확인, 4,096건 보조 상한). 단일 원소 배열도 키별 diff하며 변경이 없으면 delta를 쓰지 않습니다. 기동 복구는 delta 경로만 인덱스에 두고 본문을 한 건씩 검증·적용한 뒤 체크포인트 fsync·재읽기 검증 후 체인을 삭제합니다. P0 archive도 원본 체인과 종단 해시를 검증하고 작은 종단 체크포인트만 남깁니다. `core-engine-rust --checkpoint-workspace PATH`는 서비스·브로커를 시작하지 않고 기존 대형 delta 체인을 검증한 뒤 원본을 보관하며 체크포인트를 만듭니다. kind를 완전히 열거할 수 없으면 bootstrap을 막되 `manager_api.rs`의 emergency stop은 task를 먼저 중지하고 내구 비활성화 실패를 별도 보고합니다. `ownership.rs`의 공통 scope-axis writer와 workspace broker-observation reducer가 실행 scope와 broker 수량 불일치의 독립 진단 축을 갱신하며 stopped 잡도 포함하고, freshness telemetry는 평가 revision과 분리됩니다. 운영자 조정은 저장 평균원가·동일 scope를 서버에서 강제하고 파생 표시 성과만 다시 계산해 terminal-fill base checkpoint와 append-only 조정 이력을 보존합니다. 삭제는 사전 검사 뒤 task를 중지하고 락 안 최종 gate와 tombstone 역할의 revision을 통과해야 하며, 읽기 손상·중복 identity·delta chain fork·write/fsync/rename 실패는 빈 원장이나 성공 응답으로 강등하지 않습니다.
- **watch-bot 집행·학습 모듈**: `watch_bot/{execution_policy,approval,ownership,regime_policy,long_horizon,research_feedback}.rs`가 각각 유계 cancel-replace/TWAP·참여율/명시 venue, 승인 정책, durable job-owned checkpoint, 지속 regime hysteresis, 장기 thesis·target·fundamental exit, owned closing-fill의 TradingAgents memory 환류를 맡습니다. `fills`는 최근 300개 표시 이력이고 active intent는 cap 밖에 남으며, terminal fill은 수량·원가·실현손익·graph state와 함께 ownership checkpoint에 한 번 접힙니다. live SELL은 job-owned qty를 원천으로 broker available이 줄이는 것만 허용하고 exact 계좌 종목을 확인하지 못하면 별도 사유로 차단합니다. dry-run SELL은 실제 계좌를 합성하지 않고 가상 job-owned qty만 사용합니다. 잘린 legacy position은 종목별 owned 수량/평균가 또는 not-owned를, 구 live 자동 의미는 policy v1 manual/automatic을 각각 API/UI에서 한 번 입장하기 전 주문 생성을 fail-closed합니다. 종목 상세 API는 root order timeline과 trade journal을 제공하고 backtest overlay는 market/session assumption이 같은 결과만 받습니다.
- **Rust 연구 백테스트**: `backtester/{data_loader,series_loader,validation,engine,portfolio,report}.rs`가 시장·세션별 store/ET bounds, rolling OOS, seed 고정 bootstrap, participation/orderbook/stop-gap 체결, PIT membership·feature availability, 다종목 static/rebalance, bounded grid, A/B compare·결정적 factsheet를 담당합니다. 미국 base/self 계열은 선택 세션만 포함하고 daily visibility는 ET 16:00이며, 수수료·체결가·거래시각도 시장별 규약을 사용합니다. Gateway와 UI는 Rust compare/PDF를 직접 소비하고 과거 assumption 없는 결과는 overlay에서 명시 거부합니다.

**모바일 표현 경계(2026-09-02 W5 반영).** 모바일은 별도 도메인 사본 없이 정식 데스크·보드 controller를 그대로 소비합니다. 시장 데스크의 뷰포트 분기는 `components/markets/shared/desk/DeskPage.tsx` 한 곳뿐이며, 한 번 생성한 `useDeskController` 결과를 데스크톱 `DeskLayout` 또는 모바일 `desk/mobile/DeskMobileShell`에 전달하고 `DeskSettingsModal`도 분기 밖에서 한 번만 렌더합니다. 모바일 셸은 `DeskMobileHome`(계좌 요약·워치리스트), `DeskMobileSymbol`(세션·차트·9개 기능 탭), `DeskMobileTicketSheet`(같은 주문 controller)의 홈/종목/티켓 3면 구조이고, 기존 종목 시트와 모바일용 데이터/API 경로는 없습니다. 홈의 국장·미장 선택은 현재 시장을 표시하는 두 개의 의미 있는 링크이고, 워치봇 이벤트는 모바일 카드 표로 바뀌며 지수 워크벤치의 `도구` 토글은 스크롤하는 주 도구군 밖에 고정됩니다. 지표·종목수급·재무는 데스크톱과 같은 패널을 쓰되 모바일에서 `DeskResizable`을 비활성화해 종목 본문만 세로 스크롤을 소유하고, 뉴스·공시·리포트의 넓은 표만 해당 표 래퍼 안에서 가로 스크롤합니다. 삭제된 `MobileWorkspaceNav`와 BoardShell 로컬 aside 대신 `GlobalNavFrame` 하나가 `GLOBAL_NAVIGATION` 12화면 registry를 데스크·보드 desktop/mobile에 동일하게 렌더합니다. 가로 레일은 active 항목을 자동 노출하고, 종목 상세 링크는 `replaceSheetForNavigation`으로 현재 시트 history 항목을 목적지로 교체합니다. `hooks/useSheetHistory.ts`는 그 밖의 종목·티켓·정보·차트 확대·확인 시트를 브라우저 뒤로가기에 연결합니다. 공용 `components/ui/DsConfirmSheet.tsx`는 모바일 주문 정정·취소 확인 표현을 제공하고 데스크톱 주문 확인은 기존 브라우저 확인창을 유지합니다. 투자자 집계·국민연금·TradingAgents 위성 보드는 같은 조회 결과를 `components/ui/MobileDataCard.tsx`의 핵심 4열 요약과 네이티브 상세 확장으로 표현하며, `DeskResizable.maxHeight`는 모바일 표시만 `60dvh`로 제한하고 데스크톱과 공유하는 저장 높이는 바꾸지 않습니다. `backtester/frontend`는 앱이 분리돼 있으므로 `BacktesterShell.tsx`가 동일 서비스 목적지의 5탭 모바일 하단 탐색을 자체 렌더하며, 실행 바는 그 위에 고정합니다. 두 Next 앱의 React 구조는 따로 유지하되 높이·안전영역·활성 표현은 `frontend-shared/src/design/primitives.css`의 `ds-m-nav`/`ds-m-nav-item`, 바텀시트 배치는 `ds-m-sheet-*`, 고정 주문 바 배치는 `ds-m-cta` CSS 계약을 함께 소비합니다. 반응형 경계는 1180/900/600으로 통일하고 앱별 화면 그리드·본문·버튼 표현만 각 `src/app/globals.css`에 남습니다. `strategy_builder/frontend/public/`은 basePath 상대 manifest와 MTD 아이콘 원본/PNG를 보관하고, `app/layout.tsx`가 `APP_FLAVOR=workspace` 빌드에만 설치 메타를 연결합니다. `watchbot` 플레이버에는 manifest·apple-touch 메타가 없으며 Service Worker는 두 플레이버 모두 사용하지 않습니다.

N13 U7의 `desk/live/us-watchlist.ts`는 마지막 성공 목록·요청 세대와 기존 ET 시세 근거를 분리한다. `scripts/test-n13-u7.py`가 nullable 가격·목록/시세 오류 및 지정 소비자의 검사를 실행한다.

Phase-3 S4에서 `system-status`, Track P에서 `portfolio`를 같은 registry에 추가했으므로 위 W5 시점의 12화면은 현재 14화면이다. 레일의 렌더·반응형 계약은 그대로다.

### 4.3 실시간 시세와 시장 데스크

- 공용 시간·표현 헬퍼는 서비스/언어 경계를 넘겨 재사용하지 않습니다. Go는 패키지별 `kstZone` 1벌, Rust는 `core-engine-rust/src/util.rs`, context adapters는 `_clock.py`, TradingAgents는 `web/_market_clock.py`를 각각 사용합니다. KST는 고정 +09:00이고 미장 ET는 DST가 있는 `America/New_York` 세션 계약이라 하나의 임의-zone 헬퍼로 합치지 않습니다. 두 Next 앱의 바이트 동일 포맷은 `frontend-shared/src/utils/desk-format.ts`가 정본이고 공식 sync가 생성 사본을 배포하며, 앱의 안정 공개 경로는 `lib/markets/shared/desk-format.ts`입니다. 분봉 함수는 실제 UTC epoch의 초/밀리초 단위를 이름에 밝히고, 일봉 함수는 `YYYYMMDD`를 그 날짜의 UTC 자정 epoch로만 바꿉니다. 통화 기호·부호·소수 자릿수가 다른 표현은 각 소비자에 남습니다.
- 국장 시간표의 언어 경계 정본은 `contracts/domestic-session-contract.json` v2입니다. 시간 숫자는 named boundary 한 벌에만 두고 NXT 프리 08:00~08:50·메인 09:00:30~15:20·접수 제한 15:20~15:30·종가매매 15:30~16:00·애프터 호가 15:30~/체결 15:40~20:00과 KRX 창을 official fact로 기록합니다. Go/Rust venue phase와 desk state는 경계 이름을 참조하는 초 단위 projection이며 `tradeable`·`order_entry_only`·`execution_open`은 겹침을 허용하는 별도 상태입니다. Rust `session.rs`, Go `ls-market-feed/sessions.go`, 프런트 `domestic-market-time.ts`는 09:00:30·15:20·15:30·15:40 각각 ±1초와 전일 projection을 같은 계약에 바인딩합니다. 종전 backend 09:00/desk 09:00:30 이중 시간표는 공식 경계 확정으로 폐기했습니다.
- `scripts/audit-krx-store-integrity.py`는 KRX 유가증권/코스닥 주식 일봉의 2010년 이후 구간을 제품 재공급과 분리해 읽기 전용 감사합니다. 먼저 로컬 D/master/W2 지문으로 날짜×시장 요청 manifest와 hash를 만들고, 그 범위만 0.75초 pace·gzip 원응답·SHA-256·append-only 원장·SQLite cursor로 재개합니다. 공식/로컬 차이는 자동 덮어쓰지 않고 lifecycle·품질 후속 입력으로만 구조화합니다.
- LS 복구기 coordinator 권한은 `repair-f1→t8451`, `repair-f4→t8452`, `repair-w2→t8412/t8452`, `repair-f6→t8451`의 exact background matrix이며 서로의 TR을 빌려 쓸 수 없습니다. `ls-socket-probe`·`ls-investor-trkey-verify`는 WS token만 받고 `/v2/execute`는 쓸 수 없으며, 실행 소비자가 없는 `us-backfill` 호환 principal은 제거했습니다. Docker의 `ls-market-feed` healthcheck는 `/health/live`만 사용해 휴장·정상 close 1000을 장애로 오판하지 않지만, 실제 소비자는 계속 `/health/ready`의 Redis·핵심 shard 판정을 따라 준비되지 않은 LS 사용을 fail-closed합니다.
- 국장/미장 시장 데스크는 공용 상세 차트 UX를 공유합니다. 과거 봉은 candle store, 현재 버킷은 서버의 `present|not_expected|missing_retryable|seeded` 권위 상태를 따릅니다. `ls-market-feed/candles.go`는 진행 중 1분봉을 Redis LIST 꼬리에 최대 5Hz로 제자리 갱신하며 `finality(forming|final)`와 `capture_coverage(complete|partial)`를 독립 보존합니다. 구독 ACK 이후 첫 버킷·재접속 결손은 partial이고 국장 t8452/미장 g3203 권위 행이 있으면 그 OHLCV와 출처로 보정합니다. 워치리스트 변경은 기존 구독을 확인한 뒤 여유 샤드에 종목만 추가해 전체 소켓을 재구축하지 않습니다. 브라우저 날짜나 접속 첫 틱은 새 봉을 만들지 않으며 서버 forming 행 위에만 틱을 얹습니다. 국장 D/W/M/Y는 선택 탭의 exact 축만 읽습니다: `J→equity/krx+t8451/K`, `NX→equity/nxt+t8451/N`, `UN→equity/unified`이며 다른 축으로 폴백하거나 K/N을 즉석 합성하지 않습니다. 기간봉 틱 overlay는 꺼지고, D에서만 같은 거래일·축·feed의 신선하고 양수 거래량인 `md:last`를 `source=md_last_seed`로 보일 수 있습니다. 미장 네 탭의 공식 D/W/M/Y 배열은 같고 W/M/Y 틱 overlay는 꺼집니다. 미장 D는 16:00 ET 정규장 종가를 `provisional`로 표시해 regular 표본과 그 세션에서 보존한 강타입 g3101 OHLCV seed만 반영하며, 20:00 ET g3204 재확인 뒤에만 `final`로 승격합니다. 16:05/16:15/16:30 및 20:00까지의 유계 backoff는 `_us_update.json`에 내구화되고, 정규장 전 D는 `not_expected`이며 애프터에서 새 quote seed를 만들지 않습니다. Rust→Gateway→TS/UI는 `current_bar_state`, `finality`, `capture_coverage`, `bar_origin`, `live_leg_outcome`, `retry_at`, `source`, `as_of`를 보존하고 각 캐시는 절대 `expiresAt`과 다음 16:00/20:00 ET 권위 경계를 넘지 않습니다.
- 3002 워치리스트 설정 UI(`/markets/watchlist`)는 **S1 승격(2026-08-11)으로 신 보드가 정식 화면**입니다: `app/markets/watchlist/{page.tsx, WatchlistAddPanel.tsx, WatchlistListPanel.tsx, watchlist-preview-model.ts}`(단일 진입 훅 `useWatchlistPreview`, BoardShell 크롬리스 셸). 구 `WatchlistSettingsPage` 트리(컴포넌트 21개·훅 7개·lib 6개)는 삭제됐습니다. 게이트웨이 실패 시 저장 차단+'샘플' 뱃지, 저장은 전량 치환 POST + await refresh 규약.
- 구독목록은 게이트웨이 config **단독 저장이 아니라 localStorage 캐시와의 2원 저장**입니다. `useWatchlist`/`useOverseasWatchlist`는 마운트 시 remote가 비면(또는 remote가 기본목록인데 캐시가 더 크면) 캐시를 복원해 서버로 되올리므로, **서버에만 쓰고 캐시를 갱신하지 않은 화면은 다음 마운트에서 stale 캐시에 되돌려집니다**(특히 "전부 삭제"가 무효화). 그래서 저장 키(`subscribed-stocks:watchlist`/`overseas-stocks:watchlist`)·통지 이벤트·엔트리 정규화는 `lib/watchlist-cache.ts` 한 곳에만 두고 구독목록을 저장하는 정식 UI가 이 모듈을 씁니다. 전파는 같은 문서용 CustomEvent와 다른 탭용 브라우저 `storage` 이벤트 2종이며, 8080 단일 진입 아래 모든 UI가 같은 origin으로 캐시를 공유합니다.
- 국장 `/markets`와 미장 `/markets/overseas-stock`은 같은 `components/markets/shared/desk/DeskPage.tsx`를 시장 prop만 달리해 렌더합니다. `DeskPage`는 테마·설정 모달과 표현 조립을 맡고, `components/markets/shared/desk/useDeskController.ts`가 선택 종목·세션·기간·탭·필터 상태, `useDeskLiveData`의 저빈도 overlay/5Hz live 스냅샷 병합, `DeskTradePanel` 주문 controller를 화면당 한 번 소유합니다. 상단 실데이터 배지는 hover와 클릭/터치 펼침이 같은 도메인 상태 문자열을 쓰며, `DeskOrderBook` 머리는 축 폴백 `axisNote`를 한 줄 말줄임으로 유지해 20호가 영역과 모바일 32px 행 높이를 보존합니다. 데스크톱 `DeskLayout`과 모바일 `desk/mobile/` 셸은 같은 controller와 `tabsFor()` 탭 정의, `DeskChartPanel`·`DeskOrderBook`·`DeskTape`·`DeskOrderActivityPanel`·`DeskTradePanel` 표현 컴포넌트를 공유하며 배치만 다릅니다. 호가 가격 선택은 controller의 `requestPrefill`이 클릭마다 새 요청 객체를 만들어 같은 가격 재선택도 지정가 입력에 반영하고 기존 매수/매도 의도는 바꾸지 않습니다. 모바일에서는 전역 주문 단축키만 옵션으로 끄고 스테퍼·비중 버튼을 사용합니다. 구 `markets/[market]` 동적 콘솔, `MarketWorkbench`, `/realtime`, `/execute`, `/markets/ops`, design-preview 전체와 `SubscribedStocksPage`/`OverseasStocksPage` 이하 구 데스크 구현은 2026-08-12 정규장 동등성 게이트 통과 뒤 모두 제거했습니다.
- `api-gateway`의 대표 지수 카드·목록 현재값은 LS `t1511` 공식 root(`001` 코스피·`101` 코스피200·`301` 코스닥), 과거 분봉·기간 차트는 core-engine `/api/candles/history/:asset/:market/:symbol`의 canonical store-only reader가 소유합니다. 국내 지수 차트 응답은 Toss 휴장 캘린더가 확정한 최근 거래일을 별도 `required_end`로 전달해 `data_as_of`·`freshness`·`stale_reason`을 노출하며, 대표 현재값으로 store 종가를 승격하지 않습니다. 업종은 LS `t8424` catalog와 선택한 한 코드의 `t1511` quote를 분리하며 대표지수 root는 업종 행에서 숨깁니다. 전 업종 materialized quote store가 생기기 전에는 catalog에 가격을 합성하지 않고 `업종 세부 시세 미구현`으로 표시합니다. generated KIS proxy는 호환·수동 호출 표면으로만 남고 UI·분석·백테스트 자동 소비자가 사용하지 않습니다. `/api/market-data/capabilities`와 `/api/market-data/:product/:operation`은 `broker×product×operation` 292개 exact 셀로 ETF·ETN·ELW·별도 warrant, 국내파생 5축, 해외 future/option, 개별채권/국채금리를 `market-data.v1`에 정규화합니다. supported 94셀 중 88셀은 available이고 CME seed 0행인 G3 차트 6셀만 503 `seed_gate`이며, unsupported 198셀은 broker adapter 전에 422로 닫힙니다. 모든 차트는 `HistoricalProductMarketReader`로만 실행해 store miss가 broker fallback으로 바뀌지 않습니다. 기존 국내채권·국내/해외파생·ELW·ETF/ETN KIS raw quote 63개는 같은 경로에 병행 보존됩니다.
- 국장 `통합`/`NXT` 선택 시 정규장 snapshot으로 조용히 downgrade하지 않습니다.
- 국장 데스크의 분봉·시세·호가와 D/W/M/Y는 모두 선택한 `J/NX/UN` exact 축만 조회하며, 비어 있거나 장애여도 다른 세션 값으로 채우지 않습니다. J는 KRX/K, NX는 NXT/N, UN은 논리 unified/U이고 unified reader도 KRX+NXT를 즉석 합성하지 않습니다.
- 국장/미장 데스크와 전략/watch-bot은 파일 기반 candle store를 사용합니다. 국장은 LS `t8451`(일주월년)·`t8452`(N분)로 `krx`/`nxt`를 분리 적재하고, `unified`는 읽을 때만 병합합니다. W2 종결의 공식 원천 fixture는 `scripts/tests/fixtures/`에 두고, `t8452(K)` 자료 없음이 공식 양수 거래일과 충돌한 동결 6건만 `repair-w2` 전용 `t8412`로 1회 판별합니다. 현행 LS master에서 제거된 폐지종목이 `t8452`·`t8412` 과거 조회도 잃은 경우에는 일반 소비자의 KIS fallback을 열지 않고, 정확한 6 code-day만 `repair-w2-kis-lifecycle-gaps.py`가 명시적 one-shot으로 KIS `FHKST03010230` 실분봉을 받아 KRX 동결 OHLC와 교차검증합니다. KIS가 주지 않은 빈 분이나 KRX 일봉과 정규장 분봉의 거래량 차이는 합성하지 않습니다. 생성기·F4·W2는 `scripts/candle_csv_validation.py`의 같은 6열 timestamp/OHLCV 검증을 사용합니다. `regenerate-w2-worklist.py`는 07-28의 유효 D행과 1~138분봉을 일반 후보로 만들고, 물리적 D행 부재·귀속 가능한 손상·날짜 귀속 불가 손상·중복을 별도 진단합니다. 이 manifest는 D행 부재 전수가 아닙니다. 로컬 손상은 외부 발신 전 terminal, provider 손상은 raw sidecar와 유계 재시도 뒤 terminal이며 nightly checkpoint가 두 상태를 원천 부재와 분리합니다. 1분봉만 저장하며 3/5/10/15분은 읽을 때 집계합니다. 미장은 LS 해외차트 기반 `candle-store/us` 과거 봉에 g3203/g3204 현재 레그를 병합하고 ET 세션은 분봉에서만 자릅니다. 어느 시장도 결손을 KIS 시세로 자동 보충하지 않으며 provenance와 unavailable 상태를 노출합니다. 백필·증분은 durable progress/update 원장으로 재개하고, 실제 야간 수리는 04:00~09:00 KST 안전창과 `ls-coordinator` 계약을 따릅니다. NXT 공개 로스터, `008500` 쓰기 차단·격리, 미장 progress snapshot/journal 복구 계약은 그대로 유지합니다.
- 전 자산군 과거 적재는 `contracts/candle-ingestion-seed-manifest.json`의 19개 seed와 UI 등재 요청을 `candle_ingestion.rs`의 durable 큐로 실행합니다. `new/queued/running/pausing/paused/completed/failed`, checkpoint/from-scratch restart를 포함한 E-CTL 전이와 멱등키는 내부 서비스 계약이며 mutation HTTP는 공개하지 않습니다. 소비자가 남긴 `consumer_store_miss`는 `request_source` exact cohort로 공급자 현지 마감 뒤 자동 승격하고, 국내 지수 D/W/M의 당일 완료 요청은 16:20 Asia/Seoul에 다시 큐잉해 장중 잠정 봉을 재확정합니다. 승격 직전 요청 스냅샷을 보존한 뒤 singleton worker가 마지막 자산 cursor를 기준으로 자산군별 공정 dispatch하고 자산 안에서는 FIFO를 지키며 run당 8요청·요청당 1,800초·512페이지 상한 안에서 처리합니다. 실행 중 도착한 wake는 durable pending bit로 남아 재기동 뒤에도 회수됩니다. 이미 completed여도 요구 범위가 넓어졌으면 합법 재큐잉하며, 국장·미장 주식과 지수는 요구 start/end를 audited ranged writer에 전달하고 실제 저장 범위를 재감사해 목표가 찬 경우에만 completed입니다. 공개 표면은 Gateway `/api/candles/ingestion/status`와 `/api/candles/ingestion/registrations`, workspace `/markets/candle-store`뿐입니다. 상태 화면은 8자산군의 E-CTL 7상태, terminal/전체 처리율, 요청 범위 대비 coverage·내부 gap, universe/시장/timeframe별 등재 분모를 분리해 표시하고 보이는 탭에서만 15초 폴링합니다. LS 호출은 `ingestion` HMAC principal과 coordinator TR별 pace/lock을, KIS는 exact `ingestion` origin을, Toss는 종목별 pace/lock을 통과합니다. 운영 one-shot seed 재개는 선택적인 exact asset/symbol scope를 받아 관계없는 실패 자산을 발신하지 않으며 빈 scope만 전체 manifest를 뜻합니다.
- writer는 요청별 staging에 전 페이지를 모아 공급자 terminal page와 전 행 무결성 검증을 모두 통과한 뒤 canonical 파일 하나로 원자 publish합니다. `v≥0`, 가격 양수, `l≤min(o,c)≤max(o,c)≤h`, timestamp 순증가 위반 batch는 typed 실패로 끝나고 `_quarantine`에 사유와 함께 남으므로 부분 적재가 없습니다. D는 UTC 일자, W/M/Y는 ISO 주·월·년 논리 버킷당 가장 늦은 source label 1행만 `candle_store` merge/replace 경계에서 보존합니다. 시장 봉이 아닌 Toss 전 가격 0-padding과 KIS 장내채권의 open/high/low/volume 0 무거래 snapshot은 가격을 합성하지 않고 raw 원문·typed 사유를 `_quarantine/skipped-provider-rows`에 먼저 기록한 뒤 skip합니다. malformed/부분 양수 행은 이 예외를 통과하지 못하고 기존 무결성 계약이 거부합니다. `scan-candle-integrity.py`는 equity/index/derivatives/bonds를 repo-wide 재귀 검사하고 D UTC 자정·W/M/Y 논리 중복·빈 파일·NXT raw/store 좌표·스캔 중 파일 변경·승인 격리 reason을 분리합니다. N0 전수 결과는 `docs/open-trading-api/n0-candle-integrity-audit-20260904.md`, 격리 원본은 `data/candle-store/_quarantine/n0-bucket-duplicates-20260904/`에 있습니다. `repair-candle-bucket-duplicates.py`는 confirmed duplicate만 before/after hash와 행 좌표를 먼저 남기고 축약하며, `repair-candle-integrity.py`는 이상 행을 먼저 절단·격리하고 정확 경로로 재조회한 유효 행만 선택 복원합니다. E-DQ 운영 결과는 `data/operations/e-dq-20260902-{repair,restore}.json`, 격리 원본은 `data/candle-store/_quarantine/e-dq-20260902/`에 있습니다.
- E5 `tests/architecture/historical_source_boundary.py`는 확장자 없는 파일을 포함한 비-pruned UTF-8 텍스트를 repo-wide 재귀 검사합니다. docs·fixture·체크인 generated·broker example/explorer는 실제 파일을 분류하고, 대형 generated/vendor/runtime data/repository metadata 트리만 별도 소유/목적 정책으로 prune합니다. 과거 transport 실행 허용은 14개 exact path, 실행하지 않는 registry는 6개 exact path로 분리하며 각 항목에 owner/reason이 필수입니다. wildcard·glob·현재 탐지 결과로 허용목록을 만드는 방식은 테스트로 금지되고 stale 허용 항목도 실패합니다. E3 뒤 남아 있던 지수 UI의 `t8409/t8429/t3518` 동기 프록시와 import 가능한 TradingAgents Alpha 가격/기술지표 adapter를 제거했고, Alpha 단일 transport도 재무·뉴스·내부자·transcript 7개 비가격 함수만 발신 전에 exact 허용합니다. 이 스캐너는 `verify-repository-contracts.sh`를 통해 `validate-all.sh`에 포함됩니다.
- **LS provider-wide 유량·발신 경계**: `ls-coordinator`의 `/v2/execute`가 core-engine·api-gateway·ls-market-feed·호스트 Python 복구기의 논리 TR 요청을 인증한 뒤 TR→path/schema allowlist, 공식 TR별 간격, `execution/account-critical → interactive → live → background` lane과 aging을 적용해 LS REST를 직접 보냅니다. G1 ETF/ELW selector `t1901/t1904/t1950/t1971`도 이 경계를 공유하며 공식 1/1/10/10 TPS에 10% 안전 간격을 적용합니다. app key/secret·OAuth cache는 이 서비스만 소유하고 caller는 서로 다른 Docker HMAC secret을 씁니다. 미등록 TR·lane/Caller 위조·원장 fsync 실패·coordinator 장애는 발신 전 fail-closed입니다. 조회만 유계 재시도하며, LS가 캐시 만료 전 `IGW00121`로 토큰을 거부하면 정확히 그 토큰만 singleflight 재발급한 뒤 읽기 요청을 재개합니다. 주문·정정·취소 5개 TR은 이 경우에도 발신 1회 뒤 자동 replay하지 않습니다. 주문 terminal은 broker 코드·메시지와 필수 주문 식별자만 남긴 versioned 16 KiB projection으로 최초 응답·메모리 dedupe·50 MiB/5세대 공용 원장·64 KiB line의 비소멸 `ls-order-dedupe-journal.jsonl`·재기동 복원을 같게 유지하고, request body·계좌·비밀번호·큰 원응답은 저장하지 않습니다. 필수 식별자나 안전 projection이 없으면 `outcome_unknown`으로 주문내역 대사를 요구합니다. queue wait와 broker wait의 lane/TR별 p50·p95·p99는 Gateway `_ls_transport`에도 전달합니다. LS WebSocket은 REST queue 밖에서 `ls-market-feed`와 core 체결통보 runtime이 9443에 연결하고 단기 token만 `/v2/ws-token`으로 받습니다. `scripts/verify-ls-egress-runtime.sh`는 `docker ps -q`의 host 실행 컨테이너 전부에서 LS REST 자격 소유자가 coordinator 정확히 하나인지 값을 출력하지 않고 검사합니다. `scripts/enforce-ls-egress-firewall.sh`는 nftables/ufw 뒤·Docker 전 bootstrap의 빈 deny-first와 Docker 후 60초 refresh를 소유하며, 격리 검증기는 `scripts/test-ls-egress-firewall.sh`입니다. refresh는 컨테이너 identity 준비를 기본 6회×2초 재시도하고, 전부 실패해도 current boot·180초 이내 ready state·정적 fingerprint·실제 네 exact set을 다시 검증한 경우에만 기존 state/kernel을 byte-identical로 보존합니다. 이 보존은 `verified_at`을 갱신하지 않아 3분 상한을 늘리지 않으며 systemd는 5초 `Restart=on-failure`, 60초당 6회로 재진입합니다. 상태 파일 override가 없으면 실행 중 coordinator의 정확히 하나인 writable bind `/app/data`를 검증해 그 `repair-ledger`를 쓰므로 Track D cutover 전후 경로가 섞이지 않으며, 빈·복수·읽기전용·비-bind mount는 추측하지 않고 실패합니다. 정상 준비 뒤에는 현재 LS DNS와 직전 관측 주소를 주소별 시각 기준 180초·최대 8개로만 합치고, KIS DNS와 coordinator/feed/core identity까지 준비한 뒤 정상 table의 네 set을 한 nft transaction으로 exact 교체합니다. A 레코드가 TTL 경계에서 번갈아도 최근 A/B가 함께 남고 만료 주소는 제거됩니다. 모든 mode는 같은 host lock을 써 state/kernel 세대가 섞이지 않습니다. table 부재·정규화된 static JSON fingerprint drift만 rules+full elements로 원자 재구축하고, 적용 뒤 fingerprint·네 set membership을 재조회한 뒤에만 additive schema v1 state를 ready로 씁니다. 커널 정규화 지문, rule 원문 source fingerprint, 관측 load/merge/prune 구현 원문 fingerprint를 정적 테스트와 실행 전에 각각 대조합니다. coordinator는 세 번째 지문·주소별 관측시각·최대 8주소까지 포함해 정렬 주소 집합·현재 boot/자기 identity·LS/KIS 비중첩을 다시 검사합니다. REST 8080은 coordinator source와 현재 `@ls_ipv4` 목적지가 모두 맞을 때만, LS WS 9443은 feed/core source와 같은 목적지가 모두 맞을 때만 연결할 수 있고 host direct와 미등록 외부 목적지는 거부됩니다. 같은 9443을 쓰는 KIS REST는 별도 KIS DNS set으로 보존합니다. KIS DNS만 실패하면 새 LS와 비중첩인 마지막 검증 KIS set을 유지하고, overlap은 KIS 예외를 닫습니다. LS DNS/container 실패는 기존 정상 kernel policy를 보존하되 coordinator OAuth·REST·WS token을 blocked state로 닫고, table 부재·주소 미확정은 빈 deny-first로 양쪽을 닫습니다. 다른 443과 KIS·Toss·Kiwoom 주문 경계는 건드리지 않습니다. current boot ID·3분 freshness state, 관측 capability 지문, exact postcondition 중 하나라도 없으면 coordinator는 fail-closed입니다. `run-nightly-candle-repairs.sh`도 checkpoint `running` 전에 같은 enforcing check와 coordinator ready를 요구합니다. systemd runtime start/reload/stop 같은 privileged ruleset flush는 다음 refresh의 bounded rebuild 대상이며 zero-window라고 주장하지 않습니다. 60초 timer는 주기일 뿐 엄밀한 복구 상한이 아닙니다. F4 archive는 NaN/Infinity·비유한·음수·비정수 거래량을 `data_invalid`로 보존하고 plan/LS 호출 전에 닫습니다. 과거 500+100/600과 2,000/10,000은 기본 종료조건이 아니며 현재 복구는 유한 work queue·coverage bottom·durable cursor·동일 cursor/무진전 circuit으로 끝납니다.
- `ls-market-feed`는 LS WebSocket 데이터를 Redis에 발행합니다. 국내 종목 마스터는 LS `t8436 gubun=0` 한 번으로 주식·ETF/ETN·증권그룹·SPAC을 만들고, 구독은 전종목이 아니라 수요(실전 봇 > 관심종목 > 모의 봇 > 운영 목록)만 키·세션별로 배정합니다(F1: LS 앱키당 세션 3·세션당 199건, 넘침은 보고만). KRX `VI_`는 6자리 종목별 키를 유지하지만 NXT `NVI`와 통합 `UVI`는 system shard 한 곳에서 `0000000000` 시장 키로 1회만 등록하고 이벤트의 `ref_shcode`를 전체 국내 master map에 라우팅합니다. 런타임 키 계약은 N/U 종목키를 발신 전에 거부하며, 모든 핵심 샤드가 2분 안에 3회 이상 재접속하면 `TERMINAL WARNING`을 한 번 냅니다. 미장 매니페스트 `${LS_FEED_DATA_ROOT}/symbols.json`(= `/app/data/shared/catalog/us/symbols.json`)은 전종목 구독이 아니라 관심종목·봇·운영 목록 종목의 조회 축(exchcd) 확인에만 쓰며, 충돌하면 마스터가 이깁니다. 종전 샤드 설정(`LS_FEED_SYMBOLS_PER_SOCKET`·`LS_FEED_OVERSEAS_SYMBOLS_PER_SOCKET`·`LS_FEED_MAX_SOCKETS`)은 F1에서 제거했습니다. 세션 연결·재접속 분산 간격은 `LS_FEED_CONNECT_STAGGER_MS`와 `LS_FEED_RECONNECT_STAGGER_MS`로 분리돼 있고 각각 10초 상한을 넘으면 기본값으로 되돌립니다. 시장 이벤트 이름과 observer 표본은 `contracts/ls-market-event-contract.json`이 정본이며 GSC 체결은 `kind:"trade"`입니다. GSC 등록 ACK/reject는 비밀·원문 없이 `md:subscription:status:GSC:{symbol}`(7일)과 `md:subscription:status`에 기록합니다. 예약 Nasdaq observer는 main/shadow 매니페스트 교집합 AAPL·IBM·NVDA·SPY·VOO만 읽고 종목별 ACK/reject/capture를 남기며 capture 또는 명시적 reject만 terminal로 인정합니다. 현 미장 매니페스트는 Nasdaq Trader 공식 2파일과 LS 구독 실증 parity가 끝날 때까지만 KIS 공개 마스터 산출물을 읽기 전용 안전판으로 유지하며, `nasdaq-master/{parity,shadow-routing}-latest.json`이 listing exchange와 broker route를 분리한 채 승격 여부를 통제합니다. 가격·호가·추세·스파크라인·watch-bot은 Redis LS 데이터만 소비하고 stale/누락을 KIS batch로 보충하지 않습니다. KIS 해외 WebSocket은 주문 체결통보에만 남습니다.
- `md:session`(30초)과 `md:feed:status`(20초)는 피드가 살아 있을 때만 갱신되는 TTL liveness 키입니다. 세션 키가 없거나 읽기 실패면 키움·LS 주문 라우터는 KRX/NXT를 추측하지 않고 차단합니다. `ls-market-feed /health/live`는 coordinator/firewall 준비 전에도 프로세스 생존을, `/health/ready`와 legacy `/health`는 Redis와 핵심 심볼 shard의 실제 준비를 나타냅니다. 최초 coordinator 422는 같은 프로세스에서 bounded backoff로 재시도하고 token/shard 교체는 단일 owner로 직렬화합니다. 투자자 전용 shard는 별도 진단 축으로 유지합니다.
- `ls-market-feed`에는 심볼 샤드와 별개로 **투자자 매매추이 전용 샤드**가 하나 더 있습니다(`investor.go`, `NewInvestorShard`). 투자자 매매추이 TR(`BMT` 정규장 / `NBT` NXT / `UBT` 통합)은 종목이 아니라 시장(업종) 단위라 JIF(`md:market-status`)와 같은 성격이고, 심볼 단위 kinds 축(`LS_FEED_SUBSCRIBE`)에 섞으면 `.env`가 compose 기본값을 덮는 함정을 다시 밟기 때문에 소켓을 따로 씁니다. 이 소켓이 죽어도 체결/호가/VI 샤드의 등록·재연결·페이싱에는 영향이 없습니다. 기본 등록 대상은 **tr_key가 확정된 6종**입니다: `BMT 001`(정규장 코스피)·`BMT 301`(정규장 코스닥)·`UBT U001`(통합 코스피)·`UBT U301`(통합 코스닥)·`NBT N001`(NXT 코스피)·`NBT N301`(NXT 코스닥). 확정 근거는 두 가지뿐입니다 — **스펙 열거**(`BMT 001`/`301`은 `req_b tr_key` description에 문자 그대로, `UBT U001`은 req/resExample로 실증) 또는 **정규장 프레임 실측**(`U301`/`N001`/`N301`: `ex_upcode` 에코 일치 + 제로섬 잔차 0~1 + 통합 키는 `U301 == BMT 301 + N301`이 12주체 전부 일치해 진짜 합산 스트림임을 확인, 2026-08-03 정규장). **등록 ack는 근거가 아닙니다** — LS는 없는 업종코드·접두 오류·빈 키에도 `rsp_cd=00000`을 주므로 유일한 검증 수단은 장중 프레임 관측이고, 도구는 `scripts/ls-investor-trkey-verify.py`(등록/해제만, 주문 없음)입니다. 제외 대상: `BMT 101`(KP200)은 스펙 확정이지만 데스크 수급 카드 소비층 밖이라 카탈로그에만 두고 기본에서 뺍니다. 프레임을 본 적 없는 조합(예 `UBT U101` 통합 KP200)은 **아직 카탈로그에 없습니다** — 넣으려면 `Unverified`로 등재하고 `LS_FEED_INVESTOR_TARGETS`에 명시해야 등록되며, 선택되면 기동 로그에 미검증 경고가 1회 남습니다(프레임마다 아님). 카탈로그에 없는 target id를 env에 적으면 경고 후 skip입니다. ELW/ETF/선물/옵션 업종코드는 소비층이 없어 카탈로그에 넣지 않습니다. 게이트웨이 실시간 라우트는 확정 타깃을 조건 없이 통과시키고, 미검증 후보는 피드가 그 타깃의 **오늘 프레임**을 실제로 publish 중이고 업종코드가 일치할 때만 통과시키며 나머지는 400입니다(그동안 데스크는 조회형 t1602 60초 폴링 유지) — 추측 등록이 빈 스트림이거나 다른 시장 값으로 카드를 덮는 것을 막기 위해서입니다. 발행 키스페이스는 `md:investor:{venue}:{market}`(HASH/동명 Pub/Sub), `md:investor:{venue}:{market}:series:{YYYYMMDD}`(LIST, 720, TTL 26h), `md:investor:raw`(최신 원문 STRING), `md:investor:raw-stream`(U3 bounded 진단 Pub/Sub)입니다. raw-stream은 기존 수신 프레임을 복제할 뿐 LS 등록·REST를 늘리지 않으며 `scripts/observe-ls-live-gates.py`가 다음 정상장 15분만 읽습니다. 2026-09-02 정규장 3-leg 실측에서 UBT 원문 금액과 같은 시각 t1602의 백만원 값이 이미 일치하고, Redis snapshot도 `value_scale=1`로 동일했습니다. 따라서 BMT/NBT/UBT 공통 금액 scale은 1이 정본이며, 구 `value_scale=100` 프레임만 프런트 경계에서 명시 환산합니다. 독립 원수량이 없는 수량 ×1은 UI에서 사용하지 않는 미확정 상태로 보존합니다. 샤드 on/off와 타깃은 `LS_FEED_INVESTOR`/`LS_FEED_INVESTOR_TARGETS`입니다.
- REST 현재 시세·펀더멘털·수급은 원칙적으로 LS가 실경로이고, 과거 가격은 provider-neutral candle-store가 단일 읽기 경로입니다. gateway가 core-engine `/api/ls/*`를 프록시하는 경로와 gateway가 LS client로 직접 호출하는 경로 모두 `ls-coordinator`의 같은 provider-wide 경계를 공유합니다. core-engine의 live 엔드포인트는 `/api/ls/investor-flow/:code`(t1702), `/api/ls/investor-trend`(t1665+t1514), `/api/ls/investor-time-trend`(t1602), `/api/ls/members/:code`(t1752), `/api/ls/index-category`·`/api/ls/index-quote/:upcode`(t8424/t1511), `/api/ls/domestic-fundamentals/:code`(t1102+t3320+t1926), `/api/ls/overseas-quote/:symbol`(g3101)입니다. 지수 과거 `t8409/t8429/t3518`은 ingestion writer만 호출하며 옛 `/api/ls/index-minute|index-chart|overseas-index` 소비자 프록시는 없습니다. 사용자 결정에 따른 일반 데이터 부분 예외는 투자자 수급의 KIS `FHPTJ04030000`(0403), `FHKST644400C0`(0433), `HHPTJ04160200`(0442식 4슬롯)과 투자자 랭킹의 **GET `/uapi/domestic-stock/v1/quotations/foreign-institution-total` + `FHPTJ04400000`**(0440)입니다. 0440/0441 표면은 이 공식 TR 하나에 `ETC=0` 또는 `ETC=2`·`RANK=0/1`을 적용하며, 두 단계 exact allowlist와 full-query 공유 cache/singleflight·96시간 stale·5분 failure backoff를 통과합니다. `market_data` origin만으로는 통과하지 않고 Go KIS client의 method+path+TR exact allowlist를 모두 맞춰야 하며, 다른 시세·주문·계좌 권한으로 확장되지 않습니다. 국내선물 요약은 t9943 계약 선택 뒤 t2111/t2112/t2424를 사용하고 소비 근거 없는 t8434 멀티현재가는 제거했습니다. NQ/ES 분석 미시구조는 `/api/markets/realtime/prices`→LS GSC Redis의 QQQ/SPY 등락률을 1차로 읽으며 KIS CME 티어는 없습니다. 산출물은 호환 라벨 `In-house QQQ/SPY (Fallback)`·`16:00 ET Regular Market Close`·volume/VWAP null과 ET 20:00~04:00/주말/하루 전체 휴장 stale 경고를 자기서술합니다. 절대가격은 내보내지 않고 이 티어도 없으면 빈 섹션+사유로 끝납니다. LS o3101/o3105/o3106 프록시는 observer 진단에만 남습니다. g3101에 없는 미장 시가총액은 0으로 꾸미지 않고 `unsupported`로 표시합니다. gateway는 이를 프런트 계약으로 정규화하고 공유 캐시를 유지하며 52주·시총·신용·US 종목상세가 없으면 unsupported/unavailable/partial을 숨기지 않습니다. 국장·미장 실행 계좌/주문 폴은 프런트의 사용자·브로커·프로필별 공유 cache/singleflight를 거치고 주문 후 즉시 무효화됩니다.
- 시장 전체 투자자 매매추이는 **영속 기준선과 실시간 두 경로가 공존**하며 게이트웨이는 둘을 서버에서 합치지 않습니다. KRX(K) 코스피·코스닥 당일 금액 기준선은 KIS 0403의 현재 스냅샷을 `Asia/Seoul` 평일 09:00~15:35에 1분마다 `data/shared/market-trends/investor-kis/{market}/{YYYYMMDD}.json`으로 atomic last-wins 저장하고, Gateway 재시작 뒤 같은 거래일 파일을 다시 읽습니다. 공식 예제가 확인하지 않은 KOSPI200·NXT·통합·전일·수량은 추측하지 않고 기존 LS t1602 축을 유지합니다. 실시간은 `md:investor:*` 버스를 읽는 `/api/markets/realtime/investor`와 `/api/markets/realtime/investor-stream`이며, 프레임이 아직 없거나 거래일이 오늘이 아니면 `present:false`입니다.
- 데스크 수급 탭의 "오늘 시장 전체 투자자별 누적"은 KRX에서 KIS 0403 영속 기준선, NXT/통합에서 LS t1602 기준선과 Redis `BMT/NBT/UBT` SSE 최신 분을 프론트 시계열 스토어에서 병합합니다. 같은 분은 `time` 기준 last-wins이고 선택 종목 시장·선택 세션 축을 유지합니다. KIS 0403 실패 시 KRX를 LS 이력으로 바꾸지 않고 같은 날 저장된 KIS 행만 stale 사유와 함께 쓰며, 저장 행도 없으면 빈 섹션+구체 사유입니다. 종목별 상세은 LS t1702 확정 이력·t1752 회원사에 KIS 0433 외국계 시간흐름과 KIS 0416 외인/기관 4슬롯을 명시 출처로 결합합니다. 2026-08-28 U3 종결 때 비활성화한 observer 타이머는 `md:investor:raw-stream`의 독자였을 뿐 생산자가 아니므로, 말단 급등의 원인은 그 타이머가 아니라 프론트 메모리 기준선과 피드 재기동/TTL 뒤의 장중 이력 백필 부재였습니다. 시장 전체 랭킹 보드는 공식 0440 단일 TR만 사용해 `ETC=0` 외국인/기관계 및 `ETC=2` 기관계 순매수·순매도 표면을 만들며, gross 매수·매도는 원문 미제공 typed unsupported로 남깁니다.
- 워치봇 신선도(N7-F): `src/series_fetch/freshness.rs`는 N2 기대 슬롯·기간으로 역사/최신 봉 하한을 구하고, `historical_reader.rs`의 역사 leg 캐시는 물리 축·파생 view·요청 범위와 canonical 디렉터리/WAL readable·달력/계약 세대 증명이 유지될 때만 확정 store 결과를 재사용합니다. 당일 feed는 이 캐시 밖에서 매 평가 회차 다시 조회·검증합니다. `watch_bot/freshness.rs`는 진입 차단·신선한 시세 전용 보호청산·회차별 critical 이벤트·영속 보호 상태를 담당합니다. `watch_bot/persistence.rs`는 구 저장본의 보호 필드 기본값을 기동 시 원자 저장합니다. 잡 상세·요약 API와 `WatchBotJobPage.tsx` 상태 배지가 같은 `protection_status/since/last_fresh_quote_at/quote_age/reason`을 표시합니다(`quote_age`: ms).
- `core-engine-rust`의 HTTP 표면은 라우터/부트스트랩(`src/main.rs`) 아래 도메인 모듈로 나뉩니다: `/api/ls/*` live 핸들러는 `src/ls_api.rs`, `/api/candles/history/:asset/:market/:symbol`과 `/api/candles/*`·`/api/investor-flow/*` 백필/업데이트/읽기 라우트는 `src/store_routes.rs`, 전략 프리뷰·watch-bot·백테스트가 공유하는 시그널 타임프레임 정규화/집계 + store-only 종목/지수 시계열 로더는 `src/series_fetch.rs`(형제 모듈 호환 위해 main.rs가 crate 루트로 재수출)에 있습니다. history route는 범위 결손을 E1 typed 503으로 반환하고 broker client를 소유하지 않습니다.
- 국장 candle updater는 `_update.json`에 캠페인·좌표 격리·dedup 경보를 저장하고 `execution_settled`와 `coverage_complete`를 분리합니다. LS 좌표 오류는 나머지 작업과 격리되며, 일봉 계열만 Gateway 내부 `FHKST03010100` exact tuple로 보충합니다. 마스터 전체 부재는 `universe_unavailable`, NXT 로스터 부재·노후는 NXT만 `roster_unavailable`로 차단합니다.
- 투자자 매매동향은 candle-store 패턴의 **투자자 흐름 스토어**(`core-engine-rust/src/investor_flow_store.rs`, `data/candle-store/investor-flow/{venue}/{code}.csv`)에 일별 축적합니다. t1702 순매수 금액(12주체+외인계/기관계/기타계, volvalgb=0·msmdgb=0·gubun=0)을 fromdt/todt 날짜 윈도우 커서 워크로 과거 seed(t1702는 cts 연속조회가 없음)하고, 마감 후 스케줄러(`INVESTOR_UPDATE_*`, 기본 16:40 KST)가 최근 14일을 재조회·병합합니다. 백필/업데이트는 `/api/investor-flow/backfill/{start,status}`·`/api/investor-flow/update/start`로 제어하며 candle 백필과 RUNNING 락은 별도, LS 호출은 전부 `LsAuth::pace()` 초당1 예산을 공유합니다. `/api/ls/investor-flow/:code`는 스토어(깊은 과거)+라이브 t1702(오늘분, date 중복 시 라이브 우선)를 병합해 기존 스키마 그대로 응답하고, `/api/ls/investor-ranking`은 스토어를 정렬해 특정 일자의 주체별 순매수/순매도 상위(KIS 0440 등가)를 LS 데이터로 계산합니다.
- 미장 구독 설정의 종목 검색은 `api-gateway`의 `/api/symbols/overseas/search`를 사용합니다. 이 경로는 LS 해외주식 `g3104` 빠른 티커 조회와 `g3190` 마스터 스캔을 사용하고, 마스터 결과를 `data/ls_overseas_symbols_*.json`에 24시간 캐시해 반복 검색 시 LS 호출을 줄입니다. LS가 단건 티커의 올바른 거래소에서 상세 블록 없이 빈 성공 응답을 주는 경우에는 `해당종목 없음` 응답만 제외하고 `LS VERIFIED TICKER` 후보로 보존해 `IBM` 같은 신규 구독 티커가 목록에 뜨도록 합니다. LS 마스터가 비어 있는 환경에서도 이름 검색 UX가 무너지지 않도록 미장 검색 보조 카탈로그를 함께 사용하며, `SpaceX`/`스페이스`, `SanDisk`/`샌디스크` 같은 별칭 검색은 LS 검증 가능한 `SPCX`, `SNDK` 같은 티커 후보로 보강합니다. 프론트는 국장 검색처럼 입력칸 바로 아래 드롭다운 리스트로 LS 검색 결과를 보여주고, LS가 일시적으로 비어 있거나 실패하면 내장 기본 유니버스만 보조로 보여줍니다.

- **일봉 재절단 오프라인 감사**: `scripts/audit-daily-recut-candidates.py`가 backup·현행 KRX 일봉과 로컬 KIS 종목 마스터를 읽기 전용으로 대조해 후보를 생명주기·상장 전환으로 판정합니다. 외부 API 호출·스토어 쓰기는 하지 않습니다.

### 4.4 주문 브로커 라우팅

국장·미장 거래 UI와 dry/live watch-bot UI의 주문/계좌 provider 선택은 `api-gateway`의 `/api/execution/providers`를 기준으로 노출합니다. 같은 응답의 `fill_kind`(`native/reconciled/none`)가 체결 전달 capability의 공개 단일 정본이며 Rust gate와 UI가 함께 소비합니다. `api-gateway-go`는 국내주식뿐 아니라 미장 주문·잔고·미체결·체결이력·매수가능 API도 브로커별 어댑터로 분기합니다. 미장 KIS 요청은 기존 registry 프록시를 그대로 통과하고, 비KIS 요청은 `AccountBroker.Capabilities().Overseas`가 true인 경우에만 `overseas_broker.go`가 소비합니다. 이 게이트를 통과하지 못한 요청이나 해당 브로커가 구현하지 않은 KIS 전용 세부 TR은 다른 계좌 데이터로 폴백하지 않고 명시적으로 거절됩니다.

국장 주문의 세션 선택은 먼저 broker-neutral 결정값을 만든 뒤 브로커별 필드로 번역합니다. Gateway `session_guard.go`는 같은 결정을 Kiwoom `dmst_stex_tp`/`trde_tp`와 LS `MbrNo`/`OrdprcPtnCode`로 매핑하고, Rust `session.rs`는 KIS `EXCG_ID_DVSN_CD`/`ORD_DVSN`으로 매핑합니다. 시세는 이 `AccountBroker` 경계에 포함하지 않고 LS feed가 계속 소유합니다.

실행 요청은 query `execution_provider` 또는 `X-Execution-Broker`에 provider를 매번
명시해야 합니다. 프런트의 초기 선택값이 KIS인 것과 백엔드 기본값은 별개이며,
누락·미등록 값은 `unavailable`로 닫혀 KIS로 넘어가지 않습니다. Gateway와 core의 KIS
metric은 모든 실제 REST 송신을 `origin=market_data/execution/manual`로 분리하며 직접
`tokenP`, WebSocket `Approval`, hashkey도 같은 축에 포함합니다.

- `kis`: 기존 Rust core-engine KIS 실계좌 주문 경로와 KIS 계좌 조회를 사용합니다. broker 실행 profile은 `prod`만 허용하고 `paper`/`vps` 호환 입력은 실계좌로 바꾸지 않고 거절합니다. registry/codegen의 `tr_id_paper`는 공식 표면 메타데이터로만 보존되며 runtime이 선택하지 않습니다.
- `kiwoom`: Go Gateway의 키움 REST 어댑터를 사용합니다. 미장은 주문 `ust20000~ust20003`, 매수가능 `ust31490`, 계좌 `ust21050/ust21070/ust21150`을 사용합니다.
- `ls`: Go Gateway의 LS OpenAPI TR 어댑터를 사용합니다. 미장은 `COSAT00301/COSAT00311`, `COSAQ00102`, `COSOQ00201/COSOQ02701`을 사용하며 공식 명세에 없는 AMEX 주문코드는 거절합니다.
- `toss`: Go Gateway의 토스증권 공식 OpenAPI 어댑터를 사용하며, `accountSeq`는 `/api/v1/accounts`에서 조회·캐시합니다. 국장·미장 모두 공통 `/api/v1/orders`와 holdings/order-info 자원을 쓰되 미장 정정에는 공식 계약대로 수량을 보내지 않습니다.

국장 수동 주문의 거래소 선택은 공용 데스크 controller가 세션과 브로커 능력으로
결정하고, Gateway가 `venue`를 각 어댑터 계약으로 옮깁니다. KIS·키움은
`KRX/NXT/SOR`, LS는 `KRX/NXT`만 허용하며 SOR를 400으로 거절합니다. 토스는
주문 단위 거래소 필드가 공식 계약에 없어 어느 세션에서도 `venue`를 보내지 않고
계좌의 자동 최선집행 설정에 맡깁니다. 미장 수동 주문도 네 브로커로 분기하며,
`/api/overseas-stock/capabilities`가 현재 브로커의 세션별 개방·검증·차단 정책을
내려 줍니다. 키움 주간/정규는 공식 검증, 키움 프리/애프터는 미검증 패스스루,
LS 주간은 차단, LS 프리/애프터는 미검증 패스스루, 토스 확장 세션은 서버 시간검증
패스스루로 표시합니다. 미검증 키움/LS 세션에는 KIS 전환 제안만 제공하고 자동
전환하지 않습니다. 모든 쓰기는 기존 실전 확인 헤더를 요구하며 dry-run은 변환된
브로커 요청을 반환할 뿐 실제 브로커 호출을 하지 않습니다. KIS 예약주문은 유지하되
비KIS에는 검증된 호환 예약 경로가 없어 `OverseasReservation` capability로 명시적으로
비활성화합니다. 프론트와 게이트웨이는 이 값을 함께 사용하며 provider 이름으로 예약
지원 여부를 따로 추론하지 않습니다. `Overseas`는 브로커 어댑터 구현 여부,
`policy`는 세션별 허용 여부라 서로 대체하지 않습니다.

3004 live-order watch-bot은 국장 KIS만 Rust에서 직접 주문하고, 국장 키움/LS/토스와 미장 4개 브로커는 Gateway 주문 어댑터로 보냅니다. Gateway 경유 실전 주문에는 core-engine이 `X-Confirm-Live: yes`를 붙이며, 사용자 시작 확인은 watch-bot workspace 제어 단계에서 먼저 강제합니다. 잡 루프는 polling/session timer와 지속 사건 inbox를 한 직렬 실행기로 감독하고 `graph.entrypoints[]`의 현재 사건과 일치하는 가지만 평가합니다. `quote_tick`은 잡의 명시 세션(국장 `J/NX/UN`, 미장 `daytime/premarket/regular/after`)과 LS Redis SSE의 자기서술 축이 같을 때 실제 사건시각 forming 봉을 갱신한 뒤 실행합니다. `order_fill`은 제출 intent를 외부 호출 전에 fsync하고 broker order id를 결합한 잡 소유 주문만 받습니다. KIS `H0STCNI0/H0GSCNI0`, LS `SC1/AS1`, 키움 `00/F5`는 네이티브 통보, 토스는 `OPEN+CLOSED` cursor 주문이력이 권위 소스이며 네이티브 3사도 REST 누적 cursor로 공백을 보완합니다. 실제 매도 증분이 이 잡의 전략 체결 원장을 양수에서 0으로 바꾼 때만 같은 fill identity의 `position_closed`를 durable inbox에 한 번 파생하며, 계좌 잔고 0·수동 주문·타 잡 체결은 근거로 쓰지 않습니다. 시장·통화/주문 거래소는 `watch_bot/market.rs`, 사건 큐와 청산 파생은 `watch_bot/event_runtime.rs`, LS 틱은 `watch_bot/quote_runtime.rs`, 체결 소스는 `watch_bot/fill_runtime.rs`, 체결 원장·재기동 intent 대사는 `watch_bot/reconcile.rs`, KIS 공유 연결은 `ws.rs`의 `RealtimeHub`가, LS `SC1/AS1` 공유 연결(앱키당 세션 예산 1개를 모든 실전 LS 잡이 함께 읽음)은 `watch_bot/ls_fill_hub.rs`가 맡습니다.

live watch-bot 소유권은 `watch_bot/ownership.rs`가 provenance·provider별 execution scope·고아 복구·계좌 합계 진단·운영자 비거래 조정을 소유합니다. `control.rs`·`manager_api.rs`·`workspace.rs`는 start/run-now·upsert·bootstrap의 scope 변경과 잡/종목 제거를 같은 validator로 통과시키고, `evaluation.rs`·`cycle.rs`는 불명확하거나 다른 scope의 BUY/SELL을 차단합니다. `manager_api.rs`의 진단 poller는 stopped 잡까지 exact `(scope,currency,symbol)` 합계를 broker quantity와 비교해 workspace를 한 번 저장하며 조회 실패는 직전 상태를 보존합니다. 긴급 정지는 exact job 확인 뒤 durable stop-intent를 먼저 fsync하고 task를 중지한 다음 workspace를 비활성 저장하며, 저장 성공 뒤 marker를 회수합니다. `WatchBotWorkspacePage.tsx`는 scope 확인·수량 감액·not-owned를, `WatchBotStockPage.tsx`는 종목별 high 경고를 표시합니다.

Go `api-gateway`와 Rust `core-engine`의 KIS access token은 각각
`data/{api-gateway,core-engine}/kis-runtime-tokens/{api-gateway,core-engine}-prod.json`에 0600
원자 파일로 저장합니다. 앱 키 지문과 만료 10분 여유가 맞는 토큰만 재기동 때 복구하고,
앱 키·앱 시크릿 원문은 기록하지 않습니다. 두 런타임 파일은 서로 덮어쓰지 않으며
Python 헬퍼의 `KIS_TOKEN_DIR` 레거시 형식과도 분리합니다.

`tradingagents-web`, `tradingagents-cli`, `context-service`, `api-gateway`, `lean-backtester`는 루트 `.env` 전체를 받지 않습니다.
Lean은 실행 import graph의 credential 소비가 0이어서 별도 빈 secret 디렉터리도 만들지 않고
Compose에 명시된 비밀 아닌 런타임 설정만 받습니다. context-service는 정적 소비가 확인된
BOK·Finnhub·FRED·KRX·OpenDART·SEC 여섯 credential만 받으며, 관측 원장에 아직 없는 소비자를
미사용으로 추정하지 않습니다. 앞의 네 secret 소비 서비스는 각각
`data/secrets/{tradingagents-web,tradingagents-cli,api-gateway}` 및 operator token과 분리된
`data/secrets/context-service/credentials`의 read-only mount를 exact filename allowlist로
startup-load하며 symlink·비정규 파일·권한 위반·필수 파일 누락을 닫습니다. broker/provider
credential 이름은 Compose process environment에 없고, `scripts/materialize-owner-secret-files.py`가
기존 `.env`의 허용값만 0600 원자 파일로 이관합니다. Web과 CLI는 같은 loader/allowlist를
쓰지만 owner 디렉터리는 공유하지 않습니다. TradingAgents run/cancel/requeue/watch-job은
기존 operator bearer를 요구하고 토큰은 보드 컴포넌트 메모리에만 있습니다. Web·CLI는
`runtime_env.json`을 생성하지 않으며 일반 run DTO의 provider/OpenDART/KRX/BOK credential 입력은
엄격한 422로 거부합니다.

### 4.5 TradingAgents

현재 버전은 `0.4.0+kr`(`apps/tradingagents/pyproject.toml`)로, 업스트림 TradingAgents 0.4.0 위에 국장/Web/Docker 포크를 얹은 상태입니다. same-day OHLCV는 `Asia/Seoul`과 절대 epoch age를 명시하고, memory 조회는 `as_of` point-in-time 계약으로 백테스트 미래참조를 차단합니다. 프로덕션 패키지는 dev extra의 Ruff 0.16 minor와 `F/B` 규칙으로 검사하며 `cli/`·`samples/`·`tests/`는 이 좁은 계약과 분리합니다. 광역 ignore나 per-file ignore 없이 프로덕션 위반 0을 유지합니다.

사용자 실행 UI는 `workspace-ui`의 `/markets/agents` React 보드가 소유합니다.
`lib/api/trading-agents.ts`가 Go Gateway의 `/api/trading-agents/{meta,runs,...}`만
사용하고, 공급자·모델·분석가·리서치 깊이·언어는 런타임 `/api/meta` 응답에서
동적으로 구성합니다. 실행 생성, queued/running 취소, failed/cancelled 재큐,
구조화 보고서의 dry/live 감시봇 잡 생성, 통합/구간/에이전트 Word 다운로드가
한 보드에 모여 있습니다. live 감시봇 잡은 비활성으로만 생성되고 기본 대상은
dry입니다. 네 mutation은 operator bearer 보호이고 일반 run DTO는 credential 입력을 422로
거부합니다. 구 `tradingagents/web/templates`·`web/static` Jinja 표현층은 없으며,
FastAPI는 분석 런타임과 파일 API만 담당합니다.

Alpha Vantage는 가격·기술지표 공급자 선택에서 빠지고 실적 transcript·재무·뉴스 보강만 남습니다.
`dataflows/alpha_vantage_transport.py`가 실제 HTTP의 유일한 소유자이며 send 직전 thread lock과
`flock` 아래 append-only 원장을 `/app/data/state`에 기록합니다. Web과 CLI는 같은
bind를 써 실패·재시도까지 같은 호출로 셉니다. `/api/alpha-vantage/quota`의 5필드는 Gateway
`/api/trading-agents/alpha-vantage/quota`와 typed client를 거쳐 보드 구석에 표시됩니다. ET 일자와
rolling 24시간 중 큰 사용량 및 24시간 rate-limit latch를 쓰지만 `authoritative:false`이며, 공식 reset
시각 미명시·rolling 통설·동일 키 외부 사용 관측 불가를 툴팁에 항상 밝힙니다.

TradingAgents는 `context-service` bundle을 소비하지만 분석 요청에는 `force_refresh=true&consumer=tradingagents`를 사용해 항상 새로 수집한 데이터를 받습니다. `tradingagents/source_progress.py`는 bundle `source_status`와 같은 7개 그룹의 화면 이름·누락 영향을 소유하며 수집 시작→소스별 완료/부분/실패→분석 시작 로그를 첫 LLM 노드 전에 저장합니다. `/api/meta.source_catalog`와 실행 보드가 이 목록을 소비하고, 실행 중 선택 상세는 2초마다 같은 detail API를 갱신합니다. 반대로 시장 UI의 회사개요/종목정보 패널은 DB에 저장된 최신 payload를 먼저 보여주고, 백그라운드에서 재수집해 내용 해시가 달라진 경우에만 DB와 UI 갱신 대상으로 삼습니다. 회사개요 bundle의 `company_profile`은 `instrument_profiles`에도 미러링되며, 기존 bundle을 읽을 때도 누락된 profile row를 백필합니다. 보고서 산출 시 자동 진입/청산 연계를 위한 `report_manifest.json`도 함께 저장합니다. market analyst는 QQQ/SPY 1차 프록시의 source/basis/stale/null 필드를 번들 원문 그대로 받고 이를 약한 방향·모멘텀 증거로만 사용하며 절대가격·거래량·VWAP을 추론하지 않습니다. 프롬프트와 데이터 소스 문서는 `docs/tradingagents/`와 `apps/tradingagents/tradingagents/doc_sync_registry.py`를 기준으로 동기화합니다.

**context-service 미장 소스·Fed 보조신호 구조(2026-08-20).** `service/providers/adapters/`에 역할별 경계를 둡니다. `us_finnhub.py`는 회사개요·회사/글로벌 뉴스·내부자·대체데이터·브로커 추천/실적을 맡고 `finnhub_cache.py`가 900초 메모리 및 1일/7일 원자 파일 캐시를 소유합니다. 글로벌 `/news`의 900초 정책은 제품이 쓰는 `category=general`에만 적용합니다. `statement_history_us_sec.py`는 SEC companyfacts를 미장 재무 이력의 기준 원장으로 정규화하며 Finnhub as-reported는 구조/접수시각/불일치 진단에만 씁니다. SEC HTTP와 원본 캐시는 `us_sec.py` 한 곳이 소유합니다. 전송은 표준 `requests`에 공식 `{company name} {contact email}` User-Agent, `gzip, deflate`, URL별 명시 `Host`만 적용하며 비SEC host는 네트워크 전에 거부합니다. 종목맵 원천은 `company_tickers_exchange.json`이며 `fields/data` 응답을 내부 ticker→CIK 형식으로 정규화합니다. 프로세스·재기동 경계를 넘는 파일 잠금과 영속 state로 모든 SEC 요청 시작을 직렬화하고 기본 1.1초 간격, 403/429 최소 24시간, transport/5xx 유계 지수 backoff를 적용합니다. ticker-map은 항목 수 하한을 통과한 원자 파일만 인정하며 companyfacts는 `raw/sec/companyfacts/CIK{10자리}.json`에 CIK별 7일 캐시로 보존합니다. `us_candles.py`는 open-trading-api 미장 캔들스토어를 pandas OHLCV 경계로 바꿔 `us_finance.py` 기술지표에 공급합니다. `us_macro_regime.py`는 기존 FRED 페처를 미장 국면으로 렌더링하고 날짜·실제 series ID별 900초 series-map 캐시를 공유합니다. Fed 보조신호는 `prediction_markets_kalshi.py`(analyst 토픽과 입장 관측 토픽이 분리된 Kalshi 공식 Trade API), `prediction_markets.py`(Kalshi 우선 dual-venue 집계 + Polymarket Gamma 보조, 선택적 CLOB 품질 상향과 CLOB 451 격리, 본문 `fetched_at`), `rates_futures.py`(ZQ 12개월 곡선)로 분리되고, `source_cache.py`가 외부 원본에만 TTL/single-flight를 적용합니다. 공용 태스크 실행기는 `SourceBlockResult`만 구조 그대로 보존하고 기존 문자열 태스크는 계속 문자열로 유지합니다. `us_builder.py`/`kr_builder.py`가 두 신호를 뉴스 블록의 별도 슬롯과 metadata에 배선하며, 보조신호 실패는 warnings에 남겨도 news/전체 bundle 상태를 강등하지 않습니다.

2026-08-29 현행 `prediction_markets.py`는 CLOB 451이 Gamma를 막지 않도록 회로를 분리하고,
Gamma BBO/last/outcome 파생 품질과 Kalshi 간 정산·60초 동시성 비교기를 소유합니다. 비교 숫자는
정산 의미·양방향 호가·유동성을 모두 검증한 경우에만 품질 경고와 같은 객체에 존재합니다.
CLOB 정상화는 제품 완료 조건이 아니며 Gamma 대체 경로는 완료 상태입니다.

SEC 복구는 secret 인증된 `POST /api/ops/sec/recovery-probe` one-shot이
`source_maintenance.py`의 내부 runtime lease를 소유합니다. lease가 활성화되면 새 bundle
등록·refresher dispatch를 막고 실제 build 전부를 drain하며, 외부에 lease token을 노출하지
않고 서버 고정 non-AAPL financials build 하나만 통과시킵니다. SEC
송신 원장은 `diagnostics/sec-outbound-{audit.jsonl,state.json}`에 `sent/skipped`, origin,
host·endpoint class, UTC/KST 시각과 결과를 남깁니다. HTTP 실패는 cookie를 제외한 allowlist
응답 헤더, 구체 사유 우선 본문 분류·크기·해시·4KiB bounded excerpt, HTTP 버전과 User-Agent 원문 대신 SHA-256/길이를
0640 원장에 더해 IP 전체 차단과 자동화 client 분류를 구분할 근거를 보존합니다.
별도 `diagnostics/sec-egress-rate-state.json`과 `.sec-egress-rate.lock`은 요청 예약·다음 허용
시각·실패 class/backoff를 `0640`으로 보존합니다. `/api/ops/source-maintenance/status`가 이
게이트 상태도 내보내며, 재기동이나 대기 중 caller가 간격·차단을 우회하지 못합니다.
build 문맥은 `ContextVar`와 `copy_context()`로 deadline worker와 provider thread pool까지 전파하고 drain 실패는
lease를 발급하지 않습니다. panel 차단은 HTTP 409의 `source_maintenance` 상태로 응답합니다.
실제 403/429 뒤에는 state의 24시간 기준점과 recovery 잠금을 재기동 뒤에도 읽어 일반
bundle을 cache/unavailable로 고정합니다. 기준시각이 지난 유효 lease의 고유 build만
map→submissions→companyfacts를 이어갈 수 있고, fresh financial panel의 상태·제표·이력·
markdown 판정, ticker map 5,000건 이상·AAPL/대상 CIK·submissions/companyfacts artifact를
모두 통과해야 일반 SEC admission을 다시 엽니다. state/current audit/rotation chain의
발신 전후 SHA-256과 0640 권한도 operator verdict에 포함합니다.
서비스 기동은 atomic writer 도입 전 생성된 기존 state/current audit/5세대 rotation도 내용·mtime을
다시 쓰지 않고 `0640`으로 강제하고 설정된 운영 gid를 공유하며, symlink 또는 권한/소유 그룹 변경
실패가 있으면 기동을 거부합니다. process-local lease와 일치하도록 Compose worker/replica는 1입니다.
브라우저에서 정확한 ticker-map URL이 성공해 IP 전체 차단 전제가 깨진 경우에는 현재 실제
`sent`와 정확히 같은 `SEC_RECOVERY_DIAGNOSTIC_ANCHOR`가 설정된 동안만 ops 인증·nonce·명시
확인을 거친 `diagnostic_only` ticker-map 한 건이 24시간 전에 통과합니다. 응답은 운영 cache에
쓰지 않고 일반 admission도 열지 않으며, 발신으로 anchor가 바뀌는 즉시 예외는 자동 소멸합니다.
참조 EDGAR client와 같은 표준 `requests` 요청 형상 및 새 선언형 연락처를 검증할 때는 같은
exact-anchor 조건에 `confirm_edgar_client_request_shape`를 더한 full one-shot만 이전 backoff를
한 번 넘습니다. 성공한 동일 maintenance lease는 map→submissions→companyfacts를 1.1초 간격으로
끝까지 검증하고, 실패하거나 첫 발신으로 anchor가 바뀐 뒤에는 새 one-shot이 이 예외를 재사용할
수 없습니다. 구 HTTP/2·browser-TLS 확인 플래그는 복구 권한으로 인정하지 않습니다.
TradingAgents의 독립 SEC HTTP는 네트워크 전에 거부해 context-service만 송신 경계를 소유합니다.
US `statement_history_groups`는 `financials` scope/group에서만 SEC companyfacts를 열며,
market·news·개별 panel 요청은 다른 source group을 암묵 예열하지 않습니다. CFTC 주간 자료는
일반 bundle에서 cache/stale만 읽고, 외부 refresh는 `/api/ops/cftc/refresh`의 NQ/ES·명시 확인·
`isolated_probe:` origin을 모두 만족할 때만 허용해 별도 sent/skipped 원장에 남깁니다. 공식 파일
한 번이 exact NQ·ES를 같은 원자 cache에 넣으며, `cftc-refresh-state.json`은 release별 구 회차
12회/30분 gate와 transport·5xx·429·403의 별도 유계 상태를 재기동 뒤에도 보존합니다. 실패 시
cache는 교체하지 않고 `stale_fallback`과 원인을 함께 반환합니다.
context-service 테스트는 임포트 전에 임시 `CONTEXT_SERVICE_DATA_ROOT`를 만들어 Compose의
운영 `/app/data` 원장·캐시를 수정하지 않습니다.

예측시장 일별 보존은 bundle 요청과 분리된 `service/prediction_market_snapshot_scheduler.py`가 프로세스당 singleton으로 ET 16:30에 주말 포함 실행합니다. `prediction_market_snapshot_store.py`가 Postgres `prediction_market_snapshot` 테이블을 우선 사용하고, DB 미가용이면 `CONTEXT_SERVICE_DATA_ROOT/snapshots/prediction-markets/{topic}/{YYYY-MM-DD}.json`에 원자적·불변 파일을 남깁니다. schema v2는 Kalshi·Polymarket 양 venue 원본/파싱값, 가격 출처와 선택 재시도 이력을 보존합니다. 키는 `(topic, snapshot_date_et)`이고 성공값을 덮어쓰지 않습니다. 16:30/17:00/17:30의 토픽별 총 3회 정책 뒤 실패 사실도 envelope로 저장하며, 기동 시 최근 7일 누락은 감사하되 복원 불가능한 과거값을 지어내지 않습니다.

선택 신호 `KXFOMCDISSENTCOUNT`는 `service/fomc_dissent_observation.py`가 ET 16:30~16:34에 주말 포함 하루 한 번 관측해 `topic=fomc_dissent_observation` 불변 snapshot으로 남깁니다. 활성 child 전건에 `two-sided AND depth≥5 AND (absolute spread≤0.10 OR relative spread≤0.50) AND (OI≥100 OR 24h volume≥10)`을 적용합니다. 하나라도 실패하거나 snapshot이 관측 뒤 26시간(DST 종료일 25시간+1시간 여유)을 넘기면 event 전체를 `unavailable/market_found=true`로 두고 analyst block·parsed result·raw에서 분포 숫자를 전부 억제합니다. 정상일 때만 midpoint 대신 bid/ask 구간을 공개하며 일반 bundle은 새 Kalshi 호출을 만들지 않습니다.

번들 페치는 **실패하면 런을 중단합니다**. `tradingagents/context_service.py`의 `fetch_context_bundle_with_error()`가 `(번들, 사유)`를 돌려주고, 웹(`web/runtime_graph_run.py`)과 CLI(`cli/main.py`) 양쪽이 번들을 못 받으면 그래프를 한 번도 stream 하지 않고 `ContextBundleUnavailableError`로 끝냅니다(웹은 `fail_run`이 잡아 `status=failed` + 사유 기록). 애널리스트가 live tool을 쓰지 않는 구조라 번들이 비면 데이터가 0이고 회복 경로가 없기 때문입니다. 클라이언트 타임아웃 기본값은 **180초**(`CONTEXT_SERVICE_TIMEOUT_SECONDS`로 조정)이고, 서버는 fresh-build 재시도와 backoff 전체를 **150초**(`CONTEXT_SERVICE_BUNDLE_BUILD_DEADLINE_SECONDS`) 안에서 끝냅니다. 예산 소진 시 재빌드를 시작하지 않고 명시적 `stale` 응답 또는 오류를 반환합니다. KR `market_microstructure` 내부 6개 레그는 번들 12초·패널 30초의 별도 총예산을 갖습니다(`CONTEXT_SERVICE_KR_{BUNDLE|PANEL}_MARKET_MICROSTRUCTURE_TIMEOUT_SECONDS`). 빈 컨텍스트로도 강행하려면 `TRADINGAGENTS_ALLOW_EMPTY_BUNDLE=1`을 설정합니다.

실행 그래프는 **bundle-only**입니다. 애널리스트 4종(market/sentiment/news/fundamentals)은 live tool을 바인딩하지 않고 `context-service` 번들을 읽으므로, 업스트림의 tool round(ToolNode, `tools_*` 노드, `should_continue_*` 라우터)를 두지 않고 애널리스트 노드에서 곧바로 clear 노드로 넘어갑니다. `graph/analyst_execution.py`의 `AnalystNodeSpec`은 업스트림 호환용 `tool_node`/`uses_tools` 필드를 들고 있지만 이 포크에서는 `uses_tools=False` 고정이며, `graph/setup.py`의 `GraphSetup.setup_graph()`가 `uses_tools=True`인 spec을 만나면 `ValueError`로 거부합니다. 아무 동작도 하지 않던 `analyst_concurrency_limit` 노브는 제거했습니다. 체크포인트 thread ID에는 `analysts/debate/risk/asset` 그래프 형태 서명(`_run_signature`)이 섞여 들어가, 애널리스트 선택이나 라운드 수가 달라진 재개는 이전 체크포인트를 재사용하지 않습니다.

실행 시작 시 `TradingAgentsGraph.resolve_instrument_context()`가 종목 신원을 1회 해석해 초기 상태 `instrument_context`로 싣고, CLI(`cli/main.py`)·`propagate()`·Web 런타임(`tradingagents/web/runtime_graph_run.py`) 세 경로 모두 같은 값을 주입합니다. 애널리스트·매니저는 `build_instrument_context()`로, 리서처 2인과 리스크 3인은 `get_instrument_context_from_state()`로 이 문자열을 읽습니다.

`apps/tradingagents/tradingagents/` 하위 구조에서 최근 늘어난 부분은 다음과 같습니다.

- `dataflows/`: 기존 US/KR 수집 모듈에 더해 `fred.py`(FRED 미국 매크로 시계열), `polymarket.py`(Polymarket 예측시장 확률), `symbol_utils.py`(벤더 조회용 심볼 정규화 단일 소스. 한국장 6자리 코드와 `.KS`/`.KQ`는 규칙에 걸리지 않아 그대로 통과), `market_data_validator.py`(수치 주장 검증용 결정론적 OHLCV/지표 스냅샷), `errors.py`(`VendorError` -> `NoMarketDataError`/`VendorRateLimitError`/`VendorNotConfiguredError` 오류 분류)가 있습니다. 벤더 선택은 `dataflows/interface.py`의 `route_to_vendor()`가 맡고, `default_config.py`의 `data_vendors`에 `macro_data: "fred"`, `prediction_markets: "polymarket"` 두 카테고리가 추가됐습니다. 이 둘은 `OPTIONAL_CATEGORIES`라 실패해도 실행을 중단시키지 않습니다.
- `agents/utils/`: tool wrapper에 `macro_data_tools.py`(`get_macro_indicators`), `prediction_markets_tools.py`(`get_prediction_markets`), `market_data_validation_tools.py`(`get_verified_market_snapshot`)가 추가됐습니다. bundle-only 그래프라 이 tool들은 모듈로만 존재하고 애널리스트 프롬프트에는 노출되지 않으며, 실제 배선은 context 번들 주입 경로로 붙입니다. FRED가 그 첫 사례입니다 — 아래 US→KR 매크로 링키지 참조.

**US→KR 매크로 링키지(국장 전용, 2026-07-27).** 국장이 미국 매크로에서 자유로울 수 없으므로, 미국 매크로와 국장 지표를 같은 날짜축에 정렬하고 상관·베타까지 **코드에서 계산해** 뉴스 분석가에게 넘깁니다(LLM에게 표를 눈대중시키지 않는 것이 목적). bundle-only 구조라 tool이 아니라 번들 경로로 붙였습니다.

- 수집·계산은 context-service가 합니다: `service/providers/adapters/us_macro_fred.py`(FRED 시계열 페처, `tradingagents/dataflows/fred.py`의 쌍둥이 — 한쪽이 바뀌면 양쪽 갱신) + `service/providers/adapters/kr_macro_linkage.py`(정렬·통계·마크다운 렌더).
- 소스: 미국 매크로(UST10Y/DXY/VIX/2s10s/정책금리/CPI·core PCE) = FRED, KOSPI/KOSDAQ = yfinance `^KS11`/`^KQ11`, USDKRW·국고채10년 = BOK ECOS `StatisticSearch`. KRX `kospi_dd_trd`는 `basDd`로 하루씩만 조회돼 1년치에 250요청이라 쓰지 않습니다.
- 정렬은 국장 거래일 축이고 미국 변수에는 1거래일 시차를 줍니다(국장 t일 세션은 t일 미국 세션 결과를 알 수 없음). 상관·베타는 일별 시리즈만 쓰고 월별은 수준 참고로만 둡니다. 표본 `n<20`이면 통계를 내지 않습니다.
- 배선: KR 태스크 `us_macro_linkage`(news 그룹) → 번들 키 `analyst_blocks.news.us_macro_linkage_block` → `news_analyst` KR 분기 전용 섹션 + Analysis rules 7~11(과거 통계 기반 파급 추론, 환각 방지, 채널 노출 판정). `macro_catalysts`에는 합치지 않습니다(합치면 같은 표가 프롬프트에 두 번 실림).
- 종목 무관(market-wide) 블록이라 (기준일·창) 키 TTL 메모로 재사용합니다. 없으면 종목마다 외부 10요청이 반복돼 유니버스 스캔에서 레이트리밋에 걸립니다.
**국장 지수 컨텍스트(2026-07-29).** 종목 하나만 보면 시스템적 하락과 종목 고유 악재를 가를 수 없어 시장 분석가가 매번 신뢰도를 깎았습니다. 벤치마크·업종 지수·글로벌 반도체 사이클을 시장 분석가에게 직접 넘깁니다.

- 어댑터 `service/providers/adapters/kr_index.py`. KRX OpenAPI 지수 그룹(`idx`: `krx_dd_trd`/`kospi_dd_trd`/`kosdaq_dd_trd`)을 `kr_krx.fetch_krx_index_rows()`로 읽고, SOX(`^SOX`)는 yfinance로 받습니다.
- 업종 매핑은 DART `induty_code`(KSIC) 접두 기준입니다(예: `261` → `KRX 반도체`). KRX 종목기본정보의 `SECT_TP_NM`은 유가증권 종목에서 비어 있어 못 씁니다. 매핑 실패 시 **틀린 업종을 붙이지 않고** 업종 등락 리더보드(상·하위 5)로 대체합니다. SOX는 반도체로 매핑된 종목에만 붙이며, 미국 종가라 이미 끝난 국장 세션이 아니라 **다음 세션에 선행**한다고 블록에 명시합니다.
- 배선: KR 태스크 `index_context`(market 그룹, KSIC 코드는 태스크가 직접 해석 — 태스크들이 병렬이라 순서를 못 줌) → `analyst_blocks.market.index_context_block` → `market_analyst` KR 분기 섹션 + Analysis rule 6(움직임을 시스템적/업종/종목고유로 귀속시키고 비교한 수치를 인용).

**프런트 표현 단일 소스(2026-09-07, N13 반영).** CSS 표면·상태색은 `frontend-shared/src/design/tokens.css`, 캔들·지표·차트 크롬·성과 계열색은 `frontend-shared/src/design/tokens.ts`(`DESIGN_TOKENS`, `SERIES_PALETTE`, `TRADING_VIEW_THEMES`, `WATCH_BOT_ANALYTICS_COLORS`)에서만 옵니다. `frontend-shared/src/hooks/use-ds-theme.tsx`가 두 앱의 `ds-theme` 저장·동일 문서 구독·다른 탭 갱신과 html ancestor를 소유하며 공식 sync가 양 앱 mirror를 만듭니다. 전역 Toast도 같은 훅의 `data-theme` ancestor와 surface/ink/hairline/status 토큰을 직접 소비하며 OS media의 `dark:` 표면을 별도 권위로 쓰지 않습니다. lightweight-charts는 캔버스에 직접 그려 CSS 변수를 못 읽으므로 CSS가 아니라 TS 상수를 주입합니다. 비생성 앱 TS/TSX/CSS에는 hex 리터럴을 두지 못하며 architecture 계약이 재유입을 막습니다. Lucide 아이콘도 `frontend-shared/src/ui/icons.tsx`만 패키지를 import하고, 두 앱은 동기화된 공용 경계를 소비해 기본 20px·stroke 1.75를 공유합니다. 전역 화면 목록과 레일도 같은 원본의 `src/nav/services.ts`·`src/nav/GlobalNavRail.tsx`만 수정한 뒤 공식 sync로 두 Next 앱의 `src/generated/frontend-shared/` 사본에 배포합니다. `BoardShell` 로컬 aside와 `MobileWorkspaceNav`는 없으며 데스크·보드는 `GlobalNavFrame` 하나만 소비합니다. 모바일 종목 상세의 레일 링크는 현재 sheet history를 교체하고 active 항목은 가로 viewport 안으로 자동 스크롤합니다. 레일은 데스크 세션·API·5Hz live 상태를 구독하지 않는 `memo` 경계라 본문 리렌더와 분리됩니다. Backtester의 독립 sidebar·5탭 모바일 nav는 이 통합 범위 밖입니다. N13 E2E는 발행자가 명시한 `staged`(pre-commit) 또는 `commit`(post-commit) phase와 expected HEAD/tree를 config 진입에서 검증하고 같은 값으로 세 flavor를 archive·build하며, 실행 support·후보 source digest·build ID/env를 manifest로 결속한 뒤 잘못된 SHA/tree와 후보 바이트 변조를 거부합니다. 백테스터 폰트는 원격 Google Fonts build가 아닌 workspace와 같은 시스템 fallback stack을 사용합니다. 브라우저 탭·sidebar/header·PWA manifest·생성 리포트/MCP 표기는 `MyTradingDesk` 또는 `MTD` 계열이며, `tests/architecture/branding_contracts.py`가 Git-visible 실행 확장자를 repo-wide로 검사해 KIS 소유 앱명 재유입을 막습니다. `kis_backtest` 호환 식별자와 KIS 브로커 기능 표기는 이 브랜딩 계약의 변경 대상이 아닙니다.

- 방향색은 **시장 관행별**입니다: 국장 상승 `#ef4444`/하락 `#3b82f6`, **미장 상승 `#0f8f6f`(초록)/하락 `#d92b3a`(빨강)**. CSS 계층은 `tokens.css` 의 `[data-market="us"]` 스코프 오버라이드가 처리하므로 컴포넌트에 시장 분기를 뿌리지 않습니다 — 미장 서브트리에 `data-market="us"` 만 걸면 그 안의 `.ds-up`/`.ds-down`/`--ds-*-soft` 가 전부 뒤집힙니다. 차트처럼 CSS 변수를 못 읽는 계층은 `tokens.ts` 의 `directionColors(theme, market)`. 국장/미장 공용 차트(`SharedOHLCDetailChart`, `SharedIntradayLineChart`, `SharedIntradayTrendCard`)는 `market` prop 을 받으며 기본값은 `kr` 입니다. 종전에는 세 벌이 공존했습니다 — 종목 차트 로즈/스카이, **지수 차트는 초록↑/빨강↓(서구식 반전)**, 워치봇만 한국식. 지수 차트·지수 실시간 페이지의 반전을 제거했습니다.
- 램프 선택은 차트 배경 기준입니다: `SharedOHLCDetailChart`/`WatchBotStockCandleChart`는 `background: transparent`(라이트 카드 위)라 light 램프, `IndicesWorkbenchChart`는 자체 다크 배경(`#131722`)이라 dark 램프. 이 차트는 활성 대표 지수의 `market`을 받아 국장은 빨강↑/파랑↓, 미국 지수는 초록↑/빨강↓ 캔들을 그립니다.
- 지표선(MA/WMA/볼린저/RSI)은 `SERIES_PALETTE`가 단일 출처이고 범례(`DETAIL_CHART_MA_COLORS`, 지수 실시간 페이지 SMA 범례)가 같은 값을 참조해 차트와 갈라지지 않습니다. dark 값은 종전과 동일하고, light 값은 흰 카드 대비 4.6:1 이상으로 새로 정의했습니다(종전 다크용 색은 흰 배경에서 1.5~2.8:1이라 라이트 전환 시 지표선이 증발합니다).
- 방향색이 아닌 계열색은 `CATEGORICAL_PALETTE`, 워치봇 성과 차트는 `WATCH_BOT_ANALYTICS_COLORS`를 소비해 앱 로컬 팔레트를 만들지 않습니다.

**정식 국장/미장 데스크(2026-08-12, S5 정리 반영).** design-preview에서 검수한 신규 UI를 정식 경로로 승격했고 프리뷰 라우트와 목업 입력은 모두 제거했습니다.

- **S1/S4 승격(2026-08-11~12)**: 위성 보드 4종(구독 설정·투자자 집계·국민연금·TradingAgents)이 정식 경로 `/markets/{watchlist,investor-aggregates,nps,agents}`로 이동했습니다. TradingAgents는 S4에서 동적 `/meta` 옵션과 실행·취소·재큐·감시봇·구간별 Word까지 실배선되고 2999 Jinja UI를 대체했습니다. 시스템 현황의 기존 `/api/system/status` 집계는 `md:feed:status.sockets`를 정규화해 국장·미장 소켓별 연결/구독/마지막 틱/재접속을, TradingAgents `/api/meta.source_catalog`를 실데이터 소스 목록으로 함께 표시합니다. 공용 셸은 `src/components/board/BoardShell.tsx`(+use-ds-theme), 보드 데이터 훅은 `src/lib/boards/{live-boards,mock-boards}.ts`이며 useLiveBoard가 숨김 탭 폴 가드를 공유합니다.
- **S3/S5 데스크 승격(2026-08-11~12)**: 국장 `/markets`와 미장 `/markets/overseas-stock`이 `shared/desk/DeskPage.tsx`를 목업 없이 렌더합니다. 프리뷰 desk/desk-us와 `preview-mock.ts`는 S5에서 삭제했습니다. 구 6개 시장 콘솔을 열던 `[market]` 동적 라우트와 `MarketWorkbench`도 제거했습니다.
- **S4/S5 지수 워크벤치 승격(2026-08-12, F-1 현재값/차트 분리 2026-09-03)**: `/markets/indices`는 `components/board/indices/IndicesWorkbenchPage.tsx`를 렌더합니다. `lib/boards/indices-data.ts`가 국내 대표 지수 3종의 15초 LS `t1511` 현재값 타일 폴(Gateway 15초 공유 캐시), 타일과 함께 받는 canonical `index_kr` store 분봉 차트, 해외 대표 지수 3종의 15분봉 store와 활성 업종 그룹의 60초 live 폴, 선택 계열의 일·주·월·년 OHLC를 담당합니다. 카드·목록의 live 상태와 차트 freshness는 분리하고, 숨김 탭에서는 폴링을 건너뜁니다. store miss는 unavailable+E1 durable request로 끝나고 `t8409/t8429/t3518` 동기 프록시나 KIS로 폴백하지 않습니다. `IndicesWorkbenchChart.tsx`는 캔들/라인, SMA 20·50·100·200, 거래량, 수평선, 범위·% 정규화, 대표 지수·업종 최대 10계열 오버레이를 제공합니다. 절대값 오버레이는 primary와 primary SMA를 명시적 right, 첫 comparison을 계열색 left, 세 번째 이후를 각자 독립 overlay scale로 배정하며 % 정규화에서는 right 하나를 공유합니다. 구 `IndicesRealtimePage`·`IndicesOverlayChart`와 프리뷰 전용 라우트·데이터 사본은 삭제됐습니다.
U9: `lib/boards/index-series.ts`는 서버 날짜/KST·ET 분봉과 UTC 날짜봉의 순수 시각·중복 검사를, `components/board/indices/overlay-points.ts`는 실제 epoch 기반 차트 행 정규화를 소유한다. 지수 당일 전체 구간 권위가 없는 현재 DTO는 당일 부재로 표시하고 마지막 저장일 보기에서만 저장 분봉을 표시한다. US native Y는 미지원이며 기존 RS 종가 fallback은 별도 유지한다.
N15 B1: core `us_session_authority.rs`가 달력 snapshot에 결속한 미장 세션 권위를 반환하고, gateway `handlers/market_session_authority.go`가 무캐시로 전달한다. 프런트 `lib/api/session-authority.ts`는 서버 기한과 요청 중 단조 시계 최댓값으로 응답 수명을 검사한다. `tools/n15-b1/run.py`가 합성 경계 검사를 소유하며 데스크 활성 세션 UI 연결은 후속 B 단위다.
- 백테스터의 `성과 분석`·`거래 내역` 레일은 `/backtest#backtest-results`·`#backtest-trades`의 실제 section과 연결됩니다. 100vh 전역 프레임 안에서는 `.ds-backtester-main`이 유일한 세로 scroll owner이며, hash 이동은 즉시 scroll→`preventScroll` focus→짧은 highlight 순서로 처리해 사용자의 즉시 역스크롤을 막지 않습니다. 결과가 없으면 설정 이동 CTA를, 거래가 0건이면 살아 있는 empty section을 표시합니다.
- 데스크 라이브 계층은 `strategy_builder/frontend/src/components/markets/shared/desk/live/` — `kr.ts`/`us.ts`가 동일 `DeskLiveAdapter` 계약을 구현합니다. `market-rules.ts`의 시장별 싱글턴과 `registry.ts`의 어댑터 선택을 `useDeskLiveData`·시세/계좌 소비자가 공유하고, `session-overlay.ts`가 세션 전환 시 시장별 삭제 규칙을 적용합니다. `domain-factories.ts`는 에이전트·context·스트림 코드 집합·체결통보 및 이력/기술지표·계좌/주문 읽기 결과의 공용 골격을 조립하며, 시장별 소스 조회·실패·날짜 축·문구는 각 어댑터에 남습니다. `live/index.ts`는 외부 소비 API만 재수출하고 내부 팩토리·overlay 헬퍼는 공개하지 않습니다. `useDeskLiveData`는 **`{overlay, status, live}` 세 갈래**를 반환합니다. `shared/desk/useDeskController.ts`가 이 세 갈래의 스트림/폴 신선도 우선순위, 세션 자동 선택과 화면 상태를 한 번 조합해 표현 셸에 전달합니다. 라이브 모드는 도착 전 스켈레톤·실패 사유를 표시하며 목업으로 강등하지 않습니다. 보유종목 코드는 워치리스트·선택 종목과 같은 quote SSE 한 연결의 exact 합집합에 들어가고, 자기 세션의 신선한 틱만 현재가·평가금액·평가손익·수익률과 계좌 평가 delta에 반영합니다. 수량·평균단가·주문가능수량은 30초 브로커 스냅샷이며 패널이 이 차이를 표시합니다. `useDeskLiveData`의 브라우저 visibility 구독은 숨김 탭의 전 도메인 폴·스파크 백필을 건너뛰고 시세·호가·수급 SSE와 체결통보 WS를 닫으며, 복귀 시 밀린 폴 1회와 스트림 재연결을 즉시 수행합니다. `live/notice.ts`의 계좌 단위 KIS 체결통보 WS도 비정상 close/error에 1초→30초 지수 백오프로 같은 TR·HTS ID를 재구독하며, effect cleanup은 socket과 예약 timer를 함께 취소합니다. `hooks/useViewportMode.ts`는 900px 경계를 `useSyncExternalStore` 한 곳에서 판정하며 현재 `DeskLayout`의 데스크톱 인라인 사이드바와 모바일 관심종목 시트가 동시에 mount되지 않도록 표현 트리만 가릅니다. 이 디렉터리의 `request-timeout.ts`는 REST 요청 1건마다 기본 20초 `AbortController` 타이머를 합성하고, 국장 exact 축 조회도 요청마다 독립 타이머를 적용합니다. 공유 차트·현재가 single-flight는 HTTP 타임아웃 소유권과 화면 소비자 취소를 분리해 한 도메인의 정리가 다른 도메인의 공유 요청을 끊지 않습니다. 분봉 초기 깊이는 화면 mount 뒤 첫 종목 문맥에서 한 번만 고정해 모바일 3,000봉, 데스크톱 20,000봉을 국장·미장 어댑터에 함께 전달하므로 회전·리사이즈가 재조회를 만들지 않습니다. 주문 폼·매수가능 조회·안전 확인·제출·정정·취소는 `shared/desk/DeskTradePanel.tsx`의 응집 controller 하나가 소유하고 주문 활동 패널과 공유합니다.
- 데스크 일/주/월/년봉의 시장 상대강도(RS)는 같은 `candles` 도메인에 결합돼 별도 훅을 만들지 않습니다. `live/relative-strength.ts`가 거래일 교집합·첫 공통 봉 100 리베이스·달력 주/월/년 폴드를 순수 계산하고, `relative-strength-source.ts`가 `lib/boards/indices-data.ts`의 지수 워크벤치와 5분 promise 캐시를 공유합니다. `kr.ts`는 워치리스트의 `kospi/kosdaq`으로 0001/1001을, `us.ts`는 원 거래소 `NAS/NYS/AMS`로 COMP/SPX를 고릅니다. 지수 실패·시장 미상은 `overlay.rsSeries`만 비우고 캔들은 유지하며, 분봉은 RS를 조회하지 않습니다.
- 구 데스크 삭제·모바일 성능 게이트는 `scripts/desk-realtime-measure.mjs`가 담당합니다. 정규장에 0.5초×120회 DOM 샘플을 수집하면서 같은 종목의 Redis `md:tick`/`md:obtick`과 브라우저 요청 타임라인을 함께 기록해 현재가 포착률, 최우선 잔량 변화, 현재 분봉, REST 상한, 스트림 손실 시 폴백 배지, 초당 관측 렌더 수를 판정합니다. `--mobile`은 Pixel 7 뷰포트·터치를, `--cpu-throttle`은 CDP CPU 감속을 적용하며 pageerror 0·최대 렌더 5Hz·종목 전환 뒤 해당 종목 차트 재표시 3초 이내를 함께 검사합니다. 장외에는 `not-measurable`로 종료하고 날짜 결과 파일을 쓰지 않으므로 정규장 합격 근거로 사용할 수 없습니다.
- **삭제 게이트 완료(2026-08-12 09:36 KST):** UI 현재가 변화 47회/서버 표본 41회(114.6%), 최우선 잔량 119회, 현재 분봉과 일봉 추종, 호가 REST 0회·시세 REST 3회, 평균 3.27Hz·최대 5Hz, 스트림 손실 시 REST 폴백을 모두 통과했습니다. 결과 JSON은 런타임 데이터인 `data/diagnostics/desk/desk-realtime-measure-20260812.json`에 보관합니다. 이 측정에서 API Gateway의 30초 `WriteTimeout`이 SSE를 강제 종료하던 원인을 발견해 장기 스트림이 끝까지 열리도록 전역 write timeout을 해제했습니다.
- 반환 세 갈래의 역할 분담이 실시간 체감을 결정합니다. **`overlay`(저빈도)** 는 도메인 폴링 산물이고, **`live`(고빈도)** 는 SSE 프레임을 200ms로 묶은 스냅샷(`byCode`/`selected`/`book`/`tape`/`ticks`)입니다. 가격이 걸린 화면 — 상단바 현재가·사이드바 행·호가 사다리·체결 테이프·차트 마지막 봉 — 은 전부 `live`를 먼저 읽고 `overlay`는 폴백입니다. 스트림이 죽으면 훅이 0.5초 간격으로 `quoteStreamAlive`/`bookStreamAlive`를 내려 폴 값이 다시 이기게 합니다(판정 근거는 "마지막으로 프레임을 **적용**한 시각"이고 `onopen`이 아닙니다). **호가 연결 배지(`WS 실시간 / REST 폴백 / 샘플`)만은 근거가 다릅니다** — 데이터 신선도가 아니라 **파이프 생존**(`bookPipeAlive`, 게이트웨이 `event: hb` 5초 하트비트 기준 12초)을 봅니다. 호가 도착 간격을 쓰면 마감 후 조용한 종목이 8~9초 침묵할 때마다 배지가 깜빡이기 때문입니다(2026-08-19 079550 실측, 그때 피드는 23/23 정상). 배지가 꺼져 있는 동안에만 `/api/markets/realtime/status`를 물어 "피드 결손"과 "이 브라우저 스트림만 끊김"을 사유로 갈라 적습니다. 사다리 선택·폴 게이트는 종전대로 데이터 신선도(2초)를 씁니다. 폴링은 안전망으로 남아 stale-gate로 강등됩니다. 시세 스트림이 신선하면 마지막 성공 폴로부터 15초까지 쉬고, 호가 스트림이 신선하면 REST 호가 조회를 완전히 건너뜁니다. 스트림이 각각 3초/2초 이상 굶으면 다음 도메인 tick에서 REST가 즉시 다시 동작합니다(호출량 규칙 7).
- 차트 라이브 봉 판정은 `live/chart-bar.ts`의 순수 함수 `planLiveBar`(어느 봉이 진행 중인가)와 `liveSampleGate`(그 표본을 축 기준으로 어디까지 쓸 수 있는가)가 단독으로 소유합니다(캔버스 갱신과 헤더 시/고/저/종 readout이 같은 함수를 씁니다). 규칙은 "진행 중인 봉에만 덧칠"이며 근거 1순위는 서버 표식 `unsettled`/`finality=forming`입니다. 분봉 `finality=final`은 같은 버킷의 늦은 틱으로도 바꾸지 않고, 구버전 응답에 finality가 없을 때만 서버 마지막 봉의 위상 산술을 호환 사용합니다. 다음 버킷의 권위 행이 없으면 클라이언트가 첫 틱으로 새 봉을 만들지 않고 대기합니다.
- 5Hz 스냅샷이 화면 전체를 흔들지 않도록 `DeskWatchlistSidebar`/`DeskOrderBook`/`DeskTape`/`DeskChartPanel`/`DeskOrderActivityPanel`은 `memo` 경계로 감싸고, 차트는 틱을 **prop이 아니라 버스 구독**(`live.ticks`, identity 고정)으로 받아 `series.update()`만 호출합니다(리렌더 0회) — 「UI 는 매끄럽게 작동해야 한다」 규칙(PROJECT_RULES.md)을 훅 분할이 아니라 리렌더 격리로 지킵니다.
- 데스크 재무 도메인의 소스는 KIS가 아니라 **context-service financials 패널**(국장=DART `fnlttSinglAcntAll` 연결, 미장=us_finance)입니다 — `live/financials.ts` 공용 매퍼 1개를 kr/us가 공유하며, 소스에 없는 제표/주기는 지어내지 않고 "소스 미제공"으로 표시합니다.
- 데스크 **뉴스·커뮤니티·종목정보 도메인의 소스도 KIS가 아니라 context-service 패널**입니다. `live/context-panel.ts`가 여섯 패널(company-overview·financials·official·reports·headlines·community)의 유일한 관문으로, 응답 읽기(`meta.*_entries` 우선 → 최상위 미러 폴백), 프라미스 공유 캐시, HTTP/1.1 커넥션 고갈을 막는 FIFO 동시 2건 상한, 시각 파싱(접미사 없으면 KST·표시도 KST 고정), HTML 엔티티 디코딩을 함께 소유합니다. 그 위에서 `live/headlines.ts`(뉴스), `live/community.ts`(커뮤니티), `live/stock-info.ts`(기업개요·공시·리포트·재무요약)가 각각 데스크 타입으로 매핑합니다. 커뮤니티 소스 구분은 백엔드가 `community_entries[].source`를 싣지 않으므로 **링크 도메인과 고정 `## ` 헤딩**으로 가릅니다 — 국장은 토스/네이버/씽크풀 3열, 미장은 StockTwits/Reddit 2소스 × 2열입니다. 원문 permalink가 없는 소스(미장 StockTwits·Reddit, 씽크풀 리포트 브리핑)는 링크를 지어내지 않고 "목록 페이지"로 표시하며 사유를 열 머리에 남깁니다.
- 데스크 세션 탭(정규장 J/NXT/통합 UN)은 시세·호가·분봉·기간봉의 market 파라미터로 그대로 전달됩니다. 어떤 empty/error에서도 UN→NX→J 또는 NX→J 폴백을 하지 않고 선택 축의 빈 상태와 사유를 그대로 표시합니다.
- 미장 데스크 세션 탭(주간거래/프리마켓/정규장/애프터)은 **거래소가 아니라 ET 시각 창**이라 국장과 배선이 다릅니다. 시간표는 `components/markets/shared/us-session.ts` 한 곳이고(게이트웨이 `ussession`·코어엔진 `us_session.rs`·피드 `sessions_us.go` 와 `contracts/us-session-contract.json` 계약본으로 묶여 테스트가 강제), `live/us.ts` 는 세션을 **서버 파라미터로 넘기지 않고** 전량 응답을 클라이언트에서 시각 창으로 자릅니다 — 세션을 넘기면 게이트웨이 캐시가 탭마다 갈려 탭 전환이 1홉 재조회가 되기 때문입니다(규칙 7·13). 봉 라벨 규약 변환(LS 원문 = 구간 끝 → 구간 시작)은 **코어엔진 한 곳**에서만 하고 응답 `bar_labeling` 이 결과를 선언합니다. 프론트 디코더(`lib/api/overseas-market.ts`)는 그 선언을 읽을 뿐 자체 보정을 하지 않으며, 구 서버(`"unknown"`)일 때만 호환 분기가 돌고 그 사실이 화면 사유로 나갑니다. 세션 축은 `overlay.candleAxis`(분봉=활성 세션, 일봉 이상=`null`)와 틱 프레임의 `session_code` 로 표현되고, 두 축이 다르면 `live/chart-bar.ts liveSampleGate` 가 라이브 표본을 **통째로 버립니다** — 계열이 이미 시각 창으로 잘려 있어 다른 세션 틱이 그 위에 봉을 열면 세션 혼입(규칙 12)이 되기 때문입니다(국장 거래소 축은 계열이 하루 전체를 덮으므로 종전대로 거래량만 막습니다). D의 `candleAxis:null`은 세션 공통 공식 배열이라는 뜻이고, 별도 `candleAuthority`가 16:00 ET provisional·20:00 ET final과 seed/settlement 근거를 표시합니다. 미장 호가는 책이 한 벌뿐이라 세션 분리가 없고, 라벨은 선택 탭이 아니라 **스냅샷의 현지 시각으로 판정한 그 책의 세션**으로 적습니다.
- 게이트웨이 `/api/trading-agents/*`는 tradingagents-web이 `WEB_BASE_PATH=/agents`로 마운트되므로 `TRADINGAGENTS_WEB_URL`에 `/agents` 접두사가 **반드시** 포함돼야 합니다(.env·compose·main.go 기본값 모두 반영 — 누락 시 전부 404).
- 알려진 게이트웨이 한계: `investor-aggregate-desk`는 KOSDAQ scope를 KOSPI로 접고(정규화), 0441 기관 7분류 절대치는 미제공(기관계 순수량만) — 프리뷰는 이를 뱃지로 노출합니다.

**국장 해외 와이어(2026-07-29).** 국장 헤드라인이 Naver 하나뿐이라 국내 매체와 영문 와이어의 논조 차이가 사라져 있었습니다(실측: 국내 "사상 최대 실적" vs 로이터 "misses forecasts").

- 어댑터 `service/providers/adapters/kr_global_news.py`(yfinance `.news`). 기사 파싱은 시장 중립이라 `common_yfinance.py`가 US/KR 공용으로 들고 있습니다.
- **국내 매체 블록과 병합하지 않습니다** — 두 소스의 논조 차이 자체가 신호라 합치면 대비가 사라집니다. 배선: 태스크 `global_wire_news`(news 그룹) → `analyst_blocks.news.global_wire_news_block`(뉴스 분석가 전용 섹션 + rule 12) 및 `analyst_blocks.sentiment.global_wire_news_block`(심리 분석가의 "Yahoo Finance ticker news" 자리). 수집량은 스코프 프로파일 `global_wire_limit`(번들 10 / 패널 12) — 야후가 관련도순 정렬이 아니라 앞자리를 일반 시황 랩업이 차지합니다.

- `llm_clients/`: provider별 분기 대신 레지스트리 기반입니다. 자체 API를 쓰는 native client(`anthropic_client.py`, `google_client.py`, `azure_client.py`, 신규 `bedrock_client.py` — `langchain-aws` 지연 import optional extra)만 `factory.py`에서 분기하고, 나머지 OpenAI-compatible 계열은 `openai_client.py`의 `OPENAI_COMPATIBLE_PROVIDERS`(`ProviderSpec`) 한 행씩으로 정의합니다. 현재 `openai`, `xai`, `deepseek`, `qwen`/`qwen-cn`, `glm`/`glm-cn`, `minimax`/`minimax-cn`, `openrouter`, `mistral`, `kimi`(Moonshot), `groq`, `nvidia`(NIM), `ollama`, `openai_compatible`(사용자 지정 엔드포인트)이 등록돼 있고, API 키 env는 `llm_clients/api_key_env.py`의 `PROVIDER_API_KEY_ENV`가 단일 출처입니다.
- `reporting.py`: `write_report_tree()`가 섹션별 markdown(`1_analysts/`~`5_portfolio/`)과 `complete_report.md`를 쓰는 공용 작성기로, `TradingAgentsGraph.save_reports()`가 호출합니다. CLI 최종 저장은 파일명 규칙과 `report_manifest.json`이 붙는 `cli/reporting.py`를 계속 씁니다.

파일 단위 책임과 "무엇을 고치려면 어디를 먼저 보는가"는 `docs/tradingagents/project-structure.md`를 기준으로 봅니다.

### 4.6 국민연금 지분공시 데스크 (DART 기반)

3002 국장 데스크 nav의 `투자자 집계` 우측 `국민연금`(`/markets/nps`) 탭은 DART 지분공시로 국민연금공단의 국내주식 보유·변동을 보여줍니다. 데이터는 `context-service`가 생성합니다.

- 어댑터 `service/providers/adapters/kr_nps.py`: `kr_official`의 OpenDART 프리미티브를 재사용해 지분공시(`pblntf_ty=D`) 중 신고자(`flr_nm`)가 `국민연금공단`인 건만 훑고(코르코드 없는 `list.json`은 3개월 제한이라 80일 청크로 union), corp별 `majorstock.json` 최신행으로 현재 지분율·이력을 확정합니다.
- **수치 출처는 2단입니다.** `majorstock.json`은 corp별 대량보유 보고를 전체 이력이 아니라 **최근 일부만** 주고 페이지네이션도 없어서, 다른 보고자가 자주 신고하는 종목은 국민연금 행이 응답 창 밖으로 밀려납니다(삼성전자는 삼성물산 101건에 밀려 국민연금 행 0건 → 종목 자체가 누락됐습니다). 1단이 국민연금 행을 못 준 corp만 `service/providers/adapters/kr_nps_report.py`가 접수번호로 **신고서 원문(`document.xml`)**을 받아 `ACODE`/`AUNIT` 속성에서 보유수·지분율을 직접 읽습니다. 원문의 XML 인코딩 선언은 믿을 수 없어(선언은 utf-8인데 실제 CP949) UTF-8 strict → CP949 순으로 디코드합니다. 홀딩 행의 `rate_source`가 `majorstock`/`document` 중 어느 경로였는지 밝힙니다.
- 오케스트레이션 `service/nps_store.py`: 보유주식수×게이트웨이 일봉 최신종가로 5%+ 유니버스 한정 근사 비중을 계산하며, 종가 조회는 `limit=1`로 최신 확정봉 한 건만 전달받습니다. `data_root/nps/`에 holdings/briefings/last-change/state/universe/**report-cache**를 영속합니다. 접수된 공시는 불변이라 원문 파싱 결과(`report-cache.json`)는 영구 캐시이며 첫 빌드만 무겁고 이후는 신규 신고분만 받습니다. 콜드 첫 요청은 백그라운드 빌드 + `building` placeholder 즉시 반환(게이트웨이 타임아웃 회피).
- 스케줄러 `service/nps_scheduler.py`: 매 영업일 KRX 마감 후·NXT 마감 후 각 1회(KST, env `NPS_KRX_BRIEF_KST`/`NPS_NXT_BRIEF_KST`) 당일 접수 변동 브리핑과 보유 스냅샷을 갱신합니다.
- API: context-service `/api/nps/{holdings,briefing,refresh}` → Gateway `/api/nps/*` → 프론트 `app/markets/nps/page.tsx`. 등락률은 LS 실시간 버스만 사용하고 stale/누락을 KIS batch로 보충하지 않습니다. DART는 5% 미만을 공시하지 않으므로 비중은 "5%+ 유니버스 한정 근사"로 UI에 명시합니다. 지분율은 종목마다 최신 신고일이 다르며 2년 이상 지난 신고는 행과 표 머리에 고지합니다.

## 5. 저장 경로

환경변수의 Compose 정본은 Git 제외 `.env`와 추적 `.env.example`의 150키 동일 순서입니다.
`apps/tradingagents/.env.example`(45키)와 backtester `.env.example`(4키)는 단독 실행용 명시
부분집합이며 `scripts/verify-env-contracts.py --check`가 네 파일의 키·순서, 코드 참조,
자격증명 placeholder와 운영값 예외를 판정합니다. `REDDIT_*` 3키는 외부 승인 게이트가
끝날 때까지 유일한 미참조 허용목록입니다.

경로 이름은 호스트 bind 데이터 디렉터리 `*_DATA_DIR`와 컨테이너 내부 루트
`*_DATA_ROOT`로 나눕니다. Compose가 내부 루트를 설정하므로 루트 env에는 `*_DATA_ROOT`를
두지 않습니다. 기능별 하위 경로인 `*_MOUNT_DIR`, `BACKTEST_*_DIR`, 단독 MCP의
`KIS_MCP_DATA_DIR`는 root alias가 아니므로 기계적으로 이름을 바꾸지 않습니다.

| 경로 | 역할 |
| --- | --- |
| `data/api-gateway/`, `data/core-engine/`, `data/strategy-builder/` | 서비스별 상태·감사·workspace. 앱 루트 간 쓰기 권한을 공유하지 않음 |
| `data/backtester/{templates,workspace,lean-cache,backtest-cache,mcp}/` | 백테스트 템플릿·Lean 작업·투영 cache·MCP 결과 |
| `data/candle-store/equity/{venue}/{period}/` | LS 국내/미국 일주월년·1분봉 파일 스토어. 결손 시 KIS 자동 폴백 없음 |
| `data/candle-store/equity/_us_progress-completions.*` | 미장 백필 완료 원장의 snapshot·backup·append journal |
| `data/candle-store/equity/_us_update.json` | 미장 hot/cold 일일 증분 durable cursor·예산·관측 상태 |
| `data/candle-store/investor-flow/{venue}/` | LS t1702 일별 투자자 순매수 파일 스토어 |
| `data/candle-store/index/{krx,us}/{timeframe}/{target}.csv` | Core writer·Lean reader가 공유하는 LS 기준 benchmark 정본; 독립 KIS 증적으로 확정한 미국 지수 오염 행만 수리 |
| `data/candle-store/derivatives/{kr,overseas}/{timeframe}/` | LS 국내·해외 파생 seed/등재 캔들 정본 |
| `data/candle-store/bonds/{bond_security,bond_yield_indicator}/{market}/{timeframe}/` | KIS 장내채권·Toss 금리지표 일봉 정본 |
| `data/candle-store/_quarantine/` | typed 거부 batch·provider non-market skip 원문·E-DQ 절단 원본과 owner/reason을 보존하는 비정본 격리 |
| `data/core-engine/candle-ingestion/` | E-CTL 요청·checkpoint·staging·오류 durable 원장 |
| `data/operations/e-dq-20260902-{repair,restore}.json` | E-DQ 절단·재조회 선택 복원의 집계와 표본 근거 |
| `data/shared/catalog/{kr/symbols.json,us/symbols.json}` | LS 국내 마스터와 미장 구독 매니페스트 |
| `data/core-engine/catalog/{nasdaq,kis-us}/` | Nasdaq Trader 및 KIS 공개 마스터 후보·parity 자료 |
| `data/shared/market-trends/`, `data/shared/strategies/` | Gateway/feed/core가 공유하는 추세·watchlist·전략. 종목별 추세는 날짜 JSON snapshot + `.points.ndjson` 증분 journal, `market-trends/investor-kis/`는 KIS 0403 분별 장중 기준선 |
| `data/diagnostics/operations/{candle-quality-*,ls-investor-u3-observation,ls-nqes-live-verification,nasdaq-ls-live-tick-verification}.json*` | read-only 품질 감사와 세션 한정 LS 운영 증거 |
| `data/operations/repair-ledger/nightly-candle-budget.json` | 과거 호출 예산을 보존한 불변 schema v1 감사자료 |
| `data/operations/repair-ledger/ls-request-ledger.jsonl` | LS REST grant/report append-only 원장 |
| `data/operations/repair-ledger/ls-order-dedupe-journal.jsonl` | 주문 5개 TR의 비소멸 dedupe 원장 |
| `ops/ls-egress-endpoints.json` | 사람이 승인한 LS hostname·두 목적지 IP·REST/WS capability·caller inventory와 hard max 8의 정본 |
| `data/operations/repair-ledger/ls-egress-firewall.state.json` | 현 host boot·policy/inventory fingerprint·DNS/source identity를 증명하는 coordinator readiness 근거 |
| `data/operations/repair-ledger/ls-repair-checkpoint.json` | F4→W2 야간 복구의 durable checkpoint |
| `data/candle-store/equity/nxt/_roster.json` | NXT 편입 이력 로스터 |
| `data/nxt-archiver/archive/` | NXT 원본·가공 CSV·최신 리컨사일 결과 |
| `data/nxt-archiver/calendar-{raw,proofs}/` | 내용 해시별 원응답·완료 page-walk manifest |
| `data/nxt-archiver/calendar-candidate.json` | Rust 시장 원장에 투영할 독립 NXT 날짜 증거 |
| `data/nxt-archiver/calendar-evidence.json`·`calendar-backfill.json` | 날짜별 규정 유효판·공휴일/공지 원문 참조·확정/미검증 날짜·경계 이력 |
| `data/shared/market-calendar/nxt-cutover.json` | 검증된 C·양 reader 리비전 gate |
| `data/shared/market-calendar/provider-{cache,raw,status}/` | Gateway의 KIS/LS 날짜 증거와 Finnhub ET 일일 명시 휴장 snapshot·content-addressed raw·refresh 상태. Finnhub 키와 원문은 조회 API에 노출하지 않음 |
| `data/shared/market-calendar/market-ledger.json` | Core 단일 최종 resolver의 축별 달력. N14-A `holiday_observation`과 writer revision을 포함하고 확정 증거 충돌은 기존 `unverified`로 고정 |
| `apps/open-trading-api/contracts/candle-slot-contract.json` | N2 소유 봉 창·경매 병합 선언, N1 경계 proof 참조 |
| `apps/open-trading-api/contracts/candle-slot-fixtures.json` | N2 공급자 라벨·부분봉·60분봉 관측, 요청/응답 해시·원장 호출 계수 |
| `apps/open-trading-api/contracts/fixtures/candle-slots/` | N2 LS 실물 요청·응답·관련 전송 원장 증거 |
| `core-engine-rust/src/candle_expectations/{mod,calendar,periods,tests}.rs` | N1 스냅샷·세션 슬롯/기간 키·Forming 사유 API·경계 고정 정규화·오프라인 회귀 |
| `core-engine-rust/src/candle_due.rs` | N2 기간 결과의 갱신 due/달력 대기 매핑·N1 상장 유효기간 해시·불변 캠페인 manifest |
| `data/candle-store/equity/update-campaigns/` | 국장/미장 갱신기 동결 작업 목록(내용 해시별 불변 파일) |
| `core-engine-rust/src/calendar_contract.rs`·`api-gateway-go/handlers/calendar_contract.go` | schema v1/v2 읽기·v2 쓰기, 경계 proof/창 검증·NXT readiness, N14-A holiday proof/writer revision 검증, 미확인 KRX/US 경계는 Unavailable |
| `core-engine-rust/src/data_integrity_ledger/calendar_resolver.rs`·`api-gateway-go/handlers/market_calendar_resolver.go` | 전체 증거 집합의 최종 판정·원장에 묶인 원본 재생·무효 증거 제거 후 canonical proof 재계산 |
| `contracts/fixtures/market-calendar/` | Finnhub 보존 원본·양 reader 공용 저장본 18종·N14-A 인수 행렬 |
| `api-gateway-go/handlers/market_calendar_kis_campaign.go` | CTCA0903R 10-send/1000-row/180초 상태기계. OAuth 준비 뒤 before-send hook에서 송신 예산 fsync; terminal 원응답 인수 전 gate OFF |
| `scripts/nxt_calendar.py` | raw 원자 보존·walk 재생·규정 투영·날짜별 rule_versions 승격·backfill manifest, Rust와 동일한 state→basis·NXT 원장 필드 집합 검증 |
| `scripts/krx_calendar.py` | KRX 제5조·연도별 공식 휴장일 raw/조회 manifest·제목 변경 경보, N1 원장 투영 입력 |
| `docs/open-trading-api/krx-calendar-evidence.md` | KRX 연간 휴장표와 Finnhub US 명시 휴장 원천·proof/coverage·보존 한계 |
| `scripts/nxt-calendar-cutover.py` | 구 후보의 누락 basis만 메모리 복원하고 raw·v2 원장·양 reader healthy를 검증한 뒤 C 원자 게시 |
| `data/archive/candle-store/`, `data/archive/postgres/` | 사전 cutover candle backup과 PostgreSQL dump; `cutover-failed-*`는 정본과 합치지 않는 실패 증거 |
| `data/tradingagents/` | TradingAgents report/cache/memory/runtime state와 `toss-exports/` |
| `data/context-service/` 또는 Postgres | context snapshot/cache fallback, bundle revision, market candle cache, instrument profile, position break-even |
| `CONTEXT_SERVICE_DATA_ROOT/raw/sec/company_tickers.json` · `raw/sec/companyfacts/CIK{10자리}.json` | SEC ticker→CIK 전체 맵(최소 5,000건 검증)과 CIK별 companyfacts 7일 원본 캐시 |
| `CONTEXT_SERVICE_DATA_ROOT/raw/finnhub/{endpoint_slug}/{request_hash}.json` | Finnhub 저빈도 응답의 endpoint·정규화 params별 1일/7일 원자 파일 캐시 |
| `CONTEXT_SERVICE_DATA_ROOT/snapshots/prediction-markets/{topic}/{YYYY-MM-DD}.json` | Kalshi·Polymarket dual-venue 일별 원본+파싱 결과와 `fomc_dissent_observation` 입장 관측 원자료의 DB 장애 시 불변 파일 폴백 |
| `.env` · `.env.example` · 앱별 `.env.example` | 로컬 비밀값(비추적)과 Compose/단독 실행 키 계약 |
| `docs/backlog.md` | 완료·폐기 상태를 포함해 살아 있는 후속과 외부 관측 게이트를 보존하는 Git 추적 단일 작업 원장 |

자세한 런타임 저장 구조는 `docs/open-trading-api/runtime-architecture-and-storage.md`와 `docs/tradingagents/docker-storage-and-env.md`를 기준으로 봅니다.

## 6. 유지보수 규칙

- 완료된 계획 문서는 운영 인덱스에서 제거하고, 필요한 이력은 `CHANGELOG.md`, 살아 있는 후속은 `docs/backlog.md`에 남깁니다.
- 리팩토링 작업 문서는 작업 중 Git 비추적 `docs/jobs/todo`에서 관리하고, 종결 시 결과·후속을 `CHANGELOG.md`와 `docs/backlog.md`에 반영한 뒤 원문을 `docs/archive/`의 tar.gz+basename SHA-256 사이드카로 묶습니다.
- 다른 세션의 작업지시서는 기준 해시를 현행 `HEAD`와 대조하고, 착수 전 열린 계획서에서 같은 코드 표면의 상반된 지시를 검사합니다.
- 서비스 구조나 디렉터리 책임이 바뀌면 이 문서와 관련 README를 함께 갱신합니다.
- 도커 테스트 목적으로 띄운 컨테이너는 테스트 후 종료하되, 사용자가 서비스 유지 실행을 요청한 경우에는 그대로 둡니다.

수동 주문 확인·거래소 API와 데이터 흐름은 [수동 주문 라우팅 계약](docs/open-trading-api/manual-order-routing.md)에 정리되어 있습니다. `DeskTradePanel`이 스냅샷과 확인 단계를 소유하고 `lib/order-confirmation.ts`가 서버 범위별 로컬 생략 기록을 관리합니다. `ls-market-feed/order_session.go`는 게이트웨이의 달력 기반 세션 projection을 Redis로 발행합니다.

- `scripts/measure-watch-bot-cycles.py`: 동일 mock fixture로 50/100/200 사이클·delta 수/바이트·CPU/할당량을 비교한다. 단위는 µs, 링은 재시작 시 비워진다. 잡 상세는 최신 완료 표본, 디스크는 다음 기존 최종 저장에 직전 완료 스칼라만 기록한다.

N17 캐시 절대기한: core `series_fetch/today_authority.rs`가 최초 취득 시각의 만료와 더 이른 재시도 시각을 보존하고, `store_routes`의 일봉·분봉 최종 응답에서 현재 권위를 재확인한다. Go 국장 전달과 프런트 today decoder는 명시적 만료 상태를 소비한다. `tools/n17-cache/run-rust-cache.py`는 실제 Rust→Go→프런트 golden 및 국소 R1 선택을 검사한다.
