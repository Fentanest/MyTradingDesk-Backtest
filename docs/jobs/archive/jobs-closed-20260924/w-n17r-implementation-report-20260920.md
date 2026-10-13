# W-N17R 구현 보고 — 2026-09-20

## 대상·격리

- 작업 ID/브랜치/worktree: `W-N17R` / `w-n17r` / `/home/better0101/projects/mytradingdesk/.worktrees/w-n17r`
- 기준: `f49e511c63100d161dce6f2f8e02f548eb57bae2`
- 대상: `ls-market-feed` writer authority의 Redis root/active/commit 경계, 실제 Redis 반례, `validate-all` 게이트.
- 격리 Redis: `redis:7-alpine`, 컨테이너 `mtd-test-redis-n17r` (`6cbaa5f0ed22`), `127.0.0.1:6390`, 테스트 DB `15`, URL `redis://127.0.0.1:6390/15`만 사용했다. 운영 컨테이너/6379 및 `.env`에는 접근하지 않았고 `FLUSHDB`를 실행하지 않았다.
- 종료 전 DB 15 `DBSIZE=0` 확인 뒤 `docker rm -f mtd-test-redis-n17r` exit 0. 후속 `docker ps -a --filter name=^/mtd-test-redis-n17r$` 결과가 비어 컨테이너 정리를 확인했다.

## 구현·발견 결함

1. **퇴역 token 오분류(기존 결함, 변경 전 재현).** 유일 field를 `HDEL`하면 active hash 자체가 사라져 `TYPE=none`이 되는데 commit Lua가 이를 `authority_unavailable`로 돌렸다. 변경 전 실제 Redis 실행은 `TestWriterAuthorityDurabilityActivationAndAtomicCommit`에서 기대 `rejected_retired`, 실제 `authority_unavailable: none`으로 실패했다. 최소 수리: active의 정상 부재(`none`)는 token 불일치 분기로 보내 `rejected_retired`로 분류하고, 다른 타입은 계속 `authority_unavailable`로 거부한다.
2. **동시 activation 다승 가능(기존 결함, 코드/신규 반례로 확인).** 기존 activation Lua는 같은 sink를 무조건 `HSET`해 경합 token이 차례로 모두 성공할 수 있었다. 최소 수리: 현재 token이 없을 때만 설정하고, 동일 token은 멱등 성공, 다른 token은 conflict로 거부하는 CAS로 바꿨다.
3. **timeout-after-exec 자동 replay 위험(기존 결함, 의존 코드와 신규 반례로 확인).** go-redis v9.7.0 기본 `MaxRetries=3`이 mutating Lua를 투명 재실행할 수 있었다. 최소 수리: 일반 feed Redis client는 유지하고 `WriterAuthority` 전용 client 복제본만 retry 0으로 열며, 권위 tick commit은 그 client를 사용한다. timeout-after-exec는 `commit_unknown`으로 끝나고 같은 호출 경로가 자동 재실행되지 않는다.
4. 실제 Redis 반례를 추가했다: retired writer, timeout-after-exec/재시도 fail-closed, 새 owner 뒤 늦은 tick·gap callback, root/active/snapshot WRONGTYPE, 같은 sink token 2개의 동시 activation 1승, Redis authority key 소실 뒤 writer 재개방 시 epoch 회전·old token 미재설치·counter 단조성, quiesce 뒤 old token 거부.
5. `scripts/check-writer-authority.sh`를 추가하고 `scripts/validate-all.sh`에 연결했다. 테스트별 terminal 판정과 선택/종결/SKIP/go-test exit를 출력하며 선택 0, 종결 수 불일치, SKIP, go-test 실패를 모두 비통과로 처리한다. `REDIS_TEST_URL` 미설정+SKIP은 명시적으로 「미확인」 exit 1이다.

## 계약 경계

- Redis 없이 고정되는 계약: 명시 초기화만 원장 생성, schema/namespace/counter 초기값, 중복 초기화가 기존 원장을 교체하지 않음(`TestWriterAuthorityRequiresExplicitInitialization`).
- 실제 Redis가 필요한 계약: epoch/root CAS와 readback, sink token activation/retirement, snapshot+양 Pub/Sub 원자 commit, commit-unknown, WRONGTYPE 사전 거부, 동시 activation, 늦은 callback/flush fence, Redis authority state 소실 뒤 epoch 회전, quiesce. 미설정 실행에서 이 항목들은 통과가 아니라 미확인이다.

## 검증

