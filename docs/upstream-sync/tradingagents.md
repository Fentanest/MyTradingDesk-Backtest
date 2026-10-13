# TradingAgents — Upstream Sync 원장

- **Upstream**: https://github.com/TauricResearch/TradingAgents.git
- **로컬 원본 클론**: `/home/better0101/projects/mytradingdesk-refer/TradingAgents`
- **우리 포크 위치**: `apps/tradingagents` (mytradingdesk 저장소에 vendoring, 자체 git 히스토리 없음)
- **포크 성격**: upstream + 국장 데이터소스(KRX/OpenDART/Naver/Toss/BOK ECOS) + Web 런타임 + Docker 스택 튜닝

---

## Sync #3 — v0.4.0 → v0.5.0 (상태: 병합·포크 테스트 완료, 2026-09-23, Claude 예외 실행)

- 범위: `v0.4.0`(`2448d0a`) → `v0.5.0`(`2d17df8`), 비병합 커밋 72개(병합·릴리스 메타 포함 74). 도구 `scripts/upstream-merge-scaffold.sh`(3-way, 포크 삭제 26 기대치 일치). 충돌 41(UU 29·DU 11·UD 1), 자동 병합 39, upstream 신규 16.
- **사용자 절대 조건: 포크 커스텀을 없애지 않는다.** 국장(DART·KRX·ECOS·Toss·네이버·씽크풀) 소스와 도구, KST 시계(`market_today_iso`), bundle-only 분석가·context-service 번들, `/agents` 마운트, 한국어 출력, 가격·단위 가드(KRW), 워치봇 `run_id` 실현손익, 캔들스토어 OHLCV, 포크 분할 테스트는 모두 유지했다.

### upstream 판정 요약

