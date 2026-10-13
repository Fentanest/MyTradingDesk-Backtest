/** U11 actual Go wire, producer-required fields and independent epoch geometry.
 * No broker or browser-clock authority. Retained history and US remain separate. */
import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { decodeTodayMinute } from "../../../../../lib/api/today-minute";
import { todayIntradayPatch, todayPlot, TodayResponseFence, resetTodayIntraday } from "./today-intraday";
import type { TodayMinuteResponse } from "../../../../../lib/api/today-minute";

const fixture=()=>JSON.parse(readFileSync(new URL("../../../../../lib/api/fixtures/n13-u11-today.json",import.meta.url),"utf8"));
test("N15 page-cap retry and missing range survive today decoding then expire",()=>{
 const wire=fixture();
 wire.provider_failure_reason="page_cap";
 wire.provider_retry_after=null;
 wire.provider_prefix_retry_after="2026-09-04T05:05:00+00:00";
 wire.provider_missing_range={start_ts:1788470000,end_ts_exclusive:1788473600};
 const held=decodeTodayMinute(wire,"005930","J");
 assert.equal(held.provider_prefix_retry_after,wire.provider_prefix_retry_after);
 assert.deepEqual(held.provider_missing_range,wire.provider_missing_range);
 wire.provider_prefix_retry_after=null;wire.provider_missing_range=null;wire.provider_failure_reason=null;
 const expired=decodeTodayMinute(wire,"005930","J");
 assert.equal(expired.provider_prefix_retry_after,null);
 assert.equal(expired.provider_missing_range,null);
});
test("N15 retained prefix stays stale beside a fresh tail",()=>{
 const raw=fixture();
 raw.candles[0].stale=true;raw.candles[0].source_acquired_at="2026-09-04T05:00:00+00:00";
 raw.candles[1].stale=false;raw.candles[1].source_acquired_at="2026-09-04T05:00:40Z";
 const patch=todayIntradayPatch(decodeTodayMinute(raw,"005930","J"));
 const points=patch.overlay.intraday!.points!;
 assert.equal(points[0].stale,true);assert.equal(points[0].sourceAcquiredAt,raw.candles[0].source_acquired_at);
 assert.equal(points[1].stale,false);assert.equal(points[1].sourceAcquiredAt,raw.candles[1].source_acquired_at);
 assert.match(patch.partialNote??"",/오래된 분봉 1개/);
});
test("N15 single-print keeps zero-length epoch without changing normal intervals",()=>{
 const intraday=todayIntradayPatch(decodeTodayMinute(fixture(),"005930","J")).overlay.intraday!;
 const points=intraday.points!;const window=intraday.today!;
 const normal=points[0];const single=points[points.length-1];
 assert.ok((normal.tsEnd??0)>(normal.plotTs??0));
 assert.equal(single.tsEnd,single.plotTs);
});
test("N13 U11 full epoch window and discontinuities",async()=>{
 const dto=decodeTodayMinute(fixture(),"005930","J");
 const patch=todayIntradayPatch(dto);const intraday=patch.overlay.intraday!;
 assert.equal(intraday.points!.length,128);assert.equal(intraday.prevClose,null);
 assert.equal(intraday.points![126].volume,91144);assert.equal(intraday.points![127].volume,1534621);
 const plot=todayPlot(intraday.points!,intraday.today,(v)=>v/10000);
 assert.equal(plot.x(0),0);assert.equal(plot.x(127),100);assert.equal(plot.paths.length,2);assert.deepEqual(plot.singles,[127]);
 const sparse={...dto,candles:[dto.candles[0],dto.candles[2]],coverage_status:"partial" as const,window_status:"partial" as const};
 const part=todayIntradayPatch(sparse).overlay.intraday!;const partialPlot=todayPlot(part.points!,part.today,(v)=>v);
 assert.equal(partialPlot.paths.length,2);assert.ok(partialPlot.x(1)<2); // future full-window whitespace
 const volumes=sparse.candles.map((c)=>({...c,v:0}));assert.equal(todayIntradayPatch({...sparse,candles:volumes}).overlay.intraday!.vwap,null);
});