| 검사·환경 | 선택/결과 | exit | 판정 |
|---|---:|---:|---|
| 변경 전, `env -u REDIS_TEST_URL ... go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` | top-level 3, PASS 1, SKIP 2 | 0 | 기준 상태: Redis 경계 미확인 |
| 변경 전, 격리 Redis로 같은 명령 | top-level 3, PASS 2, FAIL 1, SKIP 0 | 1 | 퇴역 token 오분류 재현 |
| 최종, `REDIS_TEST_URL=redis://127.0.0.1:6390/15 ... go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` | top-level 8 전부 PASS; 하위 포함 선택/종결 11/11, SKIP 0 | 0 | 통과 |
| 최종 gate, `... bash scripts/check-writer-authority.sh` | selected 11, completed 11, skipped 0, go-test exit 0 | 0 | 통과 |
| 미설정 대조 gate, `env -u REDIS_TEST_URL ... bash scripts/check-writer-authority.sh` | selected 11, completed 11, skipped 9, 내부 go-test exit 0 | 1 | 「미확인」으로 올바르게 차단 |
| 선택 race, 격리 Redis, `go test -race -p 1 ./... -run '^TestWriterAuthority' -count=1` | package 1 PASS | 0 | 통과 |
| feed 전체, 격리 Redis, `go test ./...` | package 1 PASS | 0 | 통과 (8.299s) |
| `bash -n scripts/check-writer-authority.sh scripts/validate-all.sh` | 2 scripts | 0 | 통과 |

첫 미설정 시도 1회는 기본 Go cache가 sandbox에서 read-only라 테스트 선택 전 exit 1이었다. 제품 결함과 분리하고 `/tmp/mtd-w-n17r-go-build`, `/tmp/mtd-w-n17r-go-mod`를 지정해 위 결과를 새로 실행했다. 병렬 구현 브랜치의 범위 검사만 수행했으며 통합 후보의 `validate-all --full`은 통합 담당 단계로 이월한다.

## 상태·미확인

- 커밋: `f52792a0` (`w-n17r`, `writer authority Redis 경계 검증을 강화한다`). push/main 통합/배포는 하지 않았다.
- 실제 Redis 프로세스를 테스트 중 강제 재시작한 것은 아니다. 제품 반례는 authority root/active 두 키의 소실과 writer 재개방을 사용해 데이터 소실 후 epoch 회전 경계를 검증했다. 컨테이너 lifecycle은 격리 인스턴스 생성·정리로 별도 확인했다.
- Astra 독립 검수, Claude 최종 판정, 통합 후보 `validate-all --full`, push/배포는 미수행이다.

## W-N17R-b — epoch 유지 재개방 시 stale token 복구

### 대상·수리 방식

- 기준/결과: `f52792a0`에서 시작해 브랜치 `w-n17r`에 별도 커밋 `e644dba6`(`재개방 시 stale writer token을 복구한다`)을 만들었다. push·main 통합·배포는 하지 않았고 `docs/jobs/**`는 커밋하지 않았다.
- **수리 방식 (a)**를 선택했다. 안정 inode의 ledger lock을 새 프로세스가 획득하면 같은 namespace를 쓰는 이전 프로세스는 더는 살아 있을 수 없으므로, 재개방 때만 Redis root epoch를 재확인하는 Lua에서 active hash의 `현재 namespace + ":"` token을 원자적으로 제거한다. 다른 namespace token은 남겨 activation conflict를 유지한다.
- 이 정리는 `OpenWriterAuthority`에서만 실행한다. 평상시 `EnsureReady`에는 실행하지 않아 현재 프로세스의 live token을 지우지 않으며, 기존 activation CAS의 동일 token 멱등·다른 token conflict와 CAS loser의 발급 반복 없는 종료 계약을 보존한다.
- 신규 반례는 old token Activate 뒤 `WriterAuthority.Close`를 부르지 않고 lock/client descriptor만 해제해 비정상 프로세스 종료를 모사했다. 같은 ledger·Redis 재개방의 새 token은 Activate에 성공하고 old token commit은 `rejected_retired`였으며, 함께 남긴 다른 namespace token은 삭제되지 않고 새 activation을 conflict로 거부했다.
- commit-unknown 반례는 상위 go-redis hook 결과가 아니라 실제 TCP command write를 계수한다. Redis가 Lua를 실행한 응답을 연결 wrapper가 읽어 폐기한 뒤 timeout을 반환했고, side effect 존재·transport write 1회·timeout 1회·후속 자동 replay 없음까지 확인했다.
- `validate-all.sh`의 도움말/헤더와 `docs/verification-guide.md`에 `--baseline`과 `--full` 모두 N17 실제 Redis 게이트를 실행하며 격리 `REDIS_TEST_URL`이 없으면 미확인이라는 점을 명시했다.

### 격리·정리

