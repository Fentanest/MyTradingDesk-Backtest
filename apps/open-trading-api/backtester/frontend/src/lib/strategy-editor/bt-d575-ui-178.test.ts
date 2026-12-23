import assert from "node:assert/strict";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type {
  BuilderCondition,
  BuilderIndicator,
  BuilderState,
} from "@/generated/frontend-shared/strategy/builder-types";
import {
  ALL_INDICATORS,
  CANDLESTICK_PATTERNS,
  INDICATORS,
  getIndicatorById,
} from "@/generated/frontend-shared/strategy/constants";
import { INITIAL_STATE } from "@/hooks/useStrategyBuilder";
import { buildStrategyIntentStrip } from "./intent-strip";
import { formatIntentCondition, summarizeStrategyIntent } from "./intent-summary";
import { summarizeGraphNodeTitle } from "./graph-node-summary";
import { getIndicatorOutputLabel } from "./display-labels";
import { ConditionBuilder, isSelfComparingCondition } from "../../components/strategy-editor/editors/ConditionBuilder";
import { IndicatorSelector } from "../../components/strategy-editor/editors/IndicatorSelector";

function makeIndicator(
  alias: string,
  indicatorId: string,
  params: Record<string, number | string> = {},
): BuilderIndicator {
  return { id: alias, indicatorId, alias, params, output: "value" };
}

function makeCondition(
  alias: string,
  output: string | undefined,
  operator: BuilderCondition["operator"] = "greater_than",
): BuilderCondition {
  return {
    id: `cond_${alias}_${output ?? "value"}`,
    left: { type: "indicator", indicatorAlias: alias, indicatorOutput: output },
    operator,
    right: { type: "value", value: 10 },
  };
}

function stateWithEntry(
  indicators: BuilderIndicator[],
  condition: BuilderCondition,
): BuilderState {
  return {
    ...INITIAL_STATE,
    indicators,
    entry: { logic: "AND", conditions: [condition] },
  };
}

function renderConditionBuilder(
  condition: BuilderCondition,
  indicators: BuilderIndicator[] = [],
): string {
  return renderToStaticMarkup(React.createElement(ConditionBuilder, {
    title: "매수(진입) 조건",
    conditionGroup: { logic: "AND", conditions: [condition] },
    indicators,
    createIndicator: () => null,
    onAddIndicator: () => {},
    onAddCondition: () => {},
    onUpdateCondition: () => {},
    onRemoveCondition: () => {},
    onReorderConditions: () => {},
    onSetLogic: () => {},
    onOpenIndicatorCatalog: () => {},
  }));
}

const multiOutputIndicators = INDICATORS.flatMap((definition) => {
  const outputs = (definition.outputs ?? []).filter((output) => output.id !== "value");
  if (outputs.length === 0) return [];
  return [{ definition, outputs }];
});

