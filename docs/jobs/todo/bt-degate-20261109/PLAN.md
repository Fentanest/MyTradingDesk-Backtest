# BT-DEGATE — 달력·완전성 사용 제한 제거 계획 r2

## 정본화 보정 (총괄 Claude, 2026-11-10 00:5x KST) — 정본·구현 허가

- 요청 모드 **plan-and-implement**. 계획 상태 **정본** — Astra r2 `f95303e7`(C2·C3 해소) + 공동 문안 머리글 `4bd11fd1` **승인**(`.team/reviews/RV-PLAN-DEGATE/REPORT-r3.md`, 남은 차단 0).
- 구현 허가: **W1 즉시**(Sol, 이 worktree; 고위험 원장/저장 → 안정화 직후 Sonnet 검수) → W2 → W3(+D 문서, semantics.md 공동 사본) → W4 → T 시험 정리 → I 통합·격리 인수·개인 환경 반영. 3단계 공통 모듈 통합은 별도 계획.
- 총괄 확정 의미는 `.team/decisions.md` 맨 끝 두 절이 정본.

### (이전 머리글, 2026-11-10 00:4x) Astra r2 잔여 차단 C1-r2 종결

- **공동 계약 `contracts/strategy/semantics.md` 개정**(두 저장소 사본 동일 바이트): **공동 문안 원본 = WTS 계획 `docs/jobs/todo/wts-degate-20261109/PLAN.md` §7.3 의 인용 블록과 시각표**(「원문 봉과 표시 추정값」「계산 시각과 거래일」「현재 forming 과 과거 평가」「완성봉·보호 커서」). 이 계획 §3.3 C1 시각표와 WTS §7.3 표는 같다. 아래는 그 문안이 백테스트에 적용되는 대체 의미다.
  - semantics.md 396행 「일봉 이상 주기도 봉 라벨이 아니라 주문 제출 시각의 거래일 … 제출 시각 = 그 봉 settled_at」 → **일일 매수 제한·리스크의 거래일은 봉 날짜 라벨을 시장 존으로 해석한 날짜**(C1 표). 예: 11/30 국장 일봉은 사용 가능 시각이 UTC 16:00(KST 12/01 01:00)이어도 거래일은 **11/30**. 재생 제출 시각은 C1 표의 사용 가능 시각.
  - 292~302행 「완성 = 달력 기반 기대 봉의 settled_at」「거래 없음 칸」「진입 커서 = 달력 기대 칸」 → 완성·가시성·커서는 C1 표와 **실제 수신 봉**으로 정의(WTS §7.3 「완성봉·보호 커서」 원문). 달력 기대 칸·NoTrade 「처리 봉 없음」 규정 삭제.
  - 47·134·194행 `HISTORICAL_FORMING_UNSUPPORTED`·「forming 명시 거부」·U33 「완성봉만」 → C2 규칙(저장된 하위 주기로 집계, 없으면 그 노드만 값 없음+안내, forming/closed 혼합 참조 허용)으로 대체. 관련 fixture·manifest 는 기존 생성 경로로 갱신.
  - **대상 구분**: 이 개정은 자료 사용·계산 시각의 의미만 바꾼다. WTS 실주문 경로의 휴장·거래 시간 안전 검사와 사건 순서·고점/래치·수량/손익 산식은 그대로다.
- **소유·동기화**: 공동 문안 반영 담당 = **백테스트 W3 소유자**(§9 D 문서 단위에 포함), 시점 = W3 와 동시. WTS 쪽은 WTS W1(Bar 시각)·W4(가시성/보호 커서)에서 같은 원문 반영. 상대 worktree 를 직접 고치지 않으며 두 통합 담당이 계약·fixture·manifest 의 동일 사본·SHA-256 을 각자 통합 단계(백테스트 I, WTS W12)에서 확인한다.
- 이 머리글이 본문 §7·§9 D 와 다르면 머리글이 우선한다. 본문은 그대로 보존한다.

---


- 작업 ID: `BT-DEGATE-PLAN`; 작성: Codx(Sol 배정, `sol-bt-degate-plan-r2`).
- 요청: `!계획!`. 요청 모드: **plan-and-implement**(사용자 결정의 전체 절차). **이번 세션의 허용 범위는 계획 r2 보완·보존 커밋뿐**이며 제품 구현 허가는 없음. 계획 상태: **r2 보완 / Astra 재검토·Claude 정본화 대기**. 정본화만으로 이 세션이 구현을 시작하지 않는다.
- 기준 소스: `72d62759c628a6ea90ec6b94698c521a8c7b9419`; 브랜치 `bt-degate-plan`; worktree `/home/better0101/projects/mytradingdesk/mytradingdesk-backtest-wt/bt-degate-plan`. 시작 시 staged/unstaged/일반 untracked 변경 없음.
- 승인 입력: `.team/briefs/BT-DEGATE-PLAN-sol.md` 전문, `.team/reviews/RULES-AUDIT-BT/REPORT.md` A~F 전문, `.team/decisions.md` 마지막 「2026-11-09 22:2x KST」 절. `.team`의 기준 절대 위치는 `/home/better0101/projects/mytradingdesk/.team/`이다. 11/10로 적힌 과거 결정·계획보다 **마지막 사용자 결정**을 우선한다.
- r2 승인 입력: `.team/briefs/BT-DEGATE-PLAN-r2-sol.md`의 총괄 확정 C1~C3, `.team/reviews/RV-PLAN-BT-DEGATE/REPORT.md` C1~C3. 보완 기준 초안은 `deeda5cebd41221d5d0f80a4900c5e89953f3364`이며 새 커밋으로 보존한다.
- 소유 산출물: 이 `PLAN.md`, `.sol-logs/BT-DEGATE-PLAN/REPORT-r2.md`. `.team`, `.env`, 제품 코드·시험·설정은 수정하지 않는다. 운영 데이터 열람·수집 재개·이관·서비스 변경·push는 이번 작업에 없다.

## 1. 완료 기준과 유지 범위

달력은 이 저장소에서 **휴장·시간 변경 표시와 진단**에만 사용한다. 증권사가 반환한 정상 봉은 달력·완전성·증명 부속 파일 유무와 무관하게 전부 저장·조회·집계·백테스트에 사용한다. 무거래 자리는 `-`로 표시하고, 표시 자리를 OHLCV나 전략 입력으로 만들지 않는다. 제거한 조건을 다른 이름의 잠금·설정·우회 경로로 되살리지 않는다. 새 안전 조건·추상화·설정 항목은 만들지 않는다.

| ID | 구현 인수 기준 |
|---|---|
| R1 | 달력 원장이 없는 빈 설치의 2025 KRX·US 입력이 수집→WAL/CSV·원장→주봉→Rust/LEAN 백테스트까지 진행한다. 달력 없는 정상 응답 봉이 삭제되거나 날짜가 거부되지 않는다. |
| R2 | 달력 unverified/closed/held/stale·범위 밖·부재와 증명 부속 파일 부재가 정상 봉을 잠그지 않는다. W/M/Y 공급자 응답, 형성 중 공급자 봉도 보존·사용한다. |
| R3 | E의 사용자 결정 없는 거부·보류·가림을 제거한다. 공급자 오류 행만 격리하고 정상 봉·다른 좌표는 계속한다. 입력 0개와 실제 공급자 실패를 성공으로 표시하지 않는다. |
| R4 | 빠진 1분이 있어도 N분봉은 받은 실제 봉으로 집계한다. 차트는 개장~첫 체결 전·중간 빈 분·세션 전체 무거래·무거래 일봉 자리를 `-`로 유지한다. 국장·미장 의미가 같다. |
| R5 | 기존 입력의 정상 OHLCV·타임스탬프·요청 세션·비용·체결 결과는 제거 조건에 걸리지 않았던 표본에서 동등하다. 바뀌어야 하는 부분은 기존 거부→실행과 무거래 표시, §3.3 C1의 계산 시각 확정이다. 달력 특별 종료 시각을 기존 비달력 세션 종료 규약으로 대체해 표본이 달라지면 해당 입력·종전/변경 시각·결과 차이를 R5 예외로 기록한다. |
| R6 | 수리를 막는 정적 경로·문자열·함수명 고정 시험은 1단계와 같이 삭제한다. F의 나머지 저품질 시험도 삭제/최소 행동 단언으로 정리하며 삭제 건수를 검증 성과로 세지 않는다. |
| R7 | §7 문안으로 현재 계약·배포 문서를 동시에 바꾸고 이전 외부 달력 계획의 거부 유지 지침을 명시적으로 폐기한다. |

짧은 유지 목록:

1. 10/17 거래량 0 봉은 **공급자 원문 가격 그대로 수용**한다. 그 경우 OHLC 범위 검사만 면제하고 양수·유한 가격/유한·음수 아닌 거래량은 유지한다. 전부 0 가격·파싱 불량·NaN은 정상 봉으로 만들지 않는다.
2. 11/02 공급자 오류 행 격리·원문 보존·제외/취소 이력·미처리 빈칸 경고 후 진행은 유지한다. 불량행 메타·raw 해시·세대 확인 실패로 정상 봉 전체를 거부하는 확장은 제거한다.
3. KRX 일봉 가격은 정규장 15:30, 거래량은 한투 `acml_vol` 하루 전체라는 10/22 **값 정의**, KIS 원천·라벨 규약, KRX 20:10·지수 16:10·NXT 20:30 정산/정정 수신 시각은 유지한다. 다음 거래일 달력·finality 증명 유무로 받은 봉을 가리는 제한은 제거한다.
4. 명시 시간대(분봉=절대 epoch, 기간봉=UTC 자정 날짜 라벨), 선택 시장·세션·가격 기준·공급자 의미와 비용 테이블을 유지한다. 저장하지 않은 값을 추정하거나 다른 세션/공급자에서 채우지 않는다.
5. 백테스트 저장소의 실주문 경로 0·직접 API 허용 서비스 경계, 기존 운영자 쓰기 인증·LS 내부 서명·브로커 호출 한도는 유지한다. 사용자 조회를 막는 중복 차트 예산·주말 전용 창은 제거한다.
6. 기존 단일 writer·WAL 원자적 기록/복구·운영자 승인/취소 보존은 유지한다. 출처 필드·기존 proof 파일은 진단/구 자료 호환용으로 보존하되 **새 정상 봉 사용의 전제**가 아니다. 수집 일시정지는 사용자가 멈춘 자동 수집에만 적용하고 명시 단건 조회·재확인·백테스트로 확대하지 않는다.

## 2. 입력 조사와 직접 대조의 차이

A42·B11 위반(+판단 필요1·허용1)·C13 위반(+판단 필요1)·E29 조건군 중 결정 없음25·F 고유485는 **Gemini 조사 보고서의 수치**다. 이번에 시험을 실행해 재집계한 수치가 아니다. 아래 A/B/E ID는 각 섹션 사실표 행의 순서다. D의 약34/14/32파일 추정은 작업량·완료 모수가 아니다. 구현자는 실제 변경·삭제·잔존을 행별로 닫는다.

