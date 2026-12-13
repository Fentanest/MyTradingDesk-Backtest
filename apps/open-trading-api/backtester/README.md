# Backtester

캔들 저장소의 백테스트 UI·LEAN backend와 자체 MCP다. 실행 엔진은 `lean_backend/backtest_engine_capabilities.json`이 정한다. 국장(KRX/J)과 미장(정규 세션, 분봉은 정규·프리·애프터·주간거래 주문창 포함)의 단순 단일 시계열은 공식 LEAN으로 실행할 수 있고, NXT/NX·통합/UN, 다단계/그래프, `equal_rebalance`, 비교는 Rust 재생 엔진을 사용한다. 이 표에 없는 시장·세션·거래소·주기 조합이나 `equal_rebalance`의 명시 `engine=lean` 또는 LEAN 직접 요청은 `LEAN_MARKET_CONTEXT_UNSUPPORTED`로 거부한다. 과거 KIS upstream MCP는 제거됐지만 여기의 `kis_mcp/`는 백테스트 도구로 유지한다.

## 진입점

승인된 기동은 루트 [배포 런북](../../../docs/deployment-runbook.md)을 따른다. 브라우저 기본 주소는 `http://localhost:8081/backtest`, 수집 대상은 `/backtest/collection-targets`, 적재 관측은 `/backtest/markets/candle-store`다. Compose UI는 internal 3000이며 host 직결 publish는 없다. 개발 전용 `start.sh`는 3001을 사용한다.

Gateway 진단은 loopback 3097, Core는 3098이다. LEAN은 internal 8002이며 Docker socket으로 공식 `quantconnect/lean`을 실행한다. Core는 캔들 단일 writer·수집 대상·휴지통·Rust 재생을 담당한다. 주문·실시간 워크스페이스는 없다.

## 실행과 데이터

프리셋 또는 `.kis.yaml`·종목·기간·세션·증권사를 선택한다. 선택 증권사의 공식 기본 수수료와 체결일별 법정 세금을 사용하며 우대는 입력한다. 슬리피지 기본 0이다. 과거 캔들은 store에서만 읽으며 실행 중 외부 공급자로 결손을 보충하지 않는다. 국장 원천은 한투, 미장은 LS다.

수집에서 빼도 기존 데이터는 유지한다. 삭제는 7일 휴지통으로 두 엔진에서 숨기고, 만료 후 정비 가능 시 영구 삭제 정산한다. 대상 종목은 삭제할 수 없다. [저장 계약](../../../docs/open-trading-api/runtime-architecture-and-storage.md)과 [운영자 API](../../../docs/open-trading-api/system-status-operator-runbook.md)를 따른다.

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
- `KIS_API_TIMEOUT` 기본값: backtest 도구 `600`, strategy 도구 `30`초
- `KIS_MCP_DATA_DIR` 기본값 `../../../data/backtester/mcp` 또는 `DATA_ROOT/mcp`
- `BACKTEST_TEMPLATE_DIR` 기본값 `../../../data/backtester/templates` 또는 compose의 `/app/data/templates`
- workspace 기본값 `../../../data/backtester/workspace` 또는 compose의 `/app/data/workspace`
- `LEAN_ENGINE_IMAGE` 기본값 `quantconnect/lean@sha256:a6dae7702a0762f3f6d7a9754c4e53e53b92f80a49db50161fed8e5dd94eaae4`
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

Gateway의 `POST /api/backtest/run`은 전략·시장별 엔진으로 분기한다. `compare`는 Rust, `bt-` job은 Rust, `lean-` job은 LEAN으로 status/result를 조회한다. Rust job은 factsheet PDF를 지원한다. Gateway 내부 jobs/delete/files API 전체가 nginx 브라우저 허용목록에 공개되는 것은 아니다. 실제 공개 경로는 `apps/web-gateway/nginx.conf`를 확인한다.

## 디렉터리·검사

`lean_backend/`는 LEAN job·비용표, `kis_backtest/`는 전략 schema·코드 생성·결과/지표, `frontend/`는 Next.js, `kis_mcp/`는 자체 백테스트 MCP, `templates/`는 기본 YAML이다. `templates_experimental/`는 기본 Docker 세트에서 제외한다.

루트에서 `bash scripts/verify-repository-contracts.sh`로 아키텍처·백테스터 계약을 확인한다. 화면 변경의 관련 프런트·브라우저 검사와 최종 이미지/운영 게이트는 [검증 가이드](../../../docs/verification-guide.md)를 따른다.

— Codx (BT-P4, 2026-10-25)
