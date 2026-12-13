# Lean Backtester Architecture

현재 백테스터는 국장 KRX/J 단순 단일 시계열의 공식 QuantConnect LEAN과 NXT/NX·통합/UN·미장·다단계/그래프·비교의 Rust 재생 엔진을 사용합니다. NXT·통합·미장을 `engine=lean`으로 명시하거나 LEAN 서비스에 직접 요청하면 `LEAN_MARKET_CONTEXT_UNSUPPORTED`로 거부합니다. 브라우저는 기본 `http://localhost:8081/backtest`, Compose UI는 internal 3000입니다.

## 한 줄 요약

- 사용자 UI는 `backtester-ui`(internal `3000`)입니다.
- 외부 API 진입점은 `api-gateway`(`2997`)입니다.
- 백테스트 잡 관리와 저장 캔들을 Lean 형식으로 투영하는 일은 `lean-backtester`가 담당합니다.
- 실제 알고리즘 실행 엔진은 공식 Docker 이미지 `quantconnect/lean@sha256:a6dae7702a0762f3f6d7a9754c4e53e53b92f80a49db50161fed8e5dd94eaae4`입니다.
- `core-engine-rust`는 캔들 수집·저장과 Rust 재생 엔진을 담당합니다. 주문·계좌 런타임은 제거됐습니다.

## 현재 실행 흐름

```text
Backtester UI (/backtest, internal 3000)
        |
        v
api-gateway (2997)
  - /api/backtest/*
  - /api/strategies/*
        |-- NXT/NX·통합/UN·미장·다단계/그래프 --> core-engine Rust 재생 엔진
        |
        v 국장 KRX/J 단순 단일 시계열
lean-backtester (8002, internal)
  - YAML 로드
  - Lean Python 코드 생성
  - candle-store 데이터를 Lean CSV로 투영
  - Job 상태 저장
  - Docker daemon에 quantconnect/lean 실행 요청
        |
        v
quantconnect/lean@sha256:a6dae7702a0762f3f6d7a9754c4e53e53b92f80a49db50161fed8e5dd94eaae4
  - 공식 Lean 엔진
  - statistics / charts / orders JSON 생성
```

## 서비스별 책임

### `backtester-ui`

- 프리셋 전략 선택
- `.kis.yaml` 업로드
- 기간/종목/비용 파라미터 입력
- Lean 잡 상태 폴링과 결과 시각화

### `api-gateway`

- 브라우저의 백테스트 요청 수신
- `/api/strategies/:id/yaml` 제공
- 요청의 엔진·시장·거래소·전략 의미에 따라 `lean-backtester` 또는 Rust로 분기
- 한투 조회·코어 저장 데이터와 백테스트 API를 중계

### `lean-backtester`

- `strategy_id` 또는 `yaml_content`를 받아 전략 YAML 해석
- `LeanCodeGenerator`로 Lean Python 알고리즘 생성
- candle-store 정본을 읽어 Lean CSV 포맷으로 변환
- `market-hours`, `symbol-properties` 준비
- KRX 심볼 마스터를 `symbol-properties-database.csv`에 보강
- 잡 상태 JSON과 작업공간을 영속 저장
- Docker socket을 통해 공식 `quantconnect/lean` 이미지를 pull/run
- 잡별 고유 컨테이너 이름·소유 라벨·자원 상한과 서비스 내부 실행 세마포어 적용
- 실행 timeout 및 백엔드 기동 때 서비스 소유 잔존 컨테이너 회수
- Lean 결과 JSON을 프런트 응답 스키마로 변환

### `core-engine-rust`

- 캔들·달력·무결성 원장 단일 writer와 수집 대상·휴지통·재적재를 담당합니다.
- NXT/NX·통합/UN·미장 요청, 국장 다단계/그래프, compare는 Rust 재생 경로를 사용합니다. job ID `bt-`는 Rust, `lean-`는 LEAN 소유입니다.
- 국장·미장 소비 범위 결손은 typed store-miss로 보고하며 실행 중 브로커 호출로 보충하지 않습니다.

## 엔진 선택·재현·비교 경계

