import { createHash } from "node:crypto";
import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";
const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const coord = { coordinate: "candle-store/krx/D/005930.csv", timeframe: "D", bytes: 200, range: { from_ts: 1727737200, to_ts: 1759273200 } };
const saved = (symbol: string, collected: boolean | null) => ({ market: "kr", symbol, coordinates: [coord, { ...coord, coordinate: `candle-store/krx/1m/${symbol}.csv`, timeframe: "1m" }], collection_target: collected, delete_allowed: true, delete_reason: null });
async function setup(page: Page) {
  await page.route("**/api/candles/provider-bad-rows/summary?**", route => route.fulfill(json({ schema_version: 2, unhandled_count: 0, approved_count: 0, resolved_count: 0 })));
  const docs = { kr: { mode: "all", symbols: [] as { code: string }[], version: 1, updated_at: "2026-10-24T00:00:00Z" }, us: { mode: "list", symbols: [{ code: "AAPL" }], version: 1, updated_at: "2026-10-24T00:00:00Z" } };
  const writes: { path: string; body: Record<string, any> }[] = [];
  const challenges: Record<string, any>[] = [];
  await page.route("**/api/system/ops/challenges", async route => {
    expect(route.request().headers().authorization).toBe("Bearer offline-operator");
    challenges.push(route.request().postDataJSON());
    await route.fulfill(json({ challenge_id: "offline-challenge", ttl_seconds: 60 }));
  });
  await page.route("**/api/collection-targets/**", async route => {
    const req = route.request(); const path = new URL(req.url()).pathname;
    const market = path.includes("/us") ? "us" : "kr";
    if (req.method() !== "GET") {
      const body = req.postDataJSON(); writes.push({ path, body });
      expect(req.headers().authorization).toBe("Bearer offline-operator");
      expect(body.challenge_id).toBe("offline-challenge");
      const kind = path.endsWith("mode") ? "collection_targets_mode" : req.method() === "DELETE" ? "collection_targets_remove" : path.endsWith("restore") ? "candle_trash_restore" : path.endsWith("trash") ? "candle_trash_delete" : "collection_targets_add";
      if (kind === "collection_targets_remove") expect(body.scope).toEqual({ symbol: `${market.toUpperCase()}:${path.split("/").pop()}` });
      else expect(body.scope).toEqual({ request_id: `targets1:${createHash("sha256").update(`${kind}|${market}|${body.mode ?? body.codes.join(",")}`).digest("hex")}` });
      expect(challenges.at(-1)?.scope).toEqual(body.scope);
      if (body.mode) docs[market].mode = body.mode;
      if (kind === "collection_targets_add") docs[market].symbols.push(...body.codes.map((code: string) => ({ code })));
      if (kind === "collection_targets_remove") docs[market].symbols = docs[market].symbols.filter(item => !path.endsWith(item.code));
      await route.fulfill(json({ status: "success", targets: docs[market] })); return;
    }
    if (path.endsWith("progress")) await route.fulfill(json({ targets: docs[market], progress: { symbols: docs[market].symbols.map(row => ({ ...row, state: "running", requests: [{ market, timeframe: "1m", state: "running", progress_percent: 20 }] })) } }));
    else if (path.endsWith("data")) await route.fulfill(json({ total: 0, items: [], data_observed_at: "2026-10-24T00:00:00Z" }));
    else if (path.endsWith("trash")) await route.fulfill(json({ total: 0, items: [] }));
    else await route.fulfill(json({ targets: docs[market], effective_symbols: docs[market].mode === "all" ? [{ code: "005930" }] : docs[market].symbols, observed_at: "2026-11-04T00:00:00Z" }));
  });
  return { docs, writes };
}
async function open(page: Page) {
  await page.goto(`${gateway}/backtest/collection-targets`);
  await expect(page.getByRole("button", { name: "새로고침", exact: true })).toBeEnabled();
  await page.getByLabel("수집 대상 운영자 토큰").fill("offline-operator");
}

test("수집 대상: 국장·미장, 검색 추가·빼기·분봉 진행·전체 전환", async ({ page }, info) => {
  const { writes } = await setup(page);
  await page.route("**/api/symbols/search?**", route => route.fulfill(json({ items: [{ code: "MSFT", name: "마이크로소프트" }] })));
  await open(page);
  await expect(page.getByText("모드: 전체", { exact: true })).toBeVisible();
  await expect(page.getByLabel("수집 대상 수")).toHaveText("수집 대상 1종목");
  await page.getByRole("tab", { name: "미국 주식", exact: true }).click();
  await expect(page.getByText("미국 주식 1분봉 진행 20%", { exact: true })).toBeVisible();
  await page.getByLabel("수집 종목 검색").fill("MSFT");
  await page.getByRole("button", { name: "검색", exact: true }).click();
  await page.getByRole("button", { name: "추가", exact: true }).click();
  await expect(page.getByRole("row").filter({ hasText: "MSFT" })).toContainText("진행");
  await page.getByRole("row").filter({ hasText: "AAPL" }).getByRole("button", { name: "제외" }).click();
  await expect(page.getByText("수집 중단 · 저장 데이터 유지", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "전체 종목", exact: true }).click();
  await expect(page.getByText("모드: 전체", { exact: true })).toBeVisible();
  expect(writes.map(row => row.body.codes ?? row.body.mode)).toEqual([["MSFT"], ["AAPL"], "all"]);
  expect(new Set(writes.map(row => row.body.idempotency_key)).size).toBe(3);
  await page.screenshot({ path: info.outputPath("targets.png"), fullPage: true });
});