test("N13 U11 rejects cross-day epochs and inconsistent complete coverage",()=>{
 for(const family of ["all","window","expected_slots","source_slots","execution_windows","candles"]){
  const p=fixture();
  if(family==="all"||family==="window"){p.window.start_ts-=86400;p.window.end_ts-=86400;}
  for(const k of ["expected_slots","source_slots"])if(family==="all"||family===k)for(const s of p[k]){s.ts-=86400;s.ts_end-=86400;s.settled_at-=86400;}
  if(family==="all"||family==="execution_windows")for(const w of p.execution_windows){w.start_ts-=86400;w.end_ts-=86400;}
  if(family==="all"||family==="candles")for(const c of p.candles)c.ts-=86400;
  assert.throws(()=>decodeTodayMinute(p,"005930","J"),family);
 }
 for(const mutate of [
  (p:TodayMinuteResponse)=>{p.coverage.observed_count=0;p.coverage.missing_slots=[{ts:p.expected_slots[0].ts,reason:"missing_required_source_slot"}];},
  (p:TodayMinuteResponse)=>{p.coverage.required_count++;},
  (p:TodayMinuteResponse)=>{p.candles.pop();},
  (p:TodayMinuteResponse)=>{p.coverage.rejected_rows=[{ts:p.expected_slots[0].ts,source:"test",reason:"source_conflict"}];},
  (p:TodayMinuteResponse)=>{p.day_final=true;p.as_of="2026-09-04T00:00:30Z";},
 ]){const p=fixture();mutate(p);assert.throws(()=>decodeTodayMinute(p,"005930","J"));}
 const p=fixture();p.as_of="2026-09-04T00:00:30Z";p.data_as_of=null;p.candles=[{...p.candles[0],finality:"forming",capture_coverage:"partial"}];p.coverage={required_count:0,observed_count:0,missing_slots:[{ts:p.candles[0].ts,reason:"forming_capture_incomplete"}],rejected_rows:[]};p.coverage_status="partial";p.window_status="partial";p.day_final=false;p.current_bar_state="present";p.current_bar_ts=p.candles[0].ts;p.expected_bucket=p.candles[0].ts;
 assert.equal(decodeTodayMinute(p,"005930","J").coverage.missing_slots.length,1,"forming missing is not required minus observed");
});

test("N13 U11 server midnight cannot move later and includes request latency",()=>{
 const f=new TodayResponseFence();assert.equal(f.accept("2026-09-04T14:59:50Z","2026-09-04",100),true);
 assert.equal(f.accept("2026-09-04T14:59:58Z","2026-09-04",9500),true);
 assert.equal(f.delay(10100),0);assert.equal(f.expire(10100),true);
 assert.equal(f.accept("2026-09-04T14:59:59Z","2026-09-04",10200),false);
 const initial=new TodayResponseFence();assert.equal(initial.accept("2026-09-04T14:59:59Z","2026-09-04",1500,100),false);
 assert.equal(initial.accept("2026-09-04T15:00:01Z","2026-09-05",1600,1501),true);
 const advanced=new TodayResponseFence();assert.equal(advanced.accept("2026-09-04T14:59:50Z","2026-09-04",100),true);assert.equal(advanced.accept("2026-09-04T15:00:01Z","2026-09-05",200),true);assert.ok(advanced.delay(10100)>86000000,"confirmed new server day replaces the prior fence");
});

test("N13 U11 stale response midnight and history isolation",()=>{
 const fence=new TodayResponseFence();
 assert.equal(fence.accept("2026-09-04T14:59:59Z","2026-09-04",100),true);
 assert.equal(fence.delay(100),1000);assert.equal(fence.accept("2026-09-04T14:59:58Z","2026-09-04",101),false);
 assert.equal(fence.accept("2026-09-04T14:59:59Z","2026-09-04",900),true);assert.equal(fence.delay(900),200);
 const oldNow=Date.now;Date.now=()=>0;
 try{assert.equal(fence.expire(1100),true);assert.equal(fence.accept("2026-09-04T14:59:59Z","2026-09-04",1200),false);assert.equal(fence.accept("2026-09-04T15:00:00Z","2026-09-05",1201),true);}finally{Date.now=oldNow;}
 const history={recordedDates:["2026-09-03"],recorded:{"2026-09-03":[{t:"09:00",value:1}]}};
 const reset=resetTodayIntraday({...history,...todayIntradayPatch(decodeTodayMinute(fixture(),"005930","J")).overlay.intraday});
 assert.deepEqual(reset.recorded,history.recorded);assert.deepEqual(reset.recordedDates,history.recordedDates);assert.deepEqual(reset.points,[]);assert.equal(reset.vwap,null);assert.equal(reset.prevClose,null);assert.equal(reset.today,null);
 assert.throws(()=>decodeTodayMinute({candles:[],period:"3m"},"005930","J"));
 assert.throws(()=>decodeTodayMinute(fixture(),"005930","NX"));assert.throws(()=>decodeTodayMinute(fixture(),"000660","J"));
 const required=["schema_version","mode","symbol","market_session","venue","period","trading_date","timezone","as_of","data_as_of","window","calendar_state","calendar_basis","calendar_proof","calendar_axes","candle_slot_contract_sha256","source_generation","expected_slots","source_slots","execution_windows","candles","coverage_status","day_final","coverage","window_status","empty_kind","empty_reason","error","current_bar_state","current_bar_ts","expected_bucket"];
 for(const key of required){const bad=fixture();delete bad[key];assert.throws(()=>decodeTodayMinute(bad,"005930","J"),key);}
 for(const key of ["ts","ts_end","settled_at","kind","provenance","provider_partial_policies"]){const bad=fixture();delete bad.expected_slots[0][key];assert.throws(()=>decodeTodayMinute(bad,"005930","J"),key);}
 for(const key of ["ts","o","h","l","c","v","finality","capture_coverage","source"]){const bad=fixture();delete bad.candles[0][key];assert.throws(()=>decodeTodayMinute(bad,"005930","J"),key);}
 const bad=fixture();bad.candles[0].capture_coverage="guessed";assert.throws(()=>decodeTodayMinute(bad,"005930","J"));
});
