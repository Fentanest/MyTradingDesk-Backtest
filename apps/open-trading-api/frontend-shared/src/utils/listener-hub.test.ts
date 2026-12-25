import assert from "node:assert/strict";
import test from "node:test";

import { createListenerHub } from "./listener-hub";

test("createListenerHub notifies subscribers and tracks size", () => {
  const hub = createListenerHub();
  assert.equal(hub.size(), 0);

  let calls = 0;
  const unsubscribeA = hub.subscribe(() => {
    calls += 1;
  });
  const unsubscribeB = hub.subscribe(() => {
    calls += 10;
  });
  assert.equal(hub.size(), 2);

  hub.notify();
  assert.equal(calls, 11);

  unsubscribeA();
  assert.equal(hub.size(), 1);
  hub.notify();
  assert.equal(calls, 21);

  unsubscribeA();
  assert.equal(hub.size(), 1, "unsubscribe is idempotent");

  unsubscribeB();
  assert.equal(hub.size(), 0);
  hub.notify();
  assert.equal(calls, 21);
});

test("createListenerHub clear drops every subscriber", () => {
  const hub = createListenerHub();
  let calls = 0;
  hub.subscribe(() => {
    calls += 1;
  });
  hub.subscribe(() => {
    calls += 1;
  });
  hub.clear();
  assert.equal(hub.size(), 0);
  hub.notify();
  assert.equal(calls, 0);
});
