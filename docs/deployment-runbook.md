# 캔들 스택 배포·운영 확인 런북

이 문서는 배포가 승인된 제품 작업에서만 사용한다. 공통 권한·완료 기준은 내부 운영 규칙(PROJECT_RULES.md, 공개 패키지 제외), 구현 담당 모델은 AGENTS.md가 정본이다. 문서·스킬만 변경한 커밋을 배포하거나 운영을 재기동할 이유로 사용하지 않는다.

## 실행자·판정자

구현을 지시한 부총괄 Neon이 고정 후보를 검수하고 최종 필수 검사를 직접 실행한다. Neon이 직접 수정한 후보의 검수는 별도 Neon 세션(`neon-review-<작업>`)이 맡는다(2026-12-16 사용자 지시로 Opus 검수 대리 금지). 총괄은 같은 후보의 검수·검사 증거를 확인하고 통합 직전 감사와 통합을 수행한다.

배포와 승인된 운영 명령은 총괄이 띄운 운영 전용 Neon(`neon-ops`)이 실행한다. 운영 전용 Neon의 한도에 도달해도 Opus로 대리하지 않으며, 한도 동안은 총괄이 직접 챙기고 Neon 복귀 즉시 `neon-ops`가 이어받는다. 인계에는 고정 소스·이미지·서비스·절차·현재 승인된 달력 watermark·통과 기준·복귀 방법을 넣는다.

환경 승인이 필요한 명령은 해당 승인 경로로 실행한다. 운영 담당이 실행할 수 없으면 미실행 명령·인계 담당·관련 오프라인 검사와 그 한계를 기록하고 배포를 미완료로 둔다. 운영 게이트 통과는 실제 운영 검사로 확인한다.

## 배포 대상과 소스

1. 지시서의 배포 대상 소스를 확정한다. 작업트리에 다른 작업의 staged·unstaged·untracked 제품 입력이 있으면 그 루트에서 빌드하지 않는다. 승인된 제품 후보만 포함하는 고정 사본과 명시한 Compose 프로젝트·데이터 경로로 실행 환경을 준비한다. 사본의 상대 volume 경로가 다른 데이터 디렉터리를 가리키지 않는지 확인한다.
2. `git show --name-only --format='' <대상 SHA>`의 변경 경로를 `docker-compose.yml` 및 `scripts/source-build-images.tsv`와 대조한다. `backtester/frontend`는 backtester-ui 소스다. 삭제된 strategy_builder·workspace/live UI를 빌드 대상으로 넣지 않는다. 공용 frontend-shared 변경은 남은 백테스터 미러 소비자를 확인한다.
3. 현재 운영 revision에서 목표 revision까지 추가 제품 변경이 포함되는지 확인한다. 문서 전용 HEAD 상승은 운영이 뒤처졌다는 판정 근거가 아니다. 배포 기록의 **제품 소스 revision**을 기준으로 한다.
4. 스크립트 헤더·옵션·Compose의 현재 이미지 해석을 읽는다. 과거 `:latest`나 경로를 추정하지 않는다. 이 런북에 적힌 명령을 지시서에서는 실제 실행 경로·입력으로 확정한다.

## 출고와 수집기·재결속 순서 (2026-10-20 전환 이력, 현행 실행 근거 아님)

BT-DEGATE 출고는 실제 writer drain·필수 소스 검사·이미지/자료 호환 확인 뒤 승인된 반영과 resume을 수행한다. 달력 재결속·달력 healthy는 정상 공급자 봉 사용 허가가 아니다. 첫 새 쓰기와 복귀는 아래 「BT-DEGATE 데이터 스냅샷·복귀」를 따른다. 아래는 이전 전환 실패와 당시 순서를 보존한 기록이다.

판본이 바뀌는 출고는 core 기동 직후부터 공식 달력 재결속 전까지 국장 달력 결속이 판본 불일치로 무효다. 그 사이 중단 캠페인이 자동 재개되면 국장 저장이 `market calendar proof ID empty`로 실패한다(committed=false, 부분 쓰기 없음; 2026-10-19 23:38 실측, 진단 기록 spl/p8/candle-proof-diag-20261020.md). 따라서 **출고 전 수집기 drain → 출고(core healthy 대기 포함) → 재결속 write·readiness 확인 → 수집기 resume** 순서를 지킨다. 일시정지 파일은 core 재기동 뒤에도 유지된다. resume 를 빠뜨리면 미장 ET 16:00·국장 20:10/20:30 정기 갱신이 모두 멈춘다(국장 KRX 는 2026-10-22 부터 20:10).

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

전체 `--verify`는 source 이미지와 실행 컨테이너의 revision을 실행 디렉터리 HEAD와 대조한다. 문서 커밋으로 HEAD가 승인 제품 판본보다 앞서거나 변경 서비스만 재빌드하는 승인된 부분 반영에서는 `bash scripts/deploy-compose.sh --verify --manifest <PATH>`로 승인된 기대값을 대조한다.

Manifest는 JSON 최상위에 `schema_version: 1`과 `services` 객체를 둔다. `services`의 키는 `scripts/source-build-images.tsv`의 7개 서비스와 정확히 일치해야 한다. 각 값은 `revision`(로컬 Git에 존재하는 커밋의 소문자 40자리 SHA)과 `image_id`(`sha256:`에 소문자 64자리 hex가 붙은 이미지 ID)를 담는다. 서비스별 로컬 Compose 이미지 태그와 단일 running 컨테이너가 두 값에 모두 일치해야 통과한다.

기대값은 승인된 빌드 및 보존 이미지 기록에서 가져온다. 누락, 추정, 실행 컨테이너에서의 역생성을 금지한다. 설정, readiness, NXT 게이트는 배포 지시서에 따라 별도로 확인한다.

## 게시 절차 — 이미지 태그·다중 아키텍처 (IMG-TAG)

공개 이미지 네임스페이스는 `fentanest/`(`fentanest/mytradingdesk-backtest-*`, 7개)로 고정한다. 사용자는 `docker compose pull`로 받는다.

- **태그**: compose 는 `fentanest/<image>:${IMAGE_TAG:-latest}`. `.env`의 `IMAGE_TAG`(기본 `latest`)로 고정 버전을 고른다. 셸 환경변수 `IMAGE_TAG`는 배포 스크립트가 거부하며, 일회성 변경은 `--tag`/`--dev`/`--namespace`만 쓴다.
- **게시(단일 아키텍처, 호스트 아키텍처)**: `bash scripts/build-images.sh --tag vX.Y.Z --with-latest` — 빌드 후 revision 라벨을 대조하고 `vX.Y.Z`와 `latest`를 둘 다 push 한다. `--with-latest` 없이 `--tag`만 주면 그 태그만 올린다.
- **게시(다중 아키텍처)**: `bash scripts/build-images.sh --tag vX.Y.Z --with-latest --multi-arch` — 2단계로 `docker buildx bake`(push 없음, linux/amd64,linux/arm64, 빌더 캐시에만) → 첫 bake 직후 `require_clean_build_inputs`(HEAD 불변·작업 트리 clean·Compose 해석 결과 불변)를 다시 검사하고, 통과해야만 `buildx bake --push`(캐시 적중)로 게시한다. 태그는 서비스별 `--set <service>.tags=`로 전달하며, `latest`는 `buildx imagetools create`로 복사한다. 다중 아키텍처 이미지는 로컬에 적재되지 않아 로컬 revision 대조를 생략한다(라벨은 이미지에 포함). buildx 빌더와 레지스트리 로그인이 필요하다.
- push·게시는 사용자 승인 뒤에만 실행한다.

