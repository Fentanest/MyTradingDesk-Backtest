/**
 * N15-R3-2 — decoder for the server-owned D forming envelope (`session_forming`).
 *
 * The server decides everything: identity, trading date, session, clearing
 * and expiry. This module never computes an ET timetable, a trading date or a
 * boundary. Its only clock is the page's MONOTONIC clock (performance.now):
 * the server's own remaining lifetime (`valid_until - served_at`, both server
 * clock) minus the whole monotonic request duration (a conservative upper
 * bound on gateway->browser transit and body receipt) is added to the
 * monotonic receipt time. Browser wall-clock skew or a later OS/NTP wall-clock
 * adjustment therefore can neither extend nor revive an F (N15-R3-2 R32-01/02).
 *
 * Activation needs end-to-end capability: the core's `contract` AND the
 * gateway's `gateway_contract` + `served_at` stamp. An old core (no block),
 * an old gateway (no stamp) or another contract version stays unavailable.
 */
export const SESSION_FORMING_REQUEST = "uc2_v1";
/** UC-4: renew an expired F from the server's last observation (no provider call). */
export const SESSION_FORMING_RENEW_REQUEST = "uc4_renew_v1";
export const SESSION_FORMING_CONTRACT = "uc2_session_forming_v1";

/**
 * Every field of the approved minimal response. Core blocks and gateway
 * synthesized blocks carry all of them (null when unknown); a block missing
 * any key is rejected instead of being normalized (one contract, all layers).
 */
export const SESSION_FORMING_FIELDS = [
  "contract", "schema_version", "identity", "identity_key", "discard_previous", "as_of",
  "active_session", "session_state", "trading_date", "next_boundary_ts", "attachment",
  "forming_bar", "state", "reason", "bar_kind", "price_basis", "window_start", "window_end",
  "observed_one_minute_count", "verified_no_trade_count", "required_prefix_count",
  "evidence_generation", "data_as_of", "data_as_of_reason", "observed_at", "valid_until",
  "retry_at", "calendar_generation", "slot_generation", "diagnostics",
  // N15-R3-3: source TR and the dated supply-policy statement.
  "supply",
] as const;

type MonotonicClock = () => number;
const defaultMonotonic: MonotonicClock = () => performance.now();
let monotonic: MonotonicClock = defaultMonotonic;

/** Monotonic milliseconds used for every F lifetime decision (never Date.now). */
export function sessionFormingNow(): number {
  return monotonic();
}

/** Test seam: replace the monotonic clock; call with no argument to restore. */
export function setSessionFormingClockForTest(clock?: MonotonicClock): void {
  monotonic = clock ?? defaultMonotonic;
}

/**
 * May a cached series carrying this F be reused? Confirmed blocks (both
 * contract stamps) are reusable only strictly before their monotonic deadline
 * — including identity-less and expired-on-arrival blocks — so neither cache
 * can re-serve a withdrawn F after a wall-clock change. Unconfirmed markers
 * (legacy server/gateway) carry no value and keep the base cache policy.
 */
export function sessionFormingCacheUsable(
  forming: Pick<SessionForming, "capability" | "deadlineMonoMs"> | null | undefined,
  nowMono = sessionFormingNow(),
): boolean {
  return !forming || forming.capability !== "confirmed" || nowMono < forming.deadlineMonoMs;
}

/** True while the server-issued lifetime is still running on the monotonic clock. */
export function sessionFormingAlive(
  forming: Pick<SessionForming, "hasServerLifetime" | "deadlineMonoMs"> | null | undefined,
  nowMono = sessionFormingNow(),
): boolean {
  return !!forming && forming.hasServerLifetime && nowMono < forming.deadlineMonoMs;
}

export type SessionFormingCode =
  | "daytime"
  | "premarket"
  | "regular"
  | "after"
  | "closed"
  | "unknown"
  | "unavailable";

export type SessionFormingIdentity = {
  schema: number;
  symbol: string;
  period: "D";
  tradingDate: string | null;
  sessionCode: SessionFormingCode;
  sessionStartTs: number | null;
  authorityGeneration: string | null;
};

export type SessionFormingBarValue = {
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
};

export type SessionFormingDiagnostics = {
  requestedDates: string[];
  reachedStart: number | null;
  reachedEnd: number | null;
  stopReason: string;
  pages: number;
  unacquired: Array<{ windowStart: number; windowEnd: number }>;
};

/**
 * N15-R3-3 — which LS source the F comes from (the LS 1m TR g3203 for the
 * own-feed prefix, the LS daily TR g3204 for the provider D; their freshness
 * and stop reasons are never merged) and what
 * the dated supply policy states. `unknown` = no policy statement, which is
 * neither "supplied" nor "no trade".
 */
export type SessionFormingSupply = {
  /** g3203 (own-feed 1m) | g3204 (provider D) | quote_seed (not a TR row). */
  source: string | null;
  state: "supply_unavailable" | "unknown";
  reason: string | null;
  windowId: string | null;
  windowStart: number | null;
  windowEnd: number | null;
  policyRevision: string | null;
};

