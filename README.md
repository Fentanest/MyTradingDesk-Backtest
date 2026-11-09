# MyTradingDesk Backtest (캔들)

국장·미장 과거 캔들 수집과 백테스트를 위한 별도 저장소입니다. 국장 캔들은 한투, 미장 캔들은 LS에서 수집합니다. 백테스트는 국장 공식 QuantConnect LEAN과 Rust 재생 엔진을 사용하며, 미장은 Rust 엔진으로 실행합니다. 주문 실행 서비스는 없습니다.

## 구성과 진입점

| 서비스 | 역할 | 기본 주소·포트 |
| --- | --- | --- |
| `web-gateway` | 브라우저 단일 진입점 | `http://localhost:8081` (기본 127.0.0.1 바인드, 다른 기기 접속은 `.env` 의 `WEB_GATEWAY_BIND=0.0.0.0` 또는 LAN IP) |
| `backtester-ui` | 백테스트·수집 대상·적재 관측 화면 | internal `3000`, `/backtest` |
| `api-gateway` | 조회·백테스트 중계, 운영자 변경 인증, KIS 조회 | host loopback `3097` → `2997` |
| `core-engine` | 캔들 단일 writer, 수집·휴지통·Rust 백테스트 | host loopback `3098` → `2998` |
| `lean-backtester` | YAML→LEAN 코드·CSV 투영, 공식 LEAN 실행 | internal `8002` |
| `ls-coordinator` | LS 자격증명·직렬 조회·전송 원장 | host loopback `3096` → `2996` |
| `nxt-archiver` | 공개 NXT 원본·로스터·달력 증거 | 내부 작업 서비스 |

현재 Compose는 위 7서비스입니다. TradingAgents·context-service·시장 데스크·워치봇·전략 빌더·Redis·LS 실시간 feed는 이 저장소의 실행 구성에서 제거됐습니다. KIS 공개 원본 예제·legacy·MCP와 `strategy_builder/`도 제거됐으며 이 경로를 실행하거나 복구하지 않습니다.

## 시작과 키 관리

1. Docker Engine과 Compose를 준비합니다. 소스 검사(선택)는 저장소의 Python 시험 환경·Go·Rust·Node 도구를 사용합니다.
2. `.env.example`을 `.env`로 복사해 설정을 준비하고 `bash scripts/init-dev-env.sh`로 선언된 데이터 디렉터리와 내부 인증 시크릿을 초기화합니다. 기존 값은 보존합니다.
3. 조회 전용 수집 키를 설정합니다. 한투 `KIS_PROD_APP_1`·`KIS_PROD_SEC_1`, LS `LS_PROD_APP_1`·`LS_PROD_SEC_1`이 기본이며 선택 번호 `_2`·`_3`도 짝으로 설정합니다. 같은 앱키를 중복 사용하지 않습니다. 계좌·주문 키는 넣지 않습니다.
4. 준비가 끝나면 [배포 런북](docs/deployment-runbook.md)의 검사·빌드·drain·재결속 순서를 따릅니다. 실제 배포 진입점은 `bash scripts/deploy-compose.sh`입니다.

배포는 키를 `data/secrets/api-gateway/kis-prod-{app,sec}-N`과 `data/secrets/ls-coordinator/credentials/ls-prod-{app,sec}-N`에 값 출력 없이 옮깁니다. 빈 설정은 기존 파일을 보존하고, 변경된 파일 지문으로 해당 서비스를 재생성합니다. `docker compose up` 직접 실행은 이 materializer를 거치지 않습니다. 비밀 파일을 로그·Git에 넣지 않습니다.

소스 이미지 목록은 `scripts/source-build-images.tsv`의 7서비스/7이미지가 정본입니다. `scripts/build-images.sh`는 빌드 뒤 push까지 수행하므로 실행 권한을 확인합니다. 승인된 로컬 빌드 게이트는 `bash scripts/deploy-compose.sh --build-only`입니다.

