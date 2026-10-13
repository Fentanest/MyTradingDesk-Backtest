# Project Structure and Module Responsibilities

## 이 문서가 답하는 질문

- 이 프로젝트는 어떤 층으로 나뉘어 있는가
- 저장 경로를 바꾸려면 어디를 보면 되는가
- `open-trading-api` 연동은 어느 모듈이 맡고 있는가
- 한국장 커뮤니티와 공시 수집은 어디에 모여 있는가

## 먼저 찾는 법

작업 성격별로 시작 파일을 바로 잡으면 훨씬 빠르다.

| 하고 싶은 일 | 먼저 볼 파일 |
| --- | --- |
| 저장 경로/복구 동작 수정 | `tradingagents/default_config.py`, `tradingagents/web/runtime.py`, `cli/reporting.py` |
| Web 자격증명 파일 경계 수정 | `tradingagents/secret_files.py`, `../../docker-compose.yml` |
| `open-trading-api` 연동 수정 | `tradingagents/dataflows/advanced_market_data.py` |
| 가격/기술지표 candle-store 계약 수정 | `tradingagents/dataflows/candle_store.py`, `stockstats_utils.py`, `interface.py` |
| 한국장 커뮤니티/공시/정책 소스 수정 | `tradingagents/dataflows/korea_sources.py`, `opendart.py`, `krx_openapi.py` |
| 보고서 파일명/산출물 구조 수정 | `tradingagents/report_artifacts.py`, `tradingagents/reporting.py`, `cli/main.py`, `tradingagents/web/docx_export.py` |
| 토론 포맷이나 에이전트 보고서 연결 수정 | `tradingagents/agents/`, `tradingagents/agents/utils/agent_utils.py` |
| LLM provider 추가/수정 | `tradingagents/llm_clients/openai_client.py`(`OPENAI_COMPATIBLE_PROVIDERS`), `api_key_env.py`, `model_catalog.py`, `factory.py` |
| 심볼 표기/벤더 오류 처리 수정 | `tradingagents/dataflows/symbol_utils.py`, `tradingagents/dataflows/errors.py` |
| 프롬프트/소스 변경 시 같이 갱신할 문서 찾기 | `tradingagents/doc_sync_registry.py`, `tradingagents/doc_sync_markdown.py`, `../../docs/tradingagents/doc-sync-matrix.md`, `../../docs/tradingagents/doc-sync-by-document.md`, `../../docs/tradingagents/README.md` |
| 환경변수 추가 | `tradingagents/__init__.py`, `tradingagents/default_config.py`, `.env.example` |

## 상위 구조

| 경로 | 역할 | 메모 |
| --- | --- | --- |
| `tradingagents/` | 핵심 애플리케이션 패키지 | 그래프, 에이전트, 데이터소스, 웹 런타임 |
| `cli/` | Typer 기반 CLI | 인터랙티브 실행, 콘솔 UI, CLI 저장 |
| `tests/` | 단위 테스트와 회귀 테스트 | 최근 한국장 데이터소스 테스트 포함 |
| `../../docs/tradingagents/` | 운영/설계/프롬프트 문서 | 통합 루트로 옮긴 TradingAgents 문서 모음 |
| `assets/` | 문서용 자산 | 런타임 핵심 로직과 분리 |
| `../../docker-compose.yml` | 통합 컨테이너 실행 정의 | TradingAgents와 open-trading-api 전체 스택 |
| `Dockerfile` | `tradingagents-web` 이미지 정의 | 기본 CMD는 `tradingagents-web` |
| `pyproject.toml` | 패키지 메타와 의존성 | 현재 버전 `0.3.1+kr`. 업스트림 0.3.1 기반 국장 포크라는 뜻 |
| `../../data/tradingagents/` | 로컬 영속 데이터 | 코드가 아니라 런타임 산출물 |

## 요청에서 보고서 저장까지의 흐름

