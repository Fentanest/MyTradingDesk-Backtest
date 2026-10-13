"""LEAN vs Rust 성과 지표 대조.

거래 시퀀스 하네스(`xcheck_engines.py`)가 회계를 재고, 이 도구는 **지표 정의**를
잰다. 비교 대상은 LEAN `metrics.shared`(봉 단위 곡선 + 공통 정의) ↔ Rust
`metrics`(basic/risk/volatility) — LEAN 자체 통계(basic 등)는 워밍업 포함
기간·다운샘플 곡선이라 비교 대상이 아니다.

실행(컨테이너 안):
    docker compose exec lean-backtester python /app/tools/xcheck_metrics.py
"""
import json,sys,time,urllib.request
LEAN="http://127.0.0.1:8002"; RUST="http://core-engine:2998"
def run(base,tpl,interval,start,end):
    y=open(f"/app/templates/{tpl}.kis.yaml").read()
    body=dict(yaml_content=y,symbols=["005930"],start_date=start,end_date=end,
              interval=interval,initial_capital=10_000_000,commission_rate=0.00015,tax_rate=0.002,slippage=0.001)
    r=json.loads(urllib.request.urlopen(urllib.request.Request(base+"/api/backtest/run",
        data=json.dumps(body).encode(),headers={"Content-Type":"application/json"}),timeout=120).read())
    jid=r["job_id"]
    for _ in range(200):
        d=json.loads(urllib.request.urlopen(f"{base}/api/backtest/{jid}/status",timeout=30).read()); d=d.get("data",d)
        if (d.get("state") or d.get("status"))=="completed":
            return json.loads(urllib.request.urlopen(f"{base}/api/backtest/{jid}/result",timeout=60).read()).get("data")
        time.sleep(4)
def pick(res, engine):
    m=res.get("metrics") or {}
    if engine=="lean":
        # LEAN 은 통일 정의 지표가 metrics.shared 에 있다 — 자체 통계(basic/risk)와 다르다.
        m=m.get("shared") or {}
    basic=m.get("basic") or {}; risk=m.get("risk") or {}; vol=m.get("volatility") or {}
    return {
        "total_return": basic.get("total_return"), "annual_return": basic.get("annual_return"),
        "mdd": basic.get("max_drawdown"), "end_equity": basic.get("end_equity"),
        "sharpe": risk.get("sharpe_ratio"), "sortino": risk.get("sortino_ratio"),
        "calmar": risk.get("calmar_ratio"), "std": vol.get("annual_std_dev"),
        "samples": m.get("samples"),
    }
for tpl,iv,s0,s1 in (("sma_crossover","1d","2026-01-02","2026-05-29"),("strong_close","5m","2026-05-04","2026-06-30")):
    L=pick(run(LEAN,tpl,iv,s0,s1),"lean"); R=pick(run(RUST,tpl,iv,s0,s1),"rust")
    print(f"=== {tpl} {iv} ===")
    for k in L:
        a,b=L[k],R[k]
        mark="  OK " if (a==b or (isinstance(a,(int,float)) and isinstance(b,(int,float)) and abs(a-b)<max(0.02,abs(b)*0.002))) else "  DIFF"
        print(f"{mark} {k:<14} L={a}  R={b}")
