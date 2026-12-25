"use client";

import { userMessage } from "@/lib/api/user-message";
import { statusTimestamp } from "@/lib/display";
import { useSymbolNames } from "@/lib/use-symbol-names";
import { attemptsText, shortTime, bucketLabel, expectedRetryNeedsFreshSnapshot, findFreshExpectedRow, formatVenueDisplay } from "@/lib/api/ingestion-display";
import "./markets-redesign.css";

/**
 * 전 자산군 캔들 수집 및 보관 현황 보드.
 * N7-§9-O: summary 폴링과 불변 상세 페이지를 분리한다. 요청 종결을
 * coverage로 부르는 것과 status 전체 CSV 진단의 15초 반복은 기각했다.
 *
 * SPLIT-P5G: 표시 셸·테마는 backtester 루트 레이아웃이 소유한다.
 * 관측·operator challenge와 단일 좌표 재시도 계약은 원본을 유지한다.
 *
 * Fable Track 2: 종목 퀵 체크 → 국내·미국 최신화 막대 → 확인 필요/자동 처리 중 분리.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { useVisiblePolling } from "@/generated/frontend-shared/hooks/use-visible-polling";
import { safeRandomUUID } from "@/lib/safe-crypto";

import { ApiError } from "@/lib/api/client";
import { candlePeriodLabel, observationError, coordinateStateLabel, coordinateFailureText, getIngestionSummary, getIngestionPage, ownerDetailGate, type ObservationFreshness, type ObservationView, type ObservationPage, type ObservationOwner } from "@/lib/api/ingestion-observability";
import { INGESTION_FAILURE_GRACE_MS, lastSuccessLabel, observationTransientFailure, stablePresentationPerfNow, useStablePoll } from "@/lib/api/ingestion-stability";
import {
  coordinateRetryRef,
  expectedRequestIsCurrent,
  expectedSnapshotExpired,
  getCoordinateRetry,
  getExpectedCoordinates,
  requestCoordinateRetry,
  retryPollDelayMs,
  type CoordinateRetry,
  type ExpectedCoordinatePage,
  type ExpectedCoordinateRow,
} from "@/lib/api/n7s9-lrh";
import { ensureOpsSession } from "@/lib/api/ops-session";
import { formatOperatorError, issueOperatorChallenge } from "@/lib/api/system-status";
import { collectSymbolMaster } from "@/lib/api/symbols";
import { collectorAction, getCollectors, type Collectors } from "@/lib/api/candle-reimport";
import { INGESTION_TIMEFRAMES, SUMMARY_POLL_INTERVAL_MS, autoBasisReimportMaintenanceText, expectedAutoRefreshDelayMs, expectedEvidencePresentation, formatTxIdDisplay, summaryShowsPaused } from "@/lib/api/ingestion-controls";
import { getBadRowSummary } from "@/lib/api/provider-bad-rows";
import type { CoverageMatrixRow } from "@/lib/api/ingestion-display";
import { CollectorControlBar } from "./CollectorControlBar";
import { DataStatusTabs } from "./DataStatusTabs";
import { IngestionObservationCards, type BadRowSummaryState } from "./IngestionObservationCards";
import { TimeframeProgressTable, useTimeframeProgress } from "./TimeframeProgressTable";
import { ReimportFailureDetails } from "./ReimportFailureDetails";
import { CoordinateIssuesPanel } from "./CoordinateIssuesPanel";
import { ManualIngestionPanel } from "./ManualIngestionPanel";
import { SymbolQuickCheckCard } from "./SymbolQuickCheckCard";

type DrillTab = "issues" | "expected" | "history";

const TRANSIENT_RETRY_DELAY_MS = 450;

/** Retry a transient HTTP 503 once after a short pause; all other errors propagate unchanged. */
export async function retryOnceOn503<T>(request: () => Promise<T>, delayMs = TRANSIENT_RETRY_DELAY_MS): Promise<T> {
  try {
    return await request();
  } catch (cause) {
    if (!(cause instanceof ApiError) || cause.statusCode !== 503) throw cause;
    await new Promise<void>((resolve) => setTimeout(resolve, delayMs));
    return request();
  }
}

