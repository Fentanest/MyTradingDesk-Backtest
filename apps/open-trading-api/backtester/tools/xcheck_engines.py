"""LEAN vs Rust 교차검증 하네스.

두 엔진이 같은 답을 내는지 재는 자다. 표본 하나로 "수렴했다"고 결론 내면
안 된다 — 실제로 `ma_divergence` 한 건만 볼 때는 완전 일치였는데, 템플릿
10개로 늘리자 **6건이 갈렸다.**

템플릿 × 종목 × 기간 × 봉주기를 돌면서 진입/청산 **시점 시퀀스**와
체결가·수량·수익률을 대조한다. 시점 불일치는 전략 의미가 갈렸다는 뜻이라
치명적이고, 체결가·수량 불일치는 회계가 갈렸다는 뜻이다.

실행(컨테이너 안에서):
    docker compose exec lean-backtester python /app/tools/xcheck_engines.py \
        "ma_divergence,sma_crossover" '[["005930","2026-01-02","2026-05-29","1d"]]'

분봉 obv·*_divergence·higher_tf_* 는 서비스 없이도 Rust↔LEAN 생성 코드 정의를 맞춘다:
`core-engine-rust` 시험 `minute_definitions_match_the_cross_engine_golden_fixture` 와
`backtester/tests/test_minute_defs.py` 가 `contracts/fixtures/minute-reproducibility-v1.json`
의 같은 해시를 각자 재현한다(BT #108). 아래 실서비스 비교는 그 위의 신호·체결 대조다.

주의: LEAN 이 못 돌리는 전략(다단계·다시계열)은 대상이 아니다. 그건 Rust
전용이라 비교 대상이 없다 — 게이트웨이 `hasStageMarkers` 가 거르는 것들이다.
"""
import json
import sys
import time
import urllib.request

LEAN = "http://127.0.0.1:8002"
RUST = "http://core-engine:2998"

FEES = dict(commission_rate=0.00015, tax_rate=0.002, slippage=0.001)


def post(url, body, timeout=240):
    req = urllib.request.Request(
        url, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"}
    )
    return json.loads(urllib.request.urlopen(req, timeout=timeout).read().decode())


def get(url, timeout=90):
    return json.loads(urllib.request.urlopen(url, timeout=timeout).read().decode())


def run_one(base, yaml_text, symbol, start, end, interval):
    body = dict(
        yaml_content=yaml_text,
        symbols=[symbol],
        start_date=start,
        end_date=end,
        interval=interval,
        initial_capital=10_000_000,
        **FEES,
    )
    r = post(f"{base}/api/backtest/run", body)
    jid = r.get("job_id")
    if not jid:
        return {"error": (r.get("message") or "no job_id")[:200]}
    for _ in range(60):
        d = get(f"{base}/api/backtest/{jid}/status")
        d = d.get("data", d)
        state = d.get("state") or d.get("status")
        if state == "completed":
            res = get(f"{base}/api/backtest/{jid}/result")
            return res.get("data", res)
        if state == "failed":
            return {"error": str(d.get("error"))[:200]}
        time.sleep(5)
    return {"error": "timeout"}


def trade_stamp(trade, engine, interval):
    """두 엔진의 체결 시각을 **같은 벽시계(KST)** 로 맞춘다.

    날짜만 비교하면 장중 어긋남을 못 본다 — `candle_offset_bars` 는 신호를
    같은 날 안에서 N봉 밀기 때문에, 한쪽만 안 밀려도 날짜는 그대로다.
    실제로 offset 3(45분) 이동이 날짜 비교로는 완전히 안 보였다.

    라벨 규약이 엔진마다 다르다: LEAN 은 KST 벽시계를 `Z` 로 찍고(CSV 시각을
    그대로 쓴다), Rust 는 진짜 UTC 를 찍는다. 같은 순간이지만 문자열이 9시간
    다르므로 Rust 쪽에 +9h 해서 맞춘다.

    일봉은 양쪽 다 날짜의 00:00 이라 시프트하면 오히려 어긋난다 — 날짜만 본다.
    """
    text = trade["time"]
    date = text[:10]
    if interval in ("1d", "1w", "1mo", "1y"):
        return date
    hour = int(text[11:13]) + (9 if engine == "rust" else 0)
    day_shift, hour = divmod(hour, 24)
    if day_shift:
        # KRX 정규장(09:00~15:30 KST = 00:00~06:30 UTC)은 UTC 날짜를 넘지
        # 않는다. 넘었다면 세션 밖 봉이므로 날짜까지 밀어야 맞다.
        from datetime import date as _date, timedelta as _td
        date = (_date.fromisoformat(date) + _td(days=day_shift)).isoformat()
    return f"{date} {hour:02d}:{text[14:16]}"


