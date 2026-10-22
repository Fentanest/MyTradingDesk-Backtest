# 거래 스택 배포·운영 확인 런북

이 문서는 배포가 승인된 제품 작업에서만 사용한다. 공통 권한·완료 기준은 [PROJECT_RULES.md](../PROJECT_RULES.md), 구현 담당 모델은 [AGENTS.md](../AGENTS.md)가 정본이다. 문서·스킬만 변경한 커밋을 배포하거나 운영을 재기동할 이유로 사용하지 않는다.

## 실행자·판정자

기본 실행자는 구현 담당 Sol, 범위·완료 판정자는 Claude다. 병렬 작업 묶음에서는 지정한 통합·배포 담당 Sol 한 명만 실행하며, 배포 전 Astra 검수 결과와 Claude의 감사·최종 판정을 확인한다. Astra·Gemini 검수자는 배포하지 않는다.
Sol에게 실제 배포 권한이 없으면 이미 승인된 배포 범위 안에서 Claude가 운영 명령 실행을 대체할 수 있다. 인계에는 고정 소스·이미지·대상 서비스·실행 명령·현재 승인된 달력 watermark·수행/미수행 결과를 넣는다. 이것은 Claude의 제품 수정·새 배포 범위 확대 권한이 아니다.
환경 승인이 필요한 명령은 해당 승인 경로로 실행한다. 대체 담당도 실행하지 못하면 배포는 미완료다. 보고에는 미실행 명령·인계 담당·관련 오프라인 단위 검사와 그 한계를 적는다. 단위 검사 통과를 운영 게이트 통과로 바꾸지 않는다.

## 배포 대상과 소스

1. 지시서의 배포 대상 소스를 확정한다. 작업트리에 다른 작업의 staged·unstaged·untracked 제품 입력이 있으면 그 루트에서 빌드하지 않는다. 승인된 제품 후보만 포함하는 고정 사본과 명시한 Compose 프로젝트·데이터 경로로 실행 환경을 준비한다. 사본의 상대 volume 경로가 다른 데이터 디렉터리를 가리키지 않는지 확인한다.
2. `git show --name-only --format='' <대상 SHA>`의 변경 경로를 `docker-compose.yml` 및 `scripts/source-build-images.tsv`와 대조한다. `strategy_builder/frontend` 변경은 workspace-ui와 watch-bot-live-ui의 공유 소스이며 backtester-ui는 별도 소스다. 공용 frontend-shared 변경도 동기화 소비자를 확인한다.
3. 현재 운영 revision에서 목표 revision까지 추가 제품 변경이 포함되는지 확인한다. 문서 전용 HEAD 상승은 운영이 뒤처졌다는 판정 근거가 아니다. 배포 기록의 **제품 소스 revision**을 기준으로 한다.
4. 스크립트 헤더·옵션·Compose의 현재 이미지 해석을 읽는다. 과거 `:latest`나 경로를 추정하지 않는다. 이 런북에 적힌 명령을 지시서에서는 실제 실행 경로·입력으로 확정한다.

## 출고와 수집기·재결속 순서 (2026-10-20 추가)

판본이 바뀌는 출고는 core 기동 직후부터 공식 달력 재결속 전까지 국장 달력 결속이 판본 불일치로 무효다. 그 사이 중단 캠페인이 자동 재개되면 국장 저장이 `market calendar proof ID empty`로 실패한다(committed=false, 부분 쓰기 없음; 2026-10-19 23:38 실측, 진단 기록 spl/p8/candle-proof-diag-20261020.md). 따라서 **출고 전 수집기 drain → 출고(core healthy 대기 포함) → 재결속 write·readiness 확인 → 수집기 resume** 순서를 지킨다. 일시정지 파일은 core 재기동 뒤에도 유지된다. resume 를 빠뜨리면 미장 05:00·국장 20:10/20:30 정기 갱신이 모두 멈춘다(국장 KRX 는 2026-10-22 부터 20:10).

## 정본 실행 경로

승인된 전체 배포의 진입점은 아래다. 각 명령의 종료 코드와 로그를 남긴다.

```bash
bash scripts/deploy-compose.sh --check
bash scripts/deploy-compose.sh --build-only
bash scripts/deploy-compose.sh
bash scripts/deploy-compose.sh --verify
```