- 격리 Redis는 `redis:7-alpine`, 컨테이너 `mtd-test-redis-n17rb`(`843e777d8aaa`), `127.0.0.1:6393`, DB `15`, `REDIS_TEST_URL=redis://127.0.0.1:6393/15`만 사용했다. 운영 Redis·6379·`FLUSHDB`·`.env`에는 접근하지 않았다.
- 종료 전 DB 15 `DBSIZE=0` 확인 후 `docker rm -f mtd-test-redis-n17rb`를 실행했고, 같은 이름의 잔존 컨테이너가 없음을 확인했다. 원로그: `/tmp/w-n17r-b-redis-cleanup.log`, exit 0.
- 모든 Go 검사는 `GOCACHE=/tmp/mtd-w-n17r-go-build`, `GOMODCACHE=/tmp/mtd-w-n17r-go-mod`를 사용했다.

### 검증

| 검사·명령 | 선택 수·결과 | exit | 원로그 |
|---|---:|---:|---|
| 수리 전 신규 반례, `go test -p 1 ./... -run '^TestWriterAuthorityReopenWithRetainedEpochRecoversStaleToken$' -count=1 -v` | top-level 1, FAIL 1(동일 namespace old token conflict 재현) | 1 | `/tmp/w-n17r-b-before-fix.log` |
| 핵심 반례, `go test -p 1 ./... -run '^(TestWriterAuthorityReopenWithRetainedEpochRecoversStaleToken\|TestWriterAuthorityCommitUnknownDoesNotReplay)$' -count=1 -v` | top-level 2, PASS 2, SKIP 0 | 0 | `/tmp/w-n17r-b-focused.log` |
| writer authority 전체, `go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` | top-level 9(기존 8+신규 1) 전부 PASS; 하위 포함 12/12, SKIP 0 | 0 | `/tmp/w-n17r-b-writer-authority.log` |
| N17 게이트, `bash scripts/check-writer-authority.sh` | selected/completed 12/12, skipped 0, 내부 go-test exit 0 | 0 | `/tmp/w-n17r-b-gate.log` |
| feed 전체, `go test ./... -count=1` | package 1 PASS | 0 | `/tmp/w-n17r-b-feed.log` |
| feed 전체 race, `go test -race ./... -count=1` | package 1 PASS | 0 | `/tmp/w-n17r-b-feed-race.log` |
| 정적 검사, `bash -n scripts/check-writer-authority.sh scripts/validate-all.sh`; `bash scripts/validate-all.sh --help`; `git diff --check` | script 2 + help 1 + diff 1 통과 | 0 | `/tmp/w-n17r-b-static.log` |

### 상태·미확인

- 커밋 `e644dba6417b4d3a0778aaa37c6aace9eb6db1e1` 이후 worktree는 clean이다.
- 통합 후보의 `validate-all --baseline`/`--full`은 실행하지 않았다. 이번 필수 범위인 feed 전체와 race, N17 실제 Redis 게이트는 새 실행했고, 통합 전체 검사는 통합 담당 단계로 이월한다.
- 실제 OOM/SIGKILL 자체는 실행하지 않았고, 테스트에서 `Close` 없이 kernel descriptor를 해제하고 Redis root/active를 유지해 그 이후 재개방 상태를 재현했다.
- Astra 독립 재검수, Claude 최종 판정, main 통합, push, 배포는 미수행이다.

## W-N17R-c — 종료 경합 수리

### 대상·수리

