# N16-A0 정본 — 송신·실수신·첫 봉 저장 시각의 진단 기록

> 정본 v2, Codx 2026-09-09. r2 최소안+r3 세 교체 및 r5 시각 직렬화 명시를 반영하여 A0 한정 이견0. 전체 N16 기능의 정본/구현 완료를 뜻하지 않는다.
> 기준 HEAD `dfdde870829a38f72a7a1ae77d27f3b6be3fa3d4`. 착수 시 차이를 대조하고 새 문서커밋만 있으면 영향0 증거를 기록하여 재기준화한다.
> 소스 검토 기준 `7b944cb6ecccdc147828f6fbdf0d28d4fb275986`부터 실행 기준까지는 인계 문서3개만 변경됐다. 제품/검사/Compose diff0 재현은 `docs/jobs/archive/handoff-20260909/source-rebase.json`에 있다. 계약 본문은 동일하다.
> 첫 도구 행동은 PROJECT_RULES.md 전문 읽기. AGENTS.md와 수정할 모듈 헤더를 읽는다. 구현 SOL, 검수 Astra. 사용자 인계의 가장 작고 값싼 첫걸음을 독립 실행단위로 확정한 문서다.

> **재기준화 — 2026-09-09 (Claude). 기준 HEAD `dfdde870…` → `cb315fe27c05b725ef97770ca4826fc947a09343`.**
> 이 문서가 스스로 정한 조건("새 문서 커밋만 있으면 영향 0 증거를 기록하고 재기준화한다")을 그대로 적용했다.
> **영향 0 증거**: `git diff --name-only dfdde870..cb315fe2` → `CHANGELOG.md`·`docs/backlog.md` **두 파일뿐**.
> `git diff --name-only dfdde870..cb315fe2 -- apps/ scripts/ docker-compose.yml` → **0 행**(제품·검사·Compose 무변경).
> 그 커밋은 jobs 계획서 재기준화와 완료 문서 회수의 기록이며 **계약 본문에 영향이 없다.** 실행 문안은 그대로다.

## 1. 목적·권한·제외

ACK에 종목키가 없어도 우리가 보낸 등록의 identity와 실제 데이터 프레임으로 송신/수신 시각을 각각 알 수 있다. 첫 봉 쓰기 수락까지 분리해 읽기전용 진단으로 제공한다. 이를 complete/무체결/매수허용·차단 근거로 승격하지 않는다. legacy 봉/OHLCV/capture·source보정·구독/재접속·등록pacing·read deadline·정규화 정책을 바꾸지 않는다.

허용: `apps/open-trading-api/ls-market-feed/{observation.go,observation_test.go,wsmanager.go,candles.go,redisbus.go,main.go}` 및 같은 모듈의 필요한 observation fixture, CHANGELOG/구조도. `observation.go`와 테스트는 신규 제작 대상이다. gateway는 기존 회귀 실행만이며 소스 변경은 없다. generated 파일·운영 Redis/candle payload·원장·계좌/secret·실주문·새 broker 조회·feed외 제품 변경 금지.

N16-0/무손실증명/U11/C/D는 선행이 아니다. 초기 진단은 feed health JSON까지이며 새 화면 기능 완료라고 하지 않는다. fixture 근거 없는 TR은 unverified_payload로 남긴다.

## 2. 구현 계약

**범위는 feed 관측과 기존 feed health 응답이다.** 새 Rust reader·차트·워치봇 정책·Go 새 공개 API·D 캐시는 이 첫 단위에서 요구하지 않는다. health의 기존 envelope는 그대로 두고 optional `observation_schema=1`과 bounded `observations` 필드를 추가한다. 이 사실을 화면에서 소비하는 별도 작은 단위는 이후 N9 상태 UI 인수로 붙일 수 있다. 첫 단위의 “표시”는 읽기 가능한 진단 JSON과 사람이 이해할 로그를 뜻하며 새 UI 완료라고 보고하지 않는다.