Gateway의 `POST /api/backtest/run`은 명시 `engine=lean|rust`를 우선합니다. 자동 선택에서는 `market=us`, `venue=nxt|unified`, `session=NX|UN`을 Rust로 보냅니다. YAML의 `strategy.trading`·상태·그래프·`action` 등 LEAN 미지원 의미와 stage-builder 표식, `series_target`·`series_timeframe`·`candle_reference` 등 시계열 범위 표식도 Rust 자동 선택 기준입니다. `strategy_id`만 보내면 저장된 YAML에도 같은 기준을 적용합니다. 자동 선택 기준과 명시 LEAN의 지원 판정은 구별되며, 명시 LEAN의 미지원 요청은 Rust로 조용히 재시도하지 않고 LEAN의 거부 사유를 반환합니다.

과거 봉으로 실제 사건 순서를 재현할 수 없는 `quote_tick`·`order_fill`·`position_closed`와 `event.*` 입력은 `HISTORICAL_EVENT_UNSUPPORTED`로 거부합니다. Rust는 데이터 로드 전에 문서·그래프를 검사하고 LEAN도 같은 사건 입력을 거부하며, OHLC 신호로 바꾸어 실행하지 않습니다.

Rust의 국장 로더는 요청 `venue`의 store 축을 읽습니다. 미장 기본·self 보조 분봉은 요청 날짜를 ET 범위로 해석하고 선택 세션(`daytime/premarket/regular/after`)만 남기며, 분봉 실행에 쓰는 미장 일봉 보조계열은 해당 날짜 ET 16:00부터 보입니다. 시장·세션은 결과 assumption에도 남깁니다.

`/api/backtest/compare`와 `/:job/factsheet.pdf`는 Rust 전용입니다. A/B 비교는 종목·기간·주기·시장/세션·거래소·비용·체결 모델·PIT 등 assumption 전체가 같은 결과만 허용합니다. assumption이 없는 과거 결과도 비교 입력으로 허용하지 않습니다. factsheet는 같은 결과에서 같은 바이트를 만드는 결정적 PDF입니다. 한글 표시는 실행 파일/PDF에 내장한 [Nanum Gothic Regular (Google Fonts, SIL OFL 1.1)](../../apps/open-trading-api/core-engine-rust/src/backtester/fonts/README.md)을 사용하며 호스트 글꼴에 의존하지 않습니다.

## YAML 전략이 Lean과 상호작용하는 방식

사용자는 여전히 `.kis.yaml` 전략을 작성합니다. 직접 Lean Python을 쓰지 않아도 됩니다.

1. 프리셋 또는 업로드된 `.kis.yaml`을 `lean-backtester`가 받습니다.
2. `StrategyFileLoader`가 YAML과 파라미터 오버라이드를 해석합니다.
3. `LeanCodeGenerator`가 해당 전략을 실행하는 `main.py`를 생성합니다.
4. 생성된 `main.py`와 `strategy.kis.yaml`, `request.json`, `config.json`이 작업공간에 저장됩니다.
5. 공식 `quantconnect/lean`이 생성된 `main.py`를 실제로 실행합니다.

이 구조 덕분에 전략 작성 UX는 YAML 중심으로 유지하면서도, 실제 실행 엔진은 원본 QuantConnect Lean을 그대로 사용할 수 있습니다.

## 데이터 준비 경로

### 국내장

- LEAN 시세 원천: 공유 candle-store의 KRX/J 축만 읽습니다. NXT/NX·통합/UN은 Rust 전용이며, 명시 `engine=lean` 또는 LEAN 직접 요청은 `LEAN_MARKET_CONTEXT_UNSUPPORTED`로 거부합니다. 요청 범위가 없으면 명시적인 데이터 부족으로 종료
- 변환 결과: Lean CSV (`equity/krx/daily` 또는 `equity/krx/minute`)
- 벤치마크: 중앙 LS-only index store의 KOSPI를 작업공간 `index/krx/daily/kospi.csv`로 투영
- 보조 데이터: Lean `market-hours` + `symbol-properties`, 한투 공개 국내 마스터 보강
- 국장 원천은 한투로 앞서 적재된 candle-store 계약을 사용합니다. KRX 일봉 가격은 정규장 15:30, 거래량은 공급자 하루 전체 값이며 20:10 정기 갱신·정정 수신 시각은 유지합니다. 달력·finality 증명은 정상 봉 사용 허가가 아닙니다. 필요한 3/5/10/15분봉은 저장된 1분봉에서 집계하며 실행 중 브로커 시세로 자동 보충하지 않습니다.

