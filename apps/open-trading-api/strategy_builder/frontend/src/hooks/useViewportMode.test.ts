import assert from "node:assert/strict";
import test from "node:test";

import {
  getViewportServerSnapshot,
  getViewportSnapshot,
  MOBILE_VIEWPORT_QUERY,
} from "./useViewportMode";

function withMatch(matches: boolean, run: () => void) {
  const previousWindow = globalThis.window;
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      matchMedia(query: string) {
        assert.equal(query, "(max-width: 900px)");
        return { matches };
      },
    },
  });
  try {
    run();
  } finally {
    if (previousWindow === undefined) {
      Reflect.deleteProperty(globalThis, "window");
    } else {
      Object.defineProperty(globalThis, "window", {
        configurable: true,
        value: previousWindow,
      });
    }
  }
}

test("모바일 viewport 정본은 900px 이하 matchMedia 하나다", () => {
  assert.equal(MOBILE_VIEWPORT_QUERY, "(max-width: 900px)");
  withMatch(true, () => assert.equal(getViewportSnapshot(), "mobile"));
  withMatch(false, () => assert.equal(getViewportSnapshot(), "desktop"));
});

test("서버 snapshot은 hydration 트리를 desktop으로 고정한다", () => {
  assert.equal(getViewportServerSnapshot(), "desktop");
});
