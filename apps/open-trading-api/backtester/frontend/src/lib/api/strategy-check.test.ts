import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";
import { createStrategyValidationSession } from "./files";
import type { StrategyCheckResult } from "../../types/file";

const hash = (text: string) => createHash("sha256").update(text).digest("hex");
test("changed input discards a late successful check", async () => {
  let finish!: (result: StrategyCheckResult) => void;
  let started!: () => void;
  const ready = new Promise<void>(resolve => { started = resolve; });
  const session = createStrategyValidationSession(async () => {
    started();
    return new Promise<StrategyCheckResult>(resolve => { finish = resolve; });
  });
  const pending = session.check("old", "execution", "rust", { params: { p: 240 } });
  await ready;
  session.invalidate();
  finish({ source_hash: hash("old"), context_hash: hash(JSON.stringify({ params: { p: 240 } })),
    document: { valid: true }, execution: { target: "rust", status: "supported" } });
  assert.equal(await pending, null);
});
test("check service failure is unavailable with no valid document claim", async () => {
  const session = createStrategyValidationSession(async () => { throw new Error("offline"); });
  const result = await session.check("yaml", "document", "rust");
  assert.equal(result?.document, null);
  assert.equal(result?.execution?.status, "unavailable");
});
