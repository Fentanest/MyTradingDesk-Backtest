/** N15-R1 retained candle-store supply boundary; synthetic DTOs only. */
import { expect, test, type Page } from "@playwright/test";
const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:13141";
const json = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
async function isolate(page: Page) {
  await page.route("**/api/**", route => route.fulfill(json({ status: "success", data: {} })));
}

test("N15-R1 보존 관측 좌표의 supply_unavailable을 공급 부재로 표시한다", async ({ page }, info) => {
  await isolate(page);
  await page.route("**/api/candles/ingestion/coordinates?*", route => route.fulfill(json({
    schema_version: 1, population: "retained_coordinate_states", owner: "us_incremental",
    snapshot_id: "n15-r1-synthetic", observed_at: "2026-09-04T00:00:00Z", total: 1,
    returned_count: 1, next_cursor: null, rows: [{ row_id: "synthetic-us", owner: "us_incremental",
      snapshot_campaign_id: "current", origin_campaign_id: "origin", asset: "equity", market: "us",
      venue: "after", symbol: "AAPL", timeframe: "1m", bucket_id: "2026-08-06",
      execution_state: "settled", coverage_state: "supply_unavailable", was_isolated: true,
      resolved_at: null, next_retry_at: null, attempts: { ls: 1, kis: 0 },
      attempts_scope: "current_persisted_retry_cycle", source: "ls", source_reason: null,
      proof_ids: [], proof_validation: "not_performed", tx_id: null,
      tx_id_reason: "not_recorded_in_checkpoint", last_error_class: "supply_unavailable",
      last_error_summary: "Synthetic retained coordinate" }],
  })));
  await page.goto(`${gateway}/trading/markets/candle-store`, { waitUntil: "domcontentloaded" });
  await page.getByLabel("관측 원천").selectOption("us_incremental");
  const table = page.locator("section").filter({ has: page.getByRole("heading", { name: "보존 예외 목록" }) });
  const supplyRow = table.getByRole("row", { name: /AAPL/ });
  await expect(supplyRow).toContainText("공급 부재");
  await expect(supplyRow).toBeVisible();
  await supplyRow.scrollIntoViewIfNeeded();
  await page.screenshot({ path: info.outputPath("n15-r1-observation-supply-unavailable.png"), fullPage: true });
});
