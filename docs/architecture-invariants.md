# Architecture Invariants

작성일: 2026-05-23

이 문서는 최근 통합과 리팩토링 과정에서 다시 흔들리면 안 되는 기준선을 명시합니다.

목적은 간단합니다.

- 큰 구조가 조용히 다른 방향으로 바뀌는 것을 막는다.
- 구현과 문서, 테스트가 같은 기준을 보게 만든다.
- “겉보기는 비슷한데 내부는 완전히 다른 제품”이 되는 일을 방지한다.

## 1. 백테스터

- `3001`의 실제 실행 엔진은 공식 `QuantConnect Lean`이다.
- 전략 작성 UX는 `.kis.yaml` 중심을 유지한다.
- `lean-backtester`는 YAML 전략을 Lean Python 알고리즘과 Lean CSV 데이터셋으로 변환해 공식 Lean을 실행하는 래퍼 서비스다.
- `core-engine-rust`는 백테스트 엔진이 아니라 KIS 실시간/주문/스트리밍 쪽 Rust 런타임 역할을 유지한다.

즉, `3001`이 다시 “우리 자체 백테스트 엔진”으로 조용히 대체되면 안 된다.

## 2. 브로커 실행 런타임과 KIS 경계

- `open-trading-api`의 핵심 브로커 워크스페이스는 `Go + Rust` 구조를 유지한다.
- `api-gateway`는 HTTP 경계, 브리지, 조립 책임을 가진다.
- `core-engine-rust`는 LS/store 시세 계산과 사용자가 명시 선택한 실행 provider의 주문·체결 상태를 담당한다.
- KIS 관련 API 계약은 가능하면 `frontend-shared` 타입과 함께 유지한다.

KIS는 명시 선택한 주문·계좌·잔고·체결통보와 수동 호환 표면에만 남는다. 일반 시세·분석·
백테스트가 KIS로 자동 폴백하거나 provider 누락을 KIS로 바꾸면 안 된다. 또한 실행 경로를
Python 중심으로 되돌리거나 gateway 없이 프런트가 각 런타임을 직접 때리는 구조로 바뀌면 안 된다.

## 3. 외부 수집 경계

- 미장/국장 외부 수집의 원칙적 진입점은 `context-service`다.
- `TradingAgents`는 원칙적으로 bundle 소비자이며, 직접 외부 웹/공식 소스를 긁는 책임을 갖지 않는다.
- `3000/3002`의 종목 정보 허브도 가능하면 `context-service`가 만든 panel/bundle 계약을 통해 읽는다.
- 새 소스를 추가할 때는 우선 `context-service` provider/adapter에 넣고, `TradingAgents`나 UI가 직접 별도 fetch를 추가하지 않는다.

예외가 필요하면 문서화와 테스트가 함께 따라와야 한다.

## 4. TradingAgents 분석 구조

- `market`, `news`, `sentiment`, `fundamentals` 분석가는 기본적으로 `context_bundle` 기반 분석가다.
- 기본 graph 경로는 bundle-only 구조를 유지한다.
- ToolNode / tool-calls round는 기본 analyst spec에 섞이지 않으며, 필요하다면 명시적 opt-in과 테스트가 있어야 한다.
- 보고서 산출물은 `report_manifest.json`을 포함하고, 진입/청산 관련 구조화 필드를 계속 유지한다.

즉, 수집 책임과 분석 책임은 다시 섞이지 않아야 한다.

## 5. Stock Info Hub

- `3000`과 `3002`의 종목 상세는 공유 가능한 `StockInfoHub` 계열 컴포넌트를 최대한 재사용한다.
- 종목 정보 허브는 최소한 다음 패널을 유지한다.
  - `CompanyOverviewPanel`
  - `FinancialStatementsPanel`
  - `BrokerReportsPanel`
  - `OfficialFilingsPanel`
  - `TradingAgentsReportPanel`
  - `HeadlineTimelinePanel`
- panel 계약은 `status`, `warnings`, `source_timings_ms`, `meta.summary`, `meta.highlights`, `meta.key_facts`를 유지한다.
- same-origin `/api` 경유 동작은 깨지면 안 된다.

즉, 다시 모든 것을 generic markdown blob 하나로 되돌리면 안 된다.

## 6. 모바일 완결성

- `2999`, `3000`, `3001`, `3002`는 데스크톱 기능을 모바일에서도 잃지 않아야 한다.
- 모바일은 단순 축소 레이아웃이 아니라 별도 상호작용 모델을 가진다.
- drawer, bottom sheet, sticky bar, floating action 중 필요한 장치를 서비스별로 명시적으로 사용한다.
- 데스크톱에는 있는데 모바일에는 접근 경로가 사라지는 기능은 허용하지 않는다.

## 7. 운영 및 검증

- 중요한 구조 변경은 문서와 테스트를 함께 바꾼다.
- 최소 검증 기준:
  - 관련 Python/Go 테스트
  - 필요한 프런트 빌드
  - `docker compose config`
  - 영향 서비스의 health / route smoke
- 브리지 health는 최소한 아래가 유지돼야 한다.
  - `/api/health`
  - `/api/context/health`
  - `/api/trading-agents/health`

## 8. 변경 허용 규칙

아래 변화는 문서/테스트 없이는 허용하지 않는다.

- `3001` 실행 엔진 교체
- `Go + Rust` KIS 경계 붕괴
- `context-service` 우회 수집 추가
- bundle-only analyst를 tool-round 구조로 되돌리는 변경
- Stock Info Hub 패널 계약 축소
- 모바일에서 기능 접근 경로 삭제

즉, 큰 방향을 바꾸는 변경은 반드시 “왜 바꾸는지”, “무엇을 대체하는지”, “어떤 테스트로 고정하는지”를 같이 남겨야 한다.
