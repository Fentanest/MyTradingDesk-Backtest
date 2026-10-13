/** N15 B1 consumes server identity and monotonic lifetime only.
 * Browser ET/calendar reconstruction and keeping a late response as current
 * were rejected. The desk controller is deliberately a later B integration.
 * Every accepted clock sample advances one high-water mark. Unchecked response
 * rereads or lowering that mark after a reversal would revive stale authority.
 */
import { apiGet } from "./client";
export type AuthorityExchange = "NAS" | "NYS" | "AMS";
export type SessionAuthority = {
  schema_version: 1; market: "us"; exchange: AuthorityExchange;
  state: "open" | "closed" | "unknown" | "unavailable"; reason: string;
  as_of: number; valid_until: number;
  active_session: "daytime" | "premarket" | "regular" | "after" | null;
  trading_date: string | null; session_start_ts: number | null;
  calendar_state: "confirmed_open" | "confirmed_closed" | "rule_projected_open" | "rule_projected_closed" | "unverified" | null;
  basis: "confirmed" | "rule_projected" | "unverified" | null;
  slot_generation: string | null; calendar_generation: string | null; authority_generation: string | null;
};
export function decodeSessionAuthority(value: unknown, exchange: AuthorityExchange): SessionAuthority | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const v = value as Record<string, unknown>;
  const integer = (x: unknown): x is number => typeof x === "number" && Number.isSafeInteger(x) && x >= 0;
  const hash = (x: unknown) => typeof x === "string" && /^[0-9a-f]{64}$/.test(x);
  if (v.schema_version !== 1 || v.market !== "us" || v.exchange !== exchange || typeof v.reason !== "string" || !v.reason ||
      !integer(v.as_of) || !integer(v.valid_until) || v.valid_until <= v.as_of || v.valid_until - v.as_of > 30) return null;
  if (v.state === "unknown" || v.state === "unavailable") {
    if (["active_session", "trading_date", "session_start_ts", "calendar_generation", "authority_generation"].some(k => v[k] !== null)) return null;
    if (!(v.calendar_state === null && v.basis === null || v.state === "unknown" && v.calendar_state === "unverified" && v.basis === "unverified")) return null;
    if (v.slot_generation !== null && !(v.state === "unknown" && hash(v.slot_generation))) return null;
  } else {
    if (v.state !== "open" && v.state !== "closed") return null;
    if (!["confirmed_open", "confirmed_closed", "rule_projected_open", "rule_projected_closed"].includes(v.calendar_state as string)) return null;
    if (v.basis !== ((v.calendar_state as string).startsWith("rule_projected_") ? "rule_projected" : "confirmed")) return null;
    if (typeof v.trading_date !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(v.trading_date)) return null;
    const date = new Date(v.trading_date + "T00:00:00Z");
    if (!Number.isFinite(date.getTime()) || date.toISOString().slice(0, 10) !== v.trading_date) return null;
    if (![v.slot_generation, v.calendar_generation, v.authority_generation].every(hash)) return null;
    if (v.state === "closed") { if (v.active_session !== null || v.session_start_ts !== null) return null; }
    else if (!["daytime", "premarket", "regular", "after"].includes(v.active_session as string) || !integer(v.session_start_ts) ||
      v.session_start_ts > v.as_of || !(v.calendar_state as string).endsWith("_open")) return null;
  }
  return { ...v } as SessionAuthority;
}
export type AuthorityResult = { state: "available"; authority: Readonly<SessionAuthority>; expiresMono: number } | { state: "unavailable"; reason: string };
/** Refresh a live authority before expiry so session-sensitive chart timers
 * are not repeatedly unmounted by an avoidable 30-second authority gap. */
export function sessionAuthorityRefreshDue(result: AuthorityResult, now: number, lastRefresh: number): boolean {
  if (!Number.isFinite(now) || !Number.isFinite(lastRefresh) || now - lastRefresh < 3_000) return false;
  return result.state === "unavailable" || result.expiresMono - now <= 5_000;
}
/** The whole request RTT is deducted; no wall-clock-derived session decisions. */
export function receiveSessionAuthority(raw: unknown, exchange: AuthorityExchange, start: number, end: number, wallAtEnd: number): AuthorityResult {
  const a = decodeSessionAuthority(raw, exchange);
  if (!a) return { state: "unavailable", reason: "authority_response_invalid" };
  if (![start, end, wallAtEnd].every(Number.isFinite) || start < 0 || end < start ||
      wallAtEnd < a.as_of * 1000 || wallAtEnd >= a.valid_until * 1000) return { state: "unavailable", reason: "authority_clock_anomaly_or_expired" };
  const remaining = Math.min((a.valid_until - a.as_of) * 1000 - (end - start), a.valid_until * 1000 - wallAtEnd);
  if (remaining <= 0) return { state: "unavailable", reason: "authority_expired" };
  return { state: "available", authority: Object.freeze(a), expiresMono: end + remaining };
}
export class SessionAuthorityLifetime {
  private sequence = 0;
  private lastMono = 0;
  private current: AuthorityResult = { state: "unavailable", reason: "not_requested" };
  constructor(private readonly mono: () => number = () => performance.now(), private readonly wall: () => number = () => Date.now(),
    private readonly request: (exchange: AuthorityExchange) => Promise<unknown> = exchange => apiGet(`/api/markets/overseas/session-authority?exchange=${encodeURIComponent(exchange)}`)) {}
  reset(): void { this.sequence++; this.current = { state: "unavailable", reason: "reset" }; }
  private observeMono(now: number): boolean {
    if (!Number.isFinite(now) || now < this.lastMono) return false;
    this.lastMono = now;
    return true;
  }
  value(): AuthorityResult {
    const now = this.mono();
    if (!this.observeMono(now) || this.current.state === "available" && now >= this.current.expiresMono) {
      this.current = { state: "unavailable", reason: "authority_expired_or_clock_anomaly" };
    }
    return Object.freeze({ ...this.current });
  }
  async refresh(exchange: AuthorityExchange): Promise<AuthorityResult> {
    const sequence = ++this.sequence, start = this.mono();
    if (!this.observeMono(start)) {
      this.current = { state: "unavailable", reason: "authority_clock_anomaly" }; return this.current;
    }
    this.current = { state: "unavailable", reason: "loading" };
    let result: AuthorityResult;
    try {
      const raw = await this.request(exchange);
      if (sequence !== this.sequence) return { state: "unavailable", reason: "superseded_response" };
      const end = this.mono();
      result = this.observeMono(end)
        ? receiveSessionAuthority(raw, exchange, start, end, this.wall())
        : { state: "unavailable", reason: "authority_clock_anomaly" };
    }
    catch { result = { state: "unavailable", reason: "authority_request_failed" }; }
    if (sequence !== this.sequence) return { state: "unavailable", reason: "superseded_response" };
    this.current = result;
    return Object.freeze({ ...this.current });
  }
}
