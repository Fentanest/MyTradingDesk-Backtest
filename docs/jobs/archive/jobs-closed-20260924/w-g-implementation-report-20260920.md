# W-G 구현 보고 — N14-G store bundle adapter + 요청 단위 generation 인수

- 기준 커밋: `c778939dfb8b1df48726e69ab40a1d41fd80bd8d`
- 작업 공간/브랜치: `.worktrees/w-g` / `w-g`
- W-G 제출 커밋: `5cfe57f7a06aa23befb38f9edeb082613416c481`
- W-G-b 기준/제출 커밋: `5cfe57f7a06aa23befb38f9edeb082613416c481` / `d2cd499d08ba3a5876b773cbe66d58955b9809d4`
- push·main 변경·배포: 하지 않음
- 실제 키·계좌·운영 데이터·`.env`: 읽거나 사용하지 않음. 모든 신규 검사는 가상 키와 `t.TempDir()` 격리 저장소만 사용함.

## W-G 구현 결과

1. `Deps.PortfolioGeneration`과 요청 단위 `Acquire`/release 계약을 추가했다. 요청은 하나의 read lease에서 service, snapshot, overview, refresh, pricing contract/settings, known accounts, automation store와 generation identity를 함께 인수한다. 공개는 기존 요청을 drain하고 내구 active-generation pointer를 먼저 발행한 뒤 같은 임계구역에서 전체 bundle을 바꾼다.
2. snapshot v1/v2, overview fast/daily, automation, pricing override/fingerprint, audit/idempotency, service/knownAccounts/refresh를 candidate root에 구성하는 adapter를 추가했다. v1은 원문과 물리 경로를 유지하고 논리 alias manifest로 읽으며, v2와 override/overview는 새 ref로 변환한다. audit/idempotency bytes와 digest는 재작성하지 않는다.
3. snapshot·overview·refresh·pricing·automation writer에 generation admission을 연결했다. bundle lease를 이미 소유한 내부 경로만 `*Pinned` API를 사용하고, 은퇴 store의 지연 writer는 공개 후 거절된다.
4. 회전 상태기는 WAL 끝부분 복구, 모든 내구 phase 재개, generation pointer schema, compatible-forward 공개를 지원한다. Copying 변경은 WAL fsync 뒤 old apply, replay 뒤 old/candidate LSN 일치 시에만 Ready로 간다.
5. pricing fingerprint는 `sha256:<hex>`로 통일했다. 일치하는 구형 무접두사 metadata만 원자적으로 정규화하며, 다른 키는 기존처럼 write-lock 상태를 유지한다.

## W-G-b — 검수 차단 4건 수리

1. portfolio page의 history/performance와 public performance, pricing settings/projection/mutation을 요청당 한 `PortfolioGenerationHandle`로 묶었다. refresh, 표시 계좌 선택, snapshot/history, TWR, pricing revision/settings가 같은 generation을 사용하며 비동기 fast refresh도 별도 handle을 인수한다.
2. candidate 준비가 `portfolio/capture-intents`, `portfolio/automation/days`와 그 참조 필드를 새 account ref/generation으로 변환하고 automation state/ledger를 함께 복사한다. 연속 회전에서는 현재 manifest의 논리 alias를 원천으로 해 v1 원문·물리 경로를 보존하고 첫 new-ref v2의 `BreakBefore`를 유지한다.
3. 실제 writer payload를 `AdmitGenerationMutation` → WAL fsync → old apply → candidate replay에 연결했다. runtime manager가 Copying 이후 request drain, replay, durable pointer와 bundle swap을 소유한다. 재시작은 active pointer를 publication truth로 삼으며 compatible-forward도 현재 active root에서 export한 뒤 durable/runtime bundle을 함께 교체한다.
4. 실제 HTTP projection/selection/TWR, Copying 중 실제 pricing/snapshot write, phase별 재시작, state/pointer/WAL의 fsync·rename·dir-fsync 실패, v1 bytes/alias/`BreakBefore`, forward 후 write 보존, 은퇴 refresh `Fetch=0` 반례를 집중 검사에 추가했다.