- 기준/결과: `e644dba6417b4d3a0778aaa37c6aace9eb6db1e1`에서 시작해 브랜치 `w-n17r`에 별도 커밋 `f2ae1e08bbd2318a801d3ad5dbb78bea3f68e7ff`(`writer authority 종료 경합을 막는다`)을 만들었다. 제품/테스트 3파일만 커밋했고 `docs/jobs/**`는 스테이징하지 않았다. push·main 통합·배포는 하지 않았다.
- `WriterAuthority.Close`는 `transition` write lock을 먼저 획득해 진행 중 activation/retirement/recovery와 authorized commit을 기다린다. 그 잠금 아래에서 `closed=true`·`ready=false`로 새 작업을 차단하고, authority 전용 Redis client를 닫은 뒤 안정 inode의 flock을 해제한다.
- `Feed`가 시작한 현재·이전 재연결 세대의 shard top-level goroutine을 하나의 wait group으로 추적한다. 종료 시 `rebuildMu` 아래 `stopping=true`로 새 `/reconnect`/일일 rebuild의 `Add`를 차단하고 현재 세대를 취소한 뒤 최대 5초 기다린다. `feed.run`의 defer가 이 drain을 마친 뒤 반환하므로 `main`의 deferred authority `Close`보다 먼저 실행된다. 시간 초과는 로그로 남기고 프로세스 종료를 무한 대기시키지 않는다.
- 신규 barrier 반례는 activation Lua를 명시 로드한 다음 실제 command write 직전에서 전송을 멈췄다. 수리 전에는 activation 완료 전에 새 `Open`이 flock을 얻어 실패했고, 수리 후에는 barrier가 열릴 때까지 `Close`의 closed 표시·flock 해제·반환이 모두 일어나지 않았다. activation 완료와 `Close` 뒤 재개방은 같은 namespace의 옛 token을 제거했다.
- commit-unknown 검사는 `authorizedTickCommitScript.Load`로 commit Lua를 명시 로드한 뒤 socket timeout과 EOF를 각각 주입했다. 기본 retry client 대조군은 각 오류에서 실제 command write 2회를 관찰했고, authority 전용 `MaxRetries=0` 경로는 write 1회·`commit_unknown`으로 끝나 자동 replay하지 않았다.
- 복구 Lua는 commit 경로와 분리해 직접 실행했다. root WRONGTYPE(`hash`), active WRONGTYPE(`string`), root epoch 불일치(`epoch`)가 각각 `authority_unavailable`을 반환하고 기존 active token/WRONGTYPE sentinel을 변경하지 않음을 확인했다.

### 격리·정리

- 격리 Redis는 `redis:7-alpine`, 컨테이너 `mtd-test-redis-n17rc`(`0557689bc8ae`), `127.0.0.1:6395`, DB `15`, `REDIS_TEST_URL=redis://127.0.0.1:6395/15`만 사용했다. 운영 Redis·6379·`FLUSHDB`·`.env`에는 접근하지 않았다.
- 모든 Go 검사는 `GOCACHE=/tmp/mtd-w-n17r-go-build`, `GOMODCACHE=/tmp/mtd-w-n17r-go-mod`를 사용했다.
- 종료 전 DB 15 `DBSIZE=0`을 확인하고 `docker rm -f mtd-test-redis-n17rc`를 실행했다. 같은 이름의 잔존 컨테이너가 없음을 확인했다.

### 검증

| 검사·명령 | 선택 수·결과 | exit | 원로그 |
|---|---:|---:|---|
| 격리 Redis 시작, `docker run --rm -d --name mtd-test-redis-n17rc -p 127.0.0.1:6395:6379 redis:7-alpine` | 컨테이너 1개 시작 | 0 | `/tmp/w-n17r-c-redis-start.log` |
| 수리 전 barrier 반례, `REDIS_TEST_URL=redis://127.0.0.1:6395/15 GOCACHE=/tmp/mtd-w-n17r-go-build GOMODCACHE=/tmp/mtd-w-n17r-go-mod go test -p 1 ./... -run '^TestWriterAuthorityCloseWaitsForInFlightTransition$' -count=1 -v` | top-level 1, FAIL 1(activation 완료 전 flock 해제 재현) | 1 | `/tmp/w-n17r-c-before-fix.log` |
| 신규 경계 집중, `REDIS_TEST_URL=redis://127.0.0.1:6395/15 GOCACHE=/tmp/mtd-w-n17r-go-build GOMODCACHE=/tmp/mtd-w-n17r-go-mod go test -p 1 ./... -run '^(TestWriterAuthorityCloseWaitsForInFlightTransition\|TestWriterAuthorityShutdownWaitsForShardGoroutines\|TestWriterAuthorityRecoveryScriptRejectsWrongTypeAndEpochMismatch\|TestWriterAuthorityCommitUnknownDoesNotReplay)$' -count=1 -v` | top-level 4 PASS, 하위 포함 11/11, SKIP 0 | 0 | `/tmp/w-n17r-c-focused.log` |
| writer authority 전체, `REDIS_TEST_URL=redis://127.0.0.1:6395/15 GOCACHE=/tmp/mtd-w-n17r-go-build GOMODCACHE=/tmp/mtd-w-n17r-go-mod go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` | top-level 12 전부 PASS, 하위 포함 22/22, SKIP 0 | 0 | `/tmp/w-n17r-c-writer-authority.log` |
| N17 gate, `REDIS_TEST_URL=redis://127.0.0.1:6395/15 GOCACHE=/tmp/mtd-w-n17r-go-build GOMODCACHE=/tmp/mtd-w-n17r-go-mod bash scripts/check-writer-authority.sh` | selected/completed 22/22, skipped 0, 내부 go-test exit 0 | 0 | `/tmp/w-n17r-c-gate.log` |
| feed 전체, `REDIS_TEST_URL=redis://127.0.0.1:6395/15 GOCACHE=/tmp/mtd-w-n17r-go-build GOMODCACHE=/tmp/mtd-w-n17r-go-mod go test ./... -count=1` | package 1 PASS | 0 | `/tmp/w-n17r-c-feed.log` |
| feed 전체 race, `REDIS_TEST_URL=redis://127.0.0.1:6395/15 GOCACHE=/tmp/mtd-w-n17r-go-build GOMODCACHE=/tmp/mtd-w-n17r-go-mod go test -race ./... -count=1` | package 1 PASS | 0 | `/tmp/w-n17r-c-feed-race.log` |
| 정적 검사, `gofmt -d <변경 Go 3파일>`; `git diff --check` | Go 파일 3 + diff 1, 출력 없음 | 0 | `/tmp/w-n17r-c-static.log` |
| Redis 정리, `docker exec mtd-test-redis-n17rc redis-cli -n 15 DBSIZE`; `docker rm -f mtd-test-redis-n17rc`; `docker ps -a --filter name=^/mtd-test-redis-n17rc$` | DB 15 키 0, 컨테이너 1개 제거, 잔존 0 | 0 | `/tmp/w-n17r-c-redis-cleanup.log` |

