import type { IntradayCarrier } from "./intraday-http";
import { decodeAftermarketSupport, type AftermarketSupport } from "./aftermarket-support";
import { decodePersistenceCoverage, type PersistenceCoverage } from "./n7s9-lrh";
/** U11 strict reader for the server's KR day, slots and evidence. Old recent-N
 * replies cannot be promoted by a browser date filter or a guessed timetable.
 * Epochs and coverage must also agree with that server day and its slots;
 * validating each field independently admitted yesterday's complete curve. */
export type TodaySlot = {
  ts: number; ts_end: number; settled_at: number;
  kind: "Full" | { Partial: { covered_seconds: number; window_ref: string } } | { SinglePrint: { window_ref: string } };
  provenance: { venue: "krx" | "nxt"; window_ref: string; emission: "Continuous" | "SinglePrintAtBoundary"; provider: string | null }[];
  provider_partial_policies: Record<string, "Required" | "OptionalOrMerged">;
};
export type TodayMinuteResponse = IntradayCarrier & {
  persistenceCoverage: PersistenceCoverage;
  schema_version: 1; mode: "today"; symbol: string; market_session: "J" | "NX" | "UN";
  venue: "krx" | "nxt" | "unified"; period: "3m"; trading_date: string; timezone: "Asia/Seoul";
  as_of: string; data_as_of: string | null;
  window: { start_ts: number | null; end_ts: number | null };
  calendar_state: "KnownOpen" | "KnownClosed" | "Unknown";
  calendar_basis: "confirmed" | "rule_projected" | "mixed" | null;
  calendar_proof: { candle_slot_contract_sha256: string; provider_fixture_sha256: string; proof_id: string; dates: unknown[] } | null;
  calendar_axes: { venue: "krx" | "nxt"; state: "KnownOpen" | "KnownClosed" | "Unknown"; basis: "confirmed" | "rule_projected" | "unverified" | null; proof_id: string | null; boundary_proof_id: string | null }[];
  candle_slot_contract_sha256: string | null;
  source_generation: Record<"store" | "provider" | "feed", { venue: string; generation_id: string | null }[]>;
  expected_slots: TodaySlot[]; source_slots: TodaySlot[];
  execution_windows: { venue: string; window_ref: string; start_ts: number; end_ts: number; emission: "Continuous" | "SinglePrintAtBoundary" }[];
  candles: { ts: number; o: number; h: number; l: number; c: number; v: number; finality: "final" | "forming" | "provisional"; capture_coverage: "complete" | "partial"; source: string; stale?: boolean; source_acquired_at?: string | null }[];
  coverage_status: "complete" | "partial" | "unavailable"; day_final: boolean;
  coverage: { required_count: number; observed_count: number; missing_slots: { ts: number; reason: string }[]; rejected_rows: { ts: number; source: string; reason: string }[] };
  window_status: "available" | "before_open" | "closed_day" | "calendar_unavailable" | "no_data" | "partial" | "fetch_failed";
  empty_kind: string; empty_reason: string; error: string;
  current_bar_state: string; current_bar_ts: number | null; expected_bucket: number | null;
  retry_at?: string;
  provider_failure_reason?: string | null;
  provider_retry_after?: string | null;
  provider_prefix_retry_after?: string | null;
  provider_missing_range?: { start_ts: number; end_ts_exclusive: number } | null;
  feed_overlay_reason?: string;
  aftermarket_support: AftermarketSupport | null;
};
type Obj = Record<string, unknown>;
function obj(v: unknown): v is Obj { return v !== null && typeof v === "object" && !Array.isArray(v); }
function integer(v: unknown): v is number { return typeof v === "number" && Number.isSafeInteger(v); }
function text(v: unknown): v is string { return typeof v === "string"; }
function nonempty(v: unknown): v is string { return text(v) && v.length > 0; }
function en(v: unknown, ...values: unknown[]) { return values.includes(v); }
function fields(v: Obj, names: string[]) { return names.every((k) => Object.hasOwn(v,k)); }
function hash(v: unknown) { return text(v) && /^[a-f0-9]{64}$/.test(v); }
function utc(v: unknown): v is string { return text(v) && /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z$/.test(v) && Number.isFinite(Date.parse(v)); }
function acquiredAt(v: unknown): v is string { return text(v) && /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|\+00:00)$/.test(v) && Number.isFinite(Date.parse(v)); }
function slot(v: unknown): v is TodaySlot {
  if (!obj(v) || !fields(v,["ts","ts_end","settled_at","kind","provenance","provider_partial_policies"]) || !integer(v.ts) || v.ts<=0 || !integer(v.ts_end) || v.ts_end<v.ts || !integer(v.settled_at) || v.settled_at<v.ts_end || !Array.isArray(v.provenance) || !v.provenance.length || !obj(v.provider_partial_policies)) return false;
  if (!v.provenance.every((p)=>obj(p)&&fields(p,["venue","window_ref","emission","provider"])&&en(p.venue,"krx","nxt")&&nonempty(p.window_ref)&&en(p.emission,"Continuous","SinglePrintAtBoundary")&&(p.provider===null||nonempty(p.provider))) || !Object.values(v.provider_partial_policies).every((p)=>en(p,"Required","OptionalOrMerged"))) return false;
  if (v.kind==="Full") return v.ts_end>v.ts;
  if (!obj(v.kind) || Object.keys(v.kind).length!==1) return false;
  const p=v.kind.Partial, s=v.kind.SinglePrint;
  return obj(p) && integer(p.covered_seconds) && p.covered_seconds>0 && nonempty(p.window_ref)
    || obj(s) && nonempty(s.window_ref) && v.ts_end===v.ts;
}
export function todayActualStart(slot: TodaySlot, windows: TodayMinuteResponse["execution_windows"]): number {
  if (typeof slot.kind==="object" && "SinglePrint" in slot.kind) return slot.ts_end;
  const starts=windows.filter((w)=>w.emission==="Continuous"&&w.start_ts<slot.ts_end&&w.end_ts>slot.ts).map((w)=>Math.max(slot.ts,w.start_ts));
  return starts.length ? Math.min(...starts) : slot.ts;
}
export function decodeTodayMinute(value: unknown, symbol: string, market: "J"|"NX"|"UN"): TodayMinuteResponse {
  const bad=()=>{throw new Error("당일 3분봉 계약을 확인할 수 없습니다");};
  if (!obj(value)) return bad();
  const v=value;
  if (!fields(v,["schema_version","mode","symbol","market_session","venue","period","trading_date","timezone","as_of","data_as_of","window","calendar_state","calendar_basis","calendar_proof","calendar_axes","candle_slot_contract_sha256","source_generation","expected_slots","source_slots","execution_windows","candles","coverage_status","day_final","coverage","window_status","empty_kind","empty_reason","error","current_bar_state","current_bar_ts","expected_bucket"])) return bad();
  if(v.schema_version!==1||v.mode!=="today"||v.symbol!==symbol||v.market_session!==market||v.venue!==({J:"krx",NX:"nxt",UN:"unified"}[market])||v.period!=="3m"||v.timezone!=="Asia/Seoul"||!utc(v.as_of)||v.trading_date!==new Date(Date.parse(v.as_of)+9*3600000).toISOString().slice(0,10)||!(v.data_as_of===null||utc(v.data_as_of)&&Date.parse(v.data_as_of)<=Date.parse(v.as_of)))return bad();
  if(!en(v.calendar_state,"KnownOpen","KnownClosed","Unknown")||!en(v.calendar_basis,null,"confirmed","rule_projected","mixed")||!obj(v.window)||!fields(v.window,["start_ts","end_ts"]))return bad();
  if(v.calendar_state==="KnownOpen") {if(!integer(v.window.start_ts)||!integer(v.window.end_ts)||v.window.start_ts>v.window.end_ts||!hash(v.candle_slot_contract_sha256)||v.calendar_basis===null||v.calendar_proof===null)return bad();}
  else if(v.window.start_ts!==null||v.window.end_ts!==null)return bad();
  if(v.candle_slot_contract_sha256!==null&&!hash(v.candle_slot_contract_sha256))return bad();
  if(v.calendar_proof!==null&&(!obj(v.calendar_proof)||!fields(v.calendar_proof,["candle_slot_contract_sha256","provider_fixture_sha256","proof_id","dates"])||!hash(v.calendar_proof.candle_slot_contract_sha256)||!hash(v.calendar_proof.provider_fixture_sha256)||!hash(v.calendar_proof.proof_id)||!Array.isArray(v.calendar_proof.dates)))return bad();
  const axes=market==="UN"?["krx","nxt"]:[v.venue];
  if(!Array.isArray(v.calendar_axes)||v.calendar_axes.length!==axes.length||!v.calendar_axes.every((a,i)=>obj(a)&&fields(a,["venue","state","basis","proof_id","boundary_proof_id"])&&a.venue===axes[i]&&en(a.state,"KnownOpen","KnownClosed","Unknown")&&en(a.basis,null,"confirmed","rule_projected","unverified")&&(a.proof_id===null||nonempty(a.proof_id))&&(a.boundary_proof_id===null||nonempty(a.boundary_proof_id))))return bad();
  if(!obj(v.source_generation)||!["store","provider","feed"].every((k)=>Array.isArray((v.source_generation as Obj)[k])&&((v.source_generation as Obj)[k] as unknown[]).every((g)=>obj(g)&&fields(g,["venue","generation_id"])&&g.venue===v.venue&&(g.generation_id===null||nonempty(g.generation_id)))))return bad();
  for(const k of ["expected_slots","source_slots"]) {const a=v[k];if(!Array.isArray(a)||!a.every((s,i)=>slot(s)&&(i===0||a[i-1].ts<s.ts)))return bad();}
  if(!Array.isArray(v.execution_windows)||!v.execution_windows.every((w)=>obj(w)&&fields(w,["venue","window_ref","start_ts","end_ts","emission"])&&en(w.venue,"krx","nxt")&&nonempty(w.window_ref)&&integer(w.start_ts)&&integer(w.end_ts)&&w.end_ts>=w.start_ts&&en(w.emission,"Continuous","SinglePrintAtBoundary")))return bad();
  if(!en(v.coverage_status,"complete","partial","unavailable")||typeof v.day_final!=="boolean"||!en(v.window_status,"available","before_open","closed_day","calendar_unavailable","no_data","partial","fetch_failed")||!obj(v.coverage))return bad();
  for(const k of ["retry_at","provider_retry_after","provider_prefix_retry_after"]){const x=v[k];if(x!==undefined&&x!==null&&(!text(x)||!Number.isFinite(Date.parse(x))))return bad();}
  if(v.provider_failure_reason!==undefined&&v.provider_failure_reason!==null&&!text(v.provider_failure_reason))return bad();
  if(v.provider_missing_range!==undefined&&v.provider_missing_range!==null&&(!obj(v.provider_missing_range)||!integer(v.provider_missing_range.start_ts)||!integer(v.provider_missing_range.end_ts_exclusive)||v.provider_missing_range.end_ts_exclusive<=v.provider_missing_range.start_ts))return bad();
  const coverage=v.coverage;
  if(!integer(coverage.required_count)||coverage.required_count<0||!integer(coverage.observed_count)||coverage.observed_count<0||coverage.observed_count>coverage.required_count||!Array.isArray(coverage.missing_slots)||!coverage.missing_slots.every((m)=>obj(m)&&integer(m.ts)&&nonempty(m.reason))||!Array.isArray(coverage.rejected_rows)||!coverage.rejected_rows.every((r)=>obj(r)&&integer(r.ts)&&text(r.source)&&nonempty(r.reason)))return bad();
  const dto={
    ...v,
    aftermarket_support: decodeAftermarketSupport(v.aftermarket_support),
    persistenceCoverage: decodePersistenceCoverage(v.persistence_coverage, {
      asset: "equity_kr", market: "kr", venue: ({J:"krx",NX:"nxt",UN:"unified"} as const)[market], symbol, timeframe: "3m", market_timezone: "Asia/Seoul",
    }),
  } as unknown as TodayMinuteResponse;
  if(!Array.isArray(v.candles)||!v.candles.every((c,i)=>{
    if(!obj(c)||!fields(c,["ts","o","h","l","c","v","finality","capture_coverage","source"])||!integer(c.ts)||![c.o,c.h,c.l,c.c,c.v].every((n)=>typeof n==="number"&&Number.isFinite(n))||!nonempty(c.source)||!en(c.finality,"final","forming","provisional")||!en(c.capture_coverage,"complete","partial")||("stale" in c && typeof c.stale!=="boolean")||("source_acquired_at" in c && c.source_acquired_at!==null && !acquiredAt(c.source_acquired_at)))return false;
    const row=c as TodayMinuteResponse["candles"][number], s=dto.expected_slots.find((s)=>s.ts===row.ts);
    return !!s&&row.o>0&&row.l>0&&row.h>=Math.max(row.o,row.c)&&row.l<=Math.min(row.o,row.c)&&row.v>=0&&(i===0||dto.candles[i-1].ts<row.ts)&&todayActualStart(s,dto.execution_windows)<=Date.parse(dto.as_of)/1000&&(row.finality!=="final"||s.settled_at<=Date.parse(dto.as_of)/1000&&row.capture_coverage==="complete");
  })||![v.empty_kind,v.empty_reason,v.error,v.current_bar_state].every(text)||![v.current_bar_ts,v.expected_bucket].every((t)=>t===null||integer(t)))return bad();
  if (!todayContractConsistent(dto)) return bad();
  return dto;
}

