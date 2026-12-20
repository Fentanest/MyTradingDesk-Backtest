import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import yaml from "js-yaml";
import { INITIAL_STATE } from "@/hooks/useStrategyBuilder";
import { buildYamlString } from "./document";
import { summarizeStrategyIntent } from "./intent-summary";
import {
  applyDefaultStopLoss,
  buildStrategyIntentStrip,
  needsStopLoss,
} from "./intent-strip";
import { STARTER_CARDS, buildStarterState } from "./strategy-starters";
import {
  GRAPH_LEGEND_GROUPS,
  summarizeGraphNodeTitle,
} from "./graph-node-summary";
import { StrategyIntentSummaryCard } from "../../components/strategy-editor/StrategyIntentSummaryCard";
import type { BuilderIndicator, BuilderState } from "@/generated/frontend-shared/strategy/builder-types";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

test("의도 레시피 5카드와 눌림목 매수 스타터가 유효한 조건을 만든다", () => {
  assert.deepEqual(
    STARTER_CARDS.map((card) => card.badge),
    ["골든크로스", "눌림목 매수", "신고가 돌파", "과매도 반등", "빈 전략"],
  );
  assert.equal(STARTER_CARDS.length, 5);
  const pullback = buildStarterState("pullback");
  assert.equal(pullback.indicators.length, 2);
  assert.ok(pullback.entry.conditions.length >= 2);
  assert.ok(pullback.exit.conditions.length >= 1);
  assert.match(buildYamlString(pullback), /pullback|sma_mid|sma_long/);
  assert.equal(needsStopLoss(pullback), true);
});

test("1줄 의도 요약 띠는 비어 있는 항목을 나열하지 않고 손절 없음과 매수·매도만 담는다", () => {
  const blank = INITIAL_STATE;
  const blankSummary = summarizeStrategyIntent(blank, null);
  const blankStrip = buildStrategyIntentStrip(blank, blankSummary);
  assert.equal(blankStrip.text, "봉 마감마다 · 손절 없음");
  assert.ok(!blankStrip.text.includes("매수"));
  assert.ok(!blankStrip.text.includes("매도"));
  assert.ok(!blankStrip.text.includes("지표"));

  const trend = buildStarterState("trend");
  const trendStrip = buildStrategyIntentStrip(trend, summarizeStrategyIntent(trend, null));
  assert.match(trendStrip.text, /^봉 마감마다 · /);
  assert.match(trendStrip.text, /5일선이 20일선을 위로 넘으면 매수/);
  assert.match(trendStrip.text, /5일선이 20일선을 아래로 넘으면 매도/);
  assert.match(trendStrip.text, /손절 없음$/);
  assert.equal(trendStrip.needsStopLoss, true);

  const stopped = { ...trend, risk: applyDefaultStopLoss(trend.risk) };
  const stoppedStrip = buildStrategyIntentStrip(stopped, summarizeStrategyIntent(stopped, null));
  assert.match(stoppedStrip.text, /손절 −5%/);
  assert.ok(!stoppedStrip.text.includes("손절 없음"));
  assert.equal(stoppedStrip.needsStopLoss, false);

  const html = renderToStaticMarkup(React.createElement(StrategyIntentSummaryCard, {
    state: trend,
    check: null,
    checking: false,
    onFocusTarget: () => {},
    onAddStopLoss: () => {},
  }));
  assert.match(html, /data-testid="strategy-intent-summary"/);
  assert.match(html, /요약: /);
  assert.match(html, /손절 없음/);
  assert.match(html, /⚠ 1/);
  assert.ok(!html.includes("내부 저장 ID"));
  assert.ok(!html.includes("JSON.stringify"));
  const cardSource = read("../../components/strategy-editor/StrategyIntentSummaryCard.tsx");
  assert.match(cardSource, /⚠ 손절이 없어요/);
  assert.match(cardSource, /손절 −5% 추가/);
});