`--build-only`는 **배포 승인 뒤 기본 실행 전에 반드시 먼저 실행해 exit 0 을 확인하는 빌드 게이트**다(2026-09-26 C-6 결정). 최종 소스 검사(`validate-all --full`)는 이미지를 빌드하지 않으므로 그 통과가 이미지 빌드를 보증하지 않는다. 검수한 이미지와 최종 실행 이미지의 일치는 확인한다.
기본 실행은 coordinator를 먼저 교체하고 firewall identity가 healthy인 뒤 나머지를 교체한다. 이 순서를 손으로 나열한 `up -d --no-deps`로 대체하지 않는다. 앞 단계가 실패하면 로그를 보존하고 복구·재개할 단계와 이미 바뀐 상태를 확인한다. 전체 절차를 무조건 반복하지 않는다.

현재 `--verify`는 전체 source 이미지·실행 컨테이너의 revision이 실행 디렉터리 HEAD와 같은지 확인한다. NXT 게이트·전체 readiness·운영 설정 무오염까지 증명하지 않는다. 부분 배포에는 그대로 적합하지 않을 수 있다. 승인된 부분 배포를 전량 배포로 조용히 넓히지 말고, 고정 지시서에 서비스별 이미지 식별·실행 revision·설정·readiness·NXT 검사로 된 대체 기준을 적는다. 전체 `--verify` 실패는 실패 그대로 기록한다.

## 운영 설정·이미지 확인

실행 컨테이너의 이미지 ID/digest·revision·상태를 배포 대상과 비교한다. `docker inspect`는 필요한 필드만 조회하고 전체 환경변수나 인증값을 출력하지 않는다.
`com.docker.compose.project.config_files`와 명시한 실행 설정을 대조한다. 기본 배포는 정본 Compose를 사용한다. 스크립트의 승인된 `--namespace`/`--tag`/`--dev`가 만든 이미지 선택용 override는 의도와 해석 결과를 기록한다. 이 예외를 테스트 프록시·자격증명 공란·자동 갱신/재연결 중단 설정의 운영 잔류 허용으로 확대하지 않는다.
검증용 overlay는 별도 verify 프로젝트에서 사용한다. 운영에 남았으면 원인·현재 영향·승인된 복구 절차를 정한 뒤 정본 경로로 복구한다. 낡은 태그를 손으로 덮어써 revision 검사만 맞추지 않는다.

## Candle 공식 전환 출고 이월 (2026-10-15 Codx)

Candle의 최종 source 검사와 runtime 인수를 구분한다. [0bc266e8 source 검수](/home/better0101/projects/mytradingdesk-backtest/docs/jobs/todo/split-review-candle/candle-full-repair-review-20261015/report.md)는 전체 full/image/runtime 통과 자체가 아니며, 최종 gate 결과는 `.sol-logs/P8-CANDLE-FINAL-GATE/report.md`를 확인한다. 이전 `1abc0885` image7 build-only 증거를 새 후보 이미지로 승격하지 않는다. 최종 source image7 build·main 반영·기동은 Root 최종 gate 후 별도 실행 지시에서 고정한다.

[검증된 snapshot](/home/better0101/projects/mytradingdesk-backtest/docs/jobs/todo/split-review-candle/u10-exec/snapshot-final-20261015/report.md)의 원본/사본 manifest SHA `6a2ee0a9bf5935980320393481e1127e01bce634263ec2aca638dced783dfc9b`, `106357053363`파일바이트/`1312139`항목과 secret/token/env 제외를 인계한다. stopped/paused 8서비스는 계획된 상태이며 테스트 준비가 이를 복구할 사유가 아니다. 운영은 실제 `/home/better0101/projects/mytradingdesk-backtest`의 기존 Compose/env/data bind·프로젝트 `mtd-backtest`를 사용한다. Candle gateway/core는3097/3098이고 아래2997/2998 기록은 WTS다. 검증 worktree `./data`와 검사용 env로 운영을 띄우지 않는다.

운영 담당은 snapshot 직전 system scope host unit 원상태를 사용한다. snapshot 완료 뒤 backtest egress timer/필요 refresh를 복구하여 새 coordinator firewall-ready를 먼저 충족하고, 나머지 기동·동일 revision producer/양 reader·세 계약 SHA·raw/source 배선·손실 가드·readiness/GET 인수를 완료한다. candle-quality는 인수 후 원상태로 복구하고 WTS units는 변경하지 않는다. official 모드/schema4 binding에는 legacy C 전진 의미를 붙이지 않으며 기존 schema3/C20260905·원장·CSV·raw/proof는 검증된 snapshot으로 보존한다. 고정입력·trial은 후속 실행 지시 범위이며 본실행11D/23WMY는 별도다. 신규 기동/복구 리허설을 실행했다고 표기하지 않는다.

