/** B1 synthetic server/monotonic inputs; no desk controller or provider call.
 * Pending reads and invalid samples cannot lower the response clock fence.
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { decodeSessionAuthority, receiveSessionAuthority, SessionAuthorityLifetime, sessionAuthorityRefreshDue } from "./session-authority";
const fixtures = JSON.parse(readFileSync("../../contracts/fixtures/session-authority-v1/wire.json", "utf8")).cases as { id: string; response: Record<string, unknown> }[];
const base = fixtures[0].response;
test("N15 B1 shared nullable states and strict field combinations", () => {
 assert.equal(fixtures.length, 5);
 for (const c of fixtures) assert.ok(decodeSessionAuthority(c.response, "NAS"), c.id);
 for (const [key,value] of Object.entries({schema_version:2,market:"kr",exchange:"NYS",state:"future",reason:"",as_of:null,valid_until:base.as_of,active_session:null,session_start_ts:null,trading_date:"2026-02-30",calendar_state:"confirmed_closed",basis:"rule_projected",slot_generation:"",calendar_generation:null,authority_generation:null})) assert.equal(decodeSessionAuthority({...base,[key]:value},"NAS"),null,key);
 for (const key of Object.keys(base)) { const v={...base};delete v[key];assert.equal(decodeSessionAuthority(v,"NAS"),null,key); }
 assert.equal(decodeSessionAuthority({...base,as_of:Number.MAX_SAFE_INTEGER+1},"NAS"),null);
});
test("n15_b1_ repaired closed authority is accepted without a session", () => {
 const closed=fixtures.find(c=>c.id==="closed")?.response;
 assert.ok(closed);
 const repaired={...closed,active_session:null,session_start_ts:null};
 const decoded=decodeSessionAuthority(repaired,"NAS");
 assert.ok(decoded);
 assert.equal(decoded.state,"closed");
 assert.equal(decoded.active_session,null);
 assert.equal(decoded.session_start_ts,null);
 assert.equal(decodeSessionAuthority({...repaired,active_session:"premarket"},"NAS"),null);
 assert.equal(decodeSessionAuthority({...repaired,session_start_ts:closed.as_of},"NAS"),null);
});
test("N15 B1 RTT exact expiry and clock anomalies", () => {
 const wall=(base.as_of as number)*1000+1000;
 const late=receiveSessionAuthority(base,"NAS",0,1,(base.valid_until as number)*1000-1000);
 assert.equal(late.state,"available");if(late.state==="available")assert.equal(late.expiresMono,1001);
 const a=receiveSessionAuthority(base,"NAS",100,1100,wall);assert.equal(a.state,"available");if(a.state==="available")assert.equal(a.expiresMono,30100);
 for(const [start,end,time] of [[0,30000,wall],[0,30001,wall],[100,99,wall],[0,1,NaN],[0,1,(base.as_of as number)*1000-1],[0,1,(base.valid_until as number)*1000]])assert.equal(receiveSessionAuthority(base,"NAS",start,end,time).state,"unavailable");
});
test("N15 B1 reset and superseded responses cannot revive authority", async () => {
 let mono=100;let resolve!:(v:unknown)=>void;
 const clock=new SessionAuthorityLifetime(()=>mono,()=> (base.as_of as number)*1000+1000,()=>new Promise(r=>{resolve=r}));
 const first=clock.refresh("NAS");clock.reset();mono=200;resolve(base);assert.equal((await first).state,"unavailable");assert.equal(clock.value().state,"unavailable");
 const second=clock.refresh("NAS");mono=300;resolve(base);assert.equal((await second).state,"available");mono=30200;assert.equal(clock.value().state,"unavailable");
});
test("N15 B1 late request order, mutation and monotonic reversal", async () => {
 let mono=0;const pending:((v:unknown)=>void)[]=[];
 const c=new SessionAuthorityLifetime(()=>mono,()=> (base.as_of as number)*1000+1000,()=>new Promise(r=>pending.push(r)));
 const first=c.refresh("NAS"),second=c.refresh("NAS");mono=1;pending[1](base);const current=await second;assert.equal(current.state,"available");if(current.state==="available"){assert.ok(Object.isFrozen(current.authority));assert.ok(Object.isFrozen(current));}pending[0]({...base,authority_generation:"d".repeat(64)});await first;
 const stable=c.value();if(stable.state==="available")assert.equal(stable.authority.authority_generation,base.authority_generation);mono=-1;assert.equal(c.value().state,"unavailable");
 // R1: response > request start but < the last pending value() observation.
 for (const invalidRead of [undefined, 900, NaN]) {
  let now=100;let resolve!:(v:unknown)=>void;let calls=0;
  const clock=new SessionAuthorityLifetime(()=>now,()=> (base.as_of as number)*1000+1000,()=>{calls++;return new Promise(r=>{resolve=r})});
  const request=clock.refresh("NAS");now=1000;assert.equal(clock.value().state,"unavailable");
  if(invalidRead!==undefined){now=invalidRead;assert.equal(clock.value().state,"unavailable");}
  now=950;resolve(base);assert.equal((await request).state,"unavailable");
  now=975;assert.equal((await clock.refresh("NAS")).state,"unavailable");assert.equal(calls,1);
 }
 // Exactly one checked completion sample; no unchecked response reread.
 let reads=0;const samples=[100,200];
 const once=new SessionAuthorityLifetime(()=>{assert.ok(reads<samples.length);return samples[reads++]},()=> (base.as_of as number)*1000+1000,async()=>base);
 assert.equal((await once.refresh("NAS")).state,"available");assert.equal(reads,2);
});
test("N15 B1 actual API helper consumes plain response and transport failure", async () => {
 const original=globalThis.fetch;let requests=0;globalThis.fetch=async (input)=>{requests++;assert.match(String(input),/\/api\/markets\/overseas\/session-authority\?exchange=NAS$/);return new Response(JSON.stringify(base),{status:200,headers:{"content-type":"application/json"}})};
 try {const c=new SessionAuthorityLifetime(()=>100,()=> (base.as_of as number)*1000+1000);assert.equal((await c.refresh("NAS")).state,"available");assert.equal(requests,1);globalThis.fetch=async()=>{throw new Error("offline")};assert.equal((await c.refresh("NAS")).state,"unavailable");}finally{globalThis.fetch=original;}
});
test("UC-4 authority refresh starts before expiry and keeps the 3-minute chart clock mounted", () => {
 const available={state:"available" as const,authority:base as unknown as NonNullable<ReturnType<typeof decodeSessionAuthority>>,expiresMono:30_000};
 assert.equal(sessionAuthorityRefreshDue(available,24_000,0),false);
 assert.equal(sessionAuthorityRefreshDue(available,25_000,0),true);
 assert.equal(sessionAuthorityRefreshDue(available,26_000,24_000),false);
 assert.equal(sessionAuthorityRefreshDue({state:"unavailable",reason:"expired"},31_000,25_000),true);
});
