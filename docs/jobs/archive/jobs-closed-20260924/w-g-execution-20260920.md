# W-G 실행 지시 — N14-G store bundle adapter + 요청 단위 generation 인수 · 2026-09-20

- 정본: 계획 v1.3 §3.2 T-G·§4 W-G(Astra 차단 5 반영: W-IJ보다 먼저 bundle 인수 계약 고정), N14 정본 §7.2 표·§7.3·§12.3 G행. 구현 허가 있음. 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: 선행 묶음 커밋 뒤 clean. 파일 소유: `api-gateway-go/portfolio/*store*.go`, `portfolio/key_rotation.go`, `pricing/store.go`, `portfolio/refresh.go`, `handlers/write_audit.go`, `handlers/portfolio_automation.go`, `handlers/portfolio_http.go`(Deps 배선), `handlers/pricing.go`의 **두 읽기(:363 `PortfolioRefresh.Latest()`, :407-416 `PricingSettings.*`)를 bundle 인수 handle로 바꾸는 부분만**. 표시용 추정 경로는 W-IJ 소유.
- 경로 기준: 짧은 Go 파일명은 `apps/open-trading-api/api-gateway-go/`(`handlers/pricing.go`·`handlers/portfolio_automation.go`·`handlers/write_audit.go`·`portfolio/overview_store.go`·`portfolio/refresh.go`).
- 현황: `key_rotation.go:69 OpenAccountRefRotation`, `:97 ResumeAccountRefRotation` 비테스트 호출자 0; writer들(`pricing/store.go:455`, `portfolio/store.go:47`, `overview_store.go:36`, `portfolio_automation.go:87,101`, `write_audit.go:29`, `refresh.go:121`) generation admission 미연결; fingerprint 형식 불일치(`key_rotation.go:36 sha256:` vs `pricing/store.go:109-119`).

- **병렬 실행 공간(2026-09-20 밤 지정)**: 주 작업 공간에서는 Sol W-R01d가 검사기·생성물을 수리 중이므로 이 묶음은 별도 worktree에서 작업한다: `git worktree add .worktrees/w-g -b w-g c778939d`(경로는 `.git/info/exclude`로 무시됨). 편집·테스트·커밋은 그 worktree·브랜치 `w-g`에서만. 빌드 산출물·임시 디렉터리·E2E 출력·포트는 작업별로 분리(기존 E2E 설정이 지원하는 환경변수·옵션만 사용, 없는 옵션 발명 금지; 분리 불가한 브라우저 검사는 보고에 적고 통합 단계로 이월). main 통합은 통합 담당이 뒤에 수행한다. 공통 문서(CHANGELOG·review-notes·backlog)는 수정하지 않는다.

## 바꿀 것
1. **요청 단위 bundle 인수 계약(먼저)**: 한 요청이 projection·holding snapshot·pricing settings·overview cache·selected accounts/TWR를 **같은 generation handle**로 읽는 API(예: `deps.PortfolioGeneration.Acquire(ctx) (Handle, release)`; handle은 lease를 잡고 각 store를 그 세대에서 읽음). `pricing.go`의 두 읽기를 handle 경유로 교체(동작 의미 불변).
2. §7.2 표의 9표면 adapter: override(경로+JSON ref 변환), fingerprint(세대별 selector, 평시 mismatch 쓰기 차단 유지, `sha256:` 형식 통일), snapshots v2(변환·원본 보존, 같은 날 상충 금액은 Ready 실패), snapshots v1(**원문 bytes·물리 경로 보존**, manifest로 논리→물리 매핑), overview fast/daily(두 mode 합치지 않음), automation state/ledger(admission 참여), audit/idempotency(**불변, digest 재작성 금지**), `Service.refKey·PricingSettings·knownAccounts·RefreshCoordinator`(동일 bundle 구성·교체), N13 선택 계좌/TWR.
3. §7.3 상태기계 `Prepared→Copying→CatchingUp→Ready→Published→Retiring`: 요청은 lease 뒤 store mutex; Copying 중 승인 변경은 단일 순번 WAL fsync 뒤 옛 store 적용(dual-write 기각); 진행 중 요청 drain; 같은 LSN Ready; 공개는 단일 내구 active-generation pointer(`fsync→rename→dir fsync`); **publish 뒤 rollback은 옛 포인터 복귀가 아니라 compatible-forward 전진**. 중간 실패 뒤 재개.
4. 가상 키·격리 store 검증만. **실제 키·계좌 이관·운영 CLI·비밀 읽기 없음.**