1. Web 또는 CLI가 사용자 입력을 받는다.
2. `tradingagents/__init__.py`가 로컬 설정 파일 뒤 Web owner secret-file을 startup-load한다.
3. `tradingagents/default_config.py`가 `TRADINGAGENTS_*` 오버라이드를 적용한다.
4. `TradingAgentsGraph`가 LLM client, dataflow 설정, memory log, checkpoint를 준비하고, `resolve_instrument_context()`로 종목 신원을 실행당 1회 해석해 `state["instrument_context"]`에 싣는다.
5. Analyst 팀이 시장, 센티먼트, 뉴스, 재무 보고서를 만든다.
6. Bull/Bear Researcher가 토론하고 Research Manager가 투자 시각을 정리한다.
7. Trader가 실행 계획을 만들고 Risk 팀이 리스크 토론을 진행한다.
8. Portfolio Manager가 최종 결정을 만든다.
9. Web 또는 CLI 저장 계층이 markdown, docx, manifest, 상태 파일, 로그를 디스크에 쓴다.
10. memory log와 checkpoint 정리가 끝나면 실행이 종료된다.

## 설정과 런타임 진입점

### `tradingagents/__init__.py`

- 패키지 import 시 `.env`, `.env.enterprise`를 현재 작업 디렉터리 기준으로 로드한다.
- 이어서 `secret_files.py`의 owner allowlist를 읽는다(마운트가 설정된 경우).
- 어떤 엔트리포인트로 실행하든 같은 env 해석 규칙을 쓰게 만드는 파일이다.

### `tradingagents/secret_files.py`와 `runtime_state.py`

- `secret_files.py`가 Web owner 전용 allowlisted 0600 regular file을 `O_NOFOLLOW`로 읽는다.
- `runtime_state.py`의 옛 API 이름은 호환 실패 표면만 남고 `runtime_env.json`을 읽거나 쓰지 않는다.
- Web 실행 DTO에는 credential 필드가 없으며 CLI 입력은 현재 프로세스 메모리에만 남는다.

### `tradingagents/default_config.py`

- 전역 기본 설정의 단일 출처다.
- `results_dir`, `data_cache_dir`, `memory_log_path` 기본값을 정의한다.
- `TRADINGAGENTS_*` 환경변수 오버라이드를 여기서 적용한다.
- 저장 경로나 기본 시장 프로필, debate round 같은 런타임 기본값을 바꾸려면 가장 먼저 보는 파일이다.

### `tradingagents/report_artifacts.py`

- 보고서 파일명 규칙을 통일한다.
- `YYYYMMDD_HHMMSS_<ticker>_<label>` 형태의 공통 이름을 만든다.
- Web과 CLI가 같은 산출물 규칙을 쓰게 해주는 접점이다.

### `tradingagents/reporting.py`

- `write_report_tree()` 하나로 섹션별 markdown(`1_analysts/`, `2_research/`, `3_trading/`, `4_risk/`, `5_portfolio/`)과 `complete_report.md`를 쓴다.
- `TradingAgentsGraph.save_reports()`가 이 함수를 호출하므로, headless/프로그램 실행도 보고서 트리를 남길 수 있다.
- 다만 CLI 최종 저장은 여전히 `cli/reporting.py`의 `save_report_to_disk()`를 쓴다. 이쪽은 이 포크의 `report_artifacts.py` 파일명 규칙과 `report_manifest.json` 생성을 함께 하기 때문이다. 두 경로의 섹션 구성은 같지만 파일명 규칙이 다르다는 점을 기억해두는 편이 좋다.

### `tradingagents/report_manifest.py`

- 보고서 메타데이터와 진입/청산용 변수 문자열을 `report_manifest.json`에 기록한다.
- 종목 별칭 정규화와 lookup 기준도 여기서 공유한다.

### `tradingagents/doc_sync_registry.py`

- 프롬프트 모듈과 데이터 소스 모듈이 어떤 운영 문서와 같이 움직여야 하는지 코드 옆 metadata로 선언한다.
- `PROMPT_DOC_SYNC_REGISTRY`, `DATA_SOURCE_DOC_SYNC_REGISTRY` 두 묶음으로 나뉜다.
- 문서 갱신 전에 "어느 md를 같이 열어야 하나"를 빠르게 확인하는 기준 파일이다.

### `tradingagents/doc_sync_markdown.py`

- `doc_sync_registry.py`를 사람이 읽기 쉬운 markdown 표로 투영하는 renderer다.
- `docs/tradingagents/doc-sync-matrix.md`는 이 모듈 출력과 같아야 한다.
- `docs/tradingagents/doc-sync-by-document.md`는 문서별 filtered export와 같아야 한다.
- forward matrix뿐 아니라 문서 기준 역인덱스도 같이 렌더링한다.
- registry를 바꾼 뒤 운영 문서 연결 상태를 한눈에 다시 확인할 때 쓰는 보조 레이어다.