| 기준 소스에서 직접 대조한 원문 | 계획에 반영할 사실 |
|---|---|
| `core-engine-rust/src/historical_reader.rs` `HistoricalAuthorityProof::capture` | `market_ledger: FileGeneration::required(...)?`가 정상 CSV 읽기의 필수 전제다. 이 의존을 제거한다. |
| `core-engine-rust/src/data_integrity_ledger.rs` `project_wal_summary_with_calendar` | `authority.proof(...)?`, `observed.attributed`, 마지막 empty `calendar_proof_id` 검사도 있다. 달력 호출 한 줄만 제거하면 해결되지 않는다. |
| `core-engine-rust/src/series_ledger_store/writer.rs` 약261행 | 보고서의 “빈 calendar_proof_id 검사” 인용과 실제 위치가 다르다. 현재 이 위치는 투영용 `cached_market_calendar` 필수 로드다. 실제 빈 proof 거절은 `data_integrity_ledger.rs` 약3459·5080행, `candle_ingestion.rs` 약1305행에도 있다. writer/직접 소비자를 함께 바꾼다. |
| `core-engine-rust/src/minute_backing.rs` `aggregate_proven_minutes` | 기존 `aggregate_minutes` 산식이 이미 있다. 달력 기대 슬롯·완전 집합 거부를 없애고 그 산식을 재사용하면 된다. |
| `backtester/lean_backend/equity_data.py` `minute_labels`, `project_minutes` | 달력 proof 검사와 분 라벨 집합 동등성 검사, `datetime.now` 완료 조건이 실제로 얽혀 있다. 받은 행의 집계·시장별 라벨 변환만 남긴다. |
| `core-engine-rust/src/backtester/data_loader.rs` `prepare_bar_settlements` | 일일 매수 제한·미장 리스크 시계가 같은 달력 확정 정산 맵을 소비한다. 봉 사용 허용과 계산 시각 정의를 분리해야 하며 리스크 기능 자체를 꺼서 통과시키면 안 된다. |
| `core-engine-rust/src/backtest_api.rs` 약342~370행 | 세션 계약 로드/선택 토큰 검증과 `CLOSED` 토큰 거부다. “현재 실제 장이 CLOSED이면 거부”라고 단정하지 않는다. 요청 문맥의 유효성 검사와 과거 실행 잠금을 구분한다. |
| 같은 파일 약1115행 | `HISTORICAL_FORMING_UNSUPPORTED`는 저장된 최종 봉으로 과거 봉 내부 값을 재현할 수 없다는 설명을 갖는다. 가상 봉을 생성하거나 closed로 몰래 바꾸지 않는다(§10 M3). |
| `core-engine-rust/src/session_display_candle.rs` | `SessionDisplayCandle` 표시 객체는 있으나 보고서 B13의 `DisplaySlot::NoTradeDash`는 없다. 제품 소스 전체 검색에서도 `DisplaySlot/NoTradeDash/no_trade_dash`를 찾지 못했다. “기존 타입 연결만 하면 끝”이라고 쓰지 않는다. |
| `backtester/frontend/src/components/backtest/EquityChart.tsx` | Recharts의 전략 자산/수익률 곡선이다. 보고서의 `components/markets/EquityChart.tsx` 경로는 없다. 봉 슬롯을 수익률 곡선에 삽입하지 않는다. 실제 봉 차트 화면 소비자는 WTS 쪽 작업과 연결해 확인한다(§10 M1). |
| `core-engine-rust/src/us_chart_lane.rs`, `docs/uc2-chart-observation-contract.md` | 코드 burst 기본값은4, 문서에는2다. 수치 튜닝 대신 이 중복 차트 제한 계층을 제거하므로 옛 기본값을 새 설정으로 승계하지 않는다. |
| `scripts/sync-frontend-shared.mjs`, 프런트 `package.json` | `cpSync`가 시험까지 복제하고 프런트 test가 generated 시험 glob을 직접 실행한다. 복제 제외와 명령 변경을 같이 해야 0건/없는 glob 실행을 막을 수 있다. |

위 코드 경로의 `core-engine-rust`, `backtester`, `api-gateway-go`, `frontend-shared`, `contracts`, `ls-coordinator`는 모두 `apps/open-trading-api/` 아래다. 운영 `data/**`, `.env`, 자격증명은 읽지 않았다. 실행 결과가 아닌 소스 대조다.

## 3. 1단계 — 달력·완전성·근거 없는 잠금 제거

하나의 기능 묶음으로 writer→원장/reader→수집→백테스트/조회→직접 소비자·계약을 끝까지 제거한다. 큰 묶음이므로 중간 고정 후보 검수는 §9 순서를 따른다. 파일별 통과를 연결 흐름 통과로 바꾸지 않는다.

### 3.1 A42 처분표

`삭제`는 그 거부/필수 호출/행 필터를 없앤다는 뜻이다. 달력 모듈 전체나 정상 데이터 삭제가 아니다. `조건 완화`는 기존 필드/계산을 그대로 두되 정상 봉 사용의 전제에서 빼는 것이고 새로운 허용모드·플래그는 만들지 않는다. `표시 전환`은 기존 달력 진단이 성공/실패를 잠그지 않게 하는 것이다.

| A | 조사 좌표(기준 REPORT) | 분류 | 대체 동작 |
|---|---|---|---|
| A01 | `docs/project-contracts.md:86` | 표시 전환 | §7.1 값 정의와 정산 시각은 유지, 달력/확정 전 저장·사용 금지 문구 폐기 |
| A02 | `docs/project-contracts.md:197` | 표시 전환 | §7.1 CALIMP 마지막 문단을 표시·진단 전용으로 교체 |
| A03 | `README.md:96` | 표시 전환 | §7.3 빈 설치 안내: 달력 준비 없이 정상 봉 사용 |
| A04 | `docs/public-deploy.md:42` | 표시 전환 | §7.3 공개 배포 안내: 미확인 일정은 진단만 |
| A05 | `contracts/official-calendar-v1.md:73-78,234-235` | 표시 전환 | §7.4 달력 증거 형식과 봉 admission 분리 |
| A06 | `docs/jobs/todo/bt-calendar-external-20261110/PLAN.md:8,34,179,197,202,216,244` | 표시 전환 | §7.4 맨 위 폐기 선언 및 A4/검사·인수의 거부 기대 교체 |
| A07 | `core-engine-rust/src/data_integrity_ledger.rs:3243-3251` | 삭제 | WAL 투영의 cached_market_calendar 필수 의존 제거 |
| A08 | `core-engine-rust/src/data_integrity_ledger.rs:2876-2950` | 삭제 | calendar_proof_for 실패로 정상 봉 거부하는 호출 제거 |
| A09 | `core-engine-rust/src/data_integrity_ledger.rs:3406-3462` | 조건 완화 | 수신/저장 처리 결과로 상태 투영; 달력/attributed proof를 Complete 전제로 쓰지 않음 |
| A10 | `core-engine-rust/src/data_integrity_ledger/domestic_periods.rs:59-83` | 표시 전환 | domestic_period calendar verdict는 진단, 원장 투영 실패로 전파하지 않음 |
| A11 | `core-engine-rust/src/candle_wal.rs:3123,3307` | 삭제 | 커밋/redo의 달력 필수 로드 제거; 정상 WAL 복구 수행 |
| A12 | `core-engine-rust/src/series_ledger_store/writer.rs:261` | 조건 완화 | 물리 writer의 투영 달력 필수 제거; 빈 calendar_proof_id 전체 거절 소비자도 제거(§2 보정) |
| A13 | `core-engine-rust/src/ingestion_coordinates.rs:733-775` | 삭제 | calendar_proof_unlinked로 정상 저장분 커버리지 불인정하는 조건 제거 |
| A14 | `core-engine-rust/src/ingestion_coordinates.rs:1074-1084` | 표시 전환 | expected_dates_unavailable는 기대치 진단; 작업 진행/종료를 막지 않음 |
| A15 | `core-engine-rust/src/candle_expectations/calendar.rs:89-106,188-245` | 표시 전환 | calendar Unverified 결과는 일정 진단만; 하위 저장/집계/실행 필수 입력 제거 |
| A16 | `core-engine-rust/src/candle_expectations/mod.rs:240-257` | 표시 전환 | expected_slots 미확인은 진단; 받은 봉 처리/표시 격자를 중단하지 않음 |
| A17 | `core-engine-rust/src/candle_expectations/periods.rs:128-225` | 표시 전환 | expected_periods 미확인/닫힘은 진단; 공급자 기간봉은 전부 사용 |
| A18 | `core-engine-rust/src/candle_due.rs:33-69,80-125` | 삭제 | Decision의 BoundaryWaitCalendar/달력 NotExpected로 수집 보류하는 배선 제거 |
| A19 | `core-engine-rust/src/candle_store/period_completion.rs:175-204` | 삭제 | 국장 retain/retain_rebase의 calendar allowed 필터 제거; 정상 W/M/Y 전량 보존 |
| A20 | `core-engine-rust/src/us_candle_store/period_completion.rs:348,377,406-439` | 삭제 | 미장 retain/retain_rebase/filter_closed의 calendar allowed 필터 제거 |
| A21 | `core-engine-rust/src/candle_store/kis_pages.rs:575-583,1164-1190` | 삭제 | KIS 페이지 boundary_wait_calendar 중단 제거; 원문 종료/커서로 순회 |
| A22 | `core-engine-rust/src/candle_store/kis_reimport/ls_pages.rs:132-140` | 삭제 | 미장 reimport calendar-verified closed day 선결조건 제거 |
| A23 | `core-engine-rust/src/candle_store.rs:1682-1701,4849-4895` | 삭제 | 국장 정기/백필 calendar_wait_stalled·RemainingDatesUnverified 중단 제거 |
| A24 | `core-engine-rust/src/us_candle_store.rs:4770-4779` | 삭제 | 미장 백필/수집 BoundaryWaitCalendar 보류 제거 |
| A25 | `core-engine-rust/src/us_candle_update.rs:1300,1584` | 삭제 | 미장 update 캠페인 calendar_wait_stalled 정지 제거 |
| A26 | `core-engine-rust/src/candle_ingestion.rs:2756-2778,3888-3940` | 삭제 | 등록400/지수 is_calendar_unverified 보류 제거; 요청 날짜 사용 |
| A27 | `core-engine-rust/src/candle_ingestion_fetch.rs:905-929` | 조건 완화 | 지수/채권 fetch의 달력상 완료 전제 제거; 정상 응답 저장 결과로 진행 |
| A28 | `core-engine-rust/src/historical_reader.rs:173-208` | 삭제 | HistoricalAuthorityProof의 market-ledger 필수 stat 제거 |
| A29 | `core-engine-rust/src/index_year.rs:130-131` | 삭제 | Rust 년봉의 달력 capture 필수 제거; 기존 소비용 월→년 집계 사용 |
| A30 | `backtester/lean_backend/index_year.py:72-73` | 삭제 | LEAN 년봉의 market-ledger 필수 제거; 같은 월봉 산식 |
| A31 | `core-engine-rust/src/backtester/data_loader.rs:335-349` | 삭제 | Rust N분봉 달력 SlotOutcome 실패 전파 제거 |
| A32 | `core-engine-rust/src/backtester/data_loader.rs:412-426` | 삭제 | known closed 날짜에 정상 공급자 행이 있다는 이유로 실행 거부 금지 |
| A33 | `core-engine-rust/src/backtester/data_loader.rs:1268-1314` | 조건 완화 | 달력 completion 미확인 거부 제거; §3.3 C1 시각 표로 리스크 계산(M2) |
| A34 | `core-engine-rust/src/backtester/series_loader.rs:495-520` | 조건 완화 | domestic_period 달력 가시성 실패 차단 제거; §3.3 C1 시각 표 적용(M2) |
| A35 | `core-engine-rust/src/candle_wal/krx_finality.rs:97-117,152-223` | 표시 전환 | KRX 다음 거래일 달력/finality는 진단, 백테스트 잠금 제거 |
| A36 | `backtester/lean_backend/historical_store.py:214-245` | 삭제 | LEAN domestic visibility/minute calendar 조회를 로딩 필수 전제에서 제거 |
| A37 | `backtester/lean_backend/historical_store.py:445-455,493-530` | 삭제 | LEAN CandleStoreFinalityError/confirmed end-date 필터로 봉 거부하는 조건 제거 |
| A38 | `backtester/lean_backend/equity_data.py:16-25` | 삭제 | LEAN minute_labels의 confirmed/rule_projected proof 필수 제거; 기존 세션 입력 사용 |
| A39 | `backtester/lean_backend/auxiliary.py:15-35` | 조건 완화 | LEAN auxiliary의 달력 가시성 실패가 전체 실행을 막지 않음; §3.3 C1 시각 표 적용(M2) |
| A40 | `core-engine-rust/src/series_fetch.rs:1609-1628,1820-1835` | 삭제 | series_fetch/freshness slot_grid_unavailable 오류 전파 제거 |
| A41 | `core-engine-rust/src/store_routes.rs:866-883` | 삭제 | 국장 차트/today/intraday의 달력 unavailable로 받은 봉·레그를 가리는 조건 제거 |
| A42 | `api-gateway-go/handlers/market_calendar_query.go:30-50` | 표시 전환 | 원장 없는 달력 GET을 미확인 진단으로 응답; 달력 소비 실패가 봉 API/LEAN을 막지 않음 |