> - **신원**: process boot UUID, socket generation 증가값, shard id, registration revision, Symbol 원천 identity, TR/channel. registration intent는 `SubscriptionsFor(Symbol,...)`에서 연결 정보를 만들며 `Sub.TrKey` 문자열을 임의 절단해 종목을 추정하지 않는다. 명부의 동일 symbol/TR 후보가 둘이면 ambiguous로 기록하고 어느 쪽도 성공 귀속하지 않는다.
> - **시각**: `write_started_at`, `write_completed_at`(WriteMessage 성공일 때만), `first_valid_received_at`, `first_candle_persist_accepted_at`, `ended_at`, `end_reason`. 값이 없으면 JSON null이다. 수신 성공과 송신 완료는 서로 다른 goroutine이라 first_receive가 write_completed보다 빠를 수 있다. 이를 오류로 버리거나 시각을 재정렬하지 않는다. 송신 전 intent identity를 준비하고 완료 여부만 갱신한다. 송신 성공은 등록 승인/수신 시작이라고 이름 붙이지 않는다.
> - **수신 검사**: 현재 connection의 등록 intent에 종목·채널이 일치하고 기존 normalizeTrade/Quote 및 가격·량/시간 sanity 검사를 통과한 데이터 프레임만 최초 시각을 한번 설정한다. quote는 별도 레코드이고 trade 저장시각을 채우지 않는다. ACK·JIF·VI·투자자 프레임은 transport 관측만 하며 이 세 시각의 trade 근거가 아니다. 유효 프레임 판단에 필요한 fixture가 없는 TR은 `unverified_payload`이고 성공으로 승격하지 않는다.
> - **저장 훅**: `candles.go` flush에서 현재 존재하는 Lua 결과 `append`/`update`를 확인했을 때만 성공 시각을 기록한다. `stale`, malformed result, redis.Nil, timeout/error는 저장 성공이 아니다. pipeline 성공은 candle flush 성공과 다르므로 따로 카운터만 기록한다. 원래 OHLCV·Lua 인자·LIST 키·legacy capture 값·flush 순서는 변경하지 않는다. 관측 context를 PublishTick→Observe→flush에 전달하거나 동등하게 원 호출 identity를 보존하며, 글로벌 “현재 shard”를 callback 때 다시 조회하지 않는다.
**A0 시각 직렬화:** 모든 A0 시각 필드는 실제 사건의 UTC RFC3339Nano 문자열이며 값이 없으면 null이다. 내부 Go time.Time의 monotonic 성분은 프로세스 내 경과시간 판정에 보존하고 wire에 직렬화하지 않는다. 시각을 반올림하거나 first 시각을 재정렬하지 않는다. 후속0a/C1 bridge만 실제 인수 schema를 검증해 명시 단위로 변환한다.

**저장 신원**: observation context는 새 틱의 호출인자만이 아니라 해당 in-memory current bar와 그 flush snapshot에 결합한다. 현재 봉 생성 때 sidecar owner를 정하고 mutex 아래 snapshot과 함께 복사한다. prev flush는 prev의 owner, current flush는 current의 owner를 전달한다. sidecar는 Redis candle JSON에 직렬화하지 않으므로 기존 봉 payload는 불변이다. 같은 버킷에 서로 다른 generation/registration identity가 기여하면 sidecar owner는 mixed/unknown이며 어느 종목 세대의 first_candle_persist_accepted_at도 채우지 않는다. gapFillers에는 실제 체결 owner를 상속하지 않고 first-persist 근거에서 제외한다. old owner가 이미 계측 상한으로 제거됐으면 not_retained로 두며 새 owner로 대체하지 않는다. append/update 성공 중 **단일 owner가 확인되는 실제 체결 봉**만 그 owner의 최초 성공 시각을 채운다. 이는 해당 owner로 귀속 가능한 저장이 한 번 수락됐다는 사실이며, 전체 봉 완전성·그 이후 보존·writer fence의 증명이 아니다.

