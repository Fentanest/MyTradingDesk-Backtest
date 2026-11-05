import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { collectorAction, decodeMaintenanceRun, maintenanceBinding, matchingFailures, validateCoordinates, type MaintenanceRun } from "./candle-reimport";
const c = { venue:"krx", period:"D", code:"005930", start:"20250101", target:"20250131" };
test("reimport/reset challenges match Go canonical intent without weakening daily boundaries", async () => {
  for (const family of ["reimport", "period-reset"] as const) {
    const { intent, binding } = await maintenanceBinding(family,"stop","fixed-run","a".repeat(64),[c],"fixed-key");
    assert.equal(binding.scope.request_id,`${family === "reimport" ? "reimport1" : "reset1"}:${createHash("sha256").update(JSON.stringify(intent)).digest("hex")}`);
    assert.equal(binding.operation_class,`ingestion_${family.replace("-","_")}_stop`);
  }
  validateCoordinates([c]);
  assert.throws(() => validateCoordinates([{...c,period:"W"}]));
  assert.throws(() => validateCoordinates([{...c,target:"20250230"}]));
});
test("historical failures require exact venue/symbol/period and inclusive date range", () => {
  const runs = [{run_id:"attempt-a",coordinate_failures:[{coordinate:c,reason:"safe reason"}]}] as MaintenanceRun[];
  const identity = {venue:"krx",symbol:"005930",timeframe:"D",bucket_id:"2025-01-02"};
  assert.equal(matchingFailures(runs,identity)[0].run_id,"attempt-a");
  for (const other of [{venue:"nxt"},{symbol:"000660"},{timeframe:"W"},{bucket_id:"2025-02-01"}]) assert.deepEqual(matchingFailures(runs,{...identity,...other}),[]);
  assert.throws(() => decodeMaintenanceRun({run_id:"wrong"}));
});
test("collector control includes its challenged fixed scope", async () => {
  const original=globalThis.fetch; const bodies: Record<string,unknown>[]=[];
  globalThis.fetch=async (_input,options) => { bodies.push(JSON.parse(String(options?.body))); return new Response(JSON.stringify(bodies.length===1 ? {challenge_id:"test",ttl_seconds:60} : {paused:true,drained:true}),{status:200}); };
  try { await collectorAction("drain","synthetic"); assert.deepEqual(bodies[0].scope,{request_id:"collectors"}); assert.deepEqual(bodies[1].scope,bodies[0].scope); }
  finally {globalThis.fetch=original;}
});

test("US coordinates share challenge binding and accept LS daily/minute and period inputs", async () => {
  const us={...c,venue:"us",code:"BRK.B"};
  for (const period of ["D","1m"]) {
    const coordinate={...us,period};validateCoordinates([coordinate]);
    const {intent,binding}=await maintenanceBinding("reimport","inspect","","",[coordinate],"us-key");
    assert.deepEqual(intent.coordinates,[coordinate]);
    assert.equal(binding.scope.request_id,`reimport1:${createHash("sha256").update(JSON.stringify(intent)).digest("hex")}`);
  }
  validateCoordinates([{...us,period:"W",start:"20250106",target:"20250127"}]);
  for (const change of [{code:"../AAPL"},{venue:"krx"},{period:"60m"}]) assert.throws(()=>validateCoordinates([{...us,...change}]));
});
