import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import { INITIAL_STATE } from "@/hooks/useStrategyBuilder";
import { buildStarterState } from "./strategy-starters";
import { canPreviewStrategySignals, shouldAutoRunSignalPreview } from "./signal-preview-sync";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

const emptyDocumentCheck = { document: { valid: false } };
const stubCondition = {
  id: "cond_1",
  left: { type: "value" as const, value: 1 },
  operator: "greater_than" as const,
  right: { type: "value" as const, value: 0 },
};

test("초기 빈 stage_builder 전략은 신호 미리보기 대상이 아니다", () => {
  assert.equal(canPreviewStrategySignals(INITIAL_STATE), false);
  assert.equal(canPreviewStrategySignals(INITIAL_STATE, null), false);
  assert.equal(INITIAL_STATE.algorithm.builderMode, "stage_builder");
  assert.equal(INITIAL_STATE.entry.conditions.length, 0);
  assert.equal(INITIAL_STATE.exit.conditions.length, 0);
  assert.equal(INITIAL_STATE.trading?.conditions.length, 0);
});

test("조건이 있는 stage_builder(스타터 포함)는 미리보기 대상이다", () => {
  const trend = buildStarterState("trend");
  assert.equal(canPreviewStrategySignals(trend), true);

  const nested = {
    ...INITIAL_STATE,
    entry: {
      logic: "AND" as const,
      conditions: [],
      groups: [{ logic: "OR" as const, conditions: [stubCondition] }],
    },
  };
  assert.equal(canPreviewStrategySignals(nested), true);

  const tradingOnly = {
    ...INITIAL_STATE,
    trading: { logic: "AND" as const, conditions: [stubCondition] },
  };
  assert.equal(canPreviewStrategySignals(tradingOnly), true);

  const emptyGroupsOnly = {
    ...INITIAL_STATE,
    entry: {
      logic: "AND" as const,
      conditions: [],
      groups: [{ logic: "OR" as const, conditions: [] }],
    },
  };
  assert.equal(canPreviewStrategySignals(emptyGroupsOnly), false);
});

test("algorithm_graph 는 노드가 1개 이상일 때만 미리보기 대상이다", () => {
  const emptyGraph = {
    ...INITIAL_STATE,
    algorithm: {
      ...INITIAL_STATE.algorithm,
      builderMode: "algorithm_graph" as const,
      graph: { ...INITIAL_STATE.algorithm.graph, nodes: [] },
    },
  };
  assert.equal(canPreviewStrategySignals(emptyGraph), false);

  const oneNode = {
    ...emptyGraph,
    algorithm: {
      ...emptyGraph.algorithm,
      graph: {
        ...emptyGraph.algorithm.graph,
        nodes: [{ id: "n1", kind: "trigger" as const, title: "시작", position: { x: 0, y: 0 } }],
      },
    },
  };
  assert.equal(canPreviewStrategySignals(oneNode), true);
});

test("문서 검증이 실패하면 조건이 있어도 미리보기를 호출하지 않는다", () => {
  const trend = buildStarterState("trend");
  assert.equal(canPreviewStrategySignals(trend, emptyDocumentCheck), false);
  assert.equal(
    canPreviewStrategySignals(trend, { document: { valid: true } }),
    true,
  );
  assert.equal(
    shouldAutoRunSignalPreview({ autoRun: true, disabled: false, ready: true, previewable: false }),
    false,
  );
  assert.equal(
    shouldAutoRunSignalPreview({ autoRun: true, disabled: false, ready: true, previewable: true }),
    true,
  );
});

test("SignalPreviewPanel 과 StrategyEditor 가 previewable 가드와 빈 상태 안내를 연결한다", () => {
  const panel = read("../../components/charts/SignalPreviewPanel.tsx");
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");

  // 빈 상태 안내 기본 문구와 role="status" 박스
  assert.match(panel, /DEFAULT_EMPTY_PREVIEW_MESSAGE\s*=\s*"매수·매도 조건을 추가하면 여기에서 바로 차트 타점을 미리볼 수 있습니다\."/);
  assert.match(panel, /previewable = true/);
  assert.match(panel, /previewable === false|!previewable/);
  assert.match(panel, /role="status"[^>]*data-testid="signal-preview-empty"/);

  // autoRun effect 와 run() 모두 previewable 을 확인하고 버튼을 비활성화한다
  assert.match(panel, /shouldAutoRunSignalPreview\(\{ autoRun, disabled, ready, previewable \}\)/);
  assert.match(panel, /if \(!previewable \|\| !symbol\.trim\(\)/);
  assert.match(panel, /disabled=\{disabled \|\| busy \|\| !ready \|\| !previewable\}/);
  assert.match(panel, /seq\.current \+= 1;[\s\S]*setData\(null\);[\s\S]*setError\(""\);[\s\S]*setBusy\(false\);/);

  // 전략 편집기가 판별 결과를 그대로 전달한다
  assert.match(editor, /canPreviewStrategySignals\(state, check\)/);
  assert.match(editor, /<SignalPreviewPanel[\s\S]*?previewable=\{canPreviewSignals\}/);
});
