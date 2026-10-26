/** N7-§9-O shares the exact completion predicate between both status panels.
 * A percentage, terminal request, failed poll, or stale checkpoint cannot
 * certify coverage. Local expiry uses monotonic time and performs no I/O. */
import { useEffect, useState } from "react";
import { statusTimestamp } from "../../lib/display";
import { coordinateStateLabel, OBSERVATION_OWNERS, observationPresentation, type ObservationFreshness, type ObservationView } from "../../lib/api/ingestion-observability";

export function IngestionObservationCards({ observations, freshness }: { observations: ObservationView | null; freshness: ObservationFreshness }) {
  const [clockMs, setClockMs] = useState(() => performance.now());
  const nowMs = Math.max(clockMs, freshness.receivedAtMs ?? 0);
  useEffect(() => {
    // Wake precisely when the earliest still-fresh block expires, even when
    // polling hangs or the tab is hidden. Visibility also rechecks suspended tabs.
    const refresh = () => setClockMs(performance.now());
    const remaining = OBSERVATION_OWNERS.flatMap(owner => {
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
  }, [observations, freshness, clockMs, nowMs]);
  const labels = { ectl: "요청 처리 이력", kr_incremental: "국내 주식 수집", us_incremental: "미국 주식 수집", us_period_incremental: "미국 주식 주·월·년봉" };
  return <section aria-label="시세 데이터 수집 상태" style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(240px, 1fr))", gap: 12, marginTop: 14 }}>
    {OBSERVATION_OWNERS.map(owner => {
      const block = observations?.[owner] ?? { status: "unavailable" as const };
      const view = observationPresentation(block, freshness, nowMs);
      return <article className="ds-card" key={owner} style={{ padding: 16, minWidth: 0, overflowWrap: "anywhere" }}>
        <h3 style={{ marginTop: 0 }}>{labels[owner]}</h3>
        <span className={`ds-badge ${view.complete ? "ds-positive" : "ds-badge--muted"}`} data-coverage-complete={view.complete}>{view.label}</span>
        <p>요청·작업 처리율 {view.processing}</p>
        {block.status !== "ok" && block.legacyDiagnostics ? <p className="ds-muted">{block.legacyDiagnostics}</p> : null}
        {owner !== "ectl" ? <p>수집 기록상 확보율 {view.coverage} · 목표 거래일 {view.target}</p> : <p className="ds-muted">요청이 끝나도 누락된 데이터가 있을 수 있습니다.</p>}
        {block.status === "ok" ? <>
          <p className="ds-muted">원본 갱신 {statusTimestamp(block.value.source_updated_at, "기록 없음")}</p>
          {block.value.degraded_reason ? <p className="ds-muted">갱신 지연 원인: {coordinateStateLabel(block.value.degraded_reason)}</p> : null}
          <p className="ds-muted">{block.value.reason ? coordinateStateLabel(block.value.reason) : "현재 저장 파일의 누락 여부는 별도 확인이 필요합니다."}</p>
        </> : null}
      </article>;
    })}
  </section>;
}
