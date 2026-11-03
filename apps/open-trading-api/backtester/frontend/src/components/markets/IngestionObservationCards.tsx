/** N7-§9-O shares the exact completion predicate between both status panels.
 * A percentage, terminal request, failed poll, or stale checkpoint cannot
 * certify coverage. Local expiry uses monotonic time and performs no I/O. */
import { useEffect, useState } from "react";
import Link from "next/link";
import { statusTimestamp } from "../../lib/display";
import { campaignHealth, issueKindLabel, stoppedReasonLabel, coordinateStateLabel, OBSERVATION_OWNERS, observationPresentation, type ObservationFreshness, type ObservationView } from "../../lib/api/ingestion-observability";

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
      const health = campaignHealth(block, observations?.servedAt, freshness, nowMs);
      const v = block.status === "ok" ? block.value : null;
      const counts = v?.issue_counts;
      const issues = Object.entries(counts ?? {}).filter(([, count]) => count > 0).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
      const remaining = issues.slice(5).reduce((sum, [, count]) => sum + count, 0);
      return <article className="ds-card" key={owner} style={{ padding: 16, minWidth: 0, overflowWrap: "anywhere" }}>
        <h3 style={{ marginTop: 0 }}>{labels[owner]}</h3>
        <span className={`ds-badge ${view.complete ? "ds-positive" : "ds-badge--muted"}`} data-coverage-complete={view.complete}>{view.label}</span>
        <p>요청·작업 처리율 {view.processing}</p>
        {block.status !== "ok" && block.legacyDiagnostics ? <p className="ds-muted">{block.legacyDiagnostics}</p> : null}
        {owner !== "ectl" ? <p>수집 기록상 확보율 {view.coverage} · 목표 거래일 {view.target}</p> : <p className="ds-muted">요청이 끝나도 누락된 데이터가 있을 수 있습니다.</p>}
        {owner !== "ectl" ? <div aria-label="수집 건강">
          <p className={health.warning ? "ds-negative" : "ds-muted"} role={health.warning ? "alert" : undefined}>
            {health.label}
            {health.warning ? " (일시 중지일 수 있음)" : ""}
          </p>
          {health.ageMs !== null ? <p className="ds-muted">최근 갱신 {Math.floor(health.ageMs / 60_000).toLocaleString("ko-KR")}분 전</p> : null}
          {v?.started_at ? <p className="ds-muted">시작 {statusTimestamp(v.started_at, "기록 없음")}</p> : null}
          {v?.finished_at ? <p className="ds-muted">기록상 종료 {statusTimestamp(v.finished_at, "기록 없음")}</p> : null}
          {v?.stopped_reason ? <p className="ds-muted">기록된 중단 사유: {stoppedReasonLabel(v.stopped_reason)}</p> : null}
          {health.averagePerHour !== null ? <p className="ds-muted">시작 후 대기 시간 포함 누적 평균 약 {health.averagePerHour.toLocaleString("ko-KR", { maximumFractionDigits: 1 })}건/시간</p> : null}
          {v && v.total !== null && v.processed_count !== null ? <p>{v.processed_count.toLocaleString("ko-KR")} / {v.total.toLocaleString("ko-KR")} 처리 ({view.processing})</p> : null}
          {v && counts !== undefined ? <>
            <p>보류 {counts == null ? "확인 불가" : `${issues.reduce((sum, [, count]) => sum + count, 0).toLocaleString("ko-KR")}건`} · 범위 차단 {v.blocker_count === null ? "확인 불가" : `${v.blocker_count.toLocaleString("ko-KR")}건`}</p>
            <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
              {issues.slice(0, 5).map(([kind, count]) => <Link key={kind} className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal" }} href={`/markets/candle-store?owner=${owner}&kind=${encodeURIComponent(kind)}#coordinate-issues`}>{issueKindLabel(kind)} {count.toLocaleString("ko-KR")}</Link>)}
              {remaining > 0 ? <span className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal" }}>기타 {remaining.toLocaleString("ko-KR")} (나머지 사유 합계)</span> : null}
            </div>
            {counts && (counts.ls_period_unconfirmed > 0 || counts.kis_scale_mismatch > 0) ? <p className="ds-muted">지금 화면에서 처리할 수 없는 기준 불일치입니다(보기만 제공).</p> : null}
            {counts && counts.generation_busy > 0 ? <p className="ds-muted">저장소 점유로 보류된 기록입니다. 재시도 여부는 상태·다음 가능 시각에 따릅니다.</p> : null}
            {counts && counts.integrity_rejected > 0 ? <p><Link href="/provider-bad-rows">공급자 오류 관리</Link>에서 봉 단위 오류를 확인하세요.</p> : null}
            {owner !== "kr_incremental" && typeof v.superseded_count === "number" && v.superseded_count > 0 ? <p className="ds-muted">새 요청으로 대체된 횟수 {v.superseded_count}회 (마지막 {statusTimestamp(v.last_superseded?.settled_at, "기록 없음")})</p> : null}
            <p className="ds-muted">최근 관측 스냅샷 기준{owner !== "kr_incremental" ? " · 미국은 과거 캠페인에서 남은 보류 포함" : ""}. 새 캠페인이 시작되면 달라질 수 있습니다.</p>
          </> : null}
        </div> : null}
        {block.status === "ok" ? <>
          <p className="ds-muted">원본 갱신 {statusTimestamp(block.value.source_updated_at, "기록 없음")}</p>
          {block.value.degraded_reason ? <p className="ds-muted">갱신 지연 원인: {coordinateStateLabel(block.value.degraded_reason)}</p> : null}
          <p className="ds-muted">{block.value.reason ? coordinateStateLabel(block.value.reason) : "현재 저장 파일의 누락 여부는 별도 확인이 필요합니다."}</p>
        </> : null}
      </article>;
    })}
  </section>;
}
