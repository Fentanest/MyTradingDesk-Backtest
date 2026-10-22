# MyTradingDesk

`mytradingdesk`는 `TradingAgents`와 `open-trading-api`를 하나의 Docker Compose 스택으로 통합한 자산 분석·전략 설계·백테스트·주문 실행 작업공간입니다.

- `TradingAgents`: LLM 기반 멀티 에이전트 분석 프레임워크
- `open-trading-api`: 한국투자증권 Open API 포팅 스택
- 통합 결과물: 하나의 `.env`, 하나의 `docker-compose.yml`, 하나의 루트 운영 문서 체계

이 저장소는 미국장 중심이던 `TradingAgents`에 한국장 분석 파이프라인을 확장하고, `open-trading-api`의 Go + Rust 런타임과 `/markets` 화면을 연결해 보고서 확인부터 주문 준비까지 한 흐름으로 사용할 수 있게 정리한 버전입니다.

## 한눈에 보는 구성

| 서비스 | 역할 | 기본 포트 |
| --- | --- | --- |
| `tradingagents-web` | TradingAgents 웹 UI, 보고서 조회, HTML/DOCX 출력 | `2999` |
| `tradingagents-cli` | TradingAgents CLI 실행 컨테이너 | profile `cli` |
| `context-service` | 외부 뉴스·커뮤니티·공시·재무 데이터를 수집·정규화해 KR/US bundle/panel로 제공하는 내부 컨텍스트 서비스 | internal `8003` |
| `workspace-ui` | 시세 보드, 전략 빌더, dry-run 워치봇 통합 UI | internal `3000` |
| `backtester-ui` | QuantConnect Lean 기반 검증 UI | `3001` |
| `watch-bot-live-ui` | 실주문 전용으로 격리한 자동매매 워치봇 UI | internal `3000` |
| `lean-backtester` | YAML 전략을 Lean 프로젝트로 변환하고 공식 Lean Docker를 실행하는 내부 백테스트 서비스 | internal `8002` |
| `api-gateway` | Go/Fiber API Gateway, KIS REST 프록시, TradingAgents 브리지 | `2997` |
| `core-engine` | Rust/Axum KIS 실시간·주문·전략 런타임 | `2998` |

## 핵심 기능

### 1. TradingAgents 분석 엔진

TradingAgents는 실제 트레이딩 조직처럼 역할이 나뉜 멀티 에이전트 프레임워크입니다. 펀더멘털, 센티먼트, 뉴스, 테크니컬 분석가가 각각 보고서를 만들고, Bull/Bear 연구자 토론과 Risk 팀 검토를 거쳐 Portfolio Manager가 최종 결정을 만듭니다.

이 통합 버전에서는 기존 미국장 분석 흐름에 더해 한국장 분석 입력이 보강되어 있습니다.

- `OpenDART`, `KRX OpenAPI`, 한국 뉴스·정책·거시 데이터 소스 추가
- 네이버 종토방, 토스 커뮤니티 export, DCInside/FMKorea fallback 등 한국 리테일 센티먼트 경로 추가
- `context-service`를 통한 KR/US bundle 우선 수집 구조로 전환
- `open-trading-api` 브리지를 통한 국내/해외 시세·호가·주문 보조 데이터 연동
- 보고서 저장 시 `report_manifest.json`에 `ENTRY_SIGNAL_*`, `EXIT_SIGNAL_*` 형태의 실행일자별 변수 문자열 저장
- `/markets` 화면에서 기존 보고서를 HTML 별도 창으로 열거나 Word 파일로 다운로드

### 2. open-trading-api 실행 스택

`open-trading-api`는 한국투자증권 Open API 공식 샘플 저장소를 단순 복제한 것이 아니라, 실제 운영 경로를 Go + Rust 마이크로서비스로 포팅한 런타임입니다.

- Go API Gateway: 인증, 계좌, 주문, 시세, 커뮤니티 수집, TradingAgents 프록시, Lean 백테스트 프록시
- Context Service: Naver / ThinkPool / Toss / OpenDART / KRX / SEC / Yahoo / StockTwits / Reddit를 KR/US typed bundle과 panel로 정규화
- Lean Backtester: `.kis.yaml` 전략을 Lean Python 프로젝트로 변환하고 공식 `quantconnect/lean` Docker 런타임 실행
- Rust Core Engine: 실시간 WebSocket 디코딩, 전략 평가, 심볼/캐시 처리, KIS 실거래 워크스페이스 지원
- Next.js UI: 통합 Workspace(시세·전략·dry 워치봇), 격리된 Live Watchbot, Backtester
- generated TypeScript SDK + 공용 프런트 모듈로 국내/해외 화면을 일관된 UX로 구성

