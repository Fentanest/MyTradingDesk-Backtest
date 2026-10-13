# Strategy Builder

`strategy_builder`는 `open-trading-api`의 공용 Next.js 프런트엔드 소스입니다. 시세 보드·전략 빌더·dry-run 워치봇은 `workspace-ui` 한 이미지(`/trading` basePath)로 빌드하고, 실주문 워치봇만 `watch-bot-live-ui`(`/watch-live`)로 격리합니다.

현재 전략 작성 UX는 알고리즘 드로잉 캔버스가 아니라 **스테이지 기반 폼 빌더**입니다.

```text
지표 -> 진입 조건 -> 트레이딩 스테이지 -> 청산 조건 -> 리스크 관리 -> 전략 정보
```

## 현재 역할

| 화면 | 경로 | 역할 |
| --- | --- | --- |
| 전략 빌더 | `/trading/builder` | 지표/조건/리스크를 단계별로 조합해 `.kis.yaml` 생성 |
| 시장 콘솔 | `/trading/markets` | 국장/미장 상세 시세, 차트, 호가, 커뮤니티, 보고서 연결 |
| 워치봇 | `/trading/watch-bot`(dry)·`/watch-live/watch-bot`(live) | 자동매매 작업 관리 |

## 실행 구조

```text
strategy_builder/frontend
  -> api-gateway:2997
      -> core-engine:2998      # 전략 실행, watch-bot, 실시간/주문 runtime
      -> lean-backtester:8002  # 3001 백테스트 proxy 대상
      -> context-service:8003  # 종목 정보 bundle/panel
      -> TradingAgents Web     # 보고서 bridge
```

개발 서버를 단독으로 띄울 수는 있지만, 실제 API는 루트 compose 스택을 사용합니다.

```bash
# repo root
docker compose up -d api-gateway core-engine lean-backtester context-service redis postgres

# frontend dev
cd apps/open-trading-api/strategy_builder/frontend
npm install
npm run dev
```

루트 전체 스택은 다음으로 실행합니다.

```bash
docker compose up -d
```

## 전략 빌더 동작

- 기본 전략은 `apps/open-trading-api/backtester/templates/*.kis.yaml`에서 로드됩니다.
- 기본 템플릿은 읽기 전용으로 불러오며, 수정하려면 복제해서 `내 전략`으로 저장합니다.
- 우측 YAML 패널은 현재 builder state를 `.kis.yaml`로 직렬화하고, 편집 모드에서 YAML을 다시 builder state로 반영할 수 있습니다.
- Python 미리보기/실행용 Python export는 현재 공식 흐름이 아닙니다.

### 스테이지 의미

| 스테이지 | 의미 |
| --- | --- |
| `indicators` | 조건에서 참조할 지표와 output 정의 |
| `entry` | 미보유 상태에서 신규 진입을 판단 |
| `trading` | 진입 이후 청산 전까지 추가매수(`scale_in`) 또는 분할매도(`scale_out`) 판단 |
| `exit` | 최종 포지션 청산 조건 |
| `risk` | 손절, 익절, trailing, time/adaptive/regime 계열 리스크 |
| `metadata` | 이름, 설명, 태그, 카테고리 |

조건은 대상 series와 캔들 기준을 명시할 수 있습니다.

- 대상: `self`, `KOSPI`, `KOSDAQ`, `KOSPI200`, `SPX`, `DJI`, `COMP`, `NDX`
- 봉: `1m`, `3m`, `5m`, `10m`, `15m`, `30m`, `60m`, `120m`, `240m`, `1d`, `1w`, `1mo`, `1y`
- 기준: 현재 그려지는 봉, 가장 최근 완성된 봉, 완성봉 기준 N봉 전

## 기본 템플릿

현재 Docker 기본 세트에 포함되는 템플릿은 `backtester/templates/`가 기준입니다.

| ID | 이름 | 카테고리 |
| --- | --- | --- |
| `sma_crossover` | SMA 골든/데드 크로스 | trend |
| `momentum` | 모멘텀 | momentum |
| `trend_filter_signal` | 추세 필터 + 시그널 | composite |
| `week52_high` | 52주 신고가 돌파 | trend |
| `consecutive_moves` | 연속 상승/하락 | momentum |
| `ma_divergence` | 이동평균 이격도 | mean_reversion |
| `short_term_reversal` | 단기 반전 | mean_reversion |
| `false_breakout` | 추세 돌파 후 이탈 | trend |
| `strong_close` | 강한 종가 | momentum |
| `volatility_breakout` | 변동성 축소 후 확장 | volatility |
| `kospi_daily_breakout_15m_scale_in` | 코스피 일봉 20이평 + 종목 일봉 돌파/15분 추가매수 | intraday |

대량 생성/실험 전략은 `backtester/templates_experimental/`에 격리되어 기본 Docker 템플릿 세트에서 제외됩니다.

## Backtester 연동

Strategy Builder가 내보낸 `.kis.yaml`은 `backtester-ui(3001)`에서 검증합니다. 현재 3001의 실제 실행 경로는 Rust 네이티브 백테스터가 아니라 `lean-backtester -> quantconnect/lean`입니다.

```text
builder/export .kis.yaml
  -> backtester-ui:3001
  -> api-gateway /api/backtest/*
  -> lean-backtester
  -> quantconnect/lean
```

## 주요 소스 경로

| 경로 | 역할 |
| --- | --- |
| `frontend/src/app/builder/page.tsx` | 이전 주소를 정식 빌더로 보내는 호환 redirect |
| `frontend/src/app/trading/builder/page.tsx` | 스테이지 빌더 정식 페이지 |
| `frontend/src/components/board/builder/editors/ConditionBuilder.tsx` | 진입/트레이딩/청산 조건 편집 |
| `frontend/src/components/board/builder/editors/PreviewPanel.tsx` | YAML preview/edit/export |
| `frontend/src/lib/builder/yamlSerializer.ts` | builder state -> `.kis.yaml` |
| `frontend/src/lib/builder/yamlImporter.ts` | `.kis.yaml` -> builder state |
| `frontend/src/lib/builder/indicatorGuides.ts` | 위키/편집 UI 공용 지표 설명 |
| `frontend/src/components/markets/shared/desk/` | 국장/미장 공용 시장 데스크 |
| `frontend/src/components/board/watch-bot/` | watch-bot UI |
| `strategy_core/`, `core/`, `strategy/` | Python reference/support layer. 현재 compose 독립 서비스 아님 |

## 문서 기준

- 전체 구조: `PROJECT_STRUCTURE_AND_SERVICES.md`
- 백테스터 구조: `docs/open-trading-api/lean-backtester-architecture.md`
- 런타임 저장소: `docs/open-trading-api/runtime-architecture-and-storage.md`
- watch-bot 동작: `docs/open-trading-api/auto-trading-watch-bot-behavior.md`