### 3.2 달력이 없을 때의 단일 동작

- 수집은 요청한 날짜·주기·시장에 대해 기존 KIS/LS 허용 서비스 경로로 요청한다. 응답의 정상 행은 전부 저장한다. 공급자 종료/페이지 커서는 원문대로 진행하고 달력 마감·날짜 기대치 때문에 페이지를 잘라내거나 주말까지 큐에 두지 않는다.
- WAL 커밋/redo와 원장 투영은 수신 행·실제 저장 결과로 수행한다. `calendar_proof_id`는 현행 문자열 필드를 유지하고 없으면 빈 값으로 둘 수 있다. 새 가짜 proof/sentinel·calendar-less 모드·schema 판본은 만들지 않는다. 모든 writer/reader/codec에서 “빈 값이면 거부”를 제거한다. 기존 nonempty 값과 구 원장은 읽고 보존한다. 출처 미기록을 달력 proof나 성공 증거로 위장하지 않는다.
- `Complete`는 실제 작업/저장 처리가 끝났다는 의미이며 전체 시장 이력 완전성을 뜻하지 않는다. 달력 기대 일수는 있으면 진단만 하고 없으면 미확인으로 표시한다. 미확인 기대치를 0으로 바꾸거나 저장 행을 모두 `Retry`로 만들어 다시 잠그지 않는다.
- 주·월·년의 직접 공급자 봉은 그대로 보존·사용한다. 이 작업은 일반 주식 D→W/M/Y 저장 합성을 새로 허용하지 않는다. 기존 지수 월→년 **소비용** 집계는 받은 월봉의 첫 O·최대 H·최소 L·마지막 C·V합으로 계산하며 달력/12개월/닫힌 연도/월별 proof 조건은 없앤다. 공급자 주봉 인수와 지수 소비용 집계는 별개다.
- Rust/LEAN 공통으로 저장 파일의 실제 행을 읽는다. 현재 장 상태·원장·row-proofs·next-trading-day finality가 없다고 거부하지 않는다. 리스크/보조계열 시각은 §3.3 C1 표의 명시한 시장 존·기존 비달력 세션 종료·봉 라벨 규약으로 계산하며 달력 confirmed 여부를 어디에도 쓰지 않는다. 수치/라벨 정의는 §1 유지 목록과 §7을 따른다.
- 달력 GET/갱신 실패는 달력 화면/진단의 미확인으로 남기고 정상 봉 응답에 전파하지 않는다. 오늘/과거가 known closed로 표시돼도 증권사 응답 봉을 지우지 않는다. 달력 내용 검증과 이전 달력 파일 보존은 달력 자체의 진단 경로에만 남는다.

### 3.3 C1~C3 총괄 확정안 — 계산·평가·복귀

#### C1 계산 시각 표

저장된 공급자 날짜 라벨과 계산상 사용 가능 시각을 구분한다. 아래 시각은 공식 확정/finality 증명이 아니며 가짜 확정 시각·새 달력 자격 검사·대기 플래그를 만들지 않는다. 달력 confirmed 여부는 어디에도 쓰지 않는다.

| 입력/소비자 | 라벨·버킷 해석 | 사용 가능 시각·판정 |
|---|---|---|
| 분봉 | 분봉은 절대 epoch; 기존 공급자 시작/종료 라벨 변환을 유지 | 봉의 절대 epoch 종료 시각에 사용 가능 |
| 일봉 | UTC 자정 값은 거래일의 날짜 라벨이며 실제 현지 자정으로 바꾸지 않음 | 그 거래일의 **기존 비달력 세션 종료 규약**: 현행 fallback 국장 UTC 날짜+16h, 미장 ET 16:00. 달력 특별 종료 시각은 사용하지 않음 |
| 주·월·년 공급자 봉 | 기존 라벨로 구한 기간의 마지막 날짜 라벨; `bucket_end`는 「그 기간의 마지막 날짜 라벨의 세션 종료」로 해석 | **기간 마지막 날의 일봉 사용 시각**에 사용 가능. 다음 기간 시작까지 미루는 `visible_at` 이동 제거 |
| 현재 진행 중 기간봉 | 요청 `as_of`가 위 기간 종료 전인 버킷 | closed 값으로 쓰지 않고 forming 값으로만 노출. 과거 시점 평가 자료 선택은 C2 적용 |
| 리스크·일일 매수 제한의 거래일 | 봉 날짜 라벨을 해당 시장 존으로 해석한 날짜 | 분봉은 절대 epoch의 시장 존 날짜, 일봉 계열은 그 시장의 날짜 라벨을 사용. UTC 자정 날짜 표현을 ET 절대 시각으로 변환해 전날로 밀지 않음. 시계형 리스크는 위 사용 가능 시각으로 계산 |

특별 종료 시각을 비달력 규약으로 바꿔 종전 통과 표본과 차이가 나면 R5 예외로 입력·두 시각·판정/결과 차이를 기록한다. 리스크·일일 매수 제한이나 비용·체결 정책을 끄지 않는다.

재사용/변경 함수와 직접 소비자(W3):

- Rust `backtester/series_loader.rs::shift_visibility`(기준190~223행)의 시장 존/일봉 fallback 계산은 재사용하되 W/M/Y의 무이동·다음 기간 이동을 위 표로 대체한다. 분봉의 기존 라벨 정규화로 절대 종료 시각을 사용한다. Rust `index_year.rs::visible_at`도 같은 규약으로 바꾼다.
- Rust `backtester/data_loader.rs::period_visibility`(353~425행)의 달력 Closed 필터·기존 다음 날 `bucket_end` fallback 대신 위 시각과 closed/forming 구분을 적용한다. `prepare_bar_settlements`/`calendar_bar_settlements`(1245~1314행)의 달력 proven 로드·확정 맵 요구를 위 비달력 규약으로 대체한다. `backtester/engine.rs:71~82`의 달력 정산 맵 존재 요구를 제거하고, 직접 소비하는 리스크·일일 매수 계산은 같은 시각/날짜를 받는다.
- LEAN `auxiliary.py::availability`/`visible_rows`, `index_year.py::visible_at`과 `historical_store.py`의 domestic period 시각 소비자를 같은 표로 바꾼다. 국장 proven visibility 필수·미장 다음 기간 시작 이동을 제거한다. Rust/LEAN의 기대 시각은 동일하다.

**C1 최소 검사 1건(추가 예정)**: 미장 2026-11 월봉 한 개의 종가를 120으로 고정한다. 마지막 날짜 11/30 ET 16:00 직전(15:59:59)에는 해당 월봉의 closed 값이 없고, ET 16:00(UTC 21:00)부터 closed 종가120이다. 두 엔진이 같은 값을 내야 한다. 같은 시각의 거래일은 11/30, 일일 매수 한도1·그날 기매수1건이면 추가 매수 불가이며 시계형 리스크 판정도 ET 16:00을 받는다. 진행 중 값의 노출은 C2로만 평가하고 최종 월봉120을 앞당겨 쓰지 않는다. 전 시장×주기 행렬은 만들지 않는다.

#### C2 forming 참조와 실제 자료 경로

「받은 공급자 잠정 봉을 실행에 사용」과 「과거 각 시점의 forming 값 재생」을 분리한다. 받은 잠정 봉은 저장·조회·사용하되 C1의 시각/참조 의미를 따른다. 과거 평가에서는 **그 시점까지 저장된 하위 주기 행이 있으면 그것으로 집계한 forming 값**을 사용한다. 같은 시장·선택 세션·해당 버킷에서 평가 시각까지 사용 가능한 실제 행만 기존 OHLCV 산식으로 집계한다. 이후 행이나 저장된 미래 최종 일봉은 포함하지 않는다. 하위 주기 행이 없으면 해당 노드를 **값 없음(None/NaN)** 으로 평가하고 결과에 **「forming 자료 없음 N회」**를 안내한다. N은 해당 자료 부재로 노드가 값 없이 평가된 횟수다. 실행 전체를 거부하거나 이전 closed 값·미래 최종값으로 대체하지 않는다.

- `backtest_api.rs:1101~1119`의 `HISTORICAL_FORMING_UNSUPPORTED` 일괄 거부를 제거한다. `graph_runtime/model.rs::collect_series_visibility`(430~478행)의 혼합 참조 오류도 제거하고 같은 계열의 forming/closed 참조를 함께 허용한다.
- `backtester/series_loader.rs`(294~323행)의 실제 저장 행 로딩 경로에서 해당 시점의 하위 주기 행을 사용하도록 연결한다. 계열당 캐시 하나를 유지하고 **참조 종류별 선택은 `graph_runtime/interpreter.rs`에서** 수행한다. `condition_cursor_index`(736~752행)의 forming/last_closed 동일 latest 선택을 바꿔 각 노드가 요청한 종류를 평가한다. closed는 C1의 사용 가능 시각을 따르고 forming 자료 없음은 그 노드의 None/NaN 및 결과 안내로 이어진다.
- 새 intrabar 복원기·스냅샷 저장 기능은 만들지 않는다. 받은 실제 자료의 집계와 없는 값 표현만 연결한다.

