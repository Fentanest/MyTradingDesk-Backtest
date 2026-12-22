import assert from "node:assert/strict";
import { createHash, randomFillSync } from "node:crypto";
import fs from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { safeRandomUUID, sha256Bytes, sha256Hex, sha256PureBytes } from "./safe-crypto";
import { apiMutate } from "./api/client";

const read = (rel: string) => fs.readFileSync(fileURLToPath(new URL(rel, import.meta.url)), "utf8");

function nodeSha256(bytes: Uint8Array): Uint8Array {
  return new Uint8Array(createHash("sha256").update(bytes).digest());
}

test("pure SHA-256 matches node:crypto across padding boundaries and UTF-8 Korean text", async () => {
  const lengths = [0, 1, 55, 56, 63, 64, 65, 127, 128, 129];
  for (const length of lengths) {
    const input = new Uint8Array(length);
    for (let index = 0; index < length; index += 1) input[index] = (index * 37 + 11) & 0xff;
    const expected = nodeSha256(input);
    assert.deepEqual(sha256PureBytes(input), expected, `pure digest mismatch at ${length} bytes`);
    assert.deepEqual(await sha256Bytes(input), expected, `async bytes digest mismatch at ${length} bytes`);
    assert.equal(await sha256Hex(input), Buffer.from(expected).toString("hex"), `hex mismatch at ${length} bytes`);
  }
  const korean = "한글 전략 이름과 조건 · SHA-256 검증 ✅ 저녁 해질녘 🌙";
  const encoded = new TextEncoder().encode(korean);
  const expected = nodeSha256(encoded);
  assert.deepEqual(sha256PureBytes(encoded), expected);
  assert.deepEqual(await sha256Bytes(korean), expected);
  assert.equal(await sha256Hex(korean), Buffer.from(expected).toString("hex"));
  assert.equal(await sha256Hex(""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
});

test("LAN HTTP simulation without crypto.randomUUID/subtle still produces RFC 4122 v4 UUIDs and SHA-256", async () => {
  const descriptor = Object.getOwnPropertyDescriptor(globalThis, "crypto");
  const fakeCrypto = {
    randomUUID: undefined,
    subtle: undefined,
    getRandomValues<T extends ArrayBufferView | null>(array: T): T {
      if (array instanceof Uint8Array) {
        const bytes = new Uint8Array(array.byteLength);
        randomFillSync(bytes);
        array.set(bytes);
      }
      return array;
    },
  };
  try {
    Object.defineProperty(globalThis, "crypto", {
      configurable: true,
      enumerable: descriptor?.enumerable ?? true,
      writable: true,
      value: fakeCrypto,
    });
    assert.equal(globalThis.crypto.randomUUID, undefined);
    assert.equal(globalThis.crypto.subtle, undefined);

    const seen = new Set<string>();
    for (let index = 0; index < 200; index += 1) {
      const uuid = safeRandomUUID();
      assert.match(uuid, /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
      seen.add(uuid);
    }
    assert.equal(seen.size, 200);

    const text = "LAN HTTP 비보안 컨텍스트 한글 해시";
    const expectedHex = createHash("sha256").update(text, "utf8").digest("hex");
    assert.equal(await sha256Hex(text), expectedHex);
    assert.deepEqual(await sha256Bytes(text), new Uint8Array(createHash("sha256").update(text, "utf8").digest()));
  } finally {
    if (descriptor) Object.defineProperty(globalThis, "crypto", descriptor);
    else delete (globalThis as Record<string, unknown>).crypto;
  }
});

test("market mutation locks are released in finally and request/key generation stays inside try", () => {
  const targets = read("../components/markets/useCollectionTargets.ts");
  assert.ok(!targets.includes("crypto.randomUUID"));
  assert.ok(!targets.includes("crypto.subtle"));
  assert.match(targets, /import \{ safeRandomUUID \} from "@\/lib\/safe-crypto";/);
  assert.ok((targets.match(/safeRandomUUID\(/g) ?? []).length >= 2);
  const mutate = targets.slice(targets.indexOf("async function mutate"), targets.indexOf("function changeMode"));
  const declarationIndex = mutate.indexOf("let request: UncertainRequest | null = retry ?? null;");
  const tryIndex = mutate.indexOf("try {", declarationIndex);
  const assignmentIndex = mutate.indexOf("request = retry ?? { action, key: `targets-${safeRandomUUID()}` };", tryIndex);
  const catchIndex = mutate.indexOf("} catch (cause) {", assignmentIndex);
  assert.ok(declarationIndex >= 0 && tryIndex > declarationIndex && assignmentIndex > tryIndex && catchIndex > assignmentIndex);
  assert.ok(!mutate.slice(0, tryIndex).includes("safeRandomUUID("));
  const catchBlock = mutate.slice(catchIndex, mutate.indexOf("} finally {", catchIndex));
  assert.match(catchBlock, /if \(request && \(!\(cause instanceof ApiError\) \|\| cause\.statusCode >= 500\)\) setUncertain\(request\);/);
  const finallyBlock = mutate.slice(mutate.indexOf("} finally {", catchIndex));
  assert.match(finallyBlock, /mutationLock\.current = false;/);
  assert.match(finallyBlock, /setBusy\(false\)/);

  const panel = read("../components/markets/ProviderBadRowsPanel.tsx");
  assert.ok(!panel.includes("crypto.randomUUID"));
  assert.ok(!panel.includes("crypto.subtle"));
  assert.match(panel, /import \{ safeRandomUUID \} from "@\/lib\/safe-crypto";/);
  const run = panel.slice(panel.indexOf("async function run(action: BadRowAction)"), panel.indexOf("async function applyDraft"));
  const lockIndex = run.indexOf("lock.current = true; setBusy(true);");
  const tryIndexRun = run.indexOf("try {", lockIndex);
  const sigIndex = run.indexOf("const sig = `${action}|", tryIndexRun);
  const keyIndex = run.indexOf("const key = pending.current?.sig === sig ? pending.current.key : `badrow-${safeRandomUUID()}`;", tryIndexRun);
  const pendingIndex = run.indexOf("pending.current = { key, sig };", tryIndexRun);
  const catchIndexRun = run.indexOf("} catch (c)", pendingIndex);
  assert.ok(lockIndex >= 0 && tryIndexRun > lockIndex && sigIndex > tryIndexRun && keyIndex > sigIndex && pendingIndex > keyIndex && catchIndexRun > pendingIndex);
  assert.ok(!run.slice(0, tryIndexRun).includes("safeRandomUUID("));
  const finallyRun = run.slice(run.indexOf("} finally {", catchIndexRun));
  assert.match(finallyRun, /lock\.current = false; setBusy\(false\);/);
});

test("CandleIngestionPanel replaces direct crypto calls and retries a transient 503 once", () => {
  const panel = read("../components/markets/CandleIngestionPanel.tsx");
  assert.ok(!panel.includes("crypto.randomUUID"));
  assert.ok(!panel.includes("crypto.subtle"));
  assert.match(panel, /import \{ safeRandomUUID \} from "@\/lib\/safe-crypto";/);
  assert.match(panel, /coordinate-retry-\$\{safeRandomUUID\(\)\}/);
  assert.match(panel, /symbols-\$\{market\}-\$\{safeRandomUUID\(\)\}/);
  assert.match(panel, /async function retryOnceOn503/);
  assert.ok((panel.match(/retryOnceOn503\(/g) ?? []).length >= 2);
});

test("apiMutate aborts stalled write requests after timeoutMs with recovery error", async () => {
  const originalFetch = globalThis.fetch;
  try {
    globalThis.fetch = ((_input: unknown, init?: RequestInit) =>
      new Promise((_resolve, reject) => {
        const signal = init?.signal;
        if (signal?.aborted) {
          reject(new DOMException("Aborted", "AbortError"));
          return;
        }
        signal?.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError")), { once: true });
      })) as typeof fetch;

    await assert.rejects(
      () => apiMutate("/api/test-timeout", "POST", { ok: true }, { timeoutMs: 25 }),
      /서버 응답이 지연되고 있습니다\. 잠시 후 다시 확인해 주세요\./,
    );
  } finally {
    globalThis.fetch = originalFetch;
  }
});
