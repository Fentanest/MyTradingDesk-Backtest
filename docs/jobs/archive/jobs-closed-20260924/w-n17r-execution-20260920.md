# W-N17R 실행 지시 — N17 writer authority의 실제 Redis 경계 검증 · 2026-09-20

- 정본: 계획 v1.3 §3.3 T-N17-R·§4 W-N17R, N17 정본 §4/§10(`docs/jobs/todo/n17-todaybar-authority-phase-b-20260909.md`). 구현 허가 있음. 실행자 Sol, 검수 Astra, 판정 Claude. 착수 조건: W-R01 커밋 뒤 clean 작업트리. 다른 묶음(W-N2/W-B)과 파일 겹침 없음(`ls-market-feed/writer_authority*.go`, `redisbus.go`, 검증 스크립트).
- 현황: `ls-market-feed/writer_authority_test.go` — `:18` 순수 파일 원장 1건 PASS, `:47 TestWriterAuthorityDurabilityActivationAndAtomicCommit`·`:117 TestWriterAuthorityRedisLossRotatesDurableEpoch`는 `testRedis(t)`가 `REDIS_TEST_URL` 없으면 SKIP(`candles_redis_test.go:15-27`). Lua `writer_authority.go:334,636,670,720` 구현 실재.

- **병렬 실행 공간(2026-09-20 밤 지정)**: 주 작업 공간에서는 다른 Sol 잡이 `validate-all --full`을 돌리고 있으므로 이 묶음은 **별도 worktree**에서 작업한다: `git worktree add .worktrees/w-n17r -b w-n17r <기준 SHA>`(경로는 `.git/info/exclude`로 무시됨). 모든 편집·테스트·커밋은 그 worktree 안에서, 브랜치 `w-n17r`에 한다. main으로의 통합은 통합 담당이 뒤에 수행하므로 main을 건드리지 않는다. Go 빌드 캐시는 공유돼도 무방하다.

## 할 일
1. **격리 Redis**: 폐기 가능한 격리 인스턴스(예: `docker run --rm -d --name mtd-test-redis -p 127.0.0.1:6390:6379 redis:7-alpine`)로 `REDIS_TEST_URL=redis://127.0.0.1:6390/15`를 쓴다. **운영 Redis(`mytradingdesk-redis-1`)·운영 DB 번호 금지, FLUSHDB 금지.** 실행 뒤 컨테이너를 정리한다.
2. 두 SKIP 테스트를 실제로 실행해 PASS시키고, N17 §10 검수 반례를 테스트로 추가: retired writer의 쓰기 거부, commit-unknown(timeout-after-exec) 뒤 재시도 경로, 늦은 callback, WRONGTYPE, 두 writer TOCTOU(동시 activation 1승), Redis 손실·재기동 뒤 epoch 회전과 옛 token 자동 재설치 금지, quiesce. 구현 결함이 드러나면 계약(§4 표·(가)~(다))을 유지하는 최소 수리만 하고 보고에 원 실패를 보존한다.
3. **게이트 규칙**: `scripts/validate-all.sh`(또는 verification-guide)에서 `ls-market-feed` 권위 테스트는 "테스트별 실행 수·SKIP 수"를 기록하고 `REDIS_TEST_URL` 미설정 시 결과를 「미확인」으로 표시하도록 한다(검사 비활성화·exit 0 통과 처리 금지). 순수 함수로 고정되는 계약과 실제 Redis가 필요한 계약을 보고에 나눠 적는다.

## 검증
- `apps/open-trading-api/ls-market-feed`: `REDIS_TEST_URL=redis://127.0.0.1:6390/15 go test -p 1 ./... -run '^TestWriterAuthority' -count=1 -v` → 실행 수 = 선택 수, SKIP 0, 기존 3 + 신규 반례 전부 PASS. 미설정 실행 1회를 대조군으로 기록(SKIP 수).
- feed 전체 `go test ./...` PASS(회귀 없음).

## 완료·보고·커밋
- **원로그 필수(2026-09-20 교훈)**: 모든 검사의 원로그를 파일로 남기고(`/tmp/<작업ID>-<검사>.log` 또는 worktree 밖 지정 경로) 보고서 검사 표에 **로그 경로·명령·선택 수·exit**를 적는다. 로그 경로 없는 통과 보고는 검수에서 「미확인」으로 처리돼 재실행이 필요해진다.

