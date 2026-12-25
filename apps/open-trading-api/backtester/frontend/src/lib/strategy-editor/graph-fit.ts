import type {
  BuilderAlgorithmCanvasState,
  BuilderAlgorithmNodeKind,
} from "@/generated/frontend-shared/strategy/builder-types";

/** GraphCanvas 노드 규격. 레이아웃·viewport 맞춤 계산이 같은 값을 쓰도록 분리한다. */
export const GRAPH_NODE_WIDTH = 180;
export const GRAPH_NODE_HEIGHT = 56;
/** 맞춤 계산에서 캔버스 가장자리에 남기는 여백(px). */
export const GRAPH_FIT_PADDING = 24;
/** 초기 자동 맞춤은 확대하지 않고 1.0 을 상한으로 둔다(수동 확대는 별도). */
export const GRAPH_FIT_MAX_ZOOM = 1;
export const GRAPH_FIT_MIN_ZOOM = 0.3;
/** GraphCanvas·GraphEditor 가 함께 쓰는 기본 캔버스 크기(px). */
export const DEFAULT_GRAPH_VIEWPORT = { width: 870, height: 440 } as const;

/** 알고리즘 노드 종류의 한국어 표시 이름. */
export const NODE_KIND_LABELS: Record<BuilderAlgorithmNodeKind, string> = {
  trigger: "평가 시점", indicator: "지표", condition: "조건·비교·연산", state: "상태 변수",
  action: "매매 행동", risk: "위험 관리", flow: "흐름 제어",
};

export type GraphFitNode = { position: { x: number; y: number } };
export type GraphFitCanvas = BuilderAlgorithmCanvasState;

export type GraphFitOptions = {
  /** 허용하는 최소 배율. 기본값은 0.3. */
  minZoom?: number;
  /** 허용하는 최대 배율. 기본값은 1. */
  maxZoom?: number;
  /** 캔버스 가장자리 여백(px). 기본값은 24. */
  padding?: number;
};

/**
 * 모든 노드의 바운딩 박스를 여백과 함께 캔버스 안에 맞추는 변환을 계산한다.
 * zoom 은 기본 [0.3, 1] 범위로 제한하며, 결과 좌표는 화면 중앙 정렬된다.
 * 호출자가 minZoom/maxZoom/padding 으로 범위를 조정할 수 있다.
 */
export function computeFitCanvas(
  nodes: readonly GraphFitNode[],
  viewportWidth: number,
  viewportHeight: number,
  options: GraphFitOptions = {},
): GraphFitCanvas {
  if (nodes.length === 0) return { x: 0, y: 0, zoom: 1 };
  const minZoom = options.minZoom ?? GRAPH_FIT_MIN_ZOOM;
  const maxZoom = Math.max(minZoom, options.maxZoom ?? GRAPH_FIT_MAX_ZOOM);
  const padding = options.padding ?? GRAPH_FIT_PADDING;
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const node of nodes) {
    minX = Math.min(minX, node.position.x);
    minY = Math.min(minY, node.position.y);
    maxX = Math.max(maxX, node.position.x + GRAPH_NODE_WIDTH);
    maxY = Math.max(maxY, node.position.y + GRAPH_NODE_HEIGHT);
  }
  const width = Math.max(1, viewportWidth);
  const height = Math.max(1, viewportHeight);
  const boxWidth = Math.max(1, maxX - minX);
  const boxHeight = Math.max(1, maxY - minY);
  const availableWidth = Math.max(1, width - padding * 2);
  const availableHeight = Math.max(1, height - padding * 2);
  const rawZoom = Math.min(availableWidth / boxWidth, availableHeight / boxHeight, maxZoom);
  // 2자리에서 내림해 반올림 때문에 노드가 캔버스 밖으로 밀리지 않게 한다.
  const zoom = Math.min(
    maxZoom,
    Math.max(minZoom, Math.floor(rawZoom * 100) / 100 || minZoom),
  );
  const scaledWidth = boxWidth * zoom;
  const scaledHeight = boxHeight * zoom;
  return {
    x: Math.round((width - scaledWidth) / 2 - minX * zoom),
    y: Math.round((height - scaledHeight) / 2 - minY * zoom),
    zoom,
  };
}