## W-IJ 착수 입력 — bundle 인수 계약 API

### 요청 API

```go
handle, release, err := deps.PortfolioGeneration.Acquire(ctx)
if err != nil { /* 503 또는 요청별 오류 */ }
defer release()
```

`Acquire`의 반환 handle은 다음 필드를 한 generation으로 고정한다.

```go
type PortfolioGenerationHandle struct {
    Generation      portfolio.RotationGeneration
    DataRoot        string
    Service         *portfolio.Service
    Snapshots       *portfolio.Store
    Overview        *portfolio.OverviewStore
    Refresh         *portfolio.RefreshCoordinator
    PricingContract *pricing.Contract
    PricingSettings *pricing.Store
    KnownAccounts   map[string]string
    AutomationStore *portfolioAutomationStore
    AuditRoot       string
    Operator        *OperatorControl
}
```

- W-IJ는 요청 시작에서 정확히 한 번 `Acquire(ctx)`하고 projection, 표시 계좌 선택, snapshot/history, TWR, overview, pricing revision/settings를 모두 그 handle에서 읽는다. 이 구간에서 `deps.Portfolio*` 또는 `deps.Pricing*`를 다시 읽지 않는다.
- 같은 규칙의 현재 소비자는 portfolio page/overview, `/api/portfolio/performance`, `/api/portfolio/public-performance`, `/api/portfolio/pricing/settings`, `/api/portfolio/projection`, pricing PATCH/DELETE와 capture/automation writer다. 새 N13 selected-account/TWR/performance 소비자도 이 목록에 합류하며 별도 acquire나 legacy pointer 재조회는 금지한다.
- `KnownAccounts`는 acquire 시점에 같은 handle의 `Refresh.Latest()`에서 복제한 값이다. 호출자가 map을 변경해도 bundle 원본을 바꾸지 않는다.
- release는 idempotent하나 마지막 store 접근·응답 계산 뒤 즉시 호출해야 한다. release 뒤 handle/store를 보관하거나 비동기 작업으로 넘기지 않는다. 비동기 작업은 자기 수명에 맞는 새 handle을 acquire/release한다.
- `RefreshPinned`, `WritePinned`, `SetKnownAccountsPinned` 등 pinned API는 이미 해당 handle lease를 가진 내부 경로 전용이다. W-IJ의 일반 읽기에는 pinned API가 필요하지 않다.
- 현재 `handlers/pricing.go` projection은 이 규칙의 참조 구현이다. 최초 overview, pricing settings/revision, 마지막 generation/revision 일관성 확인을 모두 하나의 handle에서 수행한다.

### bundle 준비·공개 API

```go
bundle, err := deps.PortfolioGeneration.PrepareRotation(
    rotation, candidateRoot, candidateGeneration, mappings, newKey,
)
// PrepareRotation은 runtime binding → Prepared -> Copying → source copy → WAL replay 순서다.
err = deps.PortfolioGeneration.AdvanceRotation(rotation) // drain, Copying -> CatchingUp
err = deps.PortfolioGeneration.ReplayRotation(rotation)
err = deps.PortfolioGeneration.AdvanceRotation(rotation) // CatchingUp -> Ready
err = deps.PortfolioGeneration.PublishRotation(rotation, bundle)

// 재시작 때 이미 복사된 candidate를 다시 연결한다.
err = deps.PortfolioGeneration.BeginRotation(resumedRotation, bundle, mappings)

forwardBundle, err := deps.PortfolioGeneration.PublishForwardCompatibility(
    rotation, forwardRoot, forwardGeneration, forwardMappings, forwardKey,
)
```