### 호스트 방화벽 상태 (선택)

기본 `LS_EGRESS_FIREWALL_STATE_REQUIRED=false`는 호스트 nft 상태 파일을 요구하지 않습니다. LS 직접 호출 경계는 허용 서비스·키 파일 마운트·계약 시험으로 유지합니다. 별도로 호스트 방화벽을 운용하는 환경만 `.env`에 `LS_EGRESS_FIREWALL_STATE_REQUIRED=true`를 설정합니다. 이때 호스트 refresh가 공급하는 `data/operations/repair-ledger/mtd-backtest-ls-egress-firewall.state.json`의 현 부팅·컨테이너 identity·정책·180초 신선도 검사를 통과해야 ready가 됩니다(`OPERATIONS_DATA_DIR` 변경 시 그 경로 기준). 배포 스크립트도 이 값이 true일 때만 host refresh를 기다립니다.

### 빈 설치의 공식 달력 준비

현재 공식 달력 발행에는 **2026-01-01 이전의 검증된 동결 이력**이 필요합니다. 공개 manifest와 연도별 달력을 내려받는 명령은 다음과 같습니다. 기본 공유 볼륨의 정확한 호스트 경로이며, `.env`의 `SHARED_DATA_DIR`를 바꿨으면 `./data/shared`를 그 경로로 바꿉니다.

```bash
python3 scripts/market_calendar_import.py fetch --store ./data/shared/market-calendar/import
```

이 명령은 해시가 검증된 `import/state.json`과 `import/bundles/<manifest-sha256>/`만 준비합니다. `frozen-history.json`이나 공식 원장은 만들지 않습니다. 공개 번들을 기존 원장·binding으로 가장해 동결하거나 빈 아카이브를 만드는 방법은 지원하지 않습니다. **기존 C1 이력 사본이 없는 새 사용자의 달력 부트스트랩은 현재 지원되지 않습니다.** 아래 수동 이관은 실제 C1 사본을 가진 경우에만 가능하며, 사본이 없으면 여기서 달력 준비를 중단해야 합니다. 컨테이너 기동이나 fetch 성공을 달력 준비 완료로 보지 않습니다.

실제 이력이 있으면 [동결·이관 절차](docs/deployment-runbook.md)에 따라 읽기 전용 사본과 당시의 정확한 core 이미지 digest를 준비합니다(`--freeze-calendar-history`를 지원하는 P2 이미지 필요). 사본은 `shared/market-calendar/market-ledger.json`, `shared/market-calendar/nxt-cutover.json`, C1 generation·raw가 있는 `nxt-archiver/`, 원장이 참조하는 `shared/market-calendar/provider-cache`·`provider-raw` 등 검증 입력 전체를 원래 DATA_ROOT 상대 위치에 보존해야 합니다. 누락된 증거의 미확인 상태도 그대로 동결되므로 일부 파일만 복사하지 않습니다. 자격증명은 넣지 않습니다.

다음은 **서비스를 아직 시작하지 않은 새 설치**에서의 명령입니다. `CALENDAR_SNAPSHOT`과 `CALENDAR_FREEZE_IMAGE`는 준비한 사본의 절대 경로와 그 사본의 binding/계약에 일치하는 실제 이미지 digest로 지정합니다. binding의 revision을 수동 변경하지 않습니다. 출력 부모는 입력 사본 바깥에 만들고 `frozen` 하위 디렉터리는 없어야 합니다.

```bash
export CALENDAR_SNAPSHOT=/absolute/path/to/verified-calendar-snapshot
export CALENDAR_FREEZE_IMAGE=fentanest/mytradingdesk-backtest-core-engine@sha256:REPLACE_WITH_CAPTURED_DIGEST
mkdir -p ./calendar-freeze-output
docker run --rm --network none --read-only --user "$(id -u):$(id -g)" \
  --entrypoint /app/core-engine-rust \
  --mount "type=bind,src=${CALENDAR_SNAPSHOT},dst=/input,readonly" \
  --mount "type=bind,src=$(pwd)/calendar-freeze-output,dst=/output" \
  "${CALENDAR_FREEZE_IMAGE}" --freeze-calendar-history /input /output/frozen
```