### `tradingagents/source_progress.py`

- context-service `source_status`와 같은 7개 소스 그룹의 화면 이름·누락 영향을 정의한다.
- 수집 시작·소스별 완료/부분/실패·분석 시작 로그를 LLM 실행 전에 만든다.
- `/api/meta.source_catalog`와 TradingAgents 실행 화면이 이 목록을 소비한다.

## `tradingagents/agents/`

에이전트 프롬프트, 상태, 공통 tool 연결을 담당한다.

| 하위 경로 | 역할 |
| --- | --- |
| `analysts/` | Market, Sentiment, News, Fundamentals 분석가 |
| `researchers/` | Bull/Bear 투자 토론 |
| `managers/` | Research Manager, Portfolio Manager |
| `risk_mgmt/` | Aggressive, Conservative, Neutral 리스크 토론 |
| `trader/` | Trader 실행 계획 |
| `utils/` | 상태 스키마, tool wrapper, memory log, 공통 helper |

특히 `agents/utils/agent_utils.py`는 `dataflows/` 함수를 실제 에이전트 tool로 노출하는 허브다. 새 데이터를 붙일 때는 보통 `dataflows/`에 구현을 추가한 뒤 여기서 연결한다. 종목 신원 해석(`resolve_instrument_identity`, yfinance `.info` 조회를 `lru_cache`로 감싸고 실패 시 `{}`로 fail-open)과 프롬프트에 주입할 문자열을 만드는 `build_instrument_context()` / 상태에서 읽는 `get_instrument_context_from_state()`도 이 파일에 있다.

`agents/utils/`의 tool wrapper는 카테고리별로 파일이 나뉘어 있다.

| 파일 | 노출 tool |
| --- | --- |
| `core_stock_tools.py` | 가격/OHLCV, 공식 거래소 스냅샷, 실시간 호가, 수급/공매도 |
| `technical_indicators_tools.py` | `get_indicators` |
| `fundamental_data_tools.py` | 재무제표, 공시 본문, 회사개요, 증권사 리포트 |
| `news_data_tools.py` | 글로벌/개별 뉴스, 공시, 내부자 거래, 한국 언론·정책 피드 |
| `macro_data_tools.py` | `get_macro_indicators` (FRED 매크로 시계열) |
| `prediction_markets_tools.py` | `get_prediction_markets` (Polymarket 예측시장 확률) |
| `market_data_validation_tools.py` | `get_verified_market_snapshot` (수치 주장 검증용 결정론적 스냅샷) |

다만 이 포크의 애널리스트 4종은 live tool을 바인딩하지 않고 `context-service` 번들을 읽는 구조라, 뒤 3개 파일의 tool은 모듈로만 존재하고 프롬프트에는 노출되지 않는다. 실제 배선은 번들 주입 경로에서 별도로 붙인다.

최근 토론 이력에는 `Bear의 1차 보고서`, `Bull의 3차 반박` 같은 소제목이 붙도록 정리되어 있다. 보고서 가독성 변경은 대체로 `researchers/`와 `agent_utils.py`를 함께 본다.

## `tradingagents/graph/`

전체 실행 오케스트레이션 계층이다.

| 파일 | 역할 |
| --- | --- |
| `trading_graph.py` | 메인 orchestrator |
| `setup.py` | LangGraph 노드와 엣지 구성 |
| `propagation.py` | 초기 상태와 invoke 인자 구성 |
| `conditional_logic.py` | 반복/토론 계속 여부 판단 |
| `analyst_execution.py` | `AnalystNodeSpec`/`build_analyst_execution_plan()` analyst 실행 계획과 wall-time 추적 |
| `checkpointer.py` | ticker별 SQLite checkpoint 관리 |
| `reflection.py` | 사후 회고 생성 |
| `signal_processing.py` | 최종 보고서에서 buy/sell/hold 신호 추출 |

흐름 자체를 바꾸고 싶다면 보통 `setup.py`, `conditional_logic.py`, `agent_states.py`, 각 agent factory를 함께 봐야 한다.

### bundle-only 그래프

