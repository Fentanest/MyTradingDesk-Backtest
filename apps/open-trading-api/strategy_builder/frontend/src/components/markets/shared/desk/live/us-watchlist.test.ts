/** U7 actual adapter/HTTP and bounded list races. No broker or configured API. */
import assert from "node:assert/strict";
import test from "node:test";
import { createUsListLoader, usCurrentQuoteAxis, usQuoteSampleCurrent } from "./us-watchlist";
import type { SessionAuthority } from "@/lib/api/session-authority";
const at = Date.parse("2026-09-04T14:00:00Z");
const entries = [{ symbol: "AAPL", name: "Apple", exchange: "NAS" }, { symbol: "IBM", name: "IBM", exchange: "NYS" }];
const frame = { code: "AAPL", present: true, price: 123, change_pct: 2, tz: "America/New_York", date: "20260904", trade_time: "100000", session_code: "regular", recv_ts: at, open: 120, high: 124, low: 119, acc_volume: 10 };
function authority(instant: string | number, active: NonNullable<SessionAuthority["active_session"]>, tradingDate: string): SessionAuthority {
  const asOf = Math.floor((typeof instant === "number" ? instant : Date.parse(instant)) / 1000);
  return {
    schema_version: 1,
    market: "us",
    exchange: "NAS",
    state: "open",
    reason: "session_open",
    as_of: asOf,
    valid_until: asOf + 20,
    active_session: active,
    trading_date: tradingDate,
    session_start_ts: asOf - 60,
    calendar_state: "confirmed_open",
    basis: "confirmed",
    slot_generation: "a".repeat(64),
    calendar_generation: "b".repeat(64),
    authority_generation: "c".repeat(64),
  };
}
test("U7 loader initial error, true empty and stale empty are distinct",async()=>{
  let fail=true;const now0=Date.now;let now=at;Date.now=()=>now;
  const loader=createUsListLoader(async()=>{if(fail)throw Error("401 unauthorized");return [];});
  try {let r=await loader.load();assert.equal(r.entries,undefined);assert.equal(r.status.state,"error");fail=false;r=await loader.load();assert.equal(r.status.state,"empty");now+=300_001;fail=true;r=await loader.load();assert.deepEqual(r.entries,[]);assert.equal(r.status.state,"stale");}finally{Date.now=now0;}
});
test("U7 late success and late error cannot replace newer list; abort cannot commit",async()=>{
  for(const error of [false,true]){
    let resolve!:(x:typeof entries)=>void,reject!:(e:Error)=>void;let n=0;
    const loader=createUsListLoader(()=>++n===1?new Promise((a,b)=>{resolve=a;reject=b;}):Promise.resolve(entries));
    const old=loader.load();const rejected=assert.rejects(old);await loader.load();if(error)reject(Error("late"));else resolve([]);await rejected;assert.deepEqual(loader.peek()?.entries,entries);
  }
  let resolve!:(x:typeof entries)=>void;const loader=createUsListLoader(()=>new Promise(a=>{resolve=a;}));const c=new AbortController();const old=loader.load(c.signal);const rejected=assert.rejects(old);c.abort();resolve(entries);await rejected;assert.equal(loader.peek(),null);
});
test("U7 ET source date/time/axis must agree; receive time alone proves nothing",()=>{
  const regular = authority(at, "regular", "2026-09-04");
  assert.equal(usCurrentQuoteAxis(frame,"regular",regular),"regular");
  for(const bad of [{...frame,session_code:"after"},{...frame,date:"20260903"},{...frame,tz:undefined},{...frame,trade_time:"100001"},{...frame,date:"20260231"},{recv_ts:at,session_code:"regular"}])assert.equal(usCurrentQuoteAxis(bad,"regular",regular),null);
  assert.equal(usCurrentQuoteAxis(frame,"pre",regular),null);
  for(const [instant,date,time,code] of [["2026-09-06T21:00:00-04:00","20260906","210000","daytime"],["2026-09-07T04:30:00-04:00","20260907","043000","premarket"],["2026-09-07T10:00:00-04:00","20260907","100000","regular"],["2026-09-07T17:00:00-04:00","20260907","170000","after"]]){
    const t=Date.parse(instant);assert.equal(usCurrentQuoteAxis({...frame,date,trade_time:time,session_code:code},code,authority(t,code as NonNullable<SessionAuthority["active_session"]>,"2026-09-07")),code);
  }
  assert.equal(usQuoteSampleCurrent({axis:"regular",tradingDate:"2026-09-04"},"regular",regular),true);
  assert.equal(usQuoteSampleCurrent({axis:"regular",tradingDate:"2026-09-03"},"regular",regular),false);
});
