# 2026-06-05 구현 계획: 3분봉/15분봉 전략 팩과 워치봇 확장

> 보존 사유: 핵심 구현은 완료됐지만 `apps/open-trading-api/backtester/tests/test_intraday_document_*` 회귀 테스트들이 이 문서를 요구사항-구현-검증 추적성 fixture로 직접 읽는다. 새 작업의 첫 진입 문서는 아니며, 운영 구조 확인은 `apps/open-trading-api/backtester/README.md`와 `docs/open-trading-api/README.md`를 먼저 본다.

> 2026-08-24 현행 계약 정정: `359ae806` 이후 이 문서의 대규모 연구 프리셋은 `apps/open-trading-api/backtester/templates_experimental/`에 보존되며 기본 Docker 카탈로그에서는 제외된다. S5에서 정적 `StrategySelector.tsx`와 워치봇 추천 카드 목록도 제거됐다. 현재 UI는 `apps/open-trading-api/strategy_builder/frontend/src/hooks/useStrategyExecutor.ts`, `apps/open-trading-api/strategy_builder/frontend/src/components/board/builder/BuilderWorkspacePage.tsx`, `apps/open-trading-api/strategy_builder/frontend/src/components/board/watch-bot/WatchBotJobForm.tsx`가 백엔드 카탈로그를 동적으로 소비한다. Rust 지표 ID→DSL 함수 변환의 현행 SSOT는 `apps/open-trading-api/core-engine-rust/src/indicator_map.rs`다. 아래 경로·표면 설명은 2026-06-05 실행 증거의 역사적 문맥으로 읽는다.

## 1. 문서 목적

이 문서는 `/home/better0101/.codex/attachments/6477671b-27b1-4135-9267-850c223e8984/pasted-text.txt`에 담긴 Gemini 대화 내용을 바탕으로,
`open-trading-api`의 전략 엔진, 백테스터, 즉시실행, 워치봇에 공통으로 필요한 기능을 현재 코드 구조 위에서 어떻게 구현할지 정리한 계획 문서다.

핵심 목표는 다음 3가지다.

1. 3분봉/15분봉 중심의 단타·데이트레이딩 전략을 하드코딩이 아니라 재사용 가능한 지표와 규칙으로 구현한다.
2. 백테스트, 즉시실행, 워치봇이 같은 전략 정의를 공유하도록 유지한다.
3. 기존 전략/워치봇 동작을 깨지 않도록 additive 방식으로 확장한다.

## 구현 상태 스냅샷 (2026-06-06)

- 코드 기준 완료:
  - 공통 primitive
  - Builder risk/time window 확장
  - intraday preset / selector / watch-bot 연결
  - validation matrix / suite / pipeline / baseline / dashboard 자산
- 실행 증거 생성 완료:
  - executed suite report: `apps/open-trading-api/backtester/validation/reports/20260606T_doc_core_execute_r2`
  - executed baseline snapshot: `apps/open-trading-api/backtester/validation/baselines/20260606T_doc_core_execute_r2.json`
  - executed comparison artifact: `apps/open-trading-api/backtester/validation/comparisons/20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute.json`
  - document-core backtest smoke: 7 / 7 passed
  - document-core watch-bot invariant: 7 / 7 passed
- 참고 이력:
  - 첫 executed baseline `20260606T_doc_core_execute`는 backtest 4 passed / 3 failed 상태를 기록한 초기 증거다.
  - 두 번째 executed run `20260606T_doc_core_execute_r2`에서 watch-bot compile/codegen 회귀를 반영한 뒤 세 실패 전략(`orb_supercycle_trail_15m`, `rsi_ema_pullback_3m`, `vwap_compression_breakout_15m`)이 모두 `passed`로 올라왔다.
- 즉, 이 문서의 핵심 구현은 현재 코드와 회귀 가드뿐 아니라 실제 executed validation evidence 기준으로도 완료 상태다.

---

## 2. Gemini 대화에서 추출된 요구사항

### 2.1 3분봉 전략 아이디어

1. 거래량 동반 볼린저 밴드 돌파: 대표 preset `bb_volume_breakout_3m`
2. RSI + EMA 기반 눌림목 진입: 대표 preset `rsi_ema_pullback_3m`
3. 장 초반 첫 고가 기준 재돌파/정배열 전환: 대표 preset `opening_range_reclaim_3m`
4. MACD 오실레이터 다이버전스 반전: 대표 preset `macd_bull_divergence_3m`

### 2.2 15분봉 전략 아이디어

1. VWAP 위 대칭 수렴 후 돌파: 대표 preset `vwap_compression_breakout_15m`
2. 20이평 지지 + 스토캐스틱 슬로우 골든크로스: 대표 preset `ma20_stoch_pullback_15m`
3. ORB(Opening Range Breakout) 변형: 대표 preset `orb_supercycle_trail_15m`

### 2.3 공통 리스크/운용 요구

1. 실시간 미완성 봉이 아니라 `완성된 직전 봉` 기준으로 신호를 계산해야 한다.
   - 현재 증명 anchor: `test_intraday_document_watchbot_execution_coverage.py`의 `completed bar only evaluation`
2. 수수료/세금/슬리피지를 백테스트와 워치봇에서 같은 의미로 반영해야 한다.
   - 현재 증명 anchor: `test_intraday_execution_manifest.py`, `test_watchbot_invariant_runner.py`
3. 단순 RSI/스토캐스틱 과열 매도로 슈퍼사이클 구간을 너무 일찍 놓치지 않도록 해야 한다.
   - 현재 증명 anchor: `test_intraday_document_watchbot_execution_coverage.py`의 `plain take-profit remains inhibited after adaptive trail activation`, `test_intraday_document_missing_feature_gap_coverage.py`의 `supercycle_regime`
4. 과열 구간에서는 고정 익절보다 추세 추종형 청산으로 스위칭할 수 있어야 한다.
   - 현재 증명 anchor: `test_intraday_document_watchbot_execution_coverage.py`의 `plain take-profit remains inhibited after adaptive trail activation`, `test_intraday_document_missing_feature_gap_coverage.py`의 `adaptive_exit`
5. 15분봉 진입 시 일봉 필터 같은 상위 타임프레임 필터를 걸 수 있어야 한다.
   - 현재 증명 anchor: `test_intraday_document_missing_feature_gap_coverage.py`의 `higher_tf_rsi_regime`
6. 특정 시각 이후 신규 진입 금지, 장 종료 전 강제 청산 같은 시간 규칙이 필요하다.
   - 현재 증명 anchor: `test_intraday_document_watchbot_execution_coverage.py`의 `time_window_guard mirrors watchbot time window`, `test_intraday_execution_manifest.py`의 `time_window_guard`

---

## 3. 현재 코드 기준 현황 요약

### 3.1 이미 지원되는 타임프레임

현재 전략/워치봇/백테스터에는 이미 다음 주기가 연결돼 있다.

- `3m`, `5m`, `10m`, `15m`, `30m`, `120m`, `240m`, `1d`, `1w`, `1mo`, `1y`
- 현재 증명 anchor:
  - `apps/open-trading-api/core-engine-rust/src/main.rs`
  - `apps/open-trading-api/core-engine-rust/src/backtester/mod.rs`
  - `apps/open-trading-api/strategy_builder/frontend/src/lib/markets/strategy-timeframes.ts`
  - `apps/open-trading-api/backtester/lean_backend/schemas.py`
  - `apps/open-trading-api/backtester/lean_backend/service.py`