## NXT 달력 게이트

현재 실행 중인 reader의 새 응답을 파일로 수집한다. 아래 주소는 기존 호스트 기록이므로 현재 포트 매핑도 대조한다.

- Rust: `GET http://127.0.0.1:${CORE_ENGINE_PORT:-3098}/health/ready`
- Go: `GET http://127.0.0.1:${API_GATEWAY_PORT:-3097}/api/health`
- 두 응답의 `calendar_reader` 아래 상태·reader_revision·계약 정보, `nxt_calendar.status`를 확인한다.

현재 승인 watermark C는 기존 `data/shared/market-calendar/nxt-cutover.json`에서 확인한다. 필요 시 허용된 운영 도구로 같은 컨테이너 경로 `/app/data/shared/market-calendar/nxt-cutover.json`을 읽는다. 오늘 날짜나 과거 기록의 값을 C로 추측하지 않는다. 새 reader 배포 전에 현재 C와 파일의 필요한 식별값을 보존한다.

확인한 데이터 루트·새 readiness 파일·승인 C·계약 파일을 아래 변수에 넣는다. 이 명령은 **쓰기 없는 검증**이다. 존재하지 않는 `--verify-only` 옵션을 붙이지 않는다.

```bash
python3 scripts/nxt-calendar-cutover.py \
  --data-root "$DEPLOY_DATA_ROOT" \
  --rust-readiness "$RUST_READINESS_FILE" \
  --go-readiness "$GO_READINESS_FILE" \
  --watermark "$APPROVED_WATERMARK" \
  --contract "$SLOT_CONTRACT_FILE"
```

계약 파일의 저장소 경로는 `apps/open-trading-api/contracts/candle-slot-contract.json`이다. 입력 파일은 배포 소스와 실제 운영 root에 연결돼 있어야 한다. 데이터 접근 권한 오류는 게이트 통과가 아니다. **스크립트와 계약 파일은 실행 중 리더와 같은 리비전의 것**을 쓴다(2026-09-20 실측: main의 새 검증기·바뀐 계약 파일로 구 리더를 검증하면 `boundary proof writer mismatch`·`candidate differs from raw evidence replay`로 실패하지만 배포 리비전 `git archive`의 스크립트·계약으로는 통과). 배포 리비전이 다르면 그 리비전의 `scripts/`와 `contracts/candle-slot-contract.json`을 임시 경로에 꺼내 실행한다. 실행에는 운영 data root 읽기 권한(root)이 필요하다.
reader revision이 불변이면 쓰기 없는 검증으로 확인한다. revision이 바뀌면 기존 cutover의 reader 결속 때문에 NXT가 unready일 수 있다. 그때는 양 reader 자체의 건강·동일 revision·계약/원문 증거를 먼저 확인하고, 승인된 재배포 범위에서 **기존 C를 유지한 재결속**으로 동일 명령 끝에 `--write`를 붙인다. 아직 재결속 전인데 최종 NXT ready를 먼저 요구하는 순환 조건을 만들지 않는다.
**W-N18S(2026-09-21, 브랜치 w-n18s 32864e35+) 배포 시 추가 게이트** — 국내 세션 계약 정본에 시행일 selector(2026-09-14 KRX 애프터마켓 16:00~20:00)가 들어가며 `candle-slot-contract.json`의 참조 SHA가 바뀐다. 따라서 그 리비전을 배포할 때는 reader revision 변경과 같게 취급해 **운영 cutover artifact를 새 계약으로 재생성·재검증**(위 명령을 배포 리비전의 스크립트·계약으로 실행, 기존 C 유지 재결속)한 뒤 NXT ready를 확인한다. 기존 artifact와의 호환은 브랜치 검수(Astra, 읽기 전용)에서 확인하지 않았으므로 배포 담당의 실측이 필요하다. 모바일 세션 라벨은 W-N15 소유로 별도 배포 단위.
쓰기 성공 뒤 양 readiness를 새로 수집해 NXT ready·reader revision·C를 확인하고 쓰기 없는 명령을 다시 실행한다. `written=true/false`, 종료 코드, 확인한 실제 C를 기록한다. C 전진은 별도 데이터 승격 판단이며 reader 재배포만으로 승인되지 않는다.