`/markets` 화면은 국내/해외 시장 보드를 공용 컴포넌트 기준으로 정리한 통합 콘솔입니다. 종목 전환, 호가, 실시간 피드, 커뮤니티, TradingAgents 보고서 카드를 같은 경험으로 사용할 수 있습니다.

### 3. 예제와 샘플 보존

`open-trading-api`의 예제와 샘플은 그대로 보존했습니다.

- `apps/open-trading-api/examples_llm/`
- `apps/open-trading-api/examples_user/`
- `apps/open-trading-api/legacy/`
- `apps/open-trading-api/strategy_builder/examples/`

이 경로들은 운영 런타임의 필수 구성은 아니지만, KIS API 동작 확인, 포팅 비교, AI 에이전트용 레퍼런스 사전으로 계속 유효합니다.

## 아키텍처

```text
TradingAgents Web/CLI        Strategy Builder / Trading UI
        |                                |
        |                                +----------+
        |                                           |
        +---------------> api-gateway <-------------+
                              |              \
                              |               \
                              v                v
                        context-service    core-engine
                              |                |
                              |                v
                              |       Korea Investment Open API
                              |
                     KR/US normalized bundles
                     + typed stock info panels

Backtester UI (3001)
        |
        v
  api-gateway (/api/backtest/*)
        |
        v
  lean-backtester
        |
        v
  quantconnect/lean
```

핵심 연결은 아래와 같습니다.

- TradingAgents는 `OPEN_TRADING_API_BASE_URL`로 `api-gateway`를 호출합니다.
- TradingAgents 기본 분석 경로는 `context-service`가 만든 KR/US bundle을 우선 소비합니다.
- `api-gateway`는 `TRADINGAGENTS_WEB_URL`로 TradingAgents 보고서 API를 프록시합니다.
- `api-gateway`는 `CONTEXT_SERVICE_URL`로 `/api/context/*`를 프록시하며, `3000/3002`는 same-origin `/api/context/*`로 typed panel을 조회합니다.
- 두 프로젝트는 루트 `.env`와 `docker-compose.yml`을 공유합니다.
- 영속 데이터는 루트 `data/` 아래 앱별·역할별 디렉터리로 분리하며, 단일
  `data/open-trading-api/` 공유 루트는 사용하지 않습니다.
- `context-service` 캐시와 source snapshot은 `data/context-service/` 아래에 저장됩니다.
- 기본 백테스트 템플릿은 이미지에 포함되며, 첫 기동 시 `data/backtester/templates/`로 복사되어 이후 사용자 수정분을 보존합니다.
- 첫 Lean 백테스트 실행 시 공식 `quantconnect/lean` 이미지가 Docker daemon으로 pull될 수 있어 수 분 이상 걸릴 수 있습니다.

## 저장소 구조

```text
.
├── apps/
│   ├── tradingagents/
│   │   ├── tradingagents/        # 핵심 Python 패키지
│   │   ├── cli/                  # CLI 엔트리포인트
│   │   ├── tests/                # 회귀/단위 테스트
│   │   └── samples/              # 예시 보고서·커뮤니티 export·샘플 스크립트
│   ├── context-service/
│   │   ├── service/              # KR/US bundle, panel, health, storage/cache
│   │   └── tests/                # provider / cache / boundary / API 회귀
│   └── open-trading-api/
│       ├── api-gateway-go/       # Go API Gateway
│       ├── core-engine-rust/     # Rust Engine
│       ├── strategy_builder/     # 통합 workspace-ui + 격리 live watch-bot UI
│       ├── backtester/           # Backtester + MCP
│       ├── frontend-shared/      # 공용 프런트 소스
│       ├── examples_llm/         # LLM 참조용 KIS 예제
│       ├── examples_user/        # 사용자 실행형 KIS 예제
│       └── legacy/               # 레거시 샘플 보관
├── docs/
│   ├── tradingagents/
│   ├── open-trading-api/
│   └── generated-code-policy.md
├── scripts/
│   ├── build-images.sh
│   ├── push-images.sh
│   ├── clean-artifacts.sh
│   └── verify-repository-contracts.sh  # architecture + backtester 계약 정본
├── data/
├── docker-compose.yml
├── .env.example
├── CHANGELOG.md
└── PROJECT_STRUCTURE_AND_SERVICES.md
```

