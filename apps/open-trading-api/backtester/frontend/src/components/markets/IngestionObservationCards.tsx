/** N7-§9-O shares the exact completion predicate between both status panels.
 * A percentage, terminal request, failed poll, or stale checkpoint cannot
 * certify coverage. Local expiry uses monotonic time and performs no I/O.
 *
 * Fable Track 2: two-line KR/US freshness bars, 단일 확인 필요 구획, 자동 처리 중 접힘 상세.
 * fail-closed와 15초 신선도 계약은 그대로 유지한다. */
import { useEffect, useRef, useState } from "react";
import Link from "next/link";
import { statusTimestamp } from "../../lib/display";
import { aggregateCoverageMatrix, basisReimportHref, isMarketIncrementalUpdateActive, shortTime } from "../../lib/api/ingestion-display";
import { campaignHealth, coordinateStateLabel, issueKindLabel, OBSERVATION_OWNERS, type ObservationFreshness, type ObservationView } from "../../lib/api/ingestion-observability";
import { initialOwnerStaleStability, lastSuccessLabel, stablePresentationPerfNow, stabilizeObservationOwners } from "../../lib/api/ingestion-stability";
import { formatRate, resolveBackfillDisplay, type TimeframeProgress } from "../../lib/api/timeframe-progress";
import { BasisChangePanel } from "./BasisChangePanel";

export type BadRowSummaryState = {
  status: "loading" | "ready" | "failed";
  kr: number | null;
  us: number | null;
  oldKr?: number | null;
  oldUs?: number | null;
};

const MARKET_OWNERS = ["kr_incremental", "us_incremental"] as const;
const RETRY_REASON_LABELS: Record<string, string> = {
  generation_busy: "다른 작업과 겹쳐 대기",
  provider_transient: "증권사 응답 지연",
  provider_empty: "증권사 응답에 봉 없음",
  provider_response_invalid: "증권사 응답 형식 오류",
  kis_page_cap: "조회 한도 도달",
  retry_exhausted: "재시도 횟수 소진",
  ls_period_unconfirmed: "기간봉 확인 필요",
  kis_scale_mismatch: "가격 기준 불일치",
  basis_other: "가격 기준 불일치",
  ls_missing_outblock: "증권사 응답 누락",
  supply_unavailable: "증권사 자료 제공 불가",
  fallback_unsupported: "대체 조회 미지원",
  recovery_conflict: "저장 기록 충돌",
  target_unproven: "목표 구간 확인 필요",
  integrity_rejected: "자료 오류로 저장 보류",
  nonpositive_price: "0 이하 가격",
  other: "그 밖의 사유",
};
const retryReasonLabel = (kind: string) => RETRY_REASON_LABELS[kind] ?? issueKindLabel(kind);
const safeStateLabel = (value: unknown) => coordinateStateLabel(value).replace("상태 미확인", "원인 미확인");

