import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { createHash } from "node:crypto";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { ApiError } from "./client";
import { changeTargets, getStoredDataForSymbol, targetBinding, type DataPage } from "./collection-targets";
import { formatOperatorError } from "./system-status";
import { decodeIngestionObservability } from "./ingestion-observability";
import { formatStorageSize } from "../../components/markets/markets-format";
import { DataStatusTabs } from "../../components/markets/DataStatusTabs";
import { ExcludeGuideSheet } from "../../components/markets/ExcludeGuideSheet";
import { ModeSwitchDialog } from "../../components/markets/ModeSwitchDialog";
import { MinuteCapacityDrawer } from "../../components/markets/MinuteCapacityDrawer";
import { ScopeBar } from "../../components/markets/ScopeBar";
import { ActivityStrip } from "../../components/markets/ActivityStrip";
import { RosterTable } from "../../components/markets/RosterTable";
import { StoredDataView } from "../../components/markets/StoredDataView";
import { SymbolQuickCheckCard, matchStoredSymbol, quickCheckVerdict, QUICK_CHECK_LABELS } from "../../components/markets/SymbolQuickCheckCard";
import { IngestionObservationCards } from "../../components/markets/IngestionObservationCards";

const MARKET_COMPONENTS = new URL("../../components/markets/", import.meta.url);
const readComponent = (name: string) => fs.readFileSync(new URL(name, MARKET_COMPONENTS), "utf8");

function marketComponentFiles(): string[] {
  const files: string[] = [];
  const walk = (dir: URL) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const child = new URL(entry.name, dir);
      if (entry.isDirectory()) walk(new URL(`${entry.name}/`, dir));
      else if (/\.(ts|tsx)$/.test(entry.name) && !/\.test\./.test(entry.name)) files.push(child.pathname);
    }
  };
  walk(MARKET_COMPONENTS);
  return files.sort();
}

