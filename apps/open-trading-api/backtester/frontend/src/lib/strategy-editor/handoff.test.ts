import assert from "node:assert/strict";
import { createHash } from "node:crypto";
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

test("LAN HTTP without WebCrypto subtle still writes and consumes handoff", async () => {
  const descriptor = Object.getOwnPropertyDescriptor(globalThis, "crypto");
  const values = new Map<string, string>();
  const storage = { getItem: (k: string) => values.get(k) ?? null, setItem: (k: string, v: string) => values.set(k, v), removeItem: (k: string) => values.delete(k) };
  try {
    Object.defineProperty(globalThis, "crypto", {
      configurable: true,
      enumerable: descriptor?.enumerable ?? true,
      writable: true,
      value: { randomUUID: undefined, subtle: undefined, getRandomValues: undefined },
    });
    assert.equal((globalThis.crypto as unknown as Record<string, unknown>)["subtle"], undefined);
    const yaml = "strategy:\n  id: golden-cross\n  name: 골든크로스\n";
    await writeHandoff(storage, yaml, "골든크로스", false);
    const raw = JSON.parse(storage.getItem(HANDOFF_KEY)!);
    assert.equal(raw.hash, createHash("sha256").update(yaml, "utf8").digest("hex"));
    assert.equal(raw.hash.length, 64);
    const consumed = await consumeHandoff(storage);
    assert.equal(consumed.yaml, yaml);
    assert.equal(consumed.name, "골든크로스");
    assert.equal(consumed.hash, raw.hash);
    assert.equal(storage.getItem(HANDOFF_KEY), null);
  } finally {
    if (descriptor) Object.defineProperty(globalThis, "crypto", descriptor);
    else delete (globalThis as Record<string, unknown>).crypto;
  }
});