- 신규 회전은 반드시 manager의 `PrepareRotation`을 사용한다. 이 API가 rotation/admission을 먼저 묶고 `Copying`을 내구화한 뒤 active root를 복사하므로 copy 시작부터 성공한 mutation은 단일 순번 WAL에 먼저 fsync된다. 독립 `PreparePortfolioGenerationBundle` 뒤 `BeginRotation`하는 옛 순서는 신규 회전 계약이 아니다.
- `BeginRotation`은 이미 복사된 candidate의 **재시작 연결 전용**이며 `Copying`·`CatchingUp`·`Ready`·pointer가 앞선 `Published`를 받는다. `CatchingUp` 이후에는 manager request drain도 복원해 공개 전 신규 요청을 열지 않는다.
- `PublishRotation`은 rotation이 `Ready`이거나 pointer 공개 뒤 state 저장만 실패한 `Published` 재개 상태이고, 현재 bundle이 durable old identity와 일치하며 candidate의 ID/selector/fingerprint/source-manifest identity가 일치할 때만 허용한다. durable pointer 발행 후 bundle 전체를 한 번에 교체한다.
- 공개 중 기존 request lease는 끝날 때까지 old bundle 전체를 보고, 신규 요청은 공개가 끝난 뒤 new bundle 전체만 본다.
- 공개 전/후 단순 writer는 `AdmitGeneration`, rotation 중 재생 가능한 writer는 `AdmitGenerationMutation(generationID, surface, oldRef, payload, fn)`으로 manager의 공개 임계구역과 WAL에 참여한다. automation `RunOnce`의 state/ledger도 wrapper를 사용하고 pricing patch는 입력 검증을 통과한 뒤에만 WAL에 들어간다. 은퇴 generation ID의 호출은 store mutex 진입 전에 실패한다.
- 호환 되돌림은 `PublishForwardCompatibility`가 request drain 안에서 현재 active root export → durable pointer → runtime bundle 교체를 모두 수행한다. pointer 성공 뒤 state 저장이 실패해도 pointer를 진실로 runtime을 따라잡고, **같은 generation·같은 `forwardRoot` 인자** 재시도는 이미 공개된 bundle을 재사용해 state만 보완한다. 이 복구 판정은 active-root 중복 거절보다 먼저 수행하며, 다른 root 재사용은 거절한다. old physical pointer는 다시 활성화하지 않는다.

### 저장소 adapter 계약

- `portfolio.PreparePortfolioGeneration(sourceRoot, candidateRoot, mappings, generation)`
  - v1 snapshot: 원문 bytes·옛 물리 ref 경로 보존, `account-ref-generation-manifest.json`의 논리 new ref → 물리 old ref alias.
  - v2 snapshot: 경로와 JSON `account_ref` 변환, 원본 보존, 동일 목적지의 내용 충돌 시 실패.
  - overview: `fast_balance.json`과 `daily_full.json`을 각각 변환하며 합치지 않음.
  - capture intent: 경로와 snapshot/input-generation 참조를 새 ref/generation으로 변환.
  - automation day: expected/accounts/capture-intent 참조와 input/configuration generation을 candidate 기준으로 다시 계산.
  - automation `state.json`/`ledger.jsonl`: byte 보존 복사(`.writer.lock` 제외). 신규 ledger 행은 내용 기반 `sha256:` `event_id`를 가지며, WAL replay는 후보 원장 전체에서 같은 ID를 찾아 이미 복사된 intent/result 행의 중복 적용을 거부한다. 기존 ID 없는 행은 replay 비교 때 같은 내용 해시를 메모리에서 계산하고 원문 파일은 재작성하지 않는다.