- 근거:
  - `apps/open-trading-api/core-engine-rust/src/main.rs`
  - `apps/open-trading-api/core-engine-rust/src/backtester/mod.rs`
  - `apps/open-trading-api/strategy_builder/frontend/src/lib/markets/strategy-timeframes.ts`
  - `apps/open-trading-api/backtester/lean_backend/schemas.py`
  - `apps/open-trading-api/backtester/lean_backend/service.py`

즉, 이번 계획의 초점은 주기 추가보다 `주기 위에서 어떤 전략 primitive를 제공할지`에 있다.

### 3.2 이미 런타임에 있는 핵심 지표

현재 Rust 전략 런타임과 DSL에는 이미 다음 계열이 있다.

- `bollinger`
- `rsi`
- `ema`, `sma`
- `macd`
- `stochastic`
- `atr`
- `vwap`
- `highest_high`, `lowest_low`, `high_pullback_level`, `low_rebound_level`, `recent_extrema_band`
- 현재 증명 anchor:
  - `apps/open-trading-api/core-engine-rust/src/strategy.rs`
  - `apps/open-trading-api/core-engine-rust/src/indicators.rs`
  - `apps/open-trading-api/core-engine-rust/src/dsl.rs`
- 근거:
  - `apps/open-trading-api/core-engine-rust/src/strategy.rs`
  - `apps/open-trading-api/core-engine-rust/src/indicators.rs`
  - `apps/open-trading-api/core-engine-rust/src/dsl.rs`

즉, Gemini 대화에서 나온 전략 중 절반 정도는 이미 있는 지표를 조합하는 것만으로도 구현 가능하다.

### 3.3 이미 있는 리스크 표현

현재 YAML/Builder 리스크 모델은 아래 3가지를 가진다.

- `stop_loss`
- `take_profit`
- `trailing_stop`
- 현재 증명 anchor:
  - `test_intraday_document_risk_and_watchbot_settings_coverage.py`
- 근거:
  - `apps/open-trading-api/core-engine-rust/src/parser.rs`
  - `apps/open-trading-api/strategy_builder/frontend/src/types/builder.ts`

즉, 고정 손절/익절/트레일링의 기초 골격은 이미 있다. 다만 `슈퍼사이클에서 일반 익절을 무시하고 trailing으로 전환` 같은 조건부 모드 전환은 아직 없다.

### 3.4 워치봇에 이미 있는 실행 설정

현재 워치봇에는 아래 설정이 있다.

- `signal_timeframe`
- `quantity_per_trade`
- `position_limit_basis`
- `position_limit_amount`
- `position_limit_ratio_pct`
- `cooldown_seconds`
- `auto_sell`
- 현재 증명 anchor:
  - `test_intraday_document_risk_and_watchbot_settings_coverage.py`
- 근거:
  - `apps/open-trading-api/core-engine-rust/src/watch_bot/model.rs`
  - `apps/open-trading-api/core-engine-rust/src/watch_bot/evaluation.rs`
  - `apps/open-trading-api/strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`

즉, 워치봇은 이미 주기·수량·한도·쿨다운은 있지만,
`장 초반 ORB`, `N시 이후 신규진입 금지`, `장 마감 강제 청산`, `상위 타임프레임 필터`, `슈퍼사이클 모드`는 아직 별도 설정이 없다.

---

## 4. 현재 구조에서 비어 있는 핵심 기능

Gemini 대화의 전략을 현재 엔진에 그대로 넣기 어려운 이유는 아래 primitive가 비어 있기 때문이다.

### 4.1 거래량 상대화 primitive 부족

필요 기능:

- 최근 N봉 평균 거래량
- 현재 거래량 / 평균 거래량 비율
- 거래량 급증 여부

현재 상태:

- 빌더 카탈로그는 volume 카테고리가 있지만, Rust 전략 런타임 기준으로 `거래량 급증`을 직접 표현하는 전용 primitive는 부족하다.
- `볼린저 돌파 + 평균 거래량의 200~300%` 같은 조건을 깔끔하게 쓰기 어렵다.

### 4.2 Opening Range / 장중 시간 윈도우 primitive 부족

필요 기능:

- 첫 3분봉 또는 첫 15분봉의 고가/저가/중심값 저장
- 특정 시각 전후의 신규 진입 허용/차단
- 장 종료 전 강제 청산

현재 상태:

- 워치봇 설정에는 장중 시간 규칙이 없다.
- 전략 DSL에도 `09:00~09:15 opening range` 같은 세션 기반 참조가 없다.

### 4.3 다이버전스 primitive 부족

필요 기능:

- 가격 저점은 낮아지는데 오실레이터 저점은 높아지는 상승 다이버전스
- 가격 고점은 높아지는데 오실레이터 고점은 낮아지는 하락 다이버전스

현재 상태:

- `macd`, `rsi`, `stochastic` 자체는 있으나 `pivot 기반 divergence 판정`은 없다.
- 사용자가 조건 빌더에서 다이버전스를 직접 조립하기도 어렵다.

### 4.4 슈퍼사이클/강추세 구간의 exit override 부족

필요 기능:

- RSI가 높다고 바로 익절하지 않고, 강한 추세 구간에서는 매도 억제
- 일정 수익률 또는 특정 regime 진입 시 trailing mode로 전환
- RSI bull range(예: 최근 N봉 RSI 저점이 40 위) 같은 regime 판단

현재 상태:

- `stop_loss/take_profit/trailing_stop`는 있으나, `조건부 익절 억제`와 `regime switch`는 없다.

### 4.5 다중 타임프레임(MTF) 필터 부족

필요 기능:

- 15분봉 진입, 일봉 필터
- 3분봉 진입, 15분봉 추세 필터

현재 상태:

- `signal_timeframe`는 하나만 선택한다.
- 상위 주기를 별도 필터로 같이 계산하는 구조는 아직 없다.

---

## 5. 구현 원칙

### 5.1 전략 하나를 하드코딩하지 않는다

이번 대화에서 나온 전략 이름을 그대로 하드코딩하는 대신, 아래처럼 `재사용 가능한 primitive`를 먼저 만든다.

- volume ratio
- opening range
- divergence
- regime filter
- time window
- adaptive exit

그 다음 이 primitive를 조합해 3분봉/15분봉 preset을 만든다.

### 5.2 기존 Builder/YAML/WatchBot와 호환되게 확장한다

- 기존 `entry/exit/risk` 구조를 최대한 유지한다.
- 새 필드는 optional로 추가한다.
- 기존 전략 문서는 수정 없이 계속 동작해야 한다.
- 현재 증명 anchor:
  - `test_intraday_document_builder_yaml_coverage.py`의 `extended_risk_round_trip`, `preset_yaml_validation`

### 5.3 완성 봉 기준을 강제한다

- 현재 증명 anchor:
  - `test_intraday_document_watchbot_execution_coverage.py`의 `completed bar only evaluation`, `no duplicate same-bar order`

Gemini 대화의 핵심 경고였던 `미완성 봉으로 주문 반복` 문제는
전략/즉시실행/워치봇 공통 invariant로 박아야 한다.

즉:

- 전략 계산 기준은 직전 완료 봉
- 동일 완료 봉에서 동일 신호 재주문 금지
- watch-bot은 `bar lock` 또는 `last_signal_bucket`를 저장

### 5.4 백테스트/즉시실행/워치봇 의미를 통일한다

같은 preset 전략은 아래 세 경로에서 의미가 같아야 한다.

1. Backtester
2. Execute page
3. Watch-bot

즉, `indicator catalog`, `risk schema`, `time window`, `supercycle override`를 가능한 한 같은 문서와 같은 데이터 구조로 표현해야 한다.

