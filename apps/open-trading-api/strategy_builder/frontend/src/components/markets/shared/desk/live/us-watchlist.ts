/** U7: list membership and quote availability have separate owners.
 * A failed/aborted older request cannot replace the last successful list.
 * Quote authority reuses the existing ET contract; request labels or receive
 * time alone cannot prove a trade's session/date. No new provider fallback.
 */
import { parseUsSessionCode, usSessionAt, usSessionFromLocal } from "../../us-session";
import type { SessionAuthority } from "@/lib/api/session-authority";
import type { DeskLiveAxis } from "./types";
import type { LsTickFrame } from "./stream";
export type UsListEntry = { symbol: string; name: string; exchange: string };
export type DeskListState = { state: "ready" | "empty" | "stale" | "error"; reason?: string };
export function createUsListLoader(fetcher: (signal?: AbortSignal) => Promise<UsListEntry[]>) {
  let cached: { at: number; entries: UsListEntry[] } | null = null;
  let generation = 0;
  return {
    peek: () => cached,
    async load(signal?: AbortSignal): Promise<{ entries?: UsListEntry[]; status: DeskListState }> {
      signal?.throwIfAborted();
      if (cached && Date.now() - cached.at < 300_000) return { entries: cached.entries, status: { state: cached.entries.length ? "ready" : "empty" } };
      const request = ++generation;
      try {
        const entries = await fetcher(signal);
        signal?.throwIfAborted();
        if (request !== generation) throw new DOMException("Superseded list request", "AbortError");
        cached = { at: Date.now(), entries };
        return { entries, status: { state: entries.length ? "ready" : "empty" } };
      } catch (error) {
        if (signal?.aborted || request !== generation || (error instanceof Error && error.name === "AbortError")) throw error;
        const detail = error instanceof Error ? error.message : "조회 실패";
        return { entries: cached?.entries, status: { state: cached ? "stale" : "error", reason: `구독 종목 목록 조회 실패${cached ? " — 마지막 성공 목록" : ""}: ${detail}` } };
      }
    },
  };
}
export function usCurrentQuoteAxis(
  frame: LsTickFrame,
  requested: string | undefined,
  authority: Readonly<SessionAuthority> | undefined,
): DeskLiveAxis | null {
  if (frame.tz !== "America/New_York") return null;
  const local = usSessionFromLocal(frame.date ?? "", frame.trade_time ?? "");
  const declared = parseUsSessionCode(frame.session_code ?? "");
  const selected = parseUsSessionCode(requested === "pre" ? "premarket" : requested ?? "");
  if (
    !authority || authority.state !== "open" || !authority.active_session || !authority.trading_date ||
    !local || !local.open || local.code === "closed" || !declared || declared !== local.code ||
    local.code !== authority.active_session || local.tradingDate !== authority.trading_date
  ) return null;
  // Reject impossible normalized calendar dates and source clocks beyond the
  // server sample. The server still owns the active session/date decision.
  const rawDate = (frame.date ?? "").replace(/[-/]/g, "");
  const authorityClock = usSessionAt(new Date(authority.as_of * 1000));
  if (
    local.etDate.replace(/-/g, "") !== rawDate ||
    `${local.etDate}T${local.etTime}` > `${authorityClock.etDate}T${authorityClock.etTime}`
  ) return null;
  if (selected && selected !== authority.active_session) return null;
  return local.code;
}

/** Already validated stream samples still lose current status with authority. */
export function usQuoteSampleCurrent(
  sample: { axis: DeskLiveAxis | null; tradingDate: string | null } | undefined,
  requested: string | undefined,
  authority: Readonly<SessionAuthority> | undefined,
): boolean {
  if (!sample || !authority || authority.state !== "open" || !authority.active_session || !authority.trading_date) return false;
  const selected = parseUsSessionCode(requested === "pre" ? "premarket" : requested ?? "");
  return sample.axis === authority.active_session && sample.tradingDate === authority.trading_date &&
    (!selected || selected === authority.active_session);
}
