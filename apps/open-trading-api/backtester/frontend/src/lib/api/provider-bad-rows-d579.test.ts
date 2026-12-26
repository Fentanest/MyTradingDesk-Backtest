import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  badRowQuery,
  changeBadRowsInChunks,
  getBadRowSummary,
  getOldUnhandledCount,
  type BadRowChunkProgress,
  type Selection,
} from "./provider-bad-rows";
import { filtersFromSearch } from "./provider-bad-rows-view";
import { DataStatusTabs } from "../../components/markets/DataStatusTabs";
import { StoredDataView } from "../../components/markets/StoredDataView";
import { TimeframeProgressTable } from "../../components/markets/TimeframeProgressTable";

const readMarket = (name: string) =>
  fs.readFileSync(new URL(`../../components/markets/${name}`, import.meta.url), "utf8");

function summaryPayload(over: Record<string, unknown> = {}) {
  return {
    schema_version: 2,
    revision: 1,
    approval_revision: 1,
    checked_at: "2026-12-27T00:00:00Z",
    unhandled_count: 10,
    approved_excluded_count: 2,
    resolved_count: 3,
    old_unhandled_count: 4,
    unhandled_gap_count: 4,
    approved_excluded_gap_count: 2,
    unknown_gap_count: 0,
    refetch: {
      connected: true,
      worker_active: true,
      worker_status: "idle",
      last_tick_at: "2026-12-27T00:00:00Z",
      last_attempt_at: null,
      last_completed_at: null,
      last_failure_at: null,
      last_failure: null,
      due_count: 0,
      queued_count: 0,
      running_count: 0,
      delayed_count: 0,
      failure_count: 0,
    },
    ...over,
  };
}

test("BB-FE-014/BB-BT-UI-002: badRowQuery passes segment, filtersFromSearch parses segment, getBadRowSummary strips segment", async () => {
  assert.equal(badRowQuery({ market: "kr", segment: "needs", page: 1 }), "market=kr&segment=needs");
  assert.equal(badRowQuery({ market: "us", segment: "auto", page: 2 }), "market=us&segment=auto&page=2");
  assert.equal(badRowQuery({ market: "kr", segment: "done" }), "market=kr&segment=done");

  assert.equal(filtersFromSearch("?market=us&segment=auto").segment, "auto");
  assert.equal(filtersFromSearch("?market=kr&segment=done").segment, "done");
  assert.equal(filtersFromSearch("?market=kr&segment=invalid").segment, undefined);

  const original = globalThis.fetch;
  const seenUrls: URL[] = [];
  globalThis.fetch = async (input) => {
    seenUrls.push(new URL(String(input), "http://localhost"));
    return Response.json(summaryPayload());
  };
  try {
    await getBadRowSummary({ market: "kr", segment: "needs", page: 3 });
    assert.equal(seenUrls.length, 1);
    assert.equal(seenUrls[0].pathname, "/api/candles/provider-bad-rows/summary");
    assert.equal(seenUrls[0].searchParams.get("market"), "kr");
    assert.equal(seenUrls[0].searchParams.get("segment"), null);
    assert.equal(seenUrls[0].searchParams.get("page"), null);
  } finally {
    globalThis.fetch = original;
  }
});