## 저장소 계약 검증

구조 계약과 백테스터 회귀 계약은 다음 단일 명령을 정본으로 사용합니다.

```bash
./scripts/verify-repository-contracts.sh
```

## 빠른 시작

### 1. 사전 요구사항

- Docker Engine 또는 Docker Desktop
- KIS Open API 자격 증명
- 하나 이상의 LLM Provider API 키
- 로컬 개발 시 Python 3.11+ / Node.js 18+ / Rust toolchain / Go 1.24+ 권장

### 2. 환경 변수 준비

```bash
cp .env.example .env
```

직접 복사하지 않아도 다음 단계의 `init-dev-env.sh`가 `.env`가 없을 때 같은 템플릿으로
최초 1회 생성합니다. 이미 있는 `.env`는 바꾸지 않습니다.

시세 수집 키(조회 전용 — 계좌·주문 키는 넣지 않음)는 번호를 붙여 채웁니다.

| 증권사 | 변수 | 비고 |
|---|---|---|
| 한국투자증권 | `KIS_PROD_APP_1`·`KIS_PROD_SEC_1` (필수), `_2`·`_3` (선택) | 국장 일봉·원본 재수신. 키 하나당 조회 한도가 따로라 키를 늘리면 수집이 빨라짐 |
| LS증권 | `LS_PROD_APP_1`·`LS_PROD_SEC_1` (필수), `_2`·`_3` (선택) | 미장 일봉 갱신. TR 별 초당 한도가 키마다 따로 |

- 번호마다 앱키·시크릿을 **둘 다** 채워야 그 번호가 수집 풀에 들어갑니다.
- 같은 앱키를 두 번호에 넣거나 다른 프로그램(예: 매매 화면)과 같은 키를 함께 쓰면 한도를 나눠 쓰게 되고 토큰 발급이 충돌합니다. 키마다 별도로 발급합니다.
- 선택: `FINNHUB_API_KEY`(미장 휴일 보조 근거).

### 2-1. 키를 서비스에 넣기(최초·추가·교체 공통)

`.env` 에 수집 키를 넣고 다음 배포 명령 한 번을 실행합니다.

```bash
bash scripts/deploy-compose.sh
```

- 옮겨지는 곳: 한투 `data/secrets/api-gateway/kis-prod-{app,sec}-N`, LS `data/secrets/ls-coordinator/credentials/ls-prod-{app,sec}-N`.
- 배포가 키를 서비스별 비밀 파일로 옮기고(값 출력 없음, 권한 0600), 파일 메타데이터 지문을 Compose에 전달해 키 파일이 바뀐 서비스를 의존 서비스 준비 순서에 맞춰 다시 만듭니다. 중간 실패 뒤 같은 명령을 재시도해도 반영됩니다. 수집 갱신 시각(국장 20:10·20:30, 미장 05:00~09:00)은 피합니다.
- `.env` 에 키가 없거나 값이 비어 있으면 기존 비밀 파일을 보존합니다. 같은 값이면 파일을 다시 쓰지 않고, 새 값이면 교체합니다. 옮긴 뒤 `.env` 의 키 값은 지워도 됩니다(파일이 정본).
- 따옴표 없는 값의 공백 뒤 `#`는 주석으로 처리합니다. 값에 `$`가 있으면 보간하지 않고 오류로 중단하므로 키는 보간 없는 실제 값으로 넣습니다.
- 첫 배포에서는 지문 라벨 도입으로 대상 서비스(api-gateway·ls-coordinator)가 한 번 다시 만들어집니다.
- `deploy-compose.sh`를 거치지 않고 `docker compose up`을 실행하면 지문이 기본값 `unmaterialized`로 바뀌어 대상 서비스가 다시 만들어지고, materializer는 실행되지 않습니다. 기동은 `bash scripts/deploy-compose.sh`로 합니다.

### 3. 개발 환경 초기화