- `(*portfolio.Store).ReadLegacyV1(broker, logicalRef, scope, date)`는 manifest alias로 옛 물리 파일을 찾고 원래 identity를 검증한 뒤 원문 bytes를 반환한다.
- `pricing.PrepareGeneration(...)`은 sparse override 경로/JSON ref만 변환하고 effective revision을 유지하며, candidate fingerprint metadata에 generation ID와 opaque key selector를 묶는다.
- audit와 diagnostic write-audit 파일은 byte-for-byte candidate 복사 검사를 거친다. 실행 bundle의 `AuditRoot`/operator secret은 account-ref generation과 함께 바꾸지 않아 idempotency·scope digest를 재계산하지 않는다.
- Copying 중 승인 변경의 내구 순서는 `AccountRefRotation.AppendMutation`(단일 LSN WAL fsync → old apply), `ReplayOld`/`ReplayCandidate`, `Advance`이다. 공개 뒤 되돌림은 `PublishForwardCompatibility`로 새 호환 generation을 발행하며 old physical pointer 복귀는 거절한다.

## 검증

| 검사 | 원로그 | 선택/결과 | exit |
|---|---|---:|---:|
| `GOCACHE=/tmp/mtd-w-g-go-cache go test -json ./portfolio ./pricing ./handlers -run '^TestN14G' -count=1` | `/tmp/w-g-b-n14g.log` | 29 선택, 29 통과, 0 실패 | 0 |
| `GOCACHE=/tmp/mtd-w-g-go-cache go test -json ./portfolio ./pricing ./handlers -count=1` | `/tmp/w-g-b-go-packages.log` | 1,235 선택, 1,233 통과, 2 실패 | 1 |
| 위 패키지 검사에서 두 상속 실패만 `-skip '^(TestN160aProductionR05USColdWarmStale|TestN13U11Retained3mResponsesShowDateAndLimitDefect)$'` | `/tmp/w-g-b-go-packages-minus-inherited.log` | 1,233 선택, 1,233 통과, 0 실패 | 0 |
| 비채택 준비 실행: `c778939d` api-gateway archive에서 `GOCACHE=/tmp/mtd-w-g-go-cache go test -json ./portfolio ./pricing ./handlers -count=1` (`../order-guard-go` 추출 전) | `/tmp/w-g-b-baseline-preflight.log` | 0 선택, local replace target 부재 | 1 |
| 비채택 광범위 실행: 같은 명령 (`../order-guard-go`를 같은 SHA archive에서 추출 후) | `/tmp/w-g-b-baseline-preflight.log` | 516 선택, 423 통과, archive 밖 fixture 부재를 포함한 93 실패 | 1 |
| `c778939d`의 `apps/open-trading-api/api-gateway-go` archive에서 위 두 테스트를 한 정규식으로 실행 | `/tmp/w-g-b-baseline-inherited.log` | 2 선택, 0 통과, 같은 2 실패 | 1 |
| `git diff --check 5cfe57f7..HEAD` | `/tmp/w-g-b-diff-check.log` | 선택 수 해당 없음, 오류 없음 | 0 |

선택 수는 `go test -json`의 고유 `Action=run` test/subtest 수다. 각 채택 로그 첫 줄은 검사 대상 commit SHA와 source tree를 기록한다. 지정 패키지 원검사의 두 실패는 이번 diff가 건드리지 않은 병렬 검사기/fixture 영역이며 `c778939d` archive에서도 같은 두 테스트가 실패했다.

- `TestN160aProductionR05USColdWarmStale`: `market_intraday_evidence_test.go:155`, exact cache key `ls-overseas-chart|v9n15dfix|auto|AAPL|1m|all|1|19421|` 부재.
- `TestN13U11Retained3mResponsesShowDateAndLimitDefect`: `market_minute_today_test.go:139`, 추적 fixture `docs/jobs/archive/n13-rebuttal-20260907/u11-raw/000660-J-3m-130.json` 부재.

archive는 모듈의 `replace ../order-guard-go`를 충족하도록 같은 `c778939d`의 `apps/open-trading-api/order-guard-go`도 같은 임시 root에 풀었다. 최초 의존 모듈 누락 0건 선택과, archive 밖 repo fixture를 요구해 비교 근거로 쓸 수 없었던 광범위 사전 실행은 `/tmp/w-g-b-baseline-preflight.log`에 그대로 보존했고 판정에는 사용하지 않았다. 지정 두 테스트의 정규식 실행은 그 뒤 1회 수행했다.