test("D575 P1-4: 33지표·83개 비-value 출력은 요약·스트립·구조도에서 원시 영문 키를 노출하지 않는다", () => {
  assert.equal(INDICATORS.length, 112);
  assert.equal(multiOutputIndicators.length, 33);
  const totalOutputs = multiOutputIndicators.reduce((sum, entry) => sum + entry.outputs.length, 0);
  assert.equal(totalOutputs, 83);

  for (const { definition, outputs } of multiOutputIndicators) {
    const alias = `${definition.id}_1`;
    const indicator = makeIndicator(alias, definition.id);
    for (const output of outputs) {
      const outputName = getIndicatorOutputLabel(definition.id, output.id);
      assert.ok(outputName, `${definition.id}.${output.id} must resolve an output label`);
      const rawKey = `.${output.id}`;

      const condition = makeCondition(alias, output.id);
      const formatted = formatIntentCondition(condition, [indicator], []);
      assert.ok(!formatted.includes(rawKey), `${definition.id}.${output.id} leaked in formatIntentCondition: ${formatted}`);
      assert.ok(formatted.includes(outputName), `${definition.id}.${output.id} missing output label in formatIntentCondition: ${formatted}`);

      const state = stateWithEntry([indicator], condition);
      const summary = summarizeStrategyIntent(state, null);
      const summaryText = JSON.stringify(summary);
      assert.ok(!summaryText.includes(rawKey), `${definition.id}.${output.id} leaked in summarizeStrategyIntent`);
      assert.ok(summaryText.includes(outputName), `${definition.id}.${output.id} missing output label in summarizeStrategyIntent`);

      const strip = buildStrategyIntentStrip(state, summary);
      assert.ok(!strip.text.includes(rawKey), `${definition.id}.${output.id} leaked in intent strip: ${strip.text}`);
      assert.ok(strip.text.includes(outputName), `${definition.id}.${output.id} missing output label in intent strip: ${strip.text}`);

      const node = (prefix: "left" | "right", key: "new" | "legacy") => summarizeGraphNodeTitle({
        id: `node_${definition.id}_${output.id}_${prefix}_${key}`,
        kind: "condition",
        title: "조건·비교·연산",
        position: { x: 0, y: 0 },
        data: prefix === "left"
          ? {
              mode: "condition",
              left_type: "indicator",
              left_indicator_alias: alias,
              [key === "new" ? "left_output" : "left_indicator_output"]: output.id,
              operator: "cross_above",
              right_type: "value",
              right_value: 10,
            }
          : {
              mode: "condition",
              left_type: "value",
              left_value: 0,
              operator: "cross_above",
              right_type: "indicator",
              right_indicator_alias: alias,
              [key === "new" ? "right_output" : "right_indicator_output"]: output.id,
            },
      }, { indicators: [indicator] });
      for (const prefix of ["left", "right"] as const) {
        for (const key of ["new", "legacy"] as const) {
          const titleText = node(prefix, key);
          assert.ok(!titleText.includes(rawKey), `${definition.id}.${output.id} leaked in graph ${prefix} ${key}: ${titleText}`);
          assert.ok(titleText.includes(outputName), `${definition.id}.${output.id} missing output label in graph ${prefix} ${key}: ${titleText}`);
        }
      }

      const expressionTitle = summarizeGraphNodeTitle({
        id: `expr_${definition.id}_${output.id}`,
        kind: "condition",
        title: "조건·비교·연산",
        position: { x: 0, y: 0 },
        data: { expression: `${alias}.${output.id} > 10` },
      }, { indicators: [indicator] });
      assert.ok(!expressionTitle.includes(rawKey), `${definition.id}.${output.id} leaked in graph expression: ${expressionTitle}`);
      assert.ok(expressionTitle.includes(outputName), `${definition.id}.${output.id} missing output label in graph expression: ${expressionTitle}`);

      const directIdTitle = summarizeGraphNodeTitle({
        id: `direct_${definition.id}_${output.id}`,
        kind: "condition",
        title: "조건·비교·연산",
        position: { x: 0, y: 0 },
        data: { expression: `${definition.id}.${output.id} > 10` },
      }, { indicators: [] });
      assert.ok(!directIdTitle.includes(rawKey), `${definition.id}.${output.id} leaked in direct expression: ${directIdTitle}`);
      assert.ok(directIdTitle.includes(outputName), `${definition.id}.${output.id} missing output label in direct expression: ${directIdTitle}`);
    }
  }
  assert.ok(ALL_INDICATORS.length >= 178);
});

test("D575 P1-5: 캔들스틱 66종은 원시 영문 별칭 대신 한국어 패턴명을 표시한다", () => {
  assert.equal(CANDLESTICK_PATTERNS.length, 66);
  for (const pattern of CANDLESTICK_PATTERNS) {
    assert.ok(pattern.nameKo.trim().length > 0);
    const alias = `${pattern.id}_1`;
    const condition: BuilderCondition = {
      id: `candle_${pattern.id}`,
      isCandlestick: true,
      candlestickAlias: alias,
      candlestickSignal: "bullish",
      left: { type: "value", value: 0 },
      operator: "greater_than",
      right: { type: "value", value: 0 },
    };
    const state = stateWithEntry([], condition);
    const summary = summarizeStrategyIntent(state, null);
    const strip = buildStrategyIntentStrip(state, summary);
    const entryText = strip.segments.find((segment) => segment.id === "entry")?.text ?? "";
    assert.ok(entryText.includes(pattern.nameKo), `${pattern.id} must show ${pattern.nameKo}: ${entryText}`);
    assert.ok(!strip.text.includes(alias), `${pattern.id} raw alias leaked: ${strip.text}`);
    assert.ok(!strip.text.includes(pattern.id), `${pattern.id} raw id leaked: ${strip.text}`);
    const formatted = formatIntentCondition(condition, [], []);
    assert.ok(formatted.includes(pattern.nameKo), `${pattern.id} missing Korean name in formatIntentCondition: ${formatted}`);
    assert.ok(!formatted.includes(alias), `${pattern.id} raw alias leaked in formatIntentCondition: ${formatted}`);
  }
});