### 미국장

- LEAN 은 미장을 실행하지 않습니다. `market=us` 요청은 게이트웨이가 Rust 재생 엔진으로 보내고, LEAN 에 직접 들어온 미장 요청(`market` 생략 + 미장 종목 포함)은 `LEAN_MARKET_CONTEXT_UNSUPPORTED` 로 거부합니다. 미장 매도 비용(SEC·FINRA TAF, 거래세 없음)은 Rust 만 계산합니다.

### 거래 비용

- 정본 표: `apps/open-trading-api/backtester/lean_backend/backtest_cost_defaults.json` 하나(Python `lean_backend/costs.py` 가 읽고 Rust `backtester/costs.rs` 가 컴파일 때 포함). 두 엔진은 같은 사례표(`backtester/tests/fixtures/backtest_cost_cases.json`·`backtest_cost_fee_cases.json`)로 같은 결과를 확인합니다.
- 수수료: 요청의 `broker`(키움·토스·LS·한투 뱅키스·한투 영업점) 공식 기본 요율(국장 KRX·NXT·통합, 상품별, 미장). 값을 넣으면 그 값. 화면은 증권사 선택 필수입니다. API에서 broker가 없으면 기존 공통 기본값이 있는 비용만 기본을 쓰고 증권사마다 다른 항목은 명시값 없으면 거부합니다.
- 매도세: 체결일 기준 법정 세율 기간표(증권거래세·농어촌특별세 각각 원 미만 절사, ETF·ETN 0). 표가 백테스트 구간을 덮지 못하면 거부합니다(코스피 2001-07-01~, 코스닥 2011-01-01~).
- 슬리피지: 입력할 때만 적용(기본 0).

## 영속 저장

기본 루트는 `BACKTESTER_DATA_DIR=./data/backtester`이며 캔들은
`CANDLE_STORE_DATA_DIR=./data/candle-store/equity`에서 읽습니다.

주요 경로:

- `workspace/lean/_job_state/`
  Lean 잡 상태 JSON
- `workspace/lean/jobs/<job_id>/`
  작업별 Lean 프로젝트, 생성된 `main.py`, 요청/전략 메타데이터, 결과
- `workspace/lean/jobs/<job_id>/data/...`
  공유 candle store에서 해당 실행 범위만 투영한 일회성 Lean 입력

## Docker 의존성

`lean-backtester`는 내부적으로 다시 Docker를 호출합니다. 그래서 compose에서 아래가 필요합니다.

- `LEAN_ENGINE_IMAGE=quantconnect/lean@sha256:a6dae7702a0762f3f6d7a9754c4e53e53b92f80a49db50161fed8e5dd94eaae4`
- `LEAN_BACKTEST_TIMEOUT_SECONDS=900`
- `LEAN_IMAGE_PULL_TIMEOUT_SECONDS=1800`
- `LEAN_MAX_CONCURRENT_RUNS=2` (서비스별 `1~8`로 제한)
- `LEAN_CONTAINER_MEMORY=2g`
- `LEAN_CONTAINER_CPUS=2.0`
- `LEAN_CONTAINER_PIDS_LIMIT=512`
- `/var/run/docker.sock:/var/run/docker.sock`

첫 실행은 공식 Lean 이미지 pull 때문에 꽤 오래 걸릴 수 있습니다. 이후부터는 훨씬 빠르게 진행됩니다.

실행 컨테이너 이름은 `mtd-lean-<job_id>`이고
`com.mytradingdesk.lean-backtest=true` 라벨을 가집니다. Docker CLI 실행이 timeout되어도
daemon 쪽 컨테이너가 자동으로 끝난다고 가정하지 않고 정확한 이름으로 강제 회수합니다.
백엔드 기동 시 복구도 이 라벨을 가진 컨테이너에만 한정하므로 다른 서비스 컨테이너를
건드리지 않습니다. 잡별 workspace·상태 원장은 기존대로 보존되고, 재기동 때
`queued`/`running` 잡을 실패로 종결하는 JobStore 계약도 유지됩니다.

## 장애 포인트

문제가 생기면 보통 아래 네 구간 중 하나입니다.

1. `api-gateway -> lean-backtester`
2. YAML 파싱 / Python 코드 생성
3. candle-store 판독 / Lean CSV 변환
4. `lean-backtester -> quantconnect/lean` Docker pull/run

