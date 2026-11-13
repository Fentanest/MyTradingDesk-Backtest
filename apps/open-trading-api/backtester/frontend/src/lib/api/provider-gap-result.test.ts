import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { providerGapMessages, type ProviderGaps } from "../../types/backtest";

test("shared gap result survives JSON history and old results stay unmeasured", () => {
  const fixture = JSON.parse(readFileSync(new URL("../../../../../../../tests/fixtures/provider-gaps.json", import.meta.url), "utf8"));
  const summary = { schema_version: 1, determinate: true, ...fixture.expected_a } as ProviderGaps;
  const saved = JSON.parse(JSON.stringify(summary));
  summary.unhandled_count = 0;
  assert.deepEqual(providerGapMessages(saved), ["증권사 데이터 오류 미처리 빈칸 9개", "제외 확정 빈칸 1개", "워밍업 증권사 데이터 오류 빈칸 0개"]);
  assert.deepEqual(providerGapMessages(), ["증권사 데이터 오류 빈칸: 과거 미측정"]);
});


test("indeterminate corrupt-metadata result stays unmeasured after JSON history", () => {
  const summary = { schema_version: 1, determinate: false, unhandled_count: 0,
    approved_excluded_count: 0, warmup_count: 0, items: [] } as unknown as ProviderGaps;
  const saved = JSON.parse(JSON.stringify(summary));
  assert.equal(saved.determinate, false);
  assert.deepEqual(providerGapMessages(saved), ["증권사 데이터 오류 빈칸: 과거 미측정"]);
  assert.ok(!providerGapMessages(saved).some(message => message.includes("0개")));
});
