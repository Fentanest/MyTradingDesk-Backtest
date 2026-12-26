import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { toExpressionConditionData } from "../../components/strategy-editor/GraphEditor";
import { nextUnusedDefinitionName } from "../../components/strategy-editor/DefinitionEditor";
import { RuntimeParamInputs } from "../../components/strategy-editor/RuntimeParamInputs";
import { GraphCanvas } from "../../components/strategy-editor/GraphCanvas";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

test("BB-FE-008: StrategyEditor 이탈 가드 bypassUnloadRef 및 언마운트 전용 cleanup", () => {
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(editor, /bypassUnloadRef\s*=\s*useRef\(false\)/);
  assert.match(editor, /if\s*\(bypassUnloadRef\.current\)\s*return;/);
  assert.match(editor, /bypassUnloadRef\.current\s*=\s*true/);
  // beforeunload effect cleanup은 openSeq/session.invalidate를 호출하지 않는다
  const beforeUnloadEffect = editor.match(/window\.addEventListener\("beforeunload"[\s\S]*?\},\s*\[dirty,\s*request\]\);/);
  assert.ok(beforeUnloadEffect, "beforeunload effect exists");
  assert.ok(!beforeUnloadEffect[0].includes("invalidate()"), "dirty effect cleanup must not invalidate session");
});

test("BB-FE-009 & BB-BT-UI-010: GraphCanvas 자동 맞춤은 로컬 뷰 상태만 갱신하고 최소 가독 줌을 보장한다", () => {
  const canvas = read("../../components/strategy-editor/GraphCanvas.tsx");
  assert.match(canvas, /AUTO_FIT_MIN_ZOOM/);
  assert.match(canvas, /setViewCanvas\(next\)/);
  const autoFitBlock = canvas.match(/const autoFit = [\s\S]*?return true;\n\s*\};/);
  assert.ok(autoFitBlock, "autoFit function exists");
  assert.ok(!autoFitBlock[0].includes("onCanvasChangeRef"), "autoFit must not call onCanvasChange");
});

test("BB-FE-010: toExpressionConditionData는 구조화 필드를 정리하고 GraphEditor는 4종 왕복 계약을 지킨다", () => {
  const cleaned = toExpressionConditionData(
    {
      mode: "condition",
      left_type: "indicator",
      left_indicator_alias: "rsi_1",
      operator: "less_than",
      right_type: "value",
      right_value: 30,
      logic: "AND",
      condition_count: 2,
      series_target: "self",
    },
    "rsi_1.value < 30",
  );
  assert.equal(cleaned.mode, "expression");
  assert.equal(cleaned.expression, "rsi_1.value < 30");
  assert.equal("left_type" in cleaned, false);
  assert.equal("right_value" in cleaned, false);
  assert.equal("operator" in cleaned, false);
  assert.equal("logic" in cleaned, false);
  assert.equal("condition_count" in cleaned, false);
  assert.equal(cleaned.series_target, "self");

  const graphEditor = read("../../components/strategy-editor/GraphEditor.tsx");
  assert.match(graphEditor, /stripCandlePrefix/);
  assert.match(graphEditor, /candle_\$\{nextId\}/);
  assert.match(graphEditor, /preservedEntrypoints/);
  assert.match(graphEditor, /nodeData\.mode === "logic_group"/);
  assert.match(graphEditor, /onDraftErrorRef\.current\(""\)/);
});

