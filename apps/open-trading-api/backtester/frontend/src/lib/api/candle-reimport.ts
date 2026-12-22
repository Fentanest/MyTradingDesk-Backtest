/** Existing U10/U30 operator contracts. Tokens never leave call arguments. */
import { safeRandomUUID, sha256Hex } from "@/lib/safe-crypto";
import { apiGet, apiPost } from "./client";
import { opsAuthHeaders, withOpsSession } from "./ops-session";
import { issueOperatorChallenge, type OperatorBinding } from "./system-status";
import { stablePresentationPerfNow } from "./ingestion-stability";
export type ReimportFamily = "reimport" | "period-reset";
export type ReimportCoordinate = { venue: string; period: string; code: string; start: string; target: string };
export type MaintenanceRun = {
  run_id: string; coordinate_count: number; artifact_sha256?: string | null;
  inspecting?: boolean; applying: boolean; stop_requested?: boolean; stopped?: boolean;
  inspection_result?: string | { inspection: string }; application_result?: string | { application: string };
  eligible_count?: number; ineligible_count?: number; applied_count?: number; settled_count: number;
  failed_count?: number; permanent_failure_count?: number; unreceived_count?: number; unsettled_count: number; calls?: number | null;
  coordinates?: string[]; target_coordinates?: ReimportCoordinate[]; inspected_count?: number; coordinate_failures?: ReimportFailure[];
};
export type ReimportFailure = { coordinate: ReimportCoordinate; reason: string; permanent_failure?: boolean };
export type Collectors = { paused: boolean; drained: boolean; maintenance: boolean; observed_at: string };
const auth = (token: string) => ({ headers: opsAuthHeaders(token) });
const root = "/api/system/ops/candle-ingestion";
const object = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);
const count = (v: unknown) => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
export const resetPath = (c: ReimportCoordinate) => `candle-store/${c.venue}/${c.period}/${c.code}.csv`;
export function decodeMaintenanceRun(raw: unknown): MaintenanceRun {
  if (!object(raw) || typeof raw.run_id !== "string" || !/^[\w-]{1,128}$/.test(raw.run_id) || !count(raw.coordinate_count) || !count(raw.settled_count) || !count(raw.unsettled_count) || typeof raw.applying !== "boolean") throw new Error("maintenance_protocol_error");
  if (raw.artifact_sha256 != null && (typeof raw.artifact_sha256 !== "string" || !/^[a-f0-9]{64}$/.test(raw.artifact_sha256))) throw new Error("maintenance_protocol_error");
  for (const key of ["eligible_count", "ineligible_count", "applied_count", "failed_count", "permanent_failure_count", "unreceived_count"]) if (raw[key] !== undefined && !count(raw[key])) throw new Error("maintenance_protocol_error");
  for (const key of ["inspecting", "stop_requested", "stopped"]) if (raw[key] !== undefined && typeof raw[key] !== "boolean") throw new Error("maintenance_protocol_error");
  for (const [key, field] of [["inspection_result", "inspection"], ["application_result", "application"]]) {
    const saved=raw[key]; const phase=typeof saved === "string" ? saved : object(saved) ? saved[field] : null;
    if (saved != null && !["accepted", "complete", "applying", "failed", "stopped", "interrupted"].includes(String(phase))) throw new Error("maintenance_protocol_error");
  }
  if (raw.target_coordinates !== undefined && (!Array.isArray(raw.target_coordinates) || !raw.target_coordinates.every(c => object(c) && ["venue", "period", "code", "start", "target"].every(k => typeof c[k] === "string")))) throw new Error("maintenance_protocol_error");
  if (raw.coordinates !== undefined && (!Array.isArray(raw.coordinates) || !raw.coordinates.every(c => typeof c === "string"))) throw new Error("maintenance_protocol_error");
  if (raw.coordinate_failures !== undefined && (!Array.isArray(raw.coordinate_failures) || !raw.coordinate_failures.every(f => object(f) && typeof f.reason === "string"
      && (f.permanent_failure === undefined || typeof f.permanent_failure === "boolean")
      && object(f.coordinate) && ["venue", "period", "code", "start", "target"].every(k => typeof (f.coordinate as Record<string, unknown>)[k] === "string")))) throw new Error("maintenance_protocol_error");
  return raw as unknown as MaintenanceRun;
}
export async function getMaintenanceRuns(family: ReimportFamily, token: string = "", signal?: AbortSignal): Promise<MaintenanceRun[]> {
  return withOpsSession(async () => {
    const raw = await apiGet<unknown>(`${root}/${family}/status`, { ...auth(token), signal });
    if (!object(raw) || !Array.isArray(raw.runs)) throw new Error("maintenance_protocol_error");
    if (family === "reimport" && raw.runs.some(r => !object(r) || !Array.isArray(r.coordinate_failures))) throw new Error("maintenance_protocol_error");
    return raw.runs.map(decodeMaintenanceRun);
  }, token);
}
export async function getMaintenanceRun(family: ReimportFamily, id: string, token: string = "", signal?: AbortSignal) {
  return withOpsSession(async () => {
    const result = decodeMaintenanceRun(await apiGet<unknown>(`${root}/${family}/${encodeURIComponent(id)}`, { ...auth(token), signal }));
    if (result.run_id !== id) throw new Error("maintenance_identity_changed");
    return result;
  }, token);
}
export async function getCollectors(token: string = "", signal?: AbortSignal): Promise<Collectors> {
  return withOpsSession(async () => {
    const raw = await apiGet<unknown>(`${root}/collectors/status`, { ...auth(token), signal });
    if (!object(raw) || typeof raw.paused !== "boolean" || typeof raw.drained !== "boolean" || typeof raw.maintenance !== "boolean" || typeof raw.observed_at !== "string") throw new Error("collector_protocol_error");
    return raw as unknown as Collectors;
  }, token);
}
function goJSON(value: unknown): string {
  return JSON.stringify(value).replace(/[<>&\u2028\u2029]/g, c => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
}
export async function maintenanceBinding(family: ReimportFamily, action: string, runID: string, hash: string, coordinates: ReimportCoordinate[], key: string) {
  const intent = family === "reimport"
    ? { run_id: runID, artifact_sha256: hash, coordinates: coordinates.map(c => ({ venue: c.venue, period: c.period, code: c.code, start: c.start, target: c.target })) }
    : { run_id: runID, artifact_sha256: hash, coordinates: coordinates.map(resetPath) };
  const digest = await sha256Hex(goJSON(intent));
  const binding: OperatorBinding = { operation_class: `ingestion_${family.replaceAll("-", "_")}_${action}`, scope: { request_id: `${family === "reimport" ? "reimport1" : "reset1"}:${digest}` }, idempotency_key: key };
  return { intent, binding };
}
export async function maintenanceAction(family: ReimportFamily, action: "inspect" | "apply" | "stop", token: string = "", runID = "", hash = "", coordinates: ReimportCoordinate[] = [], key = safeRandomUUID()) {
  return withOpsSession(async () => {
    const { intent, binding } = await maintenanceBinding(family, action, runID, hash, coordinates, key);
    const challenge = await issueOperatorChallenge(token, binding);
    return apiPost<{ run_id?: string; stop_requested?: boolean }>(`${root}/${family}/${action}`, { intent, challenge_id: challenge.challenge_id, idempotency_key: key }, auth(token));
  }, token);
}
export async function collectorAction(action: "drain" | "resume", token: string = "") {
  return withOpsSession(async () => {
    const key = safeRandomUUID();
    const binding: OperatorBinding = { operation_class: `ingestion_collectors_${action}`, scope: { request_id: "collectors" }, idempotency_key: key };
    const challenge = await issueOperatorChallenge(token, binding);
    return apiPost<Collectors>(`${root}/collectors/${action}`, { scope: binding.scope, challenge_id: challenge.challenge_id, idempotency_key: key }, auth(token));
  }, token);
}
export const reimportFamily = (period: string): ReimportFamily => period === "D" || period === "1m" ? "reimport" : "period-reset";
export function validateCoordinates(coordinates: ReimportCoordinate[]) {
  if (!coordinates.length || coordinates.length > 100) throw new Error("대상을 1~100개 선택해 주세요.");
  const keys = new Set<string>();
  for (const c of coordinates) {
    const index = c.venue === "index/krx";
    const us = c.venue === "us";
    if (!(us ? /^[A-Z0-9][A-Z0-9.\-]{0,15}$/.test(c.code) && !c.code.includes("..") : index ? ["001", "101", "301"].includes(c.code) : /^[A-Za-z0-9]{6}$/.test(c.code)) || !["krx", "nxt", "unified", "index/krx", "us"].includes(c.venue) || !(us ? ["1m", "D", "W", "M", "Y"] : ["D", "W", "M", "Y"]).includes(c.period)) throw new Error("지원되는 종목·시장·봉 주기를 선택해 주세요.");
    for (const date of [c.start, c.target]) {
      const iso = `${date.slice(0, 4)}-${date.slice(4, 6)}-${date.slice(6, 8)}`;
      if (!/^\d{8}$/.test(date) || !Number.isFinite(Date.parse(iso)) || new Date(iso).toISOString().slice(0, 10) !== iso) throw new Error("시작일과 마지막 기간을 확인해 주세요.");
      const d = new Date(`${iso}T00:00:00Z`);
      if (c.period === "W" && d.getUTCDay() !== 1 || c.period === "M" && d.getUTCDate() !== 1 || c.period === "Y" && date.slice(4) !== "0101") throw new Error("주봉은 월요일, 월봉은 1일, 연봉은 1월 1일로 입력해 주세요.");
    }
    if (c.start > c.target) throw new Error("시작일이 마지막 기간보다 늦습니다.");
    const key = resetPath(c);
    if (keys.has(key)) throw new Error("같은 대상이 중복되었습니다.");
    keys.add(key);
  }
}
export const REIMPORT_FRESHNESS_TTL_MS = 15_000;
export type ReimportPollClock = {
  data: unknown;
  failed: boolean;
  failureSincePerfMs: number | null;
  lastSuccessPerfMs: number | null;
};
export function evaluateReimportFreshness(input: {
  collectorsPoll: ReimportPollClock & { data: Collectors | null };
  runsPoll: ReimportPollClock;
  manual: readonly boolean[];
  livePerfNow: number;
}): {
  collectorsFresh: boolean;
  collectorsReadyFresh: boolean;
  runsFresh: boolean;
  runsReadyFresh: boolean;
  readyFresh: boolean;
  ready: boolean;
  initialLoadFailed: boolean;
} {
  const clock = (poll: ReimportPollClock) => {
    const pendingPerf = poll.failureSincePerfMs !== null && !poll.failed ? poll.failureSincePerfMs : null;
    const displayPerfNow = stablePresentationPerfNow(poll.lastSuccessPerfMs, pendingPerf, input.livePerfNow);
    const fresh = poll.data !== null && !poll.failed && poll.lastSuccessPerfMs !== null
      && displayPerfNow - poll.lastSuccessPerfMs < REIMPORT_FRESHNESS_TTL_MS;
    const readyFresh = poll.data !== null && !poll.failed && poll.failureSincePerfMs === null && poll.lastSuccessPerfMs !== null
      && input.livePerfNow - poll.lastSuccessPerfMs < REIMPORT_FRESHNESS_TTL_MS;
    return { fresh, readyFresh };
  };
  const collectors = clock(input.collectorsPoll);
  const runs = clock(input.runsPoll);
  const readyFresh = collectors.readyFresh && runs.readyFresh;
  return {
    collectorsFresh: collectors.fresh,
    collectorsReadyFresh: collectors.readyFresh,
    runsFresh: runs.fresh,
    runsReadyFresh: runs.readyFresh,
    readyFresh,
    ready: readyFresh && input.collectorsPoll.data?.drained === true && input.manual.every(Boolean),
    initialLoadFailed: input.collectorsPoll.failed && input.collectorsPoll.data === null && input.runsPoll.failed && input.runsPoll.data === null,
  };
}
export const phaseValue = (run: MaintenanceRun, phase: "inspection" | "application"): string => {
  const v = run[`${phase}_result`]; return typeof v === "string" ? v : v && (phase === "inspection" && "inspection" in v ? v.inspection : "application" in v ? v.application : "") || "";
};
export function matchingFailures(runs: MaintenanceRun[], identity: { venue: string; symbol: string; timeframe: string; bucket_id: string }) {
  // Only day-date rows can be linked to U10. Never attribute historical attempts to a current campaign.
  if (identity.timeframe !== "D" || !/^\d{4}-\d{2}-\d{2}$/.test(identity.bucket_id)) return [];
  const date = identity.bucket_id.replaceAll("-", "");
  return runs.flatMap(run => (run.coordinate_failures ?? []).filter(f => f.coordinate.venue === identity.venue && f.coordinate.code === identity.symbol && f.coordinate.period === identity.timeframe && f.coordinate.start <= date && f.coordinate.target >= date).map(f => ({ run_id: run.run_id, ...f })));
}