### 상태·미확인

- 커밋 `f2ae1e08bbd2318a801d3ad5dbb78bea3f68e7ff` 이후 지정 worktree는 clean이다. 보고서 이 절은 주 작업 공간의 gitignored 파일에만 추가했고 커밋하지 않았다.
- 합성 barrier와 취소 가능한 가짜 shard goroutine으로 종료 순서와 5초 제한의 구성 요소를 검증했다. 실제 LS socket을 연결한 SIGTERM 배포 재시작과 5초 timeout 발생 자체는 실행하지 않았다.
- 통합 후보 `validate-all --baseline`/`--full`, Astra 독립 재검수, Claude 최종 판정, main 통합, push, 배포는 미수행이다.

## W-N17R-d — 서버 측 incarnation fence

### 대상·구현

- 기준/결과: `f2ae1e08bbd2318a801d3ad5dbb78bea3f68e7ff`에서 시작해 브랜치 `w-n17r`에 별도 커밋 `c593b8aaa38df4cf7d0c16f66d867c9be8f633e0`(`writer authority에 incarnation fence를 추가한다`)을 만들었다. 제품/테스트 3파일만 커밋했고 `docs/jobs/**`는 스테이징하지 않았다. push·main 통합·배포는 하지 않았다.
- 새 서버 fence key는 string `md:writer-authority:incarnation`이다. `OpenWriterAuthority`는 안정 inode flock을 보유한 상태에서 난수 incarnation id를 만들고, durable epoch 확인과 기존 stale token 복구 뒤 Lua로 새 incarnation을 설치한다. 설치 Lua는 root 타입·namespace, active/incarnation 타입, 읽어 둔 predecessor incarnation을 검사한다.
- stale 복구와 incarnation 설치 사이에 옛 activation이 도착하는 창도 남기지 않았다. 설치 Lua가 predecessor incarnation CAS 아래 같은 namespace token 정리를 다시 수행한 뒤 새 incarnation을 원자적으로 `SET`한다. 다른 namespace token은 계속 보존돼 기존 activation conflict 계약을 유지한다.
- Lua 인자는 다음과 같다. activation/retire는 `namespace, sink, token, incarnation`; tick commit은 기존 `namespace, sink, token, ttl, payload, field_count` 뒤 `incarnation`과 field 쌍; recover는 `namespace, expected_incarnation`; 설치는 `namespace, predecessor_incarnation, new_incarnation`; quiesce도 `namespace, incarnation`을 받는다. activation·retire·tick commit·recover와 quiesce는 Redis incarnation이 없거나 WRONGTYPE이면 `authority_unavailable`, 문자열이지만 ARGV와 다르면 mutation 전에 `rejected_retired / incarnation`(quiesce 외부 bool은 false)으로 거부한다. retire·tick commit의 기존 epoch/token fence도 그대로 남아 이중 fence다.
- 신규 `TestWriterAuthorityLateActivateAfterReopenIsFenced`는 첫 Open의 incarnation/receipt를 보존하고 새 Open·새 token activation 뒤 옛 activation Lua와 tick commit Lua를 직접 EVAL했다. 둘 다 `rejected_retired/incarnation`이고 새 token·snapshot이 불변이었다. 별도 빈 sink의 옛 activation도 설치되지 않았으며 recover·retire·quiesce의 옛 incarnation도 mutation 전에 거부됨을 같은 반례에서 확인했다.
- `Activate`는 호출마다 5초 `context.WithTimeout`을 적용해 기본 go-redis timeout 설정과 무관한 유한 deadline을 갖는다. close/activation barrier 테스트의 defer 등록 순서는 실패 중에도 `release`가 `Close`보다 먼저 실행되도록 고쳤다.