> - **성공의 뜻**: 이 필드는 **그 세대에서 candle 쓰기가 한 번 수락된 시각**이다. 봉 전체 완전성·그 뒤 계속 저장됨·재시작 뒤 보존됨의 증명이 아니다. 후속 eviction이나 stale writer overwrite 여부는 이 최소 계측으로 알 수 없음을 `evidence_grade=diagnostic_only`에 명시한다. 어떤 consumer도 이를 capture complete로 해석하지 않는다.
**종료**: serve 종료의 defer에서 실제 ctx cancel/read error에 대한 ended_at/end_reason을 기록한다. register의 WriteMessage 실패는 별도 write_error_at/write_error_kind로 기록하고 write_completed_at은 null로 둔다. A0는 이 실패를 이유로 기존 reader를 새로 닫거나 재접속하지 않는다. writer 실패를 reader 종료로 연결하는 수리는 N16-A/B의 별도 단위다. 재접속/정기 재구성은 새 generation이다. AddSymbols는 새 등록 record만 추가하고 기존 first 시각은 갱신하지 않는다. 옛 generation callback은 옛 record만 갱신한다. 종료 직전 시작한 쓰기의 callback이 뒤늦게 도착할 수 있으므로 종료 뒤 timestamp 자체를 모순이라고 폐기하지 않으며, 새로운 수신을 그 세대에 귀속시키지는 않는다.
> - **상한/복구**: 프로세스 메모리 관측이며 영구 원장을 새로 만들지 않는다. 현재 등록 record와 최근 닫힌 record만 보존하되 전체 **8MiB 추정 payload 상한 + health의 observation 추가 영역 256KiB 상한**을 둔다. 실제 사용 byte 산정은 직렬화 payload로 하고 map overhead는 구현 보고서에 별도 측정한다. 상세 query와 cap의 대상은 아래 health 선택 규약을 따른다. 가장 오래된 닫힌 record부터 제거하고 `dropped_records`를 올린다. active record가 상한을 넘으면 계측만 unavailable이며 feed를 중단하지 않는다. 재기동 후 이전 record는 `not_retained`이지 수신 실패 또는 정상 수신이 아니다.
> - **부하**: per-frame health JSON 생성·Redis write·로그는 금지한다. 최초 송신/수신/저장/종료 때 상태 변경만 하고 health 요청 때 bounded 직렬화한다. 최초/종료 진단 로그는 명시 identity와 시각/등급만 담고 token/raw payload/계좌는 넣지 않는다. 새 broker/Redis 영구 키 호출 예산은 0이다.

**health 선택 규약**: 세 health 경로 모두 기존 HTTP readiness/status 및 기존 필드를 유지한다. 기본 요청은 `observation_schema:1`과 bounded 요약(`active_records`, `closed_records`, `dropped_records`, `unavailable_records`)만 추가하고 종목 record 배열은 보내지 않는다. 상세는 `observations=1&market=<Symbol.Market>&codes=<comma-separated Shcode>`로 요청한다. market은 현 명부의 `kospi`, `kosdaq`, `us-nasdaq`, `us-nyse`, `us-amex`만 허용하고 codes는 trim·중복제거 뒤1~20개이며 대소문자 정규화는 현 Symbol 정규형을 따른다. 선택 종목에 대응하는 모든 TR/channel·보존 세대를 명시 identity와 함께 반환하며, 축이 다르면 별도 record다. 단순 ticker로 임의 축/거래소를 고르지 않는다. 해당 identity가 없으면 per-code not_observed/not_retained를 명시한다. 불량 상세 query는 observation_status=invalid_query와 빈 observations를 추가하되 기존 health HTTP코드/readiness를 변경하지 않는다. 정상 상세 응답은 record identity와 generation으로 안정 정렬하고 최대20종목과 **observation 추가영역 256KiB**에서 자른다. 기존 health 필드는 잘라내지 않으며 상세가 잘리면 truncated=true와 matched/returned count를 준다. 이 상세 cap은 기존 payload 전체가256KiB라는 주장이 아니다.

최소 완료 검사는 세 개의 신규 테스트 묶음으로 충분하다(제작 대상):

1. `TestObservationFactsSeparateSentReceivedPersisted`: 키 없는 ACK·송신 성공·quote-only·trade·pipeline실패/candle성공·pipeline성공/candle실패·stale/invalid Lua 결과를 주어 세 시각이 각각 맞는 사건에서만 채워짐을 검사한다. 이벤트 시계는 주입해 receive-before-write-complete도 포함한다.
2. `TestObservationGenerationLifecycle`: 동일 종목 반복·AddSymbols·ctx cancel·writer 실패·구신 callback 중첩·프로세스 초기화·응답 truncation에서 신원이 섞이거나 first 시각이 이동하지 않음을 검사한다.
3. `TestObservationLeavesCandleAndCorrectionUnchanged`: 동일 보존 tick fixture를 관측 on/off에 흘려 candle Lua 입력/직렬화 OHLCV·capture/source와 기존 Go correction 선택 결과가 동일함을 검사한다. 즉 “계측 추가”가 값 선택을 바꾸지 않았음을 직접 증명한다.

구 세대 A의 current 봉 첫 flush 실패 → 재접속 B의 첫 틱 → A prev flush 성공/B current flush 실패: B의 first_persist는 null, A의 최초 성공만 기록된다. 같은 분 A/B 섞임과 긴 gap filler 성공은 누구의 first_persist도 새로 채우지 않는다. 다음 단일-owner 실제 봉이 성공하면 해당 owner만 채워진다.