보고 `docs/jobs/todo/w-n17r-implementation-report-20260920.md`(격리 Redis 식별·정리 확인 포함). 이 묶음의 **제품·테스트·설정 파일만** 한국어 커밋, push 금지. **`docs/jobs/**` 보고서·지시서는 gitignored이므로 커밋하지 않는다(`git add -f` 금지).

## 추가 항목 W-N17R-b — 검수 차단 1건 수리: epoch 유지 재개방 시 stale token 복구 (같은 worktree·브랜치 `w-n17r`, 별도 커밋)

- 배경(Astra 2차 검수 `task-mu9v4hze-trmayu`, Claude 3렌즈 확인 → **차단 채택**): `f52792a0`의 activation CAS(`writer_authority.go:649` — 기존 field 값이 다른 token이면 conflict)는 두 writer TOCTOU를 막지만, **feed만 비정상 종료(OOM·SIGKILL)하고 Redis는 살아 있는 경우** 재개방이 같은 namespace(epoch 유지, `:401`)에서 새 counter의 token을 발급하고, `md:writer-authority:active`에 남은 옛 token과 달라 activation이 영구 conflict → ready=false, 틱 미수집. 새 generation은 옛 token을 갖고 있지 않아 `Retire`(`:623`)도 못 한다. 변경 전 무조건 HSET에는 없던 회귀. 렌즈 A: 시작 경로(`ensureRedisEpoch` :372~)에 stale field 정리 없음, active hash TTL 없음. 렌즈 B: 도달 가능(feed 단독 crash; Redis 영속이면 호스트 재부팅도). 렌즈 C: 핵심 기능(실시간 시세 쓰기) 사용 불가 → 심각도 타당.
- 바꿀 것(계약 §4 표·(가)~(다) 유지, TOCTOU 수리 보존): ledger 파일 lock이 **같은 namespace의 라이브 프로세스를 하나로 보장**하므로, 같은 namespace 접두(`namespace:`)의 field 값은 카운터가 달라도 죽은 이전 incarnation의 것이다. 이를 근거로 다음 중 하나(구현자 선택, 근거를 보고에): (a) 재개방 시 `ensureRedisEpoch` 성공 직후 active hash에서 **현재 namespace 접두의 field를 모두 HDEL**(Lua로 원자 처리, 다른 namespace 값은 건드리지 않음 → 그건 여전히 conflict), 또는 (b) activation Lua에서 기존 값이 같은 namespace 접두이고 counter가 **현재 ledger counter보다 작을 때만** 덮어쓰기 허용(다른 namespace·같거나 큰 counter는 conflict). 둘 다 "CAS loser는 발급 반복 없이 종료" 계약을 지켜야 하며, 재접속 루프(`wsmanager.go:522`)가 conflict에서 counter를 무한 소비하지 않도록 conflict 시 재할당 대신 종료/backoff 경로를 확인.
- 검증(격리 Redis, 운영 금지): 신규 반례 `TestWriterAuthorityReopenWithRetainedEpochRecoversStaleToken` — Activate(old) 후 프로세스 객체 폐기(Close 없이), 같은 ledger 디렉터리·같은 Redis로 재개방 → 새 allocation Activate 성공, 옛 token으로 tick commit은 `rejected_retired`; 대조 반례: **다른 namespace** 토큰이 남아 있을 때는 여전히 conflict(TOCTOU 보존). 기존 8 top-level 전부 PASS 유지. Astra 권고 반영: commit-unknown 검사를 전송 계층 재시도 횟수 관측(실행 횟수 카운터 또는 go-redis hook으로 실제 dial/exec 수)까지 확장; `validate-all.sh --baseline`에도 Redis 필수가 걸리는 점을 verification-guide/스크립트 안내에 명시.
- 보고: `w-n17r-implementation-report-20260920.md`에 절 추가 + **원로그 경로**(worktree 밖 `/tmp/w-n17r-b-*.log`). 커밋은 브랜치 `w-n17r`에 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-N17R-c — 종료 경합 수리: 진행 중 전이 완료 뒤 flock·Redis 해제 (브랜치 `w-n17r`, 별도 커밋)