이 포크의 애널리스트 4종은 live tool을 바인딩하지 않고 `context-service` 번들을 읽는다. 그래서 그래프에 tool round(ToolNode, `tools_*` 노드, `should_continue_*` 라우터)가 없고, 애널리스트 노드는 곧바로 clear 노드로 연결된다.

- `AnalystNodeSpec`은 업스트림 호환을 위해 `tool_node`/`uses_tools` 필드를 들고 있지만 이 포크에서는 `uses_tools=False`로 고정이다.
- `GraphSetup.setup_graph()`는 `uses_tools`가 True인 spec을 만나면 `ValueError("tool-round analysts are not supported by the bundle-only graph: ...")`로 거부한다. 애널리스트에 live tool을 다시 붙이려면 여기 가드부터 봐야 한다.
- 과거의 `analyst_concurrency_limit` 설정은 실제로 아무 동작도 하지 않는 no-op 노브라 제거됐다. 애널리스트는 계획 순서대로 순차 실행된다.

### 체크포인트 키와 보고서 저장

- `TradingAgentsGraph._run_signature(asset_type)`가 `analysts=... | debate=... | risk=... | asset=...`을 만들어 `checkpointer.thread_id()`에 섞는다. 애널리스트 선택이나 토론/리스크 라운드 수가 바뀌면 이전 체크포인트를 재사용하지 않고 새로 시작한다.
- `TradingAgentsGraph.save_reports()`는 `tradingagents/reporting.py`의 `write_report_tree()`를 호출해 보고서 트리를 남긴다. `save_path`를 생략하면 `results_dir/reports/<ticker>_<timestamp>/` 아래에 쓴다.
- `resolve_instrument_context()`는 실행당 1회만 신원을 해석하고, CLI·`propagate()`·Web 런타임(`web/runtime_graph_run.py`) 세 경로 모두 그 결과를 초기 상태(`propagation.py`의 `instrument_context`)로 넣는다.

## `tradingagents/dataflows/`

외부 데이터 수집 계층이다. 다른 프로젝트와 합칠 때 가장 자주 손대는 곳이기도 하다.

### 핵심 분류

| 파일 | 역할 |
| --- | --- |
| `advanced_market_data.py` | `open-trading-api` 브리지, 호가/브로커 플로우 등 고급 시세 |
| `market_profile.py` | 티커 기준 US/KR 시장 판정과 라우팅 |
| `korea_sources.py` | 한국 뉴스, 커뮤니티, 정책, 리테일 소스 집합 |
| `krx_openapi.py` | KRX 공식 OpenAPI 래퍼 |
| `opendart.py` | OpenDART 공시/재무/주석/내부자 거래 |
| `sec_sources.py` | SEC EDGAR 기반 미국 공시 수집 |
| `google_news.py` | Google News RSS 기반 공개 뉴스 |
| `candle_store.py` | E1 심볼·epoch/TZ·headerless OHLCV·typed store-miss provider |
| `y_finance.py`, `yfinance_news.py` | yfinance 재무/내부자·뉴스(가격은 미사용) |
| `stockstats_utils.py` | candle-store OHLCV 정규화와 기술지표 계산 |
| `reddit.py`, `stocktwits.py` | 공개 소셜 데이터 |
| `fred.py` | FRED 미국 매크로 시계열(정책금리, 국채금리, 물가, 고용, 성장) |
| `polymarket.py` | Polymarket Gamma API 기반 예측시장 확률 |
| `symbol_utils.py` | 벤더 조회용 심볼 정규화 단일 소스 |
| `market_data_validator.py` | 수치 주장 검증용 결정론적 시세 스냅샷 |
| `errors.py` | 벤더 오류 분류 계층 |
| `config.py`, `interface.py`, `utils.py` | 공통 설정과 helper |

`interface.py`의 `route_to_vendor()`가 카테고리별 벤더 선택을 맡는다. 기본값은
`core_stock_apis`·`technical_indicators`가 `candle_store`, `fundamental_data`·
`news_data`가 `yfinance`다. `macro_data: "fred"`, `prediction_markets: "polymarket"`는
`OPTIONAL_CATEGORIES`로 분류된다. `TradingAgentsGraph._fetch_returns()`도 회고 수익률을
동일 provider에서 읽으므로, 분석과 사후 판정이 서로 다른 가격 이력을 보지 않는다.

