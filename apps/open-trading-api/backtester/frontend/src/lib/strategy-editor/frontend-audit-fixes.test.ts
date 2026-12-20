import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import yaml from "js-yaml";
import { DEFAULT_NODE_DATA } from "../../components/strategy-editor/GraphEditor";
import { backtestJobStateLabel } from "../../components/backtest/RecentBacktests";
import { parseYamlToBuilderState } from "@/generated/frontend-shared/strategy/yamlImporter";
import { buildYamlString } from "@/generated/frontend-shared/strategy/yamlSerializer";
import { graphRiskNodeError, normalizeDocument } from "@/generated/frontend-shared/strategy/yamlNormalization";
import { ApiError } from "@/lib/api/client";
import { BACKTEST_INTERVAL_OPTIONS } from "@/lib/api/backtest-intervals";
import { openDocument } from "./edit-document";
import { strategySaveErrorMessage, STRATEGY_SAVE_CONFLICT_MESSAGE } from "./save-error";
import {
  applySignalPreviewInitial,
  buildSignalPreviewRequest,
  resolveSignalPreviewInitial,
  resolveSignalPreviewSessionContext,
} from "./signal-preview-sync";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

const BASE = `version: "1.2"
metadata: {name: R4}
strategy:
  id: r4_roundtrip
  indicators: [{id: sma, alias: sma_1, params: {period: 5}}]
  entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, compare_to: sma_1}]}
  exit: {logic: OR, conditions: [{indicator: close, operator: less_than, compare_to: sma_1}]}
risk:
  stop_loss: {enabled: true, percent: 5}
`;

test("P1-14: GraphEditor risk/flow 기본 노드는 금지 키 mode 없이 YAML 왕복·정규화를 통과한다", () => {
  assert.equal("mode" in DEFAULT_NODE_DATA.risk, false);
  assert.equal("mode" in DEFAULT_NODE_DATA.flow, false);
  assert.deepEqual(DEFAULT_NODE_DATA.risk, { rule: "time_stop", max_bars: 10 });
  assert.deepEqual(DEFAULT_NODE_DATA.flow, { flow: "if" });

  const { state } = parseYamlToBuilderState(BASE);
  const target = state.algorithm.graph.nodes.find((node) => node.kind === "action")?.id;
  assert.ok(target, "round-trip fixture has an action target node");
  const riskNode = {
    id: "risk_time_stop",
    kind: "risk" as const,
    title: "위험 관리",
    position: { x: 40, y: 40 },
    data: { ...DEFAULT_NODE_DATA.risk },
  };
  const flowNode = {
    id: "flow_if",
    kind: "flow" as const,
    title: "흐름 제어",
    position: { x: 40, y: 180 },
    data: { ...DEFAULT_NODE_DATA.flow },
  };
  const edited = {
    ...state,
    algorithm: {
      ...state.algorithm,
      builderMode: "algorithm_graph" as const,
      graph: {
        ...state.algorithm.graph,
        nodes: [...state.algorithm.graph.nodes, riskNode, flowNode],
        edges: [
          ...state.algorithm.graph.edges,
          { id: "edge_risk_out", source: riskNode.id, target, branch: "default" as const },
        ],
      },
    },
  };

  const source = buildYamlString(edited);
  assert.ok(!source.includes("mode: risk"), "risk node never serializes the forbidden mode key");
  assert.ok(!source.includes("mode: and"), "flow node never serializes the forbidden mode key");

  const parsed = yaml.load(source) as {
    strategy: { graph: { nodes: Array<{ id: string; data: Record<string, unknown> }> } };
  };
  const yamlRisk = parsed.strategy.graph.nodes.find((node) => node.id === riskNode.id);
  const yamlFlow = parsed.strategy.graph.nodes.find((node) => node.id === flowNode.id);
  assert.deepEqual(yamlRisk?.data, { rule: "time_stop", max_bars: 10 });
  assert.deepEqual(yamlFlow?.data, { flow: "if" });
  assert.equal("mode" in (yamlRisk?.data ?? {}), false);
  assert.equal("mode" in (yamlFlow?.data ?? {}), false);

  const normalized = normalizeDocument(structuredClone(parsed) as never);
  assert.equal(graphRiskNodeError(normalized as never), null, "connected default risk node passes pairing validation");

  const reopened = openDocument(source);
  const reopenedRisk = reopened.algorithm.graph.nodes.find((node) => node.id === riskNode.id);
  const reopenedFlow = reopened.algorithm.graph.nodes.find((node) => node.id === flowNode.id);
  assert.deepEqual(reopenedRisk?.data, { rule: "time_stop", max_bars: 10 });
  assert.deepEqual(reopenedFlow?.data, { flow: "if" });

  // 노드 종류 변경 시에도 이전 종류의 금지 키(mode 등)가 남지 않도록 DEFAULT_NODE_DATA 로 초기화한다.
  const graphEditorSource = read("../../components/strategy-editor/GraphEditor.tsx");
  assert.match(graphEditorSource, /nextKind === node\.kind \? \{ kind: nextKind \} : \{ kind: nextKind, data: \{ \.\.\.DEFAULT_NODE_DATA\[nextKind\] \} \}/);
});