- 현재 증명 anchor:
  - `test_intraday_document_smoke_set_end_to_end.py`
  - `test_intraday_timeframe_consistency.py`
  - `test_intraday_template_metadata_coverage.py`

---

## 6. 구현해야 할 공통 primitive 설계

- 현재 증명 anchor:
  - `test_intraday_document_primitive_plan_coverage.py`
  - `test_intraday_document_missing_feature_gap_coverage.py`
  - `test_intraday_document_phase12_foundation_suite_alignment.py`
  - `test_intraday_document_phase12_foundation_suite_alignment.py`

## 6.1 거래량 계열

### A. `volume_sma`

목적:

- 최근 N봉 평균 거래량 계산

예상 파라미터:

- `period`

출력:

- `value`

### B. `volume_ratio`

목적:

- 현재 거래량이 최근 평균의 몇 배인지 계산

예상 파라미터:

- `period`
- `offset_bars` (기본 1, 완성봉 기준)

출력:

- `value`

활용 예:

- `volume_ratio(5) >= 2.0`
- `volume_ratio(10) >= 3.0`

### C. `volume_spike`

목적:

- 거래량 급증 여부를 bool-like 조건으로 쉽게 만들기

예상 파라미터:

- `period`
- `threshold_ratio`

출력:

- `value`

비고:

- 현재는 Builder에서도 `volume_spike`를 직접 노출하고 있고, Rust runtime에서도 `volume_spike` helper를 바로 평가한다.
- 현재는 Lean validator/codegen 경로와 실제 `volume_spike_*` preset family에서도 `volume_spike_gate` helper로 직접 사용한다.
- proof anchor:
  - `strategy_builder/frontend/src/lib/builder/constants.ts`
  - `backtester/kis_backtest/core/indicator.py`
  - `backtester/kis_backtest/codegen/validator.py`
  - `backtester/kis_backtest/codegen/generator.py`
  - `core-engine-rust/src/indicators.rs`
  - `core-engine-rust/src/dsl.rs`
  - `core-engine-rust/src/strategy.rs`
  - `backtester/templates/volume_spike_reclaim_3m.kis.yaml`
  - `backtester/templates/higher_tf_volume_spike_reclaim_3m.kis.yaml`
  - `backtester/validation/intraday_preset_matrix.json`
  - `test_intraday_document_volume_spike_helper_alignment.py`
  - `test_intraday_document_volume_spike_execution_surface.py`

## 6.2 세션/Opening Range 계열

### A. `opening_range`

목적:

- 장 시작 후 N분의 고가/저가/중심값 기록

예상 파라미터:

- `window_minutes`
- `session_start_hhmm`
- `market` 또는 `calendar_kind`

출력:

- `high`
- `low`
- `mid`
- `range_pct`

활용 예:

- `close cross_above opening_range.high`
- `close < opening_range.mid`

비고:

- 현재는 Builder catalog에서 `opening_range`를 단일 primitive로 노출하고, Rust runtime에서는 `opening_range_high / low / mid / range_pct` 출력으로 평가한다.
- Lean validator/codegen과 실제 `opening_range_reclaim_*` / `higher_tf_orb_*_reclaim_*` preset family도 이 output surface를 직접 사용한다.
- proof anchor:
  - `strategy_builder/frontend/src/lib/builder/constants.ts`
  - `backtester/kis_backtest/core/indicator.py`
  - `backtester/kis_backtest/codegen/validator.py`
  - `backtester/kis_backtest/codegen/generator.py`
  - `core-engine-rust/src/indicators.rs`
  - `core-engine-rust/src/dsl.rs`
  - `core-engine-rust/src/strategy.rs`
  - `backtester/templates/opening_range_reclaim_3m.kis.yaml`
  - `backtester/templates/higher_tf_orb_atr_trail_reclaim_3m.kis.yaml`
  - `backtester/validation/intraday_preset_matrix.json`
  - `test_intraday_document_opening_range_execution_surface.py`

### B. `time_window_guard`

목적:

- 특정 시각 이전/이후 신규 진입 허용/차단

Builder risk가 아니라 watch-bot/job rule에 더 가깝다.

예상 필드:

- `allow_entry_after`
- `allow_entry_before`
- `force_exit_at`
- `allow_overnight`

비고:

- 현재는 Builder catalog에서 `time_window_guard`를 단일 primitive로 노출하고, Rust runtime에서는 `allow_entry / force_exit / overnight_allowed` 출력으로 평가한다.
- watch-bot 모델과 실행 루프도 같은 시간 규칙 필드를 공유하며, Lean validator/codegen과 실제 intraday preset family는 `session_gate` helper alias로 이를 재사용한다.
- proof anchor:
  - `strategy_builder/frontend/src/lib/builder/constants.ts`
  - `backtester/kis_backtest/core/indicator.py`
  - `backtester/kis_backtest/codegen/validator.py`
  - `backtester/kis_backtest/codegen/generator.py`
  - `core-engine-rust/src/indicators.rs`
  - `core-engine-rust/src/dsl.rs`
  - `core-engine-rust/src/strategy.rs`
  - `core-engine-rust/src/watch_bot/model.rs`
  - `core-engine-rust/src/watch_bot/evaluation.rs`
  - `backtester/templates/vwap_compression_breakout_15m.kis.yaml`
  - `backtester/templates/orb_supercycle_trail_15m.kis.yaml`
  - `backtester/templates/higher_tf_orb_atr_trail_reclaim_3m.kis.yaml`
  - `backtester/validation/intraday_preset_matrix.json`
  - `test_intraday_document_watchbot_execution_coverage.py`
  - `test_intraday_document_time_window_guard_execution_surface.py`

## 6.3 divergence 계열

### A. `macd_divergence`

목적:

- MACD 히스토그램 또는 라인 기반 상승/하락 다이버전스 판정

예상 파라미터:

- `lookback_bars`
- `pivot_window`
- `kind` = `bullish` | `bearish`
- `source` = `histogram` | `line`
- `min_separation_bars`

출력:

- `detected`
- `strength`

비고:

- 현재는 Builder catalog에서 `macd_divergence`를 단일 primitive로 노출하고, Rust runtime에서는 `macd_divergence_bull / macd_divergence_bear` 출력 계열로 평가한다.
- Lean validator/codegen과 실제 `macd_bull_divergence_*` preset family는 `macd_div` helper alias로 이를 재사용하고, divergence 3종 중 MACD 축의 대표 primitive 역할을 맡고 있다.
- proof anchor:
  - `strategy_builder/frontend/src/lib/builder/constants.ts`
  - `backtester/kis_backtest/core/indicator.py`
  - `backtester/kis_backtest/codegen/validator.py`
  - `backtester/kis_backtest/codegen/generator.py`
  - `core-engine-rust/src/indicators.rs`
  - `core-engine-rust/src/dsl.rs`
  - `core-engine-rust/src/strategy.rs`
  - `backtester/templates/macd_bull_divergence_3m.kis.yaml`
  - `backtester/templates/higher_tf_macd_bull_divergence_atr_trail_3m.kis.yaml`
  - `backtester/validation/intraday_preset_matrix.json`
  - `test_intraday_document_macd_divergence_execution_surface.py`

### B. `rsi_divergence`

용도는 위와 동일하되 RSI 기반.

비고:

- 현재는 Builder catalog에서 `rsi_divergence`를 단일 primitive로 노출하고, Rust runtime에서는 `rsi_divergence_bull / rsi_divergence_bear` 출력 계열로 평가한다.
- Lean validator/codegen과 실제 `rsi_bull_divergence_*` preset family는 `rsi_div` helper alias로 이를 재사용한다.
- proof anchor:
  - `strategy_builder/frontend/src/lib/builder/constants.ts`
  - `backtester/kis_backtest/core/indicator.py`
  - `backtester/kis_backtest/codegen/validator.py`
  - `backtester/kis_backtest/codegen/generator.py`
  - `core-engine-rust/src/indicators.rs`
  - `core-engine-rust/src/dsl.rs`
  - `core-engine-rust/src/strategy.rs`
  - `backtester/templates/rsi_bull_divergence_3m.kis.yaml`
  - `backtester/templates/higher_tf_rsi_bull_divergence_atr_trail_3m.kis.yaml`
  - `backtester/validation/intraday_preset_matrix.json`
  - `test_intraday_document_secondary_divergence_execution_surface.py`

### C. `stochastic_divergence`

용도는 위와 동일하되 stochastic %D pivot 기반.

비고:

- 현재는 Builder catalog에서 `stochastic_divergence`를 단일 primitive로 노출하고, Rust runtime에서는 `stochastic_divergence_bull / stochastic_divergence_bear` 출력 계열로 평가한다.
- Lean validator/codegen과 실제 `stoch_bull_divergence_*` preset family는 `stoch_div` helper alias로 이를 재사용한다.
- proof anchor:
  - `strategy_builder/frontend/src/lib/builder/constants.ts`
  - `backtester/kis_backtest/core/indicator.py`
  - `backtester/kis_backtest/codegen/validator.py`
  - `backtester/kis_backtest/codegen/generator.py`
  - `core-engine-rust/src/indicators.rs`
  - `core-engine-rust/src/dsl.rs`
  - `core-engine-rust/src/strategy.rs`
  - `backtester/templates/stoch_bull_divergence_3m.kis.yaml`
  - `backtester/templates/higher_tf_stoch_bull_divergence_atr_trail_3m.kis.yaml`
  - `backtester/validation/intraday_preset_matrix.json`
  - `test_intraday_document_secondary_divergence_execution_surface.py`

## 6.4 regime / supercycle 계열

### A. `rsi_regime`

목적:

- 최근 N봉 동안 RSI 저점이 특정 바닥 이상인지 판단
- 앤드류 카드웰식 bull range를 근사

예상 파라미터:

- `period`
- `lookback_bars`
- `floor`
- `ceiling`

출력:

- `floor_ok`
- `ceiling_ok`
- `bull_range`

비고:

- 현재는 Builder catalog에서 `rsi_regime`를 단일 primitive로 노출하고, Rust runtime에서는 `bull / bear / floor_ok / ceiling_ok / bull_range` 출력 계열로 평가한다.
- Lean validator/codegen과 실제 `rsi_bull_regime_*` preset family는 `rsi_regime_state` helper alias로 이를 재사용한다.
- proof anchor:
  - `strategy_builder/frontend/src/lib/builder/constants.ts`
  - `backtester/kis_backtest/core/indicator.py`
  - `backtester/kis_backtest/codegen/validator.py`
  - `backtester/kis_backtest/codegen/generator.py`
  - `core-engine-rust/src/indicators.rs`
  - `core-engine-rust/src/dsl.rs`
  - `core-engine-rust/src/strategy.rs`
  - `backtester/templates/rsi_bull_regime_trail_15m.kis.yaml`
  - `backtester/templates/higher_tf_rsi_bull_regime_atr_trail_15m.kis.yaml`
  - `backtester/validation/intraday_preset_matrix.json`
  - `test_intraday_document_regime_execution_surface.py`

### B. `supercycle_regime`

목적:

- 강추세 여부를 단일 regime flag로 제공

입력 조합 예:

- `rsi_regime.bull_range`
- `ema_slope`
- `atr_expansion`
- `volume_ratio`

출력:

- `active`
- `score`

비고:

- 현재는 Builder catalog에서 `supercycle_regime`를 단일 primitive로 노출하고, Rust runtime에서는 `active / score` 출력 계열로 평가한다.
- Lean validator/codegen과 실제 `*_supercycle_trail_*` preset family는 `supercycle` helper alias로 이를 재사용한다.
- proof anchor:
  - `strategy_builder/frontend/src/lib/builder/constants.ts`
  - `backtester/kis_backtest/core/indicator.py`
  - `backtester/kis_backtest/codegen/validator.py`
  - `backtester/kis_backtest/codegen/generator.py`
  - `core-engine-rust/src/indicators.rs`
  - `core-engine-rust/src/dsl.rs`
  - `core-engine-rust/src/strategy.rs`
  - `backtester/templates/opening_range_supercycle_trail_15m.kis.yaml`
  - `backtester/templates/higher_tf_opening_range_supercycle_trail_15m.kis.yaml`
  - `backtester/validation/intraday_preset_matrix.json`
  - `test_intraday_document_regime_execution_surface.py`

비고:

- 첫 버전은 완전한 AI 모델이 아니라 규칙 조합형 regime detector로 간다.

## 6.5 adaptive exit 계열

### A. `trail_activation_rule`

목적:

- 일정 수익 도달 시 trailing stop 모드로 전환

예상 필드:

- `activate_after_profit_pct`
- `trail_reference` = `price_pct` | `ema` | `psar` | `atr`
- `trail_value`

### B. `exit_inhibit_rule`

목적:

- supercycle regime일 때 일반 과열 매도 조건을 무시

예상 필드:

- `ignore_exit_when_regime` = `supercycle`
- `allow_exit_if` = `divergence` | `trail_break` | `time_stop`

### C. `adaptive_exit`

목적:

- `trail_activation_rule`과 `exit_inhibit_rule`을 하나의 reusable primitive로 묶어 강세 보호 모드, trailing level, 과열 청산, 일반 익절 억제를 함께 계산한다.

비고:

- 현재는 Builder catalog에서 `adaptive_exit`를 단일 primitive로 노출하고, Rust runtime에서는 `trail_level / inhibit_exit / allow_exit / overheat_exit / bull_mode / trail_pct` 출력 계열로 평가한다.
- Lean validator/codegen과 실제 `adaptive_exit_regime_*` 및 `vwap_adaptive_exit_regime_*` preset family는 `adaptive_guard` helper alias로 이를 재사용한다.
- 문서 12.3의 `adaptive trail activation 이후 일반 take-profit 억제` 실행 요구도 이 primitive와 직접 연결돼 있다.
- proof anchor:
  - `strategy_builder/frontend/src/lib/builder/constants.ts`
  - `backtester/kis_backtest/core/indicator.py`
  - `backtester/kis_backtest/codegen/validator.py`
  - `backtester/kis_backtest/codegen/generator.py`
  - `core-engine-rust/src/indicators.rs`
  - `core-engine-rust/src/dsl.rs`
  - `core-engine-rust/src/strategy.rs`
  - `backtester/templates/higher_tf_adaptive_exit_regime_15m.kis.yaml`
  - `backtester/templates/vwap_adaptive_exit_regime_15m.kis.yaml`
  - `backtester/validation/intraday_preset_matrix.json`
  - `test_intraday_document_watchbot_execution_coverage.py`
  - `test_intraday_document_adaptive_exit_execution_surface.py`

---

## 7. 현재 시스템에 맞는 전략 템플릿 설계

아래 전략은 `하드코딩 전략 클래스`보다는 `.kis.yaml preset + shared primitive` 조합으로 구현하는 것을 우선한다.

## 7.1 3분봉 거래량 볼린저 돌파

