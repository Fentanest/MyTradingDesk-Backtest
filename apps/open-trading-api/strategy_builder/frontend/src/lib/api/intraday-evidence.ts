/** N16-0a preparation: one schema drives strict wire validation. Extra fields
 * survive roundtrip, but unknown semantic enums never acquire authority.
 * This pure boundary has no API, cache, market clock, or production caller.
 * Synthetic/local trusted inputs are separate from untrusted wire proofs;
 * treating a hash-shaped string or legacy complete as proof was rejected. */
import { wireProjection } from "./intraday-json.ts";
type Obj = Record<string, unknown>;
type Schema = Obj & {
  $defs?: Record<string, Schema>;
  $ref?: string;
  anyOf?: Schema[];
  type?: string | string[];
  properties?: Record<string, Schema>;
  required?: string[];
  enum?: unknown[];
  minimum?: number;
  maximum?: number;
  minLength?: number;
  maxItems?: number;
  pattern?: string;
  items?: Schema;
  uniqueItems?: boolean;
};
type EvidenceSlot = Obj & { slot_id: string; ts: number; ts_end: number; settled_at: number; kind: string; row_ts: number | null; state: string; proof_ids: string[] };
type EvidenceProof = Obj & { id: string; from_ts: number; to_ts: number; kind: string; price_basis: string; source_generation: string; expires_at_ts: number | null; payload_sha256: string; contract_sha256: string };
type EvidenceWire = Obj & {
  schema_version: number; identity: Obj & { market: string; trading_date: string; from_ts: number; to_ts: number; price_basis: string };
  generation: Obj & { source: string }; observation: (Obj & { effective_start_ms: number }) | null;
  as_of_ts: number; data_as_of_ts: number | null; fetched_at_ts: number | null; fresh_until_ts: number | null; retry_after_ts: number | null;
  capabilities: string[]; slots: EvidenceSlot[]; proofs: EvidenceProof[]; status: string; reason: string | null; truncated: boolean;
};
type EvidenceContext = Obj & {
  identity: Obj; generation: Obj; required_capabilities?: string[]; rows?: Obj[];
  observation_epoch?: Obj; calendar_slots?: Obj[]; atomic_slots?: Obj[]; authorities?: Obj[];
};
export type EvidenceResult = {
  status: "available" | "partial" | "unavailable" | "conflict";
  reason: string | null;
  slots: { slot_id: string; state: string }[];
  window_complete: boolean;
  verified_prefix_end_ts: number | null;
  evidence: Obj | null;
  wire_json?: string | null;
};
const object = (v: unknown): v is Obj => v !== null && typeof v === "object" && !Array.isArray(v);
const same = (a: unknown, b: unknown): boolean => {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((v, i) => same(v, b[i]));
  if (object(a) && object(b)) return Object.keys(a).length === Object.keys(b).length && Object.keys(a).every(k => k in b && same(a[k], b[k]));
  return false;
};
const bytes = (s: string | undefined) => new TextEncoder().encode(s);
async function sha(s: string): Promise<string> {
  return [...new Uint8Array(await globalThis.crypto.subtle.digest("SHA-256", bytes(s)))].map(x => x.toString(16).padStart(2, "0")).join("");
}
const idKeys = ["provider", "market", "listing_exchange", "symbol", "venue", "price_basis", "source_period", "label_version", "trading_date"];
/** Length-prefixed UTF-8 tuple; null is N;, strings are S<byte length>:value;.
 * Domain and exact fields are versioned; NUL/non-ASCII cannot collide. */