**C2 최소 반례 1건(추가 예정)**: 15분 주계열이 10:00에 당일 일봉 forming을 요구한다. 그 시각까지 저장된 당일 1분/15분 행이 있으면 그 행만 집계한 OHLCV를 쓴다(예: 10:00 종료 15분 행 하나가 `(100,112,99,110,7)`이면 같은 값). 이 하위 행이 없으면 forming은 None/NaN이고 1회 평가 결과는 「forming 자료 없음 1회」다. 같은 계열 last_closed 참조도 함께 허용하며 이전 일봉 종가90·당일 미래 최종 종가120으로 forming110/없음을 대체하지 않는다. 정상 기본 계열 실행은 계속된다.

#### C3 첫 새 쓰기 전 스냅샷과 새 쓰기 후 복귀

새 writer가 proof 없는 정상 행을 쓴 뒤에는 **구 이미지 단독 복귀는 성공이 아니다**. 통합 담당이 실제 반영 전에 복구 이미지와 자료 집합을 고정한다. 첫 새 쓰기 전에 기존 배포 런북의 일관 데이터 스냅샷 절차로 원장·CSV·row-proofs·원문·운영 승인/취소 이력을 함께 보존한다. 스냅샷 뒤 새 쓰기가 없을 때만 기존 자료와 맞는 구 이미지 복귀를 할 수 있다.

새 쓰기 후 복귀는 다음 하나의 절차에서 두 경로 중 하나를 선택한다: **(a) 현재 자료 유지 + 새 자료를 읽는 호환 이미지(이번 후보 이상)** 또는 **(b) 첫 새 쓰기 전 스냅샷 복원 + 그 자료를 읽는 구 이미지**. (b)는 스냅샷 이후 받은 봉·원문·승인/취소 이력을 활성 자료에서 잃는다는 점을 명시하고, 교체 전 현재 자료도 기존 백업 절차로 별도 보존한다. 사본 보존을 활성 자료의 손실 없음으로 보고하지 않는다. proof 생성·변조·빈 seed 덮어쓰기로 구 reader를 통과시키지 않는다. 정확한 런북 개정 문안은 §7.5, 합성 복귀 검사는 §8 I2에 연결한다.

### 3.4 E29 처분표 — 사용자 결정 없는 제한도 같은 1단계에 제거

| E | 실제 소유 경로(짧은 이름) | 처분·대체 동작 |
|---|---|---|
| E01 | `scripts/check-n18-order-boundaries.py`, 주문 라우트 | 유지. 주문 경로 재유입을 확인하는 최소 경계만 남긴다. |
| E02 | 양 스토어, `provider_bad_rows/` | 유지. 오류 행만 격리하고 나머지 봉/좌표 진행. |
| E03 | `backtester/provider_gaps.rs`, `backtest/page.tsx` | 유지. 일부 빈칸은 경고 후 실행. 요청 신호 봉 전부0이면 실제 사유를 안내하고 종료. |
| E04 | `candle_csv.rs`, `historical_reader.rs` | 10/17 값 정의에 맞는 파서만 유지. 가격·거래량의 NaN/음수와 실제 파싱 실패를 숨기지 않는다. 거래량0에서 OHLC 범위 거부를 되살리지 않는다. |
| E05 | `us_ticker_identity.rs`, registry | 증명/구간 정보 때문에 전체 종목을 잠그거나 정상 공급자 행을 가리는 조건 삭제. 기존 법인/티커 식별 데이터는 조회 주석·진단으로 남긴다. 이 작업에서 종목 매핑을 새로 추정·합치지 않는다. |
| E06 | `data_integrity_ledger`, `candle_wal`, 물리 writer | A07~12. 달력 proof·원장 필수 제거, 정상 행 투영. |
| E07 | 양 `period_completion` | A19~20. `retain` 계열에서 달력 마감 없는 행 삭제 금지. |
| E08 | `candle_due`, 양 스토어/업데이터, KIS 페이지 | A18·21·23~25. `BoundaryWaitCalendar/calendar_wait_stalled` 수집 분기 제거. |
| E09 | `candle_ingestion`, `kis_reimport/ls_pages` | A22·26. 요청 범위대로 수집/재적재; 달력 종료 증명400 제거. |
| E10 | `weekend_period_queue.rs`, `ls_coordinator.rs`, `ls-coordinator/egress.go` | W/M/Y의 `outside_weekend_window` 예약/최종 송신 거절 제거. 일반 승인 조회 lane·실제 브로커 한도 사용. 기존 요청 필드는 구 입력 파싱 호환만 남기고 시간창을 실행 허가로 쓰지 않는다. |
| E11 | 양 `collection_gate`, `collection_targets`, `provider_bad_rows/http` | 수집 대상 목록은 자동 수집의 선택 목록으로만 사용. 명시 단건 조회·재조회·등록·백테스트를 대상 밖/paused로 거부하지 않는다. 사용자 일시정지의 자동 수집 정지 의도는 유지하며 실제 수집 재개는 실행하지 않는다. |
| E12 | `candle_trash`, `CollectionTargetsPanel`, `store_routes`, US store | 국장 전체 모드 상장 종목 삭제 금지와 읽기 오류 `unwrap_or(true)` 잠금·휴지통을 근거로 정상 저장 봉을 가리는 조건 삭제. 기존 사용자 삭제/보관 이력 자체는 보존, 다른 데이터는 삭제하지 않는다. |
| E13 | `historical_reader`, `series_fetch`, `us_chart_reconcile` | 달력 stat·recovery-conflict 마커·메타 세대만으로 읽기 거부 제거. 기존 원자적 파일 읽기/캐시 무효화 사용. 바뀐 파일을 같은 캐시 결과로 재사용하지 않는다. |
| E14 | `series_ledger_store/audit_release.rs`, 부팅 감사 호출자 | 정상 CSV를 `candle-audit-quarantine`·proof 전수 일치로 영구 잠그는 배선 제거. 실제 WAL 기록/복구와 숫자 파싱은 유지. 기존 마커·journal을 운영에서 삭제하는 절차는 만들지 않는다. |
| E15 | `data_loader`, LEAN `historical_store`, provenance 소비자 | `_require_execution_proof`, 행별 raw/row-proofs/end_proof 전수 확인을 정상 봉 로딩 전제에서 삭제. 6열/10열 기존 정상 CSV를 사용하고 출처 필드·이미 있는 proof는 보존. |
| E16 | `backtester/provider_gaps`, LEAN historical | 불량행 메타 부재·갱신/해시 불일치의 전체 실행 거절 삭제. 기존 `determinate=false` 의미로 경고 수 미확인 표시. `0개·정상`으로 꾸미지 않는다. 확인된 실제 오류 행 제외/경고는 유지. |
| E17 | `candle_wal/krx_finality`, 두 로더, confirmed-end-date | finality/재적재 증명으로 일봉·기간봉·종료일 후보를 제외하는 조건 삭제. 실제 저장된 최신 날짜를 제시하고 받은 봉으로 실행. 정정 수신/정산 시각은 진단·수신 값 갱신에만 사용. |
| E18 | `minute_backing`, LEAN `equity_data` | 달력 라벨 자격·한 분이라도 누락 시 전체 거부 삭제. 받은 행의 기존 집계 산식 사용(§4에서 표시까지 연결). |
| E19 | `data_loader::prepare_bar_settlements`, `engine` | 달력 미확인 `RISK_POLICY_UNRESOLVED` 전파 삭제. 기존 리스크 정책을 유지하고 §3.3 C1 표의 계산 시각·거래일을 사용. engine의 달력 정산 맵 존재 요구도 제거. 이를 위해 손절/일일매수한도를 끄거나 비용을0으로 두지 않는다. |
| E20 | `backtest_api`, `master` | `point_in_time_membership_unverified` 전면 거부 삭제. 기존 membership 경고/정보만 사용하며 새 warn 모드를 추가하지 않는다. 사용자가 선택한 종목 실행. |
| E21 | `backtest_api`, graph visibility 소비자 | 과거 실행에 대한 실시간 세션 권위/닫힘·forming 일괄 거부 제거. 입력 시장·세션 토큰 검증은 데이터 해석에만 사용. 받은 잠정 봉 사용과 과거 forming 재생을 분리한다. §3.3 C2대로 저장된 하위 행만 집계하고 없으면 해당 노드 None/NaN+「forming 자료 없음 N회」로 안내한다. 혼합 forming/closed 참조 오류도 제거하고 interpreter에서 종류별로 선택한다. 실행 전체 거부·closed/미래값 대체·새 intrabar 복원/저장은 금지. |
| E22 | `series_loader`, `backtest_api`, LEAN benchmark 소비자 | 비교 곡선/알파·베타의 부재가 본체 실행을 막지 않게 기존 nullable 결과 사용. 전략이 실제 참조하는 보조값은 있는 실제 행만 제공, 없는 값은 없음으로 유지하며 허구 지수·0 가격을 채우지 않는다. |
| E23 | Rust/LEAN `index_year` 및 호출자 | `YEAR_NOT_CLOSED`, 12개월·연도 연속·월별 proof·달력 필수 제거. 기존 소비용 집계는 가진 월봉만 계산. 3대지수 하드코딩에 의한 사용 제한은 기존 target/path 매핑에서 제거하고, 새 저장소·종목 지원을 발명하지 않는다. 공통화는 §5로 분리. |
| E24 | `series_fetch`, `freshness` | 달력 그리드/`minute_gap` 거부 삭제. 실제 봉으로 지표/보조계열 계산. |
| E25 | `store_routes/today`, `intraday_adapter` | 달력·완전성·20초 조건으로 받은 봉을 버리는 분기 삭제. 실거래는 유지하고 빈 슬롯 표시를 §4에서 연결. |
| E26 | `us_chart_lane`, chart 호출자·문서 | 별도 0.2req/s·2초 예산/`chart_validation_budget_exhausted` 경로 제거, 기존 coordinator 조회 한도 사용. 값만 늘리거나 새 재시도/설정을 추가하지 않는다. |
| E27 | `ls_overseas_chart`, `ingestion_coordinates`, ledger | 정상0행을 영구 Incomplete로 만드는 조건·NoTrade 격하·calendar_proof_unlinked 거부 삭제. 응답 실패는 실패 진단, 성공0행은 빈 표시. §4와 같이 국장/미장 적용. |
| E28 | `backtest/page.tsx` execution/checkBacktest | 프리플라이트 네트워크 미확인이 실행을 잠그는 상태 전파 제거. 현재 `canRun`의 실제 입력 검증은 유지. 서버 실행 응답으로 실제 결과/오류를 보여 준다. |
| E29 | `operator_security`, coordinator 서명 | 기존 쓰기 인증·내부 서명 유지. 새 권한 설계를 하지 않는다. |

E04 물리 수치 검사는 10/17의 명시 값 정의로 유지한다. E05를 “안전상 필요”라며 새 잠금으로 남기지 않는다. E11 수동 정지·E12 사용자 삭제의 의미를 바꾸는 자동 resume/데이터 복원은 계획 밖이다.