### `advanced_market_data.py`

- `OPEN_TRADING_API_BASE_URL`과 `OPEN_TRADING_API_MODE`를 읽는다.
- 한국장 티커와 미국장 티커에 따라 `open-trading-api` REST/WS 경로를 만든다.
- `open-trading-api` 통합에서 가장 먼저 확인해야 하는 데이터소스 파일이다.

### `korea_sources.py`

한국장 전용 소스가 집중된 파일이라 구조를 따로 기억해두는 편이 좋다.

- 신형 네이버 종토방은 `stock.naver.com/api/community/discussion/posts`를 우선 사용한다.
- 신형 API가 실패하면 구형 `finance.naver.com` 게시판으로 fallback 한다.
- FMKorea는 보안 차단을 감지하면 차단 원인을 문자열로 남기고, DCInside `krstock` 검색으로 fallback 한다.
- DCInside 일반 주식 갤러리와 `krstock` 검색 fallback이 같이 들어 있다.
- TossInvest 커뮤니티는 export HTML 또는 env 주입 HTML을 읽을 수 있다.
- 한국 정책/거시 소스로 MOFE, MOTIE, BOK 관련 수집 로직이 함께 있다.

한국 리테일 센티먼트 쪽을 손볼 때는 거의 항상 `korea_sources.py`와 `sentiment_analyst.py`를 같이 보게 된다.

### `symbol_utils.py`

- `normalize_symbol()`은 별칭 표 -> 크립토 규칙 -> forex 규칙 -> 원본 순서로 첫 매치를 쓴다.
- `BTCUSD`/`BTC-USDT` -> `BTC-USD`, `XAUUSD`/`XAUUSD+` -> `GC=F`, `EURUSD` -> `EURUSD=X`, `SPX500` -> `^GSPC` 같은 변환이 여기 한 곳에 모여 있다.
- 순수 문자열 변환이라 네트워크 호출이 없고, 한국장 6자리 코드와 `.KS`/`.KQ` 접미 티커는 어떤 규칙에도 걸리지 않아 그대로 통과한다. 국장 티커 처리 때문에 손댈 일은 없는 파일이다.
- `crypto_base()`는 `stocktwits.py`가 크립토를 `<BASE>.X`로 조회할 때 같이 쓴다.

### `errors.py`

- `VendorError`를 최상위로 `NoMarketDataError`(사용 가능한 행 없음 또는 stale), `VendorRateLimitError`(일시적 쓰로틀), `VendorNotConfiguredError`(키/설정 없음) 세 갈래를 둔다.
- 라우팅 계층이 벤더 이름이 아니라 "동작"으로 반응하게 만드는 것이 목적이라, 새 벤더는 이 예외만 던지면 되고 새 `except` 절이 필요 없다.
- `y_finance.py`는 결과가 비면 빈 문자열 대신 `NoMarketDataError(ticker, canonical, detail)`을 던진다. `fred.py`의 `FredNotConfiguredError`, `alpha_vantage_common.py`도 이 계층을 쓴다.

### `market_data_validator.py`

- `build_verified_market_snapshot()`이 분석일 이하 최신 OHLCV 행, 공통 지표 세트(`close_10_ema`, `close_50_sma`, `close_200_sma`, `rsi`, `boll*`, `macd*`, `atr`), 최근 종가를 결정론적으로 계산한다.
- LLM이 개입하지 않는 검증 경로라 `load_ohlcv()`가 이미 걸러낸 look-ahead 행도 방어적으로 다시 잘라낸다.

## `tradingagents/llm_clients/`

LLM provider 추상화 계층이다.

| 파일 | 역할 |
| --- | --- |
| `factory.py` | provider 문자열에서 실제 client 생성(지연 import) |
| `api_key_env.py` | `PROVIDER_API_KEY_ENV` — provider별 API 키 env var 이름 단일 출처 |
| `model_catalog.py` | CLI/Web에 노출할 모델 목록 |
| `validators.py` | 모델명 검증 |
| `capabilities.py` | structured output, reasoning 등 모델별 capability metadata |
| `openai_client.py` | OpenAI-compatible provider 공통 구현 + `OPENAI_COMPATIBLE_PROVIDERS` 레지스트리 |
| `google_client.py` | Gemini client |
| `anthropic_client.py` | Claude client |
| `azure_client.py` | Azure OpenAI client |
| `bedrock_client.py` | AWS Bedrock client. `langchain-aws`를 지연 import하는 optional extra |

