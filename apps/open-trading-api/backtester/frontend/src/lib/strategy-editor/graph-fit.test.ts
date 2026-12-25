import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_GRAPH_VIEWPORT,
  GRAPH_FIT_MIN_ZOOM,
  GRAPH_NODE_HEIGHT,
  GRAPH_NODE_WIDTH,
  NODE_KIND_LABELS,
  computeFitCanvas,
} from "./graph-fit";

const nodes = [
  { position: { x: 60, y: 120 } },
  { position: { x: 500, y: 470 } },
  { position: { x: 1360, y: 250 } },
  { position: { x: 800, y: 420 } },
];

test("computeFitCanvas 기본 minZoom 은 0.3 이고 옵션으로 0.25 까지 허용한다", () => {
  const defaultFit = computeFitCanvas(nodes, 480, 360);
  assert.equal(defaultFit.zoom, GRAPH_FIT_MIN_ZOOM);
  const narrowFit = computeFitCanvas(nodes, 480, 360, { minZoom: 0.25 });
  assert.ok(narrowFit.zoom >= 0.25 && narrowFit.zoom < GRAPH_FIT_MIN_ZOOM);

  for (const node of nodes) {
    const left = narrowFit.x + node.position.x * narrowFit.zoom;
    const top = narrowFit.y + node.position.y * narrowFit.zoom;
    assert.ok(left >= 0, `left ${left} inside canvas`);
    assert.ok(top >= 0, `top ${top} inside canvas`);
    assert.ok(left + GRAPH_NODE_WIDTH * narrowFit.zoom <= 480 + 1e-6, "right inside canvas");
    assert.ok(top + GRAPH_NODE_HEIGHT * narrowFit.zoom <= 360 + 1e-6, "bottom inside canvas");
  }
});

test("graph-fit 공용 상수는 870x440 기본 뷰포트와 7개 노드 라벨을 제공한다", () => {
  assert.deepEqual(DEFAULT_GRAPH_VIEWPORT, { width: 870, height: 440 });
  assert.deepEqual(Object.keys(NODE_KIND_LABELS), ["trigger", "indicator", "condition", "state", "action", "risk", "flow"]);
  assert.equal(NODE_KIND_LABELS.condition, "조건·비교·연산");
});