export type SessionForming = {
  /** confirmed = core contract + gateway stamp both matched this client. */
  capability: "confirmed" | "unconfirmed";
  identity: SessionFormingIdentity | null;
  identityKey: string | null;
  asOf: number | null;
  requestGeneration?: number | null;
  /**
   * UC-4 (G3): the own-feed prefix is API authority before this minute; later
   * minutes of the active session belong to the socket tail only.
   */
  apiAuthorityBefore?: number | null;
  activeSession: "daytime" | "premarket" | "regular" | "after" | null;
  tradingDate: string | null;
  nextBoundaryTs: number | null;
  /**
   * Server state: forming | no_trade | supply_paused | unavailable |
   * not_attached | closed | unknown | stale. `supply_paused` carries the last
   * verified prefix (reason `last_observed_prefix`) or null
   * (`no_observed_prefix`): never a current, no-trade or final value.
   */
  state: string;
  reason: string;
  barKind: "provider_unsettled" | "own_feed_aggregate" | "quote_seed" | null;
  priceBasis: string | null;
  bar: SessionFormingBarValue | null;
  windowStart: number | null;
  windowEnd: number | null;
  observedOneMinuteCount: number | null;
  verifiedNoTradeCount: number | null;
  requiredPrefixCount: number | null;
  evidenceGeneration: string | null;
  dataAsOf: number | null;
  dataAsOfReason: string | null;
  observedAt: number | null;
  validUntil: number | null;
  retryAt: number | null;
  servedAt: number | null;
  /**
   * Monotonic deadline (performance.now ms): receipt + (valid_until −
   * served_at) − whole request duration. Never compared with Date.now.
   */
  deadlineMonoMs: number;
  /** Whether the server issued a positive lifetime (drives the refresh kick). */
  hasServerLifetime: boolean;
  diagnostics: SessionFormingDiagnostics | null;
  supply: SessionFormingSupply | null;
};

const CODES = new Set<SessionFormingCode>([
  "daytime", "premarket", "regular", "after", "closed", "unknown", "unavailable",
]);
const KINDS = new Set(["provider_unsettled", "own_feed_aggregate", "quote_seed"]);

const record = (value: unknown): Record<string, unknown> | null =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
const int = (value: unknown): number | null =>
  typeof value === "number" && Number.isInteger(value) ? value : null;
const finite = (value: unknown): number | null =>
  typeof value === "number" && Number.isFinite(value) ? value : null;
const text = (value: unknown): string | null => (typeof value === "string" ? value : null);

function unavailable(reason: string, receivedMono: number): SessionForming {
  return {
    capability: "unconfirmed",
    identity: null,
    identityKey: null,
    asOf: null,
    activeSession: null,
    tradingDate: null,
    nextBoundaryTs: null,
    state: "unavailable",
    reason,
    barKind: null,
    priceBasis: null,
    bar: null,
    windowStart: null,
    windowEnd: null,
    observedOneMinuteCount: null,
    verifiedNoTradeCount: null,
    requiredPrefixCount: null,
    evidenceGeneration: null,
    dataAsOf: null,
    dataAsOfReason: "identity_unavailable",
    observedAt: null,
    validUntil: null,
    retryAt: null,
    servedAt: null,
    deadlineMonoMs: receivedMono,
    hasServerLifetime: false,
    diagnostics: null,
    supply: null,
  };
}

function decodeIdentity(raw: unknown, symbol: string): SessionFormingIdentity | null | "invalid" {
  if (raw == null) return null;
  const v = record(raw);
  if (!v) return "invalid";
  const code = text(v.session_code);
  if (
    v.period !== "D" ||
    text(v.symbol) !== symbol ||
    !code ||
    !CODES.has(code as SessionFormingCode) ||
    int(v.schema) == null
  ) {
    return "invalid";
  }
  return {
    schema: int(v.schema)!,
    symbol,
    period: "D",
    tradingDate: text(v.trading_date),
    sessionCode: code as SessionFormingCode,
    sessionStartTs: int(v.session_start_ts),
    authorityGeneration: text(v.authority_generation),
  };
}

function decodeBar(raw: unknown): SessionFormingBarValue | null | "invalid" {
  if (raw == null) return null;
  const v = record(raw);
  if (!v) return "invalid";
  const time = int(v.time);
  const values = [v.open, v.high, v.low, v.close, v.volume].map(finite);
  if (time == null || values.some((value) => value == null)) return "invalid";
  const [open, high, low, close, volume] = values as number[];
  return { time, open, high, low, close, volume };
}

function decodeDiagnostics(raw: unknown): SessionFormingDiagnostics | null {
  const v = record(raw);
  if (!v) return null;
  const unacquired = Array.isArray(v.unacquired)
    ? v.unacquired.flatMap((gap) => {
        const g = record(gap);
        const start = int(g?.window_start);
        const end = int(g?.window_end);
        return start != null && end != null ? [{ windowStart: start, windowEnd: end }] : [];
      })
    : [];
  return {
    requestedDates: Array.isArray(v.requested_dates)
      ? v.requested_dates.filter((d): d is string => typeof d === "string")
      : [],
    reachedStart: int(v.reached_start),
    reachedEnd: int(v.reached_end),
    stopReason: text(v.stop_reason) ?? "",
    pages: int(v.pages) ?? 0,
    unacquired,
  };
}

