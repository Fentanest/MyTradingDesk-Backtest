import assert from "node:assert/strict";
import test from "node:test";
import {
  buildParameterGrid, buildWalkForward, countCandidates, formatDegradation, generateRange,
  OPTIMIZATION_OBJECTIVES, parseGridDraft, RISK_GRID_OPTIONS, yamlParamNames,
} from "./backtest-optimization";

test("range generator rounds float steps and refuses oversize or bad ranges", () => {
  assert.deepEqual(generateRange(0.1, 0.5, 0.1), { values: [0.1, 0.2, 0.3, 0.4, 0.5] });
  assert.deepEqual(generateRange(3, 9, 2), { values: [3, 5, 7, 9] });
  assert.deepEqual(generateRange(5, 5, 1), { values: [5] });
  assert.match((generateRange(1, 100, 1) as { error: string }).error, /최대 64개/);
  assert.ok("error" in generateRange(5, 1, 1) && "error" in generateRange(1, 5, 0) && "error" in generateRange(NaN, 5, 1));
});

test("grid drafts accept text or arrays and reject blanks and non numbers", () => {
  assert.deepEqual(parseGridDraft("10, 20 30"), [10, 20, 30]);
  assert.deepEqual(parseGridDraft([1, "a", true]), [1, "a", true]);
  assert.throws(() => parseGridDraft("10, x"));
  assert.throws(() => parseGridDraft(""));
  const grid = buildParameterGrid({ fast_period: "3,5", "risk.stop_loss_pct": [3, 7] });
  assert.equal(countCandidates(grid), 4);
  assert.equal(buildParameterGrid({}), undefined);
  assert.equal(buildParameterGrid({ "risk.stop_loss_pct": " " }), undefined, "blank added rows are not searched");
  assert.equal(countCandidates(undefined), 1);
});

test("risk options and objectives match the server whitelist", () => {
  assert.deepEqual(OPTIMIZATION_OBJECTIVES.map(o => o.value), ["sharpe", "sortino", "calmar", "total_return", "profit_factor"]);
  assert.equal(RISK_GRID_OPTIONS.length, 7);
  assert.ok(RISK_GRID_OPTIONS.every(option => option.key.startsWith("risk.")));
});

test("imported yaml exposes its params for the grid", () => {
  const source = "strategy:\n  params:\n    fast_period:\n      default: 5\n    slow_period:\n      default: 20\n";
  assert.deepEqual(yamlParamNames(source), ["fast_period", "slow_period"]);
  assert.deepEqual(yamlParamNames("not: [valid"), []);
  assert.deepEqual(yamlParamNames("strategy: {}"), []);
});

test("walk-forward draft maps to the request and validates ranges", () => {
  assert.equal(buildWalkForward({ mode: "off", folds: 3, oosRatioPct: 20 }), undefined);
  assert.deepEqual(buildWalkForward({ mode: "rolling", folds: 4, oosRatioPct: 25 }), { mode: "rolling", folds: 4, oos_ratio: 0.25 });
  assert.throws(() => buildWalkForward({ mode: "anchored", folds: 1, oosRatioPct: 20 }));
  assert.throws(() => buildWalkForward({ mode: "anchored", folds: 11, oosRatioPct: 20 }));
  assert.throws(() => buildWalkForward({ mode: "anchored", folds: 3, oosRatioPct: 5 }));
  assert.throws(() => buildWalkForward({ mode: "anchored", folds: 3, oosRatioPct: 51 }));
});

test("degradation display handles null", () => {
  assert.equal(formatDegradation(0.5), "50.0%");
  assert.equal(formatDegradation(null), "-");
});