- 대표 preset: `bb_volume_breakout_3m`
- proof anchor:
  - `backtester/templates/bb_volume_breakout_3m.kis.yaml`
  - `strategy_builder/frontend/src/components/execute/StrategySelector.tsx`
  - `strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`
  - `backtester/validation/intraday_preset_matrix.json`
  - `backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`
  - `test_intraday_document_strategy_section_execution_surface.py`

구성:

- 지표:
  - `bollinger`
  - `volume_ratio`
  - `atr` optional
- 진입:
  - `close cross_above bb_upper`
  - `volume_ratio >= 2.0~3.0`
- 청산:
  - `close cross_below bb_middle` 또는
  - 고정 손절 + trailing

필수 새 primitive:

- `volume_ratio`

## 7.2 3분봉 RSI + EMA 눌림목

- 대표 preset: `rsi_ema_pullback_3m`
- proof anchor:
  - `backtester/templates/rsi_ema_pullback_3m.kis.yaml`
  - `strategy_builder/frontend/src/components/execute/StrategySelector.tsx`
  - `strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`
  - `backtester/validation/intraday_preset_matrix.json`
  - `backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`
  - `test_intraday_document_mid_strategy_sections_execution_surface.py`

구성:

- 지표:
  - `ema(20)`, `ema(60 or 120)`
  - `rsi(9)`
  - optional `ema_distance_pct`
- 진입:
  - 상위 EMA 위
  - RSI 회복 또는 EMA 지지 반등
- 청산:
  - RSI 과열 후 꺾임
  - 장기 EMA 하향 이탈

필수 새 primitive:

- 없어도 1차 구현 가능
- 다만 `ema_distance_pct`가 있으면 UX가 좋아진다.

## 7.3 3분봉 장초 ORB + 정배열 전환

- 대표 preset: `opening_range_reclaim_3m`
- proof anchor:
  - `backtester/templates/opening_range_reclaim_3m.kis.yaml`
  - `strategy_builder/frontend/src/components/execute/StrategySelector.tsx`
  - `strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`
  - `backtester/validation/intraday_preset_matrix.json`
  - `backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`
  - `test_intraday_document_opening_range_strategy_section_execution_surface.py`

구성:

- 지표:
  - `opening_range`
  - `ema(3)`, `ema(5)`, `ema(10)`
  - `volume_ratio`
- 진입:
  - opening range 고가 재돌파
  - EMA 정배열
  - 거래량 동반
- 청산:
  - 5EMA 또는 10EMA 종가 이탈

필수 새 primitive:

- `opening_range`
- `volume_ratio`

## 7.4 3분봉 MACD divergence reversal

- 대표 preset: `macd_bull_divergence_3m`
- proof anchor:
  - `backtester/templates/macd_bull_divergence_3m.kis.yaml`
  - `strategy_builder/frontend/src/components/execute/StrategySelector.tsx`
  - `strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`
  - `backtester/validation/intraday_preset_matrix.json`
  - `backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`
  - `test_intraday_document_macd_strategy_section_execution_surface.py`

구성:

- 지표:
  - `macd`
  - `macd_divergence`
- 진입:
  - bullish divergence + MACD positive turn
- 청산:
  - bearish divergence 또는 trailing

필수 새 primitive:

- `macd_divergence`

## 7.5 15분봉 VWAP + 수렴 돌파

- 대표 preset: `vwap_compression_breakout_15m`
- proof anchor:
  - `backtester/templates/vwap_compression_breakout_15m.kis.yaml`
  - `strategy_builder/frontend/src/components/execute/StrategySelector.tsx`
  - `strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`
  - `backtester/validation/intraday_preset_matrix.json`
  - `backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`
  - `test_intraday_document_mid_strategy_sections_execution_surface.py`

구성:

- 지표:
  - `vwap`
  - `atr`
  - optional `contraction_range`
  - `volume_ratio`
- 진입:
  - VWAP 위
  - 최근 박스 폭 축소
  - 상단 돌파 + 거래량 증가
- 청산:
  - VWAP 이탈 또는 ATR 기반 목표/트레일

필수 새 primitive:

- `volume_ratio`
- `contraction_range` 또는 simpler한 `range_compression`

비고:

- “대칭 삼각수렴”을 그대로 패턴 인식하기보다,
  `최근 고저 폭 감소`라는 수치형 primitive로 푸는 쪽이 더 안전하다.

## 7.6 15분봉 20이평 지지 + 스토캐스틱 슬로우

- 대표 preset: `ma20_stoch_pullback_15m`
- proof anchor:
  - `backtester/templates/ma20_stoch_pullback_15m.kis.yaml`
  - `strategy_builder/frontend/src/components/execute/StrategySelector.tsx`
  - `strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`
  - `backtester/validation/intraday_preset_matrix.json`
  - `backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`
  - `test_intraday_document_remaining_strategy_sections_execution_surface.py`

구성:

- 지표:
  - `sma/ema(20)`
  - `stochastic`
  - optional `disparity`
- 진입:
  - 20이평 우상향
  - 가격이 20이평 근처로 눌림
  - 스토캐스틱 골든크로스
- 청산:
  - 스토캐스틱 과열 데드크로스
  - 20이평 장대음봉 이탈

필수 새 primitive:

- 거의 없음
- 이미 있는 지표 조합으로 1차 구현 가능

## 7.7 15분봉 ORB + 슈퍼사이클 trailing

- 대표 preset: `orb_supercycle_trail_15m`
- proof anchor:
  - `backtester/templates/orb_supercycle_trail_15m.kis.yaml`
  - `strategy_builder/frontend/src/components/execute/StrategySelector.tsx`
  - `strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`
  - `backtester/validation/intraday_preset_matrix.json`
  - `backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`
  - `test_intraday_document_remaining_strategy_sections_execution_surface.py`

구성:

- 지표:
  - `opening_range`
  - `supercycle_regime`
  - `trailing_stop`
  - optional `psar`
- 진입:
  - 첫 15분봉 고가 돌파
- 청산:
  - 초반엔 손절/기본 트레일
  - supercycle이면 과열 매도 억제 후 trailing only

필수 새 primitive:

- `opening_range`
- `supercycle_regime`
- `adaptive exit rule`

---

## 8. 워치봇 기능 확장 계획

## 8.1 완료 봉 기준 실행 잠금

워치봇은 반드시 `동일 완료 봉에 중복 주문`을 막아야 한다.

- 현재 증명 anchor:
  - `test_intraday_document_watchbot_execution_coverage.py`의 `completed bar only evaluation`, `no duplicate same-bar order`

추가 상태 예:

- `last_signal_bucket_ts`
- `last_entry_bucket_ts`
- `last_exit_bucket_ts`

수정 대상:

- `apps/open-trading-api/core-engine-rust/src/watch_bot/model.rs`
- `apps/open-trading-api/core-engine-rust/src/watch_bot/evaluation.rs`

## 8.2 시간 규칙 추가

워치봇 job config에 아래를 추가한다.

- 현재 증명 anchor:
  - `test_intraday_document_watchbot_execution_coverage.py`의 `time_window_guard mirrors watchbot time window`, `allow_overnight false requires force_exit_at_hhmm`

- `allow_entry_after_hhmm`
- `allow_entry_before_hhmm`
- `force_exit_at_hhmm`
- `allow_overnight`

수정 대상:

- `apps/open-trading-api/core-engine-rust/src/watch_bot/model.rs`
- `apps/open-trading-api/strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`
- `apps/open-trading-api/core-engine-rust/src/watch_bot/evaluation.rs`

## 8.3 상위 타임프레임 필터 추가

- 현재 증명 anchor:
  - `test_intraday_document_missing_feature_gap_coverage.py`의 `higher_tf_rsi_regime`

예시:

- 실행 주기: `3m`
- 필터 주기: `1d`