```bash
./scripts/init-dev-env.sh
```

`.env` 템플릿과 Compose가 선언한 로컬 bind 디렉터리를 준비하고 런타임 시크릿 5개를
값 출력 없이 생성합니다. 기존 파일과 디렉터리는 보존하므로 재실행해도 안전합니다. 시크릿 생성은
`scripts/provision-runtime-secrets.sh`가 단일 정본입니다.

### 4. 이미지 빌드 및 푸시

```bash
./scripts/build-images.sh
```

이 스크립트는 actual Git `HEAD`를 OCI revision으로 검증해 현재 Compose 스택의 12개 1st-party
이미지를 빌드한 뒤 같은 태그로 바로 푸시합니다. 외부 `IMAGE_REVISION`이 actual `HEAD`와 다르면
빌드 전에 거부합니다.

개발 태그를 쓰려면:

```bash
./scripts/build-images.sh --dev
```

`--dev`를 주면 `fentanest/mytradingdesk-*` 이미지가 `:dev` 태그로 빌드되고 바로 푸시됩니다.

Compose 기준 로컬 빌드만 확인하려면:

```bash
./scripts/deploy-compose.sh --build-only
```

`scripts/source-build-images.tsv`가 source-build 13서비스/12이미지의 명시적 허용목록입니다.
`--check`는 빌드 없이 HEAD·Compose mapping을, `--verify`는 기존 image/container label을 검사합니다.

### 5. 스택 실행

```bash
./scripts/deploy-compose.sh
```

배포 스크립트는 actual `HEAD`로 source image를 빌드하고 Compose를 `--wait`로 기동한 뒤 고유 이미지
12개와 실행 source container 12개의 `org.opencontainers.image.revision`을 exact 비교합니다.

브라우저 진입점 — 단일 게이트웨이 `http://localhost:8080` 하위 경로만 사용합니다
(직결 UI 포트 `2999`, `3000`~`3004`는 폐기):

- 입구 페이지: `http://localhost:8080`
- TradingAgents Web: `http://localhost:8080/agents`
- 시세 워크스페이스: `http://localhost:8080/trading`
- Strategy Builder: `http://localhost:8080/trading/builder`
- Backtester: `http://localhost:8080/backtest`
- Trading UI: `http://localhost:8080/trading`
- Watch Bot Dry-Run: `http://localhost:8080/trading/watch-bot`
- Watch Bot Live Order: `http://localhost:8080/watch-live/watch-bot`
- API Gateway: `http://localhost:8080/api/...` (호스트 도구·진단용 직결은 `http://127.0.0.1:2997`)

CLI 실행:

```bash
docker compose --profile cli run --rm tradingagents-cli
```

초기화 전 `data/`가 비어 있어도 정상입니다. `init-dev-env.sh`가 Compose 선언에서 아래
디렉터리를 만들고, 런타임이 그 내용을 채웁니다.

- `data/api-gateway/`, `data/core-engine/`, `data/backtester/`
- `data/candle-store/`, `data/shared/`, `data/operations/`, `data/diagnostics/`
- `data/context-service/`, `data/tradingagents/`, `data/nxt-archiver/`
- `data/secrets/`, `data/archive/`, `data/postgres/`

## 사용 흐름

### TradingAgents에서 보고서 만들기

1. `http://localhost:8080/agents`에서 종목과 분석 날짜를 입력합니다.
2. LLM Provider와 모델을 선택합니다.
3. 분석이 끝나면 보고서와 `report_manifest.json`이 저장됩니다.
4. 보고서 변수 문자열은 이후 자동 진입/청산 로직의 입력값으로 재사용할 수 있습니다.

### Strategy Builder와 Backtester 사용하기

1. `http://localhost:8080/trading/builder`에서 전략을 설계하거나 프리셋을 불러옵니다.
2. `.kis.yaml`로 내보낸 뒤 `http://localhost:8080/backtest`에서 백테스트합니다.
3. `3001`은 YAML 전략을 공식 QuantConnect Lean으로 실행하고, 결과를 다시 통합 UI 형식으로 돌려줍니다.
4. 검증된 전략을 다시 Builder 또는 Trading UI에서 실행합니다.

### `/markets`에서 보고서와 시세를 함께 보기

`http://localhost:8080/trading/markets`에서는 다음이 한 화면으로 연결됩니다.