## 4. 2단계 — 무거래 `-`와 N분봉

### 4.1 계산과 표시의 고정 의미

N분봉에서 없는 1분은 무거래로 간주하고 **받은 실거래 행만** 기존 버킷에 합산한다. 예: 같은 3분 버킷에 `(O,H,L,C,V)=(10,12,9,11,2)`와 `(11,15,10,14,3)`만 있으면 결과는 `(10,15,9,14,5)`다. 가운데 한 분이 없다는 이유로 버킷/백테스트를 버리지 않는다. 세 분 모두 비었으면 시간축 자리는 유지하되 OHLCV 값은 없다. 공급자가 거래량0의 정상 가격 봉을 줬으면 그 봉은 실입력으로 보존한다.

국장·미장의 기존 **세션 입력 시간표·명시 존·요청 범위**로 표시 슬롯을 만든다. 달력 일정이 있으면 휴장/특별 시간 표시에 쓰고, 없으면 기존 세션 시간표와 요청 창으로 그린다. 새 요일 휴장 추론·달력 생산·세션표 복제는 하지 않는다. 진행 중 창은 요청 관측 시각까지만 표시한다. 달력 미확인이나 API 완주 proof 부재가 실제 봉·빈 자리 표시를 가리지 않는다. 실제 요청 실패/파싱 실패는 별도 진단으로 남기며 무거래의 공식 증명으로 만들지 않는다.

필요한 응답 변화는 기존 봉 배열을 유지한 채 **표시용 시간 슬롯과 값 없음**을 전달하는 최소 필드뿐이다. `intraday_evidence`의 `verified_no_trade` 같은 증명 capability를 만들어 빈 표시의 권위로 삼지 않는다. 기존 chart-observation 객체를 소비할 수 있는지 M1에서 직접 대조하고 불필요한 새 envelope·상태 체계는 만들지 않는다. 일봉은 시장 현지 날짜 자리를 사용하고 표시 OHLC는 `-`; 공급자0량 봉의 가격은 저장/계산용 실제 값과 표시 `-`를 구별한다.

표시 슬롯은 candle-store/WAL/원장에 쓰지 않는다. 공식 지표·전략·백테스트에는 실제 공급자 행과 허용된 분봉 집계만 들어간다. 전가 종가로 가격을 채우지 않으며 “세션 첫 체결 뒤·API 완주일 때만” 같은 조건을 다시 두지 않는다. 수익률 곡선에 시간당 가짜 손익 점을 추가하지 않는다.

### 4.2 B 전체 처분

| B | 소유 경로 | 처분 |
|---|---|---|
| B01 | `minute_backing` | 기존 `aggregate_minutes` 사용. populated bucket 완전 라벨 집합 거부 삭제. |
| B02 | LEAN `equity_data` | 동일 산식·시장 라벨 유지, missing minute 집합 거부 삭제. |
| B03 | `series_fetch` | `minute_gap` 거부 삭제, 기존 실제 행 계산. |
| B04 | `store_routes/today` | `settled && !constituents_complete`의 실거래3m 버킷 삭제 제거. |
| B05 | `store_routes` | 국장 분봉·일봉 응답에 표시 슬롯 연결. |
| B06 | `ls_overseas_chart`, `us_chart_observation` | 미장도 같은 표시 슬롯 의미 연결. `minute_metadata` 호출 유무만으로 통과시키지 않는다. |
| B07 | `intraday_adapter` | `slots:[]/unavailable`를 차트 가림 근거로 쓰지 않는다. 표시 슬롯을 증명 codec의 성공 조건으로 묶지 않는다. |
| B08 | `ls_overseas_chart` | 정상 완료0행을 불완전 계열로 거부하지 않고 빈 슬롯으로 표시. |
| B09 | `data_integrity_ledger` | `equity_us` 전용 NoTrade 제한 삭제. 같은 입력이면 국장도 같은 의미. 일봉0량을 분봉 가격 합성에 쓰지 않는다. |
| B10 | `ingestion_coordinates` | 실제 NoTrade 기록을 `no_trade_scope_unproven`으로 격하해 무한 재시도하지 않는다. 작업 종료와 전체 이력 완전성은 구별. |
| B11 | UC2 계약·`us_chart_observation` | 개장~첫 체결 전·세션 전체 빈칸도 포함, 완전성4조건을 표시 전제에서 제거. |
| B12 | `IngestionObservationCards` | 차트 봉 슬롯과 다른 운영 요약 카드다. 미확인 수집 요약은 `-`+확인 사유로 표시할 수 있지만 무거래 봉으로 세지 않는다. 이 카드 변경을 차트 인수 대체로 쓰지 않는다. |
| B13 | 표시/계산 타입 경계 | 분리는 유지하되 보고서의 존재하지 않는 `DisplaySlot`을 재사용한다고 쓰지 않는다. 실제 응답·소비자 경계 확인이 필요(M1). |

백테스트 저장소에 봉 차트 UI가 확인되지 않아 WTS 봉 차트의 `-` 시각 인수는 WTS 제거 계획 담당과 연결한다. 이 worktree에서 WTS를 편집하거나 백테스트에 새 봉 차트 기능을 만들지 않는다. 양 저장소 실제 API→화면 배선이 확인될 때까지 R4 화면 부분은 미확인으로 남긴다.

## 5. 3단계 — 공통 모듈 통합 범위 판단

**별도 계획으로 분리한다.** 지금은 게이트 제거·무거래 표시의 공통 산식과 실제 직접 소비자만 고친다. C의 거대 스토어/세션/차트 전체를 1단계에 통합하면 가장 단순한 제거가 아니며 정산·캐시·캠페인·HTTP 공유 계약이 동시에 바뀐다. C의13건을 완료 처리하지 않고 아래 후속 순서를 인계한다. 새 공통 프레임워크를 선설계하지 않고 기존 중복 함수 하나씩 남길 주인을 정해 옮기는 방향이다.

이 절의 C01~C13은 C-1 표에서 **위반으로 분류된13행의 순서**이며 CollectionTargetsPanel의 “판단 필요” 행은 별도로 적는다.

| 순서 / 모듈군 | C 대응·소유 파일 | 별도 계획에서 정할 범위·위험 |
|---|---|---|
| C-W1 기간/년봉 산식 | C04·C10·C11·C12; 양 period_completion, index_year, domestic_periods, ledger | 1·2단계에서 삭제된 게이트를 제외한 실제 동일 산식만 기존 공통 함수로 합침. Rust/LEAN 언어 간 의미·가시성 시각을 먼저 고정. |
| C-W2 세션 판정 | C08; domestic_session, session_evaluation, us_session, us_session_authority | 세션 입력표·존은 차이 데이터로 남기고 계산 중복 제거. DST/특별 시간/선택 세션 회귀 위험. |
| C-W3 저장/수집 입구 | C01·C02; candle_store, us_candle_store, 양 collection_gate | KIS/LS 파서·TR 어댑터는 유지하고 동일 writer/대상 선택 중복 통합. WAL·구 checkpoint 호환 위험. |
| C-W4 수집 스케줄·메트릭 | C03; 양 parallel_update, us_candle_update, update_metrics | 중단·재시작·처리 커서 의미 고정 후 worker/큐 중복 제거. 진행 중 캠페인 이관은 별도 승인. |
| C-W5 차트 조회/병합 | C06; store_routes/today, ls_overseas_chart, us_chart_reconcile, us_chart_lane | 2단계 표시 응답을 기준으로 캐시/당일 병합 공통화. 요청 세대·늦은 응답·scope 보존 위험. |
| C-W6 마스터/수집 라우트 | C07·C05; master, us_master, nasdaq_master, main, gateway ingestion/symbols_collect, symbols.ts | 파서는 어댑터로 남기고 cache/manifest/핸들러 로직 통합. 기존 URL을 한꺼번에 바꿀 필요는 없음; URL 수 자체를 복제 증거로 쓰지 않음. |
| C-W7 관측·대상 관리 | C09·판단 필요; ingestion_observability, coordinate_retry, 관련 UI, collection_targets/trash | kr/us 캠페인 구조를 실제 공통 상태 모델로 합칠 범위 판단. 기존 실패/완료·운영자의 삭제 의도 보존. |
| C-W8 달력 표시/진단 | C13; gateway market_calendar_kr_exact/us_requery, us-calendar-recovery, ledger kr_provider | 주문/봉 사용 게이트가 제거된 뒤 남은 진단 경로만 공통화. 외부 번들 소비를 생산자 재구현으로 확대하지 않음. |

공급자 프로토콜·마스터 원천 파서, 세션 시간표·존, 호가·수수료/세율 표, 티커 식별 데이터, 국장 투자자 수급 기능은 C-2의 입력/기능 차이로 유지한다. C-W3~W8의 구체 구현·파일 이동·새 API는 별도 `!계획!` 정본화 전 착수하지 않는다. 이번 제거로 사라진 C 분기는 그 부분만 폐기 완료로 기록한다.

## 6. 시험 정리 — F485의 처분

485개를485개 새 시험으로 바꾸지 않는다. 보고서가 함수별 전량 목록을 제공하지 않았으므로 구현자는 아래 유형/소유 범위에서 **삭제/교체/유지의 실제 함수명 목록**을 결과 보고에 남긴다. 485라는 수치에 맞추기 위해 행동 시험을 삭제하거나 전체 파일을 일괄 glob 삭제하지 않는다. 보안 경계·실제 숫자 계산 시험이 섞여 있으면 해당 함수만 분리해 남긴다.

| F 유형(조사 모수) | 삭제 | 최소 교체·유지 |
|---|---|---|
| F1 308 | 경로/함수명/소스 표식/파일분할 allowlist·옛 문서 메타. `ui_components_contracts`, `backtester_contracts` 문자열 부분, `historical_source_boundary` 경로고정, `n1_data_ledger_contracts`, `n13_f1_raw_consumer_contracts`, `test_intraday_document_*`의69문서 메타 파일/81함수 등 | 실주문 라우트 부재·허용 직접 호출 서비스 경계와 실제 실행 산출값 단언만 유지. `tests/architecture` 34파일8,423줄 전체 삭제로 해석하지 않음. |
| F2 65 | 과거 summary의 passed 읽기, 프리셋/manifest 키 개수만 비교, 경고181 고정, generated 전략 시험9파일44케이스 복제 | 원본 `frontend-shared/src/strategy/*.test.ts`를 직접1회 실행. sync에서 `*.test.ts` 제외·프런트 test glob/드리프트 검사 대상 갱신. 기존 실제 프리셋 실행1개와 비용값 행동 단언 재사용. 실제 drift/스키마 검증까지 없애지 않음. |
| F3 101(중복72 제외 추가29) | `tests/test_architecture_invariants.py` 재수출72, 삭제된 watch_bot 정규식/0매칭 감시, 상시 skip 후 성공으로 계산하는 사례 | 환경/성능 수동 probe는 회귀 통과 모수에서 제외. Playwright mock 화면 레이아웃은 목적을 그렇게 표기해 유지, 백엔드 인수에는 쓰지 않음. 필수 검사 환경이 없으면 실패/미실행 기록. |
| F4 51 | 고정 mock 응답을 그대로 되돌려 받는 패스스루 중복 | 라우팅 선택·인증·오류 변환·상태 전이의 실제 효과 단언만 유지. 실제 서비스 초기화/제출→결과 확인은 기존 의미 있는 시험으로 통합. 모든 Mock을 나쁜 시험으로 보지 않음. |
| F5 32 | 정규식 자기 시험, 중복 no-assert | 필요한 계산/저장 시험은 `is_ok/nonempty` 대신 입력→정확한 시각·OHLCV·행수·상태/저장 bytes를 비교. 최소 반례만 추가. |