| 구분 | 내용 |
|---|---|
| 수용 | 매매일 검증(미래 날짜 거절 — 포크는 KST 시계로 판정), 벤치마크 심볼 정규화, 보유일 거래일 환산, 반성 실패가 다음 실행을 막지 않음, `create_run_state`·`settle_pending`·`record_decision` 분리, 포트폴리오 입력(#1304), 체크포인트 서명의 포트폴리오, JSON 로그 `ensure_ascii=False`, 도구 날짜의 trade_date 결속(d04693a), SEC EDGAR 재무·백테스트 모듈·CLI 백테스트/선택값 기억, 식별 정보 "오늘 기준" 안내, `REVIEW` 기본값(#1170 — 포크 내 소비자는 기억 로그 태그뿐), 빠진 보고서 표기(#1176, 포크 레이블 유지), 표시 메시지의 "0"/"[]" 소실 수정, CLI 재개 알림, CLI 결정 기록 순서(기록→체크포인트 정리), 미사용 의존성 6개 제거(포크 import 0 확인), `SEC_EDGAR_USER_AGENT`. |
| 조정수용 | 요청 오류의 키 제거(#1324): Alpha Vantage 는 포크 전송 모듈을 유지한 채 같은 방식(같은 예외 클래스, 키 `***`, 체인 없음) 적용. FRED 는 포크 `FredRequestError` 를 유지하되 `except` 밖에서 던져 `__context__` 까지 비움. 포트폴리오 블록은 **입력이 있을 때만** 프롬프트에 넣음(`supplied_portfolio_context`) — upstream 의 "not provided" 안내는 기존 데스크·워치봇 실행 프롬프트를 모두 바꾸므로 배제. CLI 는 포크 구조를 유지하고 `create_run_state(context_bundle=…)` 로 같은 경로에 합침(빈 번들 차단 유지). |
| 기각 | `29e331a`(심볼당 OHLCV 캐시 파일 — 포크는 캔들스토어라 해당 없음, Sync #2 `d78c698` 기각과 같은 축), `ef383df` 의 "미확정 마지막 봉을 경고 후 이전 확정 봉으로 대체"(포크는 fail-closed 유지), 분석가·연구 매니저·트레이더·스키마의 upstream 프롬프트 문구·출력 형식(포크의 bundle-only·8항목·가격 가드 문구가 상위), `cli/utils` 의 API 키 `.env` 저장(포크는 메모리 전용), 도구 기반 분석가 문구, **`sec_edgar` 벤더(`dataflows/sec_edgar.py`·테스트·`interface.py` 배선·`SEC_EDGAR_USER_AGENT`) — 포크는 SEC 직접 송신을 context-service 어댑터 하나로 제한한다(`tests/architecture/context_service_contracts.py::test_sec_direct_transport_inventory_is_context_adapter_only`, 통합 전체 검사에서 검출).** |
| 삭제 유지 | 포크가 분할한 upstream 테스트 7·README·CHANGELOG·CI·`alpha_vantage_indicator`. upstream 이 지운 미사용 스크립트 2개 반영. |

### 테스트 조정(요지)

upstream 신규 테스트 중 포크가 지운 모듈을 대상으로 한 3건은 사유를 남기고 제외했다. 가짜 객체는 포크 시그니처(`market_profile`, `context_bundle`)를 받게, 네트워크(context-service·StockTwits)는 스텁으로, 컨테이너의 `TRADINGAGENTS_*`·`DEFAULT_CONFIG` 오버라이드는 해당 모듈에서만 비우게 했다. 프롬프트 형식 테스트는 포크 계약("exactly one …", 금지형 언급)을 검증하도록 좁혔다. 포크 테스트의 Hold 기본값 기대 2건은 `REVIEW` 로 갱신했다.

### 검증

- TradingAgents 전체(`tests/test_doc_sync_*` 제외, 컨테이너 `tradingagents-web`): **KST·UTC·America/New_York·Pacific/Kiritimati 각 1442 passed, 2 skipped, 0 failed**.
- Ruff 경고 기준선: actual 0 / allowed 0. 정적 F821·F401·F811·F841: main 대비 신규 0.

### 후속

- Astra 사후 검수(예외 실행, 검수 미발주). 
- CLI 의 upstream 화면 개편(실행 결과 표시 #649/#784 일부)은 포크 CLI 구조와 맞지 않아 보류.

---

## Sync #2 — v0.3.1 → v0.4.0 (상태: 병합·게이트 완료 `2a1070df`·`4d320e68`, 2026-08-31~09-01)

- **버전 범위**: `v0.3.1^{commit}` (`01477f9afb7a47b849ed4c9259d3a9a4738d9fda`) → `v0.4.0^{commit}` (`2448d0a12576f9b2ddcd5980a0630833423d1e1b`)
- **계획 정본**: `docs/jobs/todo/refactoring-master-plan-20260830.md` Track 5 / Phase 2
- **병합 메커니즘**: `scripts/upstream-merge-scaffold.sh --from v0.3.1 --to v0.4.0` 동기화형 3-way. base 158파일, 포크 765파일, 포크 델타 +630/M43/D23, upstream 신규 10, 충돌 21(UU 14·DU 7). 포크 삭제 23건은 기대 목록과 일치했다.

### upstream 커밋 판정 (v0.3.1..v0.4.0, 22개)

| SHA | 판정 | 병합 근거 |
| --- | --- | --- |
| `40774ca` | 수용 | Yahoo 뉴스 UTC epoch·end-exclusive 창을 공용 `date_window.py`로 반영하고 KR Google 뉴스 경로 유지 |
| `d78c698` | **기각** | 포크의 동일 목적 5분 로컬 리프레시와 Sync #1 TZ 쓰로틀 픽스가 정본. 상류 15분 구현 수용 시 회귀하므로 거부 |
| `3f6c082` | 수용 | Windows CLI no-console 처리 |
| `030b434` | 수용 | schema-only structured agent에 `NO_EXTERNAL_TOOLS`를 넣되 포크의 더 강한 프롬프트 계약 유지 |
| `7bbe33a`, `a33fd4c` | 기각 | 포크에서 삭제 유지 중인 vendored README 전용 변경 |
| `8b7ece8` | 수용 | FRED point-in-time vintage |
| `9b98f09` | 수용 | TradingAgents 자체 Reddit/StockTwits/Yahoo social window trim. EXT-REDDIT-1 소유의 context-service `us_reddit.py`와 게이트 계약은 미수정 |
| `539eae8` | 수용·보정 | debate opener. 빈 원문 응답 판정을 렌더링 마커보다 먼저 수행해 포크 가드와 충돌 해소 |
| `0ef56e6` | 수용 | LLM output cap 및 provider 전달 |
| `43fc275` | 수용 | 애매 신호 기본값 `REVIEW` |
| `51a245d`, `b43bc31` | 수용 | CLI checkpoint 재개·중복/누수 방지. 포크 context bundle과 직접 streaming 수명주기에 맞게 이식 |
| `8db41f6`, `30d42ab` | **수용** | memory `as_of`·resolved date와 전체 보유기간 수익률로 백테스트 미래참조 차단, 포크 `run_id` 태그 보존 |
| `a2f51da` | 수용 | upstream dead code 제거 |
| `63be7fe` | 수용 | 최신 OHLCV bar 유효성 가드 |
| `45c1744` | 수용 | DeepSeek/OpenRouter 지원 |
| `e93c5c5` | 수용 | trader technical report 활용을 포크의 더 강한 계약에 이식 |
| `ecbe3e3` | 수용 | GPT-5.6/GLM 5.3 모델 카탈로그, 포크 기본 모델을 `gpt-5.6`/`gpt-5.6-luna`로 동기화 |
| `c95f83d`, `2448d0a` | 릴리즈 메타 수용 | 버전 `0.4.0+kr`; merge/release 메타는 별도 코드 없음 |

### 충돌 해소와 로컬 불변

- UU 14건은 bundle-only graph, context bundle, KR market profile/국장 데이터소스(DART·KRX·ECOS·Toss), 한국어 출력, 가격·단위 가드, watch-bot `run_id` memory를 우선해 수동 병합했다.
- DU 7건의 vendored README/CHANGELOG와 포크가 분할한 테스트는 삭제 유지했다. upstream에서 삭제한 `assets/wechat.png`는 반영했다.
- same-day OHLCV는 `ZoneInfo("Asia/Seoul")`·`_kst_today()`와 절대 epoch age를 명시해 환경 TZ에 의존하지 않도록 보강했다.
- `/agents` 마운트 계약은 변경하지 않았다. EXT-REDDIT-1과 겹치는 context-service `service/providers/adapters/us_reddit.py` 및 `tests/architecture/external_session_gate_contracts.py`는 diff 0건이다.

### 검증

- `cd apps/tradingagents && pytest -q`: **1175 passed, 1 skipped, 115 subtests passed** (13.98s, 경고 31). skip은 선택 의존성 `langchain_aws` 미설치 가드다.
- `bash scripts/tz-matrix-test.sh all --strict`: **10개 스위트 × 4개 TZ + UTC 대조군 전부 통과**, exit 0. 첫 실행에서 upstream 날짜 테스트 두 건이 process-local clock/실행일을 읽는 결함과 Go 기본 build cache의 샌드박스 쓰기 실패를 탐지해, 제품 KST 계약을 바꾸지 않고 테스트 clock 고정과 `/tmp` 전용 Go cache로 보정했다.
- `git diff --check -- apps/tradingagents`: 통과.

### 결과 포크 커밋

- `2a1070dfc65d806a6224fb0ad9f4e563608dbdab` — `리팩터: TradingAgents v0.4.0 동기화`
- `4d320e68` — `테스트: 병합 시간대 게이트 안정화`

---

## Sync #1 — v0.2.5 → v0.3.1  (상태: 병합·커밋 완료 `322bacdf`, 착수/완료 2026-07-27)

- **버전 범위**: `v0.2.5` (`65537596d48523584083b19fa308a905d3480232`) → `v0.3.1` (`5a3d1b51d339202d03c4b57c1a1012f69376495f`)
- **계획 원문**: 오프라인 `jobs-archive-20260828-completed-jobs.tar.gz::docs/jobs/done/tradingagents-0.3.1-merge-plan-20260727.md`
- **살아 있는 후속**: `docs/backlog.md`의 "TradingAgents 0.3.1 후속"
- **병합 메커니즘**: 임시 git 저장소에 base=v0.2.5, ours=국장포크(overlay), theirs=v0.3.1 넣고 3-way merge → 병합 트리를 `apps/tradingagents`로 복사.

### 확정 결정 (2026-07-27 사용자 협의)
1. yfinance `>=1.4.1` 상향 (미장 경로만 영향, P4 미장 회귀 스모크)
2. FRED + Polymarket 국장에도 활성화 + **KR 매크로 연결 기능(P5, 후속)**: 미국 매크로(FRED)+KOSPI/KOSDAQ(KRX)+USDKRW/금리(BOK ECOS) 정렬 + 상관·민감도 계산 → news_analyst 새 도구 + 파급추론 프롬프트
3. LLM 프로바이더 레지스트리 전면 채택 (Claude Sonnet 5·Fable 5 카탈로그 포함)
4. ruff/CI 린트 이번엔 생략
5. 버전 `0.3.1+kr`

### 파일 분류
- **겹침(수동 3-way 병합) 36개**: analysts 4·researchers 2·risk 3·managers 2·trader·schemas·agent_states·agent_utils·core_stock_tools·fundamental/news_data_tools · dataflows(reddit,stockstats_utils,stocktwits,y_finance,yfinance_news) · default_config · graph(conditional_logic,propagation,setup,trading_graph) · llm_clients(anthropic_client,capabilities,openai_client,TODO.md삭제) · cli(main,models,utils) · __init__.py
- **업스트림 전용(클린 적용) ~37개**: alpha_vantage_*, config, interface, utils, memory, rating, structured, technical_indicators_tools, checkpointer, api_key_env, azure/base/factory/google/model_catalog/validators, cli(announcements,stats_handler) + 신규(errors, fred, polymarket, symbol_utils, market_data_validator, reporting, bedrock_client, macro/prediction/validation tools)
- **로컬 전용(유지)**: korea_sources*, web/*, opendart, krx_openapi, sec_sources, advanced_market_data, market_profile, google_news, tickers, doc_sync_*, watch_bot_bridge, run_constants, runtime_state, report_manifest/artifacts, message_utils, context_service
- **add/add 충돌 1개**: `graph/analyst_execution.py` (로컬 140줄 / 업스트림 135줄, 독립 추가)

### upstream 커밋 목록 (v0.2.5..v0.3.1)
```
01477f9 chore: release v0.3.1
0f70af2 feat(llm): add Claude Sonnet 5 and Fable 5 to the catalog
43bd32b feat(llm): support Bedrock API-key auth via AWS_BEARER_TOKEN_BEDROCK
a102afa fix(dataflows): map crypto to StockTwits/Reddit sentiment symbols
daf1da9 fix(graph): key checkpoints on graph shape and expose the LLM retry budget
b47a828 fix(graph): give the shared debate/risk routers a complete path_map
622f99d fix(analysts): align the news prompt with the get_news tool signature
3570f2e fix(dataflows): apply the Alpha Vantage fundamentals look-ahead filter
85946c2 chore: release v0.3.0
cbd17ac docs: drop retired model IDs from the reproducibility note and smoke script
8ab24f3 test: make the API-key fixture robust to empty-string env vars
2b2d685 fix(prompts): put the current date at the top of analyst prompts
a0120e1 feat(reporting): share the report-tree writer between the CLI and the API
0b61eff chore(deps): remove the unused uv.lock
ec3974b chore(config): remove the no-op analyst_concurrency_limit knob
0405168 fix(schema): coerce null-ish strings in optional float fields
709fe2b fix(graph): dedupe the trailing message in the debug stream
517eeaf fix(structured): harden structured output for local servers and thinking models
9ad98c5 fix(data): normalize ticker on the news path
ee1ece3 fix(dataflows): degrade gracefully when an optional vendor fails
7bb16c5 chore(models): retire deprecated models, simplify thinking config
a420ad0 fix(cli): honor env precedence for LLM and run config
c15200d fix(cli): label OpenRouter prompts and shortlist mainstream models
7aef10a fix(sentiment): guide an informative, high-signal narrative
03600f3 chore(models): refresh the model catalog to current provider lineups
6b6177e ci: lint the full repository
e3bc872 chore(lint): make the repository ruff-clean under the strict select
cbc5f67 test(i18n): guard that every report agent applies the output language
3cddf1e fix(llm): use the OpenAI Responses API only for native endpoints
308757c fix(data): catch http.client transport errors in StockTwits
eeb84aa fix(reddit): go RSS-first with 429 backoff and robust transport errors
9fd54f8 fix(data): reject stale yfinance OHLCV instead of reporting wrong prices
7df18fc refactor(data): unify vendor errors under a VendorError hierarchy
db05903 feat(data): add Polymarket prediction markets as a keyless vendor
ddfb840 feat(data): add FRED macro indicators as an optional vendor
895ed13 feat(llm): add Amazon Bedrock as a first-class provider
295e84c feat(llm): add NVIDIA NIM, Kimi, Groq, and Mistral providers
20d3b07 feat(llm): unify OpenAI-compatible providers behind a registry + generic endpoint
4e7821d fix(graph): register get_verified_market_snapshot in the market ToolNode
0c1231a fix(data): keep future/undated news out of historical windows
e4be7cc fix(data): add Alpha Vantage request timeout and stop mislabeling bad keys
a597063 fix(cli): correct invalid escape sequence in confirm_ollama_endpoint docstring
dab0768 fix(data): include the requested end date in yfinance fetches
6560883 fix(data): respect the configured vendor chain and log vendor failures
76add90 fix(cli): unify ticker handling with the data-path symbol normalizer
7c8fe2f fix(data): normalize symbols on the identity and reflection paths
2a58c22 ci: add test/lint/smoke workflow, declare python-dotenv, recommend Python 3.12
04f434e chore: README housekeeping and remove stale TODO
2e67782 feat(cli): skip interactive LLM selection when configured via environment (#873)
1ff3f07 fix: support commodity/forex/crypto tickers and never invent prices (#781)
2f85be6 chore(llm): add latest models and default to GPT-5.5
c93b92c feat(markets): add China A-share benchmarks and document non-US tickers
d6762d6 chore: gitignore .env.enterprise and reports/
8694bd0 fix(llm): send MiniMax reasoning_split via extra_body so the openai SDK accepts it (#826)
2c9f1bf fix(cli): consolidate duplicate get_ticker and only announce non-stock asset type
8a22594 feat(config): expose sampling temperature and document reproducibility
47cbb32 feat(market): verified market-data snapshot to ground numeric claims
e80636f feat(sentiment): structured output for the Sentiment Analyst
a66aa8f fix(deps): require yfinance >=1.4.1 and tolerate non-Date index column
3543e53 fix(dataflows): fall back to Reddit RSS search when JSON 403s
d7b40a2 fix(graph): resolve instrument identity to stop wrong-company hallucination
61522e1 fix(llm): skip Anthropic effort kwarg on non-supporting models (#831)
e848b5e fix(llm): gate MiniMax reasoning_split by model capability (#826)
3e5e99b fix(graph): integrate #487 + #567 — sentiment label, route, propagate asset_type
a2e7ac1 Merge #567 — analysis-only crypto asset mode
b16fe53 Merge #487 — analyst execution planning and timing hooks
e7ec980 feat: add analysis-only crypto asset mode
f4519bc use execution plan metadata for first analyst
2d2c9e6 add analyst execution planning and timing hooks
```

### 작업 로그
- 2026-07-27 착수. 조사·계획·결정 확정. 추적 원장 생성.
- **P0 완료**: scratchpad에 임시 git 3-way 스캐폴드 구축. base(v0.2.5) 공통조상 검증 OK. (`ours` overlay 597파일=국장 전용 추가분 포함)
- **P1 완료**: `git merge` 실행. **충돌 31개** = 내용충돌 29 + add/add 1(`graph/analyst_execution.py`) + modify/delete 1(`llm_clients/TODO.md`, theirs 삭제→삭제 예정). 겹침 36개 중 8개 자동병합(cli/models, __init__, risk 3, news_data_tools, yfinance_news, capabilities). 업스트림 전용 신규 파일(fred/polymarket/bedrock/symbol_utils/errors/reporting/macro_data_tools 등) 클린 적용 확인.
  - 충돌 내용파일: analysts 4·managers 2·researchers 2·schemas·trader·agent_states·agent_utils·core_stock_tools·fundamental_data_tools · dataflows(reddit,stockstats_utils,stocktwits,y_finance) · default_config · graph(conditional_logic,propagation,setup,trading_graph) · llm_clients(anthropic_client,openai_client) · cli(main,utils) · pyproject.toml · .env.example
- **P2 진행중** (충돌 해소):
  - 완료: analyst_execution(theirs 채택), TODO.md(삭제), agent_states(양측 필드 유지: market_profile+instrument_context), core_stock_tools(import 양측), bull/bear_researcher(import 양측+instrument_context+로컬 인용라인 유지), research/portfolio_manager·trader(ours 유지 — 로컬 price-unit guardrail 보존), analysts 4종(ours 유지)
  - **핵심 아키텍처 결정**: 로컬 4개 애널리스트는 **context-bundle 설계**(context-service 배치 프리페치, live tool 미바인딩 — rule 7). 업스트림의 live-tool 재도입(get_verified_market_snapshot, tools 리스트)은 이 설계와 상충 → **4종 모두 ours 유지**. 업스트림 변경은 전부 live-tool 지향이라 손실 없음.
  - **FRED/Polymarket 배선 변경**: news_analyst가 live tool을 안 쓰므로 FRED/Polymarket을 live tool로 붙이지 않음. 대신 **context-service가 FRED+Polymarket(+KR 매크로 연결)을 news 번들에 주입** → news_analyst가 번들에서 읽음. 이게 P5(§9) 데이터 그라운딩과 동일 경로이자 rule 7 부합. 모듈(fred.py/polymarket.py/macro_data_tools.py)은 이번에 클린 적용됨(미배선 상태로 존재).
  - 남은 충돌 18: schemas, agent_utils, fundamental_data_tools, dataflows(reddit,stockstats_utils,stocktwits,y_finance), default_config, graph(conditional_logic,propagation,setup,trading_graph), llm_clients(anthropic_client,openai_client), cli(main,utils), pyproject, .env.example
- **P2 완료**: 충돌 **31개 전부 해소**. 클러스터별 판정:
  - **analysts 4종 = ours 유지 + 중립 개선 흡수**. 업스트림의 live-tool 재도입(tools 리스트/`get_verified_market_snapshot`)은 번들 설계와 상충해 거부. 대신 도구와 무관한 개선만 흡수: ① 날짜 문장을 하단 `"For your reference, the current date is …"` → 상단 `"Today's date is {current_date}; treat it as 'now' for all analysis and tool-call date ranges."` ② **Sentiment Analyst structured output 전환**(`SentimentReport` + `render_sentiment_report`, 실패 시 free-text 폴백 — Trader/Research Manager 와 동일한 `bind_structured`/`invoke_structured_or_freetext` 패턴) ③ 프롬프트 `{instrument_context}` 슬롯.
  - **graph = 번들 전용 유지 + 업스트림 버그픽스 흡수**. 미채택: ToolNode/`tools_*` 노드/`should_continue_*` 라우터/`_create_tool_nodes`. 대신 `GraphSetup` 이 `spec.uses_tools` 가 True 인 spec 을 만나면 `ValueError("tool-round analysts are not supported by the bundle-only graph: …")` 로 거부해 **재유입을 구조적으로 막는 가드**를 남겼다. 흡수: `_run_signature`(`analysts|debate|risk|asset`) 로 체크포인트 `thread_id` 키잉(#1089), debate/risk 라우터 `path_map` 완비(#1088), `TradingAgentsGraph.save_reports()`, 디버그 스트림 말미 중복 제거.
  - **llm_clients = 레지스트리 전면 채택(theirs)**. `openai_client.OPENAI_COMPATIBLE_PROVIDERS`(mistral / kimi=Moonshot / groq / nvidia=NIM / 범용 `openai_compatible`) + 신규 `bedrock_client.py`(AWS 자격증명 체인이라 `PROVIDER_API_KEY_ENV["bedrock"] = None`) + `api_key_env.py` 단일 매핑 + `_EFFORT_MIN_VERSION`(opus 4.5 / sonnet 4.6 / fable 5) 기반 Anthropic effort 게이트 + MiniMax `reasoning_split` 의 `extra_body` 경유. 모델 카탈로그에 Claude Sonnet 5 / Fable 5, 기본 deep model `gpt-5.5`. `llm_clients/TODO.md` 는 theirs 따라 삭제.
  - **dataflows = theirs 우선 + 로컬 자산 보존**. 업스트림 정확성 픽스(yfinance stale 프레임 거부·end 포함·NoMarketDataError, Reddit RSS 우선+429 백오프, StockTwits `<BASE>.X`+`http.client` 오류 포착, Alpha Vantage 룩어헤드 필터·타임아웃, 뉴스 미래/무일자 차단)를 받되 포크 자산(당일 5분 캐시 리프레시, `safe_ticker_component` 경로 탈출 방어, `MISSING_DAILY_BAR_MESSAGE`)은 유지. `korea_sources*`/`opendart`/`krx_openapi`/`sec_sources`/`market_profile` 은 로컬 전용이라 무충돌.
  - **managers/trader/researchers/risk = ours 유지**(price-unit guardrail·인용 규칙). 다만 `build_instrument_context` 시그니처가 `(ticker, asset_type, identity, market_profile)` 로 바뀌었으므로 포크 호출부를 `market_profile=` 키워드로 정정했고(3번째 위치 인자가 identity 로 밀림 — 조용한 오작동 지점), 리서처 2인·리스크 3인은 `get_instrument_context_from_state` 로 전환해 실행 시작 시 1회 해석된 컨텍스트를 공유한다.
  - **default_config = 양측 병합**. 국장 키·env 오버레이 유지 + `data_vendors` 에 `macro_data: "fred"`·`prediction_markets: "polymarket"` 추가 + 중국 `.SS`/`.SZ` 벤치마크 추가(`.KS`/`.KQ` 유지) + no-op `analyst_concurrency_limit` 제거.
  - **cli = theirs 채택 + 포크 전용 보존**. env precedence(#873)·OpenRouter 라벨·`announcements`/`stats_handler` 흡수, 포크의 리포트 매니페스트(규칙 8)·컨텍스트 번들 프리페치·애널리스트 wall-time 추적은 유지. `reporting.write_report_tree` 는 CLI/API 공용 작성기로 채택.
  - **schemas/agent_states/agent_utils = 양측 유지**: 로컬 `market_profile` + 업스트림 `instrument_context`·`SentimentReport`·null-ish float 강제.
- **P3 완료** (병합 트리 → `apps/tradingagents` 복사):
  - **삭제한 테스트와 사유**
    - `tests/test_market_toolnode.py` (업스트림 신규) — 번들 전용 그래프라 ToolNode 회귀가드의 **전제 자체가 불성립**. 대신 `GraphSetup` 의 `uses_tools` ValueError 가드가 같은 역할을 한다.
    - `tests/test_analyst_execution_plan.py` (포크) — 업스트림 `tests/test_analyst_execution.py` 가 동일 범위를 더 넓게 커버해 **대체**.
    - `tests/test_ollama_resolver_{call_time,default_base_url,env_base_url,provider_isolation}.py` + `tests/ollama_resolver_test_support.py` (포크 5파일) — 프로바이더 레지스트리 채택으로 **대상 심볼(구 ollama resolver)이 소멸**. 업스트림 `tests/test_ollama_base_url.py` 가 대체.
  - **복사 시 제외한 파일**: 앱 레벨 `.gitignore` / `CHANGELOG.md` / `README.md` / `docker-compose.yml` / `main.py` / `test.py`. 포크가 의도적으로 제거한 것들이고, 되살리면 **규칙 2(변경 이력은 루트 CHANGELOG.md 단일)·규칙 4(docker compose 스택 일원화)** 를 위반한다. 업스트림이 지운 `uv.lock` 삭제는 그대로 반영.
  - **스캐폴드 한계(다음 병합 시 교정할 것)**: `ours` 를 실제 포크 트리의 **오버레이**로 구성한 탓에 포크가 손대지 않은 파일에 v0.2.5 사본이 그대로 남았고, 그 결과 일부 파일이 "우리는 안 건드림 → theirs 자동 채택"으로 **오판될 여지**가 있었다(수동 대조로 걸러냄). 다음 sync 에서는 `ours` 커밋을 실제 `apps/tradingagents` 트리와 **1:1** 로 만들 것.
- **P4 완료** (검증 + 병합 중 발견한 버그 수정). 결과는 아래 §검증. 병합 결과는 **`322bacdf`로 커밋 완료**했다.

### 검증
- **pytest 941 passed / 1 skipped** (전체 스위트, `apps/tradingagents` 기준). skip 1건은 `tests/test_bedrock_provider.py` — `langchain_aws` 미설치 환경 가드(정상).
  - ⚠️ 이후 규칙 10(데이터소스 문서화) 잡이 `doc_sync_registry.py` 에 신규 항목 5개(`fred`, `polymarket`, `symbol_utils`, `market_data_validator`, `vendor_errors`)를 추가하면서 `tests/test_doc_sync_source_registry.py` 의 `expected_keys` 가 아직 갱신되지 않아 해당 가드 1건이 실패 상태다. **병합 범위 밖(문서화 잡 소유)** 이며, 그 잡이 `expected_keys` 를 맞추면 해소된다.
- **pyflakes** 프로덕션 코드(`tradingagents/`, `cli/`): **undefined name 0건 / redefinition 0건**. 잔여 17건은 전부 병합 이전부터 있던 unused import·unused local 류(ruff 잡에서 처리).
- **병합 중 발견해 고친 실제 버그 4건**:
  1. **CLI 리포트 매니페스트 저장 실패(포크 기존 버그)** — `cli/main.py` 가 `graph.process_signal(...)` 결과를 `decision` 으로 바인딩해 두고 매니페스트 작성부는 `signal` 을 참조 → `NameError` 로 저장이 조용히 실패. 규칙 8(진입/청산 신호를 실행일자별 구조화 저장) 경로라 치명적. `signal = graph.process_signal(final_state["final_trade_decision"])` 로 복구.
  2. **web 런타임만 `instrument_context` 누락** — CLI·`propagate` 는 실행 시작 시 1회 해석해 state 에 실었지만 `web/runtime_graph_run.py` 는 빠져 있어, 같은 종목·같은 날짜라도 web 실행의 리서처/리스크 프롬프트가 CLI 와 갈렸다. 동일하게 `graph.resolve_instrument_context(...)` 주입.
  3. **워커 루프 테스트 무한 대기** — `run_runtime_manager_worker_loop` 는 한 사이클 실패가 워커 스레드를 죽이지 않도록 모든 `Exception` 을 삼키는데, 테스트가 `RuntimeError` 로 탈출하려 해서 **영원히 루프**. `_StopLoop(BaseException)` 탈출구로 교체하고, "실패 사이클을 먹고도 루프가 살아남아 다음 사이클을 돈다"는 회귀 테스트를 추가.
  4. **stockstats 당일 캐시 5분 쓰로틀 무력화** — `pd.Timestamp(os.path.getmtime(f), unit="s")` 는 epoch 를 **UTC** 로 해석하는데 비교 대상은 로컬 `pd.Timestamp.now()` 라, KST 환경에서 항상 9시간 경과로 계산되어 매 호출 재다운로드. `pd.Timestamp.fromtimestamp(...)` 로 로컬 기준 통일. 함께 빈/오염 캐시 재사용 차단과 "리프레시가 빈 응답이면 직전 캐시 유지"도 보강.
- **rule 9/10 문서 반영**은 별도 잡에서 진행(프롬프트 문서·데이터소스 문서·구조도).

### 남은 후속
- **P5 — KR 매크로 연결**: FRED(미국 매크로) + KRX(KOSPI/KOSDAQ) + BOK ECOS(USDKRW/금리) 정렬 + 상관·민감도 계산을 **context-service 가 news 번들에 주입** → news_analyst 가 번들에서 읽는다. 현재 `dataflows/fred.py`·`polymarket.py`·`agents/utils/{macro_data_tools,prediction_markets_tools}.py` 는 **모듈만 존재하고 소비자 없음**(애널리스트가 live tool 을 바인딩하지 않으므로 프롬프트 미노출).
- **테스트 중복 정리**: 업스트림의 모놀리식 테스트와 포크의 분할 테스트가 같은 동작을 이중으로 검증하는 구간(effort 게이트, MiniMax, env override, 심볼 정규화)을 한쪽으로 정리.
- **ruff/CI 린트 채택**(이번 sync 에서 의도적으로 생략, 별도 잡).

### 결과 포크 커밋
- `322bacdfdf57dfd3719e51067d70288de45a6019` — `TradingAgents 업스트림 v0.3.1 병합 (0.3.1+kr)`