test("A-3/A-11: 범위 세그먼트 클릭은 대화상자만 열고 직접 PUT /mode를 부르지 않는다 (변이 감지)", () => {
  const scope = readComponent("ScopeBar.tsx");
  const panel = readComponent("CollectionTargetsPanel.tsx");
  // ScopeBar must only request a mode change via its callback; direct mutation verbs fail this test.
  assert.ok(!/\b(?:mutate|changeMode|changeTargets)\s*\(/.test(scope));
  assert.ok(!/kind:\s*["']mode["']/.test(scope));
  assert.ok(!/fetch\s*\(/.test(scope));
  assert.match(scope, /onClick=\{\(\) => \{\s*if \(mode !== value\) onRequestMode\(value\);\s*\}\}/);
  // The panel's click handler only opens the dialog; only the dialog confirm calls changeMode.
  const handler = panel.slice(panel.indexOf("function handleRequestMode"), panel.indexOf("function handleDraftConfirm"));
  assert.match(handler, /setModeDialog\(nextMode\)/);
  assert.ok(!handler.includes("changeMode"));
  assert.ok(!handler.includes("mutate"));
  assert.ok(panel.includes("<ModeSwitchDialog"));
  assert.ok(panel.includes("state.changeMode(next)"));
  assert.ok(!/\bchangeTargets\s*\(/.test(panel));
  assert.ok(!/\bmutate\s*\(/.test(panel));

  const zeroDialog = renderToStaticMarkup(React.createElement(ModeSwitchDialog, {
    open: true, fromMode: "all", toMode: "list", allCount: 4308, listCount: 0, busy: false,
    onConfirm: () => {}, onPickSymbols: () => {}, onCancel: () => {},
  }));
  assert.match(zeroDialog, /먼저 받을 종목을 골라 주세요\./);
  assert.match(zeroDialog, /종목 고르기/);
  assert.ok(!zeroDialog.includes("0종목만 받기"));
  assert.match(zeroDialog, /role="dialog"/);
  assert.match(zeroDialog, /aria-modal="true"/);

  const normalScope = renderToStaticMarkup(React.createElement(ScopeBar, {
    mode: "all", minuteCount: 4308, projection: null, busy: false, loading: false,
    draftMode: false, draftCount: 0, refreshTitle: "tooltip", onRefresh: () => {},
    onRequestMode: () => {}, onOpenDrawer: () => {}, onConfirmDraft: () => {}, onCancelDraft: () => {},
  }));
  assert.match(normalScope, /전 종목 자동/);
  assert.match(normalScope, /고른 종목만/);
  assert.match(normalScope, /분봉·용량 설정/);
  assert.ok(!normalScope.includes("<h1"));
});

test("A-8/A-18/정합: exclude/include binding과 요청 경로, getStoredDataForSymbol이 계약대로 동작한다", async () => {
  assert.deepEqual(
    await targetBinding("us", { kind: "exclude", codes: ["AAPL", "MSFT"] }, "key-ex"),
    {
      operation_class: "collection_targets_exclude",
      scope: { request_id: `targets1:${createHash("sha256").update("collection_targets_exclude|us|AAPL,MSFT").digest("hex")}` },
      idempotency_key: "key-ex",
    },
  );
  assert.deepEqual(
    await targetBinding("kr", { kind: "include", codes: ["005930"] }, "key-in"),
    { operation_class: "collection_targets_include", scope: { symbol: "KR:005930" }, idempotency_key: "key-in" },
  );

  const original = globalThis.fetch;
  const calls: Array<{ url: URL; init?: RequestInit }> = [];
  globalThis.fetch = async (input, init) => {
    const url = new URL(String(input), "http://localhost");
    calls.push({ url, init });
    if (url.pathname.endsWith("/api/system/ops/challenges")) return Response.json({ challenge_id: "challenge-1", expires_at: "2026-12-21T00:00:00Z", ttl_seconds: 60 });
    if (url.pathname.endsWith("/data")) {
      const page: DataPage = { total: 1, items: [], data_observed_at: "2026-12-21T00:00:00Z" };
      return Response.json(page);
    }
    return Response.json({ status: "ok", partial: false });
  };
  try {
    await changeTargets("us", "synthetic-token", { kind: "exclude", codes: [" aapl ", "msft"] }, "key-ex");
    const challenge = calls[0];
    assert.equal(challenge.url.pathname, "/api/system/ops/challenges");
    assert.deepEqual(JSON.parse(String(challenge.init?.body)).scope, {
      request_id: `targets1:${createHash("sha256").update("collection_targets_exclude|us|AAPL,MSFT").digest("hex")}`,
    });
    assert.equal(challenge.init?.body ? JSON.parse(String(challenge.init.body)).operation_class : "", "collection_targets_exclude");
    const exclude = calls[1];
    assert.equal(exclude.url.pathname, "/api/collection-targets/us/exclusions");
    assert.equal(exclude.init?.method, "POST");
    const excludeBody = JSON.parse(String(exclude.init?.body));
    assert.deepEqual(excludeBody.codes, ["AAPL", "MSFT"]);
    assert.equal(excludeBody.idempotency_key, "key-ex");
    assert.equal(excludeBody.challenge_id, "challenge-1");
    assert.equal(new Headers(exclude.init?.headers).get("Authorization"), "Bearer synthetic-token");

    await changeTargets("kr", "synthetic-token", { kind: "include", codes: ["005930"] }, "key-in");
    const include = calls[3];
    assert.equal(include.url.pathname, "/api/collection-targets/kr/exclusions/005930");
    assert.equal(include.init?.method, "DELETE");
    const includeBody = JSON.parse(String(include.init?.body));
    assert.deepEqual(includeBody.codes, ["005930"]);
    assert.equal(includeBody.scope.symbol, "KR:005930");
    assert.equal(includeBody.idempotency_key, "key-in");

    const page = await getStoredDataForSymbol("kr", " aapl ");
    assert.equal(page.total, 1);
    assert.equal(calls[4].url.pathname, "/api/collection-targets/kr/data");
    assert.equal(calls[4].url.searchParams.get("symbol"), "AAPL");
  } finally {
    globalThis.fetch = original;
  }
});

test("A-7/all 모드 제외 404·405·501은 오류 대신 안내 시트로 폴백한다 (변이 감지)", () => {
  const hook = readComponent("useCollectionTargets.ts");
  assert.match(hook, /404,\s*405,\s*501/);
  assert.match(hook, /options\?\.excludeFallback && isExcludeUnsupported\(cause\)/);
  assert.match(hook, /setExcludeGuide\(\{\s*codes,\s*label\s*\}\)/);
  const catchStart = hook.indexOf("} catch (cause) {", hook.indexOf("async function mutate"));
  assert.ok(hook.indexOf("isExcludeUnsupported(cause)", catchStart) < hook.indexOf("setError({ message: formatOperatorError(cause)", catchStart));
  const panel = readComponent("CollectionTargetsPanel.tsx");
  assert.match(panel, /<ExcludeGuideSheet/);
  assert.match(panel, /onDisableMinute=/);
  assert.match(panel, /onChooseList=/);
  assert.match(panel, /onOpenStorage=/);
  assert.match(panel, /setModeDialog\("list"\)/);

  const sheet = renderToStaticMarkup(React.createElement(ExcludeGuideSheet, {
    open: true, label: "삼성전자", code: "005930", onClose: () => {}, onDisableMinute: () => {}, onChooseList: () => {}, onOpenStorage: () => {},
  }));
  assert.match(sheet, /role="dialog"/);
  assert.match(sheet, /aria-modal="true"/);
  assert.match(sheet, /① 분봉만 끄기/);
  assert.match(sheet, /② 고른 종목만 받기로 바꾸기/);
  assert.match(sheet, /③ 저장된 봉만 지우기/);
  assert.match(sheet, /분봉 끄기/);
  assert.match(sheet, /종목 고르러 가기/);
  assert.match(sheet, /저장 데이터 삭제…/);
});

test("A-6/A-7: 용량 표는 서랍을 열 때만 보이고 일괄 적용은 확인 대화상자 전 요청 0건이다 (변이 감지)", () => {
  const drawer = readComponent("MinuteCapacityDrawer.tsx");
  const bulkTrueIndex = drawer.indexOf("전부 분봉 받기\n");
  const bulkFalseIndex = drawer.indexOf("전부 일봉만\n");
  assert.ok(drawer.slice(Math.max(0, bulkTrueIndex - 320), bulkTrueIndex).includes("setPendingBulk(true)"));
  assert.ok(!drawer.slice(Math.max(0, bulkTrueIndex - 320), bulkTrueIndex).includes("onBulkAll"));
  assert.ok(drawer.slice(Math.max(0, bulkFalseIndex - 320), bulkFalseIndex).includes("setPendingBulk(false)"));
  assert.ok(!drawer.slice(Math.max(0, bulkFalseIndex - 320), bulkFalseIndex).includes("onBulkAll"));
  assert.equal((drawer.match(/onBulkAll\(/g) ?? []).length, 1);
  assert.match(drawer, /종목별로 따로 정한 \$\{overrideCount\}개 설정이 사라집니다/);
  assert.ok(drawer.indexOf("<ConfirmDialog") < drawer.indexOf("onBulkAll("));

  const projection = {
    effective_daily_symbols: 1, effective_minute_symbols: 1, active_minute_periods: ["1m"],
    by_key_count: [{ keys: 1, daily: { estimated_seconds: 60, pct_of_window: 10, fits_budget: true, max_symbols_in_budget: 100 },
      minute: { min_seconds: 60, max_seconds: 120, min_pct_of_window: 10, max_pct_of_window: 20, fits_budget_min: true, fits_budget_max: true, max_symbols_in_budget_conservative: 100, max_symbols_in_budget_optimistic: 100 } }],
  };
  const closed = renderToStaticMarkup(React.createElement(MinuteCapacityDrawer, {
    open: false, market: "kr", targets: null, projection, policyBlocked: false, busy: false, periods: [],
    onPeriodsChange: () => {}, overrideCount: 0, onClose: () => {}, onSetDefault: () => {}, onBulkAll: () => {}, onSetPeriods: () => {},
  }));
  assert.ok(!closed.includes("증권사 API 키 개수"));
  assert.ok(!closed.includes("키 수"));
  const opened = renderToStaticMarkup(React.createElement(MinuteCapacityDrawer, {
    open: true, market: "kr", targets: null, projection, policyBlocked: false, busy: false, periods: [],
    onPeriodsChange: () => {}, overrideCount: 0, onClose: () => {}, onSetDefault: () => {}, onBulkAll: () => {}, onSetPeriods: () => {},
  }));
  assert.match(opened, /증권사 API 키 개수/);
  assert.match(opened, /대략적인 예상 · 실제와 다를 수 있음/);
  assert.match(opened, /자세한 계산 보기/);
  assert.ok(!opened.includes("비 SLA"));
  assert.ok(!opened.includes("키 수"));
  assert.match(opened, /role="dialog"/);
  assert.match(opened, /aria-modal="true"/);
  assert.ok(!opened.includes("설정이 사라집니다"));
});

test("A-10: 모든 기본 화면·오류 안내·컴포넌트 소스에 금지어 0건이고 인라인 스타일도 0건이다", () => {
  const forbidden = ["운영자", "런북", "SLA", "req/s", "후보 검사", "비 SLA"];
  for (const file of marketComponentFiles()) {
    const source = fs.readFileSync(file, "utf8");
    for (const word of forbidden) assert.ok(!source.includes(word), `${path.basename(file)} contains ${word}`);
    assert.ok(!source.includes("style={{"), `${path.basename(file)} has inline style`);
    assert.ok(!/\"style=\"/.test(source), `${path.basename(file)} has style prop`);
    assert.ok(!/"ds-btn"|'ds-btn'/.test(source), `${path.basename(file)} has bare ds-btn`);
    assert.ok(!source.includes("localStorage") && !source.includes("sessionStorage"), `${path.basename(file)} uses storage`);
    assert.ok(!source.includes("불러오는 중"), `${path.basename(file)} has banned loading text`);
  }
  for (const rel of ["../../lib/api/collection-targets.ts", "../../lib/api/system-status.ts"]) {
    const source = fs.readFileSync(new URL(rel, import.meta.url), "utf8");
    assert.ok(!source.includes("localStorage") && !source.includes("sessionStorage"));
  }
  for (const status of [400, 401, 403, 404, 409, 410, 422, 429, 500, 502, 503]) {
    const message = formatOperatorError(new ApiError(status, "x", { message: status === 503 ? "운영자 인증이 설정되지 않았습니다." : "x" }));
    for (const word of forbidden) assert.ok(!message.includes(word), `${status}: ${word}`);
  }
});

test("패널 4개는 ensureOpsSession·정적 CSS import를 유지하고 비밀번호 입력·토큰 UI·스토리지가 없다", () => {
  for (const file of ["CandleIngestionPanel.tsx", "CollectionTargetsPanel.tsx", "CandleReimportPanel.tsx", "ProviderBadRowsPanel.tsx"]) {
    const source = readComponent(file);
    assert.match(source, /ensureOpsSession/);
    assert.ok(source.includes('import "./markets-redesign.css";'), file);
    assert.ok(!source.includes('type="password"'), file);
    assert.ok(!source.includes("운영자 토큰"), file);
    assert.ok(!source.includes("localStorage") && !source.includes("sessionStorage"), file);
  }
  const collection = readComponent("CollectionTargetsPanel.tsx");
  assert.match(collection, /key=\{market\}/);
  assert.ok(!collection.includes("<h1"));
  assert.ok(!collection.includes("수집 대상 설정"));
  const ingestion = readComponent("CandleIngestionPanel.tsx");
  assert.match(ingestion, /const refresh = useCallback\(/);
  assert.match(ingestion, /loading=\{summaryLoading\}/);
  assert.match(ingestion, /expectedRetryNeedsFreshSnapshot/);
  const reimport = readComponent("CandleReimportPanel.tsx");
  assert.match(reimport, /기존 데이터 백업 → 수집 잠시 멈춤 → 새로 받아 검사 → \(확인\) → 교체 → 수집 재개/);
  assert.match(reimport, /새로 받은 데이터 검사/);
  assert.ok(reimport.includes("approvedHash") && reimport.includes("readyFresh"));
  const badRows = readComponent("ProviderBadRowsPanel.tsx");
  assert.match(badRows, /백테스트 가격에는 섞이지 않고, 그 날짜만 비어 있습니다/);
  assert.match(badRows, /7일 넘게 채워지지 않은 빈 봉/);
  assert.match(badRows, /빈 날로 확정/);
  assert.match(badRows, /다시 받아 보기/);
  assert.match(badRows, /changeBadRowsInChunks/);
});

test("A-10/A-19/A-22: 데이터 상태 카드·탭·빠른 체크는 스켈레톤과 단일 실패 안내를 쓴다", () => {
  const tabs = renderToStaticMarkup(React.createElement(DataStatusTabs, { active: "bad-rows", badRowsCount: 14 }));
  assert.match(tabs, /href="\/markets\/candle-store"/);
  assert.match(tabs, /href="\/provider-bad-rows"/);
  assert.match(tabs, /href="\/markets\/candle-reimport"/);
  assert.match(tabs, /한눈에/);
  assert.match(tabs, /오류·빈 봉 14/);
  assert.match(tabs, /다시 받기 기록/);
  assert.equal((tabs.match(/aria-current="page"/g) ?? []).length, 1);
  assert.match(tabs, /aria-current="page"[^>]*href="\/provider-bad-rows"/);

  assert.equal(quickCheckVerdict({ receiving: false, storedAvailable: false, hasBasisChange: false }), "empty");
  assert.equal(quickCheckVerdict({ receiving: true, storedAvailable: true, hasBasisChange: true }), "recheck");
  assert.equal(quickCheckVerdict({ receiving: true, storedAvailable: true, hasBasisChange: false }), "ok");
  assert.equal(QUICK_CHECK_LABELS.ok, "백테스트 가능");
  assert.equal(QUICK_CHECK_LABELS.recheck, "다시 받기 권장");
  assert.equal(QUICK_CHECK_LABELS.empty, "데이터 없음");
  assert.equal(
    matchStoredSymbol([{ market: "kr", symbol: "000020", coordinates: [], collection_target: true, delete_allowed: true, delete_reason: null }], "005930"),
    null,
    "legacy unfiltered /data response must never attach another symbol's storage range",
  );
  assert.equal(
    matchStoredSymbol([{ market: "us", symbol: "cik-0000320193__sym-AAPL", display_symbol: "AAPL", coordinates: [], collection_target: true, delete_allowed: true, delete_reason: null }], "aapl")?.display_symbol,
    "AAPL",
  );
  const quick = renderToStaticMarkup(React.createElement(SymbolQuickCheckCard));
  assert.match(quick, /role="combobox"/);
  assert.match(quick, /종목을 입력하면 백테스트할 수 있는지 바로 알려 드려요/);
  assert.ok(!quick.includes("ds-btn--primary"));

  const loading = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: null, freshness: { receivedAtMs: null, readFailed: false }, loading: true,
  }));
  assert.match(loading, /aria-busy="true"/);
  assert.ok(!loading.includes("불러오는 중"));
  const failed = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: null, freshness: { receivedAtMs: null, readFailed: true }, loading: false,
  }));
  assert.equal((failed.match(/수집 상태를 확인하지 못했어요/g) ?? []).length, 1);
  assert.equal((failed.match(/다시 확인/g) ?? []).length, 1);
  assert.ok(!failed.includes("상태 미확인"));
});

test("A-11/A-23: 데이터 상태의 확인 필요 구획은 기본 화면당 primary 버튼 1개 이하이고 근거 변동만 primary다", () => {
  const block = (extra: Record<string, unknown> = {}) => ({
    market_timezone: "Asia/Seoul", authority: "kr_update_checkpoint", scope: "frozen_campaign", unit: "planned_task",
    snapshot_id: "kr-one", observed_at: "2026-09-04T01:00:00Z", source_updated_at: "2026-09-04T01:00:00Z",
    availability: "available", reason: null, target: { target_date: "2026-09-04" }, coverage_state: "reported_complete",
    coverage_complete: true, reported_coverage_complete: true, total: 2, processed_count: 2,
    processing_rate_percent: 100, coverage_rate_percent: 100, blocker_count: 0, projection_age_ms: 1,
    projection_stale: false, target_freshness: "not_evaluated", evidence_level: "checkpoint_reported",
    current_store_verification: "not_performed", ...extra,
  });
  const envelope = (basis: unknown) => ({
    schema_version: 3,
    basis_changes: basis,
    ingestion_observability: {
      schema_version: 1,
      ectl: block({ authority: "ectl_request_ledger", scope: "retained_request_history", unit: "request", market_timezone: null, evidence_level: "request_state_reported", coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null, coverage_rate_percent: null }),
      kr_incremental: block(),
      us_incremental: block({ authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York", reported_coverage_complete: false, coverage_complete: false, coverage_state: "reported_incomplete" }),
    },
  });
  const countPrimary = (html: string) => (html.match(/class="[^"]*\bds-btn--primary\b/g) ?? []).length;
  const none = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: decodeIngestionObservability(envelope({ schema_version: 1, total: 0, truncated: false, items: [] })),
    freshness: { receivedAtMs: performance.now(), readFailed: false },
    badRows: { status: "ready", kr: 0, us: 0, oldKr: 0, oldUs: 0 },
  }));
  assert.match(none, /모두 최신이에요/);
  assert.equal(countPrimary(none), 0);
  const one = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: decodeIngestionObservability(envelope({ schema_version: 1, total: 1, truncated: false, items: [
      { market: "kr", venue: "krx", symbol: "005930", period: "D", detected_at: "2026-12-15T01:00:00Z", issue_kind: "kis_scale_mismatch", reference_bucket: null, ratio: null, receiving: false },
    ] })),
    freshness: { receivedAtMs: performance.now(), readFailed: false },
    badRows: { status: "ready", kr: 2, us: 3, oldKr: 2, oldUs: 3 },
  }));
  assert.match(one, /주가 기준이 바뀐 종목 1건/);
  assert.match(one, /7일 넘게 채워지지 않은 빈 봉 5건/);
  assert.equal(countPrimary(one), 1);
});

