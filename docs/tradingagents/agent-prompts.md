# TradingAgents 역할별 프롬프트 문서

> BT-P4 범위 정정 (2026-10-25 Codx): WTS TradingAgents의 당시 자료다. 캔들 저장소에는 해당 분석·feed·Redis 런타임이 없다. 현재 국장 캔들=한투·미장=LS와 수집 대상 계약은 루트 서비스 구조·저장 계약을 따른다.

이 문서는 현재 프로젝트가 내부적으로 각 역할별 LLM 호출에 사용하는 프롬프트 구조를 정리한 문서다.

- 기준 시점: 현재 `main` 워크스페이스 코드
- 대응 버전: `0.3.1+kr` (`apps/tradingagents/pyproject.toml`) — 업스트림 TradingAgents `0.3.1` 기준의 국장 포크
- 목적:
  - 어떤 역할이 어떤 프롬프트를 받는지 빠르게 파악
  - 국장/미장 프롬프트 차이를 확인
  - 프롬프트 개선 시 수정 지점을 찾기 쉽게 하기

## 1. 전체 역할 구조

실행 순서는 대체로 아래와 같다.

1. 시장 분석가
2. 심리 분석가
3. 뉴스 분석가
4. 펀더멘털 분석가
5. 강세 리서처
6. 약세 리서처
7. 리서치 매니저
8. 트레이더
9. 공격적 분석가
10. 보수적 분석가
11. 중립 분석가
12. 포트폴리오 매니저
13. 회고용 Reflector

## 2. 공통 프롬프트 조각

여러 역할이 공통으로 붙여 쓰는 프롬프트 조각이 있다.

### 2.1 언어 지시

파일:
- `tradingagents/agents/utils/agent_utils.py`

동작:
- 출력 언어가 `English`가 아니면 모든 응답 끝에 아래 의미의 지시가 붙는다.
- `Write your entire response in {lang}.`

의미:
- 분석가, 리서처, 리스크 토론자, 매니저, 트레이더, 포트폴리오 매니저 출력이 전부 같은 언어로 맞춰진다.

### 2.2 시장 포커스 지시

파일:
- `tradingagents/agents/utils/agent_utils.py`

`market_profile=kr`일 때:
- KRX trading context
- KRW exchange-rate sensitivity
- Bank of Korea policy
- Korean export data
- domestic policy news
- semiconductors, autos, batteries, shipbuilding

`market_profile=us`일 때:
- Federal Reserve policy
- Treasury yields
- USD liquidity
- US earnings
- sector rotation
- broad macro spillovers into equities

### 2.3 종목 컨텍스트 지시 (`instrument_context`)

파일:
- `tradingagents/agents/utils/agent_utils.py`
- `tradingagents/graph/trading_graph.py`

빌더:
- `build_instrument_context(ticker, asset_type, identity=None, market_profile=None)`

핵심:
- exact ticker를 모든 tool call과 보고서에 그대로 유지
- `.TO`, `.L`, `.HK`, `.T`, `-USD` 같은 exchange suffix 보존
- crypto면 `asset`으로 부르고 회사 펀더멘털을 가정하지 말라고 지시
- KR 주식이면 KRX 거래 조건 / 한국 공시 / 국내 뉴스 흐름에 근거하고 `.KS`, `.KQ` suffix를 모든 tool call에서 그대로 유지하라는 문장이 별도로 덧붙는다 (국장 포크 추가분)

#### 2.3.1 종목 신원(identity) 해석

`identity`가 채워지면 위 문장 뒤에 아래 블록이 덧붙는다.

- `Resolved identity: Company: ...; Business classification: {sector} / {industry}; Exchange: ...`
- `Do not substitute a different company or ticker unless a tool result explicitly disproves this resolved identity.`

