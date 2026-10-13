/** Actual HTTP bytes enter the N16-only parser; no network or app environment. */
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {decodeIntradayHTTP,extractIntraday} from './intraday-http';
import {bindingEncoding,bindingHash,sourceBinding,rowsBinding,responseBinding} from './intraday-generation';
const root=new URL('../../../../../contracts/fixtures/intraday-evidence-v1/',import.meta.url);
const fixture=(id:string)=>JSON.parse(readFileSync(new URL(`production/${id}.json`,root),'utf8'));
const wire=readFileSync(new URL('unknown-valid.json',root),'utf8').trim();
const bytes=(s:string)=>new TextEncoder().encode(s);
const body=(raw:string)=>`{"candles":[{"ts":1}],"intraday_evidence":${raw}}`;
test('N160a binding reference encodings',async t=>{for(const id of ['B01','B02','B03','B04','B05','B06','B07','B08'])await t.test(id,async()=>{const f=fixture(id);assert.equal(Buffer.from(bindingEncoding(f.input)).toString('hex'),f.encoding_hex);assert.equal(await bindingHash(f.input),f.hash)});const g=fixture('B03').input;const first=await sourceBinding(g);g.store.reverse();assert.equal(await sourceBinding(g),first);g.store.push(g.store[0]);assert.notEqual(await sourceBinding(g),first);const rows=fixture('B05').input;const hash=await rowsBinding(rows);rows.reverse();assert.notEqual(await rowsBinding(rows),hash);const e=fixture('B06').input;const a=await responseBinding('fixture',e,'rows');e.fetch.stop_reason='changed';assert.notEqual(await responseBinding('fixture',e,'rows'),a)});
test('N160a HTTP raw boundaries',async t=>{
 const variants:[string,Uint8Array,string,string|null][]=[
 ['T01',bytes(body(wire)),'context_unavailable',wire],
 ['T02',Buffer.concat([Buffer.from('{"candles":[1],"intraday_evidence":{"future":"'),Buffer.from([255]),Buffer.from('"}}')]),'invalid_evidence',null],
 ['T03',bytes('{"candles":[1],"intraday_evidence":null,"intraday_\\u0065vidence":null}'),'invalid_evidence',null],
 ['T04',bytes('{"candles":[1],"intraday_evidence_result":{"error":"\\ud800","evidence":null}}'),'invalid_evidence',null],
 ['T05',bytes(body(wire.slice(0,-1)+', "future":1e400, "future":1e-400}')),'context_unavailable',wire.slice(0,-1)+', "future":1e400, "future":1e-400}'],
 ['T06',bytes('{"candles":[1],"history":"'+'x'.repeat(2097160)+'","intraday_evidence_result":{"error":"range_not_supported","evidence":null}}'),'range_not_supported',null],
 ['T07',bytes(body('['.repeat(129)+'0'+']'.repeat(129))),'invalid_evidence',null],
 ['T08',bytes('{"candles":[1],"intraday_evidence_result":{"error":"generation_unavailable:calendar","evidence":null}}'),'generation_unavailable:calendar',null],
 ];for(const [id,b,reason,raw]of variants)await t.test(id,async()=>{fixture(id);const got=await decodeIntradayHTTP<{candles:unknown[]}>(b);assert.equal(got.candles.length,1);assert.equal(got.intradayEvidence?.verdict.reason,reason);assert.equal(got.intradayEvidence?.verdict.wire_json,raw)});
 for(const c of ['null','{}','{"error":"x","error":"y","evidence":null}','{"error":"x","evidence":null,"evidence":null}']){const r=await decodeIntradayHTTP(bytes(`{"candles":[],"intraday_evidence_result":${c}}`));assert.equal(r.intradayEvidence?.verdict.reason,'invalid_evidence')}
 const old=await decodeIntradayHTTP(bytes('{"candles":[]}'));assert.equal(old.intradayEvidence?.verdict.reason,'old_server_or_not_supported');
 const input=bytes(body(wire));const result=extractIntraday(input);assert.equal(result.base.buffer,input.buffer,'base copy rejected');assert.equal(result.raw,wire);
});
test('N160a C03 identity and C05 cache retain exact generation',async()=>{fixture('C03');fixture('C05');const bad=await decodeIntradayHTTP(bytes(body(wire)),{symbol:'OTHER'});assert.equal(bad.intradayEvidence?.verdict.reason,'identity_mismatch');const a=await decodeIntradayHTTP(bytes(body(wire)));const b=await decodeIntradayHTTP(bytes(body(wire)));assert.deepEqual(a.intradayEvidence,b.intradayEvidence);assert.equal(a.intradayEvidence?.verdict.status,'unavailable');assert.equal(a.intradayEvidence?.verdict.window_complete,false)});

test('N160a malformed outer syntax preserves the legacy parse failure',async()=>{
 for(const raw of ['[}', 'NaN', '{"a":1,}', '{"a":"\\q"}', '01']) {
  const value=body(raw); assert.throws(()=>JSON.parse(value)); await assert.rejects(()=>decodeIntradayHTTP(bytes(value)));
 }
});