export function CandleIngestionPanel() {
  const search = useSearchParams();
  const router = useRouter();
  const pathname = usePathname();
  const [activeTab, setActiveTab] = useState<DrillTab>("issues");
  const [drillOpen, setDrillOpen] = useState(false);
  const progressPoll = useTimeframeProgress();
  const [badRows, setBadRows] = useState<BadRowSummaryState | null>(null);
  const summaryPoll = useStablePoll<ObservationView>();
  const { recordSuccess: recordSummarySuccess, recordFailure: recordSummaryFailure } = summaryPoll;
  const status = summaryPoll.data;
  const summaryFailedWithData = summaryPoll.failed && summaryPoll.pendingData !== null;
  const observationFreshness: ObservationFreshness = {
    receivedAtMs: summaryPoll.displayPerfMs,
    readFailed: summaryPoll.failed && !summaryFailedWithData,
    pendingFailure: summaryPoll.failureSincePerfMs !== null && !summaryPoll.failed,
    failureSincePerfMs: summaryPoll.failureSincePerfMs,
    failureShown: summaryPoll.failed,
    lastSuccessAtMs: summaryPoll.lastSuccessAtMs,
  };
  const [detailOwner, setDetailOwner] = useState<ObservationOwner>("ectl");
  const [filterSymbol, setFilterSymbol] = useState("");
  const [filterState, setFilterState] = useState("");
  const pageSequence = useRef(0);
  // 상세 목록은 자동 폴링이 없으므로 사용자 조작 실패를 유예 없이 즉시 알린다.
  const detailPoll = useStablePoll<ObservationPage>(0);
  const { recordSuccess: recordDetailSuccess, recordFailure: recordDetailFailure, reset: resetDetail } = detailPoll;
  const page = detailPoll.data;
  const [detailNotice, setDetailNotice] = useState("");
  const [detailLoading, setDetailLoading] = useState(false);
  const [expectedOwner, setExpectedOwner] = useState<ExpectedCoordinatePage["owner"]>("kr_incremental");
  const [expectedSymbol, setExpectedSymbol] = useState("005930");
  const [expectedTimeframe, setExpectedTimeframe] = useState("");
  const expectedPoll = useStablePoll<ExpectedCoordinatePage>();
  const { recordSuccess: recordExpectedSuccess, recordFailure: recordExpectedFailure, reset: resetExpected } = expectedPoll;
  const expected = expectedPoll.data;
  const [expectedActionError, setExpectedActionError] = useState("");
  const [expectedNotice, setExpectedNotice] = useState("");
  const [expectedLoading, setExpectedLoading] = useState(false);
  const expectedSequence = useRef(0);
  const expectedBackgroundInFlight = useRef(false);
  const expectedBackgroundAbort = useRef<AbortController | null>(null);
  const [expectedRefreshTick, setExpectedRefreshTick] = useState(0);
  const [expTrail, setExpTrail] = useState<(string | undefined)[]>([]);
  const expCur = useRef<string | undefined>(undefined);
  const [trail, setTrail] = useState<(string | undefined)[]>([]);
  const cur = useRef<string | undefined>(undefined);
  const [retryByCoordinate, setRetryByCoordinate] = useState<Record<string, CoordinateRetry>>({});
  const [retryBusy, setRetryBusy] = useState("");
  const [masterBusy, setMasterBusy] = useState("");
  const [masterResults, setMasterResults] = useState<Partial<Record<"kr" | "us", string>>>({});
  const [clock, setClock] = useState(0);
  const collectorsPoll = useStablePoll<Collectors>();
  const { recordSuccess: recordCollectorsSuccess, recordFailure: recordCollectorsFailure } = collectorsPoll;
  const collectors = collectorsPoll.data;
  const [collectorBusy, setCollectorBusy] = useState(false);
  const [collectorTick, setCollectorTick] = useState(0);
  const [collectorNotice, setCollectorNotice] = useState("");
  const expectedFilterKey = useRef("");

  const nameOf = useSymbolNames([
    ...(expected?.rows.map(({ identity }) => ({
      market: identity.market, code: identity.symbol, asset: identity.asset,
    })) ?? []),
    ...(page?.rows.map(row => {
      const key = (row.key ?? row) as Record<string, unknown>;
      return { market: key.market, code: String(key.symbol), asset: key.asset };
    }) ?? []),
  ]);
  const refresh = useCallback(async (signal?: AbortSignal) => {
    try {
      let next: ObservationView;
      try {
        next = await getIngestionSummary(signal);
      } catch (cause) {
        // The contract test evaluates this callback standalone, so keep the
        // single 503 retry inline with only standard globals.
        if (signal?.aborted || !cause || typeof cause !== "object" || (cause as { statusCode?: unknown }).statusCode !== 503) throw cause;
        await new Promise<void>((resolve) => setTimeout(resolve, 450));
        next = await getIngestionSummary(signal);
      }
      if (signal?.aborted) return;
      if (observationTransientFailure(next)) {
        recordSummaryFailure("수집 현황을 최신으로 갱신하지 못했습니다. 잠시 후 새로고침해 주세요.", performance.now(), next);
      } else {
        recordSummarySuccess(next);
      }
    } catch (cause) {
      if (!signal?.aborted) recordSummaryFailure(observationError(cause));
    }
  }, [recordSummarySuccess, recordSummaryFailure]);

  const summaryControllerRef = useRef<AbortController | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    summaryControllerRef.current = controller;
    return () => {
      controller.abort();
      if (summaryControllerRef.current === controller) summaryControllerRef.current = null;
    };
  }, [refresh]);
  const refreshSummary = useCallback(() => {
    const controller = summaryControllerRef.current;
    if (!controller || controller.signal.aborted) return;
    return refresh(controller.signal);
  }, [refresh]);
  useVisiblePolling(refreshSummary, SUMMARY_POLL_INTERVAL_MS, { pollOnFocus: false });

  const badRowsControllerRef = useRef<AbortController | null>(null);
  const badRowsActiveRef = useRef(false);
  useEffect(() => {
    const controller = new AbortController();
    badRowsControllerRef.current = controller;
    badRowsActiveRef.current = true;
    setBadRows(previous => previous ?? { status: "loading", kr: null, us: null });
    return () => {
      badRowsActiveRef.current = false;
      controller.abort();
      if (badRowsControllerRef.current === controller) badRowsControllerRef.current = null;
    };
  }, []);
  const loadBadRows = useCallback(async () => {
    const controller = badRowsControllerRef.current;
    if (!badRowsActiveRef.current || !controller || controller.signal.aborted) return;
    try {
      const [kr, us] = await Promise.all([
        retryOnceOn503(() => getBadRowSummary({ market: "kr" }, controller.signal)),
        retryOnceOn503(() => getBadRowSummary({ market: "us" }, controller.signal)),
      ]);
      if (!badRowsActiveRef.current || controller.signal.aborted) return;
      setBadRows({
        status: "ready",
        kr: kr.unhandled_count,
        us: us.unhandled_count,
        oldKr: kr.old_unhandled_count,
        oldUs: us.old_unhandled_count,
      });
    } catch {
      if (!badRowsActiveRef.current || controller.signal.aborted) return;
      setBadRows({ status: "failed", kr: null, us: null });
    }
  }, []);
  useVisiblePolling(loadBadRows, 60_000, { pollOnFocus: false });

  useEffect(() => { void ensureOpsSession().catch(() => undefined); }, []);

  const queryTab = search?.get("tab") ?? null;
  const queryOwner = search?.get("owner");
  const queryKind = search?.get("kind");
  useEffect(() => {
    if (queryTab === "issues" || queryTab === "expected" || queryTab === "history") setActiveTab(queryTab);
    else if (queryOwner || queryKind) setActiveTab("issues");
    if (queryOwner || queryKind) setDrillOpen(true);
  }, [queryTab, queryOwner, queryKind]);

  function openIssues(owner: CoverageMatrixRow["owner"], timeframe: string) {
    setActiveTab("issues");
    const query = new URLSearchParams(search?.toString() ?? "");
    query.set("owner", owner);
    query.delete("kind");
    if (timeframe) query.set("timeframe", timeframe); else query.delete("timeframe");
    router.replace(`${pathname}?${query}#coordinate-issues`, { scroll: false });
    window.setTimeout(() => document.getElementById("coordinate-issues")?.scrollIntoView(), 0);
  }

  const detailGate = ownerDetailGate(status, observationFreshness, detailOwner);
  const loadPage = useCallback(async (cursor?: string, signal?: AbortSignal) => {
    const sequence = ++pageSequence.current;
    if (!cursor) { setTrail([]); cur.current = undefined; }
    if (detailGate !== "ready") {
      resetDetail(); setDetailLoading(false);
      setDetailNotice(detailGate === "absent" ? "아직 수집 기록이 없습니다." : "");
      return;
    }
    setDetailLoading(true); setDetailNotice("");
    try {
      const filters: Record<string, string> = filterSymbol ? { symbol: filterSymbol } : {};
      if (filterState) filters[detailOwner === "ectl" ? "state" : "coverage_state"] = filterState;
      let next: ObservationPage;
      let expired = false;
      try { next = await retryOnceOn503(() => getIngestionPage(detailOwner, filters, cursor, signal)); }
      catch (cause) {
        if (!cursor || !(cause instanceof ApiError) || cause.statusCode !== 410) throw cause;
        expired = true; setTrail([]); cur.current = undefined;
        next = await retryOnceOn503(() => getIngestionPage(detailOwner, filters, undefined, signal));
      }
      if (!signal?.aborted && sequence === pageSequence.current) { recordDetailSuccess(next); setDetailNotice(expired ? "목록의 유효기간이 지나 최신 첫 페이지로 갱신했습니다." : ""); }
    } catch (cause) { if (!signal?.aborted && sequence === pageSequence.current) recordDetailFailure(observationError(cause)); }
    finally { if (!signal?.aborted && sequence === pageSequence.current) setDetailLoading(false); }
  }, [detailOwner, filterSymbol, filterState, detailGate, recordDetailSuccess, recordDetailFailure, resetDetail]);
  useEffect(() => {
    const controller = new AbortController(); resetDetail(); void loadPage(undefined, controller.signal);
    return () => controller.abort();
  }, [loadPage, resetDetail]);

  const expectedGate = ownerDetailGate(status, observationFreshness, expectedOwner);
  const loadExpected = useCallback(async (cursor?: string, signal?: AbortSignal, background = false) => {
    if (background && expectedBackgroundInFlight.current) return;
    if (background) expectedBackgroundInFlight.current = true;
    const sequence = ++expectedSequence.current;
    if (!cursor) { setExpTrail([]); expCur.current = undefined; }
    if (expectedGate !== "ready") {
      if (background) expectedBackgroundInFlight.current = false;
      resetExpected(); setExpectedLoading(false);
      setExpectedNotice(expectedGate === "absent" ? "아직 수집 기록이 없습니다." : "");
      return;
    }
    if (!background) { setExpectedLoading(true); setExpectedNotice(""); }
    try {
      const filters: Record<string, string> = {};
      if (expectedSymbol.trim()) filters.symbol = expectedSymbol.trim();
      if (expectedTimeframe) filters.timeframe = expectedTimeframe;
      let next: ExpectedCoordinatePage;
      let expired = false;
      try { next = await retryOnceOn503(() => getExpectedCoordinates(expectedOwner, filters, cursor, signal)); }
      catch (cause) {
        if (!cursor || !(cause instanceof ApiError) || cause.statusCode !== 410) throw cause;
        expired = true; setExpTrail([]); expCur.current = undefined;
        next = await retryOnceOn503(() => getExpectedCoordinates(expectedOwner, filters, undefined, signal));
      }
      if (expectedRequestIsCurrent(sequence, expectedSequence.current, signal?.aborted)) {
        if (next.projection_stale) {
          recordExpectedFailure("수집 스냅샷을 최신으로 갱신하지 못했습니다. 잠시 후 새로고침해 주세요.", performance.now(), next);
        } else {
          recordExpectedSuccess(next);
          setExpectedActionError("");
          if (!background || expired) setExpectedNotice(expired ? "목록의 유효기간이 지나 최신 첫 페이지로 갱신했습니다." : "");
          setClock(Date.now());
        }
      }
    } catch (cause) {
      if (expectedRequestIsCurrent(sequence, expectedSequence.current, signal?.aborted)) recordExpectedFailure(observationError(cause));
    } finally {
      if (background) {
        expectedBackgroundInFlight.current = false;
        if (!signal?.aborted) setExpectedRefreshTick(value => value + 1);
      }
      if (!background && expectedRequestIsCurrent(sequence, expectedSequence.current, signal?.aborted)) setExpectedLoading(false);
    }
  }, [expectedOwner, expectedSymbol, expectedTimeframe, expectedGate, recordExpectedSuccess, recordExpectedFailure, resetExpected]);

  useEffect(() => {
    const controller = new AbortController();
    // 같은 필터의 갱신은 기존 행을 유지한 채 원자 교체한다. 필터가 바뀔 때만 비운다.
    const filterKey = `${expectedOwner}|${expectedSymbol.trim()}|${expectedTimeframe}`;
    if (filterKey !== expectedFilterKey.current) { resetExpected(); expectedFilterKey.current = filterKey; }
    void loadExpected(undefined, controller.signal);
    return () => controller.abort();
  }, [loadExpected, expectedOwner, expectedSymbol, expectedTimeframe, resetExpected]);

  // 배경 갱신 요청 신호는 필터/오너 변경·언마운트 때만 끊는다. 타이머 재스케줄은 진행 중 요청을 취소하지 않는다.
  useEffect(() => {
    const controller = new AbortController();
    expectedBackgroundAbort.current = controller;
    return () => {
      controller.abort();
      if (expectedBackgroundAbort.current === controller) expectedBackgroundAbort.current = null;
    };
  }, [expectedOwner, expectedSymbol, expectedTimeframe]);

  // 자동 운영 세션으로 수집기 상태를 읽는다. 배경 갱신은 기존 상태를 지우지 않는다.
  const collectorsControllerRef = useRef<AbortController | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    collectorsControllerRef.current = controller;
    return () => {
      controller.abort();
      if (collectorsControllerRef.current === controller) collectorsControllerRef.current = null;
    };
  }, [collectorTick, recordCollectorsSuccess, recordCollectorsFailure]);
  const loadCollectors = useCallback(() => {
    const controller = collectorsControllerRef.current;
    if (!controller || controller.signal.aborted) return Promise.resolve();
    return retryOnceOn503(() => getCollectors("", controller.signal))
      .then(next => { if (!controller.signal.aborted) recordCollectorsSuccess(next); })
      .catch(cause => { if (!controller.signal.aborted) recordCollectorsFailure(formatOperatorError(cause)); });
  }, [collectorTick, recordCollectorsSuccess, recordCollectorsFailure]);
  useVisiblePolling(loadCollectors, SUMMARY_POLL_INTERVAL_MS, { pollOnFocus: false });

  useEffect(() => {
    const timer = window.setInterval(() => setClock(Date.now()), 1_000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    const active = Object.values(retryByCoordinate).filter(item => ["queued", "queued_for_next_window", "waiting", "running"].includes(item.state));
    if (active.length === 0) return;
    const controller = new AbortController();
    let timer = 0;
    let failures = 0;
    const poll = () => {
      timer = window.setTimeout(() => {
        void Promise.all(active.map(item => getCoordinateRetry("", item.retry_id, controller.signal)))
          .then(results => {
            failures = 0;
          setRetryByCoordinate(previous => {
            const next = { ...previous };
            for (const result of results) next[result.coordinate_id] = result;
            return next;
          });
          if (results.some(item => ["settled", "rejected", "superseded", "expired", "outcome_unknown"].includes(item.state))) void loadExpected();
          })
          .catch(cause => {
            if (controller.signal.aborted) return;
            failures += 1;
            setExpectedActionError(formatOperatorError(cause));
            poll();
          });
      }, retryPollDelayMs(failures));
    };
    poll();
    return () => { controller.abort(); window.clearTimeout(timer); };
  }, [retryByCoordinate, loadExpected]);

  const expectedPendingPerf = expectedPoll.failureSincePerfMs !== null && !expectedPoll.failed ? expectedPoll.failureSincePerfMs : null;
  const expectedDisplayPerfNow = stablePresentationPerfNow(expectedPoll.displayPerfMs, expectedPendingPerf, performance.now());
  // clock 은 1초 tick 으로 만료 안내를 재평가한다(#165 도 같은 값을 쓴다).
  const expectedAgeExpired = expected !== null && !expectedPoll.failed && clock >= 0 && expectedPoll.displayPerfMs !== null
    ? expectedSnapshotExpired(expected, expectedPoll.displayPerfMs, expectedDisplayPerfNow) : false;
  const expectedUntrusted = expectedPoll.failed || expectedActionError !== "" || expectedAgeExpired;
  // 15초 신선도 창이 지나 「다시 수집」이 침묵 비활성되지 않도록 남은 TTL에 맞춰 첫 페이지를 배경 갱신한다.
  useEffect(() => {
    if (expectedGate !== "ready" || retryBusy !== "" || expCur.current !== undefined) return;
    if (expected === null && expectedPoll.failureSincePerfMs === null && !expectedPoll.failed) return;
    const elapsedMs = expectedPoll.displayPerfMs === null ? 0 : Math.max(0, performance.now() - expectedPoll.displayPerfMs);
    const retrying = expectedAgeExpired || expected?.projection_stale === true || expectedPoll.failureSincePerfMs !== null || expectedPoll.failed;
    const delay = expectedAutoRefreshDelayMs({ projectionAgeMs: expected?.projection_age_ms ?? null, elapsedMs, retrying });
    const timer = window.setTimeout(() => {
      if (document.visibilityState !== "visible") { setExpectedRefreshTick(value => value + 1); return; }
      if (expCur.current !== undefined) return;
      const controller = expectedBackgroundAbort.current;
      if (!controller || controller.signal.aborted) return;
      void loadExpected(undefined, controller.signal, true);
    }, delay);
    return () => window.clearTimeout(timer);
  }, [loadExpected, expectedGate, retryBusy, expected, expectedPoll.failureSincePerfMs, expectedPoll.failed, expectedPoll.displayPerfMs, expectedAgeExpired, expectedRefreshTick]);
  const collectorsPendingPerf = collectorsPoll.failureSincePerfMs !== null && !collectorsPoll.failed ? collectorsPoll.failureSincePerfMs : null;
  const collectorsDisplayPerfNow = stablePresentationPerfNow(collectorsPoll.displayPerfMs, collectorsPendingPerf, performance.now());

  async function fetchFreshExpectedRow(row: ExpectedCoordinateRow): Promise<{ page: ExpectedCoordinatePage; row: ExpectedCoordinateRow }> {
    const filters: Record<string, string> = {};
    if (expectedSymbol.trim()) filters.symbol = expectedSymbol.trim();
    if (expectedTimeframe) filters.timeframe = expectedTimeframe;
    const fetchPage = async (query: Record<string, string>, cursor?: string) => {
      try { return await retryOnceOn503(() => getExpectedCoordinates(expectedOwner, query, cursor)); }
      catch (cause) {
        if (!cursor || !(cause instanceof ApiError) || cause.statusCode !== 410) throw cause;
        return await retryOnceOn503(() => getExpectedCoordinates(expectedOwner, query, undefined));
      }
    };
    expectedSequence.current += 1;
    let fresh = await fetchPage(filters, expCur.current);
    let found = findFreshExpectedRow(fresh.rows, row);
    if (!found) {
      fresh = await fetchPage({ ...filters, symbol: row.identity.symbol, timeframe: row.identity.timeframe }, undefined);
      found = findFreshExpectedRow(fresh.rows, row);
    }
    if (fresh.projection_stale) {
      recordExpectedFailure("수집 스냅샷을 최신으로 갱신하지 못했습니다. 잠시 후 새로고침해 주세요.", performance.now(), fresh);
      throw new Error("수집 스냅샷을 최신으로 갱신하지 못했습니다. 잠시 후 다시 시도해 주세요.");
    }
    if (!found) throw new Error("최신 수집 목록에서 해당 항목을 찾지 못했습니다. 새로고침 후 다시 시도해 주세요.");
    recordExpectedSuccess(fresh);
    setExpectedActionError("");
    setExpectedNotice("최신 스냅샷으로 갱신한 뒤 다시 수집을 요청했습니다.");
    setClock(Date.now());
    return { page: fresh, row: found };
  }

  async function retryCoordinate(row: ExpectedCoordinateRow) {
    if (retryBusy) return;
    setRetryBusy(row.coordinate_id); setExpectedActionError("");
    try {
      let snapshot = expected;
      let target = row;
      if (expectedRetryNeedsFreshSnapshot({
        hasSnapshot: expected !== null,
        expired: expectedAgeExpired,
        untrusted: expectedUntrusted,
        projectionStale: expected?.projection_stale ?? null,
      })) {
        const fresh = await fetchFreshExpectedRow(row);
        snapshot = fresh.page;
        target = fresh.row;
      }
      const revision = target.retry.coordinate_revision;
      if (!snapshot || !revision) throw new Error("이 항목은 지금 다시 수집할 수 없습니다. 목록을 새로고침해 주세요.");
      const idempotencyKey = `coordinate-retry-${safeRandomUUID()}`;
      const challenge = await issueOperatorChallenge("", {
        operation_class: "ingestion_coordinate_retry",
        scope: { coordinate_ref: await coordinateRetryRef(target) },
        idempotency_key: idempotencyKey,
      });
      const receipt = await requestCoordinateRetry("", {
        schema_version: 1,
        owner: target.owner,
        origin_campaign_id: target.snapshot_campaign_id,
        coordinate_id: target.coordinate_id,
        coordinate_revision: revision,
        snapshot_id: snapshot.snapshot_id,
        idempotency_key: idempotencyKey,
        challenge_id: challenge.challenge_id,
      });
      setRetryByCoordinate(previous => ({ ...previous, [target.coordinate_id]: receipt }));
      await loadExpected();
    } catch (cause) {
      setExpectedActionError(cause instanceof ApiError ? formatOperatorError(cause) : cause instanceof Error ? cause.message : formatOperatorError(cause));
      if (cause instanceof ApiError && [409, 410].includes(cause.statusCode)) await loadExpected();
    } finally {
      setRetryBusy("");
    }
  }

  async function runCollector(action: "drain" | "resume") {
    if (collectorBusy) return;
    setCollectorBusy(true); setCollectorNotice("");
    try {
      await collectorAction(action, "");
      setCollectorNotice(action === "drain" ? "수집 일시 정지를 요청했습니다. 정지 완료 확인을 기다려 주세요." : "수집 재개를 요청했습니다.");
      setCollectorTick(t => t + 1);
    } catch (cause) { setCollectorNotice(formatOperatorError(cause)); }
    finally { setCollectorBusy(false); }
  }

  async function refreshMaster(market: "kr" | "us") {
    if (masterBusy) return;
    setMasterBusy(market);
    setMasterResults(previous => ({ ...previous, [market]: "갱신 중" }));
    try {
      const idempotencyKey = `symbols-${market}-${safeRandomUUID()}`;
      const scope = { asset: `equity_${market}` };
      const challenge = await issueOperatorChallenge("", {
        operation_class: `symbols_collect_${market}`,
        scope,
        idempotency_key: idempotencyKey,
      });
      const result = await collectSymbolMaster(market, "", {
        scope, idempotency_key: idempotencyKey, challenge_id: challenge.challenge_id,
      });
      if (!result.success) throw new Error(result.errors.map(reason => userMessage(reason, "종목 목록을 갱신하지 못했습니다.")).join(" · ") || "종목 목록을 갱신하지 못했습니다.");
      setMasterResults(previous => ({ ...previous, [market]: `갱신 완료 · ${result.total_count.toLocaleString()}행 · ${statusTimestamp(result.updated_at, "시각 미확인")}` }));
      window.dispatchEvent(new Event("symbols-collected"));
      void refresh();
    } catch (cause) {
      setMasterResults(previous => ({ ...previous, [market]: `갱신 실패 · ${statusTimestamp(new Date().toISOString())} · ${formatOperatorError(cause)}` }));
    } finally {
      setMasterBusy("");
    }
  }

  const tile = (name: string, value: unknown) => <div className="ds-stat"><div className="ds-stat-label">{name}</div><div className="ds-stat-value">{typeof value === "number" ? value.toLocaleString("ko-KR") : "—"}</div></div>;
  const maintenanceNotice = autoBasisReimportMaintenanceText(status?.autoBasisReimportMaintenance, clock || Date.now());
  const summaryLoading = status === null && !summaryPoll.failed && summaryPoll.failureSincePerfMs === null;
  const pausedByCollector = summaryShowsPaused(status) && !(status?.autoBasisReimportMaintenance?.status === "ok" && status.autoBasisReimportMaintenance.value !== null);
  const oldBadRowsTotal = badRows?.status === "ready" && badRows.oldKr !== undefined && badRows.oldUs !== undefined && badRows.oldKr !== null && badRows.oldUs !== null
    ? badRows.oldKr + badRows.oldUs
    : undefined;
  return (
    <div className="mr-page">
      <DataStatusTabs active="overview" badRowsCount={oldBadRowsTotal} />

      {pausedByCollector ? (
        <div className="mr-banner mr-banner--info" role="status">
          <span>수집이 잠시 멈춰 있어요.</span>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={collectorBusy} onClick={() => void runCollector("resume")}>수집 재개</button>
        </div>
      ) : null}

      <SymbolQuickCheckCard observations={status} />

      <IngestionObservationCards
        observations={status}
        freshness={observationFreshness}
        loading={summaryLoading}
        progress={progressPoll.data}
        badRows={badRows}
        onRetry={() => void refresh()}
      />

      {maintenanceNotice ? <section className="ds-card mr-card" role="status">
        <p className="mr-status-line">{maintenanceNotice.headline}</p>
        {maintenanceNotice.detail ? <p className="mr-caption">{maintenanceNotice.detail}</p> : null}
      </section> : null}

      <details className="ds-card mr-card mr-details">
        <summary>수동 수집·목록 갱신</summary>
        <div className="mr-details-body">
          <section className="mr-detail-box mr-stack">
            <div>
              <h2 className="mr-section-title">종목 목록 갱신</h2>
              <details>
                <summary className="ds-muted">안내 보기</summary>
                <p className="ds-muted">한국투자증권 종목 목록을 갱신합니다. 국내 목록은 수집 대상에 즉시 반영됩니다. 넥스트레이드 거래 종목은 별도로 관리합니다.</p>
              </details>
            </div>
            <div className="mr-inline-controls">
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!!masterBusy} onClick={() => void refreshMaster("kr")}>{masterBusy === "kr" ? "국내 주식 목록 갱신 중" : "국내 주식 종목 목록 갱신"}</button>
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!!masterBusy} onClick={() => void refreshMaster("us")}>{masterBusy === "us" ? "미국 주식 목록 갱신 중" : "미국 주식 종목 목록 갱신"}</button>
            </div>
            <div role="status" aria-live="polite">
              {masterResults.kr ? <p className="mr-status-line">국내 주식: {masterResults.kr}</p> : null}
              {masterResults.us ? <p className="mr-status-line">미국 주식: {masterResults.us}</p> : null}
            </div>
          </section>

          <section className="mr-detail-box mr-stack">
            <h2 className="mr-section-title">수집기 제어</h2>
            <CollectorControlBar collectors={collectors} fresh={collectors !== null && !collectorsPoll.failed && collectorsPoll.displayPerfMs !== null && collectorsDisplayPerfNow - collectorsPoll.displayPerfMs < INGESTION_FAILURE_GRACE_MS} busy={collectorBusy} summaryPausedFallback={!observationFreshness.readFailed && summaryShowsPaused(status)} onDrain={() => void runCollector("drain")} onResume={() => void runCollector("resume")} onRefresh={() => setCollectorTick(t => t + 1)} />
            {collectorsPoll.failed && collectorsPoll.pendingError ? <p role="alert" className="ds-negative">{collectorsPoll.pendingError} · {lastSuccessLabel(collectorsPoll.lastSuccessAtMs)}</p> : null}
            {collectorNotice ? <p role="status" className="mr-status-line">{collectorNotice}</p> : null}
          </section>

          <ManualIngestionPanel />
        </div>
      </details>

      <details className="ds-card mr-card mr-details" open={drillOpen} onToggle={event => setDrillOpen(event.currentTarget.open)}>
        <summary>시장·주기별 상세</summary>
        <div className="mr-details-body">
          <TimeframeProgressTable observations={status} poll={progressPoll} onOpenIssues={openIssues} />
          <div className="mr-detail-box mr-stack" aria-label="종목·구간 상세 조회 및 재수집">
            <div className="mr-tabs" role="tablist" aria-label="데이터 상세 보기">
              <div className="ds-segment">
                <button type="button" role="tab" aria-selected={activeTab === "issues"} className={activeTab === "issues" ? "is-active" : undefined} onClick={() => setActiveTab("issues")}>보류·누락 항목</button>
                <button type="button" role="tab" aria-selected={activeTab === "expected"} className={activeTab === "expected" ? "is-active" : undefined} onClick={() => setActiveTab("expected")}>종목별 보관 데이터 확인</button>
                <button type="button" role="tab" aria-selected={activeTab === "history"} className={activeTab === "history" ? "is-active" : undefined} onClick={() => setActiveTab("history")}>고급: 요청 처리 이력</button>
              </div>
            </div>

            {activeTab === "issues" ? <CoordinateIssuesPanel embedded observations={status} freshness={observationFreshness} /> : null}

            {activeTab === "expected" ? <div className="mr-stack">
              <div>
                <h2 className="mr-section-title">종목별 보관 데이터 확인</h2>
                <p className="ds-muted">종목별 수집 내역과 저장된 자료를 확인합니다. 코드를 지우면 당시 전체 목록을 봅니다. 수집 기록의 건수와 현재 저장된 자료의 건수는 다를 수 있습니다.</p>
              </div>
              <div className="mr-row">
                <select className="ds-select" aria-label="수집 항목 시장" value={expectedOwner} onChange={event => { setExpectedOwner(event.target.value as ExpectedCoordinatePage["owner"]); setExpectedSymbol(event.target.value === "kr_incremental" ? "005930" : "AAPL"); }}>
                  <option value="kr_incremental">국내 주식 전체 수집 항목</option><option value="us_incremental">미국 주식 전체 수집 항목</option><option value="us_period_incremental">미국 주식 주·월·연봉 수집 항목</option>
                </select>
                <input className="ds-input" aria-label="수집 항목 종목 코드" maxLength={128} value={expectedSymbol} onChange={event => setExpectedSymbol(event.target.value)} placeholder="종목 코드 정확히 입력" />
                <select className="ds-select" aria-label="수집 항목 봉 주기" value={expectedTimeframe} onChange={event => setExpectedTimeframe(event.target.value)}>
                  <option value="">모든 주기</option>{INGESTION_TIMEFRAMES.map(value => <option key={value} value={value}>{candlePeriodLabel(value)}</option>)}
                </select>
                <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={expectedLoading} onClick={() => void loadExpected()}>최신 상태 새로고침</button>
              </div>
              {expectedNotice && <p role="status" className="mr-status-line">{expectedNotice}</p>}
              {expected?.authority === "campaign_scope_blocked" ? <p role="status" className="mr-status-line">수집이 막혀 있어 조회 대상이 아직 없습니다: {coordinateStateLabel(expected.reason ?? "campaign_scope_blocked")} · {expected.blocker_count ?? 0}건</p> : null}
              {expectedPoll.failed && expectedPoll.pendingError ? <p role="alert" className="ds-negative">{expectedPoll.pendingError} · {lastSuccessLabel(expectedPoll.lastSuccessAtMs)}</p> : null}
              {expectedActionError ? <p role="alert" className="ds-negative">{expectedActionError}</p> : null}
              <div role="status" className="mr-kv-grid">
                {tile("조회 대상", expected?.total)}{tile("자료 확인 완료", expected?.counts.certified)}{tile("미완료", expected?.counts.incomplete)}{tile("자료 확인 필요", expected?.counts.unavailable)}{tile("충돌", expected?.counts.conflict)}
              </div>
              {expectedAgeExpired && expected && !expectedPoll.failed ? <p className="mr-muted">스냅샷이 오래되었습니다. 다시 수집을 누르면 최신 상태를 자동으로 다시 확인한 뒤 요청합니다.</p> : null}
              <div className="mr-table-scroll"><table className="ds-table ing-table mr-table-fixed">
                <thead><tr><th>수집 항목</th><th>진행 상태</th><th>저장 자료</th><th>재수집</th></tr></thead>
                <tbody>{expected?.rows.map(row => {
                  const retry = retryByCoordinate[row.coordinate_id];
                  const terminalStale = retry && ["superseded", "expired"].includes(retry.state);
                  const activeRetry = retry && ["queued", "queued_for_next_window", "waiting", "running"].includes(retry.state);
                  return <tr key={row.row_id}>
                    <td><strong>{nameOf(row.identity.market, row.identity.symbol, row.identity.asset) || "종목명 미확인"}</strong><br /><small className="ds-muted">{`${row.identity.symbol} · `}{formatVenueDisplay(row.identity.venue, row.identity.market)} · {candlePeriodLabel(row.identity.timeframe)} · {bucketLabel(row.identity.bucket_id)}</small></td>
                    <td><span className="ds-badge ds-badge--muted">{row.reported.execution_state == null ? "개별 처리 기록 없음" : coordinateStateLabel(row.reported.execution_state)}</span><br /><small className="ds-muted">{row.reported.coverage_state == null ? "수집 결과 기록 없음" : coordinateStateLabel(row.reported.coverage_state)}</small><ReimportFailureDetails identity={row.identity} errorClass={row.reported.last_error_class} /></td>
                    <td>{(() => { const ev = expectedEvidencePresentation(row.evidence, expectedUntrusted); return <>{ev.scopeTooLarge ? <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setExpectedSymbol(row.identity.symbol)}>이 종목 자료 확인</button> : null}<span className={`ds-badge ds-badge--${ev.tone}`}>{ev.badge}</span><br /><small className="ds-muted">{ev.note}</small></>; })()}</td>
                    <td>
                      {retry ? <div><span className="ds-badge ds-badge--muted">{coordinateStateLabel(retry.state)}</span>{retry.reason ? ` ${coordinateStateLabel(retry.reason)}` : ""}<br /><small className="ds-muted">{attemptsText(retry.attempts, row.retry.native_owner)}</small></div> : null}
                      {row.retry.supported && row.retry.eligible && !terminalStale ? <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={retryBusy === row.coordinate_id || Boolean(activeRetry)} onClick={() => void retryCoordinate(row)}>{retryBusy === row.coordinate_id ? "재수집 확인 중" : "다시 수집"}</button> : <small className="ds-muted">{coordinateStateLabel(row.retry.reason ?? "재시도 불가")}</small>}
                      {retry?.not_before ? <small className="ds-muted"><br />다음 가능 {shortTime(retry.not_before, retry.not_before)}</small> : null}
                    </td>
                  </tr>;
                })}</tbody>
              </table></div>
              <div className="mr-inline-controls"><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={expectedLoading || expTrail.length === 0} onClick={() => { const prev = expTrail[expTrail.length - 1]; setExpTrail(t => t.slice(0, -1)); expCur.current = prev; void loadExpected(prev); }}>이전</button><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={expectedLoading || !expected?.next_cursor} onClick={() => { const from = expCur.current; setExpTrail(t => [...t, from]); expCur.current = expected?.next_cursor ?? undefined; void loadExpected(expected?.next_cursor ?? undefined); }}>다음 (20줄씩)</button></div>
            </div> : null}

            {activeTab === "history" ? <div className="mr-stack">
              <div>
                <h2 className="mr-section-title">고급: 요청 처리 이력</h2>
                <p className="ds-muted">{detailOwner !== "ectl" ? "수집기가 보관한 항목별 기록입니다. 재시도 횟수는 현재 재시도 기간 기준입니다." : "행 수는 수집 요청에 기록된 저장 건수로, 현재 파일의 행 수와 다를 수 있습니다."}</p>
              </div>
              <div className="mr-row">
                <select className="ds-select" aria-label="관측 원천" value={detailOwner} onChange={event => { setDetailOwner(event.target.value as ObservationOwner); setFilterState(""); }}>
                  <option value="ectl">요청 처리 이력</option><option value="kr_incremental">국내 주식 수집 기록</option><option value="us_incremental">미국 주식 수집 기록</option><option value="us_period_incremental">미국 주식 기간봉 수집 기록</option>
                </select>
                <input className="ds-input" aria-label="목록 종목 코드" maxLength={128} value={filterSymbol} onChange={event => setFilterSymbol(event.target.value)} placeholder="종목 코드 정확히 입력" />
                <select className="ds-select" aria-label="목록 상태 필터" value={filterState} onChange={event => setFilterState(event.target.value)}>
                  <option value="">모든 상태</option>
                  {(detailOwner === "ectl" ? ["new", "queued", "running", "pausing", "paused", "completed", "failed"] : ["complete_ls", "complete_kis", "no_trade_proved", "not_expected", "missing_retryable", "fallback_unsupported", "quarantined", "recovery_conflict", "missing_terminal", "supply_unavailable", "target_removed", "provider_gap_unhandled", "provider_gap_excluded"]).map(value => <option key={value} value={value}>{coordinateStateLabel(value)}</option>)}
                </select>
              </div>
              {detailNotice && <p role="status" className="mr-status-line">{detailNotice}</p>}
              {detailPoll.failed && detailPoll.pendingError ? <p role="alert" className="ds-negative">{detailPoll.pendingError} · {lastSuccessLabel(detailPoll.lastSuccessAtMs)}</p> : null}
              <div className="ds-muted">조건에 맞는 수집 기록 <strong>{page?.total?.toLocaleString("ko-KR") ?? "—"}</strong>건 · 이번 페이지 {page?.returned_count ?? "—"}건</div>
              <div className="mr-table-scroll"><table className="ds-table ing-table mr-table-fixed">
                <thead><tr><th>종목·시장·주기</th><th>상태</th><th>수집 출처</th><th>저장 내역</th><th>오류 원인</th></tr></thead>
                <tbody>{page?.rows.map(row => {
                  const key = (row.key ?? row) as Record<string, unknown>;
                  return <tr key={String(row.row_id)}><td><strong>{nameOf(key.market, String(key.symbol), key.asset) || "종목명 미확인"}</strong><br /><small className="ds-muted">{`${String(key.symbol)} · `}{formatVenueDisplay(String(key.venue ?? key.market), String(key.market ?? ""))} · {candlePeriodLabel(String(key.timeframe))}</small></td>
                    <td><span className="ds-badge ds-badge--muted">{coordinateStateLabel(row.state ?? row.execution_state)}</span>{row.coverage_state ? <><br /><small className="ds-muted">{coordinateStateLabel(row.coverage_state)}</small></> : null}</td>
                    <td>{row.source === "ls" ? "LS 증권" : row.source === "kis" ? "한국투자증권" : "기록 없음"}</td>
                    <td>{detailOwner === "ectl" ? `저장 ${Number(row.durable_rows_written).toLocaleString("ko-KR")}행` : <details><summary>수집 자료 {Array.isArray(row.proof_ids) ? row.proof_ids.length : "—"}개</summary>
                      <small className="ds-muted">{attemptsText(row.attempts, row.owner)}<br />다음 시도 {shortTime(row.next_retry_at, "없음")} · 해결 {shortTime(row.resolved_at, "없음")}<br />자동 재시도 대기 {row.was_isolated === true ? "있음" : "없음"} · {formatTxIdDisplay(row.tx_id, row.tx_id_reason)}</small>
                    </details>}</td>
                    <td>{detailOwner === "ectl" ? coordinateStateLabel(row.last_error_class) : coordinateFailureText(row)}</td></tr>;
                })}</tbody>
              </table></div>
              <div className="mr-inline-controls">
                <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={detailLoading} onClick={() => void loadPage()}>처음부터 갱신</button>
                <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={detailLoading || trail.length === 0} onClick={() => { const prev = trail[trail.length - 1]; setTrail(t => t.slice(0, -1)); cur.current = prev; void loadPage(prev); }}>이전</button>
                <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={detailLoading || !page?.next_cursor} onClick={() => { const from = cur.current; setTrail(t => [...t, from]); cur.current = page?.next_cursor ?? undefined; void loadPage(page?.next_cursor ?? undefined); }}>다음 (20줄씩)</button>
              </div>
            </div> : null}
          </div>
        </div>
      </details>
    </div>
  );
}
