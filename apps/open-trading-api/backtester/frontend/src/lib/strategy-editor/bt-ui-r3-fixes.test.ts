import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  DEFAULT_GRAPH_VIEWPORT,
  GRAPH_FIT_MAX_ZOOM,
  GRAPH_FIT_MIN_ZOOM,
  GRAPH_NODE_HEIGHT,
  GRAPH_NODE_WIDTH,
  NODE_KIND_LABELS,
  computeFitCanvas,
} from "./graph-fit";
import { GraphCanvas, autoLayout, computeFitViewport } from "../../components/strategy-editor/GraphCanvas";
import type { BuilderAlgorithmEdge, BuilderAlgorithmNode } from "../../generated/frontend-shared/strategy/builder-types";
import {
  applySignalPreviewInitial,
  resolveSignalPreviewInitial,
  signalPreviewSyncSignature,
} from "./signal-preview-sync";
import { formatMobileBadgeCount } from "../mobile-nav-badge";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

test("BT-UI-R3-01: GraphCanvas는 다크모드 대응 정식 토큰만 쓰고 라이트 폴백을 남기지 않는다", () => {
  const canvas = read("../../components/strategy-editor/GraphCanvas.tsx");
  for (const banned of ["--ds-text", "--ds-surface-2", "--ds-border", "#cbd5e1", "#f8fafc", "#0f172a"]) {
    assert.ok(!canvas.includes(banned), `banned token/fallback remains: ${banned}`);
  }
  assert.ok(!/var\(--ds-[a-z0-9-]+,\s*#/.test(canvas), "no hard-coded light fallbacks on design tokens");
  assert.match(canvas, /background: "var\(--ds-surface-sunken\)"/);
  assert.match(canvas, /border: "1px solid var\(--ds-hairline\)"/);
  assert.match(canvas, /background: "var\(--ds-surface\)", color: "var\(--ds-ink\)"/);
  assert.match(canvas, /var\(--ds-hairline-strong\)/);
  assert.match(canvas, /border: "2px solid var\(--ds-surface\)"/);
});

test("BT-UI-R3-02: GraphCanvas 포트 원형·노드 좌측 6px 색상띠·전체 맞춤 UI를 보장한다", () => {
  const canvas = read("../../components/strategy-editor/GraphCanvas.tsx");
  const css = read("../../app/globals.css");
  const editor = read("../../components/strategy-editor/GraphEditor.tsx");

  // 포트는 14x14 원형을 유지하고 .se-page button 의 40px 최소 높이를 CSS로도 덮는다.
  assert.match(canvas, /width: 14, height: 14, minWidth: 0, minHeight: 0, padding: 0/);
  assert.match(canvas, /boxSizing: "border-box", borderRadius: "9999px"/);
  assert.match(canvas, /className="se-graph-port"/);
  assert.match(css, /\.se-page \.se-graph-port\s*\{[^}]*min-height:\s*0[^}]*min-width:\s*0[^}]*padding:\s*0/);

  // 노드 컨테이너는 포트가 잘리지 않도록 overflow visible, 내부 제목만 ellipsis 유지.
  const nodeStart = canvas.indexOf('background: "var(--ds-surface)", color: "var(--ds-ink)"');
  assert.ok(nodeStart > 0);
  const nodeStyle = canvas.slice(nodeStart, canvas.indexOf("onPointerDown", nodeStart));
  assert.ok(nodeStyle.includes('overflow: "visible"'));
  assert.ok(!/overflow:\s*"hidden"/.test(nodeStyle));
  assert.match(canvas, /whiteSpace: "nowrap", textOverflow: "ellipsis", overflow: "hidden"/);

  // border 단축 속성이 borderLeft 색상띠를 덮지 않는다.
  assert.ok(!/(^|[,{\s])border:\s*`/.test(nodeStyle), "node card must not use border shorthand");
  assert.match(nodeStyle, /borderTop:/);
  assert.match(nodeStyle, /borderRight:/);
  assert.match(nodeStyle, /borderBottom:/);
  assert.match(nodeStyle, /borderLeft: `6px solid \$\{color\}`/);

  // 툴바 전체 맞춤 버튼과 편집 전환/자동 정렬의 fit 연동.
  assert.match(canvas, />전체 맞춤<\/button>/);
  assert.match(canvas, /computeFitCanvas\(nodes, viewportWidth, viewportHeight, \{ minZoom: MIN_ZOOM \}\)/);
  assert.match(editor, /computeFitCanvas\(layouted, DEFAULT_GRAPH_VIEWPORT\.width, DEFAULT_GRAPH_VIEWPORT\.height\)/);
  assert.match(editor, /computeFitCanvas\(layouted, viewport\.width, viewport\.height\)/);
  assert.equal(DEFAULT_GRAPH_VIEWPORT.width, 870);
  assert.equal(DEFAULT_GRAPH_VIEWPORT.height, 440);
  assert.deepEqual(Object.keys(NODE_KIND_LABELS), ["trigger", "indicator", "condition", "state", "action", "risk", "flow"]);
});

test("BT-UI-R3-02: computeFitCanvas는 넓은 노드 집합을 870x440 캔버스 안에 [0.3, 1] 배율로 맞춘다", () => {
  const nodes = [
    { position: { x: 60, y: 120 } },
    { position: { x: 500, y: 470 } },
    { position: { x: 1360, y: 250 } },
    { position: { x: 200, y: 300 } },
    { position: { x: 800, y: 420 } },
    { position: { x: 1000, y: 150 } },
    { position: { x: 120, y: 400 } },
    { position: { x: 700, y: 120 } },
    { position: { x: 1300, y: 460 } },
    { position: { x: 420, y: 200 } },
  ];
  const viewportWidth = 870;
  const viewportHeight = 440;
  const fit = computeFitCanvas(nodes, viewportWidth, viewportHeight);
  assert.ok(fit.zoom >= GRAPH_FIT_MIN_ZOOM && fit.zoom <= GRAPH_FIT_MAX_ZOOM);
  assert.ok(fit.zoom <= 1);
  for (const node of nodes) {
    const left = fit.x + node.position.x * fit.zoom;
    const top = fit.y + node.position.y * fit.zoom;
    assert.ok(left >= 0, `left ${left} inside canvas`);
    assert.ok(top >= 0, `top ${top} inside canvas`);
    assert.ok(left + GRAPH_NODE_WIDTH * fit.zoom <= viewportWidth + 1e-6, `right inside canvas`);
    assert.ok(top + GRAPH_NODE_HEIGHT * fit.zoom <= viewportHeight + 1e-6, `bottom inside canvas`);
  }
  // 빈 노드/과도하게 작은 뷰포트 안전 처리.
  assert.deepEqual(computeFitCanvas([], viewportWidth, viewportHeight), { x: 0, y: 0, zoom: 1 });
  const tiny = computeFitCanvas(nodes, 100, 100);
  assert.equal(tiny.zoom, GRAPH_FIT_MIN_ZOOM);
});

test("FABLE-LIVE-02: computeFitViewport는 좁은 2컬럼 폭에서도 8개 노드를 모두 수용한다", () => {
  const nodes = Array.from({ length: 8 }, (_, index) => ({
    id: `node_${index}`,
    kind: "condition" as const,
    title: `노드 ${index}`,
    position: { x: 0, y: 0 },
    data: {},
  })) as BuilderAlgorithmNode[];
  const edges = Array.from({ length: 7 }, (_, index) => ({
    id: `edge_${index}`,
    source: `node_${index}`,
    target: `node_${index + 1}`,
    branch: "default" as const,
  })) as BuilderAlgorithmEdge[];
  const positions = autoLayout(nodes, edges);
  const layouted = nodes.map((node) => ({ position: positions[node.id] ?? node.position }));
  const viewportWidth = 520;
  const viewportHeight = 360;
  const fit = computeFitViewport(layouted, viewportWidth, viewportHeight);
  assert.ok(fit.zoom >= 0.25 && fit.zoom <= 1, `zoom ${fit.zoom} within [0.25, 1]`);
  assert.ok(fit.zoom < 1, "narrow viewport must shrink below 100%");
  for (const node of layouted) {
    const left = fit.x + node.position.x * fit.zoom;
    const top = fit.y + node.position.y * fit.zoom;
    assert.ok(left >= 0, `left ${left} inside canvas`);
    assert.ok(top >= 0, `top ${top} inside canvas`);
    assert.ok(left + GRAPH_NODE_WIDTH * fit.zoom <= viewportWidth + 1e-6, "right inside canvas");
    assert.ok(top + GRAPH_NODE_HEIGHT * fit.zoom <= viewportHeight + 1e-6, "bottom inside canvas");
  }
  // 넓은 컨테이너에서는 기존 computeFitCanvas와 동일하다.
  assert.deepEqual(computeFitViewport(layouted, 870, 440), computeFitCanvas(layouted, 870, 440));
});

test("FABLE-LIVE-02: GraphCanvas 툴바 배율 표시는 1개만 존재하고 ResizeObserver로 자동 맞춤한다", () => {
  const markup = renderToStaticMarkup(React.createElement(GraphCanvas, {
    nodes: [],
    edges: [],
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
  const toolbarStart = markup.indexOf('role="toolbar"');
  const toolbarEnd = markup.indexOf("</div>", toolbarStart);
  assert.ok(toolbarStart >= 0 && toolbarEnd > toolbarStart, "toolbar markup exists");
  const toolbar = markup.slice(toolbarStart, toolbarEnd);
  const percentSpans = toolbar.match(/<span[^>]*>[^<]*%<\/span>/g) ?? [];
  assert.equal(percentSpans.length, 1, `expected one percent span, got ${JSON.stringify(percentSpans)}`);
  assert.match(percentSpans[0], /aria-live="polite"/);
  assert.match(percentSpans[0], />100%<\/span>$/);
  assert.ok(!/>\s*\d+%\s*<\/button>/.test(toolbar), "no separate duplicate percent button");
  const buttons = toolbar.match(/<button\b[^>]*>/g) ?? [];
  assert.ok(buttons.length > 0);
  for (const tag of buttons) assert.match(tag, /class="[^"]*\bds-btn\b/, `button without ds-btn: ${tag}`);

  const canvas = read("../../components/strategy-editor/GraphCanvas.tsx");
  assert.match(canvas, /new ResizeObserver\(/);
  assert.match(canvas, /typeof ResizeObserver !== "undefined"/);
  assert.match(canvas, /userInteractedRef/);
  assert.match(canvas, /computeFitViewport\(/);
});

test("BT-UI-R3-03: 결과 전환 시 SignalPreviewPanel 초기 상태가 KR → US → KR 로 동기화된다", () => {
  const page = read("../../app/backtest/page.tsx");
  const panel = read("../../components/charts/SignalPreviewPanel.tsx");
  assert.match(page, /<SignalPreviewPanel\b[^>]*\bkey=\{`\$\{result\.run_id \?\? ""\}:\$\{market\}:\$\{selectedStocks\[0\] \?\? ""\}:\$\{interval\}:\$\{startDate\}:\$\{endDate\}`\}/);
  assert.match(panel, /useEffect\(\(\) => \{/);
  assert.match(panel, /applySignalPreviewInitial\(/);
  assert.match(panel, /setData\(null\)/);
  assert.match(panel, /setError\(""\)/);

  const krInitial = { market: "kr" as const, symbol: "000250", timeframe: "1d", startDate: "2025-01-02", endDate: "2025-06-30" };
  const usInitial = { market: "us" as const, symbol: "AAPL", timeframe: "60m", startDate: "2025-03-03", endDate: "2025-09-30" };
  const krAgain = { market: "kr" as const, symbol: "005930", timeframe: "1d", startDate: "2024-11-01", endDate: "2025-04-30" };

  const first = resolveSignalPreviewInitial(krInitial, ["000250"]);
  assert.deepEqual(first, { market: "kr", symbol: "000250", timeframe: "1d", startDate: "2025-01-02", endDate: "2025-06-30" });
  const same = applySignalPreviewInitial(first, krInitial, ["000250"]);
  assert.equal(same.resetResult, false);
  assert.equal(same.state, first);

  const toUs = applySignalPreviewInitial(first, usInitial, ["AAPL"]);
  assert.equal(toUs.resetResult, true);
  assert.deepEqual(toUs.state, { market: "us", symbol: "AAPL", timeframe: "60m", startDate: "2025-03-03", endDate: "2025-09-30" });

  const backToKr = applySignalPreviewInitial(toUs.state, krAgain, ["005930"]);
  assert.equal(backToKr.resetResult, true);
  assert.deepEqual(backToKr.state, { market: "kr", symbol: "005930", timeframe: "1d", startDate: "2024-11-01", endDate: "2025-04-30" });
  assert.notEqual(signalPreviewSyncSignature(first), signalPreviewSyncSignature(toUs.state));
});

test("BT-UI-R3-04: GraphEditor 하단 컨트롤은 정식 ds 클래스를 갖고 모바일 배지는 축약된다", () => {
  const editor = read("../../components/strategy-editor/GraphEditor.tsx");
  const buttons = editor.match(/<button\b[^>]*>/g) ?? [];
  assert.ok(buttons.length > 0);
  for (const tag of buttons) {
    assert.match(tag, /className="[^"]*\bds-btn\b/, `button without ds-btn: ${tag}`);
  }
  for (const match of editor.match(/<select\b[^>]*>/g) ?? []) {
    assert.match(match, /className="[^"]*\bds-select\b/, `select without ds-select: ${match}`);
  }
  for (const match of editor.match(/<input\b[^>]*>/g) ?? []) {
    assert.match(match, /className="[^"]*\bds-input\b/, `input without ds-input: ${match}`);
  }
  for (const match of editor.match(/<textarea\b[^>]*>/g) ?? []) {
    assert.match(match, /className="[^"]*\bds-input\b/, `textarea without ds-input: ${match}`);
  }

  assert.equal(formatMobileBadgeCount(32305), "999+");
  assert.equal(formatMobileBadgeCount(1000), "999+");
  assert.equal(formatMobileBadgeCount(999), "999");
  assert.equal(formatMobileBadgeCount(42), "42");
  const shell = read("../../components/layout/BacktesterShell.tsx");
  assert.match(shell, /aria-label=\{`미처리 \$\{unhandled\}건`\}>\{formatMobileBadgeCount\(unhandled \?\? 0\)\}/);
  assert.doesNotMatch(shell, /style=\{\{ position: "absolute", top: -7, right: -12 \}\}/);
  const shellCss = read("../../components/layout/shell-redesign.css");
  assert.match(shellCss, /\.ds-backtester-mobile-nav-badge\s*\{[^}]*top:\s*-6px;[^}]*left:\s*calc\(100%\s*\+\s*2px\);/);

  const css = read("../../app/globals.css");
  assert.match(css, /@media \(max-width: 900px\) \{[\s\S]*?\.ds-backtest-chart-tooltip\s*\{[^}]*max-height:[^}]*overflow-y:\s*auto/);
  assert.doesNotMatch(css, /\.ds-backtest-equity-chart\s*\{[^}]*margin-top:\s*(?:210|280)px/);
});
