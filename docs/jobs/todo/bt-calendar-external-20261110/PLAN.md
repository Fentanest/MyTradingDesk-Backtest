# 백테스트 공식 달력 — 외부 생산자 공개 일정 직접 소비 계획 정본

**현행 대체(사용자2026-11-09 22:2x 결정, BT-DEGATE):** 이 문서의 “공급 범위 밖·달력 미확인 시 저장/기간 판정/백테스트 거부 유지” 및 그 거부를 통과로 삼는 검사·인수 기준은 폐기됐다. 달력은 표시·진단에만 쓰며, 원장 없는 빈 설치의2025 KRX·US 정상 봉도 수집·저장·주봉 사용·백테스트가 가능해야 한다. 번들 수신·검증·갱신·기존 달력 자료 보존의 구현 이력은 유지한다. 이 선언은 운영 수집 재개·데이터 이관 지시가 아니다.

## 정본화 보정 (총괄 Claude, 2026-11-10 12:4x)

- 요청 모드 **plan-and-implement**(사용자 11/10 결정: 「달력은 worklazytools market-calendar 공개 일정을 실시간으로 받아 쓴다」, 동결 이력 전제 제거). 계획 상태 **정본** — Astra 검토 **승인**(`.team/reviews/RV-PLAN-BT-CALENDAR-EXTERNAL/REPORT.md`: 네 쟁점(5분 주기·archive 부재 허용의 기존 이력 보호·공개 v1 judges 없음·WTS 화면은 비교 증거) 수용, 차단·추가 사용자 결정 없음, 비차단 N1~N3). 본문(초안 334688ae)에 아래가 우선한다.
- **비차단 반영**: N1 「비공식 US/지수 이력 보존」은 현행 계약의 20260101 이전 이력을 뜻함을 명시(기존 보존 규칙 유지). N2 W2 에서 **원장이 없는 상태**(최초 수신 실패·미발행)에서도 `last_attempt`·`last_error`·미발행 상태를 진단에 노출(성공 분기에 필드만 붙이지 않음). N3 실패 시 보존은 「이전 `current` 및 원장 보존, 최신 철회·시도 진단은 기록」으로 정밀화(state 전체 바이트 동일성 요구 안 함).
- **구현 허가**: W1(발행 부트스트랩)+W2(주기 갱신·진단)를 같은 고위험 묶음으로 Sol 이 순차 구현(worktree bt-calendar-plan 이어서 사용), 안정화 시 Sonnet 정식 검수(격리 빈 설치 1회·기존 설치 호환 1회 포함). W3(계약·첫 설치 문서)은 W1+W2 검수 뒤 같은 담당. W4 격리 인수·개인 환경 반영은 총괄. 통합·push·반영 별도 판정(11/05 상시 승인 범위; 개인 환경은 기존 동결 이력 보유 설치이므로 호환 시나리오가 반영 전 필수).
- 고정 원칙(재질문 금지): 생산·공지 판독·과거 연도 발행은 worklazytools 몫(§8), 공급 범위 밖 날짜는 일정 미확인(추정 금지), 정상 공급자 봉 저장·사용 허용, 검증(manifest sha256·scope·generation_id) 유지, 국장·미장 공용, 수집 재개·운영 데이터 변경 금지.

---


- 작업 ID: BT-CALENDAR-EXTERNAL-PLAN / 작성: Codx
- 요청 모드: `plan-and-implement` (`!계획!`, 작업서의 사용자 11/10 결정). **현재 배정은 계획 초안 작성·보존 커밋만**이다.
- 계획 상태: 초안, Astra 기술 검토·총괄 정본화 전. 제품 구현 허가: 이 세션에는 없음. 정본화 이후 별도 구현 발주로 진행한다.
- 기준: `5628f568303db29ead0656b8020e92d0960bb219`, 브랜치 `bt-calendar-external-plan`, worktree `/home/better0101/projects/mytradingdesk/mytradingdesk-backtest-wt/bt-calendar-plan`.
- 승인 입력: `/home/better0101/projects/mytradingdesk/.team/briefs/BT-CALENDAR-EXTERNAL-PLAN-sol.md`. 시작 시 staged/unstaged/일반 untracked 변경 없음. 이 초안만 소유한다. 팀 장부·다른 worktree·생산자에는 쓰지 않는다.
- 사용자 결정: “달력은 그냥 worklazytools 의 market-calendar 를 실시간으로 봐야 한다. 거기서 일정만 받아오면 된다.” 동결 이력은 신규 설치의 발행 전제가 아니다.
- 확인 시계: 이 문서의 작업명·사용자 결정일은 작업서의 `20261110`을 따른다. 실제 로컬 읽기 시각은 `2026-11-09T07:51:47Z`였다. 두 시각을 동일한 관측 시각으로 주장하지 않는다.

## 1. 목표와 고정 범위

외부 생산자가 공개한 검증 번들을 core-engine이 받아 공식 원장으로 투영한다. 새 설치는 `frozen-history.json`, C1 원장·binding 사본, 과거 이미지 없이 서비스 첫 갱신 한 번으로 공개 범위의 달력 판정을 사용할 수 있어야 한다. 달력 생성·공식 공지 판독·과거 연도 발행은 worklazytools의 책임이다.

국장·미장은 같은 수신·해시 검증·scope 판정·갱신 경로를 쓴다. 거래소별 세션·시간대·미국 양 거래소 일치 및 미공표 예외는 기존 입력 계약을 따른다. 일정의 검증은 체결·봉 완전성·정산·종목 적격성·주문 허가를 대신하지 않는다. 수집 재개·봉 재적재·운영 데이터 수동 변경·실주문·push·배포는 이번 초안 작업에 포함하지 않는다.

완료 기준:

