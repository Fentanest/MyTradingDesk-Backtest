# dry/live 워치봇 분봉 전략 적용 방식

기준일: `2026-08-12`

이 문서는 dry-run/live-order 워치봇에서 `전략 캔들 기준 = 분봉`을 선택했을 때 기존 전략이 실제로 어떤 의미로 동작하는지 설명합니다.

관련 화면:

- `http://<host>:8080/trading/watch-bot`
- `http://<host>:8080/watch-live/watch-bot`

관련 코드:

- 워치 봇 런타임: [apps/open-trading-api/core-engine-rust/src/watch_bot.rs](/home/better0101/projects/mytradingdesk/apps/open-trading-api/core-engine-rust/src/watch_bot.rs)
- 캔들 로딩/캐시: [apps/open-trading-api/core-engine-rust/src/main.rs](/home/better0101/projects/mytradingdesk/apps/open-trading-api/core-engine-rust/src/main.rs)
- 작업 등록/편집 폼: [apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotJobForm.tsx](/home/better0101/projects/mytradingdesk/apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotJobForm.tsx)
- 실행 설명 본문: [auto-trading-watch-bot-behavior.md](/home/better0101/projects/mytradingdesk/docs/open-trading-api/auto-trading-watch-bot-behavior.md)

## 한 줄 요약

현재 `분봉`은 `새 전략 체계`가 아니라, 기존 전략 조건식을 `당일 분봉 시계열` 위에서 그대로 다시 계산하는 모드입니다.

즉:

- 전략 문법은 그대로이고
- `BUY / SELL / HOLD` 판단 로직도 그대로이며
- 달라지는 것은 `입력 캔들`이 `일봉`이 아니라 `당일 분봉`이라는 점입니다.

## 무엇이 그대로고 무엇이 바뀌나

그대로인 것:

- 전략 종류와 조건식 구조
- 파라미터 값
- `BUY / SELL / HOLD` 해석
- `quantity_per_trade`
- `position_limit_amount`, `position_limit_ratio_pct`
- `cooldown`
- `auto_sell`
- `cash_blocked`, `limit_blocked` 처리와 즉시 재평가 흐름

바뀌는 것:

- 전략 평가에 쓰는 캔들 배열
- 지표의 시간 단위 해석
- 같은 파라미터 숫자가 의미하는 시장 시간 길이

예를 들어 `20`이라는 숫자는:

- 일봉 전략이면 대체로 `20거래일`
- 분봉 전략이면 대체로 `20개 분봉`

을 뜻하게 됩니다.

## 실제로 어떤 데이터가 들어가나

`signal_timeframe=minute`일 때 워치 봇은:

1. 같은 시장의 영속 1분 candle store와 당일 LS live feed를 병합한 누적 시계열을 읽습니다.
2. 마지막 분봉까지 포함한 배열을 전략 엔진에 넣습니다.
3. 마지막 bar 기준으로 `BUY / SELL / HOLD`를 평가합니다.
4. 주문 여부는 그 뒤에 기존 한도/현금/보유/미체결 규칙으로 결정합니다.

중요한 점:

- 현재 분봉 모드는 `당일 누적`입니다.
- 다일자 분봉 히스토리를 길게 이어 붙이는 엔진은 아닙니다.
- 틱 단위 초단타 엔진도 아닙니다.

즉 오늘 장중에 쌓인 분봉만으로 다시 계산하는 구조입니다.

## 기존 전략은 분봉에서 어떻게 해석되나

### 이동평균/추세형 전략

이런 전략은 가장 직관적으로 `분봉 버전`으로 바뀝니다.

- `5`, `20`, `60` 같은 lookback은 각각 `5개/20개/60개 분봉` 기준이 됩니다.
- 일봉에서는 며칠짜리 추세였던 것이, 분봉에서는 수분~수시간짜리 추세가 됩니다.
- 같은 파라미터라도 반응 속도가 훨씬 빨라집니다.

즉 일봉에서 중기 추세 전략이던 것이 분봉에서는 훨씬 단기 추세 추종처럼 동작할 수 있습니다.

### RSI/과열·과매도형 전략

- RSI 계산식 자체는 바뀌지 않습니다.
- 다만 입력 봉이 분봉이므로 과열/과매도 전환이 더 자주 나타날 수 있습니다.
- 장 시작 직후처럼 분봉 개수가 적은 시간대에는 아직 지표가 충분히 안정되지 않을 수 있습니다.

### 돌파/이탈형 전략