해석 방식:
- `resolve_instrument_identity(ticker)`가 `dataflows/symbol_utils.normalize_symbol`로 정규화한 심볼로 yfinance `.info`를 조회
- `longName` / `shortName`, `sector`, `industry`, `exchange`, `quoteType`만 뽑아 쓴다
- `lru_cache`로 프로세스당 티커 1회, 실패하면 `{}`를 돌려주는 fail-open이라 분석 시작을 막지 않는다
- 목적: 종목 신원이 비어 있으면 LLM이 차트 패턴에서 엉뚱한 회사 서사를 만들어 하위 에이전트로 전파하던 문제 차단 (업스트림 #814)

주입 경로 (실행 시작 시 1회):
- `TradingAgentsGraph.resolve_instrument_context()`가 해석 결과로 문자열을 만들어 `state["instrument_context"]`에 싣는다
- CLI(`cli/main.py`), `propagate()`(`tradingagents/graph/trading_graph.py`), 웹 런타임(`tradingagents/web/runtime_graph_run.py`) **3경로 모두** 동일하게 채운다. 한 경로만 채우면 같은 종목이라도 실행 진입점에 따라 프롬프트가 달라진다

소비 방식:
- state 경유 (`get_instrument_context_from_state`) — 강세/약세 리서처 2인, 공격적/보수적/중립 분석가 3인. 즉 `Resolved identity` 블록이 실제로 프롬프트에 들어가는 역할은 이 5개다
  - 리서처는 `Resources available:` 목록 첫 줄
  - 리스크 토론자는 데이터 소스 목록(`Market Research Report: ...`) 바로 앞줄
- 직접 호출 (`build_instrument_context`, `identity` 미전달) — 분석가 4종, 리서치 매니저, 트레이더, 포트폴리오 매니저. 여기에는 ticker + asset_type + KR 힌트만 들어가고 `Resolved identity` 블록은 없다
- state에 값이 없으면 `get_instrument_context_from_state`는 네트워크 조회 없이 ticker-only 컨텍스트로 폴백한다. 이때도 state의 `market_profile`은 유지되어 KR 힌트가 남는다

### 2.4 분석가 공용 시스템 래퍼

파일:
- `tradingagents/agents/analysts/market_analyst.py`
- `tradingagents/agents/analysts/sentiment_analyst.py`
- `tradingagents/agents/analysts/news_analyst.py`
- `tradingagents/agents/analysts/fundamentals_analyst.py`

핵심 문구:
- 다른 assistants와 협업 중이라는 설명
- 사전 수집된 context bundle로 전진하고, 번들 밖의 외부 조회는 가정하지 말 것
- 블록이 비면 지어내지 말고 그 사실을 명시할 것
- **역할 경계 (2026-07-28 신설)**: 분석가는 의사결정자가 아니다. Buy/Hold/Sell 판정은 트레이더, 최종 사이징은 포트폴리오 매니저 몫이다.
  - `FINAL TRANSACTION PROPOSAL` 라인 금지, 방향성 판정으로 열거나 닫지 말 것, 포지션 크기·진입 계획 처방 금지
  - 산출물은 증거·레벨·무효화 조건과 그 해석이다
  - 이전에는 업스트림 tool-loop 잔재인 `If you or any other assistant has the FINAL TRANSACTION PROPOSAL … prefix your response with FINAL TRANSACTION PROPOSAL: **BUY/HOLD/SELL** so the team knows to stop` 이 4종 전부에 들어가 있었다. 이 포크는 tool 루프가 없어 '멈출 루프' 자체가 없고, 남은 효과는 애널리스트에게 매매 판정을 유도해 하류(리서처·리스크 3인)를 오염시키는 것뿐이었다
  - 라우팅은 이 마커에 의존하지 않는다 (`conditional_logic` 은 발화 수와 화자 이름만, `parse_rating` 은 등급 단어만 본다)
- **tool 부재 명시 (2026-07-28 신설)**: `No tools are bound in this run and no retrieval step follows it, so close every gap inside this response instead of deferring it.`
- 날짜 문장 (4종 공통):
  - `Today's date is {current_date}; treat it as 'now' for every date range, recency judgement, and 'latest' claim in your analysis.`
  - 뒤이어 스냅샷 as-of 고지: 번들 블록들이 같은 시점이 아니므로 as-of 날짜를 함께 인용하고, **분봉이 공급되지 않으므로 현재 세션 모멘텀을 서술하지 말 것**
  - `0.3.1` 원문은 `… for all analysis and tool-call date ranges.` 였다 (tool 언급 제거)
  - 바로 뒤에 `{instrument_context}`가 이어붙는다
  - `0.2.5`까지는 `For your reference, the current date is {current_date}.`였고, `0.3.1`에서 분석가 4종 전부 위 문구로 교체됐다 (룩어헤드/기준일 혼동 차단)

### 2.5 분석가 전환 시 플레이스홀더 메시지

파일:
- `tradingagents/agents/utils/agent_utils.py` (`create_msg_delete`)

동작:
- 분석가 노드가 끝나면 clear 노드가 이전 메시지를 전부 `RemoveMessage`로 지우고 `HumanMessage` 하나만 남긴다
- `0.2.5`까지 이 플레이스홀더는 `Continue` 한 단어였다
- `0.3.1`부터는 종목/날짜에 anchor된 문장이다

`Proceed with your assigned analysis for this workflow. {instrument_context} The analysis date is {trade_date}.`

이유와 세부:
- 일부 OpenAI 호환 프로바이더가 `Continue`를 사용자 과제 그대로 읽어 "continue"라는 단어에 대한 답을 생성했다 (업스트림 #888)
- `instrument_context`는 `get_instrument_context_from_state`로 읽으므로 state에 실린 resolved identity가 이 플레이스홀더에도 반영된다
- `trade_date`가 state에 없으면 `the requested date`로 대체된다

## 3. 분석가 프롬프트

## 3.1 시장 분석가

파일:
- `tradingagents/agents/analysts/market_analyst.py`

프롬프트 유형:
- `ChatPromptTemplate`
- 내부 `system_message` 문자열을 공용 시스템 래퍼에 주입
- live tool 바인딩 없음 (context-service 번들을 프롬프트에 그대로 심는다, 9.3 참고)

핵심 역할:
- 사전 수집된 context bundle만으로 분석하고, 번들 밖의 live fetch는 가정하지 않는다
- 블록이 비거나 sparse하면 그렇다고 밝히고 confidence를 낮춘다 (없는 증거를 만들지 않는다)
- 호가 / 옵션 / 기관 플로우 / 공매도 증거가 있으면 일반적인 지표 해설보다 우선한다
- 시장 국면(추세, 유동성, 쏠림, 포지셔닝)을 먼저 서술한다
- 추세/모멘텀/변동성 지표는 구조 신호를 확인하거나 반박하는 용도이지 대체물이 아니다
- 직접적인 시장 구조 증거와 약한 보조 증거를 명시적으로 분리한다
- 빠진 증거가 무엇이고 그것이 confidence를 얼마나 낮추는지 밝힌다

**기준가 규칙 (Analysis rule 6, 2026-07-28 신설)**:
- 번들은 같은 종목에 대해 서로 다른 가격을 동시에 싣는다 — 거래소 스냅샷(`Current price`), 일봉 지표 계산에 쓰인 종가, 캔들 테이블 마지막 행, 뉴스/커뮤니티 인용가. 실측에서 이들이 8.5% 벌어진 적이 있고, 규칙이 없으면 모델이 임의로 고른 값이 그대로 진입가가 됐다
- 정확히 하나를 기준가로 고른다 (거래소 스냅샷 우선, 없으면 최신 일봉 종가)
- 첫 문단에 단독 라인으로 한 번만 선언: `Current Price: $<number> (source: <block name>, as of <date>)`
- 이후 인용하는 모든 레벨(셋업·진입·무효화·추가매수·목표)은 그 하나의 숫자에서 파생시킨다
- 나머지 가격은 각자의 정체로 따로 보고하고 격차를 수치화하되, 평균 내거나 섞거나 도중에 바꾸지 않는다

**없는 데이터 처리 (2026-07-28 신설)**:
- 이 프롬프트에 실제로 인쇄된 소스 섹션에 대해서만 추론한다
- 호가/최우선호가 섹션이 없으면 이 런에는 없는 것이며, '누락된 데이터'로 취급하지 않는다 (10단계 호가창은 분석 런 소요 시간을 고려해 애널리스트 번들에서 의도적으로 제외됨 — 9.x 참고)

**NQ/ES ETF 방향 프록시 규칙 (Analysis rule 8, 2026-09-01 신설 · 2026-09-02 P3R-B v3 개정)**:
- KIS CME 티어는 폐기됐다. microstructure 블록의 `source: "In-house QQQ/SPY (Fallback)"`는 호환 스키마 라벨을 유지하지만 현재 1차 산출물이며, 앞선 KIS 선물 호출은 없다
- 이 블록의 `change_percent`는 NQ/ES 방향·모멘텀 보조 신호일 뿐이며 기준점은 `16:00 ET Regular Market Close`다. 선물 17:00 ET settle과 섞지 않는다
- 절대가격 필드는 없고 `volume`/`vwap`은 명시적 `null`이다. 모델은 ETF 등락률로 선물/주식 절대가격을 만들거나 거래량·VWAP을 추론하지 않는다
- ET 20:00~04:00, 주말 또는 하루 전체 휴장일이면 `[Market Closed - Stale Snapshot]`이 블록에 그대로 인쇄된다. 모델은 이 경고를 증거 설명에 보존하고 confidence를 낮춘다

출력 요구:
1. Market regime and structure
2. Key microstructure / positioning evidence
3. Indicator confirmation or divergence
4. Actionable setup, invalidation level, and monitoring signal
5. 마지막에 Markdown table (columns: signal, evidence, direction, confidence) — **보고서는 이 표로 끝나야 하며 뒤에 어떤 절·요약·코멘트도 붙이지 않는다**
- 전체적으로 매우 상세하고 nuanced한 시장 보고서 + actionable insight를 요구한다

주입되는 번들 블록 (`context_bundle.analyst_blocks.market`):
- KR이고 `asset_type=stock`이면 `Pre-fetched official KRX snapshot`
- `Pre-fetched market microstructure snapshot`
  - KR에서는 LS `t1927/t1941` 공매도·대차, LS 국내선물 현재가·호가·미결제, KRX stock futures/options 일별 snapshot이 이 블록 안으로 합쳐질 수 있음
  - US에서는 사내 LS GSC/GSH Redis의 QQQ/SPY 등락률과 CFTC TFF Futures Only 주간 포지션이 이 블록 안으로 합쳐질 수 있음. QQQ/SPY가 없으면 빈 가격 블록+사유로 표시하며 KIS 선물이나 다른 2차 가격 소스로 폴백하지 않음
- `Pre-fetched institutional-flow summary` (10단계 호가창은 2026-07-27부터 애널리스트 번들에서 제외 — 데스크 카드에만 남는다)
- `Pre-fetched short-interest / loan summary`
- `Pre-fetched derivatives / options summary`
- `Pre-computed technical indicators (RSI/MACD/MA/Bollinger/ATR)`

블록이 비어 있으면 `Context-service did not provide ...` 또는 `No ... was supplied.` 문장이 대신 들어간다.

## 3.2 심리 분석가

파일:
- `tradingagents/agents/analysts/sentiment_analyst.py`
- `tradingagents/agents/schemas.py` (`SentimentBand`, `SentimentReport`, `render_sentiment_report`)
- `tradingagents/agents/utils/structured.py` (`bind_structured`, `invoke_structured_or_freetext`)

프롬프트 유형:
- tool-calling 없이 pre-fetched block을 한 번에 주입하는 단일 LLM 호출
- `0.3.1`부터 **structured output 우선** — 트레이더 / 리서치 매니저 / 포트폴리오 매니저와 동일한 `bind_structured` + `invoke_structured_or_freetext` 패턴

### 3.2.0 structured output 스키마와 렌더링

노드 생성 시 `bind_structured(llm, SentimentReport, "Sentiment Analyst")`로 LLM을 감싸고, 호출 시에는 `ChatPromptTemplate`을 `format_messages()`로 실제 메시지 리스트로 만든 뒤 structured / free-text 두 경로에 같은 입력을 넘긴다.

`SentimentReport` 필드 (전부 프롬프트에 description으로 노출된다):
- `overall_band` — `SentimentBand` 6단 enum: `Bullish` / `Mildly Bullish` / `Neutral` / `Mixed` / `Mildly Bearish` / `Bearish`
  - 소스가 서로 다른 방향을 가리키면 `Mixed`, 전부 침묵/무입장일 때만 `Neutral`
- `overall_score` — `0.0 ~ 10.0` (0=최대 약세, 5=중립, 10=최대 강세). band와의 정합 가이드(`Bullish ~6.5–10`, `Mildly Bullish ~5.5–6.4`, `Neutral/Mixed ~4.5–5.5`, `Mildly Bearish ~3.5–4.4`, `Bearish ~0–3.4`)는 안내일 뿐이고 강제되는 것은 0~10 범위뿐
- `confidence` — `low` / `medium` / `high`. 한 소스라도 placeholder거나 데이터가 5건 미만이면 `low`, 있지만 sparse하면 `medium`, 세 소스 모두 실질 데이터면 `high`
- `narrative` — 소스별 breakdown → 교차 divergence/alignment → 지배 서사 → 카탈리스트/리스크 → 요약 Markdown table 순의 본문

`render_sentiment_report()`가 저장되는 보고서 머리에 아래 결정론적 헤더를 붙인 뒤 `narrative`를 잇는다.

```text
**Overall Sentiment:** **{band}** (Score: {score}/10)
**Confidence:** {Low|Medium|High}
```

- 덕분에 대시보드/감사로그가 정규식 없이 band/score를 읽는다
- 결과 문자열은 `sentiment_report`로 저장되고, 동시에 `AIMessage(content=report_text)`로 메시지 스트림에도 실린다

free-text 폴백이 타는 조건 (`invoke_structured_or_freetext`):
- `with_structured_output`이 `NotImplementedError` / `AttributeError`를 내는 프로바이더 — 이때는 아예 바인딩이 안 되어 매 호출이 free-text
- structured 호출이 예외를 내거나 파싱 결과가 `None`인 경우(thinking 모델이 도구 대신 평문으로 답하는 케이스) — 경고 로그를 남기고 같은 입력으로 1회 free-text 재시도
- 폴백 시에는 위 헤더 없이 LLM 원문이 그대로 `sentiment_report`가 된다. 그래서 아래 3.2.1 / 3.2.2 프롬프트의 출력 순서 지시는 폴백 경로에서도 형식을 유지하도록 그대로 남아 있다

### 3.2.1 미장용 심리 분석 프롬프트

핵심 소스:
- Finnhub 종목 뉴스(헤드라인·요약·발행사·시각, 사전 계산 감성 점수 없음)
- StockTwits
- Reddit

핵심 지시:
- 벤더 감성·관련도 점수를 발명하지 않고 인쇄된 헤드라인·요약·발행사와 커뮤니티의 명시적 감성 태그만 활용
- Bullish/Bearish ratio를 선행 retail sentiment signal로 읽기
- 뉴스와 StockTwits 간 divergence 찾기
- Reddit는 upvote/comment engagement를 가중치로 해석
- recurring narrative theme 식별
- catalyst/risk 정리
- data limit를 솔직히 밝히기
- sentiment는 price call이 아니라 signal이라는 점 명시
- 소스별 reliability tier(High / Medium / Low)를 명시적으로 부여
- noisy retail 소스가 고신뢰 증거를 압도하지 않게 할 것

출력 순서:
1. Overall sentiment direction (Bullish / Bearish / Neutral / Mixed + confidence 노트)
2. Source-by-source breakdown
3. Reliability-weighting table (source / reliability tier / sample size / direction / confidence contribution)
4. Divergences, alignments, key narratives
5. Catalysts and risks
6. Markdown table

### 3.2.2 국장용 심리 분석 프롬프트

핵심 소스:
- Yahoo Finance 뉴스
- 국내 언론 (네이버 금융 종목뉴스 + 본문 파싱)
- 네이버 종토방
- 씽크풀 종목토론 + 씽크풀 이슈/뉴스/리포트 스냅샷
- 토스증권 커뮤니티
- OpenDART 공시
- Reddit fallback

핵심 지시:
- 국내 뉴스는 labor, policy, export, tax, governance, capex, semiconductor, auto, battery 맥락을 무겁게 해석
- 네이버 종토방 + 씽크풀을 묶어 local retail sentiment 1차 레이어로 취급 (종토방은 순수 종목 chatter, 씽크풀은 AI속보/데일리리포트류 구조화 신호 추가)
- 씽크풀 이슈/리포트 모듈은 공시가 아니라 narrative accelerator로 취급하고 OpenDART와 교차검증
- 토스는 optional signal로 취급
- Yahoo는 cross-border framing
- Reddit는 sparse한 글로벌 cross-check (국장 종목은 언급이 없는 게 정상이며 부정 신호가 아님)
- local vs global divergence를 명시적으로 찾기 (외국인 수급과 연결되는 지점)
- KRW, BOK, semiconductor cycle, China demand, tariffs, exports 같은 채널 강조
- 소스 위계 명시: OpenDART 공시 / 실명 국내 매체 = primary, 씽크풀 이슈·리포트 = secondary, 종토방·토스·희박한 Reddit = retail-noise 지표
- 소스별 reliability tier(High / Medium / Low)를 명시적으로 부여

출력 순서:
1. Overall sentiment direction (Bullish / Bearish / Neutral / Mixed + confidence 노트)
2. Source-by-source breakdown
3. Reliability-weighting table (source / reliability tier / sample size / direction / confidence contribution)
4. Divergences, alignments, key narratives
5. Catalysts and risks (KRX / KRW / 정책 / 수출 / 반도체 각도 강조)
6. Markdown table

## 3.3 뉴스 분석가

파일:
- `tradingagents/agents/analysts/news_analyst.py`

프롬프트 유형:
- `ChatPromptTemplate`
- live tool 바인딩 없음 (context-service 번들 기반, 9.3 참고)

핵심 역할:
- 최근 1주 뉴스와 거시 흐름을 trading / macroeconomics 관점에서 해석하되, 종목 → 섹터 → 매크로 순으로 초점을 좁게 유지
- 종목 고유 카탈리스트를 먼저, 그다음 섹터, 그다음 매크로 서사, 마지막에 시장 전반 리스크
- 직접적인 기업 카탈리스트와 간접적인 매크로 코멘터리를 분리
- 공시/기업 직접 발언을 요약 헤드라인이나 커뮤니티 해석보다 고신뢰 증거로 취급
- 소스가 sparse하면 일반적인 매크로 얘기로 메우지 말고 sparse하다고 밝힐 것

미장(US) 추가 지시:
- FRED 매크로 국면 블록을 기업 뉴스가 아니라 측정된 거시 맥락으로 읽기

공통 선행 신호 지시:
- Kalshi 우선·Polymarket 보조의 연준 예측시장 시나리오와 ZQ Fed Funds 선물 기간구조를 서로 다른 별도 섹션으로 읽고 `macro_catalysts`에 합치지 않기
- 예측시장 확률은 블록의 `fetched_at` 시점 값이며 과거 날짜 분석에는 제공되지 않는다. ZQ도 현재 곡선을 과거 분석에 소급하지 않는다
- ZQ는 월물 기간구조이지 회차별 FedWatch 확률이 아니므로 예측시장 수치와 직접 비교하거나 CME FedWatch라고 부르지 않기

KR 추가 지시:
- 국내 언론
- 씽크풀 이슈/리포트 스냅샷
- BOK / MOFE / MOTIE 공식 정책 피드
- normalized Korean insider/shareholding activity
- OpenDART disclosures
- KRW / BOK 정책 / 수출 / 반도체 사이클 / 중국 수요 / 관세 / 국내 규제가 해당 티커에 직접 관련 있는지 명시적으로 점검
- US→KR 매크로 링키지 스냅샷 (아래 3.3.1)

### 3.3.1 KR 전용 US→KR 매크로 링키지 (Analysis rules 7~11)

배경:
- 국장도 미국 매크로에서 자유롭지 않지만, LLM에게 "미장 보고 국장 눈대중해라"를 시키면 환각이 난다
- 그래서 **코드가** 미국 매크로(FRED)와 국장 지표(KOSPI/KOSDAQ, USDKRW, 국고채)를 같은 날짜축으로 정렬하고 상관·베타·민감도까지 계산해 넣은 블록을 프롬프트에 박아 주고, LLM은 **그 수치로부터만** 추론한다
- 블록 생산은 context-service (`us_macro_linkage` 태스크 → `analyst_blocks.news.us_macro_linkage_block`), 소비는 뉴스 분석가 KR 분기 단독이다
- 룩어헤드 방지는 생산 측(analysis_date 이후 관측치 제외)에서 처리한다

프롬프트 주입 지점:
- KR 전용 리드 문장에 "Korea does not price US macro independently, so also read the pre-computed US→KR macro linkage snapshot..." 한 문장 추가
- KR 블록 마지막에 `### Pre-fetched US→KR macro linkage snapshot (date-aligned series plus code-computed correlation / beta / sensitivity)` 섹션 추가
- `Analysis rules`에 KR일 때만 **7~11번 규칙**을 끼워 넣는다 (미장/크립토 경로 출력은 기존과 바이트 단위로 동일)

규칙 7~11 요지:
1. (7) 이 블록은 뉴스 요약이 아니라 **이미 정렬된 시계열 + 코드가 계산한 통계**임을 명시. 인쇄된 수치를 그대로 읽고 눈대중으로 재추정하지 말 것
2. (8) **역사적 추론 지시** — 현재 판독값이 과거 어떤 미국 매크로 국면과 가장 닮았는지 고르고, 그 국면에서 KOSPI/KOSDAQ·USDKRW·외국인 수급이 인쇄된 통계상 실제로 어떻게 움직였는지 진술한 뒤, 현재 국면으로 파급을 투영한다. 근거로 삼은 행·상관·베타를 인용
3. (9) **노출 판단 선행** — 파급을 적용하기 전에 이 티커가 그 채널(금리 / 달러·DXY / 변동성 / USDKRW)에 실제로 노출됐는지 판단. 수출·반도체·자동차·조선·배터리는 FX·달러 민감, 내수·유틸리티·통신·규제산업은 훨씬 덜함. 노출 없으면 지수 레벨 숫자를 종목에 밀어붙이지 말고 버릴 것
4. (10) **통계적 한계 존중** — 상관은 인과가 아니고, 베타는 예측이 아니라 과거 평균이며, 표본 수(n)가 작거나 롤링 윈도우가 짧으면 저신뢰로 명시하고 레인지를 넓힐 것. 블록에 인쇄되지 않은 상관·베타·민감도·시차 값을 **창작 금지**
5. (11) **플레이스홀더 degrade** — 블록이 플레이스홀더거나 데이터 없음을 보고하면 매크로 파급 추론을 통째로 생략하고 공백을 명시. "미국 금리 오르면 한국 빠진다" 식 일반론으로 대체 금지

출력 요구:
1. Direct ticker catalysts
2. Sector / industry catalysts
3. Country / macro catalysts (KR이면 매크로 파급 추론이 여기 들어간다)
4. Market-wide risks and watch items
5. catalyst / direction / timing / confidence / source 컬럼의 Markdown table
- 전체적으로 specific actionable insights를 요구한다

주입되는 번들 블록 (`context_bundle.analyst_blocks.news`):
- KR이면 `Pre-fetched domestic media snapshot`, `Pre-fetched ThinkPool issue/report snapshot`, `Pre-fetched official Korean policy feed snapshot`, `Pre-fetched normalized insider/shareholding activity`, `Pre-fetched official disclosure snapshot`, `Pre-fetched US→KR macro linkage snapshot`
- US이면 `Pre-fetched US macro regime (FRED)`
- 공통으로 `Pre-fetched Fed prediction-market scenarios (Kalshi / Polymarket)`, `Pre-fetched Fed Funds futures term structure`, `Context-service direct ticker catalyst summary`, `... sector catalyst summary`, `... macro catalyst summary`, `... broad market risk summary`
- 블록이 없으면 각 항목은 `Context-service did not provide ...` 플레이스홀더로 degrade 하고 프롬프트 자체는 그대로 조립된다

## 3.4 펀더멘털 분석가

파일:
- `tradingagents/agents/analysts/fundamentals_analyst.py`

프롬프트 유형:
- `ChatPromptTemplate`
- live tool 바인딩 없음 (context-service 번들 기반, 9.3 참고)

핵심 역할:
- 최신 공식 filing set, 최근 보고 분기, 전분기·전년동기 대비 변화를 중심으로 펀더멘털 보고서 작성
- "무엇이 바뀌었고, 왜 바뀌었고, 밸류에이션과 리스크에 무엇이 가장 중요한가"에 답할 것
- 하드 재무 라인아이템과 경영진 서사 / 브로커 해석을 분리
- 블록이 없으면 그 사실을 밝히고 남은 공식 증거로 이어갈 것

KR 추가 지시:
- OpenDART company overview
- KRX listing metadata
- detailed OpenDART financial statement line items
- filing note extraction with prioritized paragraphs
- periodic-report body excerpts
- earnings-commentary fallback material
- DART 주석 토픽 우선순위: 수익인식, 재고자산 평가, capex, 차입약정, 특수관계자, 소송/우발채무, 세금

US 추가 지시:
- official SEC XBRL financial statement line items
- official SEC filing-body analysis
- 10-K / 10-Q note-section extraction
- Finnhub 내부자 거래·심리와 대체 데이터(로비·정부계약·특허·H-1B·FDA)
- Finnhub broker recommendation / earnings-surprise context
- XBRL 라인아이템 / 주석 / 내부자·대체데이터 / 브로커 코멘트가 서로 일치하는지 충돌하는지 명시
- 대체데이터는 업종별 커버리지가 비대칭이므로 행이 없으면 부정 신호로 해석하지 말고 “해당 자료 없음”으로 기록

출력 요구:
1. Core number changes
2. Filing-note / accounting observations
3. Management commentary highlights
4. Key risks and weak spots
5. Valuation-relevant implications
6. metric / change / implication / source 컬럼의 Markdown table

주입되는 번들 블록 (`context_bundle.analyst_blocks.fundamentals`):
- KR이면 `Pre-fetched official company overview`, `Pre-fetched official KRX listing metadata`, `Pre-fetched detailed OpenDART financial statements`, `Pre-fetched OpenDART periodic-report body excerpts`
- US면 `Pre-fetched official SEC XBRL financial statements`, `Pre-fetched Finnhub insider transactions and sentiment`, `Pre-fetched Finnhub lobbying / government contracts / patents / H-1B / FDA data`, `Pre-fetched deep-dive filing / broker bundle`
- 공통으로 `Context-service latest statement-set summary`, `... QoQ change summary`, `... YoY change summary`, `... note highlights`, `... management commentary`, `... broker-report digest`

## 4. 리서치 토론 프롬프트

## 4.1 강세 리서처

파일:
- `tradingagents/agents/researchers/bull_researcher.py`

핵심 지시:
- 투자 찬성 논리를 만들기
- growth potential
- competitive advantages
- positive indicators
- bear argument 반박
- conversational debate style 유지
- **빈-상대 가드 (2026-07-28 신설, critical)**: Bull 이 토론 1번 주자라 첫 턴에는 반박할 상대 주장이 존재하지 않는다. 그런데 프롬프트가 무조건 "베어를 반박하라"고 명령해 **아직 나오지 않은 상대 주장을 지어내고** 있었다
  - 첫 턴이면 자기 논리를 세우고, 실제로 나온 적 없는 베어 포지션을 발명하지 말 것 (발언하지 않은 참가자에게 주장을 귀속시키는 것은 hard error)
  - 상대 발언이 없을 때 `Last bear argument:` 자리에 `(none — the bear has not spoken yet)` 를 명시적으로 넣는다
  - Bear 와 리스크 토론 3인에도 같은 가드를 적용

입력:
- instrument context (`Resources available:` 첫 줄, state 경유 — 2.3.1 참고)
- 시장 보고서
- 심리 보고서
- 뉴스 보고서
- 펀더멘털 보고서
- 대화 이력
- 마지막 bear argument

## 4.2 약세 리서처

파일:
- `tradingagents/agents/researchers/bear_researcher.py`

핵심 지시:
- 투자 반대 논리를 만들기
- risks and challenges
- competitive weaknesses
- negative indicators
- bull argument 반박
- conversational debate style 유지

입력:
- instrument context (`Resources available:` 첫 줄, state 경유 — 2.3.1 참고)
- 시장 보고서
- 심리 보고서
- 뉴스 보고서
- 펀더멘털 보고서
- 대화 이력
- 마지막 bull argument

## 4.3 리서치 매니저

파일:
- `tradingagents/agents/managers/research_manager.py`

프롬프트 유형:
- structured output 우선

핵심 지시:
- bull/bear debate를 평가
- trader를 위한 clear, actionable investment plan 생성
- 아래 5단계 중 하나를 정확히 사용

평가 척도:
- `Buy`
- `Overweight`
- `Hold`
- `Underweight`
- `Sell`

추가 지시:
- evidence가 충분하면 분명한 stance를 취하라
- evidence가 진짜로 균형일 때만 Hold를 써라
- **쟁점 수치 판정 (2026-07-28 신설)**: 양측이 같은 숫자를 다르게 인용하면 원자료 블록과 대조해 어느 쪽이 맞는지 밝히고, 틀린 쪽 논거에 의존하지 말 것

입력:
- instrument context
- debate history
- **애널리스트 4종 리포트 (2026-07-28 신설)** — `render_context_sections` 경유로 주입
  - 이전에는 토론 히스토리만 받아서 **토론자가 인용한 숫자를 원자료와 대조할 수단이 없었다**. 실측에서 `decisive_factor` 가 Bull 이 만든 파생값 "연율 PER 10.8배"(원문은 공식 PER 30.8배, Bear 가 반박함)로 잡혔고, 볼린저 하단과 SMA120 이라는 서로 다른 두 레벨이 하나로 합쳐져 그대로 `structured_trade_plan.stop_loss` 가 됐다
  - `render_context_sections` 를 쓰는 이유는 같은 본문이 프롬프트에 두 번 실리지 않게 하기 위함 (2.x 중복 축약 규칙)

## 5. 트레이더 프롬프트

파일:
- `tradingagents/agents/trader/trader.py`

프롬프트 유형:
- system + user 메시지 쌍
- structured output 우선

system 핵심:
- market data를 분석하는 trading agent
- buy/sell/hold recommendation 제시
- analysts' reports와 research plan에 reasoning을 anchor

user 핵심:
- 팀 분석이 만든 investment plan을 기반으로
- technical trends, macro indicators, social media sentiment를 반영한
- informed and strategic decision을 내리라고 지시

입력:
- company / instrument context
- investment plan
- **애널리스트 4종 리포트 (2026-07-28 신설)** — RM 과 같은 이유·같은 경로(`render_context_sections`)
- **기준가 (2026-07-28 신설)** — `extract_reference_price_from_market_report()` 로 시장 리포트의 `Current Price:` 라인에서 추출해 주입한다
  - 추출 실패 시 빈 문자열 대신 '자동 단위 검사 OFF' 를 고지한다 (조용히 꺼지지 않게)

## 6. 리스크 토론 프롬프트

## 6.1 공격적 분석가

파일:
- `tradingagents/agents/risk_mgmt/aggressive_debator.py`

핵심 지시:
- high-reward, high-risk 기회 적극 옹호
- upside, growth potential, innovation benefits 강조
- conservative / neutral analyst 주장 반박
- bold strategy가 왜 최적 경로인지 설득

입력:
- trader decision
- instrument context (데이터 소스 목록 첫 줄, state 경유 — 2.3.1 참고)
- market report
- sentiment report
- news report
- fundamentals report
- risk debate history
- conservative / neutral 최신 응답

## 6.2 보수적 분석가

파일:
- `tradingagents/agents/risk_mgmt/conservative_debator.py`

핵심 지시:
- asset protection
- volatility minimization
- steady reliable growth
- potential losses, downturns, volatility를 엄격히 평가
- aggressive / neutral analyst 주장 반박
- low-risk adjustment를 설득

입력:
- trader decision
- instrument context (데이터 소스 목록 첫 줄, state 경유 — 2.3.1 참고)
- market report
- sentiment report
- news report
- fundamentals report
- risk debate history
- aggressive / neutral 최신 응답

## 6.3 중립 분석가

파일:
- `tradingagents/agents/risk_mgmt/neutral_debator.py`

핵심 지시:
- balanced perspective
- upside / downside 모두 평가
- macro shift, diversification 고려
- aggressive / conservative 양쪽의 과장을 비판
- moderate, sustainable strategy 제안

입력:
- trader decision
- instrument context (데이터 소스 목록 첫 줄, state 경유 — 2.3.1 참고)
- market report
- sentiment report
- news report
- fundamentals report
- risk debate history
- aggressive / conservative 최신 응답

## 7. 포트폴리오 매니저 프롬프트

파일:
- `tradingagents/agents/managers/portfolio_manager.py`

프롬프트 유형:
- structured output 우선

핵심 지시:
- risk analysts debate를 종합
- final trading decision을 산출
- 아래 5단계 중 정확히 하나 사용

평가 척도:
- `Buy`
- `Overweight`
- `Hold`
- `Underweight`
- `Sell`

입력:
- research manager investment plan
- trader proposal
- past lessons
- risk analysts debate history

추가 지시:
- decisive할 것
- 모든 결론을 analysts evidence에 근거시킬 것
- **목표가·보유기간 필수 (2026-07-28 신설)**: `price_target` 에 구체적 숫자, `time_horizon` 에 구체적 기간을 리서치 플랜이나 리스크 토론에서 가져와 넣는다
  - 이 두 필드는 **하류 자동 체결 기록이 읽을 수 있는 유일한 청산 레벨**이라, 비워두면 청산 없는 진입이 나간다 (프로젝트 규칙 8)
  - 상승 목표가 정말 없다면, 그래도 트림할 레벨을 지목해 `price_target` 에 넣는다
- **레벨 덮어쓰기 명시 (2026-07-28 신설)**: PM 이 진입가/손절/익절/무효화 조건을 다시 적으면 그것이 트레이더 제안을 덮어쓴다는 점을 프롬프트와 스키마 description 양쪽에 명시했고, `report_manifest` 도 트레이더 옛 값 대신 PM 값을 쓰도록 정정했다

## 8. 회고 프롬프트

## 8.1 Reflector

파일:
- `tradingagents/graph/reflection.py`

핵심 지시:
- 과거 final decision을 outcome이 알려진 뒤 다시 돌아보기
- 정확히 2-4문장
- bullet, header, markdown 금지
- 아래 순서대로 쓰기

순서:
1. directional call이 맞았는지, alpha figure를 인용
2. investment thesis에서 무엇이 맞고 틀렸는지
3. 다음 유사 분석에 쓸 concrete lesson 1개

출력 특성:
- terse
- plain prose
- decision log에 그대로 저장되고 미래 분석에 재주입됨

## 9. 레거시 / 주의사항

## 9.1 `social_media_analyst.py`

파일:
- `tradingagents/agents/analysts/social_media_analyst.py`

주의:
- 별도 프롬프트가 없다
- `sentiment_analyst`로 넘기는 deprecated shim이다

## 9.2 crypto 전용 별도 프롬프트

현재 상태:
- crypto만을 위한 별도 에이전트 프롬프트는 없다
- 같은 프롬프트 틀을 쓰되 `asset_type`, `instrument_context`, `fundamentals availability`가 달라진다

## 9.3 프롬프트에 노출되지 않는 업스트림 신규 도구

이 포크의 분석가 4종은 context-service 번들을 읽는 구조라 **live tool을 바인딩하지 않는다**.

- `tradingagents/graph/setup.py`가 `build_analyst_execution_plan()` 결과에서 `spec.uses_tools`가 `True`인 spec을 만나면 `tool-round analysts are not supported by the bundle-only graph`로 `ValueError`를 던진다
- 따라서 분석가 노드 뒤에는 tool round 라우팅이 없고 곧장 clear 노드로 간다 (2.5 참고)
- 결과적으로 이 문서에 적힌 분석가 프롬프트에는 **도구 이름 자체가 등장하지 않는다**. 데이터는 전부 `### Pre-fetched ...` / `### Context-service ...` 블록으로 프롬프트에 미리 박혀 들어간다

업스트림 `0.3.1`이 새로 추가한 아래 도구들은 **모듈은 존재하고 `agent_utils.__all__`에도 있지만, 어떤 에이전트 프롬프트에도 노출되지 않는다.**

- `get_verified_market_snapshot` (`tradingagents/agents/utils/market_data_validation_tools.py`)
- `get_macro_indicators` (`tradingagents/agents/utils/macro_data_tools.py` → FRED)
- `get_prediction_markets` (`tradingagents/agents/utils/prediction_markets_tools.py` → Polymarket)

관련 설정:
- `default_config.py`의 `data_vendors`에 `"macro_data": "fred"`, `"prediction_markets": "polymarket"` 카테고리가 국장/미장 모두 활성 상태로 들어가 있다
- 위 live tool 자체는 여전히 분석가에게 노출되지 않는다. 대신 context-service가 동일 계열 데이터를 번들 슬롯으로 주입한다
- FRED는 국장 `us_macro_linkage_block`과 미장 `us_macro_regime_block` 두 경로로 착지했다
- context-service의 예측시장 집계기는 Kalshi 공식 Trade API를 우선하고 Polymarket Gamma 검색을 보조 venue로 사용해 `prediction_markets_block`/`prediction_markets_topics`에 넣는다. CLOB midpoint는 선택적 품질 상향이며 CLOB HTTP 451은 Gamma와 분리된 24시간 회로로 격리한다. ZQ 기간구조는 별도 `rate_expectations_block`에 넣고 뉴스 분석가가 두 섹션을 공통으로 소비한다

## 10. 현재 웹 UI 관점에서 보이는 보고서 단위

현재 웹은 에이전트 수와 보고서 수가 1:1이 아니다.

표시되는 대표 섹션:
1. `market_report`
2. `sentiment_report`
3. `news_report`
4. `fundamentals_report`
5. `investment_plan`
6. `trader_investment_plan`
7. `final_trade_decision`

즉 아래는 묶여서 보인다.

- `investment_plan`
  - 강세 리서처
  - 약세 리서처
  - 리서치 매니저

- `final_trade_decision`
  - 공격적 분석가
  - 보수적 분석가
  - 중립 분석가
  - 포트폴리오 매니저

이 문서는 역할 기준으로 분리해서 설명했지만, 현재 UI는 일부를 팀 단위로 합쳐서 보여준다는 점에 유의해야 한다.