def compare(lean, rust, interval):
    """두 결과를 대조해 불일치 항목 목록을 만든다."""
    issues = []
    if "error" in lean or "error" in rust:
        who = []
        if "error" in lean:
            who.append(f"LEAN({lean['error'][:90]})")
        if "error" in rust:
            who.append(f"Rust({rust['error'][:90]})")
        return ["실행실패: " + " / ".join(who)], None

    lt = lean.get("trades") or []
    rt = rust.get("trades") or []
    stat = {
        "n_lean": len(lt),
        "n_rust": len(rt),
        "ret_lean": lean.get("net_profit_percent"),
        "ret_rust": rust.get("net_profit_percent"),
    }
    if len(lt) != len(rt):
        issues.append(f"거래수 불일치 L{len(lt)} vs R{len(rt)}")
        return issues, stat

    bad_time = bad_price = bad_qty = 0
    for a, b in zip(lt, rt):
        if trade_stamp(a, "lean", interval) != trade_stamp(b, "rust", interval):
            bad_time += 1
        if abs(float(a["price"]) - float(b["price"])) > 1e-6:
            bad_price += 1
        # 수량은 **정확히** 일치해야 한다. 종전에는 LEAN `SetHoldings` 내부
        # 역산 때문에 ±1주를 허용했지만, 이제 두 엔진이 같은 공식으로 수량을
        # 직접 계산하므로(`floor(현금 ÷ 주당비용)`) 1주 차이도 자금 계산이
        # 갈렸다는 뜻이다.
        if int(a["quantity"]) != int(b["quantity"]):
            bad_qty += 1
    n = max(1, len(lt))
    if bad_time:
        issues.append(f"시점 {bad_time}/{n}")
    if bad_price:
        issues.append(f"체결가 {bad_price}/{n}")
    if bad_qty:
        issues.append(f"수량 {bad_qty}/{n}")

    rl, rr = lean.get("net_profit_percent"), rust.get("net_profit_percent")
    if isinstance(rl, (int, float)) and isinstance(rr, (int, float)):
        # 수수료·세금이 양쪽 다 **체결가 기준 원 단위 절사**가 되면서 현금이
        # 정수로 일치한다 — 남는 차이는 결과 JSON 의 표시 반올림(2자리)뿐이라
        # 0.011%p 까지 조인다. 이걸 넘으면 반올림이 아니라 회계가 갈린 것.
        if abs(rl - rr) > 0.011:
            issues.append(f"수익률 {rl:.2f}% vs {rr:.2f}% ({rr - rl:+.2f}%p)")
    return issues, stat


TEMPLATES = sys.argv[1].split(",")
CASES = json.loads(sys.argv[2])

rows = []
for name in TEMPLATES:
    yaml_text = open(f"/app/templates/{name}.kis.yaml").read()
    for symbol, start, end, interval in CASES:
        lean = run_one(LEAN, yaml_text, symbol, start, end, interval)
        rust = run_one(RUST, yaml_text, symbol, start, end, interval)
        issues, stat = compare(lean, rust, interval)
        tag = "OK  " if not issues else "DIFF"
        detail = "일치" if not issues else " | ".join(issues)
        extra = ""
        if stat:
            extra = f"  [거래 {stat['n_lean']}건]"
        print(f"{tag} {name:<26} {symbol} {interval:<4} {start[2:]}~{end[2:]}  {detail}{extra}", flush=True)
        rows.append(dict(template=name, symbol=symbol, interval=interval,
                         start=start, end=end, issues=issues, stat=stat))

json.dump(rows, open("/tmp/xcheck.json", "w"), ensure_ascii=False)
ok = sum(1 for r in rows if not r["issues"])
print(f"\n=== 총 {len(rows)}건 · 일치 {ok} · 불일치 {len(rows) - ok} ===")