test("A-18/A-21/A-23: 저장 공간은 MB/GB로만 표시하고 삭제는 확인 대화상자 뒤에만 요청하며 2줄 모바일 행 라벨을 유지한다", () => {
  assert.equal(formatStorageSize(190 * 1024 * 1024), "190MB");
  assert.equal(formatStorageSize(190 * 1024 * 1024 + 1048576), "191MB");
  assert.equal(formatStorageSize(2 * 1024 * 1024 * 1024), "2.0GB");
  const storedSource = readComponent("StoredDataView.tsx");
  assert.equal((storedSource.match(/onDelete\(/g) ?? []).length, 1);
  assert.ok(storedSource.indexOf("<ConfirmDialog") < storedSource.indexOf("onDelete("));
  assert.match(storedSource, /받는 종목 목록에는 그대로 남습니다/);
  const data: DataPage = {
    total: 1, data_observed_at: "2026-12-21T00:00:00Z",
    items: [{
      market: "kr", symbol: "005930", coordinates: [
        { coordinate: "candle-store/krx/D/005930.csv", timeframe: "D", bytes: 190 * 1024 * 1024, range: { from_ts: 1420070400, to_ts: 1766188800 } },
      ], collection_target: true, delete_allowed: true, delete_reason: null,
    }],
  };
  const stored = renderToStaticMarkup(React.createElement(StoredDataView, {
    market: "kr", data, loading: false, busy: false, offset: 0, trashOpen: false, trash: null, trashLoading: false, trashOffset: 0,
    onPage: () => {}, onDelete: () => {}, onToggleTrash: () => {}, onTrashPage: () => {}, onRestore: () => {},
  }));
  assert.match(stored, /190MB/);
  assert.ok(!stored.includes("199229440"));
  assert.ok(!stored.includes("199,229,440"));
  assert.match(stored, /지운 기록 보기/);

  const skeleton = renderToStaticMarkup(React.createElement(RosterTable, {
    market: "kr", mode: "all", rows: [], loading: true, targetsLoaded: false, selected: [], busy: false, filter: "all",
    minuteRaw: () => true, onSelect: () => {}, onToggleMinute: () => {}, onRemove: () => {}, onExclude: () => {}, onInclude: () => {},
  }));
  assert.match(skeleton, /aria-busy="true"/);
  assert.match(skeleton, /mr-skeleton-row/);
  assert.ok(!skeleton.includes("불러오는 중"));
  const roster = renderToStaticMarkup(React.createElement(RosterTable, {
    market: "kr", mode: "all", targetsLoaded: true, loading: false, selected: [],
    rows: [{ code: "005930" }], busy: false, filter: "all",
    progress: { symbols: [{ code: "005930", state: "running", requests: [{ market: "kr", timeframe: "D", state: "running", progress_percent: 45 }] }] },
    minuteRaw: () => true, onSelect: () => {}, onToggleMinute: () => {}, onRemove: () => {}, onExclude: () => {}, onInclude: () => {},
  }));
  assert.match(roster, /aria-label="005930 선택"/);
  assert.match(roster, /aria-label="005930 분봉 수집"/);
  assert.match(roster, /과거 봉 받는 중 45%/);
  assert.ok(!roster.includes("추가 요청 기록 없음"));
  assert.ok(!roster.includes("정기 수집 진행은 수집 현황에서 확인"));
});

test("FABLE-LIVE-03: 받는 종목 체크박스는 44px 터치 래퍼 안의 18px 입력으로 렌더링된다", () => {
  const roster = renderToStaticMarkup(React.createElement(RosterTable, {
    market: "kr", mode: "all", targetsLoaded: true, loading: false, selected: [],
    rows: [{ code: "005930" }], busy: false, filter: "all",
    minuteRaw: () => true, onSelect: () => {}, onToggleMinute: () => {}, onRemove: () => {}, onExclude: () => {}, onInclude: () => {},
  }));
  assert.match(roster, /<label class="mr-checkbox-hit"><input[^>]*aria-label="005930 선택"/);
  assert.ok(!roster.includes("style="), "RosterTable must not render inline styles");
  const rosterSource = readComponent("RosterTable.tsx");
  assert.ok(!rosterSource.includes("style={{"));
  assert.ok(!/style=/.test(rosterSource));
  const css = fs.readFileSync(new URL("../../components/markets/markets-redesign.css", import.meta.url), "utf8");
  assert.match(css, /\.mr-checkbox-hit\s*\{[^}]*min-width:\s*44px;[^}]*min-height:\s*44px;/);
  assert.match(css, /\.mr-col-check\s*\{[^}]*width:\s*48px;/);
  assert.match(css, /\.mr-checkbox-hit input\[type="checkbox"\]\s*\{[^}]*width:\s*18px;[^}]*height:\s*18px;[^}]*min-width:\s*18px;[^}]*min-height:\s*18px;[^}]*margin:\s*0;/);
  assert.match(css, /\.mr-page \.mr-checkbox-hit input\[type="checkbox"\]\s*\{[^}]*width:\s*18px;[^}]*height:\s*18px;[^}]*min-width:\s*18px;[^}]*min-height:\s*18px;[^}]*margin:\s*0;/);
});