- 배경(Astra 3차 `task-mu9vpva8-pntf9p`, Claude 3렌즈 → **차단 채택, 창은 좁음**): `Close()`(`writer_authority.go:762`)가 `transition` 잠금을 잡지 않고 `closed=true → flock LOCK_UN → rdb.Close()` 순으로 진행한다. 진행 중 `Activate`(`:703`, transition 잠금 보유 상태로 Lua 전송)가 flock 해제 뒤 새 프로세스의 stale HDEL보다 **늦게** Redis에 도착하면 옛 token이 다시 설치돼 W-N17R-b의 안전 전제("lock을 새로 얻었으면 같은 namespace의 진행 중 writer 없음")가 깨진다. `main.go:645` 종료도 샤드 완료를 기다리지 않는다. 렌즈 A: Close에 transition 잠금 없음. 렌즈 B: 창은 LOCK_UN~rdb.Close 사이 및 이미 전송된 Lua의 도착 순서에 한정돼 매우 좁으나 배포 재시작(활성화 중 SIGTERM)에서 이론상 도달. 렌즈 C: 발생 시 (b)와 같은 영구 conflict → 수리 비용이 작으므로 차단으로 처리.
- 바꿀 것: (1) `Close()`가 **`a.transition.Lock()`을 먼저 획득**(진행 중 Activate/Retire/복구 완료 대기)한 뒤 `closed=true`·ready=false, **rdb.Close() 먼저 → flock 해제 나중** 순서로 바꾼다(연결이 닫힌 뒤에는 어떤 Lua도 전송될 수 없음). (2) `main.go` 종료 경로에서 샤드 goroutine 종료를 유계(예: 5초) 대기한 뒤 authority Close. (3) Astra 권고: 재시도 0 검사에 **재시도 가능한 오류**(소켓 timeout/EOF 대조군)를 추가하고 commit script를 명시 로드해 `NOSCRIPT`가 timeout으로 숨지 않게 한다. (4) 복구 Lua의 WRONGTYPE·epoch 불일치 분기에 대한 직접 테스트(commit 경로 테스트 재사용 금지).
- 검증(격리 Redis 6395/15, 운영 금지): 신규 `TestWriterAuthorityCloseWaitsForInFlightTransition`(barrier로 Activate 진행 중 Close 호출 → Activate 완료 전 flock 해제 없음, 이후 새 Open의 복구가 옛 token을 지움), 재시도 대조군 테스트, 복구 Lua 오류 분기 테스트; WriterAuthority 전체·gate·feed·race 재실행. 원로그 `/tmp/w-n17r-c-*.log`.
- 보고·커밋: 보고서에 「W-N17R-c」 절 추가, 브랜치 `w-n17r` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-N17R-d — 서버 측 incarnation fence: 타임아웃 뒤 늦게 도착한 옛 명령 거부 (브랜치 `w-n17r`, 별도 커밋)

- 배경(Astra 4차 `task-mu9wfzyc-cvmud0`, Claude 3렌즈 → **차단 채택**, 잔여 경계): W-N17R-c는 클라이언트 순서를 고쳤지만 **옛 Activate 전송 → 응답 타임아웃(잠금 해제) → Close → 새 Open의 stale HDEL → 옛 명령이 뒤늦게 Redis 도착 → 빈 sink에 옛 token 설치**(`activation Lua :693`은 빈 field에 무조건 설치) 순서를 서버가 막지 못한다. TCP close 뒤에도 대기 데이터는 전송되고 Redis는 연결 간 처리 순서를 보장하지 않는다. 렌즈 A: 서버 측 세대 검사 없음. B: 네트워크 지연+재기동 창에서 드물게 도달. C: 발생 시 영구 conflict. 클라이언트 순서 수정만으로는 충분조건이 아니므로 **서버 측 fence**로 닫는다.
- 바꿀 것: (1) Open이 `ensureRedisEpoch`·stale 복구 뒤 `md:writer-authority:incarnation`에 **이번 프로세스의 incarnation id**(`process_boot_id` 또는 난수 UUID, ledger lock 보유 중 생성)를 Lua로 설정(root/namespace 검사 포함). (2) activation·retire·tick commit·recover Lua 전부가 `incarnation` ARGV를 받아 현재 값과 다르면 **거부**(`rejected_retired`/`authority_unavailable` 중 계약에 맞는 것; 옛 프로세스의 지연 명령은 `rejected_retired`). 빈 sink여도 incarnation 불일치면 설치하지 않는다. (3) Retire·commit 경로의 기존 token fence는 유지(이중 fence). (4) Astra 권고: barrier 테스트 정리 순서(release 뒤 Close), Activate에 호출별 deadline(ctx timeout, 기본 go-redis 설정과 무관하게 유한).
- 검증(격리 Redis 6396/15): 신규 반례 `TestWriterAuthorityLateActivateAfterReopenIsFenced` — 옛 incarnation의 activation Lua를 새 Open 뒤에 실행(직접 EVAL로 지연 도착 모사) → 거부되고 새 token 유지; tick commit 지연 도착도 거부; 기존 22/22·gate·feed·race 유지. 원로그 `/tmp/w-n17r-d-*.log`.
- 보고·커밋: 보고서 「W-N17R-d」 절, 브랜치 `w-n17r` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.

