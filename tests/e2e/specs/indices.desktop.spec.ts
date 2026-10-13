/** U9 actual candidate UI: numeric epochs, separate stored dates, rejection and
 * selection generations. Existing n13 offline transport/source proof owns builds.
 * Native US Y is unavailable; RS close-only fallback is covered by its real
 * consumer tests and the desk test below, never a synthetic native OHLCV year. */
import { mkdirSync } from "node:fs";
import path from "node:path";
import { expect, test } from "../support/n13-offline";
import { installIndicesFixture, KR_START, US_START, DAILY } from "../support/n13-u9-fixture";
const gateway=process.env.WEB_GATEWAY_URL??"http://127.0.0.1:18080";
const artifacts=process.env.N13_ARTIFACT_DIR??"/tmp/n13-step1-artifacts";
for (const flavor of ["trading"]) for (const theme of ["light","dark"]) {
 test(`U9 ${flavor} ${theme} actual stored timeline and axes`,async({page},info)=>{
  const errors:string[]=[];page.on("pageerror",e=>errors.push(e.message));
  await page.clock.setFixedTime(new Date("2026-09-07T03:00:00Z"));
  await page.addInitScript(theme=>localStorage.setItem("ds-theme",theme),theme);
  const requests=await installIndicesFixture(page);
  await page.goto(`${gateway}/${flavor}/markets/indices`,{waitUntil:"networkidle"});
  await expect(page.locator("html")).toHaveAttribute("data-theme",theme);
  const state=page.getByTestId("indices-data-state"),chart=page.locator(".ds-indices-chart");
  await expect(state).toContainText("당일 데이터 없음");
  await expect(chart.locator("[data-series-key]")).toHaveCount(0);
  await page.getByRole("button",{name:"마지막 저장일 보기",exact:true}).click();
  await expect(state).toContainText("마지막 저장일 2026-09-03");
  const kospi=chart.locator('[data-series-key="major:kospi"]'),kosdaq=chart.locator('[data-series-key="major:kosdaq"]');
  await expect(kospi).toHaveAttribute("data-series-point-count","2");
  await expect(kospi).toHaveAttribute("data-series-first-time",String(KR_START));
  await expect(kospi).toHaveAttribute("data-series-last-time",String(KR_START+60));
  await expect(kospi).toHaveAttribute("data-price-scale","right");await expect(kosdaq).toHaveAttribute("data-price-scale","left");
  await page.getByRole("button",{name:"S&P 500 비교선 추가",exact:true}).click();
  const spx=chart.locator('[data-series-key="major:spx"]');
  await expect(spx).toHaveAttribute("data-price-scale","overlay:major:spx");
  await expect(spx).toHaveAttribute("data-series-first-time",String(US_START));
  await page.getByRole("button",{name:/^KOSDAQ 코스닥 종합/}).click();
  await expect(kosdaq).toHaveAttribute("data-price-scale","right");await expect(kospi).toHaveAttribute("data-price-scale","left");
  expect(await chart.getAttribute("data-right-axis-color")).toBe(await kosdaq.getAttribute("data-series-color"));
  await page.getByRole("button",{name:"월",exact:true}).click();
  await expect(kosdaq).toHaveAttribute("data-series-last-time",String(Date.parse("2026-08-03T00:00:00Z")/1000));
  await expect(state).toContainText("UTC 날짜");
  const capture=path.join(artifacts,"u9-captures");mkdirSync(capture,{recursive:true});
  await page.screenshot({path:path.join(capture,`${info.project.name}-${flavor}-${theme}-stored.png`),fullPage:true});
  await page.getByRole("button",{name:/^S&P 500 미국 대형주/}).click();
  await page.getByRole("button",{name:"년",exact:true}).click();
  await expect(state).toContainText("해외 지수 원본 연봉 미지원");
  await expect(spx).toHaveCount(0);
  await page.getByRole("button",{name:"당일",exact:true}).click();
  await page.getByRole("button",{name:"당일 보기",exact:true}).click();
  await expect(state).toContainText("당일 데이터 없음");
  await expect(chart.locator("[data-series-key]")).toHaveCount(0);
  expect(requests.filter(r=>r.includes("index-series/SPX")&&r.includes("timeframe=1mo")).length).toBe(1);
  expect(errors).toEqual([]);
 });
}
for(const scenario of ["one","empty","conflict","invalid"] as const) {
 test(`U9 actual ${scenario} retains quote and original timestamp`,async({page})=>{
  const errors:string[]=[];page.on("pageerror",e=>errors.push(e.message));
  await installIndicesFixture(page,{scenario});
  await page.goto(`${gateway}/trading/markets/indices`,{waitUntil:"networkidle"});
  await page.getByRole("button",{name:"마지막 저장일 보기",exact:true}).click();
  const row=page.locator('.ds-indices-chart [data-series-key="major:kospi"]');
  if(scenario==="one"){
   await expect(row).toHaveAttribute("data-series-point-count","1");await expect(row).toHaveAttribute("data-series-first-time",String(KR_START+60));
  }else{
   await expect(row).toHaveCount(0);await expect(page.getByTestId("indices-data-state")).toContainText("저장 데이터 없음");
   if(scenario!=="empty") await expect(page.getByTestId("indices-data-state")).toContainText("지수 데이터 오류");
  }
  await expect(page.getByRole("button",{name:/^KOSPI 코스피 종합/})).toContainText("3,333.00");
  expect(errors).toEqual([]);
 });
}
for(const dailyError of [false,true]) test(`U9 late D ${dailyError?"error":"success"} cannot overwrite M`,async({page})=>{
 let release!:()=>void;const pending=new Promise<void>(resolve=>release=resolve);
 const requests=await installIndicesFixture(page,{delayDaily:()=>pending,dailyError});
 await page.goto(`${gateway}/trading/markets/indices`,{waitUntil:"networkidle"});
 const started=page.waitForRequest(r=>r.url().includes("FID_PERIOD_DIV_CODE=D"));
 await page.getByRole("button",{name:"일",exact:true}).click();
 await started;
 // Observe the original pending request before switching generation.
 await page.getByRole("button",{name:"월",exact:true}).click();
 const row=page.locator('.ds-indices-chart [data-series-key="major:kospi"]');
 await expect(row).toHaveAttribute("data-series-last-time",String(Date.parse("2026-08-03T00:00:00Z")/1000));
 release();await expect.poll(()=>requests.some(r=>r.includes("FID_PERIOD_DIV_CODE=D"))).toBeTruthy();
 await page.waitForTimeout(100);
 await expect(row).toHaveAttribute("data-series-last-time",String(Date.parse("2026-08-03T00:00:00Z")/1000));
 await expect(page.getByTestId("indices-data-state")).not.toContainText("실패");
});
test("U9 third flavor retains existing backtester route",async({page})=>{
 const response=await page.goto(`${gateway}/backtest/backtest`,{waitUntil:"networkidle"});
 expect(response?.status()).toBe(200);
 await expect(page.locator("body")).toContainText("백테스트");
 await installIndicesFixture(page);
 const link=page.locator('[data-nav-id="market-indices"]');
 await expect(link).toHaveAttribute("href","/trading/markets/indices");
 await link.click();
 await expect(page).toHaveURL(`${gateway}/trading/markets/indices`);
 await expect(page.getByTestId("indices-data-state")).toContainText("당일 데이터 없음");
});