`factory.py`는 이제 provider별 `if` 사다리를 유지하지 않는다. 자체 API를 쓰는 native client(`anthropic`, `google`, `azure`, `bedrock`)만 먼저 분기하고, 나머지는 전부 `is_openai_compatible()` 한 줄로 `OpenAIClient`에 위임한다.

OpenAI-compatible 계열의 실제 정의는 `openai_client.py`의 `ProviderSpec` 레지스트리다. 한 provider가 한 행이고, base URL / base URL 오버라이드 env / 키 optional 여부 / placeholder 키 / base URL 필수 여부 / Responses API 사용 여부 / wire-format 하위 클래스만 다르다. 현재 등록된 provider는 `openai`, `xai`, `deepseek`, `qwen`, `qwen-cn`, `glm`, `glm-cn`, `minimax`, `minimax-cn`, `openrouter`, `mistral`, `kimi`(Moonshot), `groq`, `nvidia`(NIM), `ollama`, `openai_compatible`(사용자 지정 엔드포인트)다.

새 OpenAI-compatible provider를 추가하려면 `OPENAI_COMPATIBLE_PROVIDERS`에 행 하나, `PROVIDER_API_KEY_ENV`에 키 env 하나, `model_catalog.py`에 모델 목록(자유 입력이면 `_CUSTOM_ONLY`), 그리고 Web provider metadata와 `.env.example`를 갱신한다. 자체 API를 쓰는 provider일 때만 client 파일과 `factory.py` 분기를 추가한다.

## `tradingagents/web/`

FastAPI UI와 장기 실행 런타임 계층이다.

| 파일 | 역할 |
| --- | --- |
| `app.py` | FastAPI 엔드포인트 정의 |
| `runtime.py` | 실행 큐, run snapshot, 상태 복구, 보고서 저장, env persistence |
| `runtime_read_service.py`, `runtime_query_api.py` | run/queue snapshot 뒤 목록 요약과 선택 실행 상세를 분리하는 읽기 경계 |
| `runtime_serialization.py`, `runtime_state_service.py` | 목록용 상태·메타·진행도 DTO와 상세용 Markdown/HTML·산출물 직렬화 |
| `docx_export.py` | markdown -> docx 변환 |
| `templates/index.html` | 웹 템플릿 |
| `static/app.js`, `static/styles.css` | 프론트엔드 동작과 스타일 |

`runtime.py`는 단순한 API 레이어가 아니다. 아래 책임을 모두 맡고 있다.

- `run_state.json` 저장
- `final_state_summary.json` 저장
- 서버 재시작 시 기존 실행 복원
- `saved_report/`와 live docx 생성
- Web 입력 기반 runtime state 저장

따라서 Web 저장 구조나 복구 정책을 바꾸고 싶다면 거의 항상 `runtime.py`를 봐야 한다.
`GET /api/runs`는 보고서 원문·HTML·섹션을 포함하지 않는 요약 목록이고,
`GET /api/runs/{run_id}`만 선택 실행의 전체 로그와 보고서를 직렬화한다. React 실행 보드도
목록을 15초 폴링하되 상세는 사용자가 선택한 한 건과 그 상태 전이에만 다시 요청한다.

## `cli/`

CLI는 Web과 별개로 보고서를 저장하지만, 최종 산출물 규칙은 공유한다.

| 파일 | 역할 |
| --- | --- |
| `main.py` | Typer CLI, 실행 흐름, 콘솔 출력 |
| `reporting.py` | 최종 저장, manifest, docx 연결 |
| `streaming.py` | chunk 분류와 상태 반영 |
| `utils.py` | provider 선택, API 키 입력 보조 |
| `models.py` | CLI 입력 enum/model |
| `stats_handler.py` | LLM/tool 사용량 추적 |
| `config.py` | 보조 설정 |
| `announcements.py` | 공지 fetch 보조 |

