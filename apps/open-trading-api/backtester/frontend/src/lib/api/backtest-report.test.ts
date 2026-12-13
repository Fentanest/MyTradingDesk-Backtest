import test from "node:test";
import assert from "node:assert/strict";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { buildHeatmapRows, formatAvgHolding, formatMarketMoney } from "./backtest-report";
import { cancelBacktestJob, waitForBacktestJobResult } from "./backtest";
import { MonthlyReturnsHeatmap } from "@/components/backtest/MonthlyReturnsHeatmap";

const row = (year: number, month: number, r: number) => ({ year, month, return_pct: r, start_equity: 100, end_equity: 100 + r });

test("heatmap rows place months by index, leave missing months null and render them as em dash", () => {
  const monthly = [row(2024, 1, 1.5), row(2024, 3, -2), row(2025, 12, 0.5)];
  const yearly = [{ year: 2024, return_pct: -0.5, start_equity: 100, end_equity: 99.5 }];
  const rows = buildHeatmapRows(monthly, yearly);
  assert.deepEqual(rows.map(r => r.year), [2024, 2025]);
  assert.equal(rows[0].months[0], 1.5);
  assert.equal(rows[0].months[1], null);
  assert.equal(rows[0].months[2], -2);
  assert.equal(rows[1].yearly, null);
  const html = renderToStaticMarkup(createElement(MonthlyReturnsHeatmap, { monthly, yearly }));
  assert.match(html, /\+1\.50%/);
  assert.match(html, /-2\.00%/);
  assert.match(html, />—</);
  assert.equal(renderToStaticMarkup(createElement(MonthlyReturnsHeatmap, {})), "");
});

test("estimated capacity uses the market currency: KRW in won, USD with a dollar sign", () => {
  assert.equal(formatMarketMoney(1234567.4, "kr"), "1,234,567원");
  assert.equal(formatMarketMoney(1234567.4, "us"), "$1,234,567.40");
  assert.equal(formatMarketMoney(-5, "us"), "-$5.00");
  assert.equal(formatMarketMoney(null, "us"), "—");
});

test("average holding is a dash for null (no closed trades), never a fabricated zero", () => {
  assert.equal(formatAvgHolding(null, null), "—");
  assert.equal(formatAvgHolding(undefined, undefined), "—");
  assert.equal(formatAvgHolding(2.5, 12), "2.50일 / 12.0봉");
});

test("cancelBacktestJob posts to the cancel route and polling stops on cancelled", async t => {
  const previous = globalThis.fetch;
  const calls: Array<{ url: string; method?: string }> = [];
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    calls.push({ url, method: init?.method });
    const body = url.endsWith("/cancel")
      ? { success: true, job_id: "bt-1", status: "cancelled" }
      : { success: true, data: { job_id: "bt-1", state: "cancelled", progress: 10 } };
    return new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
  }) as typeof fetch;
  t.after(() => { globalThis.fetch = previous; });

  const cancelled = await cancelBacktestJob("bt-1");
  assert.equal(cancelled.status, "cancelled");
  assert.match(calls[0].url, /\/api\/backtest\/bt-1\/cancel$/);
  assert.equal(calls[0].method, "POST");

  const polled = await waitForBacktestJobResult("bt-1", { pollIntervalMs: 1 });
  assert.equal(polled.success, false);
  assert.equal(polled.status, "cancelled");
  assert.equal(calls.filter(c => c.url.endsWith("/status")).length, 1);
  assert.ok(!calls.some(c => c.url.endsWith("/result")));
});