## W-A1 ④ writer receipt 공유 디렉터리 준비 (2026-09-21, 브랜치 w-a1-4 967d15a4 배포 전 필수)

- 계약(`w-a1-receipt-contract-draft-20260920.md` v0.6 §디렉터리): 호스트 `${SHARED_DATA_DIR:-./data/shared}/writer-authority/`를 **ls-market-feed에 rw, core-engine에 그 하위 디렉터리만 `:ro` overlay**로 마운트한다(compose 571행 core ro, 793행 feed rw). 공개 envelope/body 두 파일만 이 디렉터리에 발행되며 비공개 authority receipt·ledger는 feed 전용 경로에 남는다.
- 배포 전 준비: (1) 디렉터리 생성 `install -d -o 65532 -g 65532 -m 0755 "${SHARED_DATA_DIR:-./data/shared}/writer-authority"` — 계약대로 디렉터리 0755·파일 0644·소유 65532:65532(`LS_FEED_AUTHORITY_UID/GID`, compose 779-780행과 동일)이어야 feed가 쓰고 core가 읽는다. 이미 있으면 소유권·모드만 맞춘다. (2) `docker compose config`로 두 마운트 줄이 정확히 그 하위 경로인지와 core 쪽이 `:ro`인지 확인. (3) 기동 뒤 feed 로그에서 첫 receipt 발행(envelope·body 파일 생성·heartbeat 30초)과 core 로그의 계약 digest 게이트 통과(`EXPECTED_N17_CONTRACT_SHA256` 일치)를 확인한다. 불일치면 core는 `authority_unverified`로 fail-closed되며 기존 지표 계산은 계속된다(N16:278).
- 롤백: 마운트 두 줄을 제거해도 디렉터리는 남겨 두고(다음 배포에서 재사용), 파일 삭제는 feed 정지 뒤에만.

## LS 피드 UID 65532 전환 (2026-09-23 첫 배포 실측)

`ls-market-feed` 이미지는 `USER 65532:65532` 로 돈다(이전 운영본은 root). 전환 배포 전에 아래를 모두 준비한다. 하나라도 빠지면 피드가 기동 실패하거나 LS 연결 0 으로 남는다.
- `install -d -o 65532 -g 65532` 로 `data/ls-feed-authority`(0700)·`data/shared/writer-authority`(0755)·`data/shared/index-observations`(0700) 생성, `data/shared/last-known-quotes` 는 `chown -R 65532:65532`.
- 새 피드 이미지로 `docker compose run --rm --no-deps ls-market-feed authority-init` 1회(일반 기동은 authority 가 없으면 fail-closed).
- coordinator 키 `data/secrets/ls-coordinator/ls-coordinator-market-feed.key` 를 피드가 읽게 **그룹만** 65532 로(`1000:65532 0640`). 증상: 피드 health `last_error_class=configuration`, `connected_shards=0`. 값은 출력하지 않는다.
- core 는 기동 복구에 약 3분 반이 걸린다(9/23 배포 실측). 예전 healthcheck 유예(`start_period` 10초)에서는 unhealthy 로 판정돼 의존 서비스가 `created` 로 남았다 — 그때는 core readiness 200 을 확인한 뒤 정본 배포를 다시 실행해 나머지를 올린다(설정이 같은 core 는 재생성되지 않는다).
- 코어 healthcheck `start_period` 는 300s(`x-healthcheck-core`, 2026-09-24) — 기동 복구 약 3분 30초 실측에 여유를 더한 값이다. api-gateway 는 코어 healthy 뒤에 뜨므로 `x-healthcheck-engine`(10s)을 그대로 쓴다.
- `validate-all --full` 은 이미지를 빌드하지 않는다. 배포 전 `--build-only` 로 빌드 실패를 먼저 드러낸다.

## LS 실시간 세션 예산 (2026-10-01 LS 유량제어, F1 A0-min)

