import path from "node:path";
import { expect, test } from "@playwright/test";

const frontend = path.resolve(__dirname, "../../../apps/open-trading-api/strategy_builder/frontend");
const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:13143";

test("DL-R3-1: a response expiring between receipt and commit revokes completion while polling is pending", async ({ page }) => {
  const { build } = require(path.join(frontend, "node_modules/esbuild/lib/main.js"));
  const entry = `
    import React from "react";
    import { createRoot } from "react-dom/client";
    import { flushSync } from "react-dom";
    import { IngestionObservationCards } from "./src/components/markets/IngestionObservationCards";
    const root = createRoot(document.getElementById("root"));
    window.renderObservation = (observations, freshness) => flushSync(() =>
      root.render(React.createElement(IngestionObservationCards, { observations, freshness })));
  `;
  const bundle = await build({ stdin: { contents: entry, resolveDir: frontend, sourcefile: "dl13-expiry.tsx", loader: "tsx" }, bundle: true, write: false, platform: "browser", format: "iife", define: { "process.env.NODE_ENV": '"production"' }, banner: { js: "var process = { env: { NODE_ENV: 'production' } };" }, alias: { "@": path.join(frontend, "src") } });
  await page.route("**/dl13-expiry", route => route.fulfill({ status: 200, contentType: "text/html", body: '<div id="root"></div><script src="/dl13-expiry.js"></script>' }));
  await page.route("**/dl13-expiry.js", route => route.fulfill({ status: 200, contentType: "text/javascript", body: bundle.outputFiles[0].text }));
  page.on("pageerror", error => console.error("expiry harness:", error.message));
  await page.goto(`${gateway}/dl13-expiry`);
  await page.waitForFunction(() => typeof (window as typeof window & { renderObservation?: unknown }).renderObservation === "function");
  await page.evaluate(() => {
    let now = 0;
    Object.defineProperty(performance, "now", { configurable: true, value: () => now });
    const w = window as typeof window & { renderObservation: (view: unknown, freshness: unknown) => void };
    w.renderObservation(null, { receivedAtMs: null, readFailed: false });
    const block = {
      status: "ok", value: { availability: "available", coverage_state: "reported_complete",
        coverage_complete: true, reported_coverage_complete: true, blocker_count: 0,
        projection_stale: false, projection_age_ms: 14995, processing_rate_percent: 100,
        coverage_rate_percent: 100, target: null, source_updated_at: null, reason: null },
    };
    now = 1000; // response receipt; no subsequent poll is delivered
    now = 1010; // React render/commit crosses the 15s age boundary
    w.renderObservation({ ectl: { status: "unavailable" }, kr_incremental: block, us_incremental: { status: "unavailable" } }, { receivedAtMs: 1000, readFailed: false });
  });
  await expect(page.getByText("관측 갱신 지연")).toBeVisible();
  await expect(page.locator('[data-coverage-complete="true"]')).toHaveCount(0);
  await page.waitForTimeout(50);
  await expect(page.locator('[data-coverage-complete="true"]')).toHaveCount(0);
});
