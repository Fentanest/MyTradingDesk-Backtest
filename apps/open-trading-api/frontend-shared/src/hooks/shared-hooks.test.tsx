import assert from "node:assert/strict";
import test from "node:test";
import * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  FOCUSABLE_SELECTOR,
  focusableElements,
  getNextFocusIndex,
  lockBodyScroll,
  useFocusTrap,
} from "./use-focus-trap";
import { subscribeNone, useMounted } from "./use-mounted";
import { isOutsideClickTarget, useOutsideClick } from "./use-outside-click";
import {
  getPageVisibleSnapshot,
  getServerPageVisibleSnapshot,
  subscribePageVisibility,
  subscribePageVisible,
  useOnPageVisible,
  usePageVisibility,
} from "./use-page-visibility";
import { useVisiblePolling } from "./use-visible-polling";

function withDocument<T>(
  value: Record<string, unknown>,
  run: () => T,
): T {
  const had = Object.getOwnPropertyDescriptor(globalThis, "document");
  Object.defineProperty(globalThis, "document", {
    configurable: true,
    value,
  });
  try {
    return run();
  } finally {
    if (had) Object.defineProperty(globalThis, "document", had);
    else Reflect.deleteProperty(globalThis, "document");
  }
}

test("useMounted renders false on the server and exports a stable no-op subscriber", () => {
  assert.equal(typeof subscribeNone, "function");
  const unsubscribe = subscribeNone();
  assert.equal(typeof unsubscribe, "function");

  function Probe() {
    return React.createElement("span", null, String(useMounted()));
  }
  assert.equal(renderToStaticMarkup(React.createElement(Probe)), "<span>false</span>");
});

test("page visibility store functions track visibilitychange and ignore hidden transitions", () => {
  class FakeDoc extends EventTarget {
    visibilityState: DocumentVisibilityState = "visible";
  }
  const doc = new FakeDoc();
  withDocument(doc, () => {
    assert.equal(getServerPageVisibleSnapshot(), true);
    assert.equal(getPageVisibleSnapshot(), true);

    let storeChanges = 0;
    const unsubscribeStore = subscribePageVisibility(() => {
      storeChanges += 1;
    });
    let visibleCalls = 0;
    const unsubscribeVisible = subscribePageVisible(() => {
      visibleCalls += 1;
    });

    doc.visibilityState = "hidden";
    doc.dispatchEvent(new Event("visibilitychange"));
    assert.equal(getPageVisibleSnapshot(), false);
    assert.equal(storeChanges, 1);
    assert.equal(visibleCalls, 0);

    doc.visibilityState = "visible";
    doc.dispatchEvent(new Event("visibilitychange"));
    assert.equal(getPageVisibleSnapshot(), true);
    assert.equal(storeChanges, 2);
    assert.equal(visibleCalls, 1);

    unsubscribeStore();
    unsubscribeVisible();
    doc.dispatchEvent(new Event("visibilitychange"));
    assert.equal(storeChanges, 2);
    assert.equal(visibleCalls, 1);
  });
  assert.equal(getPageVisibleSnapshot(), true, "SSR-safe outside the browser");
});

test("visibility hooks render their server snapshots without browser globals", () => {
  function Probe() {
    const visible = usePageVisibility();
    useOnPageVisible(() => undefined);
    useVisiblePolling(() => undefined, 1000);
    return React.createElement("span", null, String(visible));
  }
  assert.equal(renderToStaticMarkup(React.createElement(Probe)), "<span>true</span>");
});

test("outside click hook renders on SSR and pure target matching respects every ref", () => {
  function Probe() {
    const ref = React.useRef<HTMLDivElement | null>(null);
    useOutsideClick(ref, () => undefined);
    return React.createElement("div", { ref });
  }
  assert.equal(renderToStaticMarkup(React.createElement(Probe)), "<div></div>");

  const target = {} as Node;
  assert.equal(isOutsideClickTarget(null, []), true);
  assert.equal(isOutsideClickTarget(target, [{ contains: () => true }]), false);
  assert.equal(
    isOutsideClickTarget(target, [
      { contains: () => true },
      { contains: () => false },
    ]),
    false,
  );
  assert.equal(
    isOutsideClickTarget(target, [
      { contains: () => false },
      { contains: () => false },
    ]),
    true,
  );
});

test("focus trap pure helpers wrap Tab indices and expose the shared selector", () => {
  assert.match(FOCUSABLE_SELECTOR, /button:not\(\[disabled\]\)/);
  assert.deepEqual(focusableElements(null), []);
  assert.equal(getNextFocusIndex(0, 0, false), -1);
  assert.equal(getNextFocusIndex(0, 3, false), 1);
  assert.equal(getNextFocusIndex(2, 3, false), 0);
  assert.equal(getNextFocusIndex(0, 3, true), 2);
  assert.equal(getNextFocusIndex(1, 3, true), 0);
  assert.equal(getNextFocusIndex(-1, 3, false), 0);
  assert.equal(getNextFocusIndex(-1, 3, true), 2);

  function Probe() {
    const ref = useFocusTrap<HTMLDivElement>(true, () => undefined, undefined, {
      lockBodyScroll: false,
    });
    return React.createElement("div", { ref });
  }
  assert.equal(renderToStaticMarkup(React.createElement(Probe)), "<div></div>");
});

test("lockBodyScroll ref-counts nested locks and restores the previous overflow", () => {
  const body = { style: { overflow: "auto" } };
  withDocument({ body }, () => {
    const releaseFirst = lockBodyScroll();
    assert.equal(body.style.overflow, "hidden");
    const releaseSecond = lockBodyScroll();
    releaseSecond();
    assert.equal(body.style.overflow, "hidden");
    releaseFirst();
    assert.equal(body.style.overflow, "auto");
    releaseFirst();
    assert.equal(body.style.overflow, "auto", "double release must not corrupt the restore");
  });
});
