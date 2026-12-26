/** Pure helpers for the bad-row screen so the stale-response / URL-scope / vanished-detail
 * rules can be tested without a DOM. */
import { getBadRows, type Filters, type ListPage, type PublicItem } from "./provider-bad-rows";

export function filtersFromSearch(search: string): Filters {
  const q = new URLSearchParams(search);
  const f: Filters = { market: q.get("market") === "us" ? "us" : "kr", status: q.get("status") ?? "detected_unhandled" };
  const seg = q.get("segment");
  if (seg === "needs" || seg === "auto" || seg === "done") f.segment = seg;
  for (const key of ["venue", "session", "symbol", "period", "violation_kind", "date_from", "date_to"] as const) { const v = q.get(key); if (v) f[key] = v; }
  return f;
}

/** A symbol from a result link seeds the search box; only an explicit clear widens the scope. */
export const symbolQueryFor = (filters: Filters) => filters.symbol ?? "";

/** Fetch bound to the requested filters: a response that arrives after cancel is never applied. */
export async function refreshList(filters: Filters, signal: AbortSignal, apply: (page: ListPage) => void): Promise<void> {
  const page = await getBadRows(filters, signal);
  if (signal.aborted) return;
  apply(page);
}

/** The open detail may leave the list (filtered out / paged away): then there is no target. */
export const resolveOpen = (list: ListPage | null, openId: string | null): PublicItem | null =>
  list && openId ? list.items.find(i => i.id === openId) ?? null : null;

/** Selections survive a refresh only if revision, raw hash and status are unchanged. */
export function keepSelection(prev: Record<string, PublicItem>, next: PublicItem[]): { kept: Record<string, PublicItem>; dropped: boolean } {
  const kept: Record<string, PublicItem> = {};
  for (const [id, old] of Object.entries(prev)) {
    const cur = next.find(i => i.id === id);
    if (cur && cur.revision === old.revision && cur.raw_row_sha256 === old.raw_row_sha256 && cur.status === old.status) kept[id] = cur;
  }
  return { kept, dropped: Object.keys(kept).length !== Object.keys(prev).length };
}