## 추가 항목 W-N17R-e — fence 누락(봉 flush)·EnsureReady 오거부 경합 수리 (브랜치 `w-n17r`, 별도 커밋)

- 배경(Astra 5차 `task-mu9xbtsg-g1kvh6`, Claude 판정 **차단 채택**): (1) `candles.go:258` 봉 flush Lua가 root·active token만 검사하고 incarnation 키·인자를 전달하지 않아(`:638`) "모든 권위 쓰기가 incarnation을 검사한다"가 성립하지 않는다 — incarnation 키 유실·WRONGTYPE 상태에서 tick은 거부되지만 봉 flush(`LSET/RPUSH/LTRIM/EXPIRE`)는 통과. (2) **신규 회귀**: `EnsureReady`(`writer_authority.go:412`)가 정상 확인에서도 공유 `ready=false`를 설정하고, epoch 확인 잠금 해제 뒤 별도 incarnation 조회(`:567`) 후에야 true로 복원 → 그 사이 다른 샤드의 정상 tick이 `authority_unavailable`(`redisbus.go:738`) → 정상 연결 종료(`wsmanager.go:823`). `newWriterGeneration`마다 호출되는 실제 경로. 권고: Activate의 `WithTimeout`은 전용 client에 `ContextTimeoutEnabled`가 꺼져 있어 socket I/O에 적용되지 않음(5초 상한 주장 정정 필요); `:371` epoch bootstrap CAS는 일반 쓰기와 구분해 문서화.
- 바꿀 것: (1) 봉 flush Lua에 incarnation 키(KEYS)·인자(ARGV) 추가, 키 부재·WRONGTYPE·불일치에서 LIST·TTL 불변으로 거부(`rejected_retired/incarnation`·`authority_unavailable`), 호출부(`:638`) 전달. 권위 Lua 8개 전수 표(파일:행·검사 여부)를 보고에 — bootstrap CAS(`:371`)는 예외 사유 명시. (2) `EnsureReady`: epoch 확인과 incarnation 확인·`ready` 전이를 **같은 동기화 범위**에서 완료하고, 정상 확인 중에는 `ready`를 내리지 않는다(실패가 확정됐을 때만 false). (3) 전용 authority client에 `ContextTimeoutEnabled: true`(또는 동등한 I/O deadline) 적용해 Activate deadline이 실제 socket I/O에 걸리게; 잠금 대기는 별도 명시. (4) 테스트: (a) flush Lua 직접 반례(incarnation 부재·WRONGTYPE·불일치 → LIST/TTL 불변), (b) barrier로 샤드 B의 incarnation 조회를 멈춘 상태에서 샤드 A의 정상 tick commit이 accepted, (c) deadline이 socket I/O에 적용됨(mock 지연 서버 또는 net.Pipe로 5초 내 반환).
- 검증(격리 Redis 6397/15): 위 신규 3종 + WriterAuthority 전체·gate·feed·race. 원로그 `/tmp/w-n17r-e-*.log`(첫 줄 SHA).
- 보고·커밋: 보고서 「W-N17R-e」 절 + Lua 전수 표, 브랜치 `w-n17r` 별도 한국어 커밋, push·main 통합 금지, `docs/jobs/**` 커밋 금지.