- 국내/해외 종목 전환
- 실시간 시세, 호가, 체결 피드
- 커뮤니티 수집 결과
- TradingAgents 보고서 미리보기 / DOCX 다운로드

이 저장소에서는 국내/해외 보드가 공용 컴포넌트 기반으로 정리되어, 모바일과 데스크톱 모두 같은 UI/UX 기준을 따릅니다.

## TradingAgents를 코드에서 직접 쓰기

TradingAgents Python 패키지는 여전히 직접 import해서 사용할 수 있습니다.

```python
from tradingagents.graph.trading_graph import TradingAgentsGraph
from tradingagents.default_config import DEFAULT_CONFIG

config = DEFAULT_CONFIG.copy()
config["llm_provider"] = "openai"
config["deep_think_llm"] = "gpt-5.4"
config["quick_think_llm"] = "gpt-5.4-mini"

ta = TradingAgentsGraph(debug=True, config=config)
_, decision = ta.propagate("005930", "2026-05-21")
print(decision)
```

미국장 티커뿐 아니라 한국장 티커도 동일 흐름으로 분석할 수 있으며, 필요 시 `OPEN_TRADING_API_BASE_URL`을 통해 추가 시장 데이터를 가져옵니다.

## KIS 샘플 코드 실행

운영 스택과 별개로, KIS 원본 예제는 여전히 직접 실행할 수 있습니다.

```bash
cd apps/open-trading-api
uv run python examples_user/domestic_stock/domestic_stock_examples.py
uv run python examples_llm/domestic_stock/inquire_price/chk_inquire_price.py
```

`examples_llm/`은 API 단위 레퍼런스, `examples_user/`는 실제 사용 예제, `legacy/`는 과거 샘플 비교용으로 유지합니다.

## 문서

- [PROJECT_STRUCTURE_AND_SERVICES.md](/home/better0101/projects/mytradingdesk/PROJECT_STRUCTURE_AND_SERVICES.md)
- [docs/architecture-invariants.md](/home/better0101/projects/mytradingdesk/docs/architecture-invariants.md)
- [docs/open-trading-api/README.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/README.md)
- [docs/open-trading-api/lean-backtester-architecture.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/lean-backtester-architecture.md)
- [docs/open-trading-api/runtime-architecture-and-storage.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/runtime-architecture-and-storage.md)
- [docs/open-trading-api/auto-trading-watch-bot-behavior.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/auto-trading-watch-bot-behavior.md)
- [docs/tradingagents/README.md](/home/better0101/projects/mytradingdesk/docs/tradingagents/README.md)

## 라이선스

`TradingAgents`에서 파생된 코드와 그 통합 작업물은 Apache License 2.0 기준을 따르도록 정리했습니다.

- Apache-2.0 원문: [LICENSES/Apache-2.0.txt](/home/better0101/projects/mytradingdesk/LICENSES/Apache-2.0.txt)
- TradingAgents 패키지 라이선스: [apps/tradingagents/LICENSE](/home/better0101/projects/mytradingdesk/apps/tradingagents/LICENSE)
- 변경/출처 고지: [NOTICE](/home/better0101/projects/mytradingdesk/NOTICE), [apps/tradingagents/NOTICE](/home/better0101/projects/mytradingdesk/apps/tradingagents/NOTICE)

루트 저장소 전체는 출처가 다른 자산을 함께 포함하므로, 재배포 시에는 `apps/tradingagents/` 계열의 Apache-2.0 조건과 다른 컴포넌트의 개별 조건을 함께 확인하는 전제를 권장합니다.

## 정리 메모

- 앱 루트별 중복 README, 개별 compose, 개별 이미지 빌드 스크립트는 제거하고 루트 기준 운영 방식으로 통일했습니다.
- `open-trading-api` 예제·샘플·레거시 자산은 보존했습니다.
- 이미지 네임스페이스는 기본값 `fentanest`, 이미지 이름은 `mytradingdesk-*` 계열을 사용합니다.

## 면책

이 저장소는 연구·개발·검증 목적의 프레임워크입니다. 시장 데이터 품질, 모델 선택, 프롬프트, 체결 환경, 외부 API 상태에 따라 결과는 달라질 수 있으며, 투자 자문으로 간주될 수 없습니다.
