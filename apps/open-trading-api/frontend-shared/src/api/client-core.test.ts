import assert from "node:assert/strict";
import test from "node:test";

import {
  TRADE_MODE_STORAGE_KEY,
  USER_ID_STORAGE_KEY,
  getStoredValue,
  mergeJsonHeaders,
  withTradeModeHeaders,
} from "./client-core";

function withWindow<T>(value: unknown, run: () => T): T {
  const had = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value,
  });
  try {
    return run();
  } finally {
    if (had) Object.defineProperty(globalThis, "window", had);
    else Reflect.deleteProperty(globalThis, "window");
  }
}

test("getStoredValue returns null when window is absent and reads localStorage when available", () => {
  assert.equal(getStoredValue(TRADE_MODE_STORAGE_KEY), null);

  const backing = new Map<string, string>([
    [TRADE_MODE_STORAGE_KEY, "real"],
    [USER_ID_STORAGE_KEY, "operator-1"],
  ]);
  withWindow(
    {
      localStorage: {
        getItem: (key: string) => backing.get(key) ?? null,
      },
    },
    () => {
      assert.equal(getStoredValue(TRADE_MODE_STORAGE_KEY), "real");
      assert.deepEqual(withTradeModeHeaders({ "X-Custom": "1" }), {
        "X-Custom": "1",
        "X-Trade-Mode": "real",
        "X-User-Id": "operator-1",
      });
    },
  );
});

test("getStoredValue, withTradeModeHeaders, and mergeJsonHeaders survive localStorage SecurityError", () => {
  const securityError = Object.assign(new Error("Access is denied for this document."), {
    name: "SecurityError",
  });

  withWindow(
    {
      localStorage: {
        getItem: () => {
          throw securityError;
        },
      },
    },
    () => {
      assert.equal(getStoredValue(TRADE_MODE_STORAGE_KEY), null);
      assert.deepEqual(withTradeModeHeaders({ "X-Trace": "abc" }), {
        "X-Trace": "abc",
      });
      assert.deepEqual(mergeJsonHeaders({ "X-Trace": "abc" }), {
        "Content-Type": "application/json",
        "X-Trace": "abc",
      });
    },
  );

  // Also guard when accessing window.localStorage getter itself throws SecurityError.
  const lockedWindow = {};
  Object.defineProperty(lockedWindow, "localStorage", {
    get() {
      throw securityError;
    },
  });
  withWindow(lockedWindow, () => {
    assert.equal(getStoredValue(TRADE_MODE_STORAGE_KEY), null);
    assert.deepEqual(mergeJsonHeaders(), {
      "Content-Type": "application/json",
    });
  });
});
