import assert from "node:assert/strict";
import test from "node:test";
import { consumeHandoff, writeHandoff, HANDOFF_KEY } from "./handoff";
test("handoff preserves unsaved bytes, consumes once, and refuses missing, stale or altered content", async () => {
  const values = new Map<string,string>();
  const storage = { getItem: (k:string) => values.get(k) ?? null, setItem: (k:string,v:string) => values.set(k,v), removeItem: (k:string) => values.delete(k) };
  await writeHandoff(storage, "yaml: unchanged\n", "example", true);
  const raw = storage.getItem(HANDOFF_KEY)!;
  assert.equal((await consumeHandoff(storage)).yaml, "yaml: unchanged\n");
  await assert.rejects(consumeHandoff(storage));
  for (const change of [{ yaml: "altered" }, { createdAt: 0 }, { version: 0 }]) {
    storage.setItem(HANDOFF_KEY, JSON.stringify({ ...JSON.parse(raw), ...change }));
    await assert.rejects(consumeHandoff(storage)); assert.equal(storage.getItem(HANDOFF_KEY), null);
  }
});
