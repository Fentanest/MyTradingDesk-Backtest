import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  DEFAULT_POSITION_SIZING,
  DEFAULT_RISK_MANAGEMENT,
  type BuilderCondition,
  type BuilderConditionGroup,
  type BuilderIndicator,
  type BuilderState,
  type PositionSizing,
  type RiskManagement,
} from "@/generated/frontend-shared/strategy/builder-types";
import { createInitialAlgorithmState } from "@/generated/frontend-shared/strategy/algorithmGraph";
import type { BacktestResult } from "@/types/backtest";
import { ConditionBuilder } from "../../components/strategy-editor/editors/ConditionBuilder";
import { RiskManager } from "../../components/strategy-editor/editors/RiskManager";
import {
  LEGACY_BREAKS_LABEL,
  SLOPE_UNIT_MISMATCH_FIX_LABEL,
  SLOPE_UNIT_MISMATCH_TEXT,
  closedOffsetAxisLabel,
  compareOperationPreviewText,
  compareOperationProblem,
  getVisibleOperators,
  groupNegateHint,
  shouldShowFormingRepaintHint,
  shouldShowSlopeUnitMismatchGuard,
  slopeLivePreviewText,
  temporalPreviewText,
} from "./condition-smart-hints";
import { buildBacktestVerdictSummary, buildZeroTradeCauses } from "../api/backtest-verdict";
import { summarizeStrategyIntent } from "./intent-summary";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");
const plainText = (html: string) => html.replace(/&gt;/g, ">").replace(/&lt;/g, "<").replace(/&amp;/g, "&");

const sma20: BuilderIndicator = {
  id: "sma_20",
  indicatorId: "sma",
  alias: "sma_20",
  displayName: "20일선",
  params: { period: 20 },
  output: "value",
};
const sma5: BuilderIndicator = {
  id: "sma_5",
  indicatorId: "sma",
  alias: "sma_5",
  displayName: "5일선",
  params: { period: 5 },
  output: "value",
};

const baseCondition: BuilderCondition = {
  id: "cond_1",
  left: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
  operator: "greater_than",
  right: { type: "value", value: 0 },
};

function renderConditionBuilderGroup(
  group: BuilderConditionGroup,
  indicators: BuilderIndicator[] = [sma20, sma5],
) {
  return renderToStaticMarkup(React.createElement(ConditionBuilder, {
    title: "매수(진입) 조건",
    conditionGroup: group,
    indicators,
    createIndicator: () => null,
    onAddIndicator: () => {},
    onAddCondition: () => {},
    onUpdateCondition: () => {},
    onRemoveCondition: () => {},
    onReorderConditions: () => {},
    onSetLogic: () => {},
    onChangeGroup: () => {},
    onOpenIndicatorCatalog: () => {},
  }));
}

function renderCondition(condition: BuilderCondition, indicators: BuilderIndicator[] = [sma20, sma5]) {
  return renderConditionBuilderGroup({ logic: "AND", conditions: [condition] }, indicators);
}

function makeState(patch: Partial<BuilderState> = {}): BuilderState {
  const metadata = { id: "test_strategy", name: "시험 전략", description: "", category: "custom", tags: [], author: "user" };
  const base: BuilderState = {
    metadata,
    indicators: [],
    entry: { logic: "AND", conditions: [] },
    trading: { logic: "AND", conditions: [] },
    exit: { logic: "AND", conditions: [] },
    risk: structuredClone(DEFAULT_RISK_MANAGEMENT),
    positionSizing: structuredClone(DEFAULT_POSITION_SIZING),
    algorithm: createInitialAlgorithmState({
      metadata,
      indicators: [],
      entry: { logic: "AND", conditions: [] },
      trading: { logic: "AND", conditions: [] },
      exit: { logic: "AND", conditions: [] },
      risk: structuredClone(DEFAULT_RISK_MANAGEMENT),
    }),
  };
  return { ...base, ...patch };
}

function makeRisk(patch: Partial<RiskManagement> = {}): RiskManagement {
  return { ...structuredClone(DEFAULT_RISK_MANAGEMENT), ...patch };
}

function makeSizing(patch: Partial<PositionSizing> = {}): PositionSizing {
  return { ...structuredClone(DEFAULT_POSITION_SIZING), ...patch };
}