| ID | 구현 완료 시 확인할 결과 |
|---|---|
| A1 | 동결 파일·이전 원장·binding이 전혀 없는 격리 DataRoot에서 공개 형식의 번들 수신 1회 → schema-3 `market-ledger.json` 발행 → Go/Rust가 같은 좌표를 `market-calendar-import-v1`로 검증한다. 개장일 국장 KRX/NXT의 날짜·분봉 기대치·저장 진입 가드가 달력 부재 때문에 막히지 않는다. 실제 저장은 합성 적격 봉으로만 검증한다. |
| A2 | 기존 설치의 동결 proof·비공식 US/지수 이력·retained import proof를 보존한다. 같은 좌표가 중복되지 않으며 같은 번들을 두 번 받아도 행 수·proof·`downloaded_at`가 변하지 않는다(`generated_at`, 시도 진단 시각은 변경 가능). |
| A3 | 재기동 즉시, 이후 매 5분에 manifest를 확인한다. 변경된 검증 번들은 성공한 해당 회차에 반영된다. 실패 후 다음 회차에 재시도하고 재기동 뒤에도 마지막 검증본·철회 기록을 읽는다. |
| A4 | 빈 설치의 2025년 등 미공급 날짜는 미확인이다. 필요한 날짜/세션이 미확인이어도 정상 공급자 봉 저장·원장 반영·사용을 허용한다. 검증된 기존 설치 이력·이미 확정된 봉에 대한 별도 기존 허용 계약은 축소하지 않는다. |
| A5 | 네트워크 실패는 마지막 검증본을 보존하고 실패를 표시한다. 해시 오류·held/stale·날짜별 unknown은 성공으로 표시하지 않는다. 최신 철회는 과거 본의 보존보다 우선한다. |
| A6 | README·public-deploy·달력 계약·운영 런북의 신규 설치 절차가 일치한다. 시스템 상태의 출처별 결과와 백테스트 달력 진단을 같은 의미로 대조하고 전/후 증거를 남긴다. |

## 2. 직접 확인한 사실과 근거

아래 경로는 이 worktree 기준이다. WTS·생산자는 별도 절대 경로 아래 읽기 전용으로 확인했다. 행 번호는 기준 커밋 기준이며 실행되지 않은 미래 검사는 사실표에 섞지 않는다.

| 근거 | 주변 원문·확인 결과 | 설계에 주는 제약 |
|---|---|---|
| `docs/project-contracts.md:193` CALIMP 절 | “2026-01-01 이전 공식 행은 … 동결 proof로 별도 이관”, “이관 도구는 운영 원장을 덮어쓰지 않는다” | 이력 호환은 유지하되 **모든 설치의 필수 이관**이라는 해석을 개정한다. |
| `core-engine-rust/src/official_calendar/import/producer.rs:134` (`apps/open-trading-api/` 아래) | `let frozen = load_frozen(root)?;`가 모든 `build`에 선행한다. `install`은 build 성공 뒤 state·원장을 쓴다. | 번들 검증 성공만으로 새 설치 원장을 발행할 수 없는 직접 원인이다. |
| `core-engine-rust/src/official_calendar/import.rs:711` | `load_frozen`이 내용 해시·binding 해시·slot 계약·cutoff·중복 좌표를 검증한다. `replay:555`는 frozen proof가 있는 경우에만 이를 읽는다. | reader는 이미 import-only 원장을 처리할 구조다. frozen 검증 자체를 약화할 필요가 없다. |
| `producer.rs:149–194` | 기존 원장 읽기, 빠진 과거 import 보존, 2026 이전 공식 행의 archive 누락 시 `historical official row missing from frozen archive` | 단순 `unwrap_or_default`는 기존 이력 손상 은폐가 될 수 있다. 신규 부재와 기존 이력 손실을 구분해야 한다. |
| `producer.rs:330–388`, `data_integrity_ledger.rs:520` | integrity bootstrap이 생산자 loop를 시작한다. 현재 시각표는 KST 06:30/07:30/12:00/18:00, 시작 실패만 5분 간격 최대 12회 | 현재는 일반 실패 뒤 다음 고정 시각까지 대기한다. 주기 확인을 위해 loop의 다음 실행 계산만 바꾼다. |
| `producer.rs:27–43, 67–72`, `import.rs:89–127` | `calendar-YYYY.json` 배열·파일 sha256·manifest 바이트 해시·정확한 inventory·generation 일치 검증 | 생산자 내부 JSONL을 직접 읽도록 바꾸지 않는다. |
| `import.rs:262`, `producer.rs:196–200`, Go `handlers/market_calendar_import.go:215` | import 좌표는 `20260101` 이상으로 제한된다. frozen은 이전 날짜만 허용 | 현 공개 범위 2026/2027을 소비하는 이번 변경에서 유지한다. 과거 연도 발행만으로 2025 지원이 자동 완성되지는 않는다(§8). |
| `import.rs:32–49, 156–162, 513–526` | 과거 보존은 마지막 valid 확인의 시장 현지 날짜 +7일 범위, 오늘/미래는 7일 만료. 과거가 됐다는 이유로 unknown을 승격하지 않음 | “오프라인은 마지막 본 무제한 허용”으로 바꾸지 않는다. 문서의 단순 7일 문구도 현 구현과 정합시킨다. |
| Rust `official_calendar.rs:1326`, Go `handlers/official_calendar.go:987` | Rust는 mixed 원장의 전체 행·unverified·warnings를 집계한다. Go `officialReaderReadiness`는 명시적으로 `legacy-c1/deprecated` 진단이며 P3 건강 gate가 아니다. Rust import 응답에는 sources·수신 시도 진단이 없음 | Rust import 진단에 추가하고, Go는 기존 C1 진단을 유지하면서 별도 import 진단을 연결한다. |
| `handlers/market_calendar_query.go:23–55` | `/api/market-calendar`는 Rust 원장의 읽기 전용 proxy | GET에서 fetch/쓰기하지 않는다. core만 원장 writer다. |
| `README.md:92–138`, `docs/public-deploy.md:40–42` | fetch는 state/bundles만 준비하며 새 사용자는 동결 이력 없어 부트스트랩 불가라고 명시 | 이번 구현 뒤 대체할 정확한 문안은 §5에 고정한다. |
| `.team/reviews/RV-BT-FIRSTRUN/REPORT.md` B2 | 격리 DataRoot의 fetch 성공, 이력 없는 freeze 실패를 이미 재현한 정식 검수 기록 | 기존 실패 증거를 재사용한다. 이 초안에서 운영/제품 실행으로 재현을 반복하지 않는다. |