## 검증
- Go `^TestN14G` 확장: 각 상태에서 kill/failure/restart, 중간 실패 재개, writer/reader 세대 불일치 0(공개 중 세대 전환 시 한 요청이 옛 세대 전체 또는 새 세대 전체만 봄), v1 원문 보존, 전진 rollback, Fetch 호출 0; **통합 반례**: projection·계좌 선택·TWR 이력이 같은 세대를 읽음.
- `go test ./portfolio ./pricing ./handlers` PASS, `git diff --check`.

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-g-implementation-report-20260920.md`(bundle 계약 API 명세 포함 — W-IJ 착수 입력). 이 묶음의 **제품·테스트·설정 파일만** 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지).

## 추가 항목 W-G-b — 검수 차단 4건 수리 (브랜치 `w-g`, 별도 커밋)

- 배경(Astra `task-mu9w9j4n-my7hzq`, Claude 판정 **차단 채택** — 저장 데이터·TWR 정확성 영역): `5cfe57f7`은 handle·rotation 골격은 있으나 (1) 요청 전체 동일 세대 보장 미완, (2) 9표면 중 N13 이력·복구 자료 누락, (3) WAL·복구·전진 rollback이 실행 bundle과 미연결, (4) 14 PASS가 장애·통합 범위를 증명하지 않음.
- 바꿀 것:
  1. **동일 세대 보장**: `handlers/portfolio_page.go:269·:116`이 overview 뒤 별도 `deps.PortfolioSnapshots`로 이력·성과 원장을 읽는 경로를 같은 handle 경유로 교체(요청 시작에 Acquire → 모든 읽기 handle → release). N13 소비 경로(선택 계좌·TWR·성과 페이지) 전부 목록화해 handle로 통일.
  2. **후보 복사 범위**: `portfolio/generation_store.go:60`의 복사 대상에 `portfolio/automation/days`·`portfolio/capture-intents`(그리고 `capture_day.go:359`가 의존하는 날짜별 등록 원장 전부)를 포함. v1 legacy 판정(`portfolio/store.go:88·:266`)이 새 ref 물리 디렉터리만 검색해 `BreakBefore`를 잃는 문제: manifest의 논리→물리 매핑으로 v1 원문을 회전 뒤에도 찾도록.
  3. **WAL 연결·복구·전진 rollback**: `AdmitGeneration`(`portfolio_http.go:165`)이 Copying/CatchingUp 중 승인 변경을 `AppendMutation`(단일 순번 WAL fsync) 뒤 옛 store에 적용하고 `ReplayCandidate`로 후보에 반영(현재 비테스트 호출자 0). 두 manager의 lease를 하나로 묶어 rotation의 CatchingUp이 실제 admission을 닫게. **공개 실패 복구**: pointer 기록 뒤 state 저장 실패(`key_rotation.go:311`·`portfolio_http.go:217`) 시 재시작/재시도에서 pointer를 진실로 보고 manager bundle을 따라잡게(Published 상태에서 Ready 조건에 막히지 않게). **전진 rollback**: `PublishForwardCompatibility`(`key_rotation.go:331`)가 pointer만 바꾸지 않고 실행 bundle drain·export·교체까지 수행; 후보 준비는 고정 `deps.DataRoot`가 아니라 **현재 active root**에서 복사(`portfolio_http.go:310`).
  4. **검사 보강**: `^TestN14G`에 각 phase에서 kill·fsync 실패·rename 실패 주입 뒤 재개, HTTP projection·계좌 선택·TWR 페이지가 publish 도중 **옛 세대 전체 또는 새 세대 전체만** 보는 통합 반례(빈 콜백 아님), v1 원문 보존과 `BreakBefore` 유지, 전진 rollback 뒤 새 쓰기 보존, Fetch 0. 원로그에 대상 SHA·소스 digest 기록(권고 반영).
- 바꾸지 말 것: 실제 키·계좌 이관·운영 CLI·비밀(가상 키·격리 store만), audit/idempotency digest.
- 검증: `go test ./portfolio ./pricing ./handlers`(기존 2 실패는 기준에서도 실패함을 `git archive c778939d` 사본에서 1회 실행해 증명 — Astra 미확인 항목), `git diff --check`. 원로그 `/tmp/w-g-b-*.log`.
- 보고: 보고서에 「W-G-b」 절 + **W-IJ 착수 입력용 계약 API 명세(handle 수명·필드·N13 소비 경로 목록)** 갱신. 브랜치 `w-g` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-G-c — 2차 검수 차단 수리: 쓰기 유실 창·automation WAL·재개 경로 (브랜치 `w-g`, 별도 커밋)

- 배경(Astra 2차 `task-mu9xmocs-rleps1`, Claude 판정 **차단 채택** — §7.3 실행·복구 계약 미충족): 1차 ①②(동일 세대·복사 범위·BreakBefore)는 해소. 남은 것: (3) **쓰기 유실 창** — Prepare는 read lease만 잡고 rotation 미연결/Prepared 상태의 쓰기는 WAL 없이 옛 store에만 적용되어 `Prepare 반환 → 정상 쓰기 1건 → Copying → 공개`에서 그 쓰기가 후보에서 빠짐(LSN 비교로 검출 불가); forward는 export된 bundle을 받은 **뒤** drain하므로 `forward 준비 → 현재 세대 쓰기 → forward 공개` 사이 변경 미보존(`portfolio_http.go:249`·`:442`). (4) automation `RunOnce`가 `appendLedgerPinned`·`writeStatePinned`를 직접 호출해 WAL 우회(`portfolio_automation.go:307·318·350·380·383`); pricing 연결은 patch 검증 **전에** WAL 기록 → 무효 patch가 내구 WAL에 들어가 replay를 막음(`pricing/store.go:237·254`, `key_rotation.go:265`). (5) CatchingUp에서 재시작 시 `BeginRotation`이 Prepared/Copying만 허용해 명세 API로 재개 불가(`portfolio_http.go:226·343·369`); forward pointer 성공·state 저장 실패 뒤 manager active가 이전 candidate에 남아 재시도가 identity 검사에 막힘(`key_rotation.go:354`, `portfolio_http.go:454`). (6) 검사: export 이후 쓰기·forward 이후 신규 쓰기 미검증, drain 중 HTTP 1건뿐, TWR 수치는 helper. (7) 상속 실패 증명: `TestN160aProductionR05USColdWarmStale`은 기준 archive에서 fixture 누락(125행)으로 먼저 실패해 후보의 캐시 키 실패(155행)와 동일 결함 증거가 아님.
- 바꿀 것: (3) rotation 바인딩과 WAL 기록을 **Prepare 시점**부터 시작(또는 바인딩 뒤에 복사 시작)해 최초 복사~공개 사이 모든 승인 쓰기를 WAL→후보 replay로 포착; forward는 **drain 잠금 안에서 export→교체**하여 쓰기 공백 0. (4) automation `RunOnce`의 ledger/state 쓰기를 admission·WAL wrapper 경유로 교체; patch는 **검증 통과 후에만** WAL 기록(거절 입력은 WAL 미편입). (5) `BeginRotation`/재개 API가 CatchingUp(및 Ready) 상태 복원을 허용; forward의 pointer-truth 복구를 정상 공개와 동일하게(pointer가 진실, manager active를 따라잡기). (6) 테스트 추가: Prepare 직후 쓰기 1건이 공개 후보에 존재, export 이후·forward 이후 쓰기 보존, drain 중 HTTP 다건(projection·계좌 선택·TWR 수치), CatchingUp 재시작 재개, forward pointer 성공·state 실패 복구, 무효 patch가 WAL에 없음, automation RunOnce 변경이 후보에 반영. (7) 기준 archive에 contracts fixture·로컬 replace 모듈을 갖춘 격리 사본에서 `TestN160a…`를 재실행해 기준 실패 지점을 155행 캐시 키로 증명(불가하면 미확인으로 두고 backlog).
- 검증: `^TestN14G` 전체 + 3패키지(상속 2건 제외), `git diff --check`. 원로그 `/tmp/w-g-c-*.log`(첫 줄 SHA).
- 보고·커밋: 보고서 「W-G-c」 절 + W-IJ 계약 API 갱신, 브랜치 `w-g` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-G-d — 3차 검수 차단 2건 수리: forward 동일 인자 재시도·복사/재생 겹침 원장 중복 (브랜치 `w-g`, 별도 커밋)

- 배경(Astra 3차 `task-mu9yhgop-d62367`, Claude 판정 **차단 채택** — 저장 원장 정확성): 2차 차단 5건 전부 해소(비차단). 신규 2건: (1) forward pointer 성공·state 실패 뒤 **같은 `forwardRoot`로 재시도**하면 `portfolio_http.go:539`의 `candidateRoot == g.active.DataRoot` 검사에서 거절되어 `:544` state 복구 분기에 도달 못 함(테스트는 서로 다른 `t.TempDir()`로 재시도해 은폐). (2) `portfolio_http.go:264`가 admission 잠금을 풀고 복사하는 동안 `RunOnce`가 intent A·result B를 WAL→old ledger에 기록 → `generation_store.go:74`가 이미 `[A,B]`인 ledger를 후보에 복사 → replay가 A·B를 다시 적용 → `portfolio_automation.go:151`이 마지막 행만 비교해 후보가 `[A,B,A,B]`; old/candidate 최종 LSN이 같아 Ready 검사도 미검출(테스트는 `PrepareRotation` 뒤에 `RunOnce`라 겹침 미검사).
- 바꿀 것: (1) 이미 공개된 동일 generation·root의 state 복구를 초기 경로 거절보다 **먼저** 처리(같은 인자 재시도 = 복구 경로), 동일 인자 재사용 실패 주입 테스트. (2) 복사본과 WAL replay의 경계를 일관되게: 복사 시점의 old ledger LSN(또는 행 해시)을 후보 manifest에 기록하고 replay는 **그 LSN 이후 항목만** 적용하거나, 원장 행에 멱등 식별자(intent/result id)를 두어 중복 적용을 거부; 복사 중 A·B 기록을 완료시킨 뒤 공개 후보의 행 수·순서·중복 부재를 검증하는 테스트(복사와 RunOnce를 barrier로 겹치게). 권고: Published 상태 manager 재연결 통합 표본 추가.
- 검증: `^TestN14G` 전체 + 3패키지(상속 2 제외), `git diff --check`. 원로그 `/tmp/w-g-d-*.log`(첫 줄 SHA).
- 보고·커밋: 보고서 「W-G-d」 절 + W-IJ 계약 API 갱신, 브랜치 `w-g` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.