## LEAN 이미지 올리는 절차 (BT #97-a)

`LEAN_ENGINE_IMAGE` 기본값은 `quantconnect/lean@sha256:<multi-arch digest>`로 핀 고정한다(`:latest` 금지). 올릴 때는 아래 순서를 지킨다.

1. **새 digest 조회**: 상류 `quantconnect/lean` 의 multi-arch manifest digest(`docker buildx imagetools inspect quantconnect/lean:latest`의 Digest)를 조회해 amd64·arm64 가 모두 들어 있는지 확인한다.
2. **임시 pull·격리 검증**: 새 digest 를 `docker pull` 하고, 운영 데이터·운영 컨테이너와 분리된 환경에서 `LEAN_ENGINE_IMAGE=<새 digest>`로 백테스트를 실제로 돌려 결과가 나오는지 확인한다. 운영 서비스는 건드리지 않는다.
3. **동시 교체**: 같은 digest 로 다음 여섯 곳을 한 커밋에서 바꾼다 — `docker-compose.yml`(`LEAN_ENGINE_IMAGE` 기본값), `.env.example`, `apps/open-trading-api/backtester/kis_backtest/lean/executor.py`(`DEFAULT_LEAN_IMAGE`), `apps/open-trading-api/backtester/kis_backtest/client.py`, `scripts/prefetch-lean-image.sh`, `tests/architecture/compose_contracts.py`. README 두 곳(`README.md`, `apps/open-trading-api/backtester/README.md`)의 기본값 표기도 맞춘다.
4. **확인**: `bash scripts/prefetch-lean-image.sh`가 새 digest 를 받고, `tests/architecture/compose_contracts.py`가 `@sha256:` 핀을 통과하는지 본다.
5. **롤백**: 이전 digest 로 위 여섯 곳을 되돌리는 커밋을 만들거나, 운영 `.env`의 `LEAN_ENGINE_IMAGE`를 이전 digest 로 지정해 `lean-backtester`만 재생성한다. 이전 digest 이미지는 호스트에 남아 있는 동안 즉시 쓸 수 있다.

## 운영 설정·이미지 확인

실행 컨테이너의 이미지 ID/digest·revision·상태를 배포 대상과 비교한다. `docker inspect`는 필요한 필드만 조회하고 전체 환경변수나 인증값을 출력하지 않는다.
`com.docker.compose.project.config_files`와 명시한 실행 설정을 대조한다. 기본 배포는 정본 Compose를 사용한다. 스크립트의 승인된 `--namespace`/`--tag`/`--dev`가 만든 이미지 선택용 override는 의도와 해석 결과를 기록한다. 이 예외를 테스트 프록시·자격증명 공란·자동 갱신/재연결 중단 설정의 운영 잔류 허용으로 확대하지 않는다.
검증용 overlay는 별도 verify 프로젝트에서 사용한다. 운영에 남았으면 원인·현재 영향·승인된 복구 절차를 정한 뒤 정본 경로로 복구한다. 낡은 태그를 손으로 덮어써 revision 검사만 맞추지 않는다.

## 무결성 재수집 (BT-DEGATE)

사용자가 등록한 무결성 재수집은 04~09시 창 없이 60초 주기로 진행되며, 자동 수집이 정지된 동안에도 기존 시도 상한·예산 안에서 재시도된다. 자동 생성 경로는 없다.

## Candle 공식 전환 출고 이월 (2026-10-15 Codx)