특히 첫 실행에서 오래 멈춰 보이면 대부분 `quantconnect/lean` 이미지 pull 단계입니다.

## 수집·삭제와 실행 입력

수집 대상 화면은 `/backtest/collection-targets`입니다. 대상 밖 종목은 새 수집을 막지만 저장본은 유지합니다. 명시 삭제는 요청 즉시 retirement로 영구 삭제 정산하며, 새 정상 저장 행은 과거 삭제 이력 때문에 숨기지 않습니다. 실행 입력 부족·삭제됨·미수집을 공급자 대체나 빈 성공으로 바꾸지 않습니다. 자세한 모드 전환 재적재·자동 복원은 [저장 계약](runtime-architecture-and-storage.md)을 따릅니다.

## 진입 크기 (position_sizing)

전략 전체의 기본값으로 한 번만 적는다. 안 적으면 종전대로 **살 수 있는 만큼 전부** 산다.

```yaml
strategy:
  position_sizing:
    basis: equity_pct    # equity_pct | fixed_cash | fixed_qty | risk_pct
    value: 30
```

| basis | 뜻 | 수량 공식 |
| --- | --- | --- |
| `equity_pct` | 총자산(현금+평가금액)의 N% | `floor(총자산 × N/100 ÷ 주당비용)` |
| `cash_pct` | **보유 현금**의 N% | `floor(현금 × N/100 ÷ 주당비용)` |
| `fixed_cash` | 매번 같은 금액 | `floor(금액 ÷ 주당비용)` |
| `fixed_qty` | 매번 같은 주식 수 | `수량` |
| `risk_pct` | 한 번에 총자산의 N%만 잃는다 | `floor(총자산 × N/100 ÷ (주당비용 × 손절% / 100))` |

- **주당비용** = 체결가 × (1 + 수수료율). 체결가는 슬리피지를 얹고 호가 단위로 올린 값이다. 원종가로 나누면 그 금액으로 실제로는 못 산다.
- 기준 자산은 **현재 총자산**(현금 + 평가금액)이라 `equity_pct` 는 복리로 커진다.
- 계산값이 0 이면 **진입하지 않는다.** 1주로 올려주면 지시한 크기를 넘긴다.
- `risk_pct` 는 손절(`risk.stop_loss`)이 있어야 한다 — 없으면 "얼마를 잃을지"가 정의되지 않아 코드 생성 단계에서 막는다.
- 매수 가능 수량이 상한이다.
- `fixed_cash` 를 **별도 키로** 적으면 `basis`/`value` 를 덮어쓴다. 가장 구체적인 지시라서다. 삭제된 WTS 빌더 UI의 동작은 이 백테스터 운영 계약에 포함하지 않는다.

## 손절 기준 (stop_loss.basis)

```yaml
risk:
  stop_loss:
    enabled: true
    percent: 2.0
    basis: entry_pct     # entry_pct(기본) | equity_pct
```

| basis | 발동 조건 |
| --- | --- |
| `entry_pct` (기본) | `종가 <= 진입가 × (1 − N/100)` — 산 가격 대비 N% 하락 |
| `equity_pct` | `(진입가 − 종가) × 보유수량 >= 총자본 × N/100` — 평가손실액이 계좌의 N% |

같은 5%라도 재는 대상이 다르다. 종목 비중이 작으면 `equity_pct` 는 같은 하락률이어도 안 터진다. 기본값은 `entry_pct` 이고, 그때는 YAML 에 키를 적지 않아 기존 전략의 내보내기 결과가 그대로 유지된다.

Rust `StopLossBasis` ↔ LEAN `RiskSchema.stop_loss_basis` 두 곳이 **같은 별칭 표**(`equity_pct`/`capital_pct`/`account_pct`)와 같은 폴백(모르면 `entry_pct`)을 쓴다.

두 엔진이 같은 공식을 쓴다: Rust `backtester/portfolio.rs::resolve_strategy_sizing` ↔ LEAN `codegen/generator.py::_generate_sizing_helper`. 실측으로 수량·체결가·수익률이 일치함을 확인한다(`tools/xcheck_engines.py`).

단계별 사이징(`strategy.trading` 의 `scale_in`/`scale_out` + `sizing_basis`)이 있으면 그쪽이 더 구체적이라 우선한다.
