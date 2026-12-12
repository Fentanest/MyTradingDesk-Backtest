import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { DEFAULT_POSITION_SIZING, DEFAULT_RISK_MANAGEMENT } from "../../generated/frontend-shared/strategy/builder-types";
import {
  POSITION_SIZING_ALIASES, STOP_LOSS_BASIS_ALIASES, STOP_LOSS_BASIS_DEFAULT,
  graphRiskNodeError, positionSizingError, riskBlockRequiredError,
} from "../../generated/frontend-shared/strategy/yamlNormalization";
import { parseYamlToBuilderState } from "../../generated/frontend-shared/strategy/yamlImporter";

const defaults = JSON.parse(
  readFileSync(path.resolve(process.cwd(), "../../../../contracts/strategy/defaults.json"), "utf8"),
);

test("contracts/strategy/defaults.json 과 TS 상수·편집기 시작값이 100% 일치한다", () => {
  assert.equal(STOP_LOSS_BASIS_DEFAULT, defaults.stop_loss_basis_default);
  assert.deepEqual(STOP_LOSS_BASIS_ALIASES, defaults.stop_loss_basis_aliases);
  assert.deepEqual(POSITION_SIZING_ALIASES, defaults.position_sizing_aliases);
  assert.deepEqual(DEFAULT_POSITION_SIZING, defaults.builder_ui_defaults.position_sizing);
  assert.deepEqual(DEFAULT_RISK_MANAGEMENT, defaults.builder_ui_defaults.risk_management);
});

test("position_sizing·risk·그래프 risk 노드는 오타·누락을 무음 폴백 없이 거절한다", () => {
  assert.equal(positionSizingError({}), null);
  assert.equal(positionSizingError({ position_sizing: { basis: "capital_pct", value: 10 } }), null);
  assert.equal(positionSizingError({ position_sizing: { basis: "equity_percent", value: 10 } }), "POSITION_SIZING_INVALID: strategy.position_sizing.basis");
  assert.equal(riskBlockRequiredError({ stop_loss: { enabled: false } }), null);
  assert.equal(riskBlockRequiredError({ stop_loss: { enabled: true } }), "RISK_FIELD_INVALID: risk.stop_loss.percent");
  assert.equal(riskBlockRequiredError({ stop_loss: { enabled: true, percent: 5, basis: "moon" } }), "RISK_FIELD_INVALID: risk.stop_loss.basis");
  const doc = (edges: object[]) => ({ strategy: { graph: { nodes: [{ id: "r", kind: "risk", data: { rule: "stop_loss" } }], edges } }, risk: {} }) as never;
  assert.match(graphRiskNodeError(doc([{ source: "r", target: "sell" }]))!, /^RISK_NODE_CONFIG_MISSING/);
  assert.equal(graphRiskNodeError(doc([{ source: "sell", target: "r" }])), null);
});

test("가져오기는 position_sizing 오타를 거절하고 별칭은 정규화한다", () => {
  const yaml = (sizing: string) => `version: "1.2"
metadata:
  name: t
strategy:
  id: t
  position_sizing:
${sizing}
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 1
`;
  assert.throws(() => parseYamlToBuilderState(yaml("    basis: equity_percent\n    value: 10")), /POSITION_SIZING_INVALID: strategy\.position_sizing\.basis/);
  assert.equal(parseYamlToBuilderState(yaml("    basis: capital_pct\n    value: 10")).state.positionSizing?.basis, "equity_pct");
});