- 고가/저가/종가 기준 비교는 그대로입니다.
- 다만 기준 축이 분봉이라 일봉보다 신호 빈도가 늘 수 있습니다.
- 장중 노이즈에 더 민감해질 수 있습니다.

### 거래량 결합 전략

- 거래량 역시 분봉 거래량 기준으로 읽힙니다.
- 일봉 누적 거래량을 전제한 파라미터라면 분봉에서는 재해석이 필요할 수 있습니다.

## 왜 같은 전략도 결과가 크게 달라질 수 있나

분봉에서는 아래 이유로 결과가 달라질 수 있습니다.

1. 관찰 창이 훨씬 짧아집니다.
2. 장중 노이즈가 많아집니다.
3. 신호 발생 빈도가 늘 수 있습니다.
4. 당일 데이터만 쓰므로 일봉에서 기대하던 장기 맥락이 줄어듭니다.
5. `interval_seconds` 주기와 분봉 생성 속도가 함께 작용합니다.

예를 들어:

- `interval_seconds=300`이면 5분마다 다시 평가합니다.
- 분봉도 짧은 주기 기준이라면 거의 매 cycle마다 새 bar 혹은 새 가격 상태를 만나게 됩니다.
- 그래서 일봉보다 `BUY -> HOLD -> SELL` 전환이 빨라질 수 있습니다.

## 주문/리스크 규칙은 어떻게 이어지나

분봉을 선택해도 주문과 리스크 규칙은 기존과 같습니다.

1. 신호를 먼저 계산합니다.
2. 같은 signal key 중복 처리 여부를 봅니다.
3. cooldown 안이면 건너뜁니다.
4. 보유/미체결 상태를 확인합니다.
5. 한도금액/한도비중으로 수량을 줄이거나 막습니다.
6. `3003`은 가상 현금으로 한 번 더 BUY 가능 수량을 줄이거나 차단합니다.
7. `3004`는 실제 계좌 기준으로 주문을 냅니다.

즉 `분봉`은 신호 생성 입력만 바꾸고, 그 뒤 주문 정책은 그대로 둡니다.

## `cash_blocked`와 분봉은 어떻게 같이 보아야 하나

분봉은 신호가 더 자주 생길 수 있으므로, `cash_blocked`나 `limit_blocked`를 더 자주 만날 수 있습니다.

현재는:

- 공통 설정 저장 후 실행 중 작업 반영
- 수동 `즉시 실행`

둘 다 retryable blocked state를 먼저 초기화한 뒤 재평가합니다.

즉 분봉에서 신호가 빨리 다시 와도, 자금/한도 변경 뒤 재진입을 다시 시도할 수 있게 맞춰져 있습니다.

## 실무적으로 어떻게 쓰는 것이 좋은가

현재 구조에서 분봉은 아래 용도에 더 잘 맞습니다.

1. 당일 장중 반응이 중요한 단기 전략 실험
2. 일봉 전략을 바로 실주문에 넣기 전, 장중 noise 민감도를 dry-run으로 확인하는 용도
3. 한도금액/한도비중/가상자금 설정과 함께 빠른 반복 진입 가능성을 점검하는 용도

반대로 아래는 아직 주의가 필요합니다.

1. 며칠 이상 이어지는 분봉 기반 장기 lookback 전략
2. 틱 단위 초단타 전략
3. 포트폴리오 단위 리스크 엔진을 전제로 한 고빈도 자동매매

## 추천 운영 순서

1. 먼저 `3003`에서 같은 전략을 `일봉`과 `분봉`으로 각각 돌려 신호 빈도를 비교합니다.
2. 분봉에서는 lookback 파라미터를 더 짧은 시간축 기준으로 다시 조정합니다.
3. `quantity_per_trade`, `position_limit_amount`, `position_limit_ratio_pct`를 같이 조정합니다.
4. `cash_blocked`, `limit_blocked` 로그가 잦으면 공통 설정과 수량을 함께 재조정합니다.
5. 충분히 안정화된 뒤에만 `3004`로 옮깁니다.

## 현재 한계

- 현재 분봉은 `당일 누적 분봉` 기준입니다.
- 멀티데이 intraday context는 아직 없습니다.
- 전략 설명 자체를 분봉용으로 자동 재작성해주지는 않습니다.
- 파라미터를 일봉 의미에서 분봉 의미로 자동 환산하지도 않습니다.

즉 사용자는 같은 전략 숫자가 시간축상 다른 의미가 된다는 점을 직접 의식해야 합니다.