`cli/reporting.py`의 `save_report_to_disk()`는 최종 markdown 산출물 구조를 만드는 핵심 함수다. 다만 CLI의 실행 중간 로그는 `results_dir/<ticker>/<analysis_date>/` 아래에 남고, 최종 저장은 사용자가 입력한 별도 경로를 쓸 수 있다는 점을 같이 기억하는 편이 좋다. 파일명 규칙과 manifest 규칙은 `report_artifacts.py`, `report_manifest.py`를 공유하므로, 저장 구조 변경 시 함께 보는 편이 안전하다.

## `tests/`

테스트는 단순 provider 검증만 있는 것이 아니다. 최근에는 한국장 데이터소스 회귀도 들어가 있다.

예를 들면 다음 테스트가 중요하다.

- `tests/test_korea_sources.py`
  - FMKorea 차단 시 DCInside fallback
  - 신형 네이버 종토방 API 사용
  - 네이버 API 실패 시 구형 게시판 fallback
- `tests/test_research_debate_formatting.py`
  - Bull/Bear 토론 소제목 포맷 검증

통합 과정에서 한국장 수집 로직을 건드린다면 이 테스트 파일들을 먼저 보는 것이 좋다.

## 저장 구조와 직접 연결되는 파일

### 보고서 저장

- CLI 최종 저장: `cli/main.py`, `cli/reporting.py`
- Web 최종 저장: `tradingagents/web/runtime.py`
- 프로그램/headless 저장: `tradingagents/reporting.py` (`TradingAgentsGraph.save_reports()`)
- 파일명 규칙: `tradingagents/report_artifacts.py`
- DOCX 번들: `tradingagents/web/docx_export.py`

### 실행 상태 복구

- Web run snapshot: `tradingagents/web/runtime.py`
- 체크포인트 DB: `tradingagents/graph/checkpointer.py`
- memory log: `tradingagents/agents/utils/memory.py`

### 시장별 라우팅

- 시장 판정: `tradingagents/dataflows/market_profile.py`
- 한국 고급 시세: `tradingagents/dataflows/advanced_market_data.py`
- 한국 커뮤니티/정책/뉴스: `tradingagents/dataflows/korea_sources.py`
- 한국 공시: `tradingagents/dataflows/opendart.py`
- 미국 공시: `tradingagents/dataflows/sec_sources.py`

## 다른 프로젝트와 합칠 때 자주 수정하는 지점

### 새 데이터 소스 추가

1. `tradingagents/dataflows/`에 실제 수집 함수 추가. 데이터가 없거나 키가 없으면 `dataflows/errors.py`의 예외를 던진다
2. `tradingagents/dataflows/interface.py`의 `VENDOR_METHODS`에 등록하고, 새 카테고리라면 `default_config.py`의 `data_vendors`에도 기본 벤더를 넣는다
3. `tradingagents/agents/utils/agent_utils.py` 또는 관련 tool 파일에 wrapper 추가
4. 필요한 analyst 또는 graph 흐름에 연결. 애널리스트 4종은 live tool을 바인딩하지 않으므로 보통 context 번들 쪽으로 붙인다
5. `.env.example`와 운영 문서를 갱신

### 새 환경변수 추가

1. `tradingagents/default_config.py`
2. `tradingagents/__init__.py`
3. 관련 dataflow 또는 client
4. `tradingagents/web/runtime.py` 또는 `web/app.py`
5. `.env.example`

### 새 보고서 산출물 추가

1. `cli/main.py`
2. `tradingagents/web/runtime.py`
3. `tradingagents/report_artifacts.py`
4. 필요 시 `tradingagents/web/docx_export.py`

## 커밋 대상과 비대상

### 커밋 대상

- `tradingagents/`
- `cli/`
- `tests/`
- `../../docs/tradingagents/`
- `assets/`
- `Dockerfile`
- `../../docker-compose.yml`
- `pyproject.toml`
- `.env.example`
- `.env.enterprise.example`

### 커밋 비권장

- `.env`
- `.env.enterprise`
- `../../data/tradingagents/home/`
- `../../data/tradingagents/toss-exports/`
- 로컬 HTML/JS export
- 개인 보고서 md/docx 산출물

운영 데이터와 코드가 섞이기 시작하면 merge 충돌보다 더 큰 문제가 생긴다. 이 프로젝트에서는 루트 `data/tradingagents/`와 각종 export 파일을 코드와 분리하는 것이 가장 중요한 위생 규칙이다.