도구는 서비스 시작·키 로드·수집 없이 기존 proof를 재검증하고 `frozen-history.json`과 `market-calendar-ledger.json`을 새 디렉터리에 만듭니다. [런북](docs/deployment-runbook.md)의 날짜·상태·분봉 경계·종료 시각·미확인 보존 대조를 마친 뒤에만 설치합니다. 기본 경로의 새 설치에는 다음 명령을 사용합니다. 동결 대상이 아닌 기존 US·지수 행의 재검증에 필요한 provider 증거도 함께 보존합니다. `SHARED_DATA_DIR`가 다르면 목적지를 바꾸고, 기존 원장이 있는 환경에서는 실행하지 않습니다.

```bash
(
  set -e
  test -s ./calendar-freeze-output/frozen/frozen-history.json
  test -s ./calendar-freeze-output/frozen/market-calendar-ledger.json
  test ! -e ./data/shared/market-calendar/frozen-history.json
  test ! -e ./data/shared/market-calendar/market-ledger.json
  mkdir -p ./data/shared/market-calendar
  for calendar_proof_dir in provider-cache provider-raw; do
    if test -d "${CALENDAR_SNAPSHOT}/shared/market-calendar/${calendar_proof_dir}"; then
      test ! -e "./data/shared/market-calendar/${calendar_proof_dir}"
      cp -a "${CALENDAR_SNAPSHOT}/shared/market-calendar/${calendar_proof_dir}" "./data/shared/market-calendar/${calendar_proof_dir}"
    fi
  done
  install -m 0640 ./calendar-freeze-output/frozen/frozen-history.json ./data/shared/market-calendar/frozen-history.json
  install -m 0640 ./calendar-freeze-output/frozen/market-calendar-ledger.json ./data/shared/market-calendar/market-ledger.json
)
```

처음 core가 공식 원장을 발행한 뒤 `/api/market-calendar`의 대상 날짜 proof kind·미확인 사유와 core `/health/ready`의 달력 상태를 확인합니다. 다운로드 완료·파일 존재만으로 날짜·세션 사용 가능을 판정하지 않습니다. 스냅샷·이미지·동결 출력과 공개 import 번들은 함께 보관합니다.

### 키를 바꾼 뒤

`.env`의 조회 키를 수정한 뒤 초기화만 다시 실행하면 디스크 파일은 바뀌어도 실행 중인 자격증명 풀은 이전 값을 유지할 수 있습니다. 이미지로 실행하는 기존 스택에서는 값을 출력하지 않고 파일을 준비한 다음 두 소유 서비스를 재생성합니다. 이 명령은 실행 중인 스택의 키 반영용이며 첫 설치의 달력 준비를 대신하지 않습니다.

```bash
bash scripts/init-dev-env.sh
docker compose up -d --no-deps --force-recreate ls-coordinator api-gateway
docker compose ps ls-coordinator api-gateway
```

두 서비스가 healthy인지 확인합니다. 이는 설정 로드 확인이며 증권사에서 키가 유효하다는 인증 증명은 아닙니다. 소스 빌드 환경에서 전체 변경을 반영할 때는 `bash scripts/deploy-compose.sh`를 사용합니다. 이 경로는 파일 메타데이터 지문을 Compose 라벨에 공급해 변경된 서비스를 재생성합니다. 직접 Compose를 쓰면 지문 라벨이 `unmaterialized`일 수 있으므로 키 변경 감지에 의존하지 않고 위처럼 명시적으로 재생성합니다. 비밀값을 로그나 `docker compose config` 출력으로 확인하지 않습니다.

## 수집·저장 데이터 사용

