import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import ts from "typescript";
import { DEFAULT_DYNAMIC_UNIVERSE_DRAFT, type DynamicUniverseDraft } from "./backtest-dynamic-universe";
import {
  buildBacktestCheckRequest,
  buildBacktestSettingsKey,
  type BacktestCheckRequestInput,
  type BacktestSettingsKeyInput,
} from "../../app/backtest/check-request";
import type { BacktestFillModel, OptimizationObjective, PortfolioAllocation } from "@/types/backtest";

const baseInput: BacktestCheckRequestInput = {
  importedYaml: "strategy: fixture",
  selectedId: null,
  savedYaml: null,
  selectedStocks: ["005930"],
  startDate: "2026-01-01",
  endDate: "2026-06-30",
  interval: "1d",
  market: "kr",
  benchmarkOption: {},
  venue: "krx",
  usSession: "regular",
  initialCapital: 100_000_000,
  paramOverrides: {},
  portfolioAllocation: "shared_cash",
  rebalanceEveryBars: 20,
  dynamicUniverseDraft: DEFAULT_DYNAMIC_UNIVERSE_DRAFT,
  fillModel: "next_bar_open",
  parameterGridText: '{"period":"10, 20"}',
  walkForwardDraft: { mode: "rolling", folds: 3, oosRatioPct: 20 },
  optimizationObjective: "sortino",
};

const payload = (request: unknown) => JSON.parse(JSON.stringify(request)) as Record<string, unknown>;

test("P1-18: checkRequest carries Rust routing fields identical to the run request", () => {
  const request = buildBacktestCheckRequest(baseInput);
  const body = payload(request);
  assert.equal(body.fill_model, "next_bar_open");
  assert.equal(body.portfolio_allocation, "shared_cash");
  assert.equal("rebalance_every_bars" in body, false);
  assert.equal("dynamic_universe" in body, false);
  assert.deepEqual(body.parameter_grid, { period: [10, 20] });
  assert.deepEqual(body.walk_forward, { mode: "rolling", folds: 3, oos_ratio: 0.2 });
  assert.equal(body.optimization_objective, "sortino");
  assert.equal(body.max_grid_candidates, 64);
  assert.equal(body.max_grid_parallelism, 2);
  assert.equal(body.venue, "krx");
  assert.equal(body.session, "J");

  const rebalance = payload(buildBacktestCheckRequest({ ...baseInput, portfolioAllocation: "equal_rebalance", rebalanceEveryBars: 30 }));
  assert.equal(rebalance.portfolio_allocation, "equal_rebalance");
  assert.equal(rebalance.rebalance_every_bars, 30);
  assert.equal("dynamic_universe" in rebalance, false);

  const dynamic = payload(buildBacktestCheckRequest({ ...baseInput, portfolioAllocation: "dynamic_universe" }));
  assert.equal(dynamic.portfolio_allocation, "dynamic_universe");
  assert.ok(dynamic.dynamic_universe && typeof dynamic.dynamic_universe === "object");
  assert.equal((dynamic.dynamic_universe as { market: string }).market, "kr");
});

test("P1-18: inactive or in-progress search inputs stay out of checkRequest without crashing", () => {
  const single = payload(buildBacktestCheckRequest({
    ...baseInput,
    parameterGridText: "",
    walkForwardDraft: { mode: "off", folds: 3, oosRatioPct: 20 },
  }));
  for (const key of ["parameter_grid", "walk_forward", "optimization_objective", "max_grid_candidates", "max_grid_parallelism"]) {
    assert.equal(key in single, false, `${key} omitted for a single run`);
  }

  for (const parameterGridText of ["{not json", '{"period":"abc"}', "[]"]) {
    assert.doesNotThrow(() => buildBacktestCheckRequest({ ...baseInput, parameterGridText, walkForwardDraft: { mode: "off", folds: 3, oosRatioPct: 20 } }));
    const body = payload(buildBacktestCheckRequest({ ...baseInput, parameterGridText, walkForwardDraft: { mode: "off", folds: 3, oosRatioPct: 20 } }));
    assert.equal("parameter_grid" in body, false);
    assert.equal("walk_forward" in body, false);
  }
  const invalidWalk = payload(buildBacktestCheckRequest({
    ...baseInput,
    parameterGridText: "",
    walkForwardDraft: { mode: "rolling", folds: 1, oosRatioPct: 20 },
  }));
  assert.equal("walk_forward" in invalidWalk, false);
  assert.equal("parameter_grid" in invalidWalk, false);
});

test("P1-18: settingsKey changes for every execution/validation setting", () => {
  const baseRequest = buildBacktestCheckRequest(baseInput);
  const base: BacktestSettingsKeyInput = {
    checkKey: JSON.stringify(baseRequest),
    parameterGridText: baseInput.parameterGridText,
    broker: "kiwoom",
    commissionRate: "0.1",
    taxRate: "0.2",
    slippage: "0.05",
    fillModel: baseInput.fillModel,
    oosFractionPct: 30,
    bootstrapSamples: 1000,
    validationSeed: 42,
    volumeParticipationPct: 10,
    membershipMode: "warn",
    optimizationObjective: baseInput.optimizationObjective,
    walkForwardDraft: baseInput.walkForwardDraft,
    portfolioAllocation: baseInput.portfolioAllocation,
    rebalanceEveryBars: baseInput.rebalanceEveryBars,
    dynamicUniverseDraft: baseInput.dynamicUniverseDraft,
  };
  const baseKey = buildBacktestSettingsKey(base);
  assert.equal(buildBacktestSettingsKey({ ...base }), baseKey);
  const mutations: Array<Partial<BacktestSettingsKeyInput>> = [
    { checkKey: `${base.checkKey} ` },
    { parameterGridText: '{"period":"10, 20, 30"}' },
    { broker: "toss" },
    { commissionRate: "0.05" },
    { taxRate: "0.1" },
    { slippage: "0" },
    { fillModel: "intraday_hl" },
    { oosFractionPct: 40 },
    { bootstrapSamples: 500 },
    { validationSeed: 7 },
    { volumeParticipationPct: 15 },
    { membershipMode: "strict" },
    { optimizationObjective: "calmar" },
    { walkForwardDraft: { mode: "anchored", folds: 4, oosRatioPct: 25 } },
    { portfolioAllocation: "equal_rebalance" },
    { rebalanceEveryBars: 30 },
    { dynamicUniverseDraft: { ...DEFAULT_DYNAMIC_UNIVERSE_DRAFT, topN: "5" } },
  ];
  for (const mutation of mutations) {
    assert.notEqual(buildBacktestSettingsKey({ ...base, ...mutation }), baseKey, JSON.stringify(mutation));
  }
});

