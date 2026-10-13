/** U9 synthetic data in existing Go index adapter DTOs. Sep3 is stored history,
 * Sep7 is browser wall time; no today-prefix authority field is invented.
 * Shape owners: handlers/market_index_time.go, market_index_daily.go and
 * overseas_index_time.go. Broker-shaped requests terminate here, never forward. */
import type { Page } from "@playwright/test";
export type Scenario = "normal" | "one" | "empty" | "conflict" | "invalid";
export const KR_START = Date.parse("2026-09-03T06:29:00Z") / 1000;
export const US_START = Date.parse("2026-09-03T13:30:00Z") / 1000;
export const DAILY = Date.parse("2026-09-03T00:00:00Z") / 1000;
export function krRow(code: string, clock = "153000", date = "20260903") {
  const price = code === "1001" ? 850 : code === "2001" ? 340 : 3200;
  return {stck_bsop_date:date,bsop_hour:clock,bstp_nmix_prpr:String(price),bstp_nmix_oprc:String(price-1),bstp_nmix_hgpr:String(price+2),bstp_nmix_lwpr:String(price-2),cntg_vol:"0",acml_vol:"200"};
}
export async function installIndicesFixture(page: Page, options: {scenario?:Scenario; delayDaily?:()=>Promise<void>; dailyError?:boolean} = {}) {
  const requests: string[] = [];
  await page.route("**/api/**", async route => {
    const u = new URL(route.request().url());
    const pathname = u.pathname.replace(/^\/(trading|watch-live|backtest)(?=\/api\/)/, "");
    if (u.origin !== new URL(process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080").origin || route.request().method() !== "GET") return route.fallback();
    const code = u.searchParams.get("FID_INPUT_ISCD") ?? "0001";
    let body: unknown;
    if (pathname === "/api/domestic-stock/quote/inquire-index-timeprice") {
      const row = krRow(code); const scenario = options.scenario ?? "normal";
      const rows = scenario === "empty" ? [] : scenario === "one" ? [row] : scenario === "conflict" ? [row,{...row,cntg_vol:"1"}] : scenario === "invalid" ? [{...row,stck_bsop_date:"20260230"}] : [row,krRow(code,"152900"),{...row}];
      body = {status:"success",data:{source:"candle-store",freshness:"fresh",chart_freshness:"fresh",chart_data_as_of:"20260903",chart_expected_data_as_of:"20260904",live_quote:{bstp_nmix_prpr:"3333",bstp_nmix_prdy_vrss:"3",bstp_nmix_prdy_ctrt:"0.09"},output2:rows}};
    } else if (pathname === "/api/domestic-stock/quote/inquire-daily-indexchartprice") {
      const period = u.searchParams.get("FID_PERIOD_DIV_CODE");
      if (period === "D" && options.delayDaily) await options.delayDaily();
      if (period === "D" && options.dailyError) body = {status:"error",message:"synthetic late D failure"};
      else body = {status:"success",data:{source:"candle-store",freshness:"fresh",output2:[krRow(code,"153000",period === "M" ? "20260803" : "20260903"),krRow(code,"153000",period === "M" ? "20260701" : "20260902")]}};
    } else if (pathname === "/api/domestic-stock/quote/inquire-index-category-price") {
      body={status:"success",data:{source:"ls-t8424-catalog",detail_price_status:"unimplemented",output2:[]}};
    } else if (pathname.startsWith("/api/overseas-stock/quote/index-series/")) {
      const intraday = u.searchParams.get("timeframe") === "15m";
      const start = intraday ? US_START : DAILY;
      const candle = (ts:number|string) => ({ts,open:5500,high:5503,low:5499,close:5502,volume:0});
      body={source:"candle-store",stale:false,unavailable:false,candles:intraday ? [candle(String(start+900)),candle(start),candle(start)] : [candle(start),candle(start-86400)]};
    } else return route.fallback();
    requests.push(`${pathname}${u.search}`);
    await route.fulfill({status:200,contentType:"application/json",body:JSON.stringify(body)});
  });
  return requests;
}