test("U9 visual absence one and error captures",async({page},info)=>{
 test.setTimeout(120_000);
 const capture=path.join(artifacts,"u9-captures");mkdirSync(capture,{recursive:true});
 for(const theme of ["light","dark"]) for(const scenario of ["normal","one","empty","conflict","invalid"] as const){
  await page.unroute("**/api/**");
  await page.addInitScript(theme=>localStorage.setItem("ds-theme",theme),theme);
  await installIndicesFixture(page,{scenario});
  await page.goto(`${gateway}/trading/markets/indices`,{waitUntil:"networkidle"});
  const state=page.getByTestId("indices-data-state");
  if(scenario!=="normal") await page.getByRole("button",{name:"마지막 저장일 보기",exact:true}).click();
  const chart=page.locator(".ds-indices-chart");
  if(scenario==="normal") await expect(state).toContainText("당일 데이터 없음");
  if(scenario==="one") await expect(chart.locator('[data-series-key="major:kospi"]')).toHaveAttribute("data-series-point-count","1");
  if(scenario==="empty") await expect(state).toContainText("저장 데이터 없음");
  if(scenario==="conflict"||scenario==="invalid") await expect(state).toContainText("지수 데이터 오류");
  await state.scrollIntoViewIfNeeded();
  await page.screenshot({path:path.join(capture,`${info.project.name}-${theme}-${scenario}.png`),fullPage:true});
 }
});