### 격리·정리

- 격리 Redis는 `redis:7-alpine`, 컨테이너 `mtd-test-redis-n17rd`(`a51fcdf7c6cd`), `127.0.0.1:6396`, DB `15`, `REDIS_TEST_URL=redis://127.0.0.1:6396/15`만 사용했다. 운영 Redis·6379·`FLUSHDB`·`.env`에는 접근하지 않았다.
- 모든 Go 검사는 `GOCACHE=/tmp/mtd-w-n17r-go-build`, `GOMODCACHE=/tmp/mtd-w-n17r-go-mod`를 사용했다.
- 종료 전 DB 15 `DBSIZE=0`을 확인하고 `docker rm -f mtd-test-redis-n17rd`를 실행했다. 같은 이름의 잔존 컨테이너가 없음을 확인했다. 원로그 `/tmp/w-n17r-d-redis-cleanup.log`, exit 0.

### 최종 고정 SHA 검증

| 검사·명령 | 선택 수·결과 | exit | 원로그 |
|---|---:|---:|---|
| 격리 Redis 시작, `docker run --rm -d --name mtd-test-redis-n17rd -p 127.0.0.1:6396:6379 redis:7-alpine` | 컨테이너 1개 시작 | 0 | `/tmp/w-n17r-d-redis-start.log` |
| 신규 반례, `go test -p 1 ./... -run '^TestWriterAuthorityLateActivateAfterReopenIsFenced$' -count=1 -v` | top-level 1, PASS 1, SKIP 0 | 0 | `/tmp/w-n17r-d-focused-final.log` |
| writer authority 전체, `go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` | 기존 22 + 신규 1 = 선택/종결 23/23, PASS 23, SKIP 0 | 0 | `/tmp/w-n17r-d-writer-authority.log` |
| N17 게이트, `bash scripts/check-writer-authority.sh` | selected/completed 23/23, skipped 0, 내부 go-test exit 0 | 0 | `/tmp/w-n17r-d-gate.log` |
| feed 전체, `go test ./... -count=1` | package 1 PASS | 0 | `/tmp/w-n17r-d-feed.log` |
| feed 전체 race, `go test -race ./... -count=1` | package 1 PASS | 0 | `/tmp/w-n17r-d-feed-race.log` |
| 커밋/정적 검사, `git show --check --oneline --stat HEAD`; `git diff-tree --no-commit-id --name-only -r HEAD`; `git status --short` | 커밋 파일 3, worktree clean | 0 | `/tmp/w-n17r-d-static.log` |
| Redis 정리, DB 15 `DBSIZE`; `docker rm -f`; 잔존 컨테이너 조회 | DBSIZE 0, 컨테이너 1개 제거, 잔존 0 | 0 | `/tmp/w-n17r-d-redis-cleanup.log` |

### 작업 중 실행·오류 분리

| 검사·명령 | 선택 수·결과 | exit | 원로그 |
|---|---:|---:|---|
| 기준 SHA 신규 반례 | top-level 1 PASS | 0 | `/tmp/w-n17r-d-focused.log` |
| 기준 SHA WriterAuthority 전체 | 23/23 PASS, SKIP 0 | 0 | `/tmp/w-n17r-d-writer-authority-precommit.log` |
| 기준 SHA N17 게이트 | 23/23 PASS, SKIP 0 | 0 | `/tmp/w-n17r-d-gate-precommit.log` |
| 잘못된 저장소 루트 cwd에서 `go test ./... -count=1` | 선택 전 `cannot find main module` | 1 | `/tmp/w-n17r-d-feed-precommit.log` |
| `ls-market-feed` 모듈 cwd 재실행 | package 1 PASS | 0 | `/tmp/w-n17r-d-feed-precommit-rerun.log` |
| 잘못된 저장소 루트 cwd에서 `go test -race ./... -count=1` | 선택 전 `cannot find main module` | 1 | `/tmp/w-n17r-d-feed-race-precommit.log` |
| `ls-market-feed` 모듈 cwd 재실행 | package 1 PASS | 0 | `/tmp/w-n17r-d-feed-race-precommit-rerun.log` |
| 고정 SHA지만 모듈 cwd에서 상대경로 gate 실행 | 스크립트 미발견, 선택 0 | 127 | `/tmp/w-n17r-d-gate-wrong-cwd.log` |

