import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type {
  BuilderCondition,
  BuilderConditionGroup,
  BuilderIndicator,
} from "@/generated/frontend-shared/strategy/builder-types";
import { ConditionBuilder } from "../../components/strategy-editor/editors/ConditionBuilder";
import {
  buildConditionForIndicator,
  countIndicatorUsageAcrossGroups,
  findConditionIdsUsingIndicator,
  findMatchingPresetIndicator,
  isPlaceholderCloseGtZeroCondition,
} from "./inline-indicator-helpers";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

function makeIndicator(
  id: string,
  indicatorId: string,
  params: Record<string, number | string> = {},
  patch: Partial<BuilderIndicator> = {},
): BuilderIndicator {
  return {
    id,
    indicatorId,
    alias: id,
    params,
    output: "value",
    ...patch,
  };
}

const sma20 = makeIndicator("sma_20", "sma", { period: 20 }, { displayName: "20일선" });
const sma5 = makeIndicator("sma_5", "sma", { period: 5 }, { displayName: "5일선" });
const macd = makeIndicator("macd_1", "macd", { fast: 12, slow: 26, signal: 9 });
const bollinger = makeIndicator("bb_1", "bollinger", { period: 20, std: 2 });

function renderConditionBuilder(
  group: BuilderConditionGroup,
  indicators: BuilderIndicator[],
  extra: Partial<React.ComponentProps<typeof ConditionBuilder>> = {},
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
    ...extra,
  }));
}

function chipSlice(html: string, alias: string): string {
  const marker = `data-indicator-alias="${alias}"`;
  const start = html.indexOf(marker);
  assert.ok(start >= 0, `missing chip for ${alias}`);
  const nextChip = html.indexOf('data-testid="inline-indicator-chip"', start + marker.length);
  const end = nextChip >= 0 ? nextChip : html.indexOf("se-inline-ind-actions", start);
  return html.slice(start, end >= 0 ? end : undefined);
}

test("I1: findMatchingPresetIndicator matches id + params and distinguishes periods", () => {
  const indicators = [sma5, sma20, macd, bollinger];

  assert.equal(
    findMatchingPresetIndicator(indicators, { indicatorId: "sma", params: { period: 20 } }),
    sma20,
  );
  assert.equal(
    findMatchingPresetIndicator(indicators, { indicatorId: "sma", params: { period: 5 } }),
    sma5,
  );
  assert.equal(
    findMatchingPresetIndicator(indicators, { indicatorId: "sma", params: { period: 60 } }),
    undefined,
  );
  // Params omitted: id alone is enough for macd / bollinger.
  assert.equal(findMatchingPresetIndicator(indicators, { indicatorId: "macd" }), macd);
  assert.equal(findMatchingPresetIndicator(indicators, { indicatorId: "bollinger" }), bollinger);
  // String params compare numerically via Number(...).
  const stringPeriod = makeIndicator("sma_str", "sma", { period: "20" });
  assert.equal(
    findMatchingPresetIndicator([stringPeriod], { indicatorId: "sma", params: { period: 20 } }),
    stringPeriod,
  );
  assert.equal(findMatchingPresetIndicator([], { indicatorId: "sma", params: { period: 20 } }), undefined);
});

