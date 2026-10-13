# open-trading-api 작업 메모

이 파일은 `apps/open-trading-api/` 하위에서 작업할 때 보는 짧은 안내입니다. 전역 규칙은 루트 [AGENTS.md](/home/better0101/projects/mytradingdesk/AGENTS.md)를 따르고, 서비스 구조는 [PROJECT_STRUCTURE_AND_SERVICES.md](/home/better0101/projects/mytradingdesk/PROJECT_STRUCTURE_AND_SERVICES.md)를 먼저 확인합니다.

## 현재 런타임 경계

- `api-gateway-go/`: Go/Fiber API Gateway. KIS REST, 계좌/주문, TradingAgents/context bridge, Lean backtest proxy를 담당합니다.
- `core-engine-rust/`: Rust/Axum 런타임. 실시간 WebSocket, 전략 평가, 주문 보조, watch-bot 실행 경로를 담당합니다.
- `backtester/`: `3001` Backtester UI와 Lean backend입니다. 현재 백테스트 계산 엔진은 Rust native가 아니라 `lean-backtester -> quantconnect/lean`입니다.
- `strategy_builder/`: `3000/3002/3003/3004` 공용 Next.js frontend source입니다. 현재 전략 작성 UX는 알고리즘 드로잉이 아니라 스테이지 기반 빌더입니다.
- `ls-market-feed/`, `market-screener/`: LS 실시간 feed와 screener producer/consumer 경로입니다.
- `examples_llm/`, `examples_user/`, `legacy/`: 운영 경로가 아니라 KIS 원본 포팅 비교와 API 참조를 위한 보존 영역입니다.

## 자주 확인할 문서

- 운영 문서 인덱스: [docs/open-trading-api/README.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/README.md)
- 3001 백테스터 구조: [docs/open-trading-api/lean-backtester-architecture.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/lean-backtester-architecture.md)
- 런타임 저장소와 Docker 볼륨: [docs/open-trading-api/runtime-architecture-and-storage.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/runtime-architecture-and-storage.md)
- watch-bot 동작: [docs/open-trading-api/auto-trading-watch-bot-behavior.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/auto-trading-watch-bot-behavior.md)

## 주의

- KIS API는 호출 제한이 있으므로 종목별 반복 호출보다 batch/cache/WS 경로를 우선합니다.
- `통합`/`NXT` 국장 세션 문맥을 임의로 `정규장(J)`으로 덮어쓰지 않습니다.
- `3001` 백테스트 엔진, Go/Rust 경계, context-service 수집 경계는 구조 변경 시 문서와 테스트를 함께 갱신합니다.

## 2026-08-31 upstream 선별 결론

- `b4e6249` 보안 패치는 현행 경로가 실존하는 project manager/schema/codegen/parser와 frontend loopback 기본값만 이식했습니다. 삭제된 upstream Python backend·executor·storage를 되살리지 않습니다.
- KIS Trading MCP의 env injection/SSE token/Windows stdio는 수용했습니다. KIS Code Assistant NPM 배포 패키지는 로컬 Docker/Python 배포 경계 밖이라 기각했습니다.
- 해외주식 미국 매도 모의 TR은 `VTTT1001U`가 정본이며 `T`→`V` 문자열 추론을 금지합니다. `tr_registry.overrides.yaml`의 명시 행렬과 `order_trid.go`를 함께 고칩니다.