export async function evidenceSlotId(identity: Obj, slot: Obj, generation: Obj): Promise<string> {
  const fields = ["intraday-slot.v1", ...idKeys.map(k => identity[k]), String(slot.ts), String(slot.ts_end), generation.slot_contract, generation.source];
  return sha(fields.map(v => v === null ? "N;" : `S${bytes(v === undefined ? undefined : String(v)).length}:${v};`).join(""));
}
export class IntradayEvidenceCodec {
  constructor(private schema: Schema, private usContract: Obj & { timezone: string; windows: Array<Obj & { code: string; start_min: number }> }) {}
  private sameRecord(a: unknown, b: Obj | null, definition: string): boolean {
    if (!object(a) || !object(b)) return false;
    const shape = this.schema.$defs![definition];
    return this.shape(a,shape) && Object.keys(shape.properties!).every(k => same(a[k],b[k]));
  }
  private shape(v: unknown, s: Schema): boolean {
    if (s.$ref) return this.shape(v, this.schema.$defs![s.$ref.split("/").at(-1)!]);
    if (s.anyOf) return s.anyOf.some((x: Schema) => this.shape(v, x));
    const types = Array.isArray(s.type) ? s.type : [s.type ?? ""];
    const is = (t: string) => t === "null" ? v === null : t === "object" ? object(v) : t === "array" ? Array.isArray(v) : t === "integer" ? typeof v === "number" && Number.isSafeInteger(v) : typeof v === t;
    if (!types.some(is)) return false;
    if (v === null) return true;
    if ("const" in s && !same(v, s.const) || s.enum && !s.enum.some((x: unknown) => same(v, x))) return false;
    if (typeof v === "number" && (v < (s.minimum ?? -Infinity) || v > (s.maximum ?? Infinity))) return false;
    if (typeof v === "string" && ([...v].length < (s.minLength ?? 0) || s.pattern && !new RegExp(s.pattern).test(v))) return false;
    if (Array.isArray(v) && (v.length > (s.maxItems ?? Infinity) || !v.every(x => this.shape(x, s.items!)) || s.uniqueItems && v.some((x, i) => v.slice(0, i).some(y => same(x, y))))) return false;
    if (object(v) && (!(s.required ?? []).every((k: string) => k in v) || Object.entries(s.properties ?? {}).some(([k, t]) => k in v && !this.shape(v[k], t)))) return false;
    return true;
  }
  private marketDate(ts: number, market: string): string | null {
    const d = new Date(ts * 1000);
    if (!Number.isFinite(d.getTime())) return null;
    const parts = Object.fromEntries(new Intl.DateTimeFormat("en-CA", { timeZone: market === "KR" ? "Asia/Seoul" : this.usContract.timezone, year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).formatToParts(d).map(p => [p.type, p.value]));
    const local = `${parts.year}-${parts.month}-${parts.day}`;
    if (!/^[0-9]{4}-[0-9]{2}-[0-9]{2}$/.test(local)) return null;
    if (market !== "US") return local;
    const evening = Math.max(...this.usContract.windows.filter(w => w.code === "daytime").map(w => w.start_min));
    if (Number(parts.hour) * 60 + Number(parts.minute) < evening) return local;
    const next = new Date(`${local}T00:00:00Z`); next.setUTCDate(next.getUTCDate() + 1);
    return next.toISOString().slice(0, 10);
  }
  private fail(reason: string, evidence: Obj | null = null, status: EvidenceResult["status"] = "unavailable"): EvidenceResult {
    return { status, reason, slots: [], window_complete: false, verified_prefix_end_ts: null, evidence };
  }
  async decode(raw: string | null, context: EvidenceContext | null): Promise<EvidenceResult> {
    const result = await this.decodeValue(raw, context);
    return { ...result, wire_json: result.evidence ? raw : null };
  }
  private async decodeValue(raw: string | null, context: EvidenceContext | null): Promise<EvidenceResult> {
    if (raw === null) return this.fail("old_server_or_not_supported");
    if (bytes(raw).length > 2097152) return this.fail("invalid_evidence");
    let projected: Obj;
    try { projected = wireProjection(raw, this.schema); } catch { return this.fail("invalid_evidence"); }
    if (!object(projected)) return this.fail("invalid_evidence");
    if (typeof projected.schema_version === "number" && Number.isSafeInteger(projected.schema_version) && projected.schema_version > 1) return this.fail("unsupported_schema", projected);
    if (!this.shape(projected, this.schema)) return this.fail("invalid_evidence");
    const e = projected as EvidenceWire;
    const id = e.identity;
    const timestamps = [e.as_of_ts,e.data_as_of_ts,e.fetched_at_ts,e.fresh_until_ts,e.retry_after_ts,...e.slots.map(x => x.settled_at),...e.proofs.map(x => x.expires_at_ts)];
    if (timestamps.some(ts => ts !== null && this.marketDate(ts,id.market) === null)) return this.fail("invalid_evidence");
    if (id.from_ts >= id.to_ts || this.marketDate(id.from_ts, id.market) !== id.trading_date || this.marketDate(id.to_ts - 1, id.market) !== id.trading_date) return this.fail("invalid_evidence");
    if (e.data_as_of_ts !== null && e.data_as_of_ts > e.as_of_ts || e.fetched_at_ts !== null && e.fetched_at_ts > e.as_of_ts || e.fresh_until_ts !== null && (e.fetched_at_ts === null || e.fresh_until_ts < e.fetched_at_ts)) return this.fail("invalid_evidence");
    if (!context) return this.fail("context_unavailable", e);
    if (!this.sameRecord(context.identity, id, "identity")) return this.fail("identity_mismatch", e);
    if (!this.sameRecord(context.generation, e.generation, "generation")) return this.fail("generation_changed", e);
    if ((context.required_capabilities ?? []).some((c: string) => !e.capabilities.includes(c))) return this.fail("capability_missing", e);
    const rows = new Map<number, Obj>();
    for (const r of context.rows ?? []) {
      const ts = r.ts;
      if (typeof ts !== "number" || !Number.isSafeInteger(ts) || ts <= 0) continue;
      if (rows.has(ts)) return this.fail("duplicate_rows", e, "conflict");
      rows.set(ts, r);
    }
    const proofs = new Map<string, EvidenceProof>();
    for (const p of e.proofs) {
      if (proofs.has(p.id)) return this.fail("duplicate_proofs", e, "conflict");
      if (p.from_ts >= p.to_ts || p.from_ts < id.from_ts || p.to_ts > id.to_ts) return this.fail("invalid_evidence");
      proofs.set(p.id, p);
    }
    const slotIds = new Set<string>(); const times = new Set<number>();
    for (const s of e.slots) {
      if (slotIds.has(s.slot_id) || times.has(s.ts)) return this.fail("duplicate_slots", e, "conflict");
      slotIds.add(s.slot_id); times.add(s.ts);
      if (s.ts < id.from_ts || s.ts >= id.to_ts || s.ts_end > id.to_ts || s.settled_at < s.ts_end || (s.kind === "single_print" ? s.ts_end !== s.ts : s.ts_end <= s.ts) || s.slot_id !== await evidenceSlotId(id, s, e.generation)) return this.fail("invalid_evidence");
      if (s.row_ts !== null && s.row_ts !== s.ts) return this.fail("invalid_evidence");
    }
    const states: EvidenceResult["slots"] = [];
    for (const s of e.slots) {
      let state = s.state;
      if (state === "before_capture" && (!context.observation_epoch || !this.sameRecord(context.observation_epoch, e.observation, "observation") || !Number.isSafeInteger(s.ts_end * 1000) || !Number.isSafeInteger(e.observation?.effective_start_ms) || e.observation === null || s.ts_end * 1000 > e.observation.effective_start_ms)) state = "unverified";
      if (["known_closed", "not_yet_expected"].includes(state) && !(context.calendar_slots ?? []).some((x: Obj) => x.slot_id === s.slot_id && x.state === state)) state = "unverified";
      if (["verified_trade", "verified_no_trade"].includes(state) && s.settled_at > e.as_of_ts) state = "unverified";
      if (["verified_trade", "verified_no_trade"].includes(state) && !(context.atomic_slots ?? []).some((x: Obj) => ["slot_id","ts","ts_end","kind","settled_at"].every(k => x[k] === s[k]))) state = "unverified";
      if (["verified_trade", "verified_no_trade"].includes(state)) {
        let verified = false;
        for (const pid of s.proof_ids) {
          const p = proofs.get(pid); const a = (context.authorities ?? []).find((x: Obj) => x.id === pid);
          if (!p || !a || !this.sameRecord(a.identity, id, "identity") || !["kind", "from_ts", "to_ts", "source_generation", "source_id", "price_basis", "expires_at_ts"].every(k => a[k] === p[k]) || p.price_basis !== id.price_basis || p.source_generation !== e.generation.source || p.from_ts > s.ts || p.to_ts < s.ts_end || p.expires_at_ts !== null && p.expires_at_ts <= e.as_of_ts) continue;
          const needed = p.kind === "provider_row" ? "provider_rows.v1" : p.kind === "verified_no_trade" ? "no_trade_proof.v1" : "capture_intervals.v1";
          if (!e.capabilities.includes(needed) || state === "verified_no_trade" && p.kind !== "verified_no_trade" || state === "verified_trade" && p.kind === "verified_no_trade") continue;
          if (typeof a.payload_utf8 !== "string" || typeof a.contract_utf8 !== "string" || await sha(a.payload_utf8) !== p.payload_sha256 || await sha(a.contract_utf8) !== p.contract_sha256 || a.window_verified !== true) continue;
          if (state === "verified_trade") {
            const r = s.row_ts === null ? undefined : rows.get(s.row_ts);
            const o = r?.o, h = r?.h, l = r?.l, c = r?.c, v = r?.v;
            if (typeof o !== "number" || !Number.isFinite(o) || o <= 0 ||
              typeof h !== "number" || !Number.isFinite(h) || h <= 0 ||
              typeof l !== "number" || !Number.isFinite(l) || l <= 0 ||
              typeof c !== "number" || !Number.isFinite(c) || c <= 0 ||
              typeof v !== "number" || !Number.isFinite(v) || v < 0 ||
              h < Math.max(o, c, l) || l > Math.min(o, c, h)) continue;
            if (!same(a.rows, [r])) continue;
          }
          if (state === "verified_no_trade" && [...rows.values()].some(r => typeof r.ts === "number" && r.ts >= s.ts && (s.ts_end === s.ts ? r.ts === s.ts : r.ts < s.ts_end) && typeof r.v === "number" && Number.isFinite(r.v) && r.v > 0)) { state = "conflict"; break; }
          verified = true;
        }
        if (!verified && state !== "conflict") state = "unverified";
      }
      states.push({ slot_id: s.slot_id, state });
    }
    let prefix: number | null = null; let next = id.from_ts;
    for (const s of [...e.slots].sort((a, b) => a.ts - b.ts)) {
      const state = states.find(x => x.slot_id === s.slot_id)!.state;
      if (s.ts !== next || !["verified_trade", "verified_no_trade"].includes(state)) break;
      next = s.ts_end; prefix = next;
    }
    const complete = e.status !== "conflict" && !states.some(x => x.state === "conflict") && e.slots.length > 0 && next === id.to_ts && states.every(x => ["verified_trade", "verified_no_trade"].includes(x.state)) && !e.truncated;
    const conflict = e.status === "conflict" || states.some(x => x.state === "conflict");
    const status = conflict ? "conflict" : complete ? "available" : states.some(x => ["verified_trade", "verified_no_trade"].includes(x.state)) ? "partial" : "unavailable";
    return { status, reason: complete ? null : conflict ? "conflicting_evidence" : e.reason ?? "evidence_not_available", slots: states, window_complete: complete, verified_prefix_end_ts: prefix, evidence: e };
  }
  /** Unknown producer refuses unavailable required context instead of inventing
   * generations. Route-level propagation of this error is a later adapter gate. */
  async unknown(input: Obj): Promise<{ error: string | null; evidence: Obj | null }> {
    for (const key of ["response", "calendar", "slot_contract", "policy"]) if (!object(input.generation) || typeof input.generation[key] !== "string" || !input.generation[key]) return { error: `generation_unavailable:${key}`, evidence: null };
    const e = { schema_version: 1, capabilities: [], status: "unavailable", reason: input.reason ?? "evidence_not_available", identity: input.identity, as_of_ts: input.as_of_ts, data_as_of_ts: null, fetched_at_ts: input.fetched_at_ts ?? null, fresh_until_ts: null, retry_after_ts: null, generation: input.generation, observation: null, fetch: input.fetch, slots: [], proofs: [], coverage: { window_complete: false, verified_prefix_end_ts: null }, truncated: false, next_from_ts: null };
    const decoded = await this.decode(JSON.stringify(e), { identity: e.identity as Obj, generation: e.generation as Obj });
    return decoded.evidence ? { error: null, evidence: e } : { error: "invalid_producer_context", evidence: null };
  }
}
