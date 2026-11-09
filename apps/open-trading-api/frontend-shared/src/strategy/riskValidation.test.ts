import assert from "node:assert/strict";
import test from "node:test";

import { DEFAULT_RISK_MANAGEMENT, type RiskManagement } from "./builder-types";
import { riskManagementErrors } from "./riskValidation";
import { parseYamlToBuilderState } from "./yamlImporter";
import { buildYamlStrategy, buildYamlString } from "./yamlSerializer";

test("1.2 이전 빌더 상태의 켜진 삭제 규칙은 저장·내보내기 차단 오류가 된다", () => {
  const legacy = {
    ...DEFAULT_RISK_MANAGEMENT,
    adaptiveExit: { enabled: true, activationProfitPct: 1, baseTrailPercent: 2.5, bullTrailPercent: 4 },
    regimeGuard: { ...DEFAULT_RISK_MANAGEMENT.regimeGuard, enabled: true, inhibitExitWhenBull: true, overheatRsi: 74 },
  } as unknown as RiskManagement;
  const errors = riskManagementErrors(legacy, {});
  assert.equal(errors.length, 2);
  assert.match(errors[0], /RISK_LEGACY_KEY_REMOVED: risk\.adaptive_exit/);
  assert.match(errors[1], /RISK_LEGACY_KEY_REMOVED: risk\.regime_guard\.inhibit_exit_when_bull/);
  assert.deepEqual(riskManagementErrors(DEFAULT_RISK_MANAGEMENT, {}), []);
});

test("꺼진 블록에 남아 출력되는 값도 같은 계약으로 검사한다(자기 출력 재가져오기 거부 방지)", () => {
  const source = `version: "1.2"
metadata: {name: B1}
strategy:
  id: b1
  indicators: [{id: sma, alias: sma_1, params: {period: 5}}]
  entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, compare_to: sma_1}]}
  exit: {logic: OR, conditions: [{indicator: close, operator: less_than, compare_to: sma_1}]}
risk:
  trailing_stop: {enabled: true, percent: 3, bull_percent: 6}
  regime_guard: {enabled: true, bull_floor: 42, regime_lookback: 10, rsi_period: 14, trend_period: 20}
`;
  const { state } = parseYamlToBuilderState(source);
  state.risk.trailingStop.enabled = false;
  state.risk.regimeGuard.enabled = false;
  const errors = riskManagementErrors(state.risk, buildYamlStrategy(state).risk);
  assert.equal(errors.length, 1);
  assert.match(errors[0], /RISK_FIELD_INVALID: risk\.trailing_stop\.bull_percent/);
  state.risk.trailingStop.bullPercent = null; // 사용자가 값을 비우면 오류가 사라지고 왕복된다
  assert.deepEqual(riskManagementErrors(state.risk, buildYamlStrategy(state).risk), []);
  parseYamlToBuilderState(buildYamlString(state));
});