F3 재수출72와 F1 내 정규식 자기시험14의 중복을 빼 고유485라는 조사 정의를 유지한다. 자체 합계를 재산출하지 않고 근거 없는 신규 통과 모수를 만들지 않는다.

**1단계와 함께 정리할 파일**: `tests/architecture`의 달력·증명·complete·정해진 함수/경로를 강제하는 위 함수들, watch_bot_wiring 전량·중복 재수출, `historical_source_boundary`, `candle_startup_contracts` 중 전체 라우트 집합 고정. `backtest_routing_test.go/strategy_store_test.go`의 정적 문자열 부분도 삭제한다. 삭제된 계약을 거부 동작 시험으로 바꿔 다시 강제하지 않는다. 주문부재·인증·직접 호출 경계는 남은 실제 행동/경계 검사로 확인한다.

**나머지 정리**는 §9 T 단위에서 F2/F3→F4/F5 순으로 하되 별도 장기 프레임워크/변이시험 도구는 설치하지 않는다. “값이 바뀌면 실패”는 새 fixture의 OHLCV/시간/상태에 독립된 기대값을 적는 것으로 증명한다. 같은 동작의 시장×주기×TZ 전조합을 새로 만들지 않는다.

## 7. 계약·문서의 정확한 대체 문안

아래는 미래 구현 묶음에 반영할 원문이다. 현재 초안에서는 해당 파일을 편집하지 않는다. 같은 문서의 아래 문구와 충돌하는 옛 finality/완전성/달력 거부 문장은 남기지 않는다. 기록용 폐기 이력은 “현행 구현 근거 아님”을 명시한다.

### 7.1 `docs/project-contracts.md`

공용 원칙 표의 “일봉은 응답 증거→적격→확정→표시” 행 대체:

> 공급자가 반환한 정상 봉은 달력·완전성·확정 증명 유무와 무관하게 저장·표시·백테스트에 사용한다. 공급자 정정 응답은 기존 갱신 경로로 반영하고 정산·정정 수신 시각은 데이터 설명과 진단에 사용한다. 시장별 차이는 공급자 값 정의·라벨·시간대·정산 시각 입력뿐이다.

국장 일봉 절(기준 약86행)의 현행 값 정의/확정·잠금 문단 전체 대체:

> **KRX 일봉의 가격은 정규장 15:30 기준, 거래량은 공급자 `acml_vol` 하루 전체다.** 국장 원천은 한투 `FHKST03010100` J 일봉이며 O/H/L/C와 거래량을 받은 그대로 쓴다. 애프터 체결로 가격을 넓히거나 정규장 거래량을 별도로 계산하지 않는다. 당일20:10 정기 갱신과 다음 거래일 정정 응답 수신, 지수16:10·NXT20:30 정산 시각은 유지한다. 정상 공급자 봉은 달력 미확인, `2026-09-14` 경계, 확정/재적재 증명 부재를 이유로 저장·조회·집계·백테스트에서 제외하지 않는다. 확정성 정보는 진단이며 다음 날짜나 경과 시간으로 공식 확정을 만들어내지 않는다. 이미 보존한 공급자 원문·정정 이력은 유지하고 운영 재적재·이관은 별도 실행 지시에 따른다. KIS 분봉의 시각·출처·세션·공급자 값 정의는 유지한다. 과거 두 변형 일봉·달력 확정 전 실행 금지 문안은 현행 구현 근거로 사용하지 않는다. — Codx

17-2 “공급자 오류 행 격리/백테스트 결손” 중 기존 “finality·원장 미정산 거부·일반 부족/달력 실패 유지” 문장 대체:

> 공급자 오류 행은 원문과 위반 종류를 보존해 격리하고 같은 응답의 정상 봉은 저장·사용한다. 미처리 빈칸과 제외 확정 빈칸은 결과에 구분해 표시하며 정상 봉이 있으면 경고 후 진행한다. 불량행 메타·원시 응답·행 증명 파일이 없거나 확인되지 않아도 정상 봉 전체를 거부하지 않으며, 이때 빈칸 수는 미확인으로 표시한다. 달력·완전성·원장 정산·finality 증명은 정상 봉 사용의 선결 조건이 아니다. 손상 수치와 공급자 실패는 진단하고, 요청 구간에 실제 신호 봉이0개이면 그 사유를 안내한다. 없는 가격·봉·전략 입력을 만들지 않는다. 기존 운영 승인/취소 이력과 고정 run 원문은 소급 수정하지 않는다. — Codx

“예외 — 분봉끼리의 집계” 문단 전체 대체:

> **분봉끼리의 집계는 허용한다.** 받은1분봉을 시장별 기존 라벨·세션 기준으로 N분 버킷에 모아 첫 시가·최고가·최저가·마지막 종가·거래량 합을 계산한다. 버킷 안 빠진1분은 무거래로 간주하고 완전 라벨 집합이나 달력 증명을 요구하지 않는다. 받은 실거래 행이 있는 버킷은 보존한다. 전체가 빈 버킷은 표시 자리만 두며 가격을 합성하거나 공식 지표·전략 입력으로 넣지 않는다. 일·주·월·년의 공급자 직접 적재 원칙은 유지한다. 기존 지수 월→년 소비용 집계는 받은 월봉으로 계산하며 저장용 공식 년봉으로 승격하지 않는다. — Codx

“시장 공통 차트 표시 규칙(UC-5)” 문단 전체 대체:

> **국장·미장 분봉·일봉의 무거래 자리는 시간축에 남기고 OHLC를 `-`로 표시한다.** 개장~첫 체결 전·중간 빈 분·세션 전체 무거래도 포함한다. 기존 세션 시간표·명시 시간대·요청 창으로 같은 표시 규칙을 적용하고 달력은 휴장·특별 시간 표시와 진단에만 쓴다. 달력 확정·API 완주·행 증명을 표시 조건으로 쓰지 않는다. 거래량0인 정상 공급자 봉의 원문 가격은 저장·계산에 수용하며 표시 `-`와 구별한다. N분 버킷의 수치는 실제 행만 기여한다. 빈 슬롯에 이전 종가·추정 가격을 채우지 않고 실제 공급자 실패는 별도 진단으로 밝힌다. 표시 슬롯은 저장·원장 완전성·공식 지표·전략·백테스트 입력이 아니다. — Codx

CALIMP 절의 마지막 “공급 범위 밖/가드 유지/보호 규칙” 문단 대체 및 절 앞에 용도 명시:

> **이 백테스트 저장소에서 달력은 휴장·거래시간 변경의 표시와 진단 전용이다.** 공개 번들 검증·주기 갱신·실패 진단·기존 달력 자료 보존은 달력 자체의 상태를 설명한다. 범위 밖·미발행·부재·실패·만료·철회는 달력 미확인으로 표시하되, 증권사가 반환한 정상 봉의 수집·저장·원장 반영·기간 집계·조회·백테스트를 거부하지 않는다. 달력 미확인 날짜를 공식 개장·휴장으로 추정하지 않는다. 정상 봉을 사용하기 위해 달력 원장·동결 이력·행 proof를 준비할 필요는 없다. 첫 proof-optional 쓰기 전 일관 데이터 스냅샷을 보존한다. 새 쓰기 후에는 현재 자료와 호환 이미지(이번 후보 이상)를 쓰거나 스냅샷과 구 이미지를 함께 복원한다. 후자는 스냅샷 이후 받은 봉·원문·승인/취소 이력을 활성 자료에서 잃는다. 구 이미지 단독 복귀는 성공이 아니며 proof를 조작하지 않는다(§7.5). 상세 달력 형식은 `apps/open-trading-api/contracts/official-calendar-v1.md`를 따른다. — Codx

### 7.2 UC2 차트 관측 계약

`docs/uc2-chart-observation-contract.md`의 응답 complete 설명 뒤에 추가하고 UC-5 문단/호출 예산 문단을 아래로 대체:

> `completion`·달력 증거·API 권한 구간은 관측 진단이다. complete 여부나 첫 체결 위치를 정상 공급자 봉 또는 빈 시간축 자리 표시의 허가로 사용하지 않는다. 정상0행은 빈 표시로, 공급자 실패·파싱 실패는 실패 진단으로 구분한다.

> 차트는 기존 coordinator의 브로커 조회 한도를 사용한다. 별도 `US_CHART_VALIDATION_RATE/BURST/WAIT_SECONDS` 예산과 `chart_validation_budget_exhausted` 거부는 제거한다. 재접속·요청 세대·시각·선택 세션의 의미는 유지하며, 진단 실패가 이미 받은 정상 봉을 가리지 않는다.

> UC-5: 국장·미장 분봉·일봉에서 세션/요청 범위의 무거래 자리를 `-`로 표시한다. 첫 체결 전과 세션 전체 무거래도 포함하며 달력 확정·API 완주를 요구하지 않는다. 빈 자리는 표시 전용이고 추정 OHLCV·저장·공식 지표·전략·백테스트 입력을 만들지 않는다. N분봉은 실제 행만 집계하며 전체 빈 버킷에는 값이 없다.

### 7.3 README·public-deploy

README 「빈 설치의 공식 달력 준비」의 첫 설명·미공급 연도 거부 문단 대체(선택 fetch 명령은 유지):

> core-engine은 시작 즉시 외부 공개 달력 번들을 받고, 각 시도 종료 후5분마다 다시 확인합니다. 달력은 휴장·거래시간 변경의 표시와 진단에 사용하며, 정상 공급자 봉의 수집·저장·집계·조회·백테스트에는 달력 준비가 필요하지 않습니다. 새 설치에 동결 이력이나 이전 운영자의 원장 사본은 필요하지 않습니다.

> 번들 범위 밖·미수신·실패·만료·철회된 날짜는 달력 미확인으로 표시합니다. 이를 공식 일정으로 추정하지 않으며, 그 이유로 받은 봉을 버리거나 실행을 잠그지 않습니다. 최초 달력 수신에 실패해도 봉 기능은 사용할 수 있습니다.

`docs/public-deploy.md` 「시장 달력」 전체 대체:

> 공식 달력은 core-engine이 worklazytools market-calendar 공개 번들로 자동 준비합니다. 표시·진단용이므로 새 설치의 수집·저장·기간 집계·조회·백테스트를 기다리게 하지 않습니다. 미공급 날짜·실패·만료·철회는 달력 미확인으로 표시하며 정상 공급자 봉은 그대로 사용합니다. 수동 fetch는 선택 사항입니다. 기존 설치의 달력 이력·번들·원장·백업은 보존합니다. 정본은 README 「빈 설치의 공식 달력 준비」입니다.