function makeResult(patch: Partial<BacktestResult> = {}): BacktestResult {
  return {
    run_id: "bt-d568",
    engine: "rust",
    strategy_name: "시험 전략",
    start_date: "2026-01-02",
    end_date: "2026-06-30",
    interval: "1d",
    assumptions: {
      market: "kr",
      session: "J",
      venue: "krx",
      symbols: ["005930"],
      start_date: "2026-01-02",
      end_date: "2026-06-30",
      interval: "1d",
      initial_capital: 100_000_000,
      commission_rate: null,
      tax_rate: null,
      slippage: 0,
      fill_model: "candle_close",
      portfolio_allocation: "equal_static",
      membership_mode: "warn",
    },
    initial_capital: 100_000_000,
    final_capital: 100_000_000,
    net_profit: 0,
    net_profit_percent: 0,
    trades_count: 0,
    trades: [],
    equity_curve: {},
    metrics: {
      basic: { total_return: 0, annual_return: 0, max_drawdown: 0, start_equity: 100_000_000, end_equity: 100_000_000 },
      risk: { sharpe_ratio: 0, sortino_ratio: 0, calmar_ratio: 0, probabilistic_sharpe: 0 },
      greeks: { alpha: 0, beta: 0 },
      volatility: { annual_std_dev: 0, annual_variance: 0 },
      benchmark: { information_ratio: 0, tracking_error: 0, treynor_ratio: 0 },
      trading: { total_orders: 0, win_rate: 0, loss_rate: 0, avg_win: 0, avg_loss: 0, profit_loss_ratio: 0, profit_factor: 0, expectancy: 0, avg_holding_bars: 0, avg_holding_days: 0 },
      other: { total_fees: 0, portfolio_turnover: 0, estimated_capacity: 0, drawdown_recovery: 0 },
    },
    membership_mode: "warn",
    membership_evidence: [],
    ...patch,
  } as BacktestResult;
}

// ── S1 ─────────────────────────────────────────────────────────────────────

test("S1: 일반 연산자에서 breaks를 숨기고 저장된 breaks만 이전 호환 라벨로 유지한다", () => {
  const visible = getVisibleOperators("greater_than");
  assert.ok(visible.some((option) => option.value === "greater_than"));
  assert.ok(!visible.some((option) => option.value === "breaks"));

  const legacy = getVisibleOperators("breaks");
  assert.equal(legacy.find((option) => option.value === "breaks")?.label, LEGACY_BREAKS_LABEL);
  assert.equal(LEGACY_BREAKS_LABEL, "초과 (이전 호환 · >와 동일)");

  const normalHtml = plainText(renderCondition({ ...baseCondition, operator: "greater_than" }));
  assert.ok(!normalHtml.includes('value="breaks"'), "일반 조건은 breaks 항목을 렌더하지 않는다");
  assert.ok(!normalHtml.includes(LEGACY_BREAKS_LABEL));

  const legacyHtml = plainText(renderCondition({ ...baseCondition, operator: "breaks" }));
  assert.ok(legacyHtml.includes('value="breaks"'), "기존 저장 breaks는 현재 선택 항목으로 유지된다");
  assert.ok(legacyHtml.includes(LEGACY_BREAKS_LABEL), "이전 호환 라벨이 표시된다");
});

test("S1: 달력 모드 연산자 목록은 기존 그대로 보존한다", () => {
  const html = renderCondition({
    id: "cal_1",
    left: { type: "calendar", calendarField: "weekday" },
    operator: "equals",
    right: { type: "value", value: 0 },
  });
  assert.ok(html.includes("같음 (= 선택한 요일)"));
  assert.ok(html.includes("요일 구간 (예: 월~금)"));
  assert.ok(!html.includes("상향돌파"));
  assert.ok(!html.includes("연속 상승"));
});

// ── S2 ─────────────────────────────────────────────────────────────────────

test("S2: slopeBars가 비어 있거나 무효면 수식·가드레일 칩을 렌더하지 않는다 (Idle Zero-Clutter)", () => {
  for (const slopeBars of [undefined, 1]) {
    const html = renderCondition({ ...baseCondition, ...(slopeBars === undefined ? {} : { slopeBars }) });
    assert.ok(!html.includes('data-testid="slope-live-preview"'));
    assert.ok(!html.includes('data-testid="slope-unit-mismatch-guard"'));
  }
  assert.equal(slopeLivePreviewText(baseCondition, [sma20, sma5]), null);
  assert.equal(shouldShowSlopeUnitMismatchGuard(baseCondition), false);
});