Candle의 최종 source 검사와 runtime 인수를 구분한다. `0bc266e8` source 검수 보고서(BT #66 에서 팀 보관함으로 이관된 과거 기록이며 이 저장소에는 없다)는 전체 full/image/runtime 통과 자체가 아니며, 최종 gate 결과는 `.sol-logs/P8-CANDLE-FINAL-GATE/report.md`를 확인한다. 이전 `1abc0885` image7 build-only 증거를 새 후보 이미지로 승격하지 않는다. 최종 source image7 build·main 반영·기동은 Root 최종 gate 후 별도 실행 지시에서 고정한다.

검증된 snapshot 보고서(`split-review-candle/u10-exec/snapshot-final-20261015/report.md`, BT #66 에서 팀 보관함으로 이관된 과거 기록)의 원본/사본 manifest SHA `6a2ee0a9bf5935980320393481e1127e01bce634263ec2aca638dced783dfc9b`, `106357053363`파일바이트/`1312139`항목과 secret/token/env 제외를 인계한다. 당시(2026-10-15 스냅샷 시점) stopped/paused 8서비스는 계획된 상태였고(현행 BT Compose는 7서비스이며 이 기록은 이월 당시 구성이다) 테스트 준비가 이를 복구할 사유가 아니다. 운영은 실제 `./`의 기존 Compose/env/data bind·프로젝트 `mtd-backtest`를 사용한다. Candle gateway/core는3097/3098이고 아래2997/2998 기록은 WTS다. 검증 worktree `./data`와 검사용 env로 운영을 띄우지 않는다.

운영 담당은 snapshot 직전 system scope host unit 원상태를 사용한다. snapshot 완료 뒤 backtest egress timer/필요 refresh를 복구하여 새 coordinator firewall-ready를 먼저 충족하고, 나머지 기동·동일 revision producer/양 reader·세 계약 SHA·raw/source 배선·손실 가드·readiness/GET 인수를 완료한다. candle-quality는 인수 후 원상태로 복구하고 WTS units는 변경하지 않는다. official 모드/schema4 binding에는 legacy C 전진 의미를 붙이지 않으며 기존 schema3/C20260905·원장·CSV·raw/proof는 검증된 snapshot으로 보존한다. 고정입력·trial은 후속 실행 지시 범위이며 본실행11D/23WMY는 별도다. 신규 기동/복구 리허설을 실행했다고 표기하지 않는다.

## NXT 달력 진단과 이전 재결속 기록

BT-DEGATE에서 달력 미발행·부재·미확인·만료·철회는 일정 진단이다. 정상 봉 수집·저장·집계·조회·백테스트의 전제가 아니다. 아래 C1 재결속 명령은 이전 전환 기록으로 현행 봉 사용 근거가 아니며 별도 승인된 달력 자료 복원에서만 검토한다. 원문·해시 검증과 기존 이력 보존은 유지한다.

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

### P3 운영 이후 달력 진단 (BT-DEGATE)

현재는 공개 번들 발행 상태·최근 시도·오류와 실제 날짜 GET의 미확인 사유를 기록한다. 첫 수신 실패나 `date_admissible=false`를 정상 봉 기능의 잠금으로 사용하지 않는다. core의 실제 복구 진행·서비스 상태와 달력 진단은 구분한다.

**아래 2026-11-04 출고 게이트는 이전 이력이며 현행 봉 사용·출고의 달력 준비 전제로 적용하지 않는다.**

외부 달력 import(CALIMP P3)가 운영 중이면 위의 C1 binding 재결속(`nxt-calendar-cutover.py --write`)과 W-N18S 재생성 절차는 **P3 이전 또는 P3 원복 시에만** 적용한다. P3 운영 이후 출고는 재결속 대상이 아니며, 이 도구는 P3 import current generation을 검증하는 경로가 아니다(BT-REL-FIX4 r1 실측: 읽기 검증 실패). reader 응답을 가공하거나 가짜 generation/revision을 넣고 `--write`하지 않는다. 대신 아래를 모두 확인한다.

- import `state.json`의 `last_attempt.ok=true`·`error=null`이고, 시각이 새 core 기동 이후의 attempt다.
- `state.current.bundle`·generation이 공개 manifest의 것과 같다.
- Rust·Go의 `calendar_reader`가 healthy이고 두 reader가 같은 revision이다.
- 실제 날짜 GET에서 NXT가 `confirmed_open`·`date_admissible=true`(proof kind `market-calendar-import-v1`)다.
- core `/health/ready`가 ready다. 기동 복구는 시간이 걸리므로 starting/unhealthy만으로 반복 재시작하지 않는다.

nxt-archiver는 P3에서 C1 scheduler를 호출하지 않으므로 core revision 변경만으로 동반 출고할 필요가 없다(BT-REL-FIX4 r2 근거). 정본 `deploy-compose.sh --verify`가 이 이미지 불일치로 멈추면 실제 결과를 기록하고 부분 대체 검증 범위를 명시한다.

비차단 판정: P0 기동 복구 시험(226행 부근)은 외부 manifest 네트워크 조회 시간에 따라 5초 폴링 경계에 걸려 실패할 수 있다(r1 약 5.38초 사례, r2 재실행 통과). 제품 결함·출고 차단으로 보지 않으며 기대값·대기시간을 고쳐 통과시키지 않는다.

## BT 출고 창·기동 복구·정비 확인 (2026-10-25 Codx)

현재 Compose는 7서비스/7이미지다. LS feed·Redis·체결통보 전환 명령은 삭제된 WTS 구성으로 현재 출고에 적용하지 않는다. 국장 캔들=한투·미장=LS이며 미장 자동 수집의 KST 04:00~09:00 제한은 폐기됐다. 정기 갱신 기본 ET 16:00은 KST 05:00(EDT)/06:00(EST)이고 이후 약 9시간 LS 점유 예상이며 초기 전체 시드는 약 15일이다. 고정 시각으로 출고 창을 추정하지 말고 실제 정기 갱신·시드·딥닝·기간 완성 상태와 최근 진행을 확인한다. 백필은 레그 경계에서 정기 갱신에 양보한다.

- 출고 전 LS 비밀 파일 존재·권한과 미장 `US_CANDLE_UPDATE_ENABLED`·`US_CANDLE_DEEPEN_ENABLED`의 실제 적용을 값 노출 없이 확인한다. 키 부재 시 미장 작업은 `no_ls_credentials`로 대기하고 checkpoint/시도를 소모하지 않는다. 이를 완료·재개 검증으로 대신하지 않는다.
- 폐기된 `US_CANDLE_BACKFILL_ALL`·`US_CANDLE_UPDATE_COLD_ROTATION_DAYS`·종목 상한/관심종목 env와 호스트 `us-backfill-keepalive` cron 잔류를 출고 담당이 정리한다. 이 문서 작업은 운영 설정을 바꾸지 않는다. 키 정본은 현행 환경 계약 검사기로 확인한다.
- U10 정비 시작 전 **paused=true, drained=true, writers=0, inflight=0, us_campaigns=0, maintenance=false**를 모두 확인한다. 현재 레그의 네트워크/정산 종료까지 기다릴 수 있다. 정지 파일은 재기동 뒤에도 유지되어 자동 수집을 막는다. 명시 단건 수집·삭제·이미 시작된 은퇴 복구에는 적용하지 않는다. writer·inflight 정비 충돌 검사는 유지한다.
- 기동 로그에서 **기존 period_reset 영수증 복구 → 휴지통 deleting 정산 → WAL 재생**과 startup write admission 성공을 확인한다. 정지 파일 아래에서도 일반 reset 복구는 수행돼야 한다. 실패 원문·미정산 영수증을 보존하고 정지 해제 뒤 복구·쓰기 차단 해제를 확인하기 전 정상 수집으로 판정하지 않는다.
- C4-F1 복제본 기동은 기준선 **47.7분**, deleting 정산 포함 **45.3분**이었다(WAL 29,769개·약 108GB 읽기). 현재 Compose의 `core-engine` healthcheck `start_period: 3000s`(50분)는 이 두 기준선(47.7분·45.3분)보다 2.3분·4.7분 여유뿐이라 경계에 가깝고, 이보다 오래 걸리면 유예를 넘을 수 있다. unhealthy만으로 재시작을 반복하지 말고 실제 프로세스·최신 복구 시각·진행·readiness를 확인한다. 운영 시간 보장이나 이번 실행 실측이 아니다.
- 출고·달력 재결속과 readiness 확인 뒤 resume 응답 및 **실제 다음 레그 진행**을 확인한다. 복제본 ② 목록 전환 뒤 실제 미장 재개는 LS 부재로 미확인이다. 복제본 ① 이행·③ 휴지통/복원/삭제·④ WAL 되살아남 방지·⑤ 결손 거부의 기존 증거와 구분한다.
- BT-DEGATE의 첫 새 쓰기 이후 복귀는 아래 「BT-DEGATE 데이터 스냅샷·복귀」를 우선한다.
- C3-F1 이전 바이너리는 완료 journal의 `RemoveKeys`를 읽지 못하므로 모드 전환 재적재 뒤 임의 구버전 rollback을 하지 않는다. 데이터·원장 호환과 복구 후보를 먼저 확정한다.

## 장애·완료

컨테이너의 `.State.ExitCode`만으로 종료 원인을 확정하지 않는다. 현재 상태·restart count·OOMKilled·관련 로그를 대조한다. 광범위한 재시작/롤백 전에 승인된 복구 범위와 이미지·데이터 호환성을 확인한다. 운영 상태 변경이나 원장 수리를 검수 실험에 끼워 넣지 않는다.
완료 보고에는 대상 제품 revision·서비스, 이미지/컨테이너 일치, 설정 확인, readiness, NXT 실제 명령 결과, 초기 실패와 재개 결과, 미완료 운영 관측을 구분한다. “아무도 실행하지 않는 경로는 아무도 검증하지 않는다.”

## 유효 프레임 0개 WAL 격리 좌표 수동 정리 (#44, 2026-12-05)

옛 바이너리가 어떤 좌표의 첫 PREPARE를 쓰는 중 종료되면
`candle-ingestion/wal/<sha256(coordinate)>.wal`에 MAGIC(`NCW2`) 4바이트만 남을 수 있다.
새 바이너리는 이 파일을 자르거나 빈 WAL로 성공 처리하지 않고 해당 좌표만 격리한다
(`candle_wal.rs:662–679`, `1249–1269`). 격리 좌표는 WAL을 수동으로 치우기 전까지
조회·수집·기간 초기화가 거절되고 기동 감사는 Nonterminal이다.
[#48](https://github.com/Fentanest/MyTradingDesk-Backtest/issues/48) 자동 정리는
C1~C6 구별 근거를 모두 통과한 경우에만 기동 복구 2단계 배치와 `W/M/Y` 기간 초기화에서
수행되고, 증명되지 않는 표본은 기존 `#44` 수동 절차로 남는다.

**자동 정리 (#48, 증거 보존 조건부)**

- 실행 위치: `recover_startup` 의 기동 복구(`RecoveryContext::Startup`) 2단계 배치와
  `prepare_period_reset`(`W`/`M`/`Y` 전용). 런타임 핫 쓰기(`merge_runtime`, `commit_new`,
  `recover_coordinate`, `ensure_new_wal_ready`)는 자동 정리를 하지 않는다.
- 판정(C1~C6 AND): ① 유효 프레임 0개인 **미완성 첫 `PREPARE`**(`0B`, `1..=3B` MAGIC 접두사,
  `4..=39B` MAGIC, `40B` 이상은 선언 `length` 프레임 끝 전 절단 + `{"kind":"PREPARE",` 접두사와
  완전한 `"coordinate"` 값 일치) ② 원장 이전 WAL 커밋/투영 이력 0건(허용 `proof_kind` 6종;
  Legacy 는 이전 `#44` `reason:"WAL has no valid frame"` 마커가 있을 때만 `recovery_conflict`
  추가 허용) ③ 동일 좌표 `*.settled.json` 0건(후보가 있을 때만 1패스, 파일 2,000,000건·120초
  상한) ④ 정본 CSV 가 비어 있지 않고 **모든 줄이 엄격 6열**이며 원장 날짜별
  `(observed_rows, observed_rows_hash)` 와 정확히 일치(빈 줄·10열·`v2` 행·`max` 이후 날짜·
  창 내부 누락 날짜·미등재 CSV 는 거절), US 는 `LAYOUT_CORRUPT`/`ByIdV1` 미등재·충돌 키/
  `LegacyV0` 기존 CSV 를 보수적으로 거절 ⑤ 경로·descriptor 일치, `period_reset` 준비,
  심볼릭 링크 거부 ⑥ 좌표 락 재획득 + SHA 재확인.
- 증거 아카이브: `candle-ingestion/wal-quarantine/empty-first-prepare/<coord_hash>-<wal_sha256>/`
  에 `original.wal`(원본 바이트), `original.coordinate`, `original.recovery-conflict`(있으면),
  `receipt.json`(`csv_sibling_tmps`, `archived_at_utc`, `checks`)을 바이너리 원자 쓰기로 보존한다.
  아카이브 SHA 재확인 뒤 (Legacy) 마커 unlink, 빈 `.wal` unlink, 메모리 pending 해제만 한다.
  원장 `Complete` 승격은 하지 않는다. 데이터 복구는 재수집으로만 한다.
- 기동 상한 초과·읽기/파싱/아카이브 오류는 **전역 기동 차단으로 승격하지 않고** 해당 좌표만
  기존 `#44` 격리로 폴백한다. 상한 초과(`settled_scan_cap_exceeded`)나 증명 불가는 아래 수동
  절차로 처리한다.
- `D`·분봉은 `period_reset` 자동 정리 대상이 아니며 기동 배치에서만 판정한다. 기동 상한을
  넘는 대규모 디렉터리는 수동 절차로 넘긴다.

**증상**

- 기동 로그: `recovery_conflict: WAL has no valid frame` (좌표별 `tracing::error`, `recover_wals` → `isolate`).
- 조회 API: HTTP 500 `historical_read_failed`, 메시지에
  `invalid candle-store row <path>:0: recovery_conflict: recovery_pending: <coordinate>`
  (격리 직후 같은 프로세스) 또는 `recovery_conflict: damaged WAL for <coordinate>`.
- 수집 거부: `recovery_conflict: coordinate isolated` / 기간 초기화 거부:
  `reset refuses isolated coordinate` (`candle_store/period_reset.rs:263–269`).
- marker: `<root>/<coordinate>.recovery-conflict` JSON
  `{"coordinate":…,"error_class":"recovery_conflict","severity":"critical","reason":"WAL has no valid frame"}`.
  이 marker가 있는 동안 `candle_audit::inspect`는 해당 좌표를 Nonterminal로 본다
  (`candle_audit.rs:506–518`). marker 자체는 조회를 막지 않는다.
- 레거시 원장 `candle-ingestion/series-date-ledger.json`의 해당 series 날짜는
  `state:"retry"`, `last_error_class:"recovery_conflict"`, `proof_kind:"recovery_conflict"`가 된다
  (`data_integrity_ledger.rs:3215–3219`). 직전 관측 `observed_rows`·`proof_id`·`observed_rows_hash`는 남는다.
- `projection_pending`은 프로세스 메모리 값이라(`series_ledger_store/owner.rs:458`) 재기동으로 사라진다.
  영속적으로 남는 것은 40바이트 미만 WAL(조회·쓰기 거절)과 marker(기동 감사 Nonterminal)다.

`candle-ingestion/series-ledger-v2/ACTIVE.json`이 있는 physical-v2 환경에서는 이 경로가 marker·원장 기록을 만들지 않는다.
`Decoded::Conflict` → `ProjectionCheck::EvidenceConflict`, pending `evidence_conflict`,
로그 `M2 coordinate recovery pending`이며 조회 거절 증상은 같다(`candle_wal.rs:3276–3338`, `3370–3374`).
아래 정리 단계는 같고, 조회 확인이 물리 원장 receipt와 CSV의 일치 검증을 겸한다.

**대상 찾기 (읽기 전용)**

```bash
ROOT=/absolute/canonical/data-root
COORD=candle-store/krx/D/005930.csv
HASH=$(printf '%s' "$COORD" | sha256sum | cut -d' ' -f1)
WAL="$ROOT/candle-ingestion/wal/$HASH.wal"
stat -c '%s %n' "$WAL"
cat "$ROOT/candle-ingestion/wal/$HASH.coordinate"   # 정확히 $COORD 여야 한다
find "$ROOT/candle-store" -name '*.recovery-conflict' -type f
```

- 대상은 `*.wal` 크기가 **HEADER(40B) 미만**이거나, **40B 이상이면서 선언된 `length` 프레임
  끝 전에 절단된 미완성 첫 `PREPARE`**이고 descriptor가 그 좌표인 경우다.
  보통 MAGIC 4바이트이거나 `MAGIC + length + checksum + {"kind":"PREPARE",…` 접두사다.
  완료 프레임(`file_len >= HEADER + frame_len`)·`COMMIT` 절단·부분 `coordinate` 불일치는
  자동 정리 대상이 아니며 기존 격리·별도 손상 분류로 남긴다.
- 자동 정리가 `settled_scan_cap_exceeded`·읽기/파싱/아카이브 오류로 폴백한 경우, 또는
  C1~C6 중 하나라도 증명되지 않는 경우에만 아래 수동 절차를 쓴다.
- 같은 디렉터리의 `*.tmp`(첫 게시 중단 잔여), 다른 `.wal`, 다른 좌표의 `.coordinate`는
  이 사건 대상이 아니다. 손대지 않는다.

**정지 조건**

사건별 사용자 해제 승인을 받고, `collectors-paused.json` 유지와
`paused=true, drained=true, writers=0, inflight=0, us_campaigns=0, maintenance=false`를 확인한 뒤
core·Rust/LEAN 소비자·자동 재시작·같은 root를 쓰는 정비의 **실제 종료**를 기록한다.
pause 파일 존재만으로 종료를 대신하지 않는다. **미국 정규장(23:30~06:00 KST, 서머타임 22:30~05:00)
중에는 교체·재기동하지 않는다.** 미장 정기 갱신(ET 16:00 = KST 05:00/06:00)과 국장 20:10/20:30
정기 갱신이 진행 중이면 완료를 기다린다. 고정 시각 추정으로 창을 정하지 않는다.

**증거 보존**

사건 디렉터리는 root **밖**에 만들고 `/tmp`를 쓰지 않는다. 다음을 복사·fsync하고
bytes·SHA-256·원 경로를 사건 manifest에 기록한다. 원본은 덮어쓰지 않는다.

1. `<hash>.wal`, `<hash>.coordinate`, `<root>/<coordinate>.recovery-conflict`, canonical CSV.
2. 해당 최종 거래의 `candle-ingestion/wal/<tx_id>.settled.json`(있으면).
3. 레거시 원장의 해당 series 추출본. 전체 원장은 1GB를 넘으므로 아래 스트리밍 추출을 쓰고
   전체 파일 SHA-256만 별도 기록한다.

```bash
jq -n -c --stream --arg c "$COORD" '
  fromstream(2|truncate_stream(inputs))
  | select(.store_ref==$c)
  | {rows: ([.dates[].observed_rows] | add // 0),
     proofs: ([.dates[].proof_id] | map(select(. != "")) | unique)}
' "$ROOT/candle-ingestion/series-date-ledger.json"
```

**제거 전 구별 근거 (필수)**

유효 프레임 0개 WAL은 (a) 옛 바이너리의 첫 PREPARE 중단과 (b) 이미 완료된 WAL의 외부 절단이
바이트로 구별되지 않는다. (b)에서 CSV가 마지막 투영보다 앞서 있으면 WAL을 치우는 순간
투영되지 않은 이미지가 정상처럼 읽힌다. 아래를 모두 만족하지 못하면 **중단**한다.

- 레거시: 위 추출의 `rows`가 CSV 데이터 행 수와 같고, CSV 9번째 필드(proof_id)의 비어 있지 않은
  집합이 `proofs`와 같다. 6컬럼 legacy 행만 있으면 두 집합이 모두 비고 행 수만 대조한다.
  추출이 없거나 불일치면 삭제·이동하지 않고 총괄에 보고한다. 국내(KRX/NXT) 외 좌표나
  US identity 재사용으로 불일치가 보이는 경우도 자동 판단하지 않는다.
- physical-v2: 별도 사전 대조는 하지 않는다. WAL을 치운 뒤 재기동 조회가
  `check_transaction_data`의 receipt/CSV 대조를 수행하므로, 실패하면 즉시 WAL을 되돌린다.
- 어떤 경우에도 **CSV를 정상 자료의 증거로 확정하지 않는다.** 최종 확보는 재수집이다.

**제거·해제**

1. WAL을 같은 디렉터리에서 스캔 밖 이름으로 **이동**한다(삭제 아님).
   `mv "$WAL" "$WAL.isolated-<case-id>"` — `*.wal` 확장자만 스캔하므로 이후 복구·기동에서 보이지 않는다.
   `.coordinate`와 marker는 그대로 둔다.
2. core를 정상 재기동한다. `candle WAL recovery complete`와 대상 좌표의 새 `isolate`
   로그·재격리가 없음을 확인하고, 대상 좌표 조회가 성공하는지 확인한다. 실패하면 4로 간다.
3. 같은 좌표를 **실제로 재수집**한다(정상 수집 또는 승인된 무결성 재수집; 범위 명시).
   새 `<hash>.wal`이 PREPARE→APPLIED로 생성되고, 원장 series가 `state:"complete"`,
   `proof_kind:"wal_commit"`, `last_error_class:null`로 갱신되며 기간 완료/coverage가
   실제로 증가하는지 확인한다. 재수집 전에는 조회가 열렸더라도 완료로 보고하지 않는다.
4. 조회가 실패하거나 재수집이 실패하면 이동한 WAL을 원래 이름으로 되돌리고
   (`mv "$WAL.isolated-<case-id>" "$WAL"`) marker를 유지한 채 재기동·보고한다.
   영수증·원장·다른 좌표를 손으로 고치지 않는다.
5. 재수집·확인 성공 뒤에만 marker를 해제한다. 증거 사본의 SHA를 재확인한 뒤
   `<root>/<coordinate>.recovery-conflict`를 unlink하고, 다음 기동 감사에서 Nonterminal이
   사라지는지 확인한다. root 안의 `.isolated-<case-id>`는 사건 디렉터리 사본의 SHA가 같을 때만 지운다.
6. 완료 보고에는 대상 좌표 하나, 보존 SHA, 재수집 결과, 조회/원장/기간 완료 확인,
   남은 다른 pending·미확인을 구분해 적는다.

**하지 말 것**

- WAL을 0바이트로 자르거나 유효 프레임을 덧붙이거나 빈 WAL을 성공으로 처리하지 않는다.
- 증거 보존·구별 근거 없이 WAL·marker를 일괄 삭제하지 않는다. 완료 WAL 절단과
  첫 쓰기 중단은 바이트만으로 같다.
- `*.tmp`, 다른 `.wal`, 다른 좌표의 `.coordinate`·marker를 함께 치우지 않는다.
- 기존 `series-ledger-tool audit-release`를 쓰지 않는다. 이 도구는 WAL 수리를 지원하지 않고
  (`docs/boot-audit-release-runbook.md`), 요구 marker는 `candle-audit-quarantine` version 1의
  10필드다(`series_ledger_store/audit_release.rs:626`). 격리 marker는 5필드라
  「legacy/incomplete marker」로 거절된다. TR-1 `identity_cleanup`도 `readable` 거절로 쓸 수 없다.
- 재수집 전 조회 성공이나 marker 삭제만으로 완료·정상화로 표기하지 않는다.

## WF-2 원장 pending 인수

`deploy-compose.sh --verify`는 실행 상태·revision 확인이며 readiness 검사가 아니다.
core `/health/ready` 및 gateway `/health/ready`·`/api/health` 응답을 별도로 보존한다.
core의 `series_ledger.pending_count`와 `pending_reasons`(사유별 좌표 수)를 함께 기록한다.
검증된 좌표 한정 pending은 다른 readiness 조건이 정상이면 HTTP 200·최상위
`status:"ready"`를 유지한다. 이는 pending 0건이나 전체 원장 정상의 증거가 아니다.
게이트웨이는 해당 상세를 `upstream`의 `name:"rust"` 항목 `payload.series_ledger`에 전달한다.

BT-BOOT-FAST 적용 후 **부팅 직후** pending은 미종결 복구 실패와 부팅 판정에서
발견한 좌표 문제를 반영한다. 마지막 APPLIED·같은 거래의 settled·현재 Bound receipt로
종결 판정한 좌표는 부팅에서 CSV/proof/provider-raw를 재검증하지 않는다. 따라서
pending 0건·ready는 종결 좌표의 증거 무결성 전수 감사 완료가 아니다. 같은 boot_id의
`skipped_settled`, `full_verified`, `pending`, `full_attempted`, `redo_applied`를 함께 보존한다.
다음 runtime 쓰기와 완료/coverage 판정은 전체 증거 검증을 유지한다. 쓰기에서 발견한
실패는 pending에 추가될 수 있지만 읽기 전용 완료 판정이 pending 숫자를 반드시
갱신하지는 않는다. 이 잠복 손상 발견 지연은 승인된 동작이다. `BT-BOOT-AUDIT`은
별도 후속으로, 현재 주기적 전수 감시가 실행된다는 뜻이 아니다.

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

## BT-BOOT-FAST 기동 대기·첫 출고

core healthcheck `start_period=3000s`, 배포 실행기의 `COMPOSE_WAIT_TIMEOUT` 기본값은
3600초다. coordinator 대기와 `compose up --wait` 양쪽이 같은 값을 쓰므로 두 대기의
합은 이론상 7200초가 될 수 있다(빌드 시간 별도). coordinator 장애 확정도 이전보다
최대 50분 늦어질 수 있다. 별도 환경 override가 600초로 남지 않았는지 값 하나만
확인하고, 비밀값이 포함될 수 있는 전체 환경을 출력하지 않는다.

3000초는 실패 유예이며 빠른 healthy 성공을 지연시키지 않는다. core healthy 이후
api-gateway, api-gateway started 이후 UI, UI healthy와 gateway started 이후 web의
기존 의존 조건을 유지한다. core→coordinator는 service_started이며 healthy로 바꾸지 않는다.
현재 boot_id의 실제 단계·최근 진행량·PID/health와 core/gateway readiness를 확인한다.
오래된 RUNNING 표시나 unhealthy만으로 복구 진행을 판단하거나 재시작을 반복하지 않는다.

첫 수리 기동부터 기존 형식의 종결 WAL을 분류한다. 새 marker 생성이나 일회성 전수
content 검증 이관은 없다. 조건 미달은 기존 전체 복구로 내려가므로 미종결이 많으면
기동이 길어질 수 있다. 운영을 성능 시험 목적으로 재기동하거나 host cache를 비우지 않는다.
기존 정지·인수·재개 순서와 별도 실행 권한, 위 WF-2 승인 복제본 게이트를 유지한다.

축소는 문서상 후속 절차이며 자동 조정하지 않는다. 같은 최종 후보의 승인 복제본 정상
기동과 첫 운영 기동에서 단계 완료·skip/full/pending 사유·의존 서비스 readiness를
확인한 뒤 최대 정상 ready 시간 T_max를 기록한다. 제안 값은
`S_new=60초 단위 올림(max(300초, 1.5*T_max+120초))`, `W_new=S_new+600초`다.
별도 승인된 설정 변경으로 grace와 wait를 함께 축소한다. 300초 복귀 근거가 없으면
3000/3600을 유지하고, 대량 미종결 복구는 정상 부팅 통계와 분리한다.
— Codx

## CALIMP P2 → P3: reader-first and historical proof migration (보관 이력)

이 절은 이전 달력 전환 기록이며 현행 구현·봉 사용 허가의 근거가 아니다. BT-DEGATE의 달력은 표시·진단 전용이고 복귀는 「BT-DEGATE 데이터 스냅샷·복귀」가 우선한다.

범위: 이 절은 **기존 C1 운영 이력의 이관 전용**이며 새 설치의 준비 단계가 아니다.

2026-10-19 P2 prepares readers and an offline migration command only. **No P2
production write, POST, restart or deployment is authorized.** U10 and periodic
collection keep their current inputs. The previous NXT/C1 rebind procedure above
continues to apply while a date still uses legacy official evidence.

Before removing C1 generation/rebinding in P3, the integration owner must:

1. Retain the prior reader image/revision and a coherent backup of the legacy
   market ledger, C1 raw/generation, binding and contracts. Keep the matching
   producer stopped during the separately approved switch/rollback window.
2. Run the P2 `--freeze-calendar-history INPUT_DATA_ROOT NEW_OUTPUT_DIRECTORY`
   command only against the actual ledger or a **complete** approved read-only
   copy, including `provider-cache` and `provider-raw`, with a valid legacy binding.
   동결 도구는 provider-cache·provider-raw를 포함한 실제 원장(또는 완전한 사본)에서만
   실행한다. 불완전 사본에서 실행하면 증거 누락으로 생긴 **미확인이 그대로 굳는다**.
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

For candle data written by BT-DEGATE, the current 「BT-DEGATE 데이터 스냅샷·복귀」 section takes precedence over this calendar transition history.

Rollback **before** producer transition can restore the prior image and its
matching legacy binding. Rollback **after** transition requires the saved legacy
ledger/C1 raw/binding/contract set as well as the image: the previous reader does
not understand import/frozen proofs and withholds their dates. New-format data
must not be left under an old reader and called a successful rollback. Storage
OHLCV is not migrated by this command; calendar authority and completeness
judgments are what change. If the coherent backup is missing, stop the switch
and retain the new reader; do not synthesize historical proof or refresh its age.

— Codx

## CALIMP P3 producer switch and rollback (2026-10-19, 보관 이력)

이 절은 이전 달력 전환 기록이며 현행 구현·봉 사용 허가의 근거가 아니다. BT-DEGATE의 달력은 표시·진단 전용이고 복귀는 「BT-DEGATE 데이터 스냅샷·복귀」가 우선한다.

This is a deployment procedure for a separately authorized integration owner;
CALIMP-P3-CANDLE itself performs no production writes or restarts.

The **core-engine** owns both public download and ledger publication, in the
existing integrity worker. It fetches at **startup and five minutes after each
completed attempt, including failures**. The old startup/periodic reconciler is no
longer scheduled. Retained explicit legacy reconcile calls cannot overwrite a
ledger containing import/frozen proofs or an import state file. Go calendar
collectors and the Python archiver's C1 refresh/rebind/candidate generation no
longer start. The independent NXT price-list page walk remains available until
P4 replaces that input; it neither uses C1 date authority nor writes the market
ledger. C1 modules and their manual/offline tests are retained for P4.

A new installation with no historical official rows publishes the validated external bundle without a frozen archive. An existing installation retains and validates its frozen history and all required original evidence. Missing or corrupt evidence for existing historical official rows still blocks replacement publication; do not force transition with an empty archive. Frozen official records remain limited to dates before 20260101, and the current import reader admits dates from 20260101 onward. Legacy P2 migration is an existing-installation procedure, not a bootstrap prerequisite for a new installation.
Pre-cutover non-official US/index evidence,
which P2 does not freeze, is retained unchanged with its existing proof/replay;
it is not regenerated. An old official date missing from the archive blocks
publication instead of silently deleting that date. Freshness (48-hour warning,
seven-day expiry) is waived for past dates only when the date is at most the
last valid scope confirmation day + 7 calendar days in Asia/Seoul or America/New_York.
A published unknown remains unknown until republication. A failed retained-row
replay leaves only that row unverified; publication continues. A previously verified past row omitted from a later bundle
keeps its original proof and bundle; explicit held/stale revocations still apply.
Other missing/unknown dates remain unverified; no weekday/index/provider
reconstruction fills them.

Bundle cleanup retains every bundle referenced by state or the ledger (including
retained past rows), plus the three most recently received bundles. A cleanup
failure stops cleanup only; it never rolls back a successful publication.

Every manifest file hash must pass before a bundle is installed. The producer
publishes new held/stale scopes to `import/state.json` **before** downloading
its year files; a subsequent failed year download retains those revocations.
Failure retains the previous `current` and ledger while recording latest
revocations and attempt diagnostics. Without a ledger, readiness still exposes
`last_attempt`, `last_error` and `publication_status=unpublished`. `last_attempt` records the failure;
`last_success_download_at` is a separate transport clock. Re-downloading the
same manifest preserves `current.downloaded_at`, which is part of each row's
proof. Scope expiry still follows its own valid `last_checked_at`.

State and ledger use durable atomic file replacements, **not a joint filesystem
transaction**. They are built and validated before publication. During the short
replacement interval or a process crash between replacements, readers reject
mismatched projections instead of mixing generations. A failed ledger write
attempt restores the prior state (including pending revocations); a successful startup/next
scheduled fetch rebuilds the matching ledger after a crash. If transport is
still unavailable after that crash, the mismatched dates remain blocked until
a successful fetch or the authorized coherent-snapshot rollback. Check a coherent
state/ledger pair before admitting the transition as complete. Retain the last
good immutable bundle directories; do not run cleanup during cutover.

Deployment verification: compare `state.current.bundle` and each imported
`proof.official.generation_sha256`, replay both Go and Rust, check readiness
(including legacy/unverified rows), date GET, imported KRX regular/closing-auction end, minute
expectations, collection boundary_wait and U10 `target_period_closed` for W/M/Y.
Held/stale and >7-day expiry must revoke the affected scope. US early-close
daytime is unknown; premarket and the approved 13:00–17:00 after remain usable.
Unknown dates/phases remain unavailable as official schedule facts, without blocking received candles;
no WTS order route is restored. Before integration, obtain the assigned Neon review (separate Neon review session for a direct Neon fix; no Opus deputy),
run the final full gate on the fixed candidate, and obtain the lead’s pre-integration audit.
The designated operations agent performs the approved deployment.

For BT-DEGATE writes, follow 「BT-DEGATE 데이터 스냅샷·복귀」 below; the following records the prior calendar transition.

Rollback: stop the new producer in the separately approved switch window,
restore the saved **prior images plus legacy ledger/C1 generation/raw/binding/
contracts** together, and remove the new `import/state.json` from the active
rollback tree by moving it into the preserved cutover backup. Never leave an
import marker or new proofs under the previous reader. Replay the restored
snapshot with the prior reader, including historical windows and W/M/Y, before
resuming the prior producer. If that coherent backup is absent, retain the new
reader and fix the candidate; do not synthesize a legacy binding. No OHLCV
rewrite belongs to this migration.

A new installation rolled back to an older image that requires frozen history
may lose publication capability again. Restore the previous image together with
a coherent data backup supported by that image; do not delete archives or reissue
C1 bindings as part of this procedure.

### P3 operating-state release gate (2026-11-04, 보관 이력)

이 절은 이전 달력 전환 기록이며 현행 구현·봉 사용 허가의 근거가 아니다. BT-DEGATE의 달력은 표시·진단 전용이고 복귀는 「BT-DEGATE 데이터 스냅샷·복귀」가 우선한다.

After P3 is in production, releases are **not** subject to C1 re-binding
(`nxt-calendar-cutover.py --write`); that procedure applies only before P3 or
after a P3 rollback. See 「P3 운영 이후 출고 게이트」 under 「NXT 달력 게이트」:
import `last_attempt.ok=true`, current generation equals the public manifest,
calendar_reader healthy on identical Rust/Go revision, NXT `date_admissible`,
core ready. nxt-archiver no longer runs the C1 scheduler, so a core revision
change alone does not require releasing it with the core. The P0 startup-recovery
test may straddle its 5-second polling bound depending on the external manifest
fetch time (non-blocking).

### Frozen slot-contract rebinding

A changed candle-slot contract invalidates the frozen archive by design. On an
isolated copy, retain the old archive, old contract and ledger hashes. Under the
old reader/contract record each historical date/state, resolved windows,
resolved close and W/M/Y outcomes. Review the new contract's effect on those
**historical** resolutions. If they are not identical, stop and obtain a
historical migration decision; changing only a SHA is not a repair.

If equivalence is established, copy the archive, set `slot_contract_sha256` to
SHA-256 of the exact new slot-contract bytes, remove `content_sha256`, then
recompute it over sorted compact UTF-8 JSON without LF (`ensure_ascii=False`).
Preserve `migrated_at`, original binding raw/hash, source ledger hash and every
entry/resolved value. Record old/new content and contract hashes with the
approval and equivalence evidence in the deployment record. Rebuild the candidate
ledger through the P3 producer on that isolated copy so frozen official
`generation_sha256` references the new archive; never patch only the archive in
an active tree. Replay with both readers and compare historical windows, closes
and W/M/Y to the recorded baseline. Install the archive/ledger/contract/image set
together in the approved stopped-writer window; rollback restores the old set.

Network precheck is read-only: inspect the core's Compose network and the host
nft rules. Repository policy `mtd_backtest_ls_egress` limits 8080/9443, with
forward policy accept; public raw.githubusercontent.com uses HTTPS 443. No
endpoint inventory/host rule change is implied by P3. If another host policy
blocks 443, the operator must review an exact source-network-to-public-GitHub
HTTPS allowance; do not add GitHub addresses to the LS broker allowlist.

— Codx

- CALIMP-P3-F2 비차단 이월: held 철회 뒤 해당 연도가 묶음에서 빠지면 영구 미확인으로 남으며 외부 재발행 시 복구한다(이번 구현 제외). — Codx

## BT-DEGATE 데이터 스냅샷·복귀

**BT-DEGATE 데이터 스냅샷·복귀:** 첫 새 writer 쓰기 전에 기존의 일관 데이터 스냅샷 절차로 원장·CSV·row-proofs·원문 및 운영 승인/취소 이력을 함께 보존하고, 스냅샷 위치·시점·대응 이미지/자료 집합을 출고 기록에 고정한다. 새 저장 기능이나 proof를 만들지 않는다. 새 쓰기 전에는 해당 자료를 지원하는 구 이미지와 기존 자료로 복귀할 수 있다.

proof 없는 정상 행을 한 번이라도 쓴 뒤에는 **구 이미지 단독 복귀를 성공으로 취급하지 않는다**. 복귀는 (a) 현재 자료를 그대로 유지하고 새 자료를 읽는 호환 이미지(이번 후보 이상)를 사용하거나, (b) 첫 새 쓰기 전의 일관 스냅샷과 그 자료를 지원하는 구 이미지를 함께 복원한다. (b)를 선택하면 **스냅샷 이후 받은 봉·원문·승인/취소 이력을 활성 자료에서 잃는다**. 복원 전에 현재 자료를 기존 백업 절차로 별도 보존하고, 그 사본 보존과 활성 자료의 손실을 구분해 보고한다. 구 reader를 통과시키려 proof를 발급·변조하거나 이력을 빈 seed로 덮어쓰지 않는다.

**캔들 날짜 원장 옛 형식 되돌리기 폐지(2026-12-02 사용자 결정, B#24):** 신형 캔들 날짜 원장(`series-ledger-v2`)을 옛 단일 JSON(`series-date-ledger.json`)으로 되돌리는 `series-ledger-tool export` 경로(역내보내기)는 폐지·제거했다. 이제 `series-ledger-tool`은 `inspect`/`import`/`resume`/`verify`/`activate`만 받으며 `export`는 입력 오류(종료코드 2, `rejected`)로 거부한다. 캔들 날짜 원장을 포함한 복구는 오직 **반영 전 일관 데이터 사본(`data/bt-reflect-rollback-…`)과 그 자료를 지원하는 호환 이미지를 함께 복원**하는 방법으로만 한다. 신형 원장에서 옛 파일을 새로 만들어 복귀하지 않는다.

복귀 뒤 선택한 이미지로 실제 자료 읽기를 확인한다. 호환 이미지 경로는 새 proof 없는 행과 기존 이력이 함께 읽혀야 하고, 구 이미지 경로는 복원 스냅샷과 기존 이력이 읽혀야 한다. 스냅샷·호환 이미지가 없으면 구 이미지 단독 전환으로 성공 처리하지 않고 후보를 유지해 수리한다. 이 문안은 운영 복원·수집 재개 권한 자체가 아니며 실제 실행은 지정된 반영 작업 범위를 따른다. — Codx

## 비-루트 컨테이너 전환 및 데이터 소유권 이관 (BT #97-b)

`ls-coordinator`·`api-gateway`·`core-engine`·`nxt-archiver`·`lean-backtester` 5개 서비스는 `APP_UID:APP_GID`(기본 `1000:1000`)로 실행된다(`web-gateway`는 `USER nginx`, `backtester-ui`는 `USER nextjs`). 따라서 기존 `./data`는 한 번 이 사용자 소유로 옮겨야 한다. 운영 `./data`에 직접 `chown`을 치지 말고 반드시 `scripts/migrate-data-ownership.sh`를 쓴다(멱등·`--dry-run`·`--rollback` 지원, 심볼릭 링크를 따라가지 않고 모드는 바꾸지 않는다).

1. **사전 확인**: `stat -c '%g' /var/run/docker.sock`으로 호스트 `DOCKER_GID`를 확인하고 `.env`에 `APP_UID`·`APP_GID`·`DOCKER_GID`를 설정한다(`.env.example` 참고). 비밀값은 출력하지 않는다.
2. **`docker.sock` 보안 고지(필수)**: `lean-backtester`는 비-루트 사용자(`APP_UID`)와 `DOCKER_GID` 보조 그룹으로 실행되더라도 호스트 `/var/run/docker.sock`에 쓸 수 있으므로 Docker 데몬을 통해 **사실상 호스트 root와 동등한 권한**을 가진다. 신뢰된 호스트에서만 실행하며, 소켓 프록시로 분리하기 전까지 이 전제를 유지한다.
3. **반영 순서(운영 Neon 체크리스트)**:
   - [ ] 수집기 drain: `/api/system/ops/candle-ingestion/collectors/drain`
   - [ ] 서비스 중지: `docker compose stop`(또는 대상 5개 서비스)
   - [ ] 미리보기: `sudo bash scripts/migrate-data-ownership.sh --dry-run` (변경 예정 수·디렉터리만 출력. root 소유 `0750` 디렉터리가 있어 `sudo` 없이 읽을 수 없으면 `find` 실패로 종료코드 1이 되어 누락 집계를 정상으로 넘기지 않는다)
   - [ ] 적용: `sudo bash scripts/migrate-data-ownership.sh --manifest ./data/operations/ownership-migration-$(date -u +%Y%m%dT%H%M%SZ).manifest` (2회차 실행은 변경 0건)
   - [ ] `data/secrets` 모드 확인: 디렉터리 `0700`·파일 `0600` 유지(값은 열람·출력하지 않는다)
   - [ ] 이미지 빌드·반영·검증: `deploy-compose.sh --build-only` → `deploy-compose.sh` → `deploy-compose.sh --verify`
   - [ ] 비-루트·동작 확인: 7개 컨테이너 모두 `docker exec <svc> id -u` 결과가 `0`이 아님, `api-gateway`·`core-engine`·`ls-coordinator` `/health/ready` 200, `lean-backtester`에서 `docker version` 접근, `data/operations`·`data/api-gateway` 쓰기 오류 0
   - [ ] 수집기 resume
4. **되돌리기**: 이전 롤백 태그 이미지로 복귀한 뒤 `sudo bash scripts/migrate-data-ownership.sh --rollback <manifest>`로 원래 소유자를 복원한다(필요하면 `--dry-run`을 먼저). manifest 경로가 `--root` 밖이거나 `..`를 포함하면 거부된다. 데이터 디렉터리를 저장소 밖 절대 경로로 둔 호스트는 `--root`를 그 상위 경로로 넓혀 실행한다.
