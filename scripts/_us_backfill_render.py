"""미장 백필 상태 렌더러. us-backfill-status.sh 가 stdin 으로 status JSON 을 준다."""
import sys, json, os

engine = os.environ.get("ENGINE", f"http://127.0.0.1:{os.environ.get('CORE_ENGINE_PORT', '3098')}")
try:
    d = json.load(sys.stdin)
except Exception:
    print("  ⚠ 상태를 읽지 못했다 (엔진 응답 없음)")
    sys.exit(0)

done = d.get("done", 0)
total = d.get("total", 0) or 1


def nonnegative_number(value):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return 0
    return max(value, 0)


budget_max = nonnegative_number(d.get("budget_max"))
budget_left = nonnegative_number(d.get("budget_left"))
used = max(budget_max - budget_left, 0)
trunc = d.get("truncated") or {}
running = d.get("running")

pct = done * 100 // total
bar = "█" * (pct // 5) + "░" * (20 - pct // 5)
print(f"  진행   [{bar}] {pct}%   {done}/{total} (종목×주기)")
state = "▶ 돌고 있음" if running else "■ 멈춤"
print(f"  상태   {state}   오류 {d.get('errors')}건   LS 호출 {used}회")
if d.get("current"):
    print(f"  현재   {d['current']}")
started = (d.get("started_at") or "")[:19]
finished = (d.get("finished_at") or "")[:19]
if started:
    tail = f"   종료 {finished}" if finished else ""
    print(f"  시작   {started}{tail}")

if trunc:
    kinds = {}
    for v in trunc.values():
        k = v.get("kind") if isinstance(v, dict) else "?"
        kinds[k] = kinds.get(k, 0) + 1
    print(f"  미완   {len(trunc)}건 {kinds}")
    print("         미완은 완료로 기록되지 않는다 — 다음 런이 자동으로 다시 받는다.")
    print("         transient_exhausted 는 LS 쪽 간헐 오류다(우리 데이터는 안 망가진다).")

if not running and done < total:
    print()
    print("  ▶ 이어서 돌리려면:")
    print(f'      curl -s -X POST "{engine}/api/us-candles/backfill/start?periods=D,W,M,Y"')