### 7.4 `contracts/official-calendar-v1.md`와 이전 외부 달력 계획

`apps/open-trading-api/contracts/official-calendar-v1.md`의 봉 admission/기간 마감 proof 필수·비거래일 행 저장 차단 문장들은 다음으로 대체(달력 wire/hash/출처 검증 형식은 유지):

> In this backtesting repository, calendar evidence is for schedule display and diagnostics only. Missing, unverified, closed, expired or revoked calendar dates do not reject provider candles, WAL projection, period aggregation, historical reads or backtests. Calendar closure and minute-grid evidence do not certify candle completeness. Received valid provider candles remain usable; no price or official calendar fact is inferred from an empty display slot.

이전 `docs/jobs/todo/bt-calendar-external-20261110/PLAN.md` 맨 위에 다음 현행 대체 선언을 삽입하고 A4·검사·운영 인수 중 거부 유지 문장도 같은 의미로 교체:

> **현행 대체(사용자2026-11-09 22:2x 결정, BT-DEGATE):** 이 문서의 “공급 범위 밖·달력 미확인 시 저장/기간 판정/백테스트 거부 유지” 및 그 거부를 통과로 삼는 검사·인수 기준은 폐기됐다. 달력은 표시·진단에만 쓰며, 원장 없는 빈 설치의2025 KRX·US 정상 봉도 수집·저장·주봉 사용·백테스트가 가능해야 한다. 번들 수신·검증·갱신·기존 달력 자료 보존의 구현 이력은 유지한다. 이 선언은 운영 수집 재개·데이터 이관 지시가 아니다.

`contracts/series-ledger-physical-v2.md`의 logical entry 설명에는 다음 문장 추가:

> `calendar_proof_id`는 기존 문자열 필드로 보존하며 빈 문자열을 허용한다. 이 필드와 행 proof 부속 파일은 정상 공급자 봉의 저장·원장 투영·읽기·백테스트 실행 허가가 아니다. 기존 nonempty 값은 보존하며 새 가짜 proof를 발급하지 않는다.

`docs/deployment-runbook.md`·`PROJECT_STRUCTURE_AND_SERVICES.md`·`docs/verification-guide.md`·남은 직접 계약의 현재 절에서 달력/증명 게이트를 실행 전제로 다시 지시하는 참조도 위 문안으로 맞춘다. 과거 로그·구 run의 증거는 고치지 않는다. 공통 문서는 §9의 D 소유자 한 명이 수정한다.

### 7.5 `docs/deployment-runbook.md` — proof-optional 쓰기 이후 복귀

기준111행의 구버전 rollback 주의, 215~219행 및 289~295행의 이전 달력 전환 복귀 설명에 다음 현행 절을 연결한다. 과거 달력 자료 전환 이력은 보존하되 BT-DEGATE 새 쓰기 이후의 복귀는 이 절을 우선한다. 실제 런북 수정은 D 소유자가 W1의 writer/reader 변경과 함께 수행한다.

> **BT-DEGATE 데이터 스냅샷·복귀:** 첫 새 writer 쓰기 전에 기존의 일관 데이터 스냅샷 절차로 원장·CSV·row-proofs·원문 및 운영 승인/취소 이력을 함께 보존하고, 스냅샷 위치·시점·대응 이미지/자료 집합을 출고 기록에 고정한다. 새 저장 기능이나 proof를 만들지 않는다. 새 쓰기 전에는 해당 자료를 지원하는 구 이미지와 기존 자료로 복귀할 수 있다.
>
> proof 없는 정상 행을 한 번이라도 쓴 뒤에는 **구 이미지 단독 복귀를 성공으로 취급하지 않는다**. 복귀는 (a) 현재 자료를 그대로 유지하고 새 자료를 읽는 호환 이미지(이번 후보 이상)를 사용하거나, (b) 첫 새 쓰기 전의 일관 스냅샷과 그 자료를 지원하는 구 이미지를 함께 복원한다. (b)를 선택하면 **스냅샷 이후 받은 봉·원문·승인/취소 이력을 활성 자료에서 잃는다**. 복원 전에 현재 자료를 기존 백업 절차로 별도 보존하고, 그 사본 보존과 활성 자료의 손실을 구분해 보고한다. 구 reader를 통과시키려 proof를 발급·변조하거나 이력을 빈 seed로 덮어쓰지 않는다.
>
> 복귀 뒤 선택한 이미지로 실제 자료 읽기를 확인한다. 호환 이미지 경로는 새 proof 없는 행과 기존 이력이 함께 읽혀야 하고, 구 이미지 경로는 복원 스냅샷과 기존 이력이 읽혀야 한다. 스냅샷·호환 이미지가 없으면 구 이미지 단독 전환으로 성공 처리하지 않고 후보를 유지해 수리한다. 이 문안은 운영 복원·수집 재개 권한 자체가 아니며 실제 실행은 지정된 반영 작업 범위를 따른다. — Codx

## 8. 검사와 격리 인수 계획

현재 계획 단계에서는 제품 검사·브라우저·API·운영 조회를 실행하지 않는다. 아래는 **미래 구현 시 실행할 최소 검사**다. 기존 이름은 기준 소스에서 확인했고 새 기대값 시험은 “변경/추가 예정”으로 구분한다. 삭제된 전체 거부 기대값은 새 요구에 맞춰 바꾸되 물리 숫자·세션·빈 실제 입력의 기대값을 약화하지 않는다.

| 대상 | 기준의 실제 시험/진입점 | 미래에 확인할 정확한 행동 |
|---|---|---|
| WAL/원장 | Rust `series_ledger_store::inc_wal_tests`, `candle_store::kis_reimport::tests::p5f1_multiple_pages_preserve_all_canonical_bytes` | 달력/proof 부재의 저장→재시작 redo→읽기 행 bytes/시각/OHLCV 일치. 후자 약한 단언은 실제 페이지 정상 행 전량 대조로 교체. |
| 직접 reader | `historical_reader::tests::reader_rejects_invalid_rows_and_never_emits_a_broker_request`, `missing_store_emits_typed_request_instead_of_fallback` | 정상6/10열 CSV는 달력/마커/proof 부재에도 읽고 손상 수치는 거부·표시; 실제 없는 파일/0개는 명확한 사유. |
| 두 시장 N분 | `minute_backing::tests::complete_labels_preserve_ohlcv_and_gaps_are_not_aggregated`(변경/이름 갱신), Python `tests/test_auxiliary_market_inputs.py` | 가운데1분 없는 두 행이 §4 숫자로 집계됨. Rust/LEAN 라벨·OHLCV 동일. 전체 빈 버킷에는 계산값이 없음. |
| KRX/LEAN | Python `tests/test_historical_store_provider.py`의 `test_krx_f1_provisional_row_cannot_pass_range_slack_or_service`, `test_audit_marker_blocks_historical_and_index_year`(거부 기대 삭제/교체), Rust `backtester::u28c_tests` | 받은 정상 잠정/기존 행이 finality·감사 marker 때문에 거부되지 않음. 정정 받은 실제 값·날짜는 유지. |
| C1 계산 시각 | §3.3 C1의 Rust/LEAN 직접 함수·리스크 소비자에 최소 시험 1건 추가 예정 | 미장 월봉120이 ET 16:00 전 closed 없음→해당 시각120, 거래일11/30·기매수1/한도1 거부·동일 리스크 시각. 특별 종료 차이는 R5 예외 기록. |
| C2 forming | §3.3 C2의 series_loader→graph interpreter 최소 반례 1건 추가 예정 | 10:00 일봉 forming은 저장된 하위 행의 값 또는 None/NaN+부재 횟수, 혼합 closed 참조 허용·전체 실행 계속·이전/미래 종가 대체 없음. |
| 불량행/빈칸 | Python `test_provider_gaps.py::test_all_request_gap_with_only_warmup_fails_after_final_transform`, Rust `backtester/provider_gaps` | 정상 봉+오류 행은 정상 봉 그대로 실행·빈칸 경고, 메타 부재는 count 미확인; 요청 신호0개는 성공 금지. |
| 오늘 차트/슬롯 | Rust `store_routes::today_tests::n15_e_today_closed_bucket_requires_complete_constituents_even_when_stale`(변경), `p5f4_store_routes_today_accepts_kis_stored_end_labels`, `us_chart_observation::tests` | 부분3m 실거래 버킷 보존·장초/중간/전체 무거래 자리와 일봉 `-`, 공급자 실패 별도 진단. JSON 실제 값 비교. |
| 주말/호출 경계 | Go coordinator `TestN14DOutsideWindowSendsNothing`(주말 기간요청 기대 교체), `TestOfficialRateTableKeepsTRContractsSeparate`; gateway `TestOperatorChallengeExpiryReuseAndScopeReplay` | 평일 기간조회가 기존 일반 한도로 진행. 요청 서명/인증/브로커 실제 한도는 유지. 실브로커 송신 없이 로컬 수신기로 확인. |
| 전략/프런트 | 원본 `frontend-shared/src/strategy/*.test.ts`, 현재 프런트 `npm test`에서 생성 복제 glob 제거; 기존 API/hook 행동 시험 | 공유 원본1회·실제 실행 상태/응답 해석. 단순 문구·파일 수 시험은 삭제. `tsc --noEmit`은 타입 검사로만 기록. |
| UI 인수 | `tests/e2e`의 기존 설정과 실제 봉 차트 소비자(확인 후 해당 spec 선정) | §4의 두 시장 슬롯을 실제 API 응답으로 표시, 전/후 사진. `--list`·fixture 화면을 백엔드 성공 증거로 쓰지 않음. |

Rust는 `cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml <확인된 필터>`를 사용하고 선택 건수 양수·실제 이름을 기록한다. Python은 worktree 로컬 `.venv-tests/bin/python -m pytest`로 위 파일/함수를 선정한다. Go는 해당 모듈에서 `go test -json ... -run <확인된 이름>`을 쓴다. TS 원본은 프런트의 기존 `node --import tsx --test` 진입점으로 **원본 경로를 직접 지정**하며 원본 타입/의존성 경로가 동작하는지 T 단위에서 확인한다. 확인하지 않은 새 스크립트·옵션을 실행 가능한 명령으로 단정하지 않는다.

증거는 가능하면 `python3 scripts/agent_ops.py run-test --task <실제 작업 JSON> --id <실제 검사 ID> --kind unit -- <검사 명령>`으로 남긴다. 작업 JSON에 승인 계획 SHA·요구 R ID·소스/직접 소비자·시험/fixture/설정 경로를 포함한다. 종료 코드·양수 선택 건수·로그·입력 해시·환경·산출물을 기록한다. 0건/skip/중단은 통과가 아니다. 같은 실제 입력의 유효한 결과는 재사용하며 구현자 검사를 검수자가 전부 복제하지 않는다.

### 격리 인수는 두 번

