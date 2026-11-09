import { test, expect } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";

// Same panel, isolated candidate server, all API calls terminate in fixtures.
const base = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:13021";
test.use({launchOptions:{executablePath:process.env.REIMPORT_CHROMIUM_EXECUTABLE}});
const artifacts = process.env.REIMPORT_ARTIFACT_DIR ?? path.resolve(__dirname, "../../../.sol-logs/BT-REIMPORT-US/photos");
test("market-common reimport preview and same-run stop/resume", async ({ page }, info) => {
  let active = false, stopped = false;
  const actions: { action: string; intent: Record<string, unknown> }[] = [];
  const coordinate = {venue:"us",period:"1m",code:"AAPL",start:"20261028",target:"20261030"};
  const run = () => ({run_id:"fixture-us-run",coordinate_count:1,settled_count:0,unsettled_count:0,applying:false,inspecting:false,
    stopped,stop_requested:stopped,inspection_result:stopped ? "stopped" : "complete",artifact_sha256:"a".repeat(64),
    eligible_count:1,ineligible_count:0,applied_count:0,failed_count:0,inspected_count:1,target_coordinates:[coordinate],coordinate_failures:[]});
  await page.route("**/*", async route => {
    const url = new URL(route.request().url());
    if (url.origin !== new URL(base).origin) return route.abort();
    if (!url.pathname.includes("/api/")) return route.continue();
    const p = url.pathname;
    let response: unknown;
    if (p.endsWith("/collectors/status")) response={paused:true,drained:true,maintenance:false,observed_at:"2026-11-05T00:00:00Z"};
    else if (p.endsWith("/reimport/status")) response={runs:active ? [run()] : []};
    else if (p.endsWith("/period-reset/status")) response={runs:[]};
    else if (p.endsWith("/reimport/fixture-us-run")) response=run();
    else if (p.endsWith("/challenges")) response={challenge_id:"fixture-challenge",ttl_seconds:60};
    else if (/\/reimport\/(inspect|stop)$/.test(p)) {
      const action=p.split("/").pop()!;const body=route.request().postDataJSON();
      actions.push({action,intent:body.intent});active=true;stopped=action==="stop";response={run_id:"fixture-us-run",stop_requested:stopped};
    } else if (route.request().method() !== "GET") return route.fulfill({status:503,json:{error:"unexpected fixture mutation"}});
    else if (p.includes("/search")) response={items:[],total:0};
    else response={};
    return route.fulfill({status:200,json:response});
  });
  await page.goto(`${base}/backtest/markets/candle-reimport`);
  await expect(page.getByRole("heading",{name:"이력 다시 적재",exact:true})).toBeVisible();
  await page.getByLabel("재적재 시작일").fill("2026-10-28");await page.getByLabel("재적재 마지막 기간").fill("2026-10-30");
  await page.getByLabel("재적재 종목 코드").fill("005930");await page.getByRole("button",{name:"대상 확인",exact:true}).click();
  await expect(page.getByRole("cell",{name:"005930",exact:true})).toBeVisible();
  await page.getByLabel("재적재 시장").selectOption("us");
  await expect(page.getByRole("cell",{name:"005930",exact:true})).toHaveCount(0);
  await page.getByLabel("재적재 봉 주기").selectOption("1m");
  await page.getByLabel("재적재 종목 코드").fill("aapl");await page.getByRole("button",{name:"대상 확인",exact:true}).click();
  await expect(page.getByRole("cell",{name:"AAPL",exact:true})).toBeVisible();
  fs.mkdirSync(artifacts,{recursive:true});
  await page.screenshot({path:path.join(artifacts,`${info.project.name}-us-preview.png`),fullPage:true});
  await page.getByLabel("재적재 운영자 토큰").fill("synthetic-local-token");
  for (const box of await page.getByRole("checkbox").all()) await box.check();
  await page.getByRole("button",{name:"후보 수집 시작…"}).click();
  await page.getByRole("button",{name:"확인하고 실행"}).click();
  await expect.poll(()=>actions.length).toBe(1);
  expect(actions[0]).toEqual({action:"inspect",intent:{run_id:"",artifact_sha256:"",coordinates:[coordinate]}});
  await expect(page.getByRole("button",{name:"재적재 중단",exact:true})).toBeEnabled();
  await page.getByRole("button",{name:"재적재 중단",exact:true}).click();
  await expect(page.getByText("중단 확인 · 미완료",{exact:true})).toBeVisible();
  await page.getByRole("button",{name:"같은 후보 수집 이어받기…"}).click();
  await page.getByRole("button",{name:"확인하고 실행"}).click();
  await expect.poll(()=>actions.length).toBe(3);
  expect(actions[2]).toEqual({action:"inspect",intent:{run_id:"fixture-us-run",artifact_sha256:"",coordinates:[]}});
  await page.screenshot({path:path.join(artifacts,`${info.project.name}-us-resumed.png`),fullPage:true});
});
