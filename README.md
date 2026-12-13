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

## 설치 (받은 사람용)

전제: Docker Engine + Compose v2, Python 3(초기화 스크립트가 사용), 한국투자증권(KIS)·LS증권 조회용 API 키. 서비스 이미지는 Docker Hub(`fentanest/mytradingdesk-backtest-*`)에 올라 있어 소스 빌드가 필요 없습니다. 관리자 1인이 쓰는 단일 PC·서버를 전제로 합니다.

1. 공개 Git 저장소를 **클론**하고(압축 파일만 풀면 `scripts/deploy-compose.sh --verify` 의 HEAD 대조가 성립하지 않습니다) `cp .env.example .env` 를 합니다.
2. `.env` 에 조회 전용 키를 입력합니다. 최소 구성은 한투 `KIS_PROD_APP_1`·`KIS_PROD_SEC_1`, LS `LS_PROD_APP_1`·`LS_PROD_SEC_1` 입니다. `_2`·`_3` 은 짝으로만 설정하고 같은 앱키를 중복 사용하지 않습니다. 계좌·주문 키는 넣지 않습니다. `.env` 와 `data/secrets` 는 Git·로그·메신저에 올리지 않습니다.
3. `bash scripts/init-dev-env.sh` 를 실행합니다. 이름은 개발용이지만 일반 설치의 첫 단계입니다. `data/` 아래 볼륨 디렉터리와 서비스 간 내부 인증 시크릿을 만들고 `.env` 의 키를 서비스별 파일로 옮깁니다(값은 출력하지 않으며 기존 값은 보존). 이후 키를 바꾸면 이 단계를 다시 실행하고 반드시 [키를 바꾼 뒤](#키를-바꾼-뒤) 절의 명령으로 두 서비스를 재생성합니다(일반 `up -d` 만으로는 실행 중인 키가 바뀌지 않습니다).
4. `docker compose pull` 로 이미지를 받고 `docker compose up -d` 로 기동합니다. (`docker compose up` 직접 실행은 새 키 파일 반영·기동 순서 보장 절차를 거치지 않습니다. 순서 보장이 필요하면 [설치·갱신 안내](docs/public-deploy.md) 의 `scripts/deploy-compose.sh` 를 씁니다.)
5. 브라우저에서 `http://localhost:8081/backtest` 로 접속합니다. 기본은 이 PC(127.0.0.1)에서만 열립니다. 다른 기기에서 접속하려면 `.env` 의 `WEB_GATEWAY_BIND=0.0.0.0` 으로 바꾸되, 인증이 있는 신뢰망에서만 여십시오.

### 첫 실행 전제 (빈 저장소)

- **LEAN 이미지**: 국장 백테스트는 공식 QuantConnect LEAN 이미지(`.env` 의 `LEAN_ENGINE_IMAGE`, 기본 `quantconnect/lean@sha256:a6dae7702a0762f3f6d7a9754c4e53e53b92f80a49db50161fed8e5dd94eaae4`)를 호스트 Docker 로 실행합니다. 최초 1회 pull 이 있어 시간이 걸립니다(`LEAN_IMAGE_PULL_TIMEOUT_SECONDS`, 기본 1800초). 미리 받으려면 `bash scripts/prefetch-lean-image.sh`. `lean-backtester` 가 `/var/run/docker.sock` 을 마운트하므로 그 소켓에 접근 가능한 신뢰 환경에서만 실행하십시오.
- **자료는 직접 수집**: 캔들 데이터는 이미지에 들어 있지 않습니다. 첫 이행은 「수집 대상」에서 국장·미장 「전체」로 시작하며, 아래 수집 규모를 감안해 처음에는 「목록」으로 소수 종목만 두고 시험하기를 권합니다.
- **시장 달력**: core-engine이 공개 검증 번들을 자동으로 받아 휴장·거래시간 변경의 표시와 진단에 사용합니다. 정상 공급자 봉의 수집·저장·집계·조회와 Rust 백테스트에는 달력 준비가 필요하지 않습니다. 새 설치의 확인 방법은 [빈 설치의 공식 달력 준비](#빈-설치의-공식-달력-준비)를 따릅니다.
- **디스크·시간**: 미장 초기 시드는 약 15일, 전 종목 일일 갱신은 약 9시간의 LS 호출 시간을 쓰는 규모이고, 분봉까지 전 종목을 받으면 저장 용량이 큽니다. 충분한 여유 디스크(실제 필요 용량은 수집 범위에 따라 달라 이 문서로 수치를 보증하지 않음)에 `data/` 를 두고, 용량은 「저장 데이터」 화면에서 확인합니다.

## 업데이트

1. `docker compose pull` 로 새 이미지를 받고 `docker compose up -d` 로 재기동합니다(`.env.example` 에 새 항목이 생겼으면 `.env` 에 추가하고 `bash scripts/init-dev-env.sh` 재실행; 조회 키를 바꿨다면 [키를 바꾼 뒤](#키를-바꾼-뒤) 절의 재생성 명령까지).
2. 데이터 호환: 업데이트 전에 진행 중인 수집과 실제 writer 종료를 확인하고 `data/`를 일관되게 백업하십시오. proof 없는 새 행을 쓴 뒤 복귀는 현재 자료+호환 이미지 또는 쓰기 전 스냅샷+구 이미지로 합니다. 후자는 스냅샷 이후 봉·원문·승인/취소 이력을 활성 자료에서 잃습니다. [백업·복원 절](#백업복원)을 따릅니다. 달력 재결속은 정상 봉 사용의 전제가 아닙니다.

## 백업·복원

모든 상태는 `docker-compose.yml` 이 마운트하는 `data/` 아래 호스트 디렉터리에 있습니다. 서비스를 멈춘(`docker compose stop`) 상태에서 복사합니다.

| 경로 | 내용 | 중요도 |
| --- | --- | --- |
| `data/candle-store/` (equity·index·derivatives·bonds·investor-flow) | 수집한 캔들 — 재수집에 매우 오래 걸림 | 필수 |
| `data/core-engine/` | 수집 원장·증명·캠페인 상태 | 필수 |
| `data/shared/` | 시장 달력 증거·공용 상태 | 필수 |
| `data/api-gateway/`, `data/backtester/`, `data/operations/`, `data/nxt-archiver/` | 설정·전략·백테스트 결과·LS 직렬 원장·NXT 원본 | 권장 |
| `data/secrets/` | 서비스별 키 파일 | 비밀 — 별도 안전한 곳에만 보관 |
| `data/diagnostics/` | 진단 로그 | 선택 |

`data/` 안의 일부 디렉터리는 컨테이너 서비스 사용자(root 아닌 UID) 소유·제한 권한일 수 있어 일반 계정의 `tar` 는 읽기 오류로 실패하거나 백업이 불완전해질 수 있습니다. 관리자 권한(`sudo`) 또는 Docker 로 만드세요(저장소 루트, `docker compose stop` 이후).

```bash
docker compose stop
sudo tar --numeric-owner -czpf "mtd-bt-backup-$(date +%Y%m%d).tar.gz" data .env   # 비밀이 들어 있으니 접근 권한을 제한
echo "tar exit=$?"                                                                  # 0 이어야 합니다
sudo tar -tzf "mtd-bt-backup-$(date +%Y%m%d).tar.gz" | grep -c 'data/candle-store/'  # 1 이상이어야 합니다
docker compose up -d
```

`sudo` 를 쓰고 싶지 않다면 Docker 로도 같은 결과를 얻습니다.

```bash
docker run --rm -v "$PWD":/src:ro -v "$PWD":/out alpine \
  tar --numeric-owner -czpf "/out/mtd-bt-backup-$(date +%Y%m%d).tar.gz" -C /src data .env
```

**성공 확인**: 명령의 종료 코드가 0 이고, 목록 검증(`tar -tzf ... | grep -c 'data/candle-store/'`)이 1 이상이며 `data/secrets/` 와 `.env` 가 목록에 보이는지 확인합니다(이미 수집한 데이터가 있을 때). `Permission denied` 가 한 줄이라도 나오면 백업은 불완전합니다.

**`.env` 로 데이터 경로를 바꾼 경우**: 위 `data` 는 기본 경로입니다. `CANDLE_STORE_DATA_DIR`·`CORE_ENGINE_DATA_DIR`·`SHARED_DATA_DIR`·`API_GATEWAY_DATA_DIR`·`BACKTESTER_DATA_DIR`·`OPERATIONS_DATA_DIR`·`NXT_ARCHIVER_DATA_DIR`·`LS_COORDINATOR_SECRETS_DIR` 등 `*_DATA_DIR`·`*_SECRETS_DIR` 변수를 바꿨다면 바뀐 디렉터리도 `tar` 대상에 함께 넣으세요(경로 정본은 [docker-compose.yml](docker-compose.yml)과 `.env`).

복원은 서비스를 멈추고 `data/`·`.env` 를 비운 뒤 같은 경로에 압축을 풀고(`tar -xzpf`, 소유자 정보 유지를 위해 필요하면 `sudo`) `docker compose up -d` 로 기동합니다. 백업 파일에는 키가 들어 있으므로 암호화·접근 제한을 하고 값을 로그에 출력하지 마세요.

## 증권사 API 이용 주의

- 이 소프트웨어는 사용자가 본인 명의로 발급받은 한투·LS Open API 키로 **조회만** 합니다. 각 증권사의 이용약관·API 이용 약정과 호출 한도(초당·일일 제한)를 사용자가 직접 확인하고 지켜야 합니다. 과도한 호출·약관 위반은 **API 이용 제한·계정 제재**로 이어질 수 있습니다. 같은 앱키를 여러 곳에서 동시에 쓰지 마십시오.
- 키는 `.env`·`data/secrets` 에만 두고 이미지·로그·Git·스크린샷에 노출하지 않습니다. 유출이 의심되면 증권사 포털에서 즉시 폐기·재발급합니다.
- 이 저장소에는 주문 실행 기능이 없고 계좌·주문 키를 요구하지 않습니다. 다만 키 관리·설정 실수로 생긴 결과(제재·유출·수집 중단 등)와 백테스트 결과를 근거로 한 투자·실주문의 책임은 전적으로 사용자에게 있습니다. 백테스트는 과거 자료 기반의 모의 결과이며 미래 수익을 보장하지 않습니다.
- 증권사 시세 자료의 재배포·상업적 이용 권한은 별도입니다. 수집 자료를 외부에 공유하기 전에 각 증권사 약관을 확인하십시오.

## 운영·개발 참고

소스 빌드는 `scripts/source-build-images.tsv` 의 7서비스/7이미지가 정본이고 `scripts/build-images.sh` 는 빌드 뒤 push 까지 수행하므로 push 권한이 없는 환경에서는 실행하지 마십시오. 로컬 빌드 검사는 `bash scripts/deploy-compose.sh --build-only`.

### 호스트 방화벽 상태 (선택)

기본 `LS_EGRESS_FIREWALL_STATE_REQUIRED=false`는 호스트 nft 상태 파일을 요구하지 않습니다. LS 직접 호출 경계는 허용 서비스·키 파일 마운트·계약 시험으로 유지합니다. 별도로 호스트 방화벽을 운용하는 환경만 `.env`에 `LS_EGRESS_FIREWALL_STATE_REQUIRED=true`를 설정합니다. 이때 호스트 refresh가 공급하는 `data/operations/repair-ledger/mtd-backtest-ls-egress-firewall.state.json`의 현 부팅·컨테이너 identity·정책·180초 신선도 검사를 통과해야 ready가 됩니다(`OPERATIONS_DATA_DIR` 변경 시 그 경로 기준). 배포 스크립트도 이 값이 true일 때만 host refresh를 기다립니다.

### 빈 설치의 공식 달력 준비

core-engine은 시작 즉시 외부 공개 달력 번들을 받고, 각 시도 종료 후5분마다 다시 확인합니다. 달력은 휴장·거래시간 변경의 표시와 진단에 사용하며, 정상 공급자 봉의 수집·저장·집계·조회·백테스트에는 달력 준비가 필요하지 않습니다. 새 설치에 동결 이력이나 이전 운영자의 원장 사본은 필요하지 않습니다.

번들 범위 밖·미수신·실패·만료·철회된 날짜는 달력 미확인으로 표시합니다. 이를 공식 일정으로 추정하지 않으며, 그 이유로 받은 봉을 버리거나 실행을 잠그지 않습니다. 최초 달력 수신에 실패해도 봉 기능은 사용할 수 있습니다.

선택적으로 번들을 미리 내려받으려면 다음 명령을 사용합니다. `.env`의 `SHARED_DATA_DIR`를 바꿨으면 `./data/shared`를 그 경로로 바꿉니다.

```bash
python3 scripts/market_calendar_import.py fetch --store ./data/shared/market-calendar/import
```

이 명령은 검증 번들과 다운로드 상태만 준비합니다. 공식 일정 원장은 실행 중인 core-engine이 자신의 갱신 회차에서 발행합니다. 이 발행 상태는 정상 봉 사용 허가가 아닙니다. fetch 성공·파일 존재·컨테이너 기동만으로 준비 완료를 판단하지 마십시오. core `/health/ready`의 `calendar_reader.official_calendar`와 gateway `/api/health`의 `calendar_reader.import_calendar`에서 발행 상태(`publication_status`)·최근 시도(`last_attempt`)·오류(`last_error`)를 확인합니다. 원장이 없는 최초 수신 실패·미발행 상태에서도 이 진단을 확인할 수 있습니다. gateway `/api/market-calendar?market=kr&venue=krx&date=YYYYMMDD`에서 실제 대상 날짜의 proof kind·허용 여부·미확인 사유를 확인합니다. NXT는 `venue=nxt`, 미국은 `market=us&venue=regular`로 확인합니다.

네트워크 실패 시 이전 `current`와 원장은 보존하고 최신 철회·시도 진단은 기록합니다. 유효 기간·scope 철회·날짜별 미확인은 계속 적용됩니다. 기존 설치의 동결 이력은 유지하십시오. 동결 파일의 파손이나 기존 공식 이력의 근거 누락은 복구가 필요한 오류이며 빈 파일로 대체하지 마십시오. C1 이력의 별도 동결 이관은 기존 설치 관리자용 절차로, 새 설치의 준비 단계가 아닙니다.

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

「저장 데이터」에서 종목별 봉·기간·크기를 보고 선택 삭제합니다. 명시 삭제는 수집 대상 여부나 국장 전체 모드 때문에 막히지 않으며, 요청 즉시 영구 삭제(retirement) 정산을 수행합니다. 삭제한 데이터는 복원할 수 없고 수집 대상 설정은 유지됩니다. 「삭제 이력」 탭에 삭제 이력이 기록되며, 과거 7일 유예 정책 때 남은 기존 `trashed` 이력만 기존 복원 기한을 따릅니다. 새 정상 저장 행은 과거 삭제 이력 때문에 숨겨지지 않습니다.

미장 자동 수집은 KST 04:00~09:00 제한 없이 동작합니다. 정기 갱신은 기본 ET 16:00(KST 05:00 EDT / 06:00 EST)에 시작하며 백필은 레그 경계에서 양보합니다. 초기 시드는 약 15일, 전 종목 일일 갱신은 약 9시간 LS 점유 예상으로 사용자가 수용한 규모입니다. 종료 시각 보장이 아니므로 출고 전 실제 수집 상태를 확인합니다. 옛 keepalive/status 스크립트는 코어 자체 시작·재개로 대체됐습니다.

국장 일봉은 가격=정규장 15:30, 거래량=시간외·애프터 포함 하루 전체이며 20:10 이후 확정합니다. NXT는 별도 거래소 축입니다. 국장 투자자 수급 수집은 전 종목 별도 경로로 유지하며 수집 대상·휴지통에 포함하지 않습니다. 자세한 동작·API는 [운영자 런북](docs/open-trading-api/system-status-operator-runbook.md)을 봅니다.

## 백테스트

`/backtest`에서 프리셋 또는 `.kis.yaml`, 시장·세션·기간·종목과 증권사를 선택합니다. 선택 증권사의 공식 기본 수수료를 적용하고 우대 요율은 직접 입력합니다. 슬리피지 기본값은 0이며 과거 매도세는 체결 날짜별 표를 사용합니다. 받은 정상 봉은 달력·proof 준비와 무관하게 사용하고 실제 필요한 자료가 없거나 손상되면 사유를 반환합니다. 다른 공급자로 자동 보충하지 않습니다.

Rust의 일봉 계산 시각은 국장 UTC 날짜+16h·미장 ET 16:00, 주·월·년은 기간 마지막 날의 같은 시각입니다. 원문 날짜 라벨과 시장 존 거래일은 보존합니다. 과거 forming은 기준봉이 속한 기간에서 그 시각까지 저장된 하위 행만 집계하며, 없으면 해당 노드 비교는 false이고 「forming 자료 없음 N회」를 안내합니다. forming만 쓰면 상위 최종 봉 파일은 필요 없고, closed도 참조하면 실제 상위 자료가 필요합니다. 기간 종료 시 forming을 최종 봉으로 바꾸지 않습니다. 비교 지수가 없거나 읽을 수 없으면 비교 곡선 없이 실행했다는 안내를 냅니다.

Rust·LEAN은 없는 1분 때문에 전체 실행을 거부하지 않고 받은 분봉만 N분봉으로 집계합니다. 전체가 빈 버킷은 만들지 않으며, closed 계열은 버킷 종료 시각이 자료 기준 시각 이하인 봉만 사용합니다. 진행 중 보조 분봉 forming은 저장된 하위 행으로 계산하고, 기준 시각까지 이미 닫힌 native 라벨이 있으면 그 위상과 폭을 산술로 연장하고, 그 전에는 기존 집계 격자를 씁니다. 미래에 닫히는 native 봉의 존재·가격은 구간 판정에 쓰지 않습니다. 자료가 없으면 노드별 값 없음과 안내를 유지합니다.

오늘 조회는 달력 부재·Unknown·KnownClosed에도 받은 실제 행을 반환하고, 기대 슬롯·달력 증명은 확인된 진단만 제공합니다. 무거래 자리의 `-` 화면은 WTS 소유이며 이 저장소에는 봉 차트 소비자나 새 표시 슬롯 API가 없습니다. 수익률 곡선에 가짜 손익 점을 넣지 않습니다. 공동 계약은 총괄 지정 SHA로 동기화했고 W4 전체 검사를 실행했습니다. 기존 F04·정적 계약 검사 실패는 구현 보고에서 구별합니다. 빈 설치·기존 설치 격리 인수(I1/I2), 정식 검수와 최종 통합·배포는 별도입니다.

## 문서와 검사

- [서비스·코드 구조](PROJECT_STRUCTURE_AND_SERVICES.md)
- [구조 불변식](docs/architecture-invariants.md)
- [저장·수집 대상·휴지통 계약](docs/open-trading-api/runtime-architecture-and-storage.md)
- [LEAN·Rust 백테스트 경계](docs/open-trading-api/lean-backtester-architecture.md)
- [운영자 런북](docs/open-trading-api/system-status-operator-runbook.md)
- [검증 가이드](docs/verification-guide.md), [설치·갱신 안내](docs/public-deploy.md)

문서·저장소 계약은 `bash scripts/verify-repository-contracts.sh`, 환경 예시 계약은 `python3 scripts/verify-env-contracts.py --check`로 확인합니다. 제품 전체 출고 검사는 별도 승인 후보의 `bash scripts/validate-all.sh --full`입니다.

과거 WTS 설명·검수 기록은 당시 근거입니다. 현재 기동·운영 경로는 이 README와 위 문서, 현재 Compose를 따릅니다.

## 라이선스

이 저장소는 [MIT License](LICENSE) 로 배포합니다(저작권자 Fentanest, 2026). 한국투자증권 [open-trading-api](https://github.com/koreainvestment/open-trading-api) 샘플에서 출발한 부분은 증권사가 API 이용자에게 공개 배포한 자료를 바탕으로 하며 출처·변경 고지는 [NOTICE](NOTICE) 에 있습니다. 별도 이미지로 실행하는 QuantConnect LEAN 은 Apache-2.0([원문](LICENSES/Apache-2.0.txt))이며 이 저장소에 포함되지 않습니다. 의존 패키지·베이스 이미지는 각자의 라이선스를 따릅니다.