test("BB-FE-014: changeBadRowsInChunks reports completedIds and completedChunks on partial failure", async () => {
  const original = globalThis.fetch;
  let mutateCalls = 0;
  globalThis.fetch = async (input) => {
    const url = new URL(String(input), "http://localhost");
    if (url.pathname.endsWith("/api/system/ops/challenges")) {
      return Response.json({ challenge_id: `ch-${mutateCalls + 1}`, expires_at: "2026-12-27T01:00:00Z", ttl_seconds: 60 });
    }
    mutateCalls += 1;
    if (mutateCalls === 2) {
      return new Response(JSON.stringify({ error: { code: "conflict", message: "conflict" } }), { status: 409, headers: { "Content-Type": "application/json" } });
    }
    return Response.json({ status: "success", revision: 2, approval_revision: 2, items: [], request_id: `req-${mutateCalls}` });
  };
  try {
    const items: Selection[] = Array.from({ length: 25 }, (_, i) => ({
      id: `id-${String(i + 1).padStart(2, "0")}`,
      revision: 1,
      raw_row_sha256: `hash-${i + 1}`,
    }));
    const snapshots: BadRowChunkProgress[] = [];
    await assert.rejects(
      () => changeBadRowsInChunks("approve", "tok", items, "사유", "k-partial", p => snapshots.push(p)),
      (err: unknown) => (err as { statusCode?: number }).statusCode === 409,
    );
    const last = snapshots[snapshots.length - 1];
    assert.equal(last.completedChunks, 1);
    assert.equal(last.totalChunks, 2);
    assert.equal(last.processedItems, 20);
    assert.equal(last.failedChunk, 2);
    assert.equal(last.completedIds?.length, 20);
    assert.equal(last.completedIds?.[0], "id-01");
    assert.equal(last.completedIds?.[19], "id-20");
  } finally {
    globalThis.fetch = original;
  }
});

test("BB-BT-UI-009: getOldUnhandledCount sums KR+US old_unhandled_count and returns undefined on failure", async () => {
  const original = globalThis.fetch;
  globalThis.fetch = async (input) => {
    const url = new URL(String(input), "http://localhost");
    const market = url.searchParams.get("market");
    return Response.json(summaryPayload({ old_unhandled_count: market === "kr" ? 7 : 5 }));
  };
  try {
    assert.equal(await getOldUnhandledCount(), 12);
  } finally {
    globalThis.fetch = original;
  }

  globalThis.fetch = async () => new Response("err", { status: 503 });
  try {
    assert.equal(await getOldUnhandledCount(), undefined);
  } finally {
    globalThis.fetch = original;
  }

  for (const active of ["overview", "bad-rows", "reimport"] as const) {
    const html = renderToStaticMarkup(React.createElement(DataStatusTabs, { active, badRowsCount: 12 }));
    assert.match(html, /오류·빈 봉 12/);
  }
  const tabsSource = readMarket("DataStatusTabs.tsx");
  assert.match(tabsSource, /getOldUnhandledCount/);
});