test("BB-FE-011 & BB-FE-012: ConditionBuilder 캔들스틱 left 동기화 및 미브리지 파스텔·dark:* 제거", () => {
  const cb = read("../../components/strategy-editor/editors/ConditionBuilder.tsx");
  assert.match(cb, /candlestickAlias:\s*nextAlias/);
  assert.match(cb, /indicatorAlias:\s*nextAlias/);
  // OBJ-07 불변식: 심볼명 유지
  assert.match(cb, /function normalizeCandleScope\(/);
  assert.match(cb, /function normalizeStageAction\(/);
  // 미브리지 파스텔 및 OS 종속 dark:* 제거
  assert.ok(!/\bbg-(?:blue|emerald|amber|violet|cyan|rose|green|red)-50\b/.test(cb), "no unbridged pastel bg-*-50");
  assert.ok(!/\bdark:(?:bg|text|border)-/.test(cb), "no OS-dependent dark:* utility classes in ConditionBuilder");
});

test("BB-FE-032, BB-FE-038, BB-BT-UI-004, BB-BT-UI-007, BB-BT-UI-010: StrategyEditor 및 RiskManager 계약", () => {
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(editor, /useOutsideClick\(/);
  assert.match(editor, /lockBodyScroll:\s*true/);
  assert.match(editor, /drawerTriggerRef/);
  assert.match(editor, /function handleFocusTarget[\s\S]*?setMobilePane\("builder"\)/);
  assert.match(editor, /MAX_STRATEGY_HANDOFF_BYTES/);
  assert.match(editor, /shiftMonthsYmd/);
  assert.match(editor, /se-risk-unit-group/);
  assert.match(editor, /se-studio--graph/);
  // 렌더 중 defaultPreviewInitial 호출 제거
  assert.ok(!editor.includes("defaultPreviewInitial"), "no render-time new Date() defaultPreviewInitial");

  const risk = read("../../components/strategy-editor/editors/RiskManager.tsx");
  assert.match(risk, /shrink-0 whitespace-nowrap text-sm text-slate-500/);
});

test("BB-FE-036 & BB-BT-UI-014: GraphCanvas 포트 형제 분리·간선 키보드·대비 보정 및 IndicatorSelector 접근성·Escape", () => {
  const markup = renderToStaticMarkup(React.createElement(GraphCanvas, {
    nodes: [
      { id: "n1", kind: "trigger", title: "봉 마감", position: { x: 0, y: 0 }, data: {} },
      { id: "n2", kind: "action", title: "매수", position: { x: 240, y: 0 }, data: { action: "buy" } },
    ],
    edges: [{ id: "e1", source: "n1", target: "n2", branch: "default" }],
    canvas: { x: 0, y: 0, zoom: 1 },
    selectedNodeId: "",
    selectedEdgeId: "",
    onSelectNode: () => {},
    onSelectEdge: () => {},
    onMoveNode: () => {},
    onCanvasChange: () => {},
    onConnect: () => {},
    onAutoLayout: () => {},
  }));
  // 포트는 role="button" 노드 div 외부(형제)에 위치
  assert.ok(!/<div[^>]*role="button"[^>]*>[\s\S]*?se-graph-port[\s\S]*?<\/div>\s*<\/div>/.test(markup) || markup.includes('</div><button type="button" class="se-graph-port"'));
  assert.match(markup, /#475569/);
  assert.match(markup, /<g[^>]*role="button"[^>]*tabIndex="0"/i);

  const indSel = read("../../components/strategy-editor/editors/IndicatorSelector.tsx");
  assert.match(indSel, /aria-expanded=\{isExpanded\}/);
  assert.match(indSel, /event\.key === "Escape"/);
});

test("BB-FE-040 & BB-FE-045: RuntimeParamInputs description, DefinitionEditor 미사용 이름 탐색, StrategyIntentSummaryCard 경고 키", () => {
  const customDesc = "전략 편집기 전용 설명";
  const html = renderToStaticMarkup(React.createElement(RuntimeParamInputs, {
    params: [{ id: "p1", name: "period", type: "int", defaultValue: 14 }],
    values: { period: 14 },
    onChange: () => {},
    description: customDesc,
  }));
  assert.ok(html.includes(customDesc));

  assert.equal(nextUnusedDefinitionName("param", []), "param_1");
  assert.equal(nextUnusedDefinitionName("param", [{ name: "param_1" }, { name: "param_2" }]), "param_3");
  assert.equal(nextUnusedDefinitionName("param", [{ name: "param_2" }]), "param_1");
  assert.equal(nextUnusedDefinitionName("state", [{ name: "state_1" }, { name: "state_3" }]), "state_2");

  const summaryCard = read("../../components/strategy-editor/StrategyIntentSummaryCard.tsx");
  assert.match(summaryCard, /key=\{`\$\{warning\.code\}:/);
});