test("손절 −5% 원클릭 추가는 기존 위험 관리·YAML 키 구조를 바꾸지 않는다", () => {
  const before = buildStarterState("trend");
  const after: BuilderState = { ...before, risk: applyDefaultStopLoss(before.risk) };
  assert.equal(after.risk.stopLoss.enabled, true);
  assert.equal(after.risk.stopLoss.basis, "entry_pct");
  assert.equal(after.risk.stopLoss.percent, 5);
  assert.deepEqual(Object.keys(after.risk).sort(), Object.keys(before.risk).sort());
  assert.deepEqual(Object.keys(after.risk.stopLoss).sort(), Object.keys(before.risk.stopLoss).sort());
  assert.deepEqual(after.entry, before.entry);
  assert.deepEqual(after.exit, before.exit);

  const beforeYaml = yaml.load(buildYamlString(before)) as { strategy: Record<string, unknown>; risk: Record<string, Record<string, unknown>> };
  const afterYaml = yaml.load(buildYamlString(after)) as { strategy: Record<string, unknown>; risk: Record<string, Record<string, unknown>> };
  assert.deepEqual(Object.keys(afterYaml.strategy).sort(), Object.keys(beforeYaml.strategy).sort());
  assert.deepEqual(Object.keys(afterYaml.risk).sort(), ["stop_loss"]);
  assert.deepEqual(Object.keys(afterYaml.risk.stop_loss).sort(), ["enabled", "percent"]);
  assert.equal(afterYaml.risk.stop_loss.enabled, true);
  assert.equal(afterYaml.risk.stop_loss.percent, 5);
  // 같은 전략을 다시 읽어도 키 구조가 유지된다.
  const reopened = yaml.load(buildYamlString({ ...after, risk: applyDefaultStopLoss(after.risk) })) as { strategy: Record<string, unknown>; risk: Record<string, Record<string, unknown>> };
  assert.deepEqual(Object.keys(reopened.strategy).sort(), Object.keys(beforeYaml.strategy).sort());
  assert.deepEqual(Object.keys(reopened.risk.stop_loss).sort(), ["enabled", "percent"]);

  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(editor, /builder\.setRisk\(\{ stopLoss: \{ \.\.\.state\.risk\.stopLoss, enabled: true, basis: "entry_pct", percent: 5 \} \}\)/);
  assert.match(editor, /손절 −5% 추가/);
});

test("구조도 노드 제목은 타입명 대신 실제 조건 요약을 쓰고 범례는 3색이다", () => {
  const indicators: BuilderIndicator[] = [
    { id: "sma_1", indicatorId: "sma", alias: "sma_fast", params: { period: 5 }, output: "value" },
    { id: "sma_2", indicatorId: "sma", alias: "sma_slow", params: { period: 20 }, output: "value" },
    { id: "rsi_1", indicatorId: "rsi", alias: "rsi_1", params: { period: 14 }, output: "value" },
  ];
  const cross = summarizeGraphNodeTitle({
    id: "entry_condition_1",
    kind: "condition",
    title: "조건·비교·연산",
    position: { x: 0, y: 0 },
    data: {
      mode: "condition",
      left_type: "indicator",
      left_indicator_alias: "sma_fast",
      left_output: "value",
      operator: "cross_above",
      right_type: "indicator",
      right_indicator_alias: "sma_slow",
      right_output: "value",
    },
  }, { indicators });
  assert.equal(cross, "5일선이 20일선을 위로 돌파");

  const rsi = summarizeGraphNodeTitle({
    id: "entry_condition_2",
    kind: "condition",
    title: "조건·비교·연산",
    position: { x: 0, y: 0 },
    data: {
      mode: "condition",
      left_type: "indicator",
      left_indicator_alias: "rsi_1",
      left_output: "value",
      operator: "cross_above",
      right_type: "value",
      right_value: 30,
    },
  }, { indicators });
  assert.equal(rsi, "RSI 14이 30을 위로 돌파");

  const risk = summarizeGraphNodeTitle({
    id: "risk_rules",
    kind: "risk",
    title: "Risk Rules",
    subtitle: "손절 5%",
    position: { x: 0, y: 0 },
    data: {},
  });
  assert.equal(risk, "손절 5%");

  const nodes = [
    { id: "c1", kind: "condition" as const, title: "a", position: { x: 0, y: 0 }, data: { mode: "condition", left_type: "price", left_price_field: "close", operator: "cross_above", right_type: "value", right_value: 10 } },
    { id: "c2", kind: "condition" as const, title: "b", position: { x: 0, y: 0 }, data: { mode: "condition", left_type: "price", left_price_field: "open", operator: "cross_below", right_type: "value", right_value: 5 } },
    { id: "g", kind: "condition" as const, title: "Entry Logic", position: { x: 0, y: 0 }, data: { mode: "logic_group", logic: "AND" } },
  ];
  const edges = [{ source: "c1", target: "g" }, { source: "c2", target: "g" }];
  const group = summarizeGraphNodeTitle(nodes[2], { nodes, edges, indicators });
  assert.equal(group, "종가이 10을 위로 돌파 그리고 시가이 5을 아래로 돌파");

  assert.deepEqual(GRAPH_LEGEND_GROUPS.map((groupItem) => groupItem.label), ["언제", "조건", "행동"]);
  const canvas = read("../../components/strategy-editor/GraphCanvas.tsx");
  assert.match(canvas, /GRAPH_LEGEND_GROUPS\.map/);
  assert.match(canvas, /summarizeGraphNodeTitle\(n, \{ nodes, edges, indicators, runtimeParams \}\)/);
});

