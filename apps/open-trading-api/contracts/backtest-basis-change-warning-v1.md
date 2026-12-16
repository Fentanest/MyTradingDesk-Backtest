# 백테스트 데이터 품질 경고 — 옛 배율 이력 포함 가능 (BT #150, v1)

두 백테스트 엔진(Rust `BacktestResult.data_warnings`, LEAN `result["data_warnings"]`)이
같은 입력에 대해 **바이트 단위로 같은 문자열**을 내기 위한 계약이다.

## 활성 감지 판정

`DATA_ROOT/candle-store/_update.json`의 `coordinates` 및
`_us_update.json`·`_us_period_update.json`의 `isolated[*].state`(및 `inflight.state`)에
대해 다음을 모두 만족하면 활성이다. 국장 백필 보류는 `_progress.json`의 `basis_markers`
값(`UpdateCoordinateState`와 같은 모양)도 같은 규칙으로 포함하며, 같은 좌표가 갱신
체크포인트에도 있으면 체크포인트 기록을 우선한다.

- `basis_change`가 존재하거나 `last_error_class == "basis_mismatch"` (구 체크포인트 호환)
- `was_isolated == true`
- `coverage_state`가 완료 상태가 아님
  (`complete_ls`, `complete_kis`, `no_trade_proved`, `not_expected`, `target_removed` 제외)
- `resolved_at`이 `null`/없음

정규화 키는 `(market, venue, symbol, period)`다. 미장은 `market="us"`, 저장소 `venue="us"`
(체크포인트 상태의 `"regular"`를 `us`로 정규화), 심볼은 대문자다. 국장 `venue`는
`krx`/`nxt`/`unified`다.

해소 조건:
- U10 재적재(D): `kis_reimport/operator.rs`의 `settle()`가 해당 좌표의
  `basis_change`·오류·`basis_mismatch` 경보를 제거하고, `_progress.json`의 백필
  `basis_markers` 보류도 제거한다.
- period_reset(W/M/Y): `reset_checkpoints()`는 `basis_change`를 보존하고
  `last_error_class = "period_reset_receiving"`으로 둔다. 목록은 같은 행에 「다시 받는 중」을
  표시하며, `finish_receiving()`이 정상 수신 완료(`receiving=false`)를 기록할 때
  `basis_change`와 `_progress.json`의 백필 보류를 지운다. 수신 실패·중단은 지우지 않는다.
- 미장은 같은 상태를 `_us_update.json`/`_us_period_update.json`에서 판정하고,
  period_reset 수신 완료 시 해당 보존 항목을 지운다.

## 결과 계약 (기존 `data_warnings: string[]` 재사용)

- 필드: `data_warnings` (Rust: `#[serde(skip_serializing_if = "Vec::is_empty")]`,
  LEAN: 비어 있지 않을 때만 `result["data_warnings"]` 설정).
- 이번 작업은 백테스트가 실제로 읽은 주식 좌표(기본·보조 equity 시리즈) 중 활성 감지가 있는
  좌표마다 경고를 하나씩 추가한다. 결과를 차단하지 않는다.
- 문구 정본(정확한 템플릿, 공백·구호 포함):
  ```
  {symbol} {period}: 소급 변경 감지 — 옛 배율 이력 포함 가능 (감지 {detected_at}). 다시 받기 전까지 옛 배율 이력이 포함될 수 있습니다.
  ```
  - `{symbol}`: 정규화 키의 심볼(미장 대문자)
  - `{period}`: `D` | `W` | `M` | `Y` (해당 시 다른 값도 키 그대로)
  - `{detected_at}`: `basis_change.detected_at`(비어 있으면 `last_seen_at`, 그다음 `first_seen_at`)
    체크포인트에 저장된 문자열 그대로. 엔진이 시각 형식을 재작성하지 않는다.
- 정렬·중복: 엔진은 같은 좌표 경고를 한 번만 내며, `data_warnings`의 기존 정렬·중복 규칙을
  따른다. 소비자 비교는 **특정 좌표의 경고 문자열 완전 일치**로 한다.

교차 언어 시험 고정자료: `contracts/backtest-basis-change-warning-v1.fixture.json`의
`item` → `warning`이 위 템플릿과 바이트 단위로 같아야 Rust(`basis_change.rs`)와
LEAN(`tests/test_bt150_basis_change_warning.py`) 시험이 모두 이를 단언한다.

## 프런트 표시

기존 결과 화면의 `data_warnings` 경고 박스(`app/backtest/page.tsx` `isLowConfidence` 경고)와
실행 목록의 `data_warnings_count` 배지가 그대로 표시한다. 별도 결과 차단·오류는 없다.
`lean_backend/service.py`의 `basis_mismatch` 보충 수집 실패 안내(자료를 읽지 못한 경우)는
기존 차단 안내로 유지한다.

## 수집 관리 목록

`GET /api/candles/ingestion/summary` 최상위 `basis_changes`:
`schema_version:1`, `total`, `truncated`, `items[]` (`market`, `venue`, `symbol`, `period`,
`detected_at`, `issue_kind`, `reference_bucket`, `ratio`, `receiving`, 선택적 `auto_reimport`).
`auto_reimport`는 D548 자동 재수신 상태로 `"reimporting"`(대기·진행 중), `"failed"`(유한 재시도
소진, 24시간 초과 연속 연기 또는 기간 확정 보류가 아닌 자동 실패 후 관리자 다시 받기 필요), 없음/`null`은
자동 수행 없음·수집 스위치 꺼짐 또는 기존 period_reset 수신(`receiving`) 표시다. 항목 100건 상한이며
`total`·`truncated`로 나머지 건수를 알린다. 프런트는 `total`과 `외 N건`을 표시한다. 큐를 읽지 못하면
선택적 `error: "basis_reimport_queue_unreadable"`를 함께 실으며 화면은 이를 한 줄 상태로 표시한다.