test("P1-24③: signal preview request always carries market session/venue for KR and US", () => {
  const request = (market: "kr" | "us", venue?: string, session?: string) =>
    buildSignalPreviewRequest({
      strategy_yaml: "strategy: {}",
      market,
      symbol: market === "kr" ? "005930" : "AAPL",
      timeframe: "1d",
      start_date: "2026-01-02",
      end_date: "2026-06-30",
      venue,
      session,
    });

  assert.deepEqual(
    [request("kr", "krx").venue, request("kr", "krx").session],
    ["krx", "J"],
  );
  assert.deepEqual(
    [request("kr", "nxt").venue, request("kr", "nxt").session],
    ["nxt", "NX"],
  );
  assert.deepEqual(
    [request("kr", "unified").venue, request("kr", "unified").session],
    ["unified", "UN"],
  );
  assert.deepEqual(
    [request("kr", "nxt", "unified").venue, request("kr", "nxt", "unified").session],
    ["nxt", "NX"],
    "explicit venue takes precedence over stale session input",
  );
  for (const [session] of [["regular"], ["premarket"], ["after"], ["daytime"]] as const) {
    const us = request("us", "krx", session);
    assert.equal(us.venue, "us");
    assert.equal(us.session, session);
  }
  assert.deepEqual([request("us").venue, request("us").session], ["us", "regular"]);
  assert.deepEqual(resolveSignalPreviewSessionContext("kr", undefined, "NX"), { venue: "nxt", session: "NX" });
});