테스트2의 writer 실패는 오류facts만 추가되고 reader/재접속 동작은 관측 on/off 동일함을 확인한다. 상한은 record 변경 전후 직렬화크기 delta를 반영하며 늦은callback이 폐기record를 부활시키지 않는다. 기본health 요약은 count만 읽고 per-frame JSON을 만들지 않는다.

세 테스트와 기존 feed 8개/gateway4개 표본, race 검사(관측 패키지/해당 테스트 범위), 격리 health payload 상한 실측으로 작업 중 검증을 끝낸다. 기존 전용 feed health 접근권한은 그대로 유지한다. 배포는 feed build context와 실제 배포 도구 인수 계약을 따른다. **이 정도의 bounded 진단은 N16-0 무체결 producer나 N13 U11이 없어도 구현 가능하다.** 위 시간/용량 숫자는 채택 가능한 기술 기본값이며 운영 실측값이 아니다.

## 3. 검증과 발행

### 작업 중

feed cwd에서 새 테스트 목록을 `go test -list '^TestObservation'`으로 확인하고 아래 세 최상위 테스트가 실제 선택됨을 기록한다.
```sh
go test ./... -run '^TestObservation(FactsSeparateSentReceivedPersisted|GenerationLifecycle|LeavesCandleAndCorrectionUnchanged)$' -count=1 -v
go test -race ./... -run '^TestObservation' -count=1
```
세대/실패/prev·filler·mixed반례는 §2와 같다. 실제 correction 비교는 Go gateway의 기존 fixture 결과와 봉 payload 불변을 함께 대조하며 feed 테스트에서 없는 gateway 패키지를 import하지 않는다.
기존8개 feed와4개 gateway 표본은 모 계획 §10의 실제명령으로 실행한다. 시간fixture는 `UTC`, `Asia/Seoul`, `America/New_York`, `Pacific/Kiritimati`에서 같은값으로 확인한다. 8MiB 계측payload/256KiB 추가health영역 상한과 기존readiness HTTP불변을 격리서버에서 측정한다. map overhead는 payload와 구별해 보고한다. 실 broker·Redis영구키 추가 호출은0이어야 한다.

### 커밋 직전

`scripts/validate-all.sh --full`와 `scripts/tz-matrix-test.sh all --strict` 각1회 원출력/exit를 기록한다. 실패는 원상태를 숨기지 말고 집중수리/미실행잔여단계를 구분한다. 코드 헤더에 결과/기각사유, CHANGELOG는 Codx 서명, 구조도는 관측모듈 역할만 남긴다. gitignored 계획/보고서는 커밋하지 않는다.

### 검수

Astra가 구현자 표본 및 지정 race/오귀속/상한/구readiness 반례를 재현한다. 전체재실행 금지. 기존 봉/소스선택 값이 변하면 계측만의 작업이 아니므로 수리한다.

### 배포

변경build context는 ls-market-feed 하나다. 발주자는 실제 commit SHA·원/후 image ID·revision·latest·정본config·rollback집합을 고정한다. 정본 docker-compose.yml 단독, 검증은 별도 verify 프로젝트. `scripts/deploy-compose.sh --check`/`--verify` 원결과를 남긴다. 현verify의 전13이미지동일HEAD 충돌은 서비스별 immutableimage·정본config·선택env·health·기존봉/등록/연결 수치 대조를 **명시 대체검증**으로 기록한다. 실제 core/gateway image/revision불변 및 NXT ready를 확인하면 cutover 재발행 불필요 사유를 적는다. reader를 편승교체하지 않는다.

feed 재기동은 실제수신 중단을 동반하므로 기존재접속/소켓상한/정본기동값을 보존하고, 재기동 뒤 health상세의 송신/수신/저장 시각을 본다. 거래가 없는 시점의 null은 정상미관측이며 실패라고 단정하지 않는다. 운영 OHLCV가 완전해졌다는 주장은 금지한다. 코드검수 후 구체 발주명령/시점을 고정해 배포한다.

## 4. 인수

r3의 '세 문구 반영 시 A0 한정 이견0' 판정을 채택했다. 모 계획 v4도 동일 문구로 갱신했다. 이후 전체 wire/C요구표/D예산은 모 계획 §11을 이어가며 A0를 그 전체 완료로 기록하지 않는다.