`http://localhost:8081/backtest/collection-targets`의 「수집 대상」에서 국장·미장을 각각 「전체」 또는 「목록」으로 선택합니다. 첫 이행은 두 시장 모두 「전체」이며 미장은 분봉까지 포함합니다. 종목 추가는 즉시 적재 요청을 만들고, 빼기는 새 수집만 멈추며 저장 데이터는 유지합니다. 목록→전체 전환은 새로 들어온 종목의 백필 완료 키를 해제하고 캠페인을 시작합니다.

「저장 데이터」에서 종목별 봉·기간·크기를 보고 선택 삭제합니다. 수집 대상 또는 대상 판정 미확인 종목은 삭제할 수 없습니다. 삭제한 종목은 모든 판독 경로에서 숨겨지고 7일 휴지통에 머뭅니다. 7일 안 복원할 수 있고, 이후 첫 정비 가능 시점에 영구 삭제됩니다. 캠페인 때문에 정비할 수 없으면 「영구 삭제 대기」가 계속될 수 있습니다. 대상 재추가·전체 전환의 자동 복원도 지원합니다.

미장 자동 수집은 KST 04:00~09:00 제한 없이 동작합니다. 정기 갱신은 기본 ET 16:00(KST 05:00 EDT / 06:00 EST)에 시작하며 백필은 레그 경계에서 양보합니다. 초기 시드는 약 15일, 전 종목 일일 갱신은 약 9시간 LS 점유 예상으로 사용자가 수용한 규모입니다. 종료 시각 보장이 아니므로 출고 전 실제 수집 상태를 확인합니다. 옛 keepalive/status 스크립트는 코어 자체 시작·재개로 대체됐습니다.

국장 일봉은 가격=정규장 15:30, 거래량=시간외·애프터 포함 하루 전체이며 20:10 이후 확정합니다. NXT는 별도 거래소 축입니다. 국장 투자자 수급 수집은 전 종목 별도 경로로 유지하며 수집 대상·휴지통에 포함하지 않습니다. 자세한 동작·API는 [운영자 런북](docs/open-trading-api/system-status-operator-runbook.md)을 봅니다.

## 백테스트

`/backtest`에서 프리셋 또는 `.kis.yaml`, 시장·세션·기간·종목과 증권사를 선택합니다. 선택 증권사의 공식 기본 수수료를 적용하고 우대 요율은 직접 입력합니다. 슬리피지 기본값은 0이며 과거 매도세는 체결 날짜별 표를 사용합니다. 데이터 부족·비대상·휴지통은 사유를 반환하며 다른 공급자로 자동 보충하지 않습니다.

## 문서와 검사

- [서비스·코드 구조](PROJECT_STRUCTURE_AND_SERVICES.md)
- [구조 불변식](docs/architecture-invariants.md)
- [저장·수집 대상·휴지통 계약](docs/open-trading-api/runtime-architecture-and-storage.md)
- [LEAN·Rust 백테스트 경계](docs/open-trading-api/lean-backtester-architecture.md)
- [운영자 런북](docs/open-trading-api/system-status-operator-runbook.md)
- [검증 가이드](docs/verification-guide.md), [살아 있는 후속](docs/backlog.md)

문서·저장소 계약은 `bash scripts/verify-repository-contracts.sh`, 환경 예시 계약은 `python3 scripts/verify-env-contracts.py --check`로 확인합니다. 제품 전체 출고 검사는 별도 승인 후보의 `bash scripts/validate-all.sh --full`입니다.

과거 WTS 설명·검수 기록은 당시 근거입니다. 현재 기동·운영 경로는 이 README와 위 문서, 현재 Compose를 따릅니다.

## 라이선스

출처·변경 고지는 [NOTICE](NOTICE), Apache-2.0 원문은 [LICENSES/Apache-2.0.txt](LICENSES/Apache-2.0.txt)를 확인합니다. 구성요소별 라이선스 조건도 함께 적용합니다.

— Codx (BT-P4, 2026-10-25)