집중 검사는 모든 durable phase close/restart, state/pointer/WAL fsync·rename·dir-fsync 실패, failed old apply replay, partial WAL tail, pointer publication truth, compatible-forward, v1 원문/물리 alias/`BreakBefore`, v2 충돌, capture intent/day 변환, overview mode 분리, automation bytes, fingerprint 정규화, Fetch 0, stale writer 거절, 공개 drain과 실제 HTTP projection/선택/TWR의 단일 generation 반례를 포함한다.

## 미확인·이월

- 위 두 기준/병렬 작업 실패 때문에 지시된 패키지 원명령 전체 PASS는 확인하지 못했다. 두 건 제외 결과는 전부 통과했다.
- `scripts/validate-all.sh --full`은 지시서의 작업별 검증 범위가 아니고 주 작업 공간의 W-R01d 검사기 수리와 합쳐진 최종 후보가 아니므로 실행하지 않았다. 통합 담당이 두 수정 묶음을 합친 후보에서 최종 gate를 실행해야 한다.
- 실제 키·실계좌 이관, 운영 CLI, 배포, 브라우저 검사는 범위 밖이며 실행하지 않았다.
- 이 보고서는 `docs/jobs/**` 규칙에 따라 커밋하지 않았다.

## W-G-c — 쓰기 유실 창·automation WAL·재개 경로

- 기준/제출 커밋: `d2cd499d08ba3a5876b773cbe66d58955b9809d4` / `22f43a13167931a038d62e23eff01623fb34e8a5`
- push·main 통합·배포: 하지 않음
- 실제 키·계좌·운영 데이터·`.env`: 읽거나 사용하지 않음. 신규·변경 검사는 가상 키와 `t.TempDir()` 격리 저장소만 사용함.

### 항목별 결과

1. **(3) 최초 copy와 forward의 쓰기 유실 창 제거**: `PortfolioGeneration.PrepareRotation`이 runtime rotation과 ref mapping을 먼저 묶고 `Copying`을 내구화한 뒤 active root를 복사한다. copy 중 승인 쓰기는 candidate 유무와 무관하게 WAL fsync → old apply 순서를 지키고, candidate 생성 직후 누적 WAL을 replay한다. forward는 manager의 write lease와 admission mutex 안에서 active root export → pointer → runtime swap을 수행해 export 뒤 성공 쓰기 창을 없앴다.
2. **(4) automation·pricing WAL 정합화**: `RunOnce`의 intent/result ledger와 state 쓰기를 `appendLedger`/`writeState` admission wrapper로 바꿨다. pricing patch는 account/row/patch 검증을 먼저 통과한 뒤에만 mutation을 WAL에 넣고 pinned apply에서 다시 검증한다.
3. **(5) 재개·pointer truth 복구**: `BeginRotation`은 복사된 candidate의 `Copying`·`CatchingUp`·`Ready`·`Published` 재연결을 허용하고 CatchingUp 이후 manager drain을 복원한다. compatible-forward는 pointer 성공/state 저장 실패 시 durable pointer를 기준으로 runtime bundle을 즉시 따라잡으며 같은 generation 재시도로 state를 보완한다.
4. **(6) 회귀 반례**: Prepare 반환 직후 pricing/snapshot 쓰기의 candidate 반영, 무효 patch WAL 미편입, automation `RunOnce` state/ledger candidate 반영, drain 중 실제 HTTP projection·선택 계좌 settings·숫자 TWR 3건, forward 시작 뒤 승인 쓰기 보존, export 뒤 stale writer 성공 거부, forward 공개 뒤 신규 쓰기 보존, CatchingUp/Ready 재시작, forward pointer 성공/state 실패 복구를 고정했다.
5. **(7) 기준 실패 증명**: `c778939d`의 api-gateway·`order-guard-go` 로컬 replace 모듈·`contracts` fixture를 같은 격리 archive에 풀고 `TestN160aProductionR05USColdWarmStale`만 실행했다. fixture 125행은 통과하고 155행 exact cache key 부재에서 실패해 후보와 같은 상속 결함임을 확인했다.

