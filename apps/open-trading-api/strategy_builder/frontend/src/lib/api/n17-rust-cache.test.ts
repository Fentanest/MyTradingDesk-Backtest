import assert from 'node:assert/strict';
import test from 'node:test';
import {readFileSync} from 'node:fs';
import {decodeIntradayHTTP} from './intraday-http';
import {decodeTodayMinute} from './today-minute';
import {todayIntradayPatch} from '../../components/markets/shared/desk/live/today-intraday';
const original=()=>JSON.parse(readFileSync(new URL('./fixtures/n13-u11-today.json',import.meta.url),'utf8'));
test('N17 Rust expired today retains validated historical rows',async()=>{const p=original();delete p.intraday_evidence;p.intraday_evidence_result={error:'cache_authority_expired',evidence:null};Object.assign(p,{current_bar_state:'missing_retryable',current_bar_ts:null,expected_bucket:null,day_final:false,coverage_status:'partial',window_status:'partial'});const dto=decodeTodayMinute(await decodeIntradayHTTP(new TextEncoder().encode(JSON.stringify(p))),'005930','J');assert.equal(todayIntradayPatch(dto).overlay.intraday?.points?.length,128);assert.deepEqual(dto.candles,p.candles)});

test('N17 expiry cannot bypass day, coverage, row or positive-current validation',async()=>{
 for(const kind of ['wrong_date','count','ohlcv','current','final','complete','unrelated','old_server']){
  const p=original();delete p.intraday_evidence;p.intraday_evidence_result={error:'cache_authority_expired',evidence:null};Object.assign(p,{current_bar_state:'missing_retryable',current_bar_ts:null,expected_bucket:null,day_final:false,coverage_status:'partial',window_status:'partial'});
  if(kind==='wrong_date')p.trading_date='2026-09-03';if(kind==='count')p.coverage.observed_count=0;if(kind==='ohlcv')p.candles[0].h=0;if(kind==='current')p.current_bar_state='present';if(kind==='final')p.day_final=true;if(kind==='complete')p.coverage_status='complete';if(kind==='unrelated')p.intraday_evidence_result.error='generation_changed';if(kind==='old_server')delete p.intraday_evidence_result;
  const wire=await decodeIntradayHTTP(new TextEncoder().encode(JSON.stringify(p)));assert.throws(()=>decodeTodayMinute(wire,'005930','J'),kind);
 }
});

test('N17 actual Rust-to-Go HTTP golden reaches frontend today adapter',async()=>{
 const {getTodayMinuteCandles}=await import('./market');const previous=globalThis.fetch;let calls=0;
 const raw=readFileSync(new URL('./fixtures/n17-rust-today-expired.json',import.meta.url),'utf8');
 globalThis.fetch=(async(input:RequestInfo|URL)=>{calls++;assert.match(String(input),/minute-candles\/005930\?/);return new Response(raw,{status:200,headers:{'content-type':'application/json'}})}) as typeof fetch;
 try{const dto=await getTodayMinuteCandles('005930','J');assert.equal(dto.current_bar_ts,null);assert.equal(dto.day_final,false);const patch=todayIntradayPatch(dto);assert.equal(patch.overlay.intraday?.points?.length,1);assert.equal(patch.overlay.intraday?.points?.[0].value,102);assert.equal(patch.overlay.intraday?.today?.coverage,'partial');assert.equal(calls,1);}finally{globalThis.fetch=previous;}
});