생산자 내부 manifest 읽기·파일 해시 검사는 Python 표준 라이브러리로 수행했고 exit 0이었다.

- 입력: `/home/better0101/projects/worklazytools/market-calendar/data/v1/manifest.json`
- SHA-256: `47fa0a853e32d1bbb032621c10c52a53bcbea211cd5550f83e8594f89528d43e`
- schema 1, generation `20261108T210005.100798Z`, `created_at=2026-11-08T21:03:10.907768+00:00`.
- `judges=["gemini-3.8-flash-high"]`, `prompt_version`·`judgment_input_sha256` 있음. counts는 발행기 내부 집계이며 실제 파일 행 수와 같다고 간주하지 않았다.
- 내부 파일 `data/v1/calendar-2026.jsonl`: 1,460행, 20260101–20261231, 해시 `e43cac38e6caeb8b5b2488fc2d7e9912a270a57c5d1f991ad43cc466fbbf7907` 일치.
- 내부 파일 `data/v1/calendar-2027.jsonl`: 1,095행, 20270101–20271231, 해시 `c53d1cf55537079a648ed8b4f5cb41d3d227f8afff0e80c4557c51d3da9d95d4` 일치.
- 2026의 krx/nxt/nyse/nasdaq, 2027의 krx/nxt/nyse는 included+valid. nasdaq/2027은 excluded+held+unpublished, 근거 목록 있음(`nasdaq-2027-annual`). 총 8 scope 중 valid 7·held 1. 이 관측에서 2025 이전 파일은 manifest inventory에 없다.

### 내부 manifest와 공개 번들의 차이 — 작업서 전제 보정

읽기 전용으로 본 생산자 `tools/publishlib.py:267–287`의 `public_export`는 JSONL을 `calendar-YYYY.json` 배열로 기계 투영하고 **공개 배열의 바이트 해시를 다시 계산**한다. 공개 manifest는 `source_manifest_sha256`, 파일별 `source_sha256`로 내부 발행물과 연결한다. 같은 디렉터리의 `schema/public-manifest.schema.json`은 공개 필드를 제한하며 `judges`·`prompt_version`·`judgment_input_sha256`를 내보내지 않는다.

따라서 작업서의 “judges 확인”은 위 내부 manifest 관측으로 충족하고, 런타임에 공개 manifest에 없는 judges를 필수로 요구하는 새 gate는 만들지 않는다. 현재 소비자도 judges를 요구하지 않는다. 공개 형식의 해시·scope·generation·행 재계산을 유지하며, judge 집합을 새로 검증하려면 생산자 공개 계약 변경이 선행되어야 한다. 그 생산 작업은 이번 범위가 아니다. 네트워크 공개 URL의 최신 응답은 이 초안에서 새로 조회하지 않았으므로 위 내부 generation이 지금 원격과 같다는 주장은 하지 않는다.

WTS 참고 경로(루트 `/home/better0101/projects/mytradingdesk/mytradingdesk/`):

- `apps/open-trading-api/api-gateway-go/handlers/market_calendar_import.go:21–56`: 백테스트와 같은 BASE URL·공개 JSON 형식·scope 정의.
- 같은 디렉터리 `market_calendar_import_reader.go:70–105`: 보존 번들·generation·행 proof 독립 replay. `wts_calendar.go:483–495`: `collectionStatus`가 sources의 valid를 verified로 표시하며 최근 시도·성공·오류를 노출.
- `apps/open-trading-api/strategy_builder/frontend/src/components/system/OfficialCalendarPanel.tsx`: `/system/status`의 “공식 달력”, 거래소/연도별 성공·미확인·오래됨 표시.
- 작업서가 예시로 든 `wts_official_projection.go`는 C1 projection 경로다. 이번 외부 import 참고의 주 진입점은 위 `market_calendar_import*.go`다. WTS `wts-calendar.json` 파일이나 WTS API를 백테스트의 upstream으로 삼지 않는다. 두 제품은 외부 번들을 각각 검증한다.

## 3. 최소 설계

### 3.1 신규 설치와 기존 설치

`producer::build`에서 `frozen-history.json`의 **정확한 파일 부재**만 허용한다. 권한 오류·JSON 파손·내용/slot/binding 해시 오류는 부재로 간주하지 않는다. `load_frozen` 및 frozen reader·freeze CLI의 검증 조건은 그대로 둔다.

| 입력 상황 | 발행 동작 |
|---|---|
| 원장 없음 + 동결 파일 없음 | frozen 초기 행은 0개로 시작하고 검증된 공개 번들 좌표만 발행한다. 빈 frozen 파일·가짜 binding은 생성하지 않는다. |
| 원장 있음, frozen을 필요로 하는 과거 공식 행 없음 + 동결 파일 없음 | 기존 비공식 US/지수 이력과 검증 가능한 retained import를 보존하고 공개 범위를 발행한다. `market-ledger.json` 존재만으로 신규 허용을 차단하지 않는다. |
| 유효한 동결 파일 있음 | 기존처럼 동결 행으로 시작한다. 기존 원장과 key `(market,venue,date)`로 중복을 막고 해당 이력의 proof·해결 창·종료 시각·미확인 상태를 보존한다. |
| 동결 파일 파손 또는 기존 원장에 동결로 보호해야 할 공식 과거 행이 있는데 archive 없음/좌표 누락 | candidate 발행 실패. 이전 state/원장 보존·오류 진단. 검증되지 않은 이력을 새 import로 위장하거나 조용히 삭제하지 않는다. |

기존 설치에서 archive를 삭제하는 작업은 없다. 신규/기존을 위한 환경 플래그·별도 원장 버전·새 추상 계층도 추가하지 않는다. 기존 원장의 읽기 오류는 계속 발행 실패다. snapshot 입력과 후보 쓰기는 기존 단일 core writer 범위를 유지한다.