W-IJ 착수 API는 위 「bundle 준비·공개 API」에 갱신했다. 신규 회전은 `PrepareRotation`, 재시작은 `BeginRotation`, compatible-forward는 source export까지 소유하는 새 `PublishForwardCompatibility(rotation, forwardRoot, generation, mappings, key)`를 사용한다.

### W-G-c 검증

| 검사 | 원로그 | 선택/결과 | exit |
|---|---|---:|---:|
| `GOCACHE=/tmp/mtd-w-g-go-cache go test -json ./portfolio ./pricing ./handlers -run '^TestN14G' -count=1` | `/tmp/w-g-c-n14g.log` | 30 선택, 30 통과, 0 실패 | 0 |
| `GOCACHE=/tmp/mtd-w-g-go-cache go test -json ./portfolio ./pricing ./handlers -skip '^(TestN160aProductionR05USColdWarmStale|TestN13U11Retained3mResponsesShowDateAndLimitDefect)$' -count=1` | `/tmp/w-g-c-go-packages-minus-inherited.log` | 1,234 선택, 1,234 통과, 0 실패 | 0 |
| `c778939d` 격리 archive(api-gateway + local replace `order-guard-go` + `contracts`)에서 `GOCACHE=/tmp/mtd-w-g-go-cache go test -json ./handlers -run '^TestN160aProductionR05USColdWarmStale$' -count=1` | `/tmp/w-g-c-baseline-n160a.log` | 1 선택, 0 통과, 1 기대 실패(`market_intraday_evidence_test.go:155`) | 1 |
| `git diff --check d2cd499d08ba3a5876b773cbe66d58955b9809d4..22f43a13167931a038d62e23eff01623fb34e8a5` | `/tmp/w-g-c-diff-check.log` | 선택 수 해당 없음, 오류 없음 | 0 |

각 로그 첫 줄은 검사 대상 SHA다. 기준 archive 검사는 제품 통과 검사가 아니라 상속 실패 위치를 고정하는 증명이라 exit 1을 기대 결과로 보존했다.

### W-G-c 미확인·이월

- 지시대로 상속 2건을 제외한 3패키지 검사는 전부 통과했다. 제외한 `TestN160aProductionR05USColdWarmStale`은 이번에 기준 155행 동일 실패를 확인했으며, `TestN13U11Retained3mResponsesShowDateAndLimitDefect`는 W-G-b의 기준 fixture 부재 증거를 재사용하고 이번에는 재실행하지 않았다.
- `scripts/validate-all.sh --full`은 W-G-c 작업별 범위가 아니며 통합 후보도 아니므로 실행하지 않았다. 통합 담당이 합쳐진 후보에서 회수해야 한다.
- 실제 키·실계좌 이관, 운영 CLI, push·main 통합·배포·브라우저 검사는 범위 밖이라 실행하지 않았다.
- 보고서는 `docs/jobs/**` 규칙에 따라 커밋하지 않았다.

## W-G-d — forward 동일 인자 복구·복사/재생 원장 중복 수리

- 기준/제출 커밋: `22f43a13167931a038d62e23eff01623fb34e8a5` / `929f4836ea12ee85a383bcb8389596b4e2157644`
- push·main 통합·배포: 하지 않음
- 실제 키·계좌·운영 데이터·`.env`: 읽거나 사용하지 않음. 신규·변경 검사는 가상 키와 `t.TempDir()` 격리 저장소만 사용함.

### 항목별 결과