test("저장 데이터: 느린 조회 1회·비활성·207 미실행 새 요청·페이지·휴지통 복원", async ({ page }, info) => {
  const { writes } = await setup(page);
  let dataReads = 0; let release!: () => void;
  const cold = new Promise<void>(resolve => { release = resolve; });
  await page.route("**/api/collection-targets/kr/data?**", async route => {
    dataReads++;
    await cold;
    const offset = new URL(route.request().url()).searchParams.get("offset");
    await route.fulfill(json({ total: 51, items: offset === "50" ? [saved("LAST", false)] : [saved("005930", true), saved("UNKNOWN", null), saved("OLD1", false), saved("OLD2", false), saved("OLD3", false)], data_observed_at: "2026-10-24T00:00:00Z" }));
  });
  const batchKeys: string[] = [];
  await page.route(/\/api\/collection-targets\/kr\/trash(?:\?.*)?$/, async route => {
    if (route.request().method() === "POST") {
      const body = route.request().postDataJSON(); batchKeys.push(body.idempotency_key);
      if (batchKeys.length === 1) await route.fulfill(json({ status: "partial", partial: true, items: [{ symbol: "OLD1" }], restored: [], failed: { symbol: "OLD2", reason: "storage_unavailable", http_status: 503, outcome: "unknown" }, pending: ["OLD3"] }, 207));
      else { expect(body.codes).toEqual(["OLD3"]); await route.fulfill(json({ status: "ok", partial: false, items: [] })); }
    } else await route.fulfill(json({ total: 2, items: [
      { id: "fresh", symbol: "OLD1", coordinates: ["candle-store/krx/1m/OLD1.csv"], status: "trashed", state: "trashed", remaining_seconds: 604799, expires_at: "2026-10-31T00:00:00Z" },
      { id: "expired", symbol: "EXPIRED", coordinates: [], status: "permanent_delete_pending", state: "deleting", remaining_seconds: 0, expires_at: "2026-10-23T00:00:00Z" },
    ] }));
  });
  await page.route("**/api/collection-targets/kr/trash/restore", async route => { expect(route.request().postDataJSON().codes).toEqual(["OLD1"]); await route.fulfill(json({ status: "ok", partial: false, restored: ["OLD1"] })); });
  await open(page);
  await page.getByRole("tab", { name: "저장 데이터", exact: true }).click();
  await expect(page.getByText("불러오는 중…", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "새로고침", exact: true })).toBeDisabled();
  await expect(page.getByRole("button", { name: "다음", exact: true })).toBeDisabled();
  expect(dataReads).toBe(1); release();
  // E12: target membership and a missing target verdict no longer lock deletion.
  await expect(page.getByLabel("005930 선택")).toBeEnabled();
  await expect(page.getByLabel("UNKNOWN 선택")).toBeEnabled();
  await page.getByLabel("005930 선택").check();
  await expect(page.getByRole("button", { name: "선택 삭제 (1)", exact: true })).toBeEnabled();
  await page.getByLabel("005930 선택").uncheck();
  await page.screenshot({ path: info.outputPath("stored-data.png"), fullPage: true });
  for (const code of ["OLD1", "OLD2", "OLD3"]) await page.getByLabel(`${code} 선택`).check();
  await page.getByRole("button", { name: "선택 삭제 (3)", exact: true }).click();
  await expect(page.getByText("완료: OLD1", { exact: true })).toBeVisible();
  await expect(page.getByText("OLD2: 결과 미확인 · 저장 자료를 확인할 수 없습니다.", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "미실행 종목만 새 요청" })).toBeEnabled();
  await page.getByRole("button", { name: "미실행 종목만 새 요청" }).click();
  await expect(page.getByText("처리 완료", { exact: true })).toBeVisible();
  expect(batchKeys[1]).not.toBe(batchKeys[0]);
  await page.getByRole("button", { name: "다음", exact: true }).click();
  await expect(page.getByLabel("LAST 선택")).toBeVisible();
  await page.getByRole("tab", { name: "삭제 이력", exact: true }).click();
  await expect(page.getByRole("cell", { name: "영구 삭제 대기 · 2026-10-23 09:00:00 KST", exact: true })).toBeVisible();
  await expect(page.getByRole("row").filter({ hasText: "EXPIRED" }).getByRole("button", { name: "복원" })).toBeDisabled();
  await page.screenshot({ path: info.outputPath("trash.png"), fullPage: true });
  await page.getByRole("row").filter({ hasText: "OLD1" }).getByRole("button", { name: "복원" }).click();
  await expect(page.getByText("처리 완료", { exact: true })).toBeVisible();
  expect(writes).toHaveLength(0); // all mutations in this test are owned by explicit batch routes
});

test("백테스트 증권사 필수 선택·기존 등재 폼 제거", async ({ page }, info) => {
  await page.goto(`${gateway}/backtest/backtest`);
  const broker = page.locator("select[required]");
  await expect(broker).toHaveValue("");
  await broker.selectOption("kis_bankis");
  await expect(broker).toHaveValue("kis_bankis");
  await expect(page.getByTestId("backtest-run-button")).toBeDisabled();
  await page.route("**/api/candles/ingestion/**", route => route.fulfill(json({ code: "offline_unavailable", message: "관측 미확인" }, 503)));
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.getByRole("heading", { name: "수집 현황" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "시계열 등재", exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "등재", exact: true })).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("candle-observation.png"), fullPage: true });
});