function todayContractConsistent(v: TodayMinuteResponse): boolean {
  const dayStart=Date.parse(`${v.trading_date}T00:00:00+09:00`)/1000;
  const dayEnd=dayStart+86400, asOf=Date.parse(v.as_of)/1000;
  const inDay=(ts:number)=>ts>=dayStart&&ts<dayEnd;
  if(v.calendar_proof!==null&&(v.calendar_proof.candle_slot_contract_sha256!==v.candle_slot_contract_sha256||!v.calendar_proof.dates.every(d=>obj(d)&&d.market==="kr"&&d.date===v.trading_date&&en(d.venue,"krx","nxt"))))return false;
  if (v.data_as_of!==null&&!inDay(Date.parse(v.data_as_of)/1000)) return false;
  if (v.calendar_state!=="KnownOpen") {
    if(v.expected_slots.length||v.source_slots.length||v.execution_windows.length||v.candles.length) return false;
  } else {
    if(!inDay(v.window.start_ts!)||!inDay(v.window.end_ts!)||!v.execution_windows.length) return false;
    if(v.window.start_ts!==Math.min(...v.execution_windows.map(w=>w.start_ts))||v.window.end_ts!==Math.max(...v.execution_windows.map(w=>w.end_ts)))return false;
  }
  for(const s of [...v.expected_slots,...v.source_slots]) {
    if(![s.ts,s.ts_end,s.settled_at].every(inDay)||s.ts_end>v.window.end_ts!||todayActualStart(s,v.execution_windows)<v.window.start_ts!)return false;
  }
  if(!v.execution_windows.every(w=>inDay(w.start_ts)&&inDay(w.end_ts)))return false;
  const bars=new Map(v.candles.map(c=>[c.ts,c]));
  const missing=new Map(v.coverage.missing_slots.map(m=>[m.ts,m]));
  if(missing.size!==v.coverage.missing_slots.length)return false;
  let required=0,observed=0;
  const expectedMissing=new Set<number>();
  for(const s of v.expected_slots) {
    const c=bars.get(s.ts);
    if(s.settled_at<=asOf) {
      required++;
      if(c?.capture_coverage==="complete"&&c.finality==="final")observed++;
      else expectedMissing.add(s.ts);
    } else if(todayActualStart(s,v.execution_windows)<=asOf&&c?.capture_coverage!=="complete")expectedMissing.add(s.ts);
  }
  if(required!==v.coverage.required_count||observed!==v.coverage.observed_count||expectedMissing.size!==missing.size||[...expectedMissing].some(ts=>!missing.has(ts)))return false;
  if(v.coverage_status==="complete"&&(v.calendar_state!=="KnownOpen"||v.window_status!=="available"||!v.candles.length||missing.size||v.coverage.rejected_rows.length||required!==observed))return false;
  if(v.window_status==="available"&&v.coverage_status!=="complete")return false;
  if(v.day_final&&(v.coverage_status!=="complete"||v.window.end_ts===null||v.window.end_ts>asOf||v.expected_slots.some(s=>s.settled_at>asOf)))return false;
  if(["before_open","closed_day","calendar_unavailable"].includes(v.window_status)&&(v.coverage_status!=="unavailable"||v.day_final||v.candles.length))return false;
  // N17 only withdraws current authority; the structural proof above still applies.
  const delivery=v.intradayEvidence;
  if(delivery?.verdict.status==="unavailable" && delivery.verdict.reason==="cache_authority_expired" && delivery.producerReason==="cache_authority_expired") {
    return v.current_bar_state==="missing_retryable" && v.current_bar_ts===null && v.expected_bucket===null && !v.day_final && (v.candles.length>0 ? v.coverage_status==="partial"&&v.window_status==="partial" : v.coverage_status==="unavailable"&&["no_data","fetch_failed"].includes(v.window_status));
  }
  const current=v.expected_slots.find(s=>todayActualStart(s,v.execution_windows)<=asOf&&asOf<s.ts_end);
  return v.expected_bucket===(current?.ts??null)&&v.current_bar_ts===(current&&bars.has(current.ts)?current.ts:null)&&v.current_bar_state===(!current?"not_expected":bars.has(current.ts)?"present":"missing_retryable");
}