export function IngestionObservationCards({
  observations,
  freshness,
  loading = false,
  progress = null,
  badRows = null,
  onRetry,
}: {
  observations: ObservationView | null;
  freshness: ObservationFreshness;
  loading?: boolean;
  progress?: TimeframeProgress | null;
  badRows?: BadRowSummaryState | null;
  onRetry?: () => void;
}) {
  const [clockMs, setClockMs] = useState(() => performance.now());
  const stabilityRef = useRef(initialOwnerStaleStability());
  const pending = freshness.pendingFailure === true && freshness.receivedAtMs !== null;
  const nowMs = stablePresentationPerfNow(
    freshness.receivedAtMs,
    pending ? freshness.failureSincePerfMs ?? null : null,
    Math.max(clockMs, freshness.receivedAtMs ?? 0),
  );
  const failureVisible = freshness.readFailed || freshness.failureShown === true;
  const stabilized = stabilizeObservationOwners(observations, freshness, nowMs, stabilityRef.current);
  const graceExpiries = stabilized.graceExpiryPerfMs;
  useEffect(() => {
    stabilityRef.current = stabilized.state;
  });
  useEffect(() => {
    // 실패 유예 동안에는 실패 시작 시각(단조)에 표시를 고정한다. 이미 15초를 넘긴 창은 되감지 않는다.
    if (freshness.pendingFailure && freshness.receivedAtMs !== null) return;
    // Wake precisely when an owner-level stale grace expires or when the
    // earliest still-fresh block expires, even when polling hangs or the tab
    // is hidden. Visibility also rechecks suspended tabs.
    const refresh = () => setClockMs(performance.now());
    const remaining = OBSERVATION_OWNERS.flatMap(owner => {
      const expiry = graceExpiries[owner];
      if (expiry !== undefined) return [Math.max(0, expiry - performance.now()) + 1];
      const block = observations?.[owner];
      if (block?.status !== "ok" || block.value.projection_age_ms === null || freshness.receivedAtMs === null) return [];
      const delay = 15_000 - block.value.projection_age_ms - (performance.now() - freshness.receivedAtMs);
      if (delay >= 0) return [delay + 1];
      // A response can cross the expiry boundary after render but before this
      // effect commits. Recheck once when the rendered clock still showed it
      // as fresh; otherwise a pending poll could leave the badge green forever.
      const renderedAge = block.value.projection_age_ms + (nowMs - freshness.receivedAtMs);
      return renderedAge <= 15_000 ? [0] : [];
    });
    const timer = remaining.length ? window.setTimeout(refresh, Math.min(...remaining)) : undefined;
    document.addEventListener("visibilitychange", refresh);
    return () => { if (timer !== undefined) window.clearTimeout(timer); document.removeEventListener("visibilitychange", refresh); };
  }, [observations, freshness, clockMs, nowMs, graceExpiries]);

  const initialLoading = loading && observations === null && !failureVisible;
  if (initialLoading) {
    return (
      <section aria-label="시세 데이터 수집 상태" className="mr-stack" aria-busy="true">
        <div className="mr-skeleton-block">
          {["국내", "미국"].map(label => (
            <div key={label} className="mr-progress-row">
              <span>{label}</span>
              <span className="mr-skeleton-line mr-skeleton-line--wide" />
              <span className="mr-skeleton-line mr-skeleton-line--short" />
              <span />
            </div>
          ))}
        </div>
        <div className="mr-skeleton-block">
          <span className="mr-skeleton-line mr-skeleton-line--wide" />
          <span className="mr-skeleton-line mr-skeleton-line--short" />
        </div>
      </section>
    );
  }

  const views = OBSERVATION_OWNERS.map(owner => {
    const block = observations?.[owner] ?? { status: "unavailable" as const };
    return { owner, block, view: stabilized.views[owner], health: campaignHealth(block, observations?.servedAt, freshness, nowMs) };
  });
  const viewOf = (owner: typeof OBSERVATION_OWNERS[number]) => views.find(item => item.owner === owner)!;

  const coverageRows = progress ? aggregateCoverageMatrix(progress, observations) : [];
  const marketSummary = MARKET_OWNERS.map(owner => {
    const entry = viewOf(owner);
    const value = entry.block.status === "ok" ? entry.block.value : null;
    const market = owner === "kr_incremental" ? "kr" : "us";
    const daily = coverageRows.find(row => row.market === market && row.timeframe.toUpperCase() === "D");
    const dailyCoverage = entry.block.status === "ok" && daily && daily.targetCount > 0 ? `${daily.securedPct.toFixed(1)}%` : entry.view.coverage;
    const targetCount = daily?.targetCount ?? (market === "kr" ? progress?.markets.find(m => m.market === "kr")?.target_daily_symbols : progress?.markets.find(m => m.market === "us")?.target_daily_symbols) ?? null;
    return { owner, entry, value, market, dailyCoverage, targetCount, daily };
  });

  const statusUnavailable = failureVisible || (observations === null && !loading);

  const progressRows = (["kr", "us"] as const).map(market => {
    const owner = market === "kr" ? "kr_incremental" : "us_incremental";
    const entry = viewOf(owner);
    const summary = marketSummary.find(item => item.market === market);
    const marketProgress = progress?.markets.find(item => item.market === market) ?? null;
    const value = entry.block.status === "ok" ? entry.block.value : null;
    let pct: number | null = null;
    if (!statusUnavailable) {
      if (summary?.daily && summary.daily.targetCount > 0) pct = summary.daily.securedPct;
      else if (value && value.coverage_rate_percent !== null) pct = value.coverage_rate_percent;
      else if (marketProgress) {
        const dailyRow = marketProgress.rows.find(row => row.timeframe.toUpperCase() === "D");
        pct = dailyRow?.progress_percent ?? null;
      }
    }
    const backfill = marketProgress?.backfill ?? null;
    const backfillDisplay = backfill ? resolveBackfillDisplay(backfill, { observedAt: progress?.observed_at, updateRunning: marketProgress?.update?.running === true, incrementalUpdateActive: isMarketIncrementalUpdateActive(observations, market) }) : null;
    const isTrulyComplete = entry.view.complete && (pct === null || pct >= 99.95);
    const remainingText = statusUnavailable
      ? ""
      : backfill && (backfill.running || backfill.eta_status === "yielded")
        ? backfillDisplay!.summaryText
        : summary?.daily && summary.daily.remainingCount > 0
          ? `남은 ${summary.daily.remainingCount.toLocaleString("ko-KR")}종목`
          : backfill && backfill.total > backfill.done
            ? `남은 ${(backfill.total - backfill.done).toLocaleString("ko-KR")}건`
            : isTrulyComplete
              ? "모두 최신"
              : progress === null
                ? "세부 현황 확인 중"
                : entry.view.label || "나머지 확인 중";
    return {
      market,
      label: market === "kr" ? "국내" : "미국",
      entry,
      pct,
      targetCount: summary?.targetCount ?? null,
      remainingText,
      rateText: backfill?.running && backfillDisplay?.showRate ? formatRate(backfill.rate_per_hour) : null,
    };
  });

  const issueEntries = (owner: typeof OBSERVATION_OWNERS[number]) => {
    const entry = viewOf(owner);
    if (entry.block.status !== "ok") return [];
    const counts = entry.block.value.issue_counts;
    if (!counts) return [];
    return Object.entries(counts).filter(([, count]) => count > 0).map(([kind, count]) => ({ owner, kind, count }));
  };
  const krIssues = issueEntries("kr_incremental");
  const usIssues = [...issueEntries("us_incremental"), ...issueEntries("us_period_incremental")];
  const allIssues = [...krIssues, ...usIssues].sort((a, b) => b.count - a.count || a.kind.localeCompare(b.kind));
  const heldTotal = allIssues.reduce((sum, item) => sum + item.count, 0);
  const krHeld = krIssues.reduce((sum, item) => sum + item.count, 0);
  const usHeld = usIssues.reduce((sum, item) => sum + item.count, 0);
  const remainingIssues = allIssues.slice(5).reduce((sum, item) => sum + item.count, 0);
  const blockerTotal = marketSummary.reduce((sum, item) => {
    const v = item.entry.block.status === "ok" ? item.entry.block.value : null;
    return sum + (v?.blocker_count ?? 0);
  }, 0);
  const paused = marketSummary.some(item => item.value?.stopped_reason === "collectors_paused");

  const badRowsTotal = badRows?.status === "ready" && badRows.kr !== null && badRows.us !== null ? badRows.kr + badRows.us : null;
  const oldUnhandledTotal = badRows?.status === "ready" && badRows.oldKr !== undefined && badRows.oldUs !== undefined && badRows.oldKr !== null && badRows.oldUs !== null
    ? badRows.oldKr + badRows.oldUs
    : null;
  const basisValue = observations?.basisChanges?.status === "ok" ? observations.basisChanges.value : null;
  const basisTotal = basisValue?.total ?? 0;
  const basisItems = basisValue?.items ?? [];
  const basisActionable = basisItems.find(item => item.auto_reimport !== "reimporting" && !item.receiving) ?? basisItems[0] ?? null;
  const basisHref = basisActionable ? basisReimportHref(basisActionable) : "/markets/candle-reimport";
  const attentionCount = (basisTotal > 0 ? 1 : 0) + ((oldUnhandledTotal ?? 0) > 0 ? 1 : 0);

  return (
    <section aria-label="시세 데이터 수집 상태" className="mr-stack">
      {statusUnavailable ? (
        <div className="mr-inline-controls" role="status">
          <span>수집 상태를 확인하지 못했어요</span>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={onRetry}>
            다시 확인
          </button>
          <span className="mr-caption">{lastSuccessLabel(freshness.lastSuccessAtMs ?? null)}</span>
        </div>
      ) : null}
      {paused && !failureVisible ? (
        <p className="mr-status-line">수집이 일시 정지되어 저장된 기록을 기준으로 표시하고 있어요.</p>
      ) : null}

      <div className="mr-progress-rows" aria-label="국내·미국 최신화 진행">
        {progressRows.map(row => (
          <div key={row.market} className="mr-progress-row" data-market-row={row.market} data-coverage-complete={row.entry.view.complete ? "true" : "false"}>
            <strong>{row.label}</strong>
            <progress className="mr-progress" max={100} value={row.pct === null ? 0 : Math.min(100, Math.max(0, row.pct))} aria-label={`${row.label} 최신화 진행률`} />
            <span>
              <strong>{row.pct === null ? "—" : `${row.pct.toFixed(1)}%`} 최신</strong>
              {row.targetCount !== null ? ` (${row.targetCount.toLocaleString("ko-KR")}종목 중)` : ""}
            </span>
            <span className="mr-caption">{row.remainingText}</span>
          </div>
        ))}
      </div>

      <section className="ds-card mr-card" aria-label="확인이 필요해요">
        <div className="mr-row mr-row--between">
          <h2 className="mr-section-title">확인이 필요해요 ({attentionCount})</h2>
        </div>
        {attentionCount === 0 ? (
          <p className="mr-status-line">모두 최신이에요.</p>
        ) : (
          <ul className="mr-attention-list">
            {basisTotal > 0 ? (
              <li className="mr-attention-item">
                <p>
                  <strong>주가 기준이 바뀐 종목 {basisTotal.toLocaleString("ko-KR")}건</strong> (액면분할·배당) — 다시 받기 전에는 옛 가격이 섞일 수 있어요
                </p>
                <Link className="ds-btn ds-btn--primary ds-btn--sm" href={basisHref}>
                  다시 받기
                </Link>
              </li>
            ) : null}
            {oldUnhandledTotal !== null && oldUnhandledTotal > 0 ? (
              <li className="mr-attention-item">
                <p>
                  <strong>7일 넘게 채워지지 않은 빈 봉 {oldUnhandledTotal.toLocaleString("ko-KR")}건</strong>
                </p>
                <Link className={`ds-btn ${basisTotal > 0 ? "ds-btn--secondary" : "ds-btn--primary"} ds-btn--sm`} href="/provider-bad-rows">
                  확인하기
                </Link>
              </li>
            ) : null}
          </ul>
        )}
        {basisValue && (basisValue.total > 0 || basisValue.items.length > 0 || basisValue.error) ? (
          <details className="mr-details">
            <summary>주가 기준 변동 종목 자세히</summary>
            <div className="mr-details-body">
              <BasisChangePanel observations={observations} embedded />
            </div>
          </details>
        ) : null}
      </section>

      <details className="mr-details ds-card mr-card">
        <summary>
          자동으로 처리 중이에요 — 기다리면 됩니다 (자동 재시도 {heldTotal.toLocaleString("ko-KR")} · 걸러낸 오류 봉 {badRowsTotal === null ? "—" : badRowsTotal.toLocaleString("ko-KR")})
        </summary>
        <div className="mr-details-body">
          <p className="mr-caption">걸러낸 오류 봉은 백테스트 가격에 섞이지 않고 그 날짜만 비어 있습니다. 아래 사유는 자동으로 다시 받을 항목을 사람이 읽는 말로 묶은 것입니다.</p>
          {allIssues.length > 0 ? (
            <>
              {krIssues.length > 0 ? <p className="mr-status-line">국내: {krIssues.map(item => `${retryReasonLabel(item.kind)} ${item.count.toLocaleString("ko-KR")}`).join(" · ")}</p> : null}
              {usIssues.length > 0 ? <p className="mr-status-line">미국: {usIssues.map(item => `${retryReasonLabel(item.kind)} ${item.count.toLocaleString("ko-KR")}`).join(" · ")}</p> : null}
              <div className="mr-chip-row">
                {allIssues.slice(0, 5).map(({ owner, kind, count }) => (
                  <Link key={`${owner}:${kind}`} className="ds-badge ds-badge--muted" href={`/markets/candle-store?owner=${owner}&kind=${encodeURIComponent(kind)}#coordinate-issues`}>
                    {retryReasonLabel(kind)} {count.toLocaleString("ko-KR")}
                  </Link>
                ))}
                {remainingIssues > 0 ? <span className="ds-badge ds-badge--muted">그 외 {remainingIssues.toLocaleString("ko-KR")}</span> : null}
              </div>
            </>
          ) : (
            <p className="mr-status-line">지금 자동으로 다시 시도하는 항목이 없어요.</p>
          )}
          <p className="mr-caption">국내 {krHeld.toLocaleString("ko-KR")}건 · 미국 {usHeld.toLocaleString("ko-KR")}건 · 범위 확인 필요 {blockerTotal.toLocaleString("ko-KR")}건</p>
          <Link className="ds-link" href="/provider-bad-rows">오류·빈 봉 보기</Link>
          <details className="mr-details">
            <summary>시장별 기록 자세히</summary>
            <div className="mr-details-body">
              {marketSummary.map(({ owner, entry, value }) => {
                const v = value;
                const label = owner === "kr_incremental" ? "국내 주식" : "미국 주식";
                return (
                  <div key={owner}>
                    <p className="mr-muted">
                      {label} 저장 확보율 · {entry.view.label}
                      {v?.recorded_totals ? ` · 당시 전체 범위 누적 기록 · 수집 시도 ${v.recorded_totals.processed_count ?? "—"} / ${v.recorded_totals.total ?? "—"}건` : ""}
                      {typeof v?.excluded_count === "number" ? ` · 현재 제외 대상 ${Number(v.excluded_count).toLocaleString("ko-KR")}건 포함` : ""}
                    </p>
                    {v?.degraded_reason ? <p className="mr-muted">화면 갱신 보류: {safeStateLabel(v.degraded_reason)} · 마지막 기록을 표시합니다.</p> : null}
                    {v?.isolated_truncated ? (
                      <p className="mr-muted" role="status">
                        {typeof v.isolated_total_count === "number" ? `자동 재시도 대기 ${v.isolated_total_count.toLocaleString("ko-KR")}건 중 앞부분만 집계했습니다.` : "자동 재시도 대기 총수를 확인할 수 없습니다. 앞부분만 집계했습니다."} 미처리·지연 수치는 실제보다 작을 수 있습니다.
                      </p>
                    ) : null}
                    {v?.degraded_reason ? <p className="mr-muted">갱신 지연 원인: {safeStateLabel(v.degraded_reason)}</p> : null}
                    {v?.reason ? <p className="mr-muted">{safeStateLabel(v.reason)}</p> : null}
                    {v ? <p className="mr-muted" title={statusTimestamp(v.source_updated_at, "기록 없음")}>원본 갱신 {shortTime(v.source_updated_at)} (한국 시간)</p> : null}
                  </div>
                );
              })}
              <p className="mr-caption">요청이 끝났는지가 아니라 실제로 저장된 정상 봉의 비율입니다. 수집이 끝나도 누락이 남을 수 있습니다.</p>
              <p className="mr-caption">대상 거래일 {marketSummary.map(item => item.value?.target?.target_date ?? "—").join(" · ")}</p>
            </div>
          </details>
        </div>
      </details>
    </section>
  );
}