test("I1: findConditionIdsUsingIndicator and countIndicatorUsageAcrossGroups traverse nested groups", () => {
  const target = "sma_20";
  const group: BuilderConditionGroup = {
    logic: "AND",
    conditions: [
      {
        id: "left_ref",
        left: { type: "indicator", indicatorAlias: target, indicatorOutput: "value" },
        operator: "greater_than",
        right: { type: "value", value: 0 },
      },
      {
        id: "right_ref",
        left: { type: "price", priceField: "close" },
        operator: "greater_than",
        right: { type: "indicator", indicatorAlias: target, indicatorOutput: "value" },
      },
      {
        id: "low_ref",
        left: { type: "price", priceField: "close" },
        operator: "between",
        right: { type: "value", value: 0 },
        low: { type: "indicator", indicatorAlias: target, indicatorOutput: "value" },
        high: { type: "value", value: 100 },
      },
      {
        id: "high_ref",
        left: { type: "price", priceField: "close" },
        operator: "between",
        right: { type: "value", value: 0 },
        low: { type: "value", value: 0 },
        high: { type: "indicator", indicatorAlias: target, indicatorOutput: "value" },
      },
      {
        id: "candle_ref",
        isCandlestick: true,
        candlestickAlias: target,
        candlestickSignal: "bullish",
        left: { type: "value", value: 0 },
        operator: "greater_than",
        right: { type: "value", value: 0 },
      },
      {
        id: "other_ref",
        left: { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" },
        operator: "greater_than",
        right: { type: "value", value: 0 },
      },
    ],
    groups: [
      {
        logic: "OR",
        conditions: [
          {
            id: "nested_left",
            left: { type: "indicator", indicatorAlias: target, indicatorOutput: "value" },
            operator: "less_than",
            right: { type: "value", value: 0 },
          },
        ],
        groups: [
          {
            logic: "AND",
            conditions: [
              {
                id: "deep_right",
                left: { type: "price", priceField: "close" },
                operator: "greater_than",
                right: { type: "indicator", indicatorAlias: target, indicatorOutput: "value" },
              },
            ],
          },
        ],
      },
    ],
  };

  assert.deepEqual(findConditionIdsUsingIndicator(group, target), [
    "left_ref",
    "right_ref",
    "low_ref",
    "high_ref",
    "candle_ref",
    "nested_left",
    "deep_right",
  ]);
  assert.deepEqual(findConditionIdsUsingIndicator(group, "missing"), []);
  assert.deepEqual(findConditionIdsUsingIndicator(undefined, target), []);

  const entry: BuilderConditionGroup = {
    logic: "AND",
    conditions: [group.conditions[0], group.conditions[1]],
  };
  const trading: BuilderConditionGroup = {
    logic: "OR",
    conditions: [group.conditions[2]],
    groups: [group.groups![0]],
  };
  const exit: BuilderConditionGroup = {
    logic: "AND",
    conditions: [group.conditions[5]],
  };

  assert.equal(countIndicatorUsageAcrossGroups([entry, trading, exit], target), 5);
  assert.equal(countIndicatorUsageAcrossGroups([entry, undefined, exit], target), 2);
  assert.equal(countIndicatorUsageAcrossGroups([entry, trading, exit], "sma_5"), 1);
});

test("I1: isPlaceholderCloseGtZeroCondition only accepts the untouched close > 0 card", () => {
  const base: BuilderCondition = {
    id: "placeholder",
    left: { type: "price", priceField: "close" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
  };

  assert.equal(isPlaceholderCloseGtZeroCondition(base), true);
  assert.equal(
    isPlaceholderCloseGtZeroCondition({
      ...base,
      candleScope: { seriesTarget: "self", timeframe: "context", reference: "last_closed", offsetBars: 1 },
    }),
    true,
  );
  assert.equal(isPlaceholderCloseGtZeroCondition({ ...base, negate: true }), false);
  assert.equal(isPlaceholderCloseGtZeroCondition({ ...base, temporal: { kind: "within_bars", bars: 3 } }), false);
  assert.equal(isPlaceholderCloseGtZeroCondition({ ...base, slopeBars: 5 }), false);
  assert.equal(isPlaceholderCloseGtZeroCondition({ ...base, compareOperation: "mul" }), false);
  assert.equal(isPlaceholderCloseGtZeroCondition({ ...base, isCandlestick: true }), false);
  assert.equal(isPlaceholderCloseGtZeroCondition({ ...base, right: { type: "value", value: 1 } }), false);
  assert.equal(isPlaceholderCloseGtZeroCondition({ ...base, left: { type: "price", priceField: "open" } }), false);
  assert.equal(isPlaceholderCloseGtZeroCondition({ ...base, operator: "less_than" }), false);
  assert.equal(
    isPlaceholderCloseGtZeroCondition({
      ...base,
      candleScope: { seriesTarget: "kospi", timeframe: "1d", reference: "last_closed", offsetBars: 1 },
    }),
    false,
  );
});

test("I1: buildConditionForIndicator builds natural defaults per indicator family and stage", () => {
  const sma = makeIndicator("sma_20", "sma", { period: 20 });
  const ema = makeIndicator("ema_1", "ema", { period: 20 });

  for (const indicator of [sma, ema]) {
    const entry = buildConditionForIndicator(indicator, "entry");
    assert.match(entry.id, /^cond_\d+_[a-z0-9]+$/);
    assert.deepEqual(entry.left, { type: "price", priceField: "close" });
    assert.equal(entry.operator, "greater_than");
    assert.deepEqual(entry.right, {
      type: "indicator",
      indicatorAlias: indicator.alias,
      indicatorOutput: "value",
    });

    const exit = buildConditionForIndicator(indicator, "exit");
    assert.deepEqual(exit.left, { type: "price", priceField: "close" });
    assert.equal(exit.operator, "less_than");
    assert.deepEqual(exit.right, {
      type: "indicator",
      indicatorAlias: indicator.alias,
      indicatorOutput: "value",
    });
  }

  for (const indicatorId of ["rsi", "mfi"]) {
    const indicator = makeIndicator(`${indicatorId}_1`, indicatorId, { period: 14 });
    const entry = buildConditionForIndicator(indicator, "entry");
    assert.deepEqual(entry.left, {
      type: "indicator",
      indicatorAlias: indicator.alias,
      indicatorOutput: "value",
    });
    assert.equal(entry.operator, "less_than");
    assert.deepEqual(entry.right, { type: "value", value: 30 });

    const exit = buildConditionForIndicator(indicator, "exit");
    assert.deepEqual(exit.left, {
      type: "indicator",
      indicatorAlias: indicator.alias,
      indicatorOutput: "value",
    });
    assert.equal(exit.operator, "greater_than");
    assert.deepEqual(exit.right, { type: "value", value: 70 });
  }

  const macdIndicator = makeIndicator("macd_1", "macd");
  const macdEntry = buildConditionForIndicator(macdIndicator, "entry");
  assert.deepEqual(macdEntry.left, {
    type: "indicator",
    indicatorAlias: "macd_1",
    indicatorOutput: "value",
  });
  assert.equal(macdEntry.operator, "cross_above");
  assert.deepEqual(macdEntry.right, {
    type: "indicator",
    indicatorAlias: "macd_1",
    indicatorOutput: "signal",
  });

  const macdExit = buildConditionForIndicator(macdIndicator, "exit");
  assert.deepEqual(macdExit.left, {
    type: "indicator",
    indicatorAlias: "macd_1",
    indicatorOutput: "value",
  });
  assert.equal(macdExit.operator, "cross_below");
  assert.deepEqual(macdExit.right, {
    type: "indicator",
    indicatorAlias: "macd_1",
    indicatorOutput: "signal",
  });

  for (const indicatorId of ["bollinger", "keltner", "donchian"]) {
    const indicator = makeIndicator(`${indicatorId}_1`, indicatorId);
    const entry = buildConditionForIndicator(indicator, "entry");
    assert.deepEqual(entry.left, { type: "price", priceField: "close" });
    assert.equal(entry.operator, "less_than");
    assert.deepEqual(entry.right, {
      type: "indicator",
      indicatorAlias: indicator.alias,
      indicatorOutput: "lower",
    });

    const exit = buildConditionForIndicator(indicator, "exit");
    assert.deepEqual(exit.left, { type: "price", priceField: "close" });
    assert.equal(exit.operator, "greater_than");
    assert.deepEqual(exit.right, {
      type: "indicator",
      indicatorAlias: indicator.alias,
      indicatorOutput: "upper",
    });
  }

  // Generic indicators use explicit output -> catalog default -> first output -> "value".
  const explicit = makeIndicator("stoch_1", "stochastic", {}, { output: "d" });
  const explicitCond = buildConditionForIndicator(explicit, "entry");
  assert.deepEqual(explicitCond.left, {
    type: "indicator",
    indicatorAlias: "stoch_1",
    indicatorOutput: "d",
  });
  assert.equal(explicitCond.operator, "greater_than");
  assert.deepEqual(explicitCond.right, { type: "value", value: 0 });

  const defaultOut = makeIndicator("cci_1", "cci", {}, { output: "" });
  const defaultOutCond = buildConditionForIndicator(defaultOut, "entry");
  assert.equal(defaultOutCond.left.indicatorOutput, "value");

  const stochastic = makeIndicator("stoch_2", "stochastic", {}, { output: "" });
  const stochasticCond = buildConditionForIndicator(stochastic, "entry");
  assert.equal(stochasticCond.left.indicatorOutput, "k");

  const unknown = makeIndicator("unknown_1", "not_a_real_indicator", {}, { output: "" });
  const unknownCond = buildConditionForIndicator(unknown, "entry");
  assert.equal(unknownCond.left.indicatorOutput, "value");
});

test("I2 SSR: preset button switches to ✓ active state when matching indicator exists", () => {
  const html = renderConditionBuilder(
    { logic: "AND", conditions: [] },
    [sma20],
  );
  assert.match(html, /aria-pressed="true" data-preset-added="true"[^>]*>✓ 이평선 20<\/button>/);
  assert.ok(html.includes("ds-btn ds-btn--secondary ds-btn--sm is-active"));
  assert.match(html, /aria-pressed="false" data-preset-added="false"[^>]*>\+ 이평선 5<\/button>/);
  // Params-omitted preset matches by id alone.
  assert.match(html, /aria-pressed="false" data-preset-added="false"[^>]*>\+ MACD<\/button>/);
});

test("I2 SSR: indicator chips show usage or +조건 and conditional remove button", () => {
  const group: BuilderConditionGroup = {
    logic: "AND",
    conditions: [{
      id: "c1",
      left: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
      operator: "greater_than",
      right: { type: "value", value: 0 },
    }],
  };

  const withoutRemove = renderConditionBuilder(group, [sma20, sma5]);
  assert.ok(withoutRemove.includes('data-testid="inline-indicator-chip"'));
  const usedChip = chipSlice(withoutRemove, "sma_20");
  assert.ok(usedChip.includes("20일선"));
  assert.ok(usedChip.includes("사용 1"));
  assert.ok(usedChip.includes('title="클릭하면 사용 중인 조건으로 이동합니다"'));
  const unusedChip = chipSlice(withoutRemove, "sma_5");
  assert.ok(unusedChip.includes("5일선"));
  assert.ok(unusedChip.includes("+조건"));
  assert.ok(unusedChip.includes('title="클릭하면 이 지표로 아래 조건에 바로 적용합니다"'));
  assert.ok(!withoutRemove.includes("se-inline-ind-remove"));
  assert.ok(!withoutRemove.includes("지표 제거"));

  const withRemove = renderConditionBuilder(group, [sma20, sma5], { onRemoveIndicator: () => {} });
  assert.ok(withRemove.includes("se-inline-ind-remove"));
  assert.ok(withRemove.includes('aria-label="20일선 지표 제거"'));
  assert.ok(withRemove.includes('aria-label="5일선 지표 제거"'));
  assert.ok(withRemove.includes(">×</button>"));
});

test("I2 SSR: idle zero-clutter hint appears only when an indicator is unused in the stage", () => {
  const sma20Condition: BuilderCondition = {
    id: "c1",
    left: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
  };
  const sma5Condition: BuilderCondition = {
    id: "c2",
    left: { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
  };

  const partial = renderConditionBuilder(
    { logic: "AND", conditions: [sma20Condition] },
    [sma20, sma5],
  );
  assert.ok(partial.includes('data-testid="inline-ind-usage-hint"'));
  assert.ok(partial.includes("칩 클릭 → 조건에 적용"));
  assert.equal(partial.split('data-testid="inline-ind-usage-hint"').length - 1, 1);

  const allUsed = renderConditionBuilder(
    { logic: "AND", conditions: [sma20Condition, sma5Condition] },
    [sma20, sma5],
  );
  assert.ok(!allUsed.includes('data-testid="inline-ind-usage-hint"'));
  assert.ok(!allUsed.includes("칩 클릭 → 조건에 적용"));

  const noIndicators = renderConditionBuilder({ logic: "AND", conditions: [] }, []);
  assert.ok(!noIndicators.includes('data-testid="inline-ind-usage-hint"'));
});

test("I3/I2 source contracts: editor wires all 3 builders and ConditionBuilder implements dedup, replace, confirm", () => {
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  const builder = read("../../components/strategy-editor/editors/ConditionBuilder.tsx");
  const css = read("../../app/globals.css");

  assert.match(
    editor,
    /const allConditionGroups = useMemo\(\s*\(\) => \[state\.entry, state\.exit, \.\.\.\(state\.trading \? \[state\.trading\] : \[\]\)\],\s*\[state\.entry, state\.exit, state\.trading\],\s*\);/,
  );
  const blocks = editor.match(/<ConditionBuilder\b[\s\S]*?\/>/g) ?? [];
  assert.equal(blocks.length, 3);
  for (const block of blocks) {
    assert.ok(block.includes("onRemoveIndicator={builder.removeIndicator}"));
    assert.ok(block.includes("allConditionGroups={allConditionGroups}"));
  }
  assert.ok(blocks[0].includes('stage="entry"'));
  assert.ok(blocks[1].includes('stage="exit"'));
  assert.ok(blocks[2].includes('stage="trading"'));

  // Dedup: existing preset never creates a duplicate and focuses/reuses the existing indicator.
  assert.ok(builder.includes("findMatchingPresetIndicator(indicators, preset)"));
  assert.ok(builder.includes('data-preset-added={existing ? "true" : "false"}'));
  assert.ok(builder.includes("focusConditionElement(stageCondIds[0])"));
  // Placeholder replacement + quick apply.
  assert.ok(builder.includes("isPlaceholderCloseGtZeroCondition(conditionGroup.conditions[0])"));
  assert.ok(builder.includes("handleUseIndicatorInCondition(created, [...indicators, created])"));
  assert.ok(builder.includes("buildConditionForIndicator(indicator, stage, nextIndicators ?? indicators)"));
  // Inline removal with confirm only when used in any stage.
  assert.ok(builder.includes("if (totalUsage === 0)"));
  assert.ok(builder.includes("countIndicatorUsageAcrossGroups"));
  assert.ok(builder.includes('className="se-inline-ind-confirm" role="alert"'));
  assert.ok(builder.includes("조건 {totalUsage}개 함께 삭제?"));

  for (const cls of [
    ".se-inline-ind-pill",
    ".se-inline-ind-chip-main",
    ".se-inline-ind-state",
    ".se-inline-ind-state--used",
    ".se-inline-ind-state--unused",
    ".se-inline-ind-remove",
    ".se-inline-ind-confirm",
    ".se-inline-ind-hint",
  ]) {
    assert.ok(css.includes(cls), `globals.css missing ${cls}`);
  }
});
