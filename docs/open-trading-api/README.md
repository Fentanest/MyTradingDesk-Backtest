# open-trading-api Docs

이 디렉터리는 현재 통합 스택에서 살아있는 `open-trading-api` 운영 문서만 진입점으로 모읍니다. 완료된 전환 계획, 폐기된 알고리즘 드로잉 설계, 과거 Rust 백테스터 비교 문서는 운영 인덱스에서 제거했습니다.

## 먼저 볼 문서

| 문서 | 언제 먼저 볼지 | 핵심 질문 |
| --- | --- | --- |
| [PROJECT_STRUCTURE_AND_SERVICES.md](/home/better0101/projects/mytradingdesk/PROJECT_STRUCTURE_AND_SERVICES.md) | 통합 루트와 서비스 경계를 먼저 파악할 때 | 어떤 서비스가 어디에 있고 Compose에서 어떻게 연결되는가 |
| [docs/architecture-invariants.md](/home/better0101/projects/mytradingdesk/docs/architecture-invariants.md) | 큰 구조를 바꾸기 전 | 3001 Lean, Go+Rust KIS 경계, context-service 경계에서 지켜야 할 불변식은 무엇인가 |
| `lean-backtester-architecture.md` | 3001 백테스터 구조를 확인할 때 | `.kis.yaml`이 공식 QuantConnect Lean과 어떻게 연결되는가 |
| `runtime-architecture-and-storage.md` | Docker 볼륨, `.env`, 데이터 루트를 정리할 때 | 어떤 경로가 영속 데이터이고 어떤 서비스가 쓰는가 |
| `auto-trading-watch-bot-behavior.md` | dry/live watch-bot 동작을 확인할 때 | dry-run/live-order 작업, kill switch, 추가매수/분할매도는 어떻게 돌고 있는가 |
| `watch-bot-minute-timeframe-strategy.md` | 분봉 전략을 watch-bot에 적용할 때 | 완료봉 기준, 분봉 데이터, 주문 중복 방지는 어떻게 해석하는가 |
| `live-write-validation-boundary.md` | 실계좌/실브리지 검증 범위를 정할 때 | 자동화 검증과 수동 운영 경계는 어디인가 |
| `portfolio-read-model-and-snapshots.md` | 전 계좌 보유종목·TWR·스냅샷을 운영할 때 | fan-out, 컷오프, Toss midRate, HMAC 경로, 키움 수동 검증 경계는 무엇인가 |
| `convention.md` | Go/Rust/Next.js 수정 규칙을 맞출 때 | 어떤 스타일과 구조를 지켜야 하는가 |
| `domestic-stock-port-gap-audit-20260518.md` | 국내주식 포팅 범위를 점검할 때 | 원본 KIS 대비 아직 비어 있는 구간이 있는가 |
| [apps/open-trading-api/backtester/README.md](/home/better0101/projects/mytradingdesk/apps/open-trading-api/backtester/README.md) | 백테스터 앱 자체를 볼 때 | 3001 UI, Lean backend, MCP, 템플릿은 어떻게 배치되는가 |
| [apps/open-trading-api/strategy_builder/README.md](/home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/README.md) | 통합 작업공간 프런트를 볼 때 | 스테이지 빌더·시장 데스크·dry/live 워치봇은 어떻게 구성되는가 |
| [apps/open-trading-api/examples.md](/home/better0101/projects/mytradingdesk/apps/open-trading-api/examples.md) | `examples_llm` API 인벤토리를 훑을 때 | 어떤 예제가 어떤 KIS 엔드포인트를 다루는가 |

## 보존 정책

- `examples_llm/`, `examples_user/`, `legacy/`, `strategy_builder/examples/`는 포팅 비교와 KIS API 참조 가치가 있어 유지합니다.
- 현재 운영 경로는 루트 `README.md`, `docker-compose.yml`, `PROJECT_STRUCTURE_AND_SERVICES.md`, 이 디렉터리의 운영 문서를 기준으로 봅니다.
- `docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md`는 구현 계획 진입점이 아니라 `test_intraday_document_*` 회귀 테스트의 추적성 fixture로만 보존합니다.
- 완료된 계획 문서와 현재 사실과 충돌하는 비교 문서는 새 작업의 진입점으로 두지 않습니다. 필요한 이력은 `CHANGELOG.md`에서 찾습니다.
- 리팩토링 계획 문서는 작업 중 Git 비추적 `docs/jobs/todo`에서 관리하고, 종결 시 핵심 결과와 살아 있는 후속을 `CHANGELOG.md`·`docs/backlog.md`에 반영한 뒤 원문을 오프라인 아카이브로 묶습니다.