test("ActivityStrip 피드백: 미확인 재확인·부분 완료·다시 확인 버튼이 계약 문구를 쓴다", () => {
  const uncertain = renderToStaticMarkup(React.createElement(ActivityStrip, {
    busy: false, error: null, toast: null, partial: null,
    uncertain: { action: { kind: "add", codes: ["005930"] }, key: "targets-fixed" },
    batchProgress: null, progressDelayed: false,
    onRetryUncertain: () => {}, onReloadUncertain: () => {}, onRetryPending: () => {}, onClearToast: () => {},
  }));
  assert.match(uncertain, /처리됐는지 확인하지 못했어요\. 중복되지 않게 같은 요청으로 다시 확인합니다\./);
  assert.match(uncertain, /다시 확인/);
  assert.match(uncertain, /목록 새로고침/);
  const partial = renderToStaticMarkup(React.createElement(ActivityStrip, {
    busy: false, error: null, toast: null, uncertain: null, batchProgress: null, progressDelayed: false,
    partial: { kind: "add", requested: ["A", "B", "C", "D", "E"], result: {
      status: "partial", partial: true,
      items: [{ symbol: "A" }, { symbol: "B" }, { symbol: "C" }] as never,
      failed: { symbol: "D", reason: "busy", http_status: 503, outcome: "unknown" },
      pending: ["E"],
    } },
    onRetryUncertain: () => {}, onReloadUncertain: () => {}, onRetryPending: () => {}, onClearToast: () => {},
  }));
  assert.match(partial, /5종목 중 3종목 완료/);
  assert.match(partial, /남은 1종목 처리/);
  const hook = readComponent("useCollectionTargets.ts");
  assert.match(hook, /catch \{\s*if \(active\) setProgressDelayed\(true\);\s*\}/);
  assert.ok(!/setError\([^)]*\)[\s\S]{0,80}setProgressDelayed\(true\)/.test(hook));
});