function decodeSupply(raw: unknown): SessionFormingSupply | null {
  const v = record(raw);
  if (!v) return null;
  return {
    source: text(v.source),
    // Anything but an explicit policy statement is "no statement".
    state: v.state === "supply_unavailable" ? "supply_unavailable" : "unknown",
    reason: text(v.reason),
    windowId: text(v.window_id),
    windowStart: int(v.window_start),
    windowEnd: int(v.window_end),
    policyRevision: text(v.policy_revision),
  };
}

/**
 * The gateway serve instant in milliseconds, never later-rounded to extend
 * the lifetime (N15-R3-2 R32-01 residual). `served_at` is whole seconds
 * (floored), so the true instant may be up to 999 ms later: without a
 * consistent `served_at_ms` the conservative end of that second is used.
 * `valid_until` needs no correction: the core issues it as an exact boundary
 * or as a floored `as_of` + TTL, both no later than the real expiry.
 */
export function servedAtMillis(servedAt: number, rawMillis: unknown): number {
  const millis = int(rawMillis);
  if (millis != null && Math.floor(millis / 1_000) === servedAt) return millis;
  return servedAt * 1_000 + 999;
}

/**
 * Decode one response's block. `requested=false` (W/M/Y, minutes, legacy
 * callers) yields null: F never exists outside an opted-in D request.
 */
export function decodeSessionForming(
  raw: unknown,
  options: {
    requested: boolean;
    symbol: string;
    /** Monotonic time the request started (before the HTTP call). */
    requestStartMono: number;
    /** Monotonic time the body was fully received and parsed. */
    receivedMono: number;
  },
): SessionForming | null {
  if (!options.requested) return null;
  const at = options.receivedMono;
  // Whole request duration: an upper bound on everything after gateway send.
  const transitMs = Math.max(0, options.receivedMono - options.requestStartMono);
  const v = record(raw);
  if (!v) return unavailable("server_capability_missing", at);
  if (v.contract !== SESSION_FORMING_CONTRACT) return unavailable("contract_mismatch", at);
  if (SESSION_FORMING_FIELDS.some((field) => !(field in v))) {
    return unavailable("forming_shape_incomplete", at);
  }
  const servedAt = int(v.served_at);
  if (v.gateway_contract !== SESSION_FORMING_CONTRACT || servedAt == null) {
    return unavailable("gateway_capability_missing", at);
  }
  const identity = decodeIdentity(v.identity, options.symbol);
  const bar = decodeBar(v.forming_bar);
  if (identity === "invalid" || bar === "invalid") return unavailable("forming_invalid", at);
  const validUntil = int(v.valid_until);
  const remainingMs = validUntil == null
    ? -1
    : validUntil * 1_000 - servedAtMillis(servedAt, v.served_at_ms) - transitMs;
  const active = text(v.active_session);
  const kind = text(v.bar_kind);
  const decoded: SessionForming = {
    capability: "confirmed",
    identity,
    identityKey: text(v.identity_key),
    asOf: int(v.as_of),
    requestGeneration: int(v.request_generation),
    apiAuthorityBefore: int(v.api_authority_before),
    activeSession:
      active === "daytime" || active === "premarket" || active === "regular" || active === "after"
        ? active
        : null,
    tradingDate: text(v.trading_date),
    nextBoundaryTs: int(v.next_boundary_ts),
    state: text(v.state) ?? "unavailable",
    reason: text(v.reason) ?? "unspecified",
    barKind: kind && KINDS.has(kind) ? (kind as SessionForming["barKind"]) : null,
    priceBasis: text(v.price_basis),
    // A value exists only with an identity; identity-less blocks discard F.
    bar: identity ? bar : null,
    windowStart: int(v.window_start),
    windowEnd: int(v.window_end),
    observedOneMinuteCount: int(v.observed_one_minute_count),
    verifiedNoTradeCount: int(v.verified_no_trade_count),
    requiredPrefixCount: int(v.required_prefix_count),
    evidenceGeneration: text(v.evidence_generation),
    // Never substituted with a request/receipt time.
    dataAsOf: int(v.data_as_of),
    dataAsOfReason: text(v.data_as_of_reason),
    observedAt: int(v.observed_at),
    validUntil,
    retryAt: int(v.retry_at),
    servedAt,
    deadlineMonoMs: at + Math.max(0, remainingMs),
    hasServerLifetime: remainingMs > 0,
    diagnostics: decodeDiagnostics(v.diagnostics),
    supply: decodeSupply(v.supply),
  };
  // Valid when it left the gateway but not any more on arrival: expired.
  if (remainingMs <= 0) {
    return { ...decoded, bar: null, dataAsOf: null, state: "stale", reason: "authority_expired" };
  }
  return decoded;
}
