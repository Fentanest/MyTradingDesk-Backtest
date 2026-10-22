# Lean Backtester Architecture

현재 `3001` 백테스터는 공식 `QuantConnect Lean` 런타임을 사용합니다. 이 문서는 통합 스택에서 `backtester-ui`, `api-gateway`, `lean-backtester`, `core-engine-rust`, `quantconnect/lean`이 어떻게 연결되는지와 일반 시세·브로커 실행의 경계를 정리합니다.

## 한 줄 요약

- 사용자 UI는 `backtester-ui`(`3001`)입니다.
- 외부 API 진입점은 `api-gateway`(`2997`)입니다.
- 백테스트 잡 관리와 store/LS 데이터를 Lean 형식으로 투영하는 일은 `lean-backtester`가 담당합니다.
- 실제 알고리즘 실행 엔진은 공식 Docker 이미지 `quantconnect/lean:latest`입니다.
- `core-engine-rust`는 candle store와 LS 시계열, 전략·주문 런타임의 공용 경계이지만, 현재 `3001`의 계산 엔진은 아닙니다.

## 현재 실행 흐름

```text
Backtester UI (3001)
        |
        v
api-gateway (2997)
  - /api/backtest/*
  - /api/strategies/*
        |
        v
lean-backtester (8002, internal)
  - YAML 로드
  - Lean Python 코드 생성
  - store/cache 및 LS 데이터를 Lean CSV로 투영
  - Job 상태 저장
  - Docker daemon에 quantconnect/lean 실행 요청
        |
        v
quantconnect/lean:latest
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
- `lean-backtester` 프록시
- 시장 데이터 store/LS API와 명시적 브로커 실행 API를 통합 진입점으로 제공

### `lean-backtester`

- `strategy_id` 또는 `yaml_content`를 받아 전략 YAML 해석
- `LeanCodeGenerator`로 Lean Python 알고리즘 생성
- candle store·context cache·LS 시계열을 받아 Lean CSV 포맷으로 변환
- `market-hours`, `symbol-properties` 준비
- KRX 심볼 마스터를 `symbol-properties-database.csv`에 보강
- 잡 상태 JSON과 작업공간을 영속 저장
- Docker socket을 통해 공식 `quantconnect/lean` 이미지를 pull/run
- 잡별 고유 컨테이너 이름·소유 라벨·자원 상한과 서비스 내부 실행 세마포어 적용
- 실행 timeout 및 백엔드 기동 때 서비스 소유 잔존 컨테이너 회수
- Lean 결과 JSON을 프런트 응답 스키마로 변환

### `core-engine-rust`

현재도 중요한 서비스이지만, 역할이 다릅니다.

- LS/store 시계열과 KIS 체결통보 WebSocket 경계
- 주문·계좌·전략·실시간 워크스페이스 지원
- 국내 `t8436` 마스터와 candle store 관리
- `/trading/markets`, 워치봇, 실거래 UI가 기대하는 Rust 기반 처리

즉, `core-engine-rust`는 “공유 데이터·브로커 실행 런타임”, `lean-backtester`는 “3001 백테스트 런타임”입니다. KIS는 명시적으로 선택한 주문·계좌·잔고·체결통보에만 남고 일반 백테스트 데이터의 대체 원천이 아닙니다.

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

- 시세 원천: 공유 `candle-store/equity/krx` 단일 리더. 요청 범위가 없으면 명시적인 데이터 부족으로 종료
- 변환 결과: Lean CSV (`equity/krx/daily` 또는 `equity/krx/minute`)
- 벤치마크: 중앙 LS-only index store의 KOSPI를 작업공간 `index/krx/daily/kospi.csv`로 투영
- 보조 데이터: Lean `market-hours` + `symbol-properties`, LS `t8436` 국내 마스터 보강
- 일봉은 LS `t8451`, 1분봉은 LS `t8452`로 앞서 적재된 candle store 계약을 사용합니다. 필요한 3/5/10/15분봉은 저장된 1분봉에서 집계하며 실행 중 브로커 시세로 자동 보충하지 않습니다.

### 미국장

- LEAN 은 미장을 실행하지 않습니다. `market=us` 요청은 게이트웨이가 Rust 재생 엔진으로 보내고, LEAN 에 직접 들어온 미장 요청(`market` 생략 + 미장 종목 포함)은 `LEAN_MARKET_CONTEXT_UNSUPPORTED` 로 거부합니다. 미장 매도 비용(SEC·FINRA TAF, 거래세 없음)은 Rust 만 계산합니다.

### 거래 비용

- 정본 표: `apps/open-trading-api/backtester/lean_backend/backtest_cost_defaults.json` 하나(Python `lean_backend/costs.py` 가 읽고 Rust `backtester/costs.rs` 가 컴파일 때 포함). 두 엔진은 같은 사례표(`backtester/tests/fixtures/backtest_cost_cases.json`·`backtest_cost_fee_cases.json`)로 같은 결과를 확인합니다.
- 수수료: 요청의 `broker`(키움·토스·LS·한투 뱅키스·한투 영업점) 공식 기본 요율(국장 KRX·NXT·통합, 상품별, 미장). 값을 넣으면 그 값. 증권사도 값도 없으면 거부합니다.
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

- `LEAN_ENGINE_IMAGE=quantconnect/lean:latest`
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
3. store/cache/LS 조회 / Lean CSV 변환
4. `lean-backtester -> quantconnect/lean` Docker pull/run

특히 첫 실행에서 오래 멈춰 보이면 대부분 `quantconnect/lean` 이미지 pull 단계입니다.

## 지금 기준으로 보면

- “3001이 실제로 무엇을 쓰는가?”  
  `QuantConnect Lean`
- “Go+Rust는 빠졌는가?”  
  아니고, store/LS 시세와 브로커 주문·계좌·체결 워크스페이스는 여전히 `api-gateway + core-engine-rust`가 담당
- “전략은 무엇으로 쓰는가?”  
  `.kis.yaml`
- “Lean과는 어떻게 연결되는가?”  
  YAML -> Lean Python 생성 -> 공식 Lean 실행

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
- `fixed_cash` 를 **별도 키로** 적으면 `basis`/`value` 를 덮어쓴다. 가장 구체적인 지시라서다. 빌더 UI 도 금액이 채워져 있으면 비율 선택을 잠근다.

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

Rust `StopLossBasis` ↔ LEAN `RiskSchema.stop_loss_basis` ↔ 빌더 `normalizeStopLossBasis` 세 곳이 **같은 별칭 표**(`equity_pct`/`capital_pct`/`account_pct`)와 같은 폴백(모르면 `entry_pct`)을 쓴다.

두 엔진이 같은 공식을 쓴다: Rust `backtester/portfolio.rs::resolve_strategy_sizing` ↔ LEAN `codegen/generator.py::_generate_sizing_helper`. 실측으로 수량·체결가·수익률이 일치함을 확인한다(`tools/xcheck_engines.py`).

단계별 사이징(`strategy.trading` 의 `scale_in`/`scale_out` + `sizing_basis`)이 있으면 그쪽이 더 구체적이라 우선한다.