test("P1-24③: SignalPreviewPanel exposes all backend intervals and venue/session selectors", () => {
  assert.deepEqual(
    BACKTEST_INTERVAL_OPTIONS.map((option) => option.value),
    ["1d", "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m", "1w", "1mo", "1y"],
  );
  const panel = read("../../components/charts/SignalPreviewPanel.tsx");
  assert.match(panel, /BACKTEST_INTERVAL_OPTIONS\.map\(/);
  assert.ok(!panel.includes('const TIMEFRAMES = ["1d", "60m"'), "old six-timeframe list is gone");
  assert.match(panel, /buildSignalPreviewRequest\(/);
  assert.match(panel, /SIGNAL_PREVIEW_KR_VENUES\.map\(/);
  assert.match(panel, /SIGNAL_PREVIEW_US_SESSIONS\.map\(/);
  assert.match(panel, /aria-label="국내 거래소"/);
  assert.match(panel, /aria-label="미국 거래 시간대"/);
  assert.match(panel, /resolveSignalPreviewSessionContext\(/);

  const page = read("../../app/backtest/page.tsx");
  assert.match(page, /venue: resolveBacktestVenue\(market, venue\), session: resolveBacktestSession\(market, venue, usSession\)/);

  // Initial venue/session values only appear when provided (BT-UI-R3-03 compatibility).
  const plain = resolveSignalPreviewInitial({ market: "kr", symbol: "000250", timeframe: "1d", startDate: "2025-01-02", endDate: "2025-06-30" }, ["000250"]);
  assert.deepEqual(plain, { market: "kr", symbol: "000250", timeframe: "1d", startDate: "2025-01-02", endDate: "2025-06-30" });
  assert.equal("venue" in plain, false);
  assert.equal("session" in plain, false);
  const synced = resolveSignalPreviewInitial({ market: "us", symbol: "AAPL", timeframe: "1d", startDate: "2025-01-02", endDate: "2025-06-30", venue: "us", session: "premarket" });
  assert.equal(synced.venue, "us");
  assert.equal(synced.session, "premarket");
  const changed = applySignalPreviewInitial(plain, { market: "kr", symbol: "000250", timeframe: "1d", startDate: "2025-01-02", endDate: "2025-06-30", venue: "nxt", session: "NX" }, ["000250"]);
  assert.equal(changed.resetResult, true);
  assert.equal(changed.state.venue, "nxt");
});

test("P2-20: StrategyEditor save errors keep server Korean reasons and only fallback on transport errors", () => {
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(editor, /catch \(e\) \{ report\(strategySaveErrorMessage\(e\)\); return false; \}/);
  assert.ok(!editor.includes("저장하지 못했습니다. 연결을 확인한 뒤 다시 시도해 주세요."), "save no longer overwrites server errors inline");

  assert.equal(
    strategySaveErrorMessage(new ApiError(400, "전략 파일과 저장 이름을 확인해 주세요.")),
    "전략 파일과 저장 이름을 확인해 주세요.",
  );
  assert.equal(
    strategySaveErrorMessage(new ApiError(403, "전략 예시는 새 이름으로 저장해 주세요.")),
    "전략 예시는 새 이름으로 저장해 주세요.",
  );
  assert.equal(
    strategySaveErrorMessage(new ApiError(409, "다른 곳에서 바뀐 전략입니다. 다시 불러오거나 새 이름으로 저장해 주세요.")),
    "다른 곳에서 바뀐 전략입니다. 다시 불러오거나 새 이름으로 저장해 주세요.",
  );
  assert.equal(strategySaveErrorMessage(new ApiError(409, "conflict")), STRATEGY_SAVE_CONFLICT_MESSAGE);
  assert.equal(
    strategySaveErrorMessage(new ApiError(422, "request validation failed", { detail: "전략 내용을 확인한 뒤 다시 저장해 주세요." })),
    "전략 내용을 확인한 뒤 다시 저장해 주세요.",
  );
  assert.equal(
    strategySaveErrorMessage(new ApiError(502, "전략 검사에 연결하지 못했습니다. 잠시 후 다시 저장해 주세요.")),
    "전략 검사에 연결하지 못했습니다. 잠시 후 다시 저장해 주세요.",
  );
  assert.equal(
    strategySaveErrorMessage(new TypeError("Failed to fetch")),
    "저장하지 못했습니다. 연결을 확인한 뒤 다시 시도해 주세요.",
  );
});

test("P2-20: RecentBacktests labels cancelled jobs as 취소됨, never 처리 중", () => {
  assert.equal(backtestJobStateLabel("cancelled"), "취소됨");
  assert.notEqual(backtestJobStateLabel("cancelled"), "처리 중");
  assert.equal(backtestJobStateLabel("pending"), "대기 중");
  assert.equal(backtestJobStateLabel("queued"), "대기 중");
  assert.equal(backtestJobStateLabel("running"), "실행 중");
  assert.equal(backtestJobStateLabel("completed"), "완료");
  assert.equal(backtestJobStateLabel("failed"), "실패");
  const source = read("../../components/backtest/RecentBacktests.tsx");
  assert.match(source, /cancelled: "취소됨"/);
  assert.match(source, /pending: "대기 중"/);
  assert.match(source, /\{backtestJobStateLabel\(job\.state\)\}/);
});
