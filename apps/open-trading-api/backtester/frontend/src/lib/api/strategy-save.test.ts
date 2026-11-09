import assert from "node:assert/strict";
import test from "node:test";
import { saveStrategyYaml, getStrategyYaml } from "./strategies";

test("save sends the current hash and requires the persisted source in the response", async (t) => {
  const previous = globalThis.fetch;
  t.after(() => { globalThis.fetch = previous; });
  const yaml = "strategy source";
  const hash = "a".repeat(64);
  let wrong = false;
  globalThis.fetch = (async (_url, init) => {
    if (init?.method === "PUT") {
      assert.deepEqual(JSON.parse(String(init.body)), { yaml_content: yaml, expected_sha256: hash });
    }
    return new Response(JSON.stringify({ success: true, data: { id: "saved", storage_id: "saved", yaml: wrong ? "other" : yaml, name: "Saved", source_sha256: hash, readonly: false, template: false } }), { headers: { "Content-Type": "application/json" } });
  }) as typeof fetch;
  assert.equal((await saveStrategyYaml("saved", yaml, hash)).data.source_sha256, hash);
  assert.equal((await getStrategyYaml("saved")).data.readonly, false);
  wrong = true;
  await assert.rejects(saveStrategyYaml("saved", yaml, hash), /저장한 전략을 확인하지 못했습니다/);
});
