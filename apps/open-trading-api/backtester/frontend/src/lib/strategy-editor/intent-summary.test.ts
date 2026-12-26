import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_POSITION_SIZING,
  DEFAULT_RISK_MANAGEMENT,
  type BuilderCondition,
  type BuilderConditionGroup,
  type BuilderIndicator,
  type BuilderState,
} from "@/generated/frontend-shared/strategy/builder-types";
import { createInitialAlgorithmState } from "@/generated/frontend-shared/strategy/algorithmGraph";
import { generateStrategySlug, isSafeStrategyId, summarizeStrategyIntent } from "./intent-summary";
import type { StrategyCheckResult } from "@/types/file";

function makeState(patch: Partial<BuilderState> = {}): BuilderState {
  const base: BuilderState = {
    metadata: { id: "test_strategy", name: "시험 전략", description: "", category: "custom", tags: [], author: "user" },
    indicators: [],
    entry: { logic: "AND", conditions: [] },
    trading: { logic: "AND", conditions: [] },
    exit: { logic: "AND", conditions: [] },
    risk: structuredClone(DEFAULT_RISK_MANAGEMENT),
    positionSizing: structuredClone(DEFAULT_POSITION_SIZING),
    algorithm: createInitialAlgorithmState({
      metadata: { id: "test_strategy", name: "시험 전략", description: "", category: "custom", tags: [], author: "user" },
      indicators: [],
      entry: { logic: "AND", conditions: [] },
      trading: { logic: "AND", conditions: [] },
      exit: { logic: "AND", conditions: [] },
      risk: structuredClone(DEFAULT_RISK_MANAGEMENT),
    }),
  };
  return { ...base, ...patch };
}

const condition = (overrides: Partial<BuilderCondition>): BuilderCondition => ({
  id: "cond_1",
  left: { type: "indicator", indicatorAlias: "rsi_1", indicatorOutput: "value" },
  operator: "less_than",
  right: { type: "value", value: 30 },
  ...overrides,
});