test("전략·백테스트 화면에는 금지어가 없고 전략 화면의 Primary CTA 는 상태에 따라 하나다", () => {
  const files = [
    "../../components/strategy-editor/StrategyEditor.tsx",
    "../../components/strategy-editor/StrategyIntentSummaryCard.tsx",
    "../../components/strategy-editor/GraphCanvas.tsx",
    "../../components/strategy-editor/GraphEditor.tsx",
    "../../components/strategy-editor/RuntimeParamInputs.tsx",
    "../../app/backtest/page.tsx",
    "../../components/backtest/RecentBacktests.tsx",
    "../../components/backtest/RunPopover.tsx",
  ];
  const banned = ["운영자", "런북", "SLA", "req/s", "lean-", "내부 저장 ID", "self 1d", "후보 검사"];
  for (const rel of files) {
    const source = read(rel);
    for (const word of banned) assert.ok(!source.includes(word), `${rel} contains banned word: ${word}`);
  }
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.ok(!editor.includes("<h1"));
  assert.ok(!editor.includes("전략 작성"));
  assert.match(editor, /dirty \? "ds-btn--primary" : "ds-btn--secondary"/);
  assert.match(editor, /!dirty \? "ds-btn--primary" : "ds-btn--secondary"/);
  assert.match(editor, /<fieldset[^>]*className="se-fields"><legend className="sr-only">/);
  assert.match(editor, /showQuickPicks/);
  assert.match(editor, /showPeriodPresets/);
  assert.match(editor, /<SignalPreviewPanel[\s\S]*?previewable=\{canPreviewSignals\}/);

  const backtest = read("../../app/backtest/page.tsx");
  assert.match(backtest, /data-testid="backtest-desktop-run-feedback"/);
  assert.match(backtest, /data-testid="backtest-kpi-grid"/);
  assert.match(backtest, /data-testid="backtest-executive-verdict"/);
  assert.match(backtest, /venue: resolveBacktestVenue\(market, venue\), session: resolveBacktestSession\(market, venue, usSession\)/);
  assert.match(backtest, /<SignalPreviewPanel[\s\S]*?key=\{`\$\{result\.run_id \?\? ""\}:\$\{market\}:\$\{selectedStocks\[0\] \?\? ""\}:\$\{interval\}:\$\{startDate\}:\$\{endDate\}`\}/);
  assert.match(backtest, /searchParams\.get\("symbol"\)/);
  assert.match(backtest, /searchParams\.get\("market"\)/);
  assert.match(backtest, /실행 조건 자세히/);
  assert.match(backtest, /이 실행은 빈 봉 영향을 측정하지 않았어요/);
  assert.match(backtest, /zeroTradeCauses/);
});
