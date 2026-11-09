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