**I1 새 설치**: 전용 임시 DataRoot·별도 포트/Redis/Compose 이름을 쓰고 운영 마운트·키·Docker 소켓·외부 브로커 네트워크를 연결하지 않는다. 로컬 mock 공급자가2025 KRX·US 분봉/D/W를 기존 KIS/LS 허용 서비스 경유로 준다. calendar 원장·frozen·row-proofs 사전자료 없이 요청→쪽 순회→정상 CSV/WAL/원장 반영→재시작 redo→공급자 주봉 읽기→Rust/LEAN 백테스트를 각각 성공시킨다. 공급자 오류 행1개는 격리·경고하고 다른 정상 봉은 값 그대로 남는지 확인한다. 이 인수에서 달력 확인을 위해 공개 네트워크를 열지 않는다.

**I2 기존 설치 호환**: 운영 복제본을 읽지 않고, 저장소 fixture/합성 입력으로 **구 형식** 원장·6열/10열 CSV·기존 proof/부팅 marker가 있는 격리 설치를 만든다. 같은 원본 입력을 기준/후보에 각각 주고 정상 OHLCV·라벨·비용·체결/자산곡선을 비교한다. 구 잠금 조건이 걸렸던 입력은 기준 거부→후보 실행이 기대값이다. §4의 장초·중간·전체 빈 슬롯·일봉0량과 공급자 실패 구분을 실제 API→소비자 화면 전/후 사진으로 확인한다. 기존 파일은 보존되고 강제 proof 발행/전수 이관이 없어야 한다. C1 비달력 시각 대체로 특별 종료 표본에 생기는 차이는 R5 예외로 기록한다.

**I2 안의 C3 최소 복귀 검사 1건(추가 예정)**: 구 원장·정상 CSV·기존 row-proofs·승인/취소 이력이 있는 합성 표본 하나를 첫 새 쓰기 전 스냅샷으로 보존하고 후보 writer로 proof 없는 정상 행2개를 추가한다. (a) 현재 자료+이번 후보 이상의 호환 이미지에서 기존 행·새2행의 정확한 OHLCV/라벨과 기존 승인/취소 이력 읽기를 확인한다. (b) 교체 전 현재 자료를 별도 사본으로 보존한 뒤 스냅샷+구 이미지로 복원하여 구 reader가 스냅샷의 원래 행·이력을 읽는지 확인한다. 복원 뒤 활성 자료에는 스냅샷 이후 추가한2행·이력이 없고 별도 사본에만 남는 손실을 명시한다. 구 이미지 단독 복귀는 성공 판정에서 제외하며 proof를 조작하지 않는다. 새 스냅샷 저장 기능·운영 복제본 열람·실제 운영 복원은 이 검사에 없다.

두 인수는 각각 한 번의 시나리오 안에서 필요한 행/시장만 포함한다. 시장×주기×환경 전조합을 반복하지 않는다. 실제 증권사 원응답2025·운영 자료 호환은 이 작업의 권한 밖이므로 실행한 것으로 쓰지 않는다. 실브로커 수집 재개·운영 이관은 별도 발주다.

**최종 검사 단계 구분**: 현재 문서 보존 커밋에는 문서 정합/`git diff --check`만 한다. 미래 구현 묶음/개인 환경 반영은 관련 패키지 검사·I1/I2·실제 브라우저를 근거로 하고, 11/04·11/05 사용자 결정에 따라 실제 배포 이미지 출고 후보에서 `bash scripts/validate-all.sh --full`을1회 수행한다. 내부 `tz-matrix-test.sh all --strict`를 중복하지 않는다. 남은 필수 검사·실제 배포 런북 게이트는 출고 담당이 회수하며 이 계획이 push/출고 허가는 아니다.

## 9. 작업 단위·파일 소유·검수 순서

향후 구현자 세부 배정은 Claude가 결정한다. 아래 기본 제안은 Sol 순차 구현→별도 Sonnet 정식 검수다. 현재 Sol은 계획 r2만 제출하며 Astra/구현자/검수자를 직접 발주하지 않는다. 최종 통합 담당도 Claude가 지정한다.

| 단위 | 범위·소유 파일군 | 의존/닫는 기준·검수 |
|---|---|---|
| P | 이 계획+조사 쟁점 | Sol 보존 커밋→Astra 기술 검토(M1~M4 포함)→Claude 정본화·구현 배정. 제품 수정 전. |
| W1 저장·원장 제거 | A07~14·19~20, E13~15; `data_integrity_ledger`, `candle_wal`, `series_ledger_store`, 양 period_completion, `historical_reader`, provenance/감사 직접 호출자 + 관련 정적 시험 | 고위험 원장/저장. 정상 봉 저장·redo·구 형식 로딩·C3 스냅샷/복귀 문안 안정화 즉시 고정 후보→Sonnet. 후속이 이 계약에 의존하므로 검수 전 쌓지 않음. |
| W2 수집·운영 제한 제거 | A15~27, E10~12·26; `candle_expectations` 소비 배선, `candle_due`, 양 store/update/parallel, kis_pages/reimport, ingestion/fetch, weekend queue, coordinator, collection_targets/trash, us_chart_lane | W1 통과 후. 평일/달력 부재 수집·재조회/페이지 보존 검사→Sonnet. `candle_wal` 공용 파일 추가 필요 시 W1 소유자와 순차로 처리. |
| W3 백테스트·조회 제거 | A28~42, E16~24·28; data_loader/series_loader/engine, graph_runtime/model·interpreter, backtest_api/series_fetch/freshness/index_year, LEAN4파일·provider_gaps, gateway market_calendar_query, frontend backtest 실행 상태 | W1·W2 유효 검수 후. C1 시각 표·C2 forming 실제 평가와 두 엔진·리스크·부분 입력·비교 곡선·종료일에 대한 제거 완주→Sonnet. W1과 같은 파일 변경은 새 커밋/영향 검사만 무효화. |
| D 계약·문서 | §7의 파일·README·배포/검사 문서·구 계획 | W1부터 단일 소유자(Sol 기본)가 해당 논리 변경과 동시에 갱신. 공통 문서 병렬 편집 금지. 문서가 옛 거부를 강제한 채 묶음을 닫지 않음. |
| W4 무거래 표시 | B01~13; minute_backing/equity_data/series_fetch, store_routes/today, ls_overseas_chart, intraday_adapter/us_chart_observation, 실제 소비자 API·화면, 카드 | W3 통과·M1 확정 후. 이미 제거된 missing-minute 거부는 중복 구현하지 않음. API 실제 값·계산 경계·두 시장 화면→Sonnet. WTS 파일은 별도 WTS 담당 소유. |
| T 시험 정리 | F2~F5 잔여·문서 메타, sync-frontend-shared 및 test 명령/선택자, 관련 validate 진입점 | F1 수리 방해 시험은 W1~W3와 함께 삭제. 잔여는 같은 worktree에서 순차 정리, 0건 선택 없이 최소 행동 검사→Sonnet. 제품 정본 검사를 끄지 않음. |
| I 연결 인수·최종 후보 | 모든 고정 후보·I1/I2 산출물·정합 문서 | 앞 단위의 유효 검수 회수 후 I1/I2. Claude가 연결 요구 전체 감사·개인 환경/출고 범위 판정. 운영 반영·push는 지정 담당·기존 승인·런북에 따름. |

같은 기능 묶음이라도 **미검수5개 또는 실질 변경800줄 중 먼저 도달**하면 고정 후보 검수를 받는다. 위 W 숫자는 상한 회피용 커밋 수가 아니며 논리 단위가800줄을 넘으면 안정화 가능한 경계에서 중간 검수한다. 미완성 호출 배선을 통과로 누적하지 않는다. 단계/영역 전환 전 미검수 묶음을 닫는다. 원장·저장·거래일/시간대 고위험 변경은 상한과 무관하게 안정화 즉시 검수한다.

검수자는 제품 소스·테스트·설정을 고치지 않고 별도 고정 커밋 검수 worktree에서 근거를 대조한다. 같은 차단 쟁점3회 수정 실패면 Astra 검수로 전환한다. 시험 반복·담당 교체만으로 새 전체 회귀를 발주하지 않는다. 보존 커밋·정식 검수 통과·원격 반영·개인 환경 반영·실제 출고는 구분한다.

## 10. 미확인·검토에서 닫을 항목

| ID | 미확인 | 닫는 담당/범위 |
|---|---|---|
| M1 | 보고서의 DisplaySlot 타입/봉 차트 소비자가 기준 소스와 불일치. 이 저장소 봉 API를 실제 소비하는 화면·표시 응답 최소 형식은 아직 확정 못 함. | Astra는 이 계획의 경계를 검토, 총괄이 WTS 계획/소비자 근거 연결. W4 발주 전에 실제 타입/경로/화면 인수를 확정. 새 백테스트 봉 차트 기능으로 범위 확대하지 않음. |
| M2 / C1 | 총괄 확정안은 §3.3 C1 시각 표·Rust/LEAN 함수·최소 검사에 반영. 달력 confirmed를 사용하지 않고 진행 중 기간은 forming만 노출. | Astra 재검토 대기. W3에서 최소 검사1건과 R5 특별 종료 예외 증거를 확보하며 현재 제품 검사 실행은 없음. |
| M3 / C2 | 총괄 확정안은 §3.3 C2·E21에 반영. 과거 forming은 저장된 하위 행 집계 또는 노드 None/NaN+부재 횟수, 혼합 참조 허용·interpreter 종류별 선택. | Astra 재검토 대기. W3 최소 반례1건으로 이전 closed/미래 최종값 대체 없음과 실행 계속을 확인. 새 intrabar 복원/스냅샷 저장은 범위 밖. |
| C3 | 첫 새 쓰기 전 기존 스냅샷, 새 쓰기 후 호환 이미지 또는 스냅샷+구 이미지 복귀를 §3.3 C3·§7.5·I2에 반영. 구 이미지 단독 복귀는 성공 아님. | Astra 재검토 대기. D 소유자가 W1과 런북 개정을 함께 반영하고 I2 합성 표본1건의 두 복귀 경로·활성 자료 손실을 확인. |
| M4 | F485 전 함수 목록은 입력 REPORT에 없고 일부 경로/행 인용은 부정확. 전체 처분의 정확한 파일/함수별 수, TS 원본 시험 직접 실행 경로는 아직 미확인. | T 구현에서 실제 목록/선택 로그 제출. 조사485를 새 실측이나 삭제 완료 수치로 주장하지 않음. 수리 필수 F1 정리는 이 미확인 때문에 미루지 않음. |
| M5 | 계획 단계에서 I1/I2·제품/브라우저 검사·실브로커 수집·운영 자료 호환을 실행하지 않음. 기존 설치 인수는 격리 구 형식 fixture로 설계됨. | 구현/검수 시 격리 증거 확보. 실제 운영 데이터 검증·수집 재개/이관은 승인된 별도 작업에서만 수행. |

최신 사용자 결정은 재질문하지 않는다. 위는 제품 의미를 새로 선택할 질문이 아니라 실제 구현 위치·자료 표현·실행 증거의 미확인이다. 가상의 새 조건·안전 우회·플래그로 메우지 않는다.

서명: Codx