### 3.2 수신·검증·원장·직접 소비자

`외부 public/v1 → core producer::refresh/install → import/bundles/<manifest-sha256> + state.json → build → market-ledger.json → Go/Rust 독립 replay → 날짜/세션 일정 진단 → 기존 화면` 순서를 유지한다.

- BASE URL은 `https://raw.githubusercontent.com/Fentanest/WorklazyTools/market-calendar-data/public/v1/`를 유지한다. 로컬 생산자 디렉터리, broker, WTS runtime을 읽는 fallback은 추가하지 않는다.
- schema·generation 일치·정확한 파일 inventory·manifest/연도 파일 sha256·scope 포함/valid·원본 행 hash·내부 projection 재계산을 유지한다. 미국 양 거래소 불일치·미공표 예외·NXT after 정규화·KR 특별일·slot/시간대 규칙을 바꾸지 않는다.
- 불변 번들을 먼저 저장하고 후보 원장을 만든 뒤 state와 원장을 기존 atomic write 경로로 발행한다. 두 파일 사이 crash/mismatch는 reader가 미확인으로 막고 다음 성공 회차에 복구한다. 이 작업을 이유로 별도 transaction 저장소를 만들지 않는다.
- `generation_id` 문자열 하나만으로 동일 본을 판정하지 않는다. 실제 manifest 바이트 해시와 현 state의 bundle identity를 대조한다. 같은 manifest를 받아도 원장 부재·발행 중단 복구에 필요한 build/replay를 생략하지 않는다. 기존 `downloaded_at` 유지 로직을 그대로 사용한다.
- 연도 파일 전체를 매번 재수신하는 현재 경로를 우선 유지한다. 대역폭 최적화·ETag·캐시 계층은 요구되지 않아 추가하지 않는다.
- Python `fetch`는 계속 다운로드 도구다. 이를 공식 원장 writer로 확장하지 않는다. 신규 설치 완료 경로는 **core 서비스의 첫 successful refresh**다. 사용자가 수동 fetch를 먼저 했어도 원장 발행·GET/readiness까지 확인한다.

### 3.3 “실시간”의 실행 계약

제안하는 고정 동작은 **서비스 시작 즉시 1회 + 각 refresh 종료 후 5분 간격**이다. 현재 네 시각의 배치와 시작 전용 12회 제한을 이 단순 반복으로 대체한다. 외부 생산자는 자기 발행 주기를 유지하고 백테스트는 생산자를 깨우거나 발행을 요청하지 않는다. 5분은 소비 측 확인 주기이며 HTTP 전송·검증 시간과 원격 전파 지연을 포함한 실시간 SLA로 주장하지 않는다.

기존 tokio loop 하나만 사용한다. 각 회차 실패도 state의 `last_attempt`를 기록하고 다음 5분 회차를 계속한다. 병렬 fetch·추가 OS daemon·서비스 재시작·새 env 옵션은 필요 없다. 기존 요청 timeout을 유지한다. 테스트는 가상 시계로 다음 회차 계산·성공/실패 지속성을 확인하며 실제 5분을 기다리지 않는다.

### 3.4 실패·신선도·상태

- timeout/DNS/HTTP/연도 해시 실패는 `current`와 마지막 원장을 보존한다. 다운로드를 다시 했다는 이유로 scope 유효 확인 시각이나 동일 본의 `downloaded_at`를 갱신하지 않는다.
- 검증 가능한 최신 manifest의 held/stale 하향은 연도 파일 수신 실패 전에 기록한다. 새 valid는 대응 번들 전체 검증·설치가 성공해야 하향을 해제한다. 빠진 scope는 이미 본 철회를 해제하지 않는다.
- 48시간 초과 경고·7일 초과 admission 제한을 유지한다. 과거 import는 현행 F1/F2의 **시장 현지 마지막 valid 확인일+7일 범위 및 기존 verified proof 재생 조건**에서만 기한 예외를 유지한다. published unknown·공급 범위 밖 날짜는 시간 경과만으로 verified가 되지 않는다. 동결 이력에는 신선도 만료를 새로 적용하지 않는다.
- 날짜별 row 오류는 해당 날짜 미확인, manifest/파일 묶음 무결성 오류는 후보 발행 실패로 유지한다. readiness 전체 행 집계가 일부 성공으로 가려지지 않게 한다.
- 백테스트 Rust의 기존 `calendar_reader.official_calendar` 진단에 `generation_id`, manifest hash, `last_attempt`, `last_success_download_at`, `last_error`, `sources`를 **추가**한다. Go는 `calendarReaderReadiness`에 `import_calendar` 진단을 추가하고 `official_calendar`의 기존 `legacy-c1/deprecated` 의미·필드는 유지한다. Go import 진단은 `market_calendar_import.go`의 독립 replay 결과를 사용한다. sources는 `(venue/year)`별 validity·마지막 유효 확인·미공표/사유·기존 규칙으로 계산한 신선도 상태를 보여 주되 admission을 대신하지 않는다. Rust·Go가 같은 공유 입력에서 같은 의미로 계산하고 기존 필드를 제거하지 않는다. 집계 중 단순 파일 존재를 성공으로 표시하지 않는다.
- WTS와 대응: valid 수신 결과는 WTS `verified/성공`, held는 `미확인`, stale/만료는 `오래됨/미확인`으로 해석한다. 수신 실패와 마지막 유효 본 사용 가능 여부는 따로 남긴다. WTS sources의 성공만으로 백테스트 저장 허용을 판정하지 않는다.

### 3.5 미공급 날짜와 봉 계약

이번 실제 지원 범위는 공개 파일에 있는 2026/2027 좌표다. 2025 이전 신규 달력 행은 만들지 않고 absence/미확인을 API에 남긴다. 주말·평일 계산, 공급자 거래 유무, KRX→NXT 복제 등으로 공백을 메우지 않는다. W/M/Y 공급자 행은 달력 마감·거래일 구성 증명과 무관하게 저장·사용하며, 계산상 closed 가시성은 BT-DEGATE C1 시각표를 따른다.