test("P1-18: backtest/page.tsx wires checkRequest and settingsKey through the extracted helpers", () => {
  const source = fs.readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
  const tree = ts.createSourceFile("page.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const wanted = new Set(["checkRequest", "checkKey", "settingsKey"]);
  const statements: Record<string, string> = {};
  const visit = (node: ts.Node) => {
    if (ts.isVariableDeclaration(node) && wanted.has(node.name.getText(tree))) {
      const declarationList = node.parent;
      const statement = declarationList.parent;
      if (ts.isVariableStatement(statement)) statements[node.name.getText(tree)] = statement.getText(tree);
    }
    ts.forEachChild(node, visit);
  };
  visit(tree);
  assert.ok(statements.checkRequest && statements.checkKey && statements.settingsKey, "page declarations found");
  assert.match(statements.checkRequest, /buildBacktestCheckRequest\(/);
  assert.match(statements.settingsKey, /buildBacktestSettingsKey\(/);

  const compiled = ts.transpile(
    `return (() => {\n${statements.checkRequest}\n${statements.checkKey}\n${statements.settingsKey}\nreturn { checkRequest, checkKey, settingsKey };\n})();`,
    { target: ts.ScriptTarget.ES2022 },
  );
  const baseBindings: Record<string, unknown> = {
    importedYaml: null,
    selectedId: "sma",
    savedYaml: "strategy: fixture",
    selectedStocks: ["005930"],
    startDate: "2026-01-01",
    endDate: "2026-06-30",
    interval: "1d",
    market: "kr",
    benchmarkOption: {},
    venue: "nxt",
    usSession: "regular",
    initialCapital: 100_000_000,
    paramOverrides: { fast: 5 },
    portfolioAllocation: "equal_rebalance" as PortfolioAllocation,
    rebalanceEveryBars: 30,
    dynamicUniverseDraft: DEFAULT_DYNAMIC_UNIVERSE_DRAFT as DynamicUniverseDraft,
    fillModel: "next_bar_open" as BacktestFillModel,
    parameterGridText: '{"period":"10, 20"}',
    walkForwardDraft: { mode: "anchored", folds: 4, oosRatioPct: 25 },
    optimizationObjective: "calmar" as OptimizationObjective,
    broker: "kiwoom",
    commissionRate: "0.1",
    taxRate: "0.2",
    slippage: "0.05",
    oosFractionPct: 35,
    bootstrapSamples: 500,
    validationSeed: 7,
    volumeParticipationPct: 15,
    membershipMode: "strict",
    buildBacktestCheckRequest,
    buildBacktestSettingsKey,
  };
  const run = (overrides: Record<string, unknown> = {}) => {
    const bindings = { ...baseBindings, ...overrides };
    return new Function(...Object.keys(bindings), compiled)(...Object.values(bindings)) as {
      checkRequest: Record<string, unknown>;
      checkKey: string;
      settingsKey: string;
    };
  };
  const page = run();
  const body = payload(page.checkRequest);
  assert.equal(body.fill_model, "next_bar_open");
  assert.equal(body.portfolio_allocation, "equal_rebalance");
  assert.equal(body.rebalance_every_bars, 30);
  assert.deepEqual(body.parameter_grid, { period: [10, 20] });
  assert.deepEqual(body.walk_forward, { mode: "anchored", folds: 4, oos_ratio: 0.25 });
  assert.equal(body.optimization_objective, "calmar");
  assert.equal(body.max_grid_candidates, 64);
  assert.equal(body.max_grid_parallelism, 2);
  assert.equal(body.venue, "nxt");
  assert.equal(body.session, "NX");
  assert.equal(page.checkKey, JSON.stringify(page.checkRequest));

  for (const [name, overrides] of [
    ["oosFractionPct", { oosFractionPct: 40 }],
    ["bootstrapSamples", { bootstrapSamples: 600 }],
    ["validationSeed", { validationSeed: 9 }],
    ["volumeParticipationPct", { volumeParticipationPct: 20 }],
    ["membershipMode", { membershipMode: "warn" }],
    ["optimizationObjective", { optimizationObjective: "sharpe" }],
    ["walkForwardDraft", { walkForwardDraft: { mode: "rolling", folds: 3, oosRatioPct: 20 } }],
    ["portfolioAllocation", { portfolioAllocation: "shared_cash" }],
    ["rebalanceEveryBars", { rebalanceEveryBars: 25 }],
    ["dynamicUniverseDraft", { dynamicUniverseDraft: { ...DEFAULT_DYNAMIC_UNIVERSE_DRAFT, topN: "5" } }],
  ] as const) {
    assert.notEqual(run(overrides as Record<string, unknown>).settingsKey, page.settingsKey, `${name} changes settingsKey`);
  }
});
