# Backtester

KIS Open Trading API의 백테스트 UI와 MCP 서버입니다.

현재 `3001` 백테스트 런타임은 **`api-gateway-go` + `lean-backtester` + 공식 `quantconnect/lean` Docker 엔진** 입니다. 프리셋 전략의 저장소 기준 SSOT는 [`backtester/templates/`](./templates/) 이고, 배포용 Docker 이미지는 이 템플릿들을 내장한 뒤 첫 기동 시 로컬 `data/backtester/templates/`로 복사합니다.

저장 경로와 Docker 볼륨 기준은 루트 문서 [docs/open-trading-api/runtime-architecture-and-storage.md](../../../docs/open-trading-api/runtime-architecture-and-storage.md)를 참고하세요.

## 빠른 시작

```bash
# 1) 루트 스택 기동
make up

# 2) Backtester UI 실행
cd backtester
./start.sh
```

- UI: `http://localhost:8080/backtest` (직결 3001 publish는 폐기)
- API Gateway: `http://localhost:8080/api/...` (호스트 진단 직결 `127.0.0.1:3097`)
- Lean Backtester: internal `http://lean-backtester:8002`
- Rust Core Engine: `http://localhost:2998` (`3001` 계산 엔진이 아니라 KIS 실시간/주문 런타임)

`start.sh` 는 프런트엔드만 실행합니다. 백테스트 API는 반드시 루트 스택이 먼저 떠 있어야 합니다.

첫 공식 Lean 실행 전 Docker Hub pull 시간을 줄이고 싶다면 루트에서 아래 스크립트로 이미지를 미리 받아둘 수 있습니다.

```bash
./scripts/prefetch-lean-image.sh
```

## 구성

```text
Backtester UI (Next.js :3001)
        |
        v
API Gateway (Go/Fiber :2997)
  - /api/backtest/*
  - /api/files/*
  - /api/strategies/*
        |
        v
Lean Backtester (FastAPI :8002, internal)
  - `.kis.yaml` 로드 / 파라미터 바인딩
  - Lean Python 알고리즘 코드 생성
  - candle store/cache·LS 데이터를 Lean CSV로 투영
  - 공식 `quantconnect/lean` Docker 엔진 실행
        |
        v
QuantConnect Lean Docker Runtime

별도 경로:
Core Engine (Rust/Axum :2998)
  - LS/store 시계열과 명시적 브로커 실행 워크스페이스
  - LS 국내 심볼·Nasdaq parity 후보·캔들 캐시 처리
  - `/markets`, `/realtime`, 실거래 지원
```

## 주요 기능

- 원본 프리셋 10종 + stage builder 운영 샘플 1종 백테스트
- `.kis.yaml` 업로드 기반 커스텀 전략 백테스트
- 일봉/분봉(`1d`, `1m`, `5m`, `15m`, `30m`, `60m`) 백테스트
- 공식 QuantConnect Lean 통계/주문 결과 기반 응답
- 전략/벤치마크 자산 곡선 시각화
- 수익률, CAGR, 샤프, MDD, 승률 등 핵심 지표
- Grid/Random Search 기반 파라미터 최적화
- MCP 서버를 통한 AI 에이전트 연동
- HTML/JSON 리포트 생성

## 프리셋 템플릿

프리셋 전략 YAML 원본은 [`backtester/templates/`](./templates/) 아래에 있습니다. 실제 compose 런타임에서는 이미지 내 기본 템플릿이 `BACKTEST_TEMPLATE_DIR`로 복사되고, 사용자가 수정한 내용은 그 로컬 데이터 경로에 남습니다.

- `sma_crossover`
- `momentum`
- `week52_high`
- `consecutive_moves`
- `ma_divergence`
- `false_breakout`
- `strong_close`
- `volatility_breakout`
- `short_term_reversal`
- `trend_filter_signal`
- `kospi_daily_breakout_15m_scale_in`

Go gateway, Lean backtester, MCP 서버가 모두 이 템플릿 디렉터리를 공유합니다.
Codx가 실험적으로 만들었던 복잡 preset들은 `templates_experimental/`로 분리되어 기본 Docker 이미지와 기본 compose 템플릿 세트에서는 제외됩니다.

## MCP 서버

```bash
cd backtester
bash scripts/start_mcp.sh
```

기본 엔드포인트는 `http://127.0.0.1:3846/mcp` 입니다.

지원 도구:

- `list_presets`
- `get_preset_yaml`
- `validate_yaml`
- `list_indicators`
- `run_backtest`
- `run_preset_backtest`
- `get_backtest_result`
- `retry_backtest`
- `run_batch_backtest`
- `run_optimize`
- `get_report`

환경 변수:

- `TRADING_API_GATEWAY_URL` 기본값 `http://127.0.0.1:3097` (호스트 게시 포트, `API_GATEWAY_PORT`) (`KIS_API_BASE_URL`은 호환 읽기만 유지)
- `KIS_TRADE_MODE` 기본값 `vps`
- `KIS_API_TIMEOUT` 기본값 `600`
- `KIS_MCP_DATA_DIR` 기본값 `../../../data/backtester/mcp` 또는 `DATA_ROOT/mcp`
- `BACKTEST_TEMPLATE_DIR` 기본값 `../../../data/backtester/templates` 또는 compose의 `/app/data/templates`
- workspace 기본값 `../../../data/backtester/workspace` 또는 compose의 `/app/data/workspace`
- `LEAN_ENGINE_IMAGE` 기본값 `quantconnect/lean:latest`
- `LEAN_BACKTEST_TIMEOUT_SECONDS` 기본값 `900`
- `LEAN_IMAGE_PULL_TIMEOUT_SECONDS` 기본값 `1800`
- `LEAN_MAX_CONCURRENT_RUNS` 기본값 `2` (서비스별 `1~8`)
- `LEAN_CONTAINER_MEMORY` 기본값 `2g`
- `LEAN_CONTAINER_CPUS` 기본값 `2.0`
- `LEAN_CONTAINER_PIDS_LIMIT` 기본값 `512`

각 Lean 실행 컨테이너는 잡 기반 고유 이름과 mytradingdesk 소유 라벨을 가집니다.
실행 timeout이면 그 이름의 컨테이너를 강제 회수하고, `lean-backtester` 기동 시에는
같은 소유 라벨이 붙은 잔존 컨테이너만 한 번 정리합니다. 다른 Docker 컨테이너는
회수 대상에 포함하지 않습니다.

## API 메모

- `POST /api/backtest/run`
  `strategy_id` 또는 `yaml_content` 중 하나를 받아 Lean 백테스트 잡을 실행합니다.
  선택적으로 `interval` (`1d`, `1m`, `5m`, `15m`, `30m`, `60m`) 을 함께 보낼 수 있습니다.
- `GET /api/backtest/jobs`
  현재 잡 목록을 조회합니다.
- `GET /api/backtest/:job_id/status`
  잡 진행 상태를 조회합니다.
- `GET /api/backtest/:job_id/result`
  완료된 결과를 조회합니다.
- `DELETE /api/backtest/:job_id`
  잡을 제거합니다.
- `GET /api/files/templates`
  공유 YAML 템플릿 목록을 조회합니다.
- `GET /api/files/export/:id?format=yaml`
  전략 YAML을 내려줍니다. `python`, `zip` export는 현재 지원하지 않습니다.
- `GET /metrics`
  Go gateway 가 수집한 KIS 호출량/실패율/지연 메트릭을 Prometheus 텍스트 포맷으로 노출합니다.
- `GET http://localhost:2998/metrics`
  Rust core-engine 이 수집한 KIS 호출량/실패율/지연 메트릭을 Prometheus 텍스트 포맷으로 노출합니다. 이 값은 `3001` Lean 결과 지표가 아닙니다.

## 디렉터리

```text
backtester/
├── lean_backend/              # Lean 잡 서비스 (FastAPI)
├── kis_backtest/              # Lean 코드 생성/결과 포맷/Python 지원 패키지
├── frontend/                  # Next.js UI
├── kis_mcp/                   # MCP 서버와 도구
├── templates/                 # 기본 포함 프리셋 YAML (원본 10 + stage builder 샘플 1)
├── templates_experimental/    # Docker 기본 세트에서 제외한 실험용 preset
├── scripts/start_mcp.sh       # MCP 실행 스크립트
├── start.sh                   # UI 실행 스크립트
└── README.md
```

## 검증

```bash
.venv-tests/bin/python -m pytest apps/open-trading-api/backtester/tests/test_gateway_client_request_target.py apps/open-trading-api/backtester/tests/test_lean_app_health_fetch.py apps/open-trading-api/backtester/tests/test_lean_service_backtest_daily_result.py
npm --prefix backtester/frontend run build
go test ./api-gateway-go/...
docker compose build lean-backtester api-gateway backtester-ui
```