test("S2: 유효 slopeBars + 가격·지표 우변이면 실시간 수식과 1클릭 단위 불일치 가드레일을 렌더한다", () => {
  const priceRight: BuilderCondition = { ...baseCondition, right: { type: "price", priceField: "close" }, slopeBars: 5 };
  const indicatorRight: BuilderCondition = { ...baseCondition, right: { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" }, slopeBars: 5 };

  for (const condition of [priceRight, indicatorRight]) {
    const html = renderCondition(condition);
    assert.ok(html.includes('data-testid="slope-live-preview"'));
    assert.ok(html.includes('data-testid="slope-unit-mismatch-guard"'));
    assert.ok(html.includes(SLOPE_UNIT_MISMATCH_TEXT));
    assert.ok(html.includes(SLOPE_UNIT_MISMATCH_FIX_LABEL));
    assert.ok(html.includes("비교값 0으로"));
  }

  const priceHtml = plainText(renderCondition(priceRight));
  assert.ok(priceHtml.includes("20일선(5봉 기울기) > 종가"));
  assert.equal(slopeLivePreviewText(priceRight, [sma20, sma5]), "20일선(5봉 기울기) > 종가");
  assert.equal(shouldShowSlopeUnitMismatchGuard(priceRight), true);
});

test("S2: 우변이 value면 경고 없이 실시간 수식만 렌더한다", () => {
  const condition: BuilderCondition = { ...baseCondition, right: { type: "value", value: 0 }, slopeBars: 5 };
  const html = renderCondition(condition);
  assert.ok(html.includes('data-testid="slope-live-preview"'));
  assert.ok(!html.includes('data-testid="slope-unit-mismatch-guard"'));
  assert.equal(slopeLivePreviewText(condition, [sma20, sma5]), "20일선(5봉 기울기) > 0");
  assert.equal(shouldShowSlopeUnitMismatchGuard(condition), false);
});

test("S2: between·rising·falling에서는 단위 불일치 가드레일을 렌더하지 않는다", () => {
  const between: BuilderCondition = {
    ...baseCondition,
    operator: "between",
    right: { type: "price", priceField: "close" },
    low: { type: "value", value: 0 },
    high: { type: "value", value: 10 },
    slopeBars: 5,
  };
  const rising: BuilderCondition = {
    ...baseCondition,
    operator: "rising",
    lookbackBars: 3,
    slopeBars: 5,
  };
  assert.equal(shouldShowSlopeUnitMismatchGuard(between), false);
  assert.equal(shouldShowSlopeUnitMismatchGuard(rising), false);
  assert.ok(!renderCondition(between).includes('data-testid="slope-unit-mismatch-guard"'));
  assert.ok(!renderCondition(rising).includes('data-testid="slope-unit-mismatch-guard"'));
  assert.equal(slopeLivePreviewText(between, [sma20, sma5]), "20일선(5봉 기울기) 0 ~ 10");
  assert.ok(renderCondition(between).includes('data-testid="slope-live-preview"'));
});

// ── S3 ─────────────────────────────────────────────────────────────────────

test("S3: 오른쪽 값 보정 칩은 없음/오류일 때 미렌더하고 유효 숫자일 때만 수식을 보여준다", () => {
  const idle = renderCondition({ ...baseCondition, right: { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" } });
  assert.ok(!idle.includes('data-testid="compare-op-preview"'));

  const noScalar: BuilderCondition = {
    ...baseCondition,
    compareOperation: "mul",
    right: { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" },
  };
  const divZero: BuilderCondition = {
    ...baseCondition,
    compareOperation: "div",
    compareScalar: 0,
    right: { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" },
  };
  assert.ok(!renderCondition(noScalar).includes('data-testid="compare-op-preview"'));
  assert.ok(!renderCondition(divZero).includes('data-testid="compare-op-preview"'));
  assert.equal(compareOperationProblem("div", 0), "0으로 나눌 수 없습니다.");

  assert.equal(compareOperationPreviewText("20일선", "mul", 1.03), "→ 20일선 × 1.03 (+3%)");
  assert.equal(compareOperationPreviewText("20일선", "mul", 0.97), "→ 20일선 × 0.97 (−3%)");
  assert.equal(compareOperationPreviewText("20일선", "mul", 2), "→ 20일선 × 2");
  assert.equal(compareOperationPreviewText("종가", "add", 500), "→ 종가 + 500");
  assert.equal(compareOperationPreviewText("종가", "sub", 500), "→ 종가 − 500");
  assert.equal(compareOperationPreviewText("종가", "div", 2), "→ 종가 ÷ 2");
  assert.equal(compareOperationPreviewText("20일선", undefined, 1.03), null);
  assert.equal(compareOperationPreviewText("20일선", "mul", undefined), null);

  const mulHtml = plainText(renderCondition({
    ...baseCondition,
    compareOperation: "mul",
    compareScalar: 1.03,
    right: { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" },
  }));
  assert.ok(mulHtml.includes('data-testid="compare-op-preview"'));
  assert.ok(mulHtml.includes("→ 5일선 × 1.03 (+3%)"));

  const subHtml = plainText(renderCondition({
    ...baseCondition,
    compareOperation: "sub",
    compareScalar: 500,
    right: { type: "price", priceField: "close" },
  }));
  assert.ok(subHtml.includes("→ 종가 − 500"));
});

// ── S4 ─────────────────────────────────────────────────────────────────────

test("S4: 그룹 negate가 켜졌을 때만 드모르간 1줄 번역 칩을 루트·중첩 모두 렌더한다", () => {
  const condition = { ...baseCondition, right: { type: "value" as const, value: 0 } };

  const idleRoot = renderConditionBuilderGroup({ logic: "AND", conditions: [condition] });
  assert.ok(!idleRoot.includes('data-testid="group-negate-hint"'));

  const idleNested = renderConditionBuilderGroup({
    logic: "AND",
    conditions: [],
    groups: [{ logic: "OR", conditions: [condition] }],
  });
  assert.ok(!idleNested.includes('data-testid="group-negate-hint"'));

  const rootAnd = renderConditionBuilderGroup({ logic: "AND", conditions: [condition], negate: true });
  assert.ok(rootAnd.includes('data-testid="group-negate-hint"'));
  assert.ok(rootAnd.includes("NOT(AND) · 조건 중 하나라도 거짓이면 참"));

  const nestedOr = renderConditionBuilderGroup({
    logic: "AND",
    conditions: [],
    groups: [{ logic: "OR", conditions: [condition], negate: true }],
  });
  assert.ok(nestedOr.includes('data-testid="group-negate-hint"'));
  assert.ok(nestedOr.includes("NOT(OR) · 모든 조건이 거짓일 때만 참"));

  assert.equal(groupNegateHint("AND"), "NOT(AND) · 조건 중 하나라도 거짓이면 참");
  assert.equal(groupNegateHint("OR"), "NOT(OR) · 모든 조건이 거짓일 때만 참");
});

// ── S5 ─────────────────────────────────────────────────────────────────────

test("S5: 시간 조건이 없거나 봉 수가 오류면 요약 칩을 렌더하지 않고, 유효할 때만 렌더한다", () => {
  assert.ok(!renderCondition(baseCondition).includes('data-testid="temporal-preview"'));
  assert.equal(temporalPreviewText(undefined), null);

  const invalid: BuilderCondition = { ...baseCondition, temporal: { kind: "within_bars", bars: 0 } };
  assert.ok(!renderCondition(invalid).includes('data-testid="temporal-preview"'));
  assert.equal(temporalPreviewText(invalid.temporal), null);

  const within: BuilderCondition = { ...baseCondition, temporal: { kind: "within_bars", bars: 3 } };
  const withinHtml = renderCondition(within);
  assert.ok(withinHtml.includes('data-testid="temporal-preview"'));
  assert.ok(withinHtml.includes("최근 3봉 중 1번이라도 맞으면 유지"));
  assert.equal(temporalPreviewText(within.temporal), "최근 3봉 중 1번이라도 맞으면 유지");

  const consecutive: BuilderCondition = { ...baseCondition, temporal: { kind: "consecutive_bars", bars: 4 } };
  const consecutiveHtml = renderCondition(consecutive);
  assert.ok(consecutiveHtml.includes('data-testid="temporal-preview"'));
  assert.ok(consecutiveHtml.includes("4봉 연속 맞을 때만 참"));
  assert.equal(temporalPreviewText(consecutive.temporal), "4봉 연속 맞을 때만 참");
});

// ── S6 ─────────────────────────────────────────────────────────────────────

test("S6: 현재 종목·실행 봉의 forming에서만 리페인팅 칩을 렌더하고 외부 시리즈 경고는 유지한다", () => {
  const selfForming: BuilderCondition = {
    ...baseCondition,
    right: { type: "value", value: 0 },
    candleScope: { seriesTarget: "self", timeframe: "context", reference: "forming", offsetBars: 1 },
  };
  const selfHtml = renderCondition(selfForming);
  assert.ok(selfHtml.includes('data-testid="forming-repaint-hint"'));
  assert.ok(selfHtml.includes("진행 중인 봉은 마감 전까지 값이 바뀌어 신호가 흔들릴 수 있어요"));
  assert.equal(shouldShowFormingRepaintHint("forming", "self", "context"), true);

  const externalForming: BuilderCondition = {
    ...baseCondition,
    right: { type: "value", value: 0 },
    candleScope: { seriesTarget: "kospi", timeframe: "1d", reference: "forming", offsetBars: 1 },
  };
  const externalHtml = renderCondition(externalForming);
  assert.ok(!externalHtml.includes('data-testid="forming-repaint-hint"'));
  assert.ok(externalHtml.includes("백테스트가 이 조건을 거부합니다"));
  assert.equal(shouldShowFormingRepaintHint("forming", "kospi", "1d"), false);

  const otherTimeframe: BuilderCondition = {
    ...baseCondition,
    right: { type: "value", value: 0 },
    candleScope: { seriesTarget: "self", timeframe: "5m", reference: "forming", offsetBars: 1 },
  };
  assert.ok(!renderCondition(otherTimeframe).includes('data-testid="forming-repaint-hint"'));
  assert.ok(renderCondition(otherTimeframe).includes("백테스트가 이 조건을 거부합니다"));
});

test("S6: closed_offset 라벨은 기본 축과 외부/타주기 축을 동적으로 구분한다", () => {
  const defaultScope: BuilderCondition = {
    ...baseCondition,
    right: { type: "value", value: 0 },
    candleScope: { seriesTarget: "self", timeframe: "context", reference: "closed_offset", offsetBars: 2 },
  };
  const defaultHtml = renderCondition(defaultScope);
  assert.ok(defaultHtml.includes("실행 봉 기준 최근 완성봉에서 몇 봉 전"));
  assert.ok(!defaultHtml.includes("최근 완성봉으로부터 몇 봉 전"));

  const externalScope: BuilderCondition = {
    ...baseCondition,
    right: { type: "value", value: 0 },
    candleScope: { seriesTarget: "kospi", timeframe: "1d", reference: "closed_offset", offsetBars: 2 },
  };
  const externalHtml = renderCondition(externalScope);
  assert.ok(externalHtml.includes("[KOSPI · 일봉] 기준 최근 완성봉에서 몇 봉 전"));

  const otherTimeframeScope: BuilderCondition = {
    ...baseCondition,
    right: { type: "value", value: 0 },
    candleScope: { seriesTarget: "self", timeframe: "5m", reference: "closed_offset", offsetBars: 2 },
  };
  assert.ok(renderCondition(otherTimeframeScope).includes("[현재 종목 · 5분봉] 기준 최근 완성봉에서 몇 봉 전"));
  assert.equal(closedOffsetAxisLabel("KOSPI", "일봉", false), "[KOSPI · 일봉] 기준 최근 완성봉에서 몇 봉 전");
  assert.equal(closedOffsetAxisLabel("KOSPI", "일봉", true), "실행 봉 기준 최근 완성봉에서 몇 봉 전");
});

// ── S7 ─────────────────────────────────────────────────────────────────────

test("S7: RiskManager는 risk_pct+손절꺼짐과 r_multiple+손절꺼짐에서 1클릭 손절 5% 버튼을 렌더하고 정상 상태는 조용하다", () => {
  const idleHtml = renderToStaticMarkup(React.createElement(RiskManager, {
    risk: makeRisk(),
    onChange: () => {},
    positionSizing: makeSizing({ enabled: false }),
  }));
  assert.ok(!idleHtml.includes("손절 5% 켜기"));

  const riskPctNoStop = renderToStaticMarkup(React.createElement(RiskManager, {
    risk: makeRisk(),
    onChange: () => {},
    positionSizing: makeSizing({ enabled: true, basis: "risk_pct", value: 1, fixedCash: null }),
  }));
  assert.ok(riskPctNoStop.includes("손절 5% 켜기"));
  assert.ok(riskPctNoStop.includes("진입 크기가 <strong>손절폭 기준</strong>입니다."));

  const riskPctFixedCash = renderToStaticMarkup(React.createElement(RiskManager, {
    risk: makeRisk(),
    onChange: () => {},
    positionSizing: makeSizing({ enabled: true, basis: "risk_pct", value: 1, fixedCash: 500_000 }),
  }));
  assert.ok(!riskPctFixedCash.includes("손절 5% 켜기"));

  const rMultipleNoStop = renderToStaticMarkup(React.createElement(RiskManager, {
    risk: makeRisk({
      takeProfit: { ...makeRisk().takeProfit, enabled: true, basis: "r_multiple", rMultiple: 2 },
    }),
    onChange: () => {},
    positionSizing: makeSizing({ enabled: false }),
  }));
  assert.ok(rMultipleNoStop.includes("손절 5% 켜기"));
  assert.ok(rMultipleNoStop.includes("R배수 익절은 손절이 켜져 있어야 합니다."));

  const withStop = renderToStaticMarkup(React.createElement(RiskManager, {
    risk: makeRisk({
      stopLoss: { ...makeRisk().stopLoss, enabled: true, percent: 5 },
      takeProfit: { ...makeRisk().takeProfit, enabled: true, basis: "r_multiple", rMultiple: 2 },
    }),
    onChange: () => {},
    positionSizing: makeSizing({ enabled: false }),
  }));
  assert.ok(!withStop.includes("손절 5% 켜기"));
  assert.ok(!withStop.includes("R배수 익절은 손절이 켜져 있어야 합니다."));
});

test("S7: StrategyEditor 핵심 리스크 카드가 고정 금액 우선 칩·disabled·risk_pct 가드레일·r_multiple 버튼을 연결한다", () => {
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(editor, /const hasFixedCash = typeof sizing\?\.fixedCash === "number" && sizing\.fixedCash > 0;/);
  assert.match(editor, /aria-label="진입 비중 기준"[^>]*disabled=\{hasFixedCash\}/);
  assert.match(editor, /aria-label="진입 비중 값"[^>]*disabled=\{hasFixedCash\}/);
  assert.match(editor, /data-testid="core-sizing-fixed-cash-chip"[\s\S]*?고정 금액 우선 적용/);
  assert.match(editor, /data-testid="core-risk-pct-needs-stoploss"[\s\S]*?손절이 꺼져 있으면 0주\(미진입\)로 건너뛰어요/);
  assert.match(editor, /data-testid="core-risk-pct-needs-stoploss"[\s\S]*?onClick=\{quickStopLoss\}[\s\S]*?손절 5% 켜기/);
  assert.match(editor, /takeProfitNeedsStopLoss = risk\.takeProfit\.enabled && risk\.takeProfit\.basis === "r_multiple" && !risk\.stopLoss\.enabled/);
  assert.match(editor, /takeProfitNeedsStopLoss[\s\S]*?onClick=\{quickStopLoss\}[\s\S]*?손절 5% 켜기/);
  assert.match(editor, /const quickStopLoss = \(\) => builder\.setRisk\(\{ stopLoss: \{ \.\.\.state\.risk\.stopLoss, enabled: true, basis: "entry_pct", percent: 5 \} \}\);/);

  const riskManager = read("../../components/strategy-editor/editors/RiskManager.tsx");
  assert.match(riskManager, /const quickStopLoss = \(\) =>\s*onChange\(\{ stopLoss: \{ \.\.\.risk\.stopLoss, enabled: true, basis: "entry_pct", percent: 5 \} \}\);/);
  assert.match(riskManager, /needsStopLoss[\s\S]*?onClick=\{quickStopLoss\}[\s\S]*?손절 5% 켜기/);
  assert.match(riskManager, /rNeedsStop[\s\S]*?onClick=\{quickStopLoss\}[\s\S]*?손절 5% 켜기/);
});

// ── S8 ─────────────────────────────────────────────────────────────────────

test("S8: 의도 점검 카드는 단순 비교 경고 + 재진입 대기 꺼짐 + 콜백이 있을 때만 손절 후 3봉 대기 버튼을 렌더한다", () => {
  const card = read("../../components/strategy-editor/StrategyIntentSummaryCard.tsx");
  assert.match(card, /onAddReentryCooldown\?: \(\) => void;/);
  assert.match(card, /warning\.code === "simple_comparison_no_cross"/);
  assert.match(card, /!state\.risk\.reentryCooldown\?\.enabled/);
  assert.match(card, /onAddReentryCooldown/);
  assert.match(card, /onClick=\{onAddReentryCooldown\}[\s\S]*?손절 후 3봉 대기/);

  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(editor, /const quickReentryCooldown = \(\) => builder\.setRisk\(\{ reentryCooldown: \{ enabled: true, bars: 3, after: "loss_exit" \} \}\);/);
  assert.match(editor, /onAddReentryCooldown=\{quickReentryCooldown\}/);

  // 상태 검증: 단순 비교 조건은 simple_comparison_no_cross 경고를 만들고, 재진입 대기를 켜면 조건이 닫힌다.
  const state = makeState({
    entry: {
      logic: "AND",
      conditions: [{ id: "c1", left: { type: "price", priceField: "close" }, operator: "greater_than", right: { type: "value", value: 0 } }],
    },
  });
  const summary = summarizeStrategyIntent(state, null);
  assert.ok(summary.warnings.some((warning) => warning.code === "simple_comparison_no_cross"));
  assert.equal(Boolean(state.risk.reentryCooldown?.enabled), false);
  const enabledState = { ...state, risk: { ...state.risk, reentryCooldown: { enabled: true, bars: 3, after: "loss_exit" as const } } };
  assert.equal(Boolean(enabledState.risk.reentryCooldown?.enabled), true);
});

// ── S9 ─────────────────────────────────────────────────────────────────────

test("S9: buildZeroTradeCauses는 warmup_shortage를 항상 1순위로 유지한다", () => {
  const zero = makeResult({
    data_warnings: ["준비 자료 부족: 005930 self 1d — 시작 전 확보 0 / 요구 21, 영향 20봉 (2026-11-10 ~ 2026-12-07)"],
  });
  const riskPctYaml = [
    "version: '1.2'",
    "strategy:",
    "  position_sizing:",
    "    basis: risk_pct",
    "    value: 1",
    "risk:",
    "  stop_loss:",
    "    enabled: false",
  ].join("\n");
  const causes = buildZeroTradeCauses(zero, riskPctYaml);
  assert.equal(causes[0]?.kind, "warmup_shortage");
  assert.equal(causes[0]?.rank, 1);
  assert.ok(causes.some((cause) => cause.kind === "risk_pct_without_stop_loss"));
});

test("S9: risk_pct + 손절 꺼짐 YAML만 risk_pct_without_stop_loss로 감지한다", () => {
  const zero = makeResult();
  const riskYaml = (sizing: Record<string, unknown>, stopLoss: Record<string, unknown> | undefined = undefined) => [
    "version: '1.2'",
    "strategy:",
    "  position_sizing:",
    ...Object.entries(sizing).map(([key, value]) => `    ${key}: ${String(value)}`),
    "risk:",
    ...(stopLoss ? ["  stop_loss:", ...Object.entries(stopLoss).map(([key, value]) => `    ${key}: ${String(value)}`)] : []),
  ].join("\n");

  const riskPct = riskYaml({ basis: "risk_pct", value: 1 });
  const causes = buildZeroTradeCauses(zero, riskPct);
  const riskCause = causes.find((cause) => cause.kind === "risk_pct_without_stop_loss");
  assert.ok(riskCause);
  assert.equal(riskCause?.title, "손절폭 기준 진입인데 손절이 꺼져 있어요");
  assert.equal(riskCause?.description, "손절 거리를 계산할 수 없어 모든 진입이 0주로 건너뛰어집니다.");
  // risk 원인이 있으면 no_signal_match 순위는 뒤로 밀린다.
  assert.equal(causes.find((cause) => cause.kind === "no_signal_match")?.rank, 2);
  const summary = buildBacktestVerdictSummary(zero, { activeYaml: riskPct });
  assert.equal(summary.zeroTradeCauses?.[0]?.kind, "risk_pct_without_stop_loss");

  // risk.position_sizing 경로도 감지한다.
  const legacyPath = [
    "version: '1.2'",
    "strategy: {}",
    "risk:",
    "  position_sizing:",
    "    basis: risk_pct",
    "    value: 1",
  ].join("\n");
  assert.ok(buildZeroTradeCauses(zero, legacyPath).some((cause) => cause.kind === "risk_pct_without_stop_loss"));

  assert.ok(!buildZeroTradeCauses(zero, riskYaml({ basis: "risk_pct", value: 1, fixed_cash: 500000 })).some((cause) => cause.kind === "risk_pct_without_stop_loss"));
  assert.ok(!buildZeroTradeCauses(zero, riskYaml({ basis: "risk_pct", value: 1 }, { enabled: true, percent: 5 })).some((cause) => cause.kind === "risk_pct_without_stop_loss"));
  assert.ok(!buildZeroTradeCauses(zero, riskYaml({ basis: "risk_pct", value: 1, enabled: false })).some((cause) => cause.kind === "risk_pct_without_stop_loss"));
  assert.ok(!buildZeroTradeCauses(zero, riskYaml({ basis: "equity_pct", value: 10 })).some((cause) => cause.kind === "risk_pct_without_stop_loss"));

  // 잘못된 YAML·비객체 YAML도 throw하지 않는다.
  for (const bad of ["{{not yaml", "just a string", "- list", ""]) {
    assert.doesNotThrow(() => buildZeroTradeCauses(zero, bad));
    assert.ok(!buildZeroTradeCauses(zero, bad).some((cause) => cause.kind === "risk_pct_without_stop_loss"));
  }

  // warmup/risk가 없으면 no_signal_match가 1순위를 유지한다.
  const plainCauses = buildZeroTradeCauses(zero);
  assert.equal(plainCauses[0]?.kind, "no_signal_match");
  assert.equal(plainCauses[0]?.rank, 1);
});

test("S9: 분봉(5m) + warmup 없음일 때만 minute_data_missing을 마지막 참고 원인으로 추가한다", () => {
  const minute = makeResult({ interval: "5m", assumptions: { ...makeResult().assumptions!, interval: "5m" } });
  const causes = buildZeroTradeCauses(minute);
  const minuteCause = causes.find((cause) => cause.kind === "minute_data_missing");
  assert.ok(minuteCause);
  assert.equal(minuteCause?.title, "분봉 데이터가 비어 있을 수 있어요");
  assert.equal(minuteCause?.description, "분봉 백테스트는 1분봉 수집이 켜진 종목만 실행됩니다. 내 수집 종목에서 분봉 수집 상태를 확인해 보세요.");
  assert.equal(causes[causes.length - 1]?.kind, "minute_data_missing");

  const minuteFromAssumptionsOnly = makeResult({
    interval: undefined as unknown as string,
    assumptions: { ...makeResult().assumptions!, interval: "15m" },
  });
  assert.ok(buildZeroTradeCauses(minuteFromAssumptionsOnly).some((cause) => cause.kind === "minute_data_missing"));

  const daily = makeResult({ interval: "1d", assumptions: { ...makeResult().assumptions!, interval: "1d" } });
  assert.ok(!buildZeroTradeCauses(daily).some((cause) => cause.kind === "minute_data_missing"));

  const minuteWithWarmup = makeResult({
    interval: "5m",
    assumptions: { ...makeResult().assumptions!, interval: "5m" },
    data_warnings: ["준비 자료 부족: 005930 self 5m — 시작 전 확보 0 / 요구 30, 영향 25봉 (2026-11-10 ~ 2026-11-14)"],
  });
  assert.ok(!buildZeroTradeCauses(minuteWithWarmup).some((cause) => cause.kind === "minute_data_missing"));

  const summary = buildBacktestVerdictSummary(minute);
  assert.ok(summary.zeroTradeCauses?.some((cause) => cause.kind === "minute_data_missing"));
});

test("S9: backtest 페이지가 activeYaml을 넘기고 두 새 원인에 CTA 링크를 렌더한다", () => {
  const page = read("../../app/backtest/page.tsx");
  assert.match(page, /buildBacktestVerdictSummary\(result, \{[\s\S]*?activeYaml,[\s\S]*?\}\)/);
  assert.match(page, /cause\.kind === "risk_pct_without_stop_loss"/);
  assert.match(page, /href="\/strategies"[\s\S]*?전략 만들기에서 손절 켜기/);
  assert.match(page, /cause\.kind === "minute_data_missing"/);
  assert.match(page, /href="\/markets"[\s\S]*?내 수집 종목 확인/);
});

test("P3: SymbolOmnibox Escape 강제 포커스로 드롭다운이 다시 열리지 않도록 suppress 가드가 있다", () => {
  const source = read("../../components/markets/SymbolOmnibox.tsx");
  assert.match(source, /const suppressNextFocusOpenRef = useRef\(false\);/);
  assert.match(source, /suppressNextFocusOpenRef\.current = true;[\s\S]*?inputRef\.current\?\.focus\(\);[\s\S]*?setPanelOpen\(false\);/);
  assert.match(source, /onFocus=\{\(\) => \{ if \(trimmed\) setPanelOpen\(true\); \}\}/);
  assert.match(source, /onFocusCapture=\{\(event\) => \{[\s\S]*?suppressNextFocusOpenRef\.current[\s\S]*?event\.stopPropagation\(\);/);
  assert.match(source, /const \[panelOpen, setPanelOpen\] = useState\(false\);/);
});

test("D568: 새 스마트 UX 문구와 수정 파일에 금지어가 없다", () => {
  const banned = ["운영자", "런북", "SLA", "req/s", "lean-", "내부 저장 ID", "self 1d", "후보 검사"];
  const files = [
    "../../components/strategy-editor/editors/ConditionBuilder.tsx",
    "../../components/strategy-editor/StrategyEditor.tsx",
    "../../components/strategy-editor/StrategyIntentSummaryCard.tsx",
    "../../components/strategy-editor/editors/RiskManager.tsx",
    "../api/backtest-verdict.ts",
    "../../app/backtest/page.tsx",
    "../../components/markets/SymbolOmnibox.tsx",
    "../../app/globals.css",
    "./condition-smart-hints.ts",
  ];
  for (const rel of files) {
    const source = read(rel);
    for (const word of banned) {
      assert.ok(!source.includes(word), `${rel} contains banned word: ${word}`);
    }
  }
  const newCopy = [
    LEGACY_BREAKS_LABEL,
    SLOPE_UNIT_MISMATCH_TEXT,
    SLOPE_UNIT_MISMATCH_FIX_LABEL,
    "고정 금액 우선 적용",
    "손절이 꺼져 있으면 0주(미진입)로 건너뛰어요",
    "손절 5% 켜기",
    "손절 후 3봉 대기",
    "손절폭 기준 진입인데 손절이 꺼져 있어요",
    "분봉 데이터가 비어 있을 수 있어요",
    "진행 중인 봉은 마감 전까지 값이 바뀌어 신호가 흔들릴 수 있어요",
  ];
  for (const text of newCopy) {
    for (const word of banned) assert.ok(!text.includes(word), `new copy contains banned word: ${word}`);
  }
  // CSS는 정의된 --ds-* 토큰만 참조한다.
  const css = read("../../app/globals.css");
  assert.match(css, /\.se-smart-chip\s*\{/);
  assert.match(css, /\.se-smart-chip--info\s*\{/);
  assert.match(css, /\.se-smart-chip--warn\s*\{/);
  assert.match(css, /\.se-smart-chip-btn\s*\{/);
  assert.ok(!css.includes("--ds-warning-soft"));
});

test("D568 polish: 스마트 칩 모서리·리스크 카드 줄바꿈 폭·기울기 줄 구조 회귀를 막는다", () => {
  const css = read("../../app/globals.css");
  const smartChipBlock = css.match(/\.se-smart-chip\s*\{([^}]*)\}/)?.[1] ?? "";
  assert.match(smartChipBlock, /padding:\s*4px 10px;/);
  assert.match(smartChipBlock, /border-radius:\s*var\(--ds-radius-md\);/);
  const smartChipBtnBlock = css.match(/\.se-smart-chip-btn\s*\{([^}]*)\}/)?.[1] ?? "";
  assert.match(smartChipBtnBlock, /border-radius:\s*var\(--ds-radius-full\);/);

  const riskSelectBlock = css.match(/\.se-risk-controls--wrap \.ds-select\s*\{([^}]*)\}/)?.[1] ?? "";
  assert.match(riskSelectBlock, /flex:\s*1 1 140px;/);
  const riskInputBlock = css.match(/\.se-risk-controls--wrap \.ds-input\s*\{([^}]*)\}/)?.[1] ?? "";
  assert.match(riskInputBlock, /flex:\s*1 1 72px;/);

  const strategyEditor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(
    strategyEditor,
    /<span className="ds-prose-sm">진입 비중<\/span>[\s\S]*?className="se-risk-controls se-risk-controls--wrap"/,
  );

  const conditionBuilder = read("../../components/strategy-editor/editors/ConditionBuilder.tsx");
  assert.match(
    conditionBuilder,
    /<div className="mt-2 flex flex-wrap items-center gap-2">\s*<span>기울기 기간\(봉\)<\/span>/,
  );
  assert.ok(
    !conditionBuilder.includes('<label className="mt-2 flex flex-wrap items-center gap-2">'),
    "기울기 기간 줄은 label로 감싸지 않는다",
  );
});
