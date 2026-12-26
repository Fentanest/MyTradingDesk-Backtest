import assert from "node:assert/strict";
import test from "node:test";
import * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { getDsThemeSnapshot } from "./use-ds-theme";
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
import { createSingleFlightTrigger, useVisiblePolling } from "./use-visible-polling";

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

test("getDsThemeSnapshot reads URL theme without storage or history side effects", () => {
  let setItemCalls = 0;
  let replaceStateCalls = 0;
  withWindow(
    {
      location: { search: "?theme=dark&tab=orders", pathname: "/trading", hash: "#top" },
      localStorage: {
        getItem: () => "light",
        setItem: () => {
          setItemCalls += 1;
        },
      },
      history: {
        replaceState: () => {
          replaceStateCalls += 1;
        },
      },
    },
    () => {
      assert.equal(getDsThemeSnapshot(), "dark");
      assert.equal(setItemCalls, 0);
      assert.equal(replaceStateCalls, 0);
    },
  );
});

test("focusableElements filters hidden ancestors, closed details, invisible styles, and zero-rect nodes", () => {
  interface FakeNode {
    id: string;
    tagName?: string;
    attrs?: Record<string, string>;
    parentElement?: FakeNode | null;
    closestMap?: Record<string, FakeNode | null>;
    style?: { display: string; visibility: string };
    rects?: number;
    hasAttribute: (name: string) => boolean;
    getAttribute: (name: string) => string | null;
    closest: (selector: string) => FakeNode | null;
    getClientRects: () => { length: number };
  }

  const makeNode = (
    id: string,
    opts: {
      tagName?: string;
      attrs?: Record<string, string>;
      parentElement?: FakeNode | null;
      closestMap?: Record<string, FakeNode | null>;
      style?: { display: string; visibility: string };
      rects?: number;
    } = {},
  ): FakeNode => ({
    id,
    tagName: opts.tagName ?? "BUTTON",
    attrs: opts.attrs ?? {},
    parentElement: opts.parentElement ?? null,
    closestMap: opts.closestMap ?? {},
    style: opts.style ?? { display: "inline-flex", visibility: "visible" },
    rects: opts.rects ?? 1,
    hasAttribute(name) {
      return Object.prototype.hasOwnProperty.call(this.attrs ?? {}, name);
    },
    getAttribute(name) {
      return (this.attrs ?? {})[name] ?? null;
    },
    closest(selector) {
      return (this.closestMap ?? {})[selector] ?? null;
    },
    getClientRects() {
      return { length: this.rects ?? 1 };
    },
  });

  const closedDetails = makeNode("closed-details", { tagName: "DETAILS" });
  const visibleBtn = makeNode("visible-btn");
  const hiddenAncestorBtn = makeNode("hidden-ancestor-btn", {
    closestMap: { "[hidden],[aria-hidden='true'],[inert]": makeNode("hidden-parent") },
  });
  const ariaHiddenAncestorBtn = makeNode("aria-hidden-ancestor-btn", {
    closestMap: { "[hidden],[aria-hidden='true'],[inert]": makeNode("aria-parent") },
  });
  const inertAncestorBtn = makeNode("inert-ancestor-btn", {
    closestMap: { "[hidden],[aria-hidden='true'],[inert]": makeNode("inert-parent") },
  });
  const closedDetailsBodyBtn = makeNode("closed-details-body-btn", {
    closestMap: { "details:not([open])": closedDetails },
  });
  const closedDetailsDirectSummary = makeNode("closed-details-summary", {
    tagName: "SUMMARY",
    parentElement: closedDetails,
    closestMap: { "details:not([open])": closedDetails },
  });
  const displayNoneBtn = makeNode("display-none-btn", {
    style: { display: "none", visibility: "visible" },
  });
  const visibilityHiddenBtn = makeNode("visibility-hidden-btn", {
    style: { display: "block", visibility: "hidden" },
  });
  const zeroRectBtn = makeNode("zero-rect-btn", { rects: 0 });

  const allNodes = [
    visibleBtn,
    hiddenAncestorBtn,
    ariaHiddenAncestorBtn,
    inertAncestorBtn,
    closedDetailsBodyBtn,
    closedDetailsDirectSummary,
    displayNoneBtn,
    visibilityHiddenBtn,
    zeroRectBtn,
  ];

  const fakeContainer = {
    querySelectorAll: () => allNodes,
  } as unknown as HTMLElement;

  withWindow(
    {
      getComputedStyle: (el: FakeNode) => el.style ?? { display: "block", visibility: "visible" },
    },
    () => {
      const result = focusableElements(fakeContainer).map((node) => (node as unknown as FakeNode).id);
      assert.deepEqual(result, ["visible-btn", "closed-details-summary"]);
    },
  );
});

test("createSingleFlightTrigger deduplicates in-flight async polls and recovers after reject/throw", async () => {
  let resolveFirst!: () => void;
  const calls: boolean[] = [];
  let mode: "pending" | "reject" | "throw" | "ok" = "pending";

  const trigger = createSingleFlightTrigger((background) => {
    calls.push(background);
    if (mode === "pending") {
      return new Promise<void>((resolve) => {
        resolveFirst = resolve;
      });
    }
    if (mode === "reject") {
      return Promise.reject(new Error("network failed"));
    }
    if (mode === "throw") {
      throw new Error("sync boom");
    }
    return undefined;
  });

  assert.equal(trigger(false), true);
  assert.equal(trigger(true), false, "overlapping trigger while pending must be skipped");
  assert.deepEqual(calls, [false]);

  resolveFirst();
  await Promise.resolve();
  await Promise.resolve();

  mode = "reject";
  assert.equal(trigger(true), true, "next trigger runs after first promise settles");
  await Promise.resolve();
  await Promise.resolve();

  mode = "throw";
  assert.equal(trigger(true), true, "guard must release after rejected promise");

  mode = "ok";
  assert.equal(trigger(true), true, "guard must release after synchronous throw");
  assert.deepEqual(calls, [false, true, true, true]);
});