- LS 는 10/1 부터 **앱키당 실시간 세션 3·세션당 구독 200(TR×종목)**. F2 ①~③의 `FEED_FILL_BUDGET_MODE=legacy`에서는 주문 키 피드 2세션·코어 체결 소켓 1세션, ④의 `f2`에서는 피드 3세션이다. 시스템 세션은 두 모드 모두 SC1/AS1을 먼저 등록한다. 추가 LS 키(#2~)의 피드 3세션 예산은 그대로다.
- 배포 뒤 확인: 피드 health 의 주문 키 세션 ≤ 3(`investor_shards` 는 0), `session_registrations` ≤ `session_subscription_budget`(195), `demand_overflow_symbols`(초과로 미구독된 종목 수), `demand_unknown_codes`, `demand_pending_removals`(다음 07:55 재접속 때 해제될 종목 수). #1의 `fill_notice` 등록 TR·상태·마지막 수신 시각과 코어 대사 로그도 함께 본다.
- 피드를 띄울 때 `LS_FEED_MARKETS`·`LS_FEED_OVERSEAS_UNIVERSE` 를 셸 env 로 덮지 않는다 — 새 피드에서 둘은 조회표 범위일 뿐이고, `LS_FEED_MARKETS=none` 이면 국장 관심종목을 찾지 못한다(9/23 응급처치 때 쓴 설정).
- `scripts/ls-socket-probe.py`·`ls-investor-trkey-verify.py` 는 같은 운영 키로 세션을 연다. 10/1 뒤 피드가 떠 있을 때 실행하면 세션 한도를 넘긴다 — 피드를 멈춘 창에서만 쓴다.

### F2 체결통보 단일 전환·되돌리기

전환 전 격리 fixture로 피드 → Redis → 게이트웨이 SSE → 코어 왕복 3회와 재접속·07:55 재구성·하트비트 중단 시 `Closed` 뒤 REST 대사 복구를 확인한다. 실주문으로 검증하지 않는다. **순서 고정:**

1. **피드**를 `FEED_FILL_BUDGET_MODE=legacy`로 배포한다. 피드 health의 `fill_budget_mode=legacy`, LS 주문 키 한도 2, 한투 총 구독 예산 40과 `kis_order_key_wanted` 양보를 확인한다. F2-2/3의 LS SC1/AS1·한투 H0STCNI0/H0GSCNI0 등록 코드는 이 모드에도 있다. 코어 소켓이 한투 키를 점유하면 피드 한투 #1은 양보하므로 등록 공백은 REST 대사로 확인한다.
2. **게이트웨이**를 배포한다. `/internal/fills/stream`의 HMAC 인증, LS·한투 각각의 status 및 5초 hb, Redis `md:fill:status:*` 전달을 내부에서 확인한다.
3. **코어**를 `FILL_NOTICE_SOURCE=gateway`로 배포한다. 두 공급자의 SSE 등록·hb, 소켓 미개방과 `Closed` 시 supervisor 재접속·15초 REST 대사를 확인한다. 코어 한투 소켓 해제 뒤 피드는 다음 재접속에서 `kis:0`을 되찾아 통보를 등록한다.
4. **피드 설정**을 `FEED_FILL_BUDGET_MODE=f2`로 바꾸고 재기동한다. health의 모드, LS 주문 키 3세션, 한투 #1 종목 예산 38·통보 2·호가 예약 1, 양보 해제, 두 공급자의 등록·마지막 수신 시각을 확인한다. 추가 한투 키(#2~)는 총 40칸이다. 첫 실전 잡 날 키 현황과 코어 REST 대사 로그를 관찰한다.

**되돌리기는 ④→③ 역순:** 먼저 피드를 `legacy`로 재기동해 LS 피드 세션 ≤2, 한투 양보 복원, 코어 gateway SSE의 상태·REST 대사를 확인한다. 그 다음 코어를 `FILL_NOTICE_SOURCE=socket`으로 재기동해 소켓 등록과 대사를 확인한다. 게이트웨이·피드의 선행 배포분을 되돌릴 필요가 있으면 코어 소켓 확인 뒤 ②→① 순으로 진행한다. 피드가 `f2`인 동안 코어 소켓 모드를 켜지 않는다.

## F1 A1 배포 (2026-09-24~)

- **스크리너 컨테이너 정리**: A1 부터 compose 에 `market-screener` 가 없다. `deploy-compose.sh` 는 `--remove-orphans` 를 쓰지 않으므로 배포 뒤 옛 컨테이너가 남는다. 배포·확인 뒤 `docker stop mytradingdesk-market-screener-1 && docker rm mytradingdesk-market-screener-1` 로 지운다(이미지는 남겨도 된다). Redis 의 `md:screener:*` 키는 소비자가 없어 TTL 없이 남아도 무해하지만 정리하려면 `DEL md:screener:candidates md:screener:metadata`.
- **체결통보는 주문 키 전용(9/24 사용자 결정)**: 체결통보는 주문을 낸 키로만 온다 — 한투는 HTS ID 짝 앱키에서만 등록된다(다른 키로 등록하면 `OPSP0017` 후 연결 종료, 9/24 실측), LS 는 계좌에 묶인 앱키라 구독 키의 SC1/AS1 은 다른 계좌 체결이다. F2 전환 뒤 피드의 LS #1 시스템 세션에 SC1/AS1, 한투 #1 세션에 H0STCNI0/H0GSCNI0를 등록한다. 코어는 게이트웨이 내부 SSE를 소비한다. 추가 구독 키(#2~)에는 체결통보를 등록하지 않는다.
- LS 는 SC1 만으로 국내 통보 정상, AS1 은 해외 권한 필요. AS1 등록이 거절되면 키 현황의 AS1 `unavailable`·`rsp_cd`를 확인하고 미장 잡은 `Closed`와 15초 REST 대사를 유지한다.
- **LS 구독 키 입력**: 운영 `.env` 에 `LS_WS_APP_n`·`LS_WS_SEC_n`(선택 `LS_WS_NAME_n`, n=1..3)을 추가하고 `ls-coordinator` 와 `ls-market-feed` 를 다시 띄운다. 키 값은 코디네이터만 받는다. 화면 번호는 주문 키가 `LS #1`(주문/구독 겸용), 추가 키가 `LS #2`부터다(`LS_WS_NAME_n` 은 번호 뒤에 붙는다). 주문 키와 같은 값을 넣으면 #1 로 합쳐져 따로 보이지 않고 세션도 늘지 않는다(9/24 사용자 결정).
- 확인: 시스템 현황 '실시간 키 현황'에서 키별 세션 ≤ 한도(주문 키·구독 키 각각 3), 세션별 등록 ≤ 195(+ 데스크 호가 예약 5), 주문 키의 SC1/AS1 등록·마지막 수신 시각.

## F1 B 한투 실시간 키 (2026-09-24~)

- **입력**: 운영 `.env` 에 `KIS_WS_APP_n`·`KIS_WS_SEC_n`(선택 `KIS_WS_NAME_n`, n=1..3, 계좌번호 불필요)을 추가하고 `ls-market-feed` 만 다시 띄운다. 키 값은 피드만 받는다(compose). 한투 주문 키(`KIS_PROD_APP`/`KIS_PROD_SEC`)는 따로 넣지 않아도 `한투 #1`(주문/구독 겸용, ID `kis:0`)로 구독하고, 추가 키는 `한투 #2`부터다(9/24 사용자 결정). 피드는 `KIS_ORDER_APP`/`KIS_ORDER_SEC`를 approval_key 발급에, `KIS_HTS_ID`를 #1 체결통보 등록에 쓴다. 계좌번호·HTS ID는 상태 화면·로그에 노출하지 않는다. 주문 키와 같은 값을 `KIS_WS_APP_n` 에 넣으면 #1 로 합쳐진다. 앱키당 실시간 세션은 1개이며 피드가 #1에서 시세와 통보를 함께 받는다.
- **한도(2026-09-24 실측, 두 키·같은 IP)**: 세션당 **41건**(42번째부터 `OPSP0008 MAX SUBSCRIBE OVER`), 앱키당 세션 **1개**, 두 키로 동시에 80건을 0.002초에 등록해도 IP 단위 거절 없음. #1은 통보 2건·데스크 호가 1칸을 빼고 종목 구독 38건, 추가 키(#2~)는 데스크 호가 1칸을 빼고 40건을 쓴다.
- **데스크 호가**: 게이트웨이가 `data/shared/market-feed/desk-orderbook-demand.json`(90초 만료)에 데스크가 연 호가 종목을 적고, 세션마다 예약칸(LS 5·한투 1)을 가장 최근에 연 종목의 호가에 쓴다(화면 '데스크 호가(예약칸)'). 데스크가 닫히면 그 호가만 해제한다.

## LS 호가 방식 B·등록 단위 해제·IP 등록 속도 (2026-09-24 사용자 결정)

- **호가**: LS 도 한투처럼 실전 봇 종목만 호가를 늘 받고, 나머지는 체결 1칸이다. 데스크에서 연 종목은 세션 예약칸(5)으로 호가를 붙인다. 세션당 계획 예산 195.
- **등록 단위 해제**: 수요에서 빠지거나 다른 키로 옮긴 종목, 끝난 데스크 호가, 실전 봇이 멈춘 종목의 호가는 재접속 없이 한 건씩 해제한다(LS `tr_type 4`, 한투 `tr_type 2`). 체결 해제는 그 영수증을 은퇴시키고, 해제 뒤 늦게 온 프레임은 버린다(`releasedFrames`). 옮길 키의 세션이 아직 없으면 다음 재접속 때 옮긴다.
- **IP 등록 속도**: LS 공지(2025-03-17) — 실시간 등록은 **공인 IP 단위 초당 100회**, 넘으면 1초 거부. 피드의 모든 LS 세션이 등록·해제를 초당 80회로 나눠 쓴다(`registrationPacer`).
- **배정**: LS 키가 먼저 찬다. 한투 키는 LS 가 다 찬 뒤의 종목과 사용자가 옮긴 종목만 받는다. 한투 미장은 주간거래(ET 20:00–04:00)면 R+BAQ/BAY/BAA, 그 밖에는 D+NAS/NYS/AMS 로 구독하고, 경계에서 그 한투 세션만 재접속해 바꾼다(피드 로그 `US session phase changed`). 미국은 모든 구간 무료(9/24 공식 문서). 미장 호가는 공식 문서상 무료 10호가(나스닥 마켓센터 호가, 2026-09-24 API 전체문서 엑셀 확인).
- **방화벽**: `ops.koreainvestment.com:21000`(실시간)과 `openapi.koreainvestment.com:9443`(approval_key 발급)은 막혀 있지 않다(2026-09-24 피드 컨테이너 네트워크에서 TCP 연결 실측). `mtd_ls_egress` 는 8080·9443 의 LS 대상만 제한한다.
- 확인: '실시간 키 현황'에서 한투 #1이 `활성`·세션 ≤ 1·통보 H0STCNI0/H0GSCNI0 등록·종목 예산 38(+통보 2·데스크 1), 다른 키는 예산 40(+데스크 1)인지 확인한다. 한투로 받는 종목의 `md:last:*` 에 `source=kis`, 분봉에 `source=kis_realtime_capture`. approval 실패는 피드 로그 `kis approval unavailable: http <code>`(본문·키 없음).

## 장애·완료

컨테이너의 `.State.ExitCode`만으로 종료 원인을 확정하지 않는다. 현재 상태·restart count·OOMKilled·관련 로그를 대조한다. 광범위한 재시작/롤백 전에 승인된 복구 범위와 이미지·데이터 호환성을 확인한다. 운영 상태 변경이나 원장 수리를 검수 실험에 끼워 넣지 않는다.
완료 보고에는 대상 제품 revision·서비스, 이미지/컨테이너 일치, 설정 확인, readiness, NXT 실제 명령 결과, 초기 실패와 재개 결과, 미완료 운영 관측을 구분한다. “아무도 실행하지 않는 경로는 아무도 검증하지 않는다.”

## 국장 일봉 복구 배포 (2026-09-24 KR-A/B, 10/5 이전 필수)

- 대상: 코어 이미지(KR-1~6) + 게이트웨이(`calendar_wait` 통과) + 프런트(라벨). env 추가 없이 기본값으로 동작한다(`CANDLE_UPDATE_ENABLED=true` 유지, 새 env 7개는 `.env.example` 주석). `N1_KR_CALENDAR_KIS_FIRST_ROW_EMERGENCY` 는 CAL-0f(2026-09-27)로 코드에서 제거돼 no-op 이다(compose·`.env.example` 잔존 줄은 backlog 정리 대상).
- 배포 전: `data/candle-store/index/krx/D/101.csv` 마지막 행(현재 9/3)·`market-ledger.json` 의 `kr/krx/20260904..` 가 `unverified` 인지 기록.
- 첫 거래일(9/28 추정 — 9/25 휴장 여부는 운영 투영 파일·KRX 표로 확인) 관찰 항목과 인수 기준은 `docs/open-trading-api/system-status-operator-runbook.md` 「국장 일봉 달력 확정 대기·재시도·경보」.
- 10/5 이후로 밀리면 `CANDLE_UPDATE_WINDOW_DAYS_D=60` 1회 수동 실행(런북 참조). 되돌리기는 코어 이전 revision.

## WF-2 원장 pending 인수

`deploy-compose.sh --verify`는 실행 상태·revision 확인이며 readiness 검사가 아니다.
core `/health/ready` 및 gateway `/health/ready`·`/api/health` 응답을 별도로 보존한다.
core의 `series_ledger.pending_count`와 `pending_reasons`(사유별 좌표 수)를 함께 기록한다.
검증된 좌표 한정 pending은 다른 readiness 조건이 정상이면 HTTP 200·최상위
`status:"ready"`를 유지한다. 이는 pending 0건이나 전체 원장 정상의 증거가 아니다.
게이트웨이는 해당 상세를 `upstream`의 `name:"rust"` 항목 `payload.series_ledger`에 전달한다.

인수자는 pending 좌표·사유 로그와 보존된 WAL·descriptor·canonical·proof·receipt를
대조하여 건별 후속·담당을 기록한다. pending 좌표는 성공 coverage·완료 증명·다음
PREPARE가 거절되며, 정상 좌표 진행 여부를 별도로 확인한다. 제한 접근 redo가
APPLIED까지 완료되면 개수·사유가 갱신된다. descriptor/page 범위 불명은
`failure_scope:"scope_unresolved"`, owner·ACTIVE/root·공개 내구성·열거 실패는
`failure_scope:"global_trust"`로 전역 not_ready·쓰기 보류한다. 해당 보류는 명시
inspect/복구·재기동으로 경계를 재확인하기 전 임의로 해제하지 않는다.

최종 통합 게이트에서 승인된 운영 복제본을 `--network none`으로 기동해 readiness·pending
인수와 compose 의존 서비스 기동을 확인한다. 합성 fixture/HTTP 테스트 결과로 이 실기동을
대체하지 않는다. 운영 데이터·Docker 접근이 금지된 구현 잡은 이를 필수 이월로 보고한다.
— Codx

## CALIMP P2 → P3: reader-first and historical proof migration

2026-10-19 P2 prepares readers and an offline migration command only. **No P2
production write, POST, restart or deployment is authorized.** U10 and periodic
collection keep their current inputs. The previous NXT/C1 rebind procedure above
continues to apply while a date still uses legacy official evidence.

Before removing C1 generation/rebinding in P3, the integration owner must:

1. Retain the prior reader image/revision and a coherent backup of the legacy
   market ledger, C1 raw/generation, binding and contracts. Keep the matching
   producer stopped during the separately approved switch/rollback window.
2. Run the P2 `--freeze-calendar-history INPUT_DATA_ROOT NEW_OUTPUT_DIRECTORY`
   command against an approved read-only capture with a valid legacy binding.
   Use the capture's `IMAGE_REVISION` and contract files; never relabel a binding
   to bypass validation. The output directory must be new and outside the input.
   Compare date/state, resolved windows/unknowns, close and W/M/Y results before
   installing the archive and candidate ledger. Map `frozen-history.json` to
   `shared/market-calendar/frozen-history.json` and `market-calendar-ledger.json`
   to `shared/market-calendar/market-ledger.json` in the approved candidate only.
   The tool does not install them.
3. Complete P1 difference adjudication and formal P2 review. Prepare the imported
   schema-3 row proofs with the exact P1 projection and immutable external
   bundles/state under `shared/market-calendar/import`. The P2 reader consumes
   only rows explicitly tagged with the new proof; it does not overlay production
   from a merely downloaded bundle. Any refresh/writer scheduling remains P3.
4. Under separate deployment permission, deploy readers with legacy data first;
   verify the same judgments. Only then install the frozen file, imported bundle
   and candidate ledger as a coherent generation. Verify date GET/readiness,
   boundary_wait, minute windows and U10 target_period_closed. Defer producer
   removal to P4. Do not let the old C1 reconciler overwrite a new-proof ledger.

Rollback **before** producer transition can restore the prior image and its
matching legacy binding. Rollback **after** transition requires the saved legacy
ledger/C1 raw/binding/contract set as well as the image: the previous reader does
not understand import/frozen proofs and withholds their dates. New-format data
must not be left under an old reader and called a successful rollback. Storage
OHLCV is not migrated by this command; calendar authority and completeness
judgments are what change. If the coherent backup is missing, stop the switch
and retain the new reader; do not synthesize historical proof or refresh its age.

— Codx