두 실패(exit 1)와 gate exit 127은 제품·테스트 실패가 아니라 실행 cwd 오류다. 지시서와 verification-guide의 실제 cwd로 재실행해 각각 package 1 및 gate 23/23 통과를 회수했다.

### 상태·미확인

- 브랜치 `w-n17r` HEAD와 제출 커밋은 `c593b8aaa38df4cf7d0c16f66d867c9be8f633e0`, worktree는 clean이다.
- 신규 반례는 Redis Lua 직접 EVAL로 “새 Open 뒤 옛 명령 도착” 순서를 결정적으로 재현했다. 실제 TCP 지연·커널 송신 큐 자체를 인위적으로 재현한 네트워크 시험은 하지 않았다.
- 통합 후보의 `validate-all --baseline`/`--full`, Astra 독립 재검수, Claude 최종 판정, main 통합, push, 배포는 미수행이다.

## W-N17R-e — fence 누락(봉 flush)·EnsureReady 오거부 경합 수리

### 대상·수리

- 기준/결과: `c593b8aaa38df4cf7d0c16f66d867c9be8f633e0`에서 시작해 브랜치 `w-n17r`에 별도 커밋 `942479f6b5b10e287245aff414d177e88724a083`(`writer authority 봉 fence와 준비 경합을 수리한다`)을 만들었다. 제품/테스트 3파일만 커밋했고 `docs/jobs/**`는 스테이징하지 않았다. push·main 통합·배포는 하지 않았다.
- `candleFlushScript`의 권위 경로가 incarnation key와 현재 프로세스 incarnation을 받는다. root/active/incarnation 타입을 LIST 접근 전에 확인하고, incarnation 부재·WRONGTYPE은 `authority_unavailable`, 문자열 불일치는 `rejected_retired`로 반환한다. production `MinuteRoller.flush`도 네 번째 권위 key와 incarnation 인자를 전달한다.
- `EnsureReady`는 전용 `readiness` mutex 아래 epoch 확인·incarnation 확인·최종 ready 전이를 한 점검으로 직렬화한다. 정상 점검 시작 시 `ready=false`를 선반영하던 동작을 제거했고, 닫힘·Redis 오류·타입/epoch/incarnation 불일치가 확인된 경우에만 false로 전환한다. 이 mutex는 이미 ready인 다른 샤드의 `transition.RLock`을 막지 않는다.
- authority 전용 Redis client는 기존 retry 0 계약과 함께 `ContextTimeoutEnabled=true`를 사용한다. 따라서 `Activate`의 호출 context deadline이 실제 socket read/write deadline에 반영된다. 단, `sync.RWMutex` 획득 자체는 context로 중단할 수 없으므로 5초를 전체 함수 반환 상한으로 보고하지 않는다. lock을 얻은 뒤에는 이미 만료된 context도 즉시 I/O에 반영된다.
- 신규 반례 3종을 추가했다. 봉 Lua 직접 반례는 incarnation 부재·WRONGTYPE·불일치에서 기존 LIST 내용과 절대 TTL deadline이 모두 불변임을 확인했다. readiness barrier 반례는 샤드 B의 incarnation GET을 멈춘 동안 샤드 A tick commit이 `accepted`임을 확인했다. net.Pipe 반례는 socket write를 정지시킨 뒤 150ms caller deadline으로 `Activate`가 1초 이내 오류 반환함을 확인했다.

### 권위 Lua 8개 전수

| Lua·위치 | incarnation 검사 | 판정·예외 사유 |
|---|---|---|
| `candleFlushScript` — `apps/open-trading-api/ls-market-feed/candles.go:248` | 예(권위 인자 경로) | incarnation은 string이어야 하고 ARGV와 일치해야 LIST/LSET/RPUSH/LTRIM/EXPIRE에 진입한다. 5인자 legacy/offline fixture 경로는 권위 receipt가 없는 비권위 경로다. |
| `activateWriterEpochScript` — `apps/open-trading-api/ls-market-feed/writer_authority.go:380` | 아니오 | **bootstrap CAS 예외**. incarnation 설치 전 durable root epoch만 최초 생성/대조하며 active token·tick·candle을 쓰지 않는다. 이후 recover/install 단계가 predecessor incarnation을 검사한다. |
| `recoverStaleWriterTokensScript` — `apps/open-trading-api/ls-market-feed/writer_authority.go:467` | 예 | predecessor incarnation(최초 open은 빈 값 포함)이 기대값과 같을 때만 같은 namespace token을 정리한다. |
| `installWriterIncarnationScript` — `apps/open-trading-api/ls-market-feed/writer_authority.go:489` | 예 | predecessor incarnation CAS 뒤 같은 namespace token을 재정리하고 새 incarnation을 원자 설치한다. |
| `activateWriterTokenScript` — `apps/open-trading-api/ls-market-feed/writer_authority.go:809` | 예 | 현재 incarnation string/값 일치 뒤에만 sink token을 CAS 설치한다. |
| `retireWriterTokenScript` — `apps/open-trading-api/ls-market-feed/writer_authority.go:853` | 예 | 현재 incarnation 일치와 기존 epoch/token fence를 모두 통과해야 token을 삭제한다. |
| `quiesceWriterEpochScript` — `apps/open-trading-api/ls-market-feed/writer_authority.go:924` | 예 | 현재 incarnation과 epoch가 모두 일치할 때만 active/incarnation/root를 제거한다. |
| `authorizedTickCommitScript` — `apps/open-trading-api/ls-market-feed/redisbus.go:689` | 예 | 현재 incarnation과 epoch/token을 모두 확인한 뒤 snapshot·TTL·양 Pub/Sub을 commit한다. |