1. **forward 동일 인자 재시도**: durable pointer와 runtime bundle이 이미 요청 generation을 가리키고 `candidateRoot`가 active `DataRoot`와 같은 경우를 초기 root 중복 거절보다 먼저 복구한다. pointer 성공 뒤 `rotation-state.json` 저장 실패를 주입하고 같은 generation·key·mapping·`forwardRoot`로 재시도해 state 보완과 기존 공개 bundle 재사용을 확인했다.
2. **automation 원장 replay 멱등성**: ledger intent/result 행에 행 내용 기반 `sha256:` `event_id`를 기록한다. candidate replay는 마지막 행만 비교하지 않고 원장 전체를 잠금 안에서 검사해 같은 ID·같은 내용을 이미 가진 행을 no-op으로 처리하고, 같은 ID의 다른 내용·손상 행은 실패시킨다. 기존 ID 없는 행도 replay 비교 시 같은 방식으로 식별하되 원문 bytes는 재작성하지 않는다.
3. **복사/RunOnce 겹침 반례**: `PrepareRotation`이 Copying에 진입한 뒤 barrier로 실제 candidate copy를 보류하고 `RunOnce`의 intent A·result B와 관련 state/day WAL·old apply를 모두 완료한 다음 copy를 계속했다. 후보 ledger가 old와 byte-for-byte 같고 정확히 `intent → result` 2행이며 두 `event_id`가 비어 있지 않고 서로 다름을 확인해 `[A,B,A,B]` 회귀를 막았다.
4. **Published 재연결 권고 표본**: durable pointer가 Published인 상태에서 manager를 old bundle로 재구성하고 `BeginRotation` → `PublishRotation`으로 candidate bundle을 다시 연결해 새 계좌 ref와 generation이 노출됨을 확인했다.

W-IJ 착수 API는 위 「bundle 준비·공개 API」와 「저장소 adapter 계약」에 갱신했다. W-IJ는 forward state 보완 재시도에서 새 root를 만들지 말고 최초 호출의 동일 `forwardRoot`를 재사용해야 하며, automation ledger를 읽는 경우 `event_id`를 불투명 멱등 식별자로 보존해야 한다.

### W-G-d 검증

| 검사 | 원로그 | 선택/결과 | exit |
|---|---|---:|---:|
| `GOCACHE=/tmp/mtd-w-g-go-cache go test -json ./portfolio ./pricing ./handlers -run '^TestN14G' -count=1` | `/tmp/w-g-d-n14g.log` | 30 선택, 30 통과, 0 실패 | 0 |
| `GOCACHE=/tmp/mtd-w-g-go-cache go test -json ./portfolio ./pricing ./handlers -skip '^(TestN160aProductionR05USColdWarmStale|TestN13U11Retained3mResponsesShowDateAndLimitDefect)$' -count=1` | `/tmp/w-g-d-go-packages-minus-inherited.log` | 1,234 선택, 1,234 통과, 0 실패 | 0 |
| `git diff --check 22f43a13167931a038d62e23eff01623fb34e8a5..HEAD` | `/tmp/w-g-d-diff-check.log` | 선택 수 해당 없음, 오류 없음 | 0 |

각 로그 첫 줄은 검사 대상 제출 SHA `929f4836ea12ee85a383bcb8389596b4e2157644`다. 선택 수는 `go test -json`의 `Action=run` test/subtest 수다.

### W-G-d 미확인·이월

- 지시대로 상속 2건을 제외한 3패키지 검사는 전부 통과했다. 두 상속 실패 자체는 W-G-b/c 증거를 재사용했고 W-G-d에서는 재실행하지 않았다.
- `scripts/validate-all.sh --full`은 W-G-d 작업별 범위가 아니며 통합 후보도 아니므로 실행하지 않았다. 통합 담당이 합쳐진 후보에서 회수해야 한다.
- 실제 키·실계좌 이관, 운영 CLI, push·main 통합·배포·브라우저 검사는 범위 밖이라 실행하지 않았다.
- 보고서는 `docs/jobs/**` 규칙에 따라 커밋하지 않았다.
