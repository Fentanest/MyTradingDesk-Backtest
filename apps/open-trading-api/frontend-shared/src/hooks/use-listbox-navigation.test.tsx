import assert from "node:assert/strict";
import test from "node:test";
import * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  clampListboxIndex,
  getListboxOptionId,
  getNextListboxIndex,
  useListboxNavigation,
} from "./use-listbox-navigation";

test("clampListboxIndex and getNextListboxIndex handle empty lists, bounds, and wrap modes", () => {
  assert.equal(clampListboxIndex(2, 0), -1);
  assert.equal(clampListboxIndex(-1, 3), -1);
  assert.equal(clampListboxIndex(5, 3), 2);
  assert.equal(clampListboxIndex(1, 3), 1);

  assert.equal(getNextListboxIndex(-1, 0, 1), -1);
  assert.equal(getNextListboxIndex(-1, 3, 1), 0);
  assert.equal(getNextListboxIndex(-1, 3, -1), 2);
  assert.equal(getNextListboxIndex(0, 3, 1), 1);
  assert.equal(getNextListboxIndex(2, 3, 1, true), 0);
  assert.equal(getNextListboxIndex(2, 3, 1, false), 2);
  assert.equal(getNextListboxIndex(0, 3, -1, true), 2);
  assert.equal(getNextListboxIndex(0, 3, -1, false), 0);

  assert.equal(getListboxOptionId("omnibox-list", -1), undefined);
  assert.equal(getListboxOptionId(undefined, 0), undefined);
  assert.equal(getListboxOptionId("omnibox-list", 2), "omnibox-list-option-2");
});

test("useListboxNavigation renders safely on SSR with clamped index and aria-activedescendant", () => {
  function Probe({ open, itemCount, initialIndex }: { open: boolean; itemCount: number; initialIndex: number }) {
    const nav = useListboxNavigation({
      open,
      itemCount,
      listboxId: "symbol-listbox",
      initialIndex,
    });
    return React.createElement("input", {
      role: "combobox",
      "aria-activedescendant": nav.activeDescendantId,
      "data-active-index": String(nav.activeIndex),
    });
  }

  assert.equal(
    renderToStaticMarkup(React.createElement(Probe, { open: true, itemCount: 3, initialIndex: 1 })),
    '<input role="combobox" aria-activedescendant="symbol-listbox-option-1" data-active-index="1"/>',
  );
  assert.equal(
    renderToStaticMarkup(React.createElement(Probe, { open: true, itemCount: 2, initialIndex: 5 })),
    '<input role="combobox" aria-activedescendant="symbol-listbox-option-1" data-active-index="1"/>',
  );
  assert.equal(
    renderToStaticMarkup(React.createElement(Probe, { open: false, itemCount: 3, initialIndex: 1 })),
    '<input role="combobox" data-active-index="-1"/>',
  );
});
