import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import type {
  BuilderCondition,
  BuilderIndicator,
  BuilderState,
  ConditionOperand,
} from "@/generated/frontend-shared/strategy/builder-types";
import { INITIAL_STATE } from "@/hooks/useStrategyBuilder";
import {
  applyConditionUpdate,
  buildLeftOperandUpdate,
  buildRightOperandUpdate,
} from "./conditionGroupHelpers";
import { summarizeStrategyIntent } from "./intent-summary";
import {
  attachObjectParticle,
  attachSubjectParticle,
  buildStrategyIntentStrip,
  hasBatchim,
} from "./intent-strip";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");
const calendar: ConditionOperand = { type: "calendar", calendarField: "weekday" };

function condition(patch: Partial<BuilderCondition> = {}): BuilderCondition {
  return {
    id: "cond_1",
    left: { type: "price", priceField: "close" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
    ...patch,
  };
}

function makeIndicator(
  alias: string,
  indicatorId: string,
  params: Record<string, number | string> = {},
): BuilderIndicator {
  return { id: alias, indicatorId, alias, params, output: "value" };
}

function entryStripText(conditions: BuilderCondition[], indicators: BuilderIndicator[]): string {
  const state: BuilderState = {
    ...INITIAL_STATE,
    indicators,
    entry: { logic: "AND", conditions },
  };
  const strip = buildStrategyIntentStrip(state, summarizeStrategyIntent(state, null));
  const entry = strip.segments.find((segment) => segment.id === "entry");
  assert.ok(entry, "entry segment must exist");
  return entry.text;
}

test("F1: 우변 달력 진입·이탈 시 좌변 value(1)를 price(close)로 복원한다", () => {
  const base = condition({
    left: { type: "price", priceField: "close" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
  });

  const enteredUpdates = buildRightOperandUpdate(base, calendar);
  assert.deepEqual(enteredUpdates, {
    right: calendar,
    operator: "equals",
    left: { type: "value", value: 1 },
  });
  const entered = applyConditionUpdate(base, enteredUpdates);
  assert.deepEqual(entered.left, { type: "value", value: 1 });
  assert.deepEqual(entered.right, calendar);
  assert.equal(entered.operator, "equals");

  for (const nextRight of [
    { type: "value", value: 10 },
    { type: "price", priceField: "open" },
    { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" },
  ] as ConditionOperand[]) {
    const updates = buildRightOperandUpdate(entered, nextRight);
    assert.deepEqual(updates.left, { type: "price", priceField: "close" });
    assert.deepEqual(updates.right, nextRight);
    const exited = applyConditionUpdate(entered, updates);
    assert.deepEqual(exited.left, { type: "price", priceField: "close" });
    assert.deepEqual(exited.right, nextRight);
  }
});

test("F1: 우변 달력 이탈 시 기존 좌변이 value 가 아니면 그대로 유지한다", () => {
  const base = condition({
    left: { type: "indicator", indicatorAlias: "sma_5", indicatorOutput: "value" },
    right: calendar,
    operator: "equals",
  });
  const updates = buildRightOperandUpdate(base, { type: "value", value: 10 });
  assert.equal("left" in updates, false);
  assert.deepEqual(updates, { right: { type: "value", value: 10 } });

  const priceLeft = condition({
    left: { type: "price", priceField: "open" },
    right: calendar,
    operator: "equals",
  });
  const priceUpdates = buildRightOperandUpdate(priceLeft, { type: "value", value: 10 });
  assert.equal("left" in priceUpdates, false);
});

test("F1: 우변 달력 between(1~5) 이탈은 0~100 으로, 사용자 커스텀 구간은 유지한다", () => {
  const base = condition({
    left: { type: "price", priceField: "close" },
    operator: "between",
    low: { type: "value", value: 1 },
    high: { type: "value", value: 5 },
    right: calendar,
  });
  const defaultUpdates = buildRightOperandUpdate(base, { type: "value", value: 10 });
  assert.deepEqual(defaultUpdates.low, { type: "value", value: 0 });
  assert.deepEqual(defaultUpdates.high, { type: "value", value: 100 });
  assert.deepEqual(defaultUpdates.right, { type: "value", value: 10 });
  assert.equal("left" in defaultUpdates, false);
  const restored = applyConditionUpdate(base, defaultUpdates);
  assert.deepEqual(restored.low, { type: "value", value: 0 });
  assert.deepEqual(restored.high, { type: "value", value: 100 });

  const custom = condition({
    ...base,
    low: { type: "value", value: 2 },
    high: { type: "value", value: 4 },
  });
  const customUpdates = buildRightOperandUpdate(custom, { type: "value", value: 10 });
  assert.equal("low" in customUpdates, false);
  assert.equal("high" in customUpdates, false);
  const kept = applyConditionUpdate(custom, customUpdates);
  assert.deepEqual(kept.low, { type: "value", value: 2 });
  assert.deepEqual(kept.high, { type: "value", value: 4 });
});

test("F1: ConditionBuilder 는 좌·우변 갱신을 순수 헬퍼에 위임한다", () => {
  const builder = read("../../components/strategy-editor/editors/ConditionBuilder.tsx");
  assert.ok(builder.includes("onUpdate(buildLeftOperandUpdate(condition, operand))"));
  assert.ok(builder.includes("onUpdate(buildRightOperandUpdate(condition, operand))"));
  assert.ok(builder.includes("isWeekdayNumber(displayOperand.value)"));
});

test("F2: 좌변 달력 between(1~5) 이탈 시 0~100 으로 복원하고 커스텀 구간은 유지한다", () => {
  const base = condition({
    left: calendar,
    operator: "between",
    low: { type: "value", value: 1 },
    high: { type: "value", value: 5 },
    right: { type: "value", value: 0 },
  });
  const updates = buildLeftOperandUpdate(base, { type: "value", value: 10 });
  assert.deepEqual(updates.left, { type: "value", value: 10 });
  assert.deepEqual(updates.low, { type: "value", value: 0 });
  assert.deepEqual(updates.high, { type: "value", value: 100 });

  const custom = condition({
    ...base,
    low: { type: "value", value: 2 },
    high: { type: "value", value: 4 },
  });
  const customUpdates = buildLeftOperandUpdate(custom, { type: "value", value: 10 });
  assert.equal("low" in customUpdates, false);
  assert.equal("high" in customUpdates, false);
  const kept = applyConditionUpdate(custom, customUpdates);
  assert.deepEqual(kept.low, { type: "value", value: 2 });
  assert.deepEqual(kept.high, { type: "value", value: 4 });
});

test("F2: 좌변 달력 + 일반 연산자 이탈 시 요일 숫자 우변만 0 으로 정리한다", () => {
  for (const operator of ["equals", "not_equal", "greater_equal", "less_equal"] as const) {
    for (let weekday = 1; weekday <= 7; weekday++) {
      const base = condition({
        left: calendar,
        operator,
        right: { type: "value", value: weekday },
      });
      const updates = buildLeftOperandUpdate(base, { type: "value", value: 10 });
      assert.deepEqual(updates, {
        left: { type: "value", value: 10 },
        right: { type: "value", value: 0 },
      });
    }
  }

  for (const right of [
    { type: "value", value: 30 },
    { type: "indicator", indicatorAlias: "rsi_1", indicatorOutput: "value" },
  ] as ConditionOperand[]) {
    const base = condition({ left: calendar, operator: "equals", right });
    const updates = buildLeftOperandUpdate(base, { type: "value", value: 10 });
    assert.deepEqual(updates, { left: { type: "value", value: 10 } });
  }
});

test("F2: event side·order_id·fill_qty 기존 동작을 보존한다", () => {
  const base = condition({ left: calendar, operator: "equals", right: { type: "value", value: 1 } });

  const side: ConditionOperand = { type: "event", eventField: "side" };
  assert.deepEqual(buildLeftOperandUpdate(base, side), {
    left: side,
    operator: "equals",
    right: { type: "value", value: "SELL" },
  });

  const orderId: ConditionOperand = { type: "event", eventField: "order_id" };
  assert.deepEqual(buildLeftOperandUpdate(base, orderId), {
    left: orderId,
    operator: "equals",
    right: { type: "value", value: "" },
  });

  for (const eventField of ["fill_qty", "fill_price"] as const) {
    const nextLeft: ConditionOperand = { type: "event", eventField };
    const stringRight = condition({ left: { type: "value", value: 1 }, operator: "equals", right: { type: "value", value: "SELL" } });
    assert.deepEqual(buildLeftOperandUpdate(stringRight, nextLeft), {
      left: nextLeft,
      right: { type: "value", value: 0 },
    });

    const numericRight = condition({ left: { type: "value", value: 1 }, operator: "equals", right: { type: "value", value: 0 } });
    assert.deepEqual(buildLeftOperandUpdate(numericRight, nextLeft), { left: nextLeft });
  }
});

test("F3: 한국어 받침 조사 헬퍼는 끝 유효 문자 기준으로 조사를 고른다", () => {
  const expected: Array<[string, boolean]> = [
    ["5일선", true],
    ["20일선", true],
    ["종가", false],
    ["최근 최고가", false],
    ["RSI 14", false],
    ["5", false],
    ["30", true],
    ["20", true],
    ["MACD", false],
    ["MACD.signal", true],
    ["RSI", false],
    ["종가 (일봉)", true],
    ["", false],
  ];
  for (const [text, batchim] of expected) {
    assert.equal(hasBatchim(text), batchim, `hasBatchim(${JSON.stringify(text)})`);
  }
  for (const digit of "013678") assert.equal(hasBatchim(digit), true, `digit ${digit}`);
  for (const digit of "2459") assert.equal(hasBatchim(digit), false, `digit ${digit}`);

  assert.equal(attachSubjectParticle("5일선"), "5일선이");
  assert.equal(attachObjectParticle("20일선"), "20일선을");
  assert.equal(attachSubjectParticle("종가"), "종가가");
  assert.equal(attachObjectParticle("최근 최고가"), "최근 최고가를");
  assert.equal(attachSubjectParticle("RSI 14"), "RSI 14가");
  assert.equal(attachSubjectParticle("5"), "5가");
  assert.equal(attachObjectParticle("30"), "30을");
  assert.equal(attachSubjectParticle("20"), "20이");
  assert.equal(attachSubjectParticle("MACD"), "MACD가");
  assert.equal(attachObjectParticle("MACD.signal"), "MACD.signal을");
  assert.equal(attachSubjectParticle("RSI"), "RSI가");
  assert.equal(attachSubjectParticle("종가 (일봉)"), "종가 (일봉)이");
});

test("F3: 요약 띠 문장은 실제 받침에 맞는 조사를 쓴다", () => {
  const sma5 = makeIndicator("sma_fast", "sma", { period: 5 });
  const sma20 = makeIndicator("sma_slow", "sma", { period: 20 });
  const rsi = makeIndicator("rsi_1", "rsi", { period: 14 });
  const macd = makeIndicator("macd_1", "macd");
  const highestHigh = makeIndicator("high_ref", "highest_high");

  assert.equal(
    entryStripText([{
      id: "c1",
      left: { type: "price", priceField: "close" },
      operator: "cross_above",
      right: { type: "indicator", indicatorAlias: "high_ref", indicatorOutput: "value" },
    }], [highestHigh]),
    "종가가 최근 최고가를 위로 넘으면 매수",
  );
  assert.equal(
    entryStripText([{
      id: "c2",
      left: { type: "indicator", indicatorAlias: "rsi_1", indicatorOutput: "value" },
      operator: "cross_below",
      right: { type: "value", value: 30 },
    }], [rsi]),
    "RSI 14가 30을 아래로 넘으면 매수",
  );
  assert.equal(
    entryStripText([{
      id: "c3",
      left: { type: "indicator", indicatorAlias: "macd_1", indicatorOutput: "value" },
      operator: "cross_above",
      right: { type: "indicator", indicatorAlias: "macd_1", indicatorOutput: "signal" },
    }], [macd]),
    "MACD가 MACD.signal을 위로 넘으면 매수",
  );
  assert.equal(
    entryStripText([{
      id: "c4",
      left: { type: "indicator", indicatorAlias: "sma_fast", indicatorOutput: "value" },
      operator: "cross_above",
      right: { type: "indicator", indicatorAlias: "sma_slow", indicatorOutput: "value" },
    }], [sma5, sma20]),
    "5일선이 20일선을 위로 넘으면 매수",
  );
  assert.equal(
    entryStripText([{
      id: "c5",
      left: { type: "price", priceField: "close" },
      operator: "breaks",
      right: { type: "indicator", indicatorAlias: "high_ref", indicatorOutput: "value" },
    }], [highestHigh]),
    "종가가 최근 최고가를 돌파 매수",
  );
  assert.equal(
    entryStripText([{
      id: "c6",
      left: { type: "price", priceField: "close" },
      operator: "between",
      low: { type: "value", value: 0 },
      high: { type: "value", value: 100 },
      right: { type: "value", value: 0 },
    }], []),
    "종가가 0 ~ 100 사이 매수",
  );
});
