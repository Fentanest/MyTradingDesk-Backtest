import assert from "node:assert/strict";
import test from "node:test";

import { DEFAULT_RISK_MANAGEMENT, type BuilderState } from "@/types/builder";
import { pruneLegacyRisk, riskManagementErrors } from "@/lib/builder/riskValidation";
import { buildYamlStrategy } from "@/lib/builder/yamlSerializer";
import { builderReducer, INITIAL_STATE } from "./useStrategyBuilder";

test("1.2 이전 빌더 상태: 옛 적응형 청산·레짐 가드 키는 켜짐과 무관하게 불러올 때 지워진다", () => {
  const legacyRisk = (on: boolean) => ({
    ...DEFAULT_RISK_MANAGEMENT,
    adaptiveExit: { enabled: on, activationProfitPct: 4, baseTrailPercent: 2.5, bullTrailPercent: 4.5 },
    regimeGuard: { ...DEFAULT_RISK_MANAGEMENT.regimeGuard, enabled: on, inhibitExitWhenBull: true, overheatRsi: 72 },
  });
  const load = (risk: unknown) =>
    builderReducer(INITIAL_STATE, { type: "LOAD_STATE", payload: { ...INITIAL_STATE, risk } as BuilderState });

  for (const on of [false, true]) {
    // 켜져 있던 경우만 경고 문구로 구분한다.
    assert.deepEqual([pruneLegacyRisk(legacyRisk(on)).pruned, pruneLegacyRisk(legacyRisk(on)).enabled], [true, on]);
    const loaded = load(legacyRisk(on));
    // 다시 저장하면 이 상태 그대로 builder_state 가 된다 — 옛 키가 남지 않고 저장도 막히지 않는다.
    assert.doesNotMatch(JSON.stringify(loaded), /adaptiveExit|inhibitExitWhenBull|overheatRsi/);
    // 옛 레짐 가드는 새 강세장 판정으로 저절로 켜지지 않는다.
    assert.equal(loaded.risk.regimeGuard.enabled, false);
    assert.deepEqual(riskManagementErrors(loaded.risk, buildYamlStrategy(loaded).risk), []);
  }
});