test("BB-FE-014/BB-BT-UI-002/BB-BT-UI-009/BB-BT-UI-018/BB-FE-044: ProviderBadRowsPanel source invariants", () => {
  const src = readMarket("ProviderBadRowsPanel.tsx");
  // Server-side segment filter, no client-side post-filtering
  assert.match(src, /const requestFilters: Filters = useMemo\(\(\) => \(\{\s*\.\.\.filters,\s*segment,/);
  assert.ok(!src.includes(".filter(item => badRowSegmentOf(item) === segment)"));
  assert.match(src, /const visibleItems = list\?\.items \?\? \[\];/);
  assert.match(src, /오류·빈 봉 \{list\.total\.toLocaleString\("ko-KR"\)\}건/);
  // Backwards-compatible exports retained
  assert.match(src, /export function badRowSegmentOf/);
  assert.match(src, /export type \{ BadRowSegment \}/);
  // setMarket resets market-dependent filters and openId
  assert.match(src, /symbol: undefined, venue: undefined, session: undefined, period: undefined, page: 1/);
  assert.match(src, /setOpenId\(null\)/);
  // changeSegment resets page: 1
  assert.match(src, /function changeSegment[\s\S]*?page: 1/);
  // Partial chunk failure recovery
  assert.match(src, /\(failedProgress\?\.completedChunks \?\? 0\) > 0/);
  assert.match(src, /failedProgress\?\.completedIds/);
  // Checkbox hit area wrapper (BB-BT-UI-018)
  assert.match(src, /<label className="mr-checkbox-hit"><input type="checkbox"/);
  // No impure setConfirm inside setSelected updater
  assert.ok(!/setSelected\([^)]*=>[\s\S]{0,120}setConfirm\(null\)/.test(src));
  // DetailPanel abort guards and split dErr / hErr
  assert.match(src, /const \[dErr, setDErr\] = useState\(""\); const \[hErr, setHErr\] = useState\(""\);/);
  assert.match(src, /getBadRowNeighbors\(item\.id, signal\)\.then\(n => \{ if \(!signal\.aborted\) setNeighbors\(n\); \}\)/);
  assert.match(src, /getBadRowDetail\(item\.id, "", signal\)\.then\(d => \{ if \(!signal\.aborted\) \{ setDetail\(d\); setDErr\(""\); \} \}\)/);
  assert.match(src, /getBadRowHistory\(item\.id, "", signal\)\.then\(r => \{ if \(!signal\.aborted\) \{ setHistory\(r\.events\); setHErr\(""\); \} \}\)/);
  // Unified KR+US badge and summary math
  assert.match(src, /getOldUnhandledCount/);
  assert.match(src, /summary\.unhandled_count \+ summary\.approved_excluded_count \+ summary\.resolved_count/);
});

test("BB-FE-017/BB-FE-044: CoordinateIssuesPanel disables controls while busy, uses mountedRef+revision, fixes ARIA", () => {
  const src = readMarket("CoordinateIssuesPanel.tsx");
  assert.match(src, /mountedRef/);
  assert.match(src, /setRevision\(v => v \+ 1\)/);
  assert.ok(!src.includes("void load(cur.current)"));
  assert.match(src, /role="tab" aria-selected=\{owner === value\} disabled=\{busy\}/);
  assert.match(src, /disabled=\{busy \|\| loading \|\| trail\.length === 0\}/);
  assert.match(src, /disabled=\{busy \|\| loading \|\| !page\?\.next_cursor\}/);
});

test("BB-FE-021/BB-FE-039/BB-FE-044: CandleIngestionPanel, ManualIngestionPanel, CandleReimportPanel guards", () => {
  const ingestion = readMarket("CandleIngestionPanel.tsx");
  assert.match(ingestion, /summarySeqRef/);
  assert.match(ingestion, /collectorsSeqRef/);
  assert.match(ingestion, /\{manualOpen \? <div className="mr-details-body">/);
  assert.match(ingestion, /\{drillOpen \? <div className="mr-details-body">/);
  assert.match(ingestion, /disabled=\{retryBusy !== "" \|\| Boolean\(activeRetry\)\}/);

  const manual = readMarket("ManualIngestionPanel.tsx");
  assert.match(manual, /runLockRef/);
  assert.match(manual, /if \(runLockRef\.current\) return;/);
  assert.match(manual, /role="tab" aria-selected=\{market === value\} disabled=\{busy\}/);
  assert.match(manual, /<input type="checkbox" disabled=\{busy\}/);

  const reimport = readMarket("CandleReimportPanel.tsx");
  assert.match(reimport, /className="mr-chip" disabled=\{frozen\}/);
  assert.match(reimport, /document\.visibilityState === "visible"/);
  assert.match(reimport, /visibilitychange/);
});

test("BB-FE-044: TimeframeProgressTable ARIA tablist and StoredDataView KST timestamp", () => {
  const progressHtml = renderToStaticMarkup(React.createElement(() => TimeframeProgressTable({
    poll: { data: null, error: null, loading: true, refresh: async () => {} },
  })));
  assert.match(progressHtml, /role="tablist"/);
  assert.match(progressHtml, /role="tab"/);
  assert.match(progressHtml, /aria-selected="true"/);
  assert.ok(!progressHtml.includes("aria-pressed="));

  const storedHtml = renderToStaticMarkup(React.createElement(StoredDataView, {
    market: "kr",
    data: { total: 0, items: [], data_observed_at: "2026-12-27T00:00:00Z" },
    loading: false,
    busy: false,
    offset: 0,
    trashOpen: false,
    trash: null,
    trashLoading: false,
    trashOffset: 0,
    onPage: () => {},
    onDelete: () => {},
    onToggleTrash: () => {},
    onTrashPage: () => {},
    onRestore: () => {},
  }));
  // 2026-12-27T00:00:00Z in KST is 2026-12-27 09:00
  assert.match(storedHtml, /09:00/);
  assert.ok(!storedHtml.includes("2026-12-27 00:00"));
});