test("stage_builder 요약은 5단 절과 매개변수 기본값 치환을 제공한다", () => {
  const indicators: BuilderIndicator[] = [
    { id: "sma_1", indicatorId: "sma", alias: "sma_5", params: { period: 5, source: "close" }, output: "value" },
    { id: "sma_2", indicatorId: "sma", alias: "sma_20", params: { period: "$slow_period", source: "close" }, output: "value" },
    { id: "rsi_1", indicatorId: "rsi", alias: "rsi_1", params: { period: 14 }, output: "value" },
  ];
  const entry: BuilderConditionGroup = {
    logic: "AND",
    conditions: [
      condition({
        id: "entry_1",
        left: { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" },
        operator: "cross_above",
        right: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
      }),
      condition({
        id: "entry_2",
        left: { type: "indicator", indicatorAlias: "rsi_1", indicatorOutput: "value" },
        operator: "less_than",
        right: { type: "value", value: "$entry_level" },
      }),
    ],
  };
  const exit: BuilderConditionGroup = {
    logic: "OR",
    conditions: [
      condition({
        id: "exit_1",
        left: { type: "indicator", indicatorAlias: "rsi_1", indicatorOutput: "value" },
        operator: "greater_than",
        right: { type: "value", value: 70 },
      }),
    ],
  };
  const risk = structuredClone(DEFAULT_RISK_MANAGEMENT);
  risk.stopLoss = { ...risk.stopLoss, enabled: true, percent: 5 };
  risk.trailingStop = { ...risk.trailingStop, enabled: true, percent: 3 };
  const state = makeState({
    indicators,
    entry,
    exit,
    risk,
    algorithm: {
      ...makeState().algorithm,
      runtimeParams: [
        { id: "p1", name: "slow_period", type: "int", defaultValue: 20, label: "장기 이평" },
        { id: "p2", name: "entry_level", type: "int", defaultValue: 28, label: "진입 기준" },
      ],
    },
  });
  const summary = summarizeStrategyIntent(state, null);
  assert.deepEqual(summary.clauses.map((clause) => clause.id), ["timing", "indicators", "entry", "risk", "exit"]);
  assert.match(summary.clauses[0].text, /봉 마감/);
  assert.match(summary.clauses[1].text, /단순 이동평균 20/);
  assert.match(summary.clauses[1].text, /RSI 14/);
  assert.match(summary.clauses[2].text, /상향돌파/);
  assert.match(summary.clauses[2].text, /28\(진입 기준\)/);
  assert.match(summary.clauses[2].text, /매수/);
  assert.match(summary.clauses[3].text, /손절 진입가 대비 -5%/);
  assert.match(summary.clauses[3].text, /트레일링 고점 대비 -3%/);
  assert.match(summary.clauses[4].text, /RSI\(rsi_1\) > 70/);
  assert.ok(summary.clauses[2].chips.some((chip) => chip.target.stage === "entry" && chip.target.conditionId === "entry_1"));
  assert.ok(summary.clauses[4].chips.some((chip) => chip.target.stage === "exit" && chip.target.conditionId === "exit_1"));
  assert.equal(summary.warnings.some((warning) => warning.code === "infinite_hold"), false);
});

test("의도 경고: 무한 보유·단순 부등호·매수매도 겹침·실전 전용을 탐지한다", () => {
  const entry = { logic: "AND" as const, conditions: [condition({ id: "e1", operator: "less_than", right: { type: "value", value: 50 } })] };
  const exit = { logic: "OR" as const, conditions: [condition({ id: "x1", operator: "greater_than", right: { type: "value", value: 40 } })] };
  const state = makeState({
    indicators: [{ id: "rsi_1", indicatorId: "rsi", alias: "rsi_1", params: { period: 14 }, output: "value" }],
    entry,
    exit: { logic: "AND", conditions: [] },
    risk: structuredClone(DEFAULT_RISK_MANAGEMENT),
  });
  const holdWarnings = summarizeStrategyIntent(state, null).warnings;
  assert.ok(holdWarnings.some((warning) => warning.code === "infinite_hold"));
  assert.ok(holdWarnings.some((warning) => warning.code === "simple_comparison_no_cross"));
  assert.equal(holdWarnings.find((warning) => warning.code === "infinite_hold")?.actionLabel, "매도·손절 설정하기");

  const overlapState = makeState({
    indicators: [{ id: "rsi_1", indicatorId: "rsi", alias: "rsi_1", params: { period: 14 }, output: "value" }],
    entry,
    exit,
  });
  overlapState.risk.stopLoss = { ...overlapState.risk.stopLoss, enabled: true, percent: 5 };
  const overlap = summarizeStrategyIntent(overlapState, null).warnings.find((warning) => warning.code === "entry_exit_overlap");
  assert.ok(overlap);
  assert.match(overlap!.message, /RSI 14 < 50/);
  assert.match(overlap!.message, /RSI 14 > 40/);
  assert.equal(overlap!.target.conditionId, "x1");

  const noOverlap = makeState({
    indicators: [{ id: "rsi_1", indicatorId: "rsi", alias: "rsi_1", params: { period: 14 }, output: "value" }],
    entry,
    exit: { logic: "AND", conditions: [condition({ id: "x2", operator: "greater_than", right: { type: "value", value: 60 } })] },
  });
  noOverlap.risk.stopLoss = { ...noOverlap.risk.stopLoss, enabled: true, percent: 5 };
  assert.equal(summarizeStrategyIntent(noOverlap, null).warnings.some((warning) => warning.code === "entry_exit_overlap"), false);
});

test("algorithm_graph 프리셋도 BFS로 수식·지표를 한국어 요약으로 해석한다", () => {
  const state = makeState({
    indicators: [{ id: "gap_1", indicatorId: "disparity", alias: "gap", params: { period: 20 }, output: "value" }],
    algorithm: {
      ...makeState().algorithm,
      builderMode: "algorithm_graph",
      runtimeParams: [{ id: "buy", name: "buy_level", type: "int", defaultValue: 90, label: "매수 기준" }],
      graph: {
        entryTrigger: "bar_close",
        entrypoints: [{ id: "trigger_bar_close", trigger: "bar_close" }],
        nodes: [
          { id: "trigger_bar_close", kind: "trigger", title: "봉 마감", position: { x: 0, y: 0 }, data: { trigger: "bar_close" } },
          { id: "ind_gap", kind: "indicator", title: "이격도", position: { x: 100, y: 0 }, data: { indicator_id: "disparity", alias: "gap", params: { period: 20 }, output: "value" } },
          { id: "cond_buy", kind: "condition", title: "매수 조건", position: { x: 200, y: 0 }, data: { expression: "gap.value <= $buy_level" } },
          { id: "cond_sell", kind: "condition", title: "매도 조건", position: { x: 200, y: 100 }, data: { expression: "gap.value >= 110" } },
          { id: "action_buy", kind: "action", title: "Buy Action", position: { x: 300, y: 0 }, data: { action: "buy" } },
          { id: "action_sell", kind: "action", title: "Sell Action", position: { x: 300, y: 100 }, data: { action: "sell" } },
        ],
        edges: [
          { id: "e1", source: "trigger_bar_close", target: "cond_buy", branch: "default" },
          { id: "e2", source: "ind_gap", target: "cond_buy", branch: "default" },
          { id: "e3", source: "cond_buy", target: "action_buy", branch: "true" },
          { id: "e4", source: "trigger_bar_close", target: "cond_sell", branch: "default" },
          { id: "e5", source: "cond_sell", target: "action_sell", branch: "true" },
        ],
      },
    },
  });
  state.risk.stopLoss = { ...state.risk.stopLoss, enabled: true, percent: 5 };
  const summary = summarizeStrategyIntent(state, null);
  assert.equal(summary.isGraph, true);
  assert.equal(summary.clauses.length, 5);
  const allText = summary.clauses.map((clause) => clause.text).join("\n");
  assert.match(allText, /이격도\(gap\) ≤ 90\(매수 기준\)/);
  assert.match(allText, /이격도\(gap\) ≥ 110/);
  assert.match(summary.clauses[2].text, /매수/);
  assert.match(summary.clauses[4].text, /매도/);
  assert.ok(summary.clauses[2].chips.some((chip) => chip.target.nodeId === "cond_buy"));
  assert.ok(summary.clauses[4].chips.some((chip) => chip.target.nodeId === "cond_sell"));
  assert.ok(summary.clauses[1].chips.some((chip) => chip.target.nodeId === "ind_gap"));
});

test("실전 전용 트리거와 WTS 호환성·실행 오류를 경고로 안내한다", () => {
  const state = makeState({
    algorithm: {
      ...makeState().algorithm,
      graph: {
        entryTrigger: "quote_tick",
        entrypoints: [{ id: "start", trigger: "quote_tick" }],
        nodes: [{ id: "start", kind: "trigger", title: "실시간", position: { x: 0, y: 0 }, data: { trigger: "quote_tick" } }],
        edges: [],
      },
    },
  });
  const check: StrategyCheckResult = {
    source_hash: "s", context_hash: "c",
    document: { valid: true },
    execution: { target: "rust", status: "unsupported", first_error: { code: "HISTORICAL_EVENT_UNSUPPORTED", path: "strategy.graph.entrypoints", message: "실시간 시세는 과거 재생 불가" } },
    wts_compatibility: { status: "incompatible", signal_timeframe: "1d", blockers: [{ code: "MINUTE_REPRODUCIBILITY", path: "strategy", message: "분봉 재현 불가" }], warnings: [] },
  };
  const summary = summarizeStrategyIntent(state, check);
  assert.equal(summary.hasLiveOnlyTrigger, true);
  const codes = summary.warnings.map((warning) => warning.code);
  assert.ok(codes.includes("live_only_trigger"));
  assert.ok(codes.includes("wts_compatibility"));
  assert.ok(codes.includes("execution_live_only"));
  assert.ok(summary.clauses[0].text.includes("실시간 시세 갱신"));
});

test("한글 전략 이름을 안전한 내부 슬러그로 변환하고 충돌을 피한다", () => {
  const slug = generateStrategySlug("볼린저 하단 반등 스윙");
  assert.ok(isSafeStrategyId(slug), slug);
  assert.match(slug, /^[a-z0-9][a-z0-9_-]*$/);
  assert.equal(generateStrategySlug("볼린저 하단 반등 스윙"), slug);
  assert.equal(generateStrategySlug("볼린저 하단 반등 스윙", [slug]), `${slug}_2`);
  assert.equal(generateStrategySlug("볼린저 하단 반등 스윙", [slug, `${slug}_2`]), `${slug}_3`);
  assert.equal(generateStrategySlug("SMA Golden Cross!"), "sma_golden_cross");
  assert.equal(generateStrategySlug("---"), "strategy");
  const long = generateStrategySlug("가나다라마바사아자차카타파하 ".repeat(20));
  assert.ok(long.length <= 64);
  assert.ok(isSafeStrategyId(long));
});

test("그래프 변환 전략에서 action_sell 경로는 state_position 이전 매수 조건을 오염시키지 않는다", async () => {
  const fs = await import("node:fs");
  const path = await import("node:path");
  const { openDocument } = await import("./edit-document");
  const tplDir = path.resolve(new URL("../../../../templates", import.meta.url).pathname);
  const files = fs.readdirSync(tplDir).filter((f) => f.endsWith(".yaml")).sort();
  assert.ok(files.length >= 14, "built-in templates exist");

  for (const file of files) {
    const src = fs.readFileSync(path.join(tplDir, file), "utf8");
    const stageState = openDocument(src);
    const stageSummary = summarizeStrategyIntent(stageState, null);
    assert.equal(stageSummary.clauses.length, 5, `${file} stage clauses`);
    for (const clause of stageSummary.clauses) {
      assert.ok(clause.text.trim().length > 0, `${file} ${clause.id} non-empty`);
    }

    const alg = createInitialAlgorithmState(stageState);
    const graphState: BuilderState = {
      ...stageState,
      algorithm: { ...stageState.algorithm, builderMode: "algorithm_graph", graph: alg.graph },
    };
    const graphSummary = summarizeStrategyIntent(graphState, null);
    assert.equal(graphSummary.clauses.length, 5, `${file} graph clauses`);
    assert.ok(!graphSummary.clauses[3].text.includes("활성 리스크 규칙 없음"), `${file} no placeholder risk subtitle`);
  }

  // kospi_daily_breakout_15m_scale_in 그래프 변환 시 매도 규칙에 매수 조건이 섞이지 않고 거짓 충돌 경고가 없다.
  const kospi = openDocument(fs.readFileSync(path.join(tplDir, "kospi_daily_breakout_15m_scale_in.kis.yaml"), "utf8"));
  const kospiAlg = createInitialAlgorithmState(kospi);
  const kospiSummary = summarizeStrategyIntent({
    ...kospi,
    algorithm: { ...kospi.algorithm, builderMode: "algorithm_graph", graph: kospiAlg.graph },
  }, null);
  assert.match(kospiSummary.clauses[4].text, /stock_day_ma10/);
  assert.ok(!kospiSummary.clauses[4].text.includes("kospi_day_ma20"), "exit clause does not leak entry conditions");
  assert.equal(kospiSummary.warnings.some((w) => w.code === "entry_exit_overlap"), false);
});

test("Wave 1 UI 계약: 프리셋 중복·원시 JSON 덤프·창 양화사 제거 및 기본 펼침 타점 미리보기·Sticky 실행", async () => {
  const fs = await import("node:fs");
  const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  const intentCard = read("../../components/strategy-editor/StrategyIntentSummaryCard.tsx");
  const graphEditor = read("../../components/strategy-editor/GraphEditor.tsx");
  const defEditor = read("../../components/strategy-editor/DefinitionEditor.tsx");
  const backtest = read("../../app/backtest/page.tsx");
  const screener = read("../../app/backtest/ScreenerDrawer.tsx");

  // 전략 편집기: 프리셋 중복 렌더링 금지, JSON.stringify 오류 덤프 금지, 기본 펼침 SignalPreviewPanel
  assert.ok(!editor.includes("프리셋으로 시작"), "duplicate preset section removed");
  assert.ok(!editor.includes("JSON.stringify"), "no raw JSON.stringify dump in StrategyEditor");
  assert.ok(!intentCard.includes("JSON.stringify"), "no raw JSON.stringify dump in StrategyIntentSummaryCard");
  assert.ok(!/<details>\s*<summary>차트 신호 미리보기/.test(editor), "SignalPreviewPanel is not hidden inside <details>");
  assert.match(editor, /<SignalPreviewPanel\b/);
  assert.match(editor, /showQuickPicks/);

  // GraphEditor & DefinitionEditor: 학술 용어·JSON textarea 제거
  assert.ok(!graphEditor.includes("창 양화사"), "no academic jargon in GraphEditor");
  assert.match(graphEditor, /ALL_INDICATORS/);
  assert.match(graphEditor, /<details className="se-graph-connections">/);
  assert.ok(!defEditor.includes("선택 목록 (JSON)"), "no raw JSON textarea for select options");
  assert.ok(!defEditor.includes("변수의 기본값 (JSON)"), "no raw JSON textarea for state variable default");

  // 백테스트 워크벤치: localStorage 증권사 기억, Sticky 실행, Verdict, 6 KPIs, 스크리너 서랍
  assert.match(backtest, /mtd:last-broker/);
  assert.match(backtest, /ds-backtest-sticky-run/);
  assert.match(backtest, /backtest-executive-verdict/);
  assert.match(backtest, /backtest-kpi-grid/);
  assert.match(screener, /당시 상장 종목 기준/);
});

test("BB-FE-018: 순수 AND 비부정 진입 조건만 모순을 탐지하고 OR·중첩 OR·부정 그룹은 거짓 경고를 내지 않는다", () => {
  const rsiIndicator: BuilderIndicator[] = [
    { id: "rsi_1", indicatorId: "rsi", alias: "rsi_1", params: { period: 14 }, output: "value" },
  ];
  const lowRsi = condition({ id: "c_low", operator: "less_than", right: { type: "value", value: 30 } });
  const highRsi = condition({ id: "c_high", operator: "greater_than", right: { type: "value", value: 70 } });
  const risk = structuredClone(DEFAULT_RISK_MANAGEMENT);
  risk.stopLoss = { ...risk.stopLoss, enabled: true, percent: 5 };

  // 1) 순수 AND 경로: rsi < 30 AND rsi > 70 -> 모순 경고 발생
  const pureAnd = makeState({
    indicators: rsiIndicator,
    entry: { logic: "AND", conditions: [lowRsi, highRsi] },
    risk,
  });
  assert.equal(
    summarizeStrategyIntent(pureAnd, null).warnings.some((w) => w.code === "entry_contradiction"),
    true,
  );

  // 2) 루트 OR: rsi < 30 OR rsi > 70 -> 모순 아님
  const rootOr = makeState({
    indicators: rsiIndicator,
    entry: { logic: "OR", conditions: [lowRsi, highRsi] },
    risk,
  });
  assert.equal(
    summarizeStrategyIntent(rootOr, null).warnings.some((w) => w.code === "entry_contradiction"),
    false,
  );

  // 3) 중첩 OR 그룹: AND( OR(rsi < 30, rsi > 70) ) -> 모순 아님
  const nestedOr = makeState({
    indicators: rsiIndicator,
    entry: {
      logic: "AND",
      conditions: [],
      groups: [{ logic: "OR", conditions: [lowRsi, highRsi] }],
    },
    risk,
  });
  assert.equal(
    summarizeStrategyIntent(nestedOr, null).warnings.some((w) => w.code === "entry_contradiction"),
    false,
  );

  // 4) 부정 그룹: AND( NOT(AND(rsi < 30, rsi > 70)) ) -> 모순 아님
  const negatedGroup = makeState({
    indicators: rsiIndicator,
    entry: {
      logic: "AND",
      conditions: [],
      groups: [{ logic: "AND", negate: true, conditions: [lowRsi, highRsi] }],
    },
    risk,
  });
  assert.equal(
    summarizeStrategyIntent(negatedGroup, null).warnings.some((w) => w.code === "entry_contradiction"),
    false,
  );
});
