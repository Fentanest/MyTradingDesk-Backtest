# Documentation Guide

> BT-P4 범위 정정 (2026-10-25 Codx): WTS TradingAgents 문서의 보존 인덱스다. 캔들 저장소에는 apps/tradingagents·context-service·분석 UI가 없으며 이 인덱스 아래 문서의 소스·env·포트는 해당 WTS 기준이다. 현재 캔들 구조는 루트 `PROJECT_STRUCTURE_AND_SERVICES.md`가 정본이다.

이 폴더의 문서는 성격이 다르다. 먼저 어떤 관점에서 보고 싶은지 정하면 훨씬 빠르게 필요한 정보를 찾을 수 있다.

## 먼저 볼 문서

| 문서 | 언제 먼저 볼지 | 핵심 질문 |
| --- | --- | --- |
| [PROJECT_STRUCTURE_AND_SERVICES.md](../../PROJECT_STRUCTURE_AND_SERVICES.md) | 통합 루트와 서비스 경계를 먼저 파악할 때 | TradingAgents가 전체 스택 안에서 어떤 위치를 차지하는가 |
| `docker-storage-and-env.md` | Docker로 띄우거나 `open-trading-api`와 연결할 때 | 무엇을 볼륨으로 빼야 하고, 어떤 `.env`가 유지되는가 |
| `project-structure.md` | 코드 구조를 파악하거나 모듈을 수정할 때 | 어느 폴더가 어떤 책임을 가지며, 어디를 고쳐야 하는가 |
| `us-vs-kr-data-source-comparison.md` | TradingAgents가 미장/국장에서 어떤 외부 소스를 실제로 쓰는지 볼 때 | 어떤 데이터는 `context-service`가 대신 수집하고, 시장별 입력 컨텍스트는 어디서 달라지는가 |
| `kr-official-market-data-capabilities.md` | 대차·공매도·선물·옵션 같은 공식 거래정보 범위를 확인할 때 | KIS/KRX 공식 소스 중 이미 쓸 수 있는 것과 아직 미연결인 것이 무엇인가 |
| `agent-prompts.md` | 에이전트 프롬프트를 조정할 때 | 어떤 에이전트가 어떤 지시를 받고 있는가 |
| `agent-prompts-excerpts.md` | 프롬프트 일부만 빠르게 확인할 때 | 지금 들어가는 핵심 프롬프트 조각이 무엇인가 |
| `doc-sync-matrix.md` | 프롬프트/소스 변경 시 어떤 운영 문서가 같이 움직이는지 사람 눈으로 빠르게 훑을 때 | 어떤 코드 파일이 어떤 md와 연결되어 있고, 반대로 어떤 md가 어떤 코드 변경을 함께 요구하는가 |
| `doc-sync-by-document.md` | 특정 운영 문서를 수정할 때 관련 코드 엔트리만 좁혀서 볼 때 | 이 md와 같이 다시 열어야 하는 소스가 무엇인가 |
| `tradingagents/doc_sync_registry.py` | 프롬프트/소스 변경에 어떤 문서를 같이 갱신해야 하는지 source-of-truth를 확인할 때 | 어떤 코드 파일이 어떤 운영 문서와 묶여 있는가 |

## 변경 시 문서 동기화 체크리스트

- 프롬프트 본문이나 역할 책임을 바꿨다면 `agent-prompts.md`와 필요한 경우 `agent-prompts-excerpts.md`를 같이 갱신한다.
- 국장/미장 소스, bundle 입력, 공식 데이터 범위를 바꿨다면 `us-vs-kr-data-source-comparison.md`와 필요한 경우 `kr-official-market-data-capabilities.md`를 같이 갱신한다.
- `context-service -> TradingAgents` 번들 계약이나 런타임 동작을 바꿨다면 이 폴더 문서뿐 아니라 루트 `PROJECT_STRUCTURE_AND_SERVICES.md`, `CHANGELOG.md`까지 같이 확인한다.
- 바꾸는 파일이 prompt/source sync 대상인지 먼저 `tradingagents/doc_sync_registry.py`에서 확인한다.
- 빠르게 스캔할 때는 `doc-sync-matrix.md`, 실제 수정 기준은 `tradingagents/doc_sync_registry.py`로 본다.
- 특정 문서 하나를 수정 중이면 `doc-sync-by-document.md`에서 그 문서 섹션만 먼저 본다.
- 문서 갱신 전에는 실제 기준 파일을 다시 연다.
  - metadata registry: `tradingagents/doc_sync_registry.py`
  - generated matrix: `docs/tradingagents/doc-sync-matrix.md`
  - generated filtered export: `docs/tradingagents/doc-sync-by-document.md`
  - 프롬프트: `tradingagents/agents/**`
  - 소스/수집: `tradingagents/dataflows/**`, `tradingagents/context_service.py`
  - 런타임: `tradingagents/web/runtime.py`

## 지금 기준으로 기억할 핵심

- 런타임 영속화 루트는 `/app/data`다.
- Web 보고서는 `reports/by_date/<date>/<ticker>/<run_id>/saved_report/` 아래에 저장된다.
- CLI는 실행 중간 로그와 섹션을 `<results_dir>/<ticker>/<analysis_date>/reports/`에 저장하고, 최종 합본 저장은 사용자가 지정한 경로를 쓴다. 기본 제안 경로는 `./reports/<ticker>_<timestamp>/`다.
- 신형 네이버 종토방은 `stock.naver.com/api/community/discussion/posts`를 우선 사용한다.
- 국장 sentiment/news 보강은 ThinkPool 종목토론, 이슈 키워드, 요약 헤드라인, 분석 모듈을 함께 사용한다.
- 현재 기본 분석 경로에서 TradingAgents analyst들은 외부 소스를 직접 fan-out하지 않고, `context-service`의 KR/US bundle을 우선 소비한다.
- TradingAgents Web 실행 상세는 이제 각 run마다 `context-service` bundle의 `수신/부분수신/미수신` 상태를 함께 보여준다.
- `/markets`와 TradingAgents Web 보고서 브리지는 `api-gateway`를 통해 same-origin `/api/context/*`, `/api/trading-agents/*`로 연결된다.
- Web 설정은 Compose에 명시하고 자격증명은 `/run/secrets/tradingagents-web`의 allowlisted owner 파일에서 startup-load한다. Web/CLI는 `runtime_env.json`을 읽거나 쓰지 않으며 CLI 대화형 키는 프로세스 메모리 전용이다.
- Web runtime popover의 `체크포인트 비우기`와 `저장 보고서 초기화`는 이제 분리되어 있고, 후자는 `reports/by_date`와 canonical `reports/structured`를 함께 비워 실행 복원 기록과 저장 보고서를 초기화한다.
- 라이선스 기준은 Apache-2.0이며, 수정 배포 고지는 `apps/tradingagents/NOTICE`와 루트 `NOTICE`에 정리되어 있다.

## `open-trading-api`와 합칠 때 추천 순서

1. `docker-storage-and-env.md`에서 영속화 대상과 `.env` 전략을 먼저 확정한다.
2. `project-structure.md`에서 `advanced_market_data.py`, `korea_sources.py`, `web/runtime.py`의 역할을 확인한다.
3. `.env.example`과 `.env.enterprise.example`를 기준으로 통합 프로젝트의 환경변수 표준을 정한다.
4. 마지막으로 루트 `docker-compose.yml`, `apps/tradingagents/Dockerfile`, 런타임 저장 경로를 실제 배포 구조에 맞게 맞춘다.