test("D575 P1-6: 다중출력 교차 8지표는 출력명과 올바른 조사를 구조도 제목에 표시한다", () => {
  const cases: Array<{
    id: string;
    leftOutput: string;
    rightOutput: string;
    expected: string;
  }> = [
    { id: "macd", leftOutput: "value", rightOutput: "signal", expected: "MACD가 MACD 시그널선을 위로 돌파" },
    { id: "ppo", leftOutput: "value", rightOutput: "histogram", expected: "PPO가 PPO 히스토그램을 위로 돌파" },
    { id: "aroon", leftOutput: "aroon_up", rightOutput: "aroon_down", expected: "아룬 Aroon Up가 아룬 Aroon Down을 위로 돌파" },
    { id: "tsi", leftOutput: "value", rightOutput: "signal", expected: "TSI가 TSI 시그널을 위로 돌파" },
    { id: "kvo", leftOutput: "value", rightOutput: "signal", expected: "클링거 거래량이 클링거 거래량 시그널을 위로 돌파" },
    { id: "ichimoku", leftOutput: "tenkan", rightOutput: "kijun", expected: "일목균형표 텐칸선이 일목균형표 기준선을 위로 돌파" },
    { id: "vortex", leftOutput: "plus_vi", rightOutput: "minus_vi", expected: "볼텍스 +VI가 볼텍스 -VI를 위로 돌파" },
    { id: "kst", leftOutput: "value", rightOutput: "signal", expected: "KST가 KST 시그널을 위로 돌파" },
  ];

  for (const { id, leftOutput, rightOutput, expected } of cases) {
    const alias = `${id}_1`;
    const indicators = [makeIndicator(alias, id)];
    assert.ok(getIndicatorById(id));
    for (const key of ["new", "legacy"] as const) {
      const title = summarizeGraphNodeTitle({
        id: `cross_${id}_${key}`,
        kind: "condition",
        title: "조건·비교·연산",
        position: { x: 0, y: 0 },
        data: {
          mode: "condition",
          left_type: "indicator",
          left_indicator_alias: alias,
          [key === "new" ? "left_output" : "left_indicator_output"]: leftOutput,
          operator: "cross_above",
          right_type: "indicator",
          right_indicator_alias: alias,
          [key === "new" ? "right_output" : "right_indicator_output"]: rightOutput,
        },
      }, { indicators });
      assert.equal(title, expected, `${id} (${key})`);
    }

    // 레거시 지표 ID 직표기(예: ichimoku.tenkan cross_above ichimoku.kijun)도 한국어로 해석한다.
    if (id === "ichimoku") {
      assert.equal(
        summarizeGraphNodeTitle({
          id: "expr_ichimoku_cross",
          kind: "condition",
          title: "조건·비교·연산",
          position: { x: 0, y: 0 },
          data: { expression: "ichimoku.tenkan cross_above ichimoku.kijun" },
        }, { indicators: [] }),
        "일목균형표 텐칸선이 일목균형표 기준선을 위로 돌파",
      );
      assert.equal(
        summarizeGraphNodeTitle({
          id: "expr_ichimoku_cross_below",
          kind: "condition",
          title: "조건·비교·연산",
          position: { x: 0, y: 0 },
          data: { expression: "macd.value cross_below macd.signal" },
        }, { indicators: [] }),
        "MACD가 MACD 시그널선을 아래로 돌파",
      );
      assert.equal(
        summarizeGraphNodeTitle({
          id: "expr_decimal_literal",
          kind: "condition",
          title: "조건·비교·연산",
          position: { x: 0, y: 0 },
          data: { expression: "rsi_1 > 1.5" },
        }, { indicators: [makeIndicator("rsi_1", "rsi", { period: 14 })] }),
        "RSI 14 > 1.5",
      );
    }
  }
});

