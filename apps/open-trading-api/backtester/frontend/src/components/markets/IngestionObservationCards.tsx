/** N7-§9-O shares the exact completion predicate between both status panels.
 * A percentage, terminal request, failed poll, or stale checkpoint cannot
 * certify coverage. Local expiry uses monotonic time and performs no I/O.
 *
 * Wave 2: 내부 워커(owner) 카드 대신 4대 통합 준비도 KPI(정상 확보 / 수집 진행 /
 * 보류·재시도 대기 / 차단된 이상치 봉)를 표시한다. fail-closed와 15초 신선도
 * 계약은 그대로 유지한다. */
import { useEffect, useRef, useState } from "react";
import Link from "next/link";
import { statusTimestamp } from "../../lib/display";
import { aggregateCoverageMatrix, shortTime } from "../../lib/api/ingestion-display";
import { campaignHealth, coordinateStateLabel, issueKindLabel, OBSERVATION_OWNERS, type ObservationFreshness, type ObservationView } from "../../lib/api/ingestion-observability";
import { initialOwnerStaleStability, lastSuccessLabel, stablePresentationPerfNow, stabilizeObservationOwners } from "../../lib/api/ingestion-stability";
import { formatEta, formatRate, type TimeframeProgress } from "../../lib/api/timeframe-progress";

export type BadRowSummaryState = {
  status: "loading" | "ready" | "failed";
  kr: number | null;
  us: number | null;
};

const KPI_TITLES = ["정상 확보 (백테스트 가능)", "현재 수집 진행 중", "수집 보류·재시도 대기", "차단된 이상치 봉"] as const;
const MARKET_OWNERS = ["kr_incremental", "us_incremental"] as const;