`docs/project-contracts.md`의 **2026-09-14 이전 확정 KRX 봉을 달력 보존 범위와 무관하게 사용하는 기존 허용**은 유지한다. 따라서 “2025 데이터는 전부 무조건 차단”도 잘못된 확장이다. 새 설치에서 달력 부재는 저장·기간봉 사용 거부 사유가 아니며, 기존 적격 확정 봉·동결 이력으로 이미 허용되는 실행을 이 작업이 새로 막지 않는다. LS/KIS 원천·정산 시각·오염 봉·재적재·정식 봉 입력 보호는 변경하지 않는다.

## 4. 구현 단위·검사·역할

총괄 정본화 후 새 발주에서 구현자·통합 담당을 확정한다. 아래는 순서와 소유 범위 제안이며 이 초안 작성자가 다른 작업을 발주하지 않는다. 구현 Sol, 결과 정식 검수 Sonnet(교차), 계획 검토 Astra, 감사·정본·반영 판정은 총괄이다. 각 묶음은 고정 커밋으로 제출한다.

| 단위 | 파일 범위·변경 | 최소 검사와 완료 조건 |
|---|---|---|
| W1 발행 부트스트랩 | `apps/open-trading-api/core-engine-rust/src/official_calendar/import/producer.rs`, 인접 `import/tests.rs`·필요한 테스트 하위 파일. 부재만 optional 처리·기존 이력 보호. | 새 시험 1: 실제 frozen 부재·원장 부재에서 install+Go/Rust replay용 출력, 동일 본 2회 발행의 key/proof/clock 안정성. 새 시험 2: 기존 mixed 원장+실제 유효 frozen 호환, archive 손상/삭제 거부를 같은 흐름에서 확인. 기존 roundtrip/retention 시험 재사용. |
| W2 주기 갱신·진단 | 같은 `producer.rs`의 next 실행·loop, Rust `official_calendar.rs` readiness, Go `handlers/market_calendar_import.go`의 진단 helper·`handlers/calendar_contract.go`의 `import_calendar` 연결·관련 진단 시험. proof 형식·변환기는 원칙상 수정하지 않음. | 기존 startup retry 시험을 새 5분 주기 규칙으로 교체: 성공/실패 모두 다음 회차·중단 회차 뒤 복구. 기존 held·만료·철회·cache 시험으로 진단을 대조. 새 대규모 조합 검사는 추가하지 않음. |
| W3 계약·첫 설치 문서 | §5의 네 문서와 `docs/deployment-runbook.md`, `CHANGELOG.md`·`docs/review-notes.md`·필요시 `docs/backlog.md`는 통합 담당 소유로 취합. | 신규 설치 절차의 생성물·writer·지원 연도·실패 안내·명령 실제 일치. 공개 패키지 문서 검사에 영향 있으면 해당 기존 검사만. |
| W4 격리 인수·증거 | 작업 기록/테스트 출력·캡처는 승인된 자기/검수 worktree의 작업 폴더. 제품 파일을 직접 수리하지 않는 인수 단계. | 아래 두 번의 시나리오, 직접 소비자 최소 검사, 전/후 캡처·진단. 실제 수집·운영 이관은 실행하지 않음. |

W1+W2가 안정화된 시점에 달력·원장 고위험 변경 묶음으로 검수하며 의존 후속을 쌓기 전에 결과를 회수한다. 미검수 **5개 세부 작업 또는 실질 추가+삭제 800줄 중 먼저 도달**하면 더 쌓지 않고 고정 후보 검수한다. 파일 수·커밋 수로 세부 작업 수를 계산하지 않는다. W3 정합·W4 증거를 포함한 최종 후보의 유효 판정을 총괄이 회수한다. 검수자가 구현자 시험 전체를 복제하지 않는다.

검사 선정(미래 실행 명령, 이 초안에서는 미실행):

```bash
cargo test --manifest-path apps/open-trading-api/core-engine-rust/Cargo.toml --bin core-engine-rust official_calendar::import:: -- --nocapture
```

위 필터는 기존 `import_accepts_shared_python_vectors_and_consumers`, `frozen_roundtrip_preserves_legacy_values_without_c1_or_binding`, `producer_switch_failure_retention_and_legacy_reconcile_guard`, F1/F2 보존·철회 시험을 포함한다. 새 시험도 같은 모듈에 둔다. 별도로 필터 밖 전체 Rust/TZ 검사를 반복하지 않는다.

Go 직접 소비자(작업 디렉터리 `apps/open-trading-api/api-gateway-go`):

```bash
go test -json ./handlers -run '^(TestCalendarImportReplayConsumers|TestImportF1PastFutureAndMidnight|TestImportF1RetainedReplayAndRevocation|TestImportF2StoppedScopeHorizon|TestImportF2PublishedUnknownStaysUnknown)$' -count=1
```

진단 필드 시험은 구현 때 실제 생성한 이름을 위 선택에 추가한다. 임의의 존재하지 않는 필터를 현재 실행 증거로 쓰지 않는다. Python converter와 fixture는 입력이 그대로면 기존 parity 증거를 재사용하고 수정하지 않는다. 코드상 cutoff/변환기 변경이 필요해지면 승인 범위와 입력표를 먼저 수정하고 Rust/Go/Python 공통 parity 검사를 선정한다.

격리 인수는 다음 두 실행만 기본으로 한다.

1. **빈 설치 1회**: 테스트의 공개 형식 mock 응답 또는 고정한 실제 공개 store 사본을 입력으로, 새 DataRoot에 동결/원장/binding 없이 수신→발행. KRX/NXT·US regular 표본의 Go/Rust replay, 합성 국장 봉의 기존 저장 진입 가드, 미공급 2025 일정의 미확인과 정상 공급자 봉 저장·사용 허용을 확인한다. `CALIMP_TEST_PUBLIC_STORE`·`CALIMP_TEST_EXPORT` seam을 재사용할 경우 현재 seam이 frozen 파일을 자동 쓰는 부분을 제거하여 **진짜 부재**를 검증해야 한다. 공개 공급 자체를 바꾸지 않는다.
2. **기존 설치 호환 1회**: 비식별·고정 mixed fixture에 유효 frozen+US/지수+retained import를 두고 전/후 행 key·proof·resolved windows/close·입력 파일 해시를 비교한다. 같은 본 재발행·실패 뒤 복구까지 이 시나리오에서 확인한다. 실제 운영 DataRoot에 설치하거나 이를 수동 고치지 않는다.