test("D575 P2-1: IndicatorSelector 문자열 파라미터 드롭다운은 원시 영문 접두어 없이 한국어 라벨만 쓴다", () => {
  const consecutive = makeIndicator("consecutive_1", "consecutive");
  const recent = makeIndicator("recent_extrema_band_1", "recent_extrema_band");
  for (const indicator of [consecutive, recent]) {
    const html = renderToStaticMarkup(React.createElement(IndicatorSelector, {
      selectedIndicators: [indicator],
      initialExpandedIndicator: indicator.id,
      onAddIndicator: () => {},
      onUpdateIndicator: () => {},
      onRemoveIndicator: () => {},
      createIndicator: () => null,
      strategyGoal: "",
      entry: { logic: "AND", conditions: [] },
      trading: { logic: "AND", conditions: [] },
      exit: { logic: "AND", conditions: [] },
      graph: { entryTrigger: "bar_close", entrypoints: [], nodes: [], edges: [] } as unknown as React.ComponentProps<typeof IndicatorSelector>["graph"],
      onOpenStage: () => {},
    }));
    assert.ok(!html.includes("up (상승)"));
    assert.ok(!html.includes("down (하락)"));
    assert.ok(!html.includes("high (최근 최고가 기준)"));
    assert.ok(!html.includes("low (최근 최저가 기준)"));
    assert.ok(!html.includes("ratio (기준값 비례)"));
    assert.ok(!html.includes("absolute (절대 퍼센트)"));
    if (indicator.indicatorId === "consecutive") {
      assert.match(html, /<option value="up"[^>]*>상승<\/option>/);
      assert.match(html, /<option value="down"[^>]*>하락<\/option>/);
    } else {
      assert.match(html, /<option value="high"[^>]*>최근 최고가 기준<\/option>/);
      assert.match(html, /<option value="low"[^>]*>최근 최저가 기준<\/option>/);
      assert.match(html, /<option value="ratio"[^>]*>기준값 비례<\/option>/);
      assert.match(html, /<option value="absolute"[^>]*>절대 퍼센트<\/option>/);
    }
  }
});

test("D575 P2-3: 자기비교 경고는 범위·시간·연산·기울기 차이를 구분한다", () => {
  const indicators = [makeIndicator("sma_20", "sma", { period: 20 })];
  const base: BuilderCondition = {
    id: "self_base",
    left: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
    operator: "greater_than",
    right: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
  };
  assert.equal(isSelfComparingCondition(base), true);
  assert.ok(renderConditionBuilder(base, indicators).includes("양쪽이 같은 지표입니다"));

  const falseCases: BuilderCondition[] = [
    { ...base, left: { ...base.left, seriesTarget: "kospi" } },
    { ...base, right: { ...base.right, seriesTarget: "kospi" } },
    { ...base, left: { ...base.left, seriesTimeframe: "1h" } },
    { ...base, right: { ...base.right, seriesTimeframe: "1h" } },
    { ...base, compareOperation: "mul" },
    { ...base, compareScalar: 2 },
    { ...base, slopeBars: 5 },
    { ...base, operator: "between", low: { type: "value", value: 0 }, high: { type: "value", value: 100 } },
    { ...base, operator: "rising", lookbackBars: 3 },
    { ...base, operator: "falling", lookbackBars: 3 },
  ];
  for (const condition of falseCases) {
    assert.equal(
      isSelfComparingCondition(condition),
      false,
      `must not treat as self comparison: ${JSON.stringify(condition)}`,
    );
    const html = renderConditionBuilder(condition, indicators);
    assert.ok(
      !html.includes("양쪽이 같은 지표입니다"),
      `must not render self-comparison warning: ${JSON.stringify(condition)}`,
    );
  }

  const trueCases: BuilderCondition[] = [
    { ...base, compareScalar: 1 },
    { ...base, slopeBars: undefined },
    { ...base, slopeBars: "" },
    { ...base, slopeBars: "  " },
    {
      ...base,
      left: { ...base.left, seriesTarget: "kospi", seriesTimeframe: "1h" },
      right: { ...base.right, seriesTarget: "kospi", seriesTimeframe: "1h" },
    },
  ];
  for (const condition of trueCases) {
    assert.equal(isSelfComparingCondition(condition), true);
    assert.ok(renderConditionBuilder(condition, indicators).includes("양쪽이 같은 지표입니다"));
  }
});