export function IngestionObservationCards({
  observations,
  freshness,
  loading = false,
  progress = null,
  badRows = null,
}: {
  observations: ObservationView | null;
  freshness: ObservationFreshness;
  loading?: boolean;
  progress?: TimeframeProgress | null;
  badRows?: BadRowSummaryState | null;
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
    // 최초 응답을 기다리는 동안에는 자료 미제공/확인 필요 같은 오류 상태를 표시하지 않는다.
    return <section aria-label="시세 데이터 수집 상태" className="mr-stack">
      <div className="mr-row">
        <span className="ds-badge ds-badge--muted" style={{ flexShrink: 0, whiteSpace: "nowrap" }}>불러오는 중</span>
        <span className="ds-muted">수집 현황을 불러오는 중입니다.</span>
      </div>
      <div className="mr-kpi-grid">
        {KPI_TITLES.map(title => <article className="ds-card mr-kpi-card" key={title} aria-busy="true">
          <div className="mr-kpi-head"><h3 className="mr-kpi-title">{title}</h3></div>
          <p className="mr-muted" style={{ margin: 0 }}>불러오는 중…</p>
        </article>)}
      </div>
    </section>;
  }
  const views = OBSERVATION_OWNERS.map(owner => {
    const block = observations?.[owner] ?? { status: "unavailable" as const };
    return { owner, block, view: stabilized.views[owner], health: campaignHealth(block, observations?.servedAt, freshness, nowMs) };
  });
  const viewOf = (owner: typeof OBSERVATION_OWNERS[number]) => views.find(item => item.owner === owner)!;
  // 상태 배지는 화면 위 한 곳에만 둔다.
  const unknown = (x: typeof views[number]) => x.owner !== "ectl" && x.health.label === "상태 미확인" && x.view.label !== "관측 갱신 지연";
  const overall = failureVisible || views.some(x => x.block.status !== "ok" || unknown(x)) ? { text: "확인 필요", cls: "ds-badge--danger" }
    : views.some(x => x.health.warning) ? { text: "지연", cls: "ds-badge--warning" }
    : views.some(x => x.view.label === "관측 갱신 지연") ? { text: "갱신 지연", cls: "ds-badge--warning" }
    : { text: "정상", cls: "ds-badge--success" };
  const paused = views.some(x => x.health.label.startsWith("수집 일시 정지 중"));

  const coverageRows = progress ? aggregateCoverageMatrix(progress, observations) : [];
  const marketSummary = MARKET_OWNERS.map(owner => {
    const entry = viewOf(owner);
    const value = entry.block.status === "ok" ? entry.block.value : null;
    const market = owner === "kr_incremental" ? "kr" : "us";
    const daily = coverageRows.find(row => row.market === market && row.timeframe.toUpperCase() === "D");
    const dailyCoverage = entry.block.status === "ok" && daily && daily.targetCount > 0 ? `${daily.securedPct.toFixed(1)}%` : entry.view.coverage;
    const targetCount = daily?.targetCount ?? (market === "kr" ? progress?.markets.find(m => m.market === "kr")?.target_daily_symbols : progress?.markets.find(m => m.market === "us")?.target_daily_symbols) ?? null;
    return { owner, entry, value, market, dailyCoverage, targetCount };
  });

  const marketBackfills = (["kr", "us"] as const).map(market => ({
    market,
    block: progress?.markets.find(item => item.market === market) ?? null,
  }));
  const runningBackfills = marketBackfills.filter(item => item.block?.backfill.running === true);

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

  const badRowsTotal = badRows?.status === "ready" && badRows.kr !== null && badRows.us !== null ? badRows.kr + badRows.us : null;
  const badRowsValue = badRows?.status === "ready"
    ? (badRowsTotal === null ? "—" : badRowsTotal.toLocaleString("ko-KR"))
    : badRows?.status === "failed" ? "확인 불가"
      : badRows?.status === "loading" ? "확인 중" : "조회 전";
  const badRowsMeta = badRows?.status === "ready" && badRows.kr !== null && badRows.us !== null
    ? `국내 ${badRows.kr.toLocaleString("ko-KR")}건 · 미국 ${badRows.us.toLocaleString("ko-KR")}건`
    : badRows?.status === "failed" ? "이상치 봉 수를 조회하지 못했습니다. 확인이 필요합니다." : "조회 결과를 기다리고 있습니다.";

  return <section aria-label="시세 데이터 수집 상태" className="mr-stack">
    <div className="mr-row">
      <span className={`ds-badge ${overall.cls}`} style={{ flexShrink: 0, whiteSpace: "nowrap" }} role={overall.text === "정상" ? undefined : "status"}>{paused && !freshness.readFailed ? "수집 일시 정지 중" : overall.text}</span>
      <span className="ds-muted">{failureVisible ? `수집 상태 미확인 · ${lastSuccessLabel(freshness.lastSuccessAtMs ?? null)}` : paused ? "마지막 수집 기록에 일시 정지가 남아 있습니다. 아래 숫자는 당시 누적 기록입니다." : overall.text === "정상" ? "수집 기록이 최신입니다" : overall.text === "갱신 지연" ? "화면 자료가 15초 넘게 갱신되지 않았습니다" : overall.text === "지연" ? "수집 기록이 15분 넘게 갱신되지 않은 항목이 있습니다 (일시 중지일 수 있음)" : "일부 자료를 확인하지 못했습니다"}</span>
    </div>
    <div className="mr-kpi-grid" aria-label="데이터 준비도 요약">
      {/* 1. 정상 확보 */}
      <article className="ds-card mr-kpi-card mr-kpi-card--success" aria-label={KPI_TITLES[0]}>
        <div className="mr-kpi-head">
          <h3 className="mr-kpi-title">{KPI_TITLES[0]}</h3>
          <span className="ds-badge ds-badge--success">저장 확보율</span>
        </div>
        <ul className="mr-kpi-list">
          {marketSummary.map(({ owner, entry, value, market, dailyCoverage, targetCount }) => {
            const label = market === "kr" ? "국내 주식" : "미국 주식";
            return <li key={owner} data-coverage-complete={entry.view.complete ? "true" : "false"}>
              <span>
                <b>{label}</b> 저장 확보율{" "}
                <span className={`ds-badge ${entry.view.complete ? "ds-badge--success" : "ds-badge--muted"}`} style={{ whiteSpace: "normal" }}>{entry.view.label}</span>
              </span>
              <b>{dailyCoverage}</b>
              <span className="mr-caption" style={{ flexBasis: "100%" }}>
                {targetCount !== null ? `대상 종목 ${targetCount.toLocaleString("ko-KR")}개` : `목표 거래일 ${value?.target?.target_date ?? "—"}`}
                {value?.target?.target_date ? ` · 기준 거래일 ${value.target.target_date}` : ""}
              </span>
              {value ? <span className="mr-caption" title={statusTimestamp(value.source_updated_at, "기록 없음")} style={{ flexBasis: "100%" }}>
                최근 갱신 {entry.health.ageMs !== null ? `${Math.floor(entry.health.ageMs / 60_000).toLocaleString("ko-KR")}분 전` : shortTime(value.source_updated_at)}
              </span> : null}
            </li>;
          })}
        </ul>
        <details className="mr-details">
          <summary>상세 안내</summary>
          <div className="mr-details-body">
            {marketSummary.map(({ owner, entry, value }) => {
              const v = value;
              return <div key={owner}>
                <p className="mr-muted" style={{ margin: 0 }}>
                  {owner === "kr_incremental" ? "국내 주식" : "미국 주식"} · {entry.view.label}
                  {v?.recorded_totals ? ` · 당시 전체 범위 누적 기록 · 수집 시도 ${v.recorded_totals.processed_count ?? "—"} / ${v.recorded_totals.total ?? "—"}건` : ""}
                  {typeof v?.excluded_count === "number" ? ` · 현재 제외 대상 ${Number(v.excluded_count).toLocaleString("ko-KR")}건 포함` : ""}
                </p>
                {v?.degraded_reason ? <p className="mr-muted" style={{ margin: 0 }}>화면 갱신 보류: {coordinateStateLabel(v.degraded_reason)} · 마지막 기록을 표시합니다.</p> : null}
                {v?.isolated_truncated ? <p className="mr-muted" style={{ margin: 0 }} role="status">
                  {typeof v.isolated_total_count === "number" ? `자동 재시도 대기 ${v.isolated_total_count.toLocaleString("ko-KR")}건 중 앞부분만 집계했습니다.` : "자동 재시도 대기 총수를 확인할 수 없습니다. 앞부분만 집계했습니다."} 미처리·지연 수치는 실제보다 작을 수 있습니다.
                </p> : null}
                {v?.degraded_reason ? <p className="mr-muted" style={{ margin: 0 }}>갱신 지연 원인: {coordinateStateLabel(v.degraded_reason)}</p> : null}
                {v?.reason ? <p className="mr-muted" style={{ margin: 0 }}>{coordinateStateLabel(v.reason)}</p> : null}
                {v ? <p className="mr-muted" style={{ margin: 0 }} title={statusTimestamp(v.source_updated_at, "기록 없음")}>원본 갱신 {shortTime(v.source_updated_at)} (한국 시간)</p> : null}
              </div>;
            })}
            <p className="mr-caption" style={{ margin: 0 }}>요청이 끝났는지가 아니라 실제로 저장된 정상 봉의 비율입니다. 수집이 끝나도 누락이 남을 수 있습니다.</p>
          </div>
        </details>
      </article>

      {/* 2. 현재 수집 진행 중 */}
      <article className="ds-card mr-kpi-card mr-kpi-card--primary" aria-label={KPI_TITLES[1]}>
        <div className="mr-kpi-head">
          <h3 className="mr-kpi-title">{KPI_TITLES[1]}</h3>
          <span className={`ds-badge ${runningBackfills.length > 0 ? "ds-badge--success" : "ds-badge--muted"}`}>{runningBackfills.length > 0 ? "수집 중" : progress ? "대기" : "상태 미확인"}</span>
        </div>
        <div className="mr-kpi-value">{progress ? (runningBackfills.length > 0 ? `${runningBackfills.length}개 시장 수집 중` : "현재 진행 중인 수집 없음") : "수집 상태 미확인"}</div>
        <ul className="mr-kpi-list">
          {marketBackfills.map(({ market, block }) => {
            const entry = viewOf(market === "kr" ? "kr_incremental" : "us_incremental");
            const b = block?.backfill ?? null;
            return <li key={market}>
              <span><b>{market === "kr" ? "국내 주식" : "미국 주식"}</b> · {b ? (b.running ? "수집 중" : "대기") : entry.health.label}</span>
              <span>{b ? `처리 속도 ${formatRate(b.rate_per_hour)} · 남은 시간 ${formatEta(b.eta_seconds, b.eta_status)}` : "진행 상태 미확인"}</span>
              {b ? <span className="mr-caption" style={{ flexBasis: "100%" }}>
                {b.done.toLocaleString("ko-KR")} / {b.total.toLocaleString("ko-KR")}건 처리 · 진행률 {b.progress_percent === null ? "—" : `${Math.min(100, Math.max(0, b.progress_percent)).toFixed(1)}%`}
              </span> : null}
            </li>;
          })}
        </ul>
        {failureVisible ? <p className="mr-muted" style={{ margin: 0 }}>수집 상태 미확인 · {lastSuccessLabel(freshness.lastSuccessAtMs ?? null)}</p> : null}
      </article>

      {/* 3. 수집 보류·재시도 대기 */}
      <article className="ds-card mr-kpi-card mr-kpi-card--warning" aria-label={KPI_TITLES[2]}>
        <div className="mr-kpi-head">
          <h3 className="mr-kpi-title">{KPI_TITLES[2]}</h3>
          <span className={`ds-badge ${heldTotal > 0 ? "ds-badge--warning" : "ds-badge--muted"}`}>{heldTotal > 0 ? "자동 재시도 대기" : "보류 없음"}</span>
        </div>
        <div className="mr-kpi-tiles">
          <div className="ds-stat" style={{ minWidth: 0 }}>
            <div className="ds-stat-label">보류</div>
            <div className="ds-stat-value" style={heldTotal > 0 ? { color: "var(--ds-warning)" } : undefined}>{heldTotal > 0 ? heldTotal.toLocaleString("ko-KR") : "—"}</div>
          </div>
          <div className="ds-stat" style={{ minWidth: 0 }}>
            <div className="ds-stat-label">범위 차단</div>
            <div className="ds-stat-value">{blockerTotal.toLocaleString("ko-KR")}</div>
          </div>
        </div>
        <p className="mr-kpi-meta">
          {allIssues.length > 0 ? `국내 ${krHeld.toLocaleString("ko-KR")}건 · 미국 ${usHeld.toLocaleString("ko-KR")}건 · 사유를 누르면 아래 목록으로 이동합니다.` : "현재 보류·재시도 대기 항목이 없습니다."}
        </p>
        {allIssues.length > 0 ? <div className="mr-chip-row">
          {allIssues.slice(0, 5).map(({ owner, kind, count }) => <Link key={`${owner}:${kind}`} className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal", textDecoration: "underline" }} href={`/markets/candle-store?owner=${owner}&kind=${encodeURIComponent(kind)}#coordinate-issues`}>{issueKindLabel(kind)} {count.toLocaleString("ko-KR")}</Link>)}
          {remainingIssues > 0 ? <span className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal" }}>그 외 {remainingIssues.toLocaleString("ko-KR")}</span> : null}
        </div> : null}
        {failureVisible ? <p className="mr-muted" style={{ margin: 0 }}>일부 자료를 확인하지 못했습니다. 보류 건수가 실제와 다를 수 있습니다.</p> : null}
      </article>

      {/* 4. 차단된 이상치 봉 */}
      <article className="ds-card mr-kpi-card mr-kpi-card--danger" aria-label={KPI_TITLES[3]}>
        <div className="mr-kpi-head">
          <h3 className="mr-kpi-title">{KPI_TITLES[3]}</h3>
          <span className={`ds-badge ${badRows?.status === "failed" ? "ds-badge--danger" : "ds-badge--muted"}`}>{badRows?.status === "ready" ? "미처리 이상치" : badRows?.status === "failed" ? "확인 필요" : "조회 전"}</span>
        </div>
        <div className="mr-kpi-value">{badRowsValue}</div>
        <p className="mr-kpi-meta">{badRowsMeta}</p>
        <p className="mr-banner mr-banner--safe" style={{ margin: 0 }}>
          <span><b>백테스트 오염 자동 차단됨</b> · 물리적으로 잘못된 봉은 저장소에 들어오지 않습니다.</span>
          <Link className="ds-btn ds-btn--secondary ds-btn--sm" href="/provider-bad-rows">오류·누락 봉 점검 →</Link>
        </p>
      </article>
    </div>
    {failureVisible ? <p className="mr-muted" role="status" style={{ margin: 0 }}>수집 상태 미확인 · {lastSuccessLabel(freshness.lastSuccessAtMs ?? null)}</p> : null}
  </section>;
}