화면 증거의 위치를 혼동하지 않는다. “시스템 상태 → 공식 달력”은 현재 **WTS** `/system/status`의 화면이며 백테스트 frontend에는 해당 패널이 검색되지 않았다(검색 범위 `backtester/frontend`의 `.ts/.tsx`). WTS는 읽기 전용 전/후 캡처를 남겨 같은 scope의 이름·상태가 정합한지 비교한다. WTS 서버에 수집 POST를 보내거나 WTS UI를 신규 구현하지 않는다. 백테스트의 결과 증거는 **자기 격리 core `official_calendar`/gateway `import_calendar` 진단·날짜 GET·기존 데이터 관리 화면의 달력 오류 전/후**로 남긴다. WTS 사진을 백테스트 발행 성공의 단독 증거로 제출하지 않는다. 기존 Playwright와 브라우저 검증 절차를 재사용하며 추가 테스트 체계를 설치하지 않는다.

검사 기록은 `docs/agent-ops-guide.md` 방식으로 요구사항 A1…A6 ↔ 실제 원문 위치 ↔ 테스트 입력·해시 ↔ 명령·환경·종료 코드·양수 선택 건수·로그·캡처를 연결한다. 가능한 `agent_ops.py run-test`를 사용하고 새 실행/재사용/이월/대상 아님을 구분한다. 0건·미실행은 통과가 아니다. 이 계획 초안의 완료를 위해 제품 시험·브라우저·전체 빌드를 실행하지 않는다.

개인 환경 반영은 사용자의 현행 지시대로 변경 패키지 범위 검사·유효한 교차 검수·총괄 판정 뒤 지정 통합 담당이 맡는다. 실제 배포 이미지 출고 전 전체 검사는 기존 승인·`docs/deployment-runbook.md`·팀 최신 지시를 따른다. 이번 초안의 보존 커밋에는 전체 회귀·컨테이너 빌드를 붙이지 않는다.

## 5. 정확한 계약·공개 문서 개정안

아래는 **향후 구현 후보에서 적용할 원문**이다. 이 초안 커밋에서 계약 파일을 수정하지 않는다.

### 5.1 `docs/project-contracts.md` CALIMP 절 전체 대체

> 공식 달력은 worklazytools market-calendar의 공개 검증 번들(manifest와 연도별 달력)을 core-engine이 내려받아 공식 원장으로 투영한다. Go·Rust reader는 묶음·원본 행 해시·generation 및 원본→내부 변환 재계산을 검증하고 해당 행만 공식 일정 근거로 받는다. 오류는 해당 날짜 미확인으로 격리하며, 묶음 무결성 오류는 새 발행을 거부한다.
>
> 새 설치는 검증된 외부 번들만으로 공개 범위를 발행한다. 2026-01-01 이전의 동결 이력·C1 원장·binding 사본은 신규 설치의 발행 전제가 아니다. 기존 설치의 동결 proof와 비공식 이력은 원래 검증·보존 규칙을 유지한다. 동결 파일이 있으면 내용 해시·이관 시각·원 binding 식별·slot 계약을 검증하며 파손을 부재로 처리하지 않는다. 기존 공식 과거 행에 필요한 동결 proof가 없으면 발행을 거부하고 이전 원장을 보존한다. 이관 도구는 운영 원장을 덮어쓰지 않는다. 동결에는 신선도 만료를 적용하지 않는다.
>
> core-engine은 시작 즉시, 각 갱신 종료 후 5분마다 공개 manifest를 확인하고 검증한 번들을 반영한다. 실패 시 마지막 검증본과 실패 진단을 보존하고 다음 회차에 재시도한다. scope별 마지막 valid 확인 후 48시간 초과는 경고, 오늘·미래의 7일 초과와 held/stale는 미확인이다. 과거 import 보존은 기존 F1/F2의 시장 현지 마지막 valid 확인일+7일 범위 및 원 proof 재생 조건에 한하며, 최신 철회는 보존보다 우선한다. 미국 한쪽 거래소 연간 근거 미공표는 기존 증거를 동반한 예외만 허용한다.
>
> 공개 공급 범위 밖 날짜는 새 달력 근거로 생성·추정하지 않는다. 필요한 달력이 미확인이어도 정상 공급자 봉의 저장·기간봉 사용·백테스트를 허용한다. 이미 확정된 봉의 기존 사용 허용 계약은 변경하지 않는다. 공급자 OHLCV·수신 시각은 보존하며 달력은 표시·진단으로만 사용한다. 이전 reader 원복에는 그 reader가 지원하는 형식의 자료 묶음도 필요하다. 세부 형식은 `apps/open-trading-api/contracts/official-calendar-v1.md`를 따른다. — Codx

### 5.2 `apps/open-trading-api/contracts/official-calendar-v1.md`

P2의 proof kind·canonical hash·frozen cutoff·행별 검증 본문은 유지한다. P3 절의 시작부터 `import NXT authority does not need C1 binding.`까지를 다음으로 교체한다.

> The core integrity worker owns public import and ledger publication. It fetches at startup and repeats five minutes after each completed attempt, including failures. New installations publish validated public import rows without requiring a frozen archive, a C1 ledger or a historical binding. Only an absent frozen file is optional; a present invalid archive remains an error. Existing historical official rows still require their validated frozen records, and existing non-official history is retained with its original evidence. No empty archive or synthetic binding is created. The old C1/rule reconciliation and gateway/Python automatic collectors remain stopped. Both Go and Rust independently replay external bytes and projections; import NXT authority does not need C1 binding.

같은 절 끝에 추가할 문안:

