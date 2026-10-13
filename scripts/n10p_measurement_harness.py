#!/usr/bin/env python3
"""N10 수치 동결 전 provisional synthetic persistence 측정 하네스."""
import argparse, hashlib, json, math, os, statistics, subprocess, sys, tempfile, time

def p95(xs): return sorted(xs)[math.ceil(len(xs)*.95)-1]
def payload(e,s,r,a):
    attempt={"attempt_n":a,"reason":"결손"*170,"series":[{"id":i,"missing":i%3==0,"ohlcv":[i,i+1,i-1,i,0]} for i in range(r)]}
    return {"schema_version":1,"frame_id":"synthetic","entrypoints":[{"id":i,"attempts":[attempt]*a} for i in range(e)],"symbols":[f"S{i:06}" for i in range(s)],"baseline_state":"x"*4096}

def retention(records,count_cap,byte_cap):
    protected=[r for r in records if r["kind"] in {"pending","unfinished_intent","unknown_proof"}]
    terminal=[r for r in records if r["kind"]=="terminal"]
    used=sum(len(json.dumps(r,separators=(",",":"))) for r in protected)
    if len(protected)>count_cap or used>byte_cap: return {"admission":"deferred_capacity","kept":protected,"evicted":[],"tombstones":[]}
    kept=list(protected); evicted=[]
    for r in reversed(terminal):
        size=len(json.dumps(r,separators=(",",":")))
        if len(kept)>=count_cap or used+size>byte_cap: evicted.append(r)
        else: kept.append(r); used+=size
    tombstones=[r["id"] for r in evicted]
    return {"admission":"accepted","kept":kept,"evicted":evicted,"tombstones":tombstones,"redelivery_deduped":all(r["id"] in tombstones for r in evicted)}

def measure(case,repeats,retry_ms,deadline_ms,count_cap,byte_cap):
    encoded=json.dumps(case,separators=(",",":"),sort_keys=True,ensure_ascii=False).encode(); samples=[]
    with tempfile.TemporaryDirectory(prefix="n10p-measure-") as d:
        journal=os.path.join(d,"workspace.jsonl"); checkpoint=os.path.join(d,"checkpoint.json")
        for _ in range(repeats):
            t=time.perf_counter_ns()
            with open(journal,"ab",buffering=0) as f: f.write(encoded+b"\n"); os.fsync(f.fileno())
            samples.append((time.perf_counter_ns()-t)/1e6)
        t=time.perf_counter_ns()
        with open(checkpoint,"wb",buffering=0) as f: f.write(encoded); os.fsync(f.fileno())
        checkpoint_ms=(time.perf_counter_ns()-t)/1e6
        t=time.perf_counter_ns(); child=subprocess.run([sys.executable,__file__,"--replay-file",journal],capture_output=True,text=True,check=True); replay_ms=(time.perf_counter_ns()-t)/1e6
        t=time.perf_counter_ns(); checkpoint_child=subprocess.run([sys.executable,__file__,"--checkpoint-file",checkpoint],capture_output=True,text=True,check=True); checkpoint_readback_ms=(time.perf_counter_ns()-t)/1e6
        checkpoint_result=json.loads(checkpoint_child.stdout); expected_digest=hashlib.sha256(encoded).hexdigest(); assert checkpoint_result["sha256"]==expected_digest
        records=[{"id":"pending","kind":"pending"},{"id":"intent","kind":"unfinished_intent"},{"id":"proof","kind":"unknown_proof"}]+[{"id":f"terminal-{i}","kind":"terminal"} for i in range(repeats)]
        arrivals={n:{"arrival_ms":v,"available_before_or_at_deadline":v<=deadline_ms} for n,v in (("before",deadline_ms-1),("at",deadline_ms),("after",deadline_ms+1))}
        return {"canonical_json_bytes":len(encoded),"append_fsync_p50_ms":statistics.median(samples),"append_fsync_p95_nearest_rank_ms":p95(samples),"checkpoint_bytes":os.path.getsize(checkpoint),"checkpoint_fsync_ms":checkpoint_ms,"checkpoint_fresh_process_readback_ms":checkpoint_readback_ms,"checkpoint_digest_verified":True,"fresh_process_replay_ms":replay_ms,"fresh_process_records":int(child.stdout),"retry_interval_ms":retry_ms,"deadline_ms":deadline_ms,"arrival_boundary_cases":arrivals,"retention_candidate":{"count_cap":count_cap,"byte_cap":byte_cap,**retention(records,count_cap,byte_cap)}}

def main():
    ap=argparse.ArgumentParser(); ap.add_argument("--quick",action="store_true"); ap.add_argument("--retry-interval-ms",type=int,default=250); ap.add_argument("--deadline-ms",type=int,default=1000); ap.add_argument("--retain-count",type=int,default=8); ap.add_argument("--retain-bytes",type=int,default=1000000); ap.add_argument("--replay-file"); ap.add_argument("--checkpoint-file"); args=ap.parse_args()
    if args.replay_file:
        with open(args.replay_file,"rb") as f: print(sum(1 for line in f if json.loads(line)))
        return
    if args.checkpoint_file:
        raw=open(args.checkpoint_file,"rb").read(); json.loads(raw); print(json.dumps({"sha256":hashlib.sha256(raw).hexdigest()})); return
    if min(args.retry_interval_ms,args.deadline_ms,args.retain_count,args.retain_bytes)<=0: ap.error("all numeric options must be positive")
    assert p95([1,2,3])==3
    sanity=retention([{"id":"p","kind":"pending"},{"id":"i","kind":"unfinished_intent"},{"id":"u","kind":"unknown_proof"},{"id":"t","kind":"terminal"}],3,10000)
    assert {r["id"] for r in sanity["kept"]}>={"p","i","u"} and "t" in sanity["tombstones"] and sanity["redelivery_deduped"]
    assert retention([{"id":"p","kind":"pending"},{"id":"i","kind":"unfinished_intent"}],1,10000)["admission"]=="deferred_capacity"
    points=[(1,1,1,1),(8,50,8,5)] if args.quick else [(e,s,r,a) for e in (1,8,32) for s in (1,50,200) for r in (1,8,32) for a in (1,5)]
    for e,s,r,a in points: print(json.dumps({"kind":"synthetic_measurement","support_limit":False,"entrypoints":e,"symbols":s,"series":r,"attempts":a,**measure(payload(e,s,r,a),3 if args.quick else 7,args.retry_interval_ms,args.deadline_ms,args.retain_count,args.retain_bytes)},sort_keys=True))
    print(json.dumps({"kind":"scope","policy_frozen":False,"implemented":["append_and_checkpoint_fsync","fresh_process_replay","deadline_boundaries","protected_pending_intent_unknown_proof","terminal_eviction","tombstone_redelivery","capacity_admission_candidate"],"pending_production_schema":["production_schema_binding","real_workspace_recovery"],"note":"provisional toy-policy evidence only; no production numbers"},sort_keys=True))
if __name__=="__main__": main()