### 격리·정리

- 격리 Redis는 `redis:7-alpine`, 컨테이너 `mtd-test-redis-n17re`(`ac5c27d6182e3e2363ae12623387375a3617c03c1b0137c3def7e93b4f8b7989`), `127.0.0.1:6397`, DB `15`, `REDIS_TEST_URL=redis://127.0.0.1:6397/15`만 사용했다. 운영 Redis·6379·`FLUSHDB`·`.env`에는 접근하지 않았다.
- 모든 Go 검사는 `GOCACHE=/tmp/mtd-w-n17r-go-build`, `GOMODCACHE=/tmp/mtd-w-n17r-go-mod`를 사용했다.
- 종료 전 DB 15 `DBSIZE=0`을 확인하고 `docker rm -f mtd-test-redis-n17re`를 실행했다. 같은 이름의 잔존 컨테이너가 없음을 확인했다. 원로그 `/tmp/w-n17r-e-redis-cleanup.log`, exit 0.

### 최종 고정 SHA 검증

| 검사·명령 | 선택 수·결과 | exit | 원로그 |
|---|---:|---:|---|
| 신규 3종, `go test -p 1 ./... -run '^(TestWriterAuthorityCandleFlushRejectsInvalidIncarnationWithoutMutation\|TestWriterAuthorityEnsureReadyKeepsOtherShardTickAccepted\|TestWriterAuthorityActivateDeadlineReachesSocketIO)$' -count=1 -v` | top-level 3 PASS, 하위 포함 6/6, SKIP 0 | 0 | `/tmp/w-n17r-e-new-tests.log` |
| writer authority 전체, `go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` | top-level 16 전부 PASS, 하위 포함 29/29, SKIP 0 | 0 | `/tmp/w-n17r-e-writer-authority.log` |
| N17 gate, `bash scripts/check-writer-authority.sh` | selected/completed 29/29, skipped 0, 내부 go-test exit 0 | 0 | `/tmp/w-n17r-e-gate.log` |
| feed 전체, `go test ./... -count=1` | package 1 PASS | 0 | `/tmp/w-n17r-e-feed.log` |
| feed 전체 race, `go test -race ./... -count=1` | package 1 PASS | 0 | `/tmp/w-n17r-e-feed-race.log` |
| 커밋·Lua 전수·정적 검사, `git show --check --oneline --stat HEAD`; `git diff-tree --no-commit-id --name-only -r HEAD`; `rg -n '^var .*Script = redis.NewScript' ...`; `git status --short` | 커밋 파일 3, 권위 Lua 8, worktree clean | 0 | `/tmp/w-n17r-e-static.log` |
| Redis 정리, DB 15 `DBSIZE`; `docker rm -f`; 잔존 컨테이너 조회 | DBSIZE 0, 컨테이너 1개 제거, 잔존 0 | 0 | `/tmp/w-n17r-e-redis-cleanup.log` |

각 원로그 첫 줄은 고정 SHA `942479f6b5b10e287245aff414d177e88724a083`이다.

### 상태·미확인

- 브랜치 `w-n17r` HEAD와 제출 커밋은 `942479f6b5b10e287245aff414d177e88724a083`, 지정 worktree는 clean이다. 보고서 이 절은 주 작업 공간의 gitignored 파일에만 추가했고 커밋하지 않았다.
- net.Pipe 반례는 호출자 deadline이 socket I/O에 실제 적용되는 경계를 검증했다. `sync.RWMutex` lock 경합의 유계 대기 전환은 이번 지시 범위가 아니며 수행하지 않았다.
- 통합 후보 `validate-all --baseline`/`--full`, Astra 독립 재검수, Claude 최종 판정, 실제 LS 연결 재기동, main 통합, push, 배포는 미수행이다.