> The upstream public format is `public/v1/manifest.json` plus the declared `calendar-YYYY.json` arrays, mechanically exported from the producer's internal JSONL publication. Public v1 does not carry judges or prompt metadata. The consumer validates the supported public envelope, exact inventory, byte hashes, generation, scope authority and recomputed row projections; internal judge metadata is not a new runtime admission requirement. Unsupported or missing dates remain unverified. The existing import cutoff is 20260101; publishing earlier years requires a separately reviewed consumer extension as well as producer evidence. Diagnostic sources and refresh results never grant date or session authority.

P3-F1 본문은 그대로 두고 §3.4의 F2 과거 horizon 제한을 명시한다. wire schema·slot/session JSON·fixture 생성물을 이번 계획 때문에 변경하지 않는다.

### 5.3 `README.md`

“첫 실행 전제”의 시장 달력 bullet 전체 대체:

> - **시장 달력**: core-engine이 worklazytools market-calendar의 공개 검증 번들을 자동으로 받아 공식 달력을 준비합니다. 새 설치에 과거 원장·동결 이력 사본은 필요하지 않습니다. 현재 공개 연도와 준비 확인 방법은 [빈 설치의 공식 달력 준비](#빈-설치의-공식-달력-준비)를 따릅니다. 필요한 날짜·세션이 미확인이어도 정상 공급자 봉은 저장·사용합니다.

“빈 설치의 공식 달력 준비” 절 전체(다음 “조회 키 변경” 절 전까지) 대체:

> core-engine은 시작 즉시 외부 공개 번들을 받고, 각 시도 종료 후 5분마다 다시 확인합니다. 신규 설치는 `frozen-history.json`이나 이전 C1 이력 사본 없이 공개 범위를 발행합니다. 최초 수신에 실패하면 준비 전 상태를 유지하며 다음 회차에 재시도합니다.
>
> 이 문서 갱신 시 확인한 생산자 공개 대상은 2026·2027년입니다. 거래소·연도별 포함 여부와 유효성은 실제 받은 manifest가 정합니다. 미공급 연도나 미확인 날짜를 추정하지 않습니다. 외부 범위가 valid여도 개별 날짜·세션이 미확인이면 그 근거가 필요한 저장·기간 판정은 허용하지 않습니다.
>
> 선택적으로 번들을 미리 내려받으려면 다음 명령을 사용합니다. `SHARED_DATA_DIR`를 바꿨으면 `./data/shared`를 그 경로로 바꿉니다.
>
> `python3 scripts/market_calendar_import.py fetch --store ./data/shared/market-calendar/import`
>
> 이 명령은 검증 번들과 다운로드 상태만 준비합니다. 공식 원장은 실행 중인 core-engine이 자신의 갱신 회차에서 발행합니다. fetch 성공·파일 존재·컨테이너 기동만으로 준비 완료를 판단하지 마십시오. core `/health/ready`의 `calendar_reader.official_calendar`와 gateway `/api/health`의 `calendar_reader.import_calendar`에서 발행 상태·최근 시도·오류를 확인하고, gateway `/api/market-calendar?market=kr&venue=krx&date=YYYYMMDD`에서 실제 대상 날짜의 proof kind·허용 여부·미확인 사유를 확인합니다. NXT는 `venue=nxt`, 미국은 `market=us&venue=regular`로 확인합니다.
>
> 네트워크 실패 시 마지막 검증본은 보존하지만 유효 기간·scope 철회·날짜별 미확인은 계속 적용됩니다. 기존 설치의 동결 이력은 유지하십시오. 동결 파일의 파손이나 기존 공식 이력의 근거 누락은 복구가 필요한 오류이며 빈 파일로 대체하지 마십시오. C1 이력의 별도 동결 이관은 기존 설치 관리자용 절차로, 새 설치의 준비 단계가 아닙니다.

공개 README에서 제외되는 내부 운영 런북 링크를 다시 넣지 않는다. 이미지 다운로드·기동 절차는 기존 공개 설치 절차를 사용하고 이 문단에서 새로운 CLI를 만들지 않는다.

### 5.4 `docs/public-deploy.md` “시장 달력” 문단 대체

> 공식 달력은 core-engine이 worklazytools market-calendar의 공개 검증 번들로 자동 준비합니다. 새 설치에 동결 이력이나 이전 운영자의 원장 사본은 필요하지 않습니다. 정본은 README 「빈 설치의 공식 달력 준비」입니다. 기동 직후 첫 수신·발행과 실제 대상 날짜의 달력 허용 여부를 확인하십시오. 수동 fetch는 다운로드만 수행합니다. 미공급 날짜·실패·만료·scope 철회는 미확인 상태로 표시되며 정상 공급자 봉 저장·사용은 허용됩니다. 기존 설치의 동결 이력·번들·원장·백업은 보존하고, 파손된 증거를 빈 파일로 바꾸지 마십시오.

### 5.5 `docs/deployment-runbook.md` 동시 정합

P3 절의 네 시각/시작 12회 재시도 문장은 “startup and five minutes after each completed attempt, including failures”로 바꾼다. `Before enabling this image, prepare ... Without a valid archive ...` 문단은 다음으로 대체하고 뒤의 과거 보존·철회·rollback 가드는 유지한다.

> A new installation with no historical official rows publishes the validated external bundle without a frozen archive. An existing installation retains and validates its frozen history and all required original evidence. Missing or corrupt evidence for existing historical official rows still blocks replacement publication; do not force transition with an empty archive. Frozen official records remain limited to dates before 20260101, and the current import reader admits dates from 20260101 onward. Legacy P2 migration is an existing-installation procedure, not a bootstrap prerequisite for a new installation.

P2→P3 절에는 그 절이 **기존 C1 운영 이력의 이관 전용**이라는 범위 주석을 추가한다. 기존 새 설치와 기존 설치 rollback은 다르다: 새 설치에서 구 mandatory-frozen 이미지로 돌아가면 발행 불가가 재발할 수 있다. 이전 이미지와 그 이미지에 적합한 백업 자료 묶음으로 복구하는 기존 원칙을 유지한다. 이번 작업에서 archive를 지우거나 C1 binding을 재발급하지 않는다.

## 6. 위험과 처리

| 위험 | 처리·종료 기준 |
|---|---|
| optional archive가 손상을 정상 부재로 숨김 | 정확한 NotFound만 optional. 기존 공식 과거 행 검사는 남기고 현재 오류를 실패로 검증한다. |
| 매 5분 갱신의 원장 재발행·읽기 경합 | 기존 단일 loop·immutable bundle·atomic write·cache 무효화 사용. 같은 본 재발행의 key/proof 안정성·중간 불일치 거부·다음 회차 복구 확인. 일반 transaction 프레임워크는 만들지 않음. |
| 실패 시 보존이 held 철회를 덮음 | `record_manifest` 선행 하향·기존 F1/F2 시험 유지. 이전 본으로의 자동 낙관 승격 금지. |
| 상태 “성공”과 날짜 사용 가능 혼동 | 수신 결과·scope 신선도·날짜 admission 분리, WTS sources와 의미만 정합. 일정 상태는 진단이며 정상 공급자 봉 저장을 막지 않음. |
| 실제 시간과 오래된 fixture 시각 혼합 | 공개 사본 generation·수신 시각·테스트 now를 고정해 기록. 실제 시각으로 만료된 표본을 현재 valid라고 보고하지 않음. |
| 다른 열린 작업·WTS와 충돌 | 기준 5628f568에만 초안 작성. 구현 발주 시 최신 main·dirty·열린 소유 범위를 다시 확인하고 공유 파일 소유자는 총괄이 지정. WTS·생산자 파일 수정은 하지 않음. |

## 7. 사용자 결정·총괄 검토에 남기는 사항

새 설치의 동결 전제 제거·외부 일정 직접 소비·미공급 날짜 미확인은 작업서로 확정되어 재질문하지 않는다. 현 공개 범위를 대상으로 하는 구현을 막는 추가 사용자 결정은 없다.

Astra/총괄은 **고정 5분 확인 주기**, **archive 부재 허용의 기존 이력 보호**, **공개 v1에는 judges가 없다는 전제 보정**, **WTS 전/후 화면은 비교 증거이며 백테스트 성공 증거를 별도로 남긴다는 점**을 기술 검토한다. 5분이라는 구체값은 이번 초안의 제안이며 사용자 발언의 직접 인용값이 아니다. 새로운 runtime judge gate나 WTS 화면 이식이 필요하다고 판단하면 그 부분만 별도 범위로 결정한다.

2025 데이터 백테스트 허용은 기존 봉 계약에 이미 있는 예외 범위까지 유지한다. “근거 없는 날짜도 경고 후 사용”이라는 새 허용은 이 계획에서 제안하지 않는다. 과거 연도까지 신규 수집/기간 판정 범위를 넓힐 우선순위와 필요한 시작 연도는 별도 생산자 작업을 발주할 때 사용자에게 정하면 된다.

## 8. worklazytools 생산자 후속 목록 — 이번 구현에 포함하지 않음

| 필요한 범위 | 생산자에게 필요한 공개 입력 |
|---|---|
| 실제 요청되는 2025 이하 연도 | KRX·NYSE·Nasdaq의 연도별 거래일/휴장일·조기 종료·특별 세션·시간대·근거·행별 unknown 사유. NXT는 실제 개장 전/후를 구분하고 다른 거래소 일정을 복제하지 않음. 필요한 시작 연도는 이번에 임의 확정하지 않음. |
| 같은 연도의 모든 소비 범위 | manifest의 files/year/hash·scope 포함/validity/확인 시각·evidence generation, 미국 미공표 예외는 명시 근거. 공개 `calendar-YYYY.json` 배열과 내부 JSONL/발행 원본 hash 연결. |
| 역사적 세션 변경 | 날짜별 유효 세션 창·특별 공지와 검증 가능한 범위, 불명확하면 unknown. 소비자가 평일 규칙으로 보충할 일이 없어야 함. |

과거 연도 공급 뒤에는 현재 소비자의 `20260101` 하한(§2의 Rust writer/reader·Go reader·Python CUTOVER)과 동결 이력 우선순위를 별도 검토해야 한다. **생산자에게 파일만 발행시키면 2025가 즉시 지원된다고 약속하지 않는다.** 이번은 현재 제공 범위의 빈 설치 차단 해소다. 과거 지원을 선제적으로 일반화하는 코드는 넣지 않는다.

## 9. 초안 작업의 검증·인계

- 수행: 프로젝트 규칙·지정 작업서·달력/봉 계약·직접 writer/reader·WTS/생산자 공개 변환 원문 읽기, 내부 manifest·선언 파일 두 개의 sha256/행 수/날짜 범위·8 scope 확인. 정형 확인은 Python 표준 라이브러리, exit 0.
- 재사용: RV-BT-FIRSTRUN B2의 새 설치 실패 재현. 제품 상태가 여전히 같은 필수 `load_frozen(root)?` 경로임을 원문 대조함. 재현 로그를 새 실행으로 표시하지 않음.
- 미실행: Rust/Go/Python 제품 시험·서비스 기동·네트워크 fetch·실제 화면 캡처·운영 변경·수집·구현·push·배포. 계획 문서 변경에 해당 제품 검사는 대상 아님이며 §4는 미래 구현의 검증 계획이다.
- 문서 확인: Python 정적 확인으로 끝 판정·코드펜스 짝·필수 범위 표기·참조 소스 10경로 존재·기준 HEAD 일치·제품 tracked 변경 없음을 확인(exit 0). 이 파일만 강제 stage한 뒤 `git diff --cached --check` 통과(exit 0), staged 변경은 계획서 1파일뿐임을 확인했다. 제품 동작 검증이나 정식 계획 검토를 대신하지 않는다.
- 제출: 이 파일만 `git add -f`한 보존 커밋. Astra 기술 검토·총괄 정본화·구현 발주·정식 결과 검수는 미완료이며 초안 제출과 구분한다.
- 서명: Codx

판정: 계획 초안 완료