추가 필드 예:

- `filter_timeframe`
- `filter_builder_state` 또는
- 전략 내부 `higher_timeframe_filter` 블록

1차 권장안:

- 전략 문서에 MTF filter block을 넣기보다,
  builder에서 `filter timeframe`을 선택하면 내부적으로 같은 strategy를 두 번 계산하는 구조는 피한다.
- 대신 새로운 indicator가 `higher_tf_ema`, `higher_tf_rsi_regime`처럼 higher timeframe 값을 참조하도록 설계하는 방향이 더 안정적이다.

## 8.4 추세 추종형 청산 상태 저장

워치봇은 live/dry-run 모두에서 다음 값을 저장할 수 있어야 한다.

- 현재 증명 anchor:
  - `test_intraday_document_watchbot_execution_coverage.py`의 `adaptive trail state is persisted`, `regime state is persisted`

- 진입 후 최고가/최저가
- trailing 활성화 여부
- 현재 regime (`normal`, `supercycle`)
- opening range snapshot

수정 대상:

- `apps/open-trading-api/core-engine-rust/src/watch_bot/model.rs`
- `apps/open-trading-api/core-engine-rust/src/watch_bot/evaluation.rs`
- 필요 시 `watch_bot/persistence` 관련 파일

---

## 9. Builder / 프런트 계획

## 9.1 Indicator Catalog 추가

- 현재 증명 anchor:
  - `test_intraday_document_core_coverage.py`의 `DOC_CORE_INDICATOR_IDS`
  - `test_intraday_document_primitive_plan_coverage.py`

수정 대상:

- `apps/open-trading-api/strategy_builder/frontend/src/lib/builder/constants.ts`
- `apps/open-trading-api/strategy_builder/frontend/src/types/builder.ts`
- `apps/open-trading-api/strategy_builder/frontend/src/components/builder/IndicatorSelector.tsx`

추가할 지표 후보:

- `volume_ratio`
- `volume_sma`
- `opening_range`
- `macd_divergence`
- `rsi_regime`
- `supercycle_regime`
- `ema_distance_pct`
- `range_compression`
- optional `psar`

## 9.2 Risk UI 확장

현재 리스크는 고정 손절/익절/트레일만 있다.

- 현재 증명 anchor:
  - `test_intraday_document_core_coverage.py`의 `timeStop`, `entryWindow`, `adaptiveExit`, `regimeGuard`
  - `test_intraday_document_builder_yaml_coverage.py`의 `extended_risk_round_trip`

추가가 필요한 항목:

- trailing activation profit
- regime-based exit inhibit
- force exit time
- no new entry after time

즉, `RiskManagement`는 아래처럼 확장될 가능성이 높다.

- `timeStop`
- `entryWindow`
- `adaptiveExit`
- `regimeGuard`

수정 대상:

- `apps/open-trading-api/strategy_builder/frontend/src/types/builder.ts`
- 관련 risk editor component
- YAML import/export 경로

## 9.3 Preset 전략 추가

현재 indicator primitive만 추가하고 끝내면 사용자 체감이 약하다.

- 현재 증명 anchor:
  - `test_intraday_document_template_design_mapping.py`
  - `test_intraday_document_core_surface_coverage.py`
  - `test_intraday_surface_id_uniqueness.py`

따라서 아래 preset을 함께 넣는다.

- `3m_bb_volume_breakout` -> `bb_volume_breakout_3m`
- `3m_rsi_ema_pullback` -> `rsi_ema_pullback_3m`
- `3m_opening_range_reclaim` -> `opening_range_reclaim_3m`
- `3m_macd_divergence_reversal` -> `macd_bull_divergence_3m`
- `15m_vwap_compression_breakout` -> `vwap_compression_breakout_15m`
- `15m_ma20_stoch_pullback` -> `ma20_stoch_pullback_15m`
- `15m_orb_supercycle_trail` -> `orb_supercycle_trail_15m`

위 preset은 다음 경로에 추가하는 것이 자연스럽다.

- `apps/open-trading-api/backtester/templates/*.kis.yaml`

필요 시 execute/watch-bot selector 태그도 함께 보강한다.

---

## 10. 백테스터/코드젠 계획

### 10.1 Rust 전략 엔진

수정 대상:

- 현재 증명 anchor:
  - `test_intraday_document_primitive_plan_coverage.py`
  - `test_intraday_document_missing_feature_gap_coverage.py`

- `apps/open-trading-api/core-engine-rust/src/indicators.rs`
- `apps/open-trading-api/core-engine-rust/src/dsl.rs`
- `apps/open-trading-api/core-engine-rust/src/strategy.rs`
- `apps/open-trading-api/core-engine-rust/src/parser.rs`

할 일:

1. 신규 indicator 수학 구현
2. DSL function name 매핑 추가
3. builder indicator id → DSL expression 연결
4. risk/session/regime schema 확장

### 10.2 Lean / Backtester codegen

수정 대상:

- 현재 증명 anchor:
  - `test_intraday_document_primitive_plan_coverage.py`
  - `test_intraday_document_missing_feature_gap_coverage.py`

- `apps/open-trading-api/backtester/kis_backtest/codegen/validator.py`
- `apps/open-trading-api/backtester/kis_backtest/codegen/generator.py`
- 필요 시 `apps/open-trading-api/backtester/lean_backend/service.py`

할 일:

1. 신규 indicator schema 등록
2. generator에서 indicator update/condition 코드 생성
3. adaptive exit / time stop / regime switch codegen 연결
4. preset YAML validation 보강

비고:

- 현재 `recent_extrema_band`처럼 custom indicator를 이미 generator가 다루고 있으므로,
  새 primitive도 같은 패턴으로 넣는 것이 자연스럽다.

---

## 11. 구현 순서 제안

## Phase 1. 기반 primitive 추가

범위:

- `volume_ratio`
- `opening_range`
- `macd_divergence`
- `rsi_regime`
- optional `range_compression`

완료 기준:

- Rust strategy runtime + builder catalog + validator/generator에 공통으로 연결
- execute/backtest에서 사용 가능
- 현재 증명 anchor:
  - `test_intraday_document_primitive_plan_coverage.py`
  - `test_intraday_document_missing_feature_gap_coverage.py`

## Phase 2. 리스크/시간 규칙 확장

범위:

- `force_exit_at_hhmm`
- `allow_entry_before/after`
- `adaptiveExit`
- `supercycle exit inhibit`

완료 기준:

- YAML round-trip 가능
- watch-bot job config 저장/수정 가능
- 현재 증명 anchor:
  - `test_intraday_document_builder_yaml_coverage.py`
  - `test_intraday_document_risk_and_watchbot_settings_coverage.py`
  - `test_intraday_document_phase12_foundation_suite_alignment.py`

## Phase 3. 워치봇 실행 상태 확장

범위:

- completed-bar lock
- trailing activation state
- regime state
- opening range cache

완료 기준:

- 동일 완료 봉 중복 주문 방지
- time window / force exit 실제 동작
- 현재 증명 anchor:
  - `test_intraday_document_watchbot_execution_coverage.py`
  - `test_intraday_validation_dual_section_coverage.py`
  - `test_intraday_document_phase5_evidence_traceability.py`
  - `test_intraday_document_watchbot_phase5_traceability.py`
  - `test_intraday_document_phase3_watchbot_suite_alignment.py`

## Phase 4. 전략 preset 팩 제공

범위:

- 3분봉 4종
- 15분봉 3종
- supercycle trailing variant

완료 기준:

- 즉시실행과 워치봇에서 preset 선택 가능
- 백테스트 템플릿으로도 호출 가능
- 현재 증명 anchor:
  - `test_intraday_document_template_design_mapping.py`
  - `test_intraday_document_core_surface_coverage.py`
  - `test_intraday_template_surface_coverage.py`
  - `test_intraday_surface_id_uniqueness.py`
  - `test_intraday_watchbot_label_uniqueness.py`
  - `test_intraday_template_name_uniqueness.py`
  - `test_intraday_document_phase4_surface_quality_suite_alignment.py`

## Phase 5. 검증 및 회귀 방지
- 마지막 suite audit: `test_intraday_document_phase_and_section_suite_meta_inventory.py`
- validation section audit: `test_intraday_document_validation_section_suite_meta_inventory.py`
- completion audit: `test_intraday_document_completion_audit_meta_inventory.py`
- inventory audit: `test_intraday_document_inventory_audit_guard_alignment.py`
- inventory suite audit: `test_intraday_document_inventory_guard_suite_alignment.py`
- inventory document exposure audit: `test_intraday_document_proof_inventory_document_exposure.py`
- supporting proof exposure audit: `test_intraday_document_supporting_proof_inventory_document_exposure.py`
- proof inventory index: `test_intraday_document_proof_suite_inventory.py`
- proof anchor inventory alignment: `test_intraday_document_proof_anchor_inventory_alignment.py`
- phase suite inventory alignment: `test_intraday_document_phase_suite_anchor_inventory_alignment.py`
- proof anchor file existence: `test_intraday_document_proof_anchor_file_existence.py`
- supporting proof suite audit: `test_intraday_document_phase5_supporting_proof_suite_alignment.py`
- document proof suite audit: `test_intraday_document_phase5_document_proof_suite_alignment.py`
- supporting proof: `test_intraday_branch_family_coverage.py`
- supporting proof: `test_intraday_execution_manifest.py`
- supporting proof: `test_intraday_higher_tf_baseline_family_coverage.py`
- supporting proof: `test_intraday_higher_tf_alias_root_coverage.py`
- supporting proof: `test_intraday_variant_alias_root_coverage.py`
- supporting proof: `test_intraday_strategy_surface_coverage.py`
- supporting proof: `test_intraday_surface_id_uniqueness.py`
- supporting proof: `test_intraday_template_metadata_coverage.py`
- supporting proof: `test_intraday_template_name_uniqueness.py`
- supporting proof: `test_intraday_template_surface_coverage.py`
- supporting proof: `test_intraday_timeframe_consistency.py`
- supporting proof: `test_intraday_validation_matrix_coverage.py`
- supporting proof: `test_intraday_watchbot_label_uniqueness.py`
- supporting proof: `test_watchbot_invariant_runner.py`
- document proof: `test_intraday_document_adaptive_exit_execution_surface.py`
- document proof: `test_intraday_document_core_coverage.py`
- document proof: `test_intraday_document_core_surface_coverage.py`
- document proof: `test_intraday_document_higher_tf_anchor_traceability.py`
- document proof: `test_intraday_document_macd_divergence_execution_surface.py`
- document proof: `test_intraday_document_macd_strategy_section_execution_surface.py`
- document proof: `test_intraday_document_mid_strategy_sections_execution_surface.py`
- document proof: `test_intraday_document_missing_feature_gap_coverage.py`
- document proof: `test_intraday_document_opening_range_execution_surface.py`
- document proof: `test_intraday_document_opening_range_strategy_section_execution_surface.py`
- document proof: `test_intraday_document_phase12_foundation_suite_alignment.py`
- document proof: `test_intraday_document_phase3_watchbot_suite_alignment.py`
- document proof: `test_intraday_document_phase4_surface_quality_suite_alignment.py`
- document proof: `test_intraday_document_primitive_plan_coverage.py`
- document proof: `test_intraday_document_recommended_bundle_coverage.py`
- document proof: `test_intraday_document_recommended_bundle_to_higher_tf_traceability.py`
- document proof: `test_intraday_document_recommended_bundle_traceability.py`
- document proof: `test_intraday_document_regime_execution_surface.py`
- document proof: `test_intraday_document_remaining_strategy_sections_execution_surface.py`
- document proof: `test_intraday_document_representative_branch_coverage.py`
- document proof: `test_intraday_document_representative_higher_tf_branch_coverage.py`
- document proof: `test_intraday_document_representative_higher_tf_surface_coverage.py`
- document proof: `test_intraday_document_representative_root_to_higher_tf_mapping.py`
- document proof: `test_intraday_document_risk_and_watchbot_settings_coverage.py`
- document proof: `test_intraday_document_secondary_divergence_execution_surface.py`
- document proof: `test_intraday_document_strategy_section_execution_surface.py`
- document proof: `test_intraday_document_template_design_mapping.py`
- document proof: `test_intraday_document_time_window_guard_execution_surface.py`
- document proof: `test_intraday_document_volume_spike_execution_surface.py`
- document proof: `test_intraday_document_volume_spike_helper_alignment.py`
- document proof: `test_intraday_document_watchbot_phase5_traceability.py`
- cross-section audit: `test_intraday_document_alias_mapping.py`
- cross-section audit: `test_intraday_document_common_operational_requirements_mapping.py`
- cross-section audit: `test_intraday_document_compatibility_and_completed_bar_coverage.py`
- cross-section audit: `test_intraday_document_late_validation_suite_alignment.py`
- cross-section audit: `test_intraday_document_phase_and_validation_plan_coverage.py`
- cross-section audit: `test_intraday_document_primitive_execution_surface_suite_alignment.py`
- cross-section audit: `test_intraday_document_risk_judgment_alignment.py`
- cross-section audit: `test_intraday_document_section_13_to_14_traceability.py`
- cross-section audit: `test_intraday_document_shared_meaning_and_primitive_design_coverage.py`
- cross-section audit: `test_intraday_document_smoke_test_anchor_coverage.py`
- cross-section audit: `test_intraday_document_status_snapshot_alignment.py`
- cross-section audit: `test_intraday_document_strategy_idea_mapping.py`
- cross-section audit: `test_intraday_document_strategy_section_suite_alignment.py`
- cross-section audit: `test_intraday_document_timeframe_and_core_indicator_coverage.py`
- cross-section audit: `test_intraday_document_traceability_chain.py`
- cross-section audit: `test_intraday_document_watchbot_frontend_codegen_plan_coverage.py`

범위:

- indicator unit test
- YAML parser test
- backtest smoke
- watch-bot dry-run smoke
- completed-bar no-duplicate-order test
- 현재 증명 anchor:
  - `test_intraday_document_indicator_unit_test_coverage.py`
  - `test_intraday_document_builder_yaml_coverage.py`
  - `test_intraday_document_smoke_manifest_coverage.py`
  - `test_intraday_document_smoke_set_end_to_end.py`
  - `test_intraday_document_watchbot_execution_coverage.py`
  - `test_intraday_document_executed_evidence_coverage.py`
  - `test_intraday_validation_dual_section_coverage.py`
  - `test_intraday_document_phase5_evidence_traceability.py`
  - `test_intraday_document_late_stage_representative_traceability.py`
  - `test_intraday_document_late_stage_anchor_completeness.py`
  - `test_intraday_document_phase5_regression_suite_alignment.py`

---

## 12. 테스트 계획

### 12.1 지표 단위 테스트

대상:

- `volume_ratio`
- `opening_range`
- `macd_divergence`
- `rsi_regime`
- `range_compression`

위치 후보:

- `apps/open-trading-api/core-engine-rust/src/indicators.rs` 인접 테스트
- `apps/open-trading-api/backtester/tests/*`
- 현재 증명 anchor:
  - `test_intraday_document_indicator_unit_test_coverage.py`

### 12.2 YAML / Builder 정합성 테스트

대상:

- 신규 risk field round-trip
- indicator params string/number import/export
- preset YAML validation
- 현재 증명 anchor:
  - `test_intraday_document_builder_yaml_coverage.py`

### 12.3 watch-bot 실행 테스트

대상:

- 완료 봉 기준 중복 주문 금지
- `force_exit_at_hhmm` 작동
- `allow_entry_before/after` 작동
- trailing activation 이후 일반 take-profit 억제
- 현재 증명 anchor:
  - `test_intraday_document_watchbot_execution_coverage.py`
  - `test_intraday_validation_dual_section_coverage.py`
  - `test_intraday_document_phase5_evidence_traceability.py`
  - `test_intraday_document_watchbot_phase5_traceability.py`

### 12.4 전략 Smoke 세트

필수:

- `3m_bb_volume_breakout` (`bb_volume_breakout_3m`)
- `3m_opening_range_reclaim` (`opening_range_reclaim_3m`)
- `15m_ma20_stoch_pullback` (`ma20_stoch_pullback_15m`)
- `15m_orb_supercycle_trail` (`orb_supercycle_trail_15m`)
- 현재 증명 anchor:
  - `test_intraday_document_smoke_manifest_coverage.py`
  - `test_intraday_document_smoke_set_end_to_end.py`
  - `test_intraday_template_surface_coverage.py`
  - `test_intraday_document_late_stage_representative_traceability.py`

---

## 13. 리스크와 보수적 판단

### 13.1 삼각수렴을 패턴 인식으로 바로 구현하지 않는다

이유:

- 정확한 패턴 인식은 구현 대비 오탐이 많다.
- 대신 `range_compression`, `lower_high_count`, `higher_low_count` 같은 수치형 primitive가 더 안정적이다.

### 13.2 divergence는 MACD를 기준선으로 시작했지만 현재는 RSI/stochastic family까지 확장되었다

이유:

- 초기 보수안은 MACD divergence 하나로 validation bundle을 안정화하는 데 유리했다.
- 현재 구현 자산은 `macd_bull_divergence_3m`뿐 아니라 `rsi_bull_divergence_3m`, `stoch_bull_divergence_3m` family까지 preset/selector/watch-bot/validation 경로로 확장된 상태다.
- 따라서 새 전략을 더 붙일 때 설명 축은 여전히 MACD가 가장 단순하지만, 실제 코드 자산 자체는 divergence 3종 family를 모두 가진 상태로 보는 편이 맞다.
- 현재 증명 anchor:
  - `test_intraday_branch_family_coverage.py`
  - `test_intraday_strategy_surface_coverage.py`

### 13.3 PSAR는 초기에 2차 옵션이었고 현재는 EMA/ATR/supercycle branch 위에 실제 옵션으로 확장되었다

이유:

- 초기 우선순위는 `adaptive exit`, `EMA trailing`, `ATR trailing`를 먼저 안정화하는 것이었다.
- 현재 구현 자산은 `bb_volume_psar_supercycle_3m`, `ma20_stoch_psar_supercycle_15m`처럼 PSAR 옵션이 여러 family의 실제 preset branch로 확장된 상태다.
- 따라서 지금 문맥에서 PSAR는 `미구현 예정`이 아니라 `후행 확장까지 완료된 보조 옵션`으로 보는 편이 더 정확하다.
- 현재 증명 anchor:
  - `test_intraday_branch_family_coverage.py`
  - `test_intraday_strategy_surface_coverage.py`
  - `test_intraday_validation_matrix_coverage.py`

### 13.4 상위 타임프레임 필터는 독립 전략 2회 계산 방식보다 indicator 참조형이 낫다

이유:

- watch-bot에서 전략 2개를 중첩 실행하면 상태와 디버깅이 복잡해진다.
- 상위 주기 indicator를 직접 참조하는 편이 유지보수상 안전하다.


- 현재 증명 anchor:
  - `test_intraday_document_representative_higher_tf_branch_coverage.py`
  - `test_intraday_document_representative_higher_tf_surface_coverage.py`
  - `test_intraday_higher_tf_baseline_family_coverage.py`
  - `test_intraday_document_higher_tf_anchor_traceability.py`
  - `test_intraday_document_representative_root_to_higher_tf_mapping.py`
  - `test_intraday_document_recommended_bundle_to_higher_tf_traceability.py`

- 대표 higher_tf anchor preset:
  - `higher_tf_bb_volume_breakout_3m`
  - `higher_tf_rsi_ema_pullback_3m`
  - `higher_tf_orb_reclaim_3m`
  - `higher_tf_macd_bull_divergence_3m`
  - `higher_tf_vwap_compression_breakout_15m`
  - `higher_tf_ma20_stoch_pullback_15m`
  - `higher_tf_orb_supercycle_trail_15m`

---

## 14. 최종 권장 구현 묶음

- 현재 증명 anchor:
  - `test_intraday_document_recommended_bundle_coverage.py`
  - `test_intraday_document_representative_branch_coverage.py`
  - `test_intraday_document_recommended_bundle_traceability.py`
  - `test_intraday_document_late_stage_representative_traceability.py`

가장 현실적인 1차 구현 묶음은 아래다.

1. `volume_ratio`
2. `opening_range`
3. `macd_divergence`
4. `rsi_regime`
5. `force_exit_at_hhmm` / `allow_entry_before/after`
6. `adaptiveExit` (profit trigger 후 trailing)
7. preset 4종
   - `3m_bb_volume_breakout` (`bb_volume_breakout_3m`)
   - `3m_opening_range_reclaim` (`opening_range_reclaim_3m`)
   - `15m_ma20_stoch_pullback` (`ma20_stoch_pullback_15m`)
   - `15m_orb_supercycle_trail` (`orb_supercycle_trail_15m`)

이 1차 묶음만 들어가도, Gemini 대화에서 나온 전략의 대부분을 실전적으로 재현할 수 있다.

---

## 15. 작업 시 주의사항

1. 기존 전략 YAML과 BuilderState를 깨지 말 것
2. watch-bot은 반드시 완료 봉 기준으로만 매수/매도 판단할 것
3. 실시간 모드와 backtest 모드의 의미 차이가 생기지 않게 할 것
4. 시간 규칙은 시장/세션 문맥을 고려해 구현할 것
5. 프런트는 지표 추가보다 preset + 설명 메타를 같이 제공해 바로 쓰기 쉽게 만들 것
6. React hook을 과도하게 잘게 쪼개지 말 것

---

## 16. 바로 이어서 구현할 때의 추천 시작점

추천 시작 순서:

1. `core-engine-rust/src/indicators.rs`에 `volume_ratio`, `opening_range`, `rsi_regime` 골격 추가
2. `core-engine-rust/src/strategy.rs`와 `dsl.rs`에 indicator id 매핑 추가
3. `strategy_builder/frontend/src/lib/builder/constants.ts`에 indicator catalog 추가
4. `backtester/kis_backtest/codegen/validator.py`와 `generator.py`에 신규 indicator 연결
5. `backtester/templates/`에 3분봉/15분봉 preset 초안 추가
6. 마지막으로 `watch_bot/model.rs`, `watch_bot/evaluation.rs`, `WatchBotJobForm.tsx`에 시간 규칙과 adaptive exit 상태 추가

이 순서가 가장 리스크가 낮고, 각 단계마다 실행/백테스트/워치봇의 공통 기반을 먼저 단단하게 만들 수 있다.
