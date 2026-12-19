/** N7-§9-O shares the exact completion predicate between both status panels.
 * A percentage, terminal request, failed poll, or stale checkpoint cannot
 * certify coverage. Local expiry uses monotonic time and performs no I/O. */
import { useEffect, useRef, useState } from "react";
import Link from "next/link";
import { statusTimestamp } from "../../lib/display";
import { shortDate, shortTime } from "../../lib/api/ingestion-display";
import { campaignHealth, issueKindLabel, coordinateStateLabel, OBSERVATION_OWNERS, type ObservationFreshness, type ObservationView } from "../../lib/api/ingestion-observability";
import { initialOwnerStaleStability, lastSuccessLabel, stablePresentationPerfNow, stabilizeObservationOwners } from "../../lib/api/ingestion-stability";

export function IngestionObservationCards({ observations, freshness, loading = false }: { observations: ObservationView | null; freshness: ObservationFreshness; loading?: boolean }) {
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
  const labels = { ectl: "요청 처리 이력", kr_incremental: "국내 주식", us_incremental: "미국 주식", us_period_incremental: "미국 주·월·년봉" };
  const initialLoading = loading && observations === null && !failureVisible;
  if (initialLoading) {
    // 최초 응답을 기다리는 동안에는 자료 미제공/확인 필요 같은 오류 상태를 표시하지 않는다.
    return <section aria-label="시세 데이터 수집 상태" style={{ marginTop: 14 }}>
      <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 8, marginBottom: 10 }}>
        <span className="ds-badge ds-badge--muted" style={{ flexShrink: 0, whiteSpace: "nowrap" }}>불러오는 중</span>
        <span className="ds-muted">수집 현황을 불러오는 중입니다.</span>
      </div>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(260px, 100%), 1fr))", gap: 12 }}>
        {OBSERVATION_OWNERS.map(owner => <article className="ds-card" key={owner} aria-busy="true" style={{ padding: 16, minWidth: 0, display: "flex", flexDirection: "column", gap: 12 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
            <h3 style={{ margin: 0 }}>{labels[owner]}</h3>
          </div>
          <p className="ds-muted" style={{ margin: 0 }}>불러오는 중…</p>
        </article>)}
      </div>
    </section>;
  }
  const views = OBSERVATION_OWNERS.map(owner => {
    const block = observations?.[owner] ?? { status: "unavailable" as const };
    return { owner, block, view: stabilized.views[owner], health: campaignHealth(block, observations?.servedAt, freshness, nowMs) };
  });
  // 상태 배지는 화면 위 한 곳에만 둔다.
  const unknown = (x: typeof views[number]) => x.owner !== "ectl" && x.health.label === "상태 미확인" && x.view.label !== "관측 갱신 지연";
  const overall = failureVisible || views.some(x => x.block.status !== "ok" || unknown(x)) ? { text: "확인 필요", cls: "ds-badge--danger" }
    : views.some(x => x.health.warning) ? { text: "지연", cls: "ds-badge--warning" }
    : views.some(x => x.view.label === "관측 갱신 지연") ? { text: "갱신 지연", cls: "ds-badge--warning" }
    : { text: "정상", cls: "ds-badge--success" };
  const paused = views.some(x => x.health.label.startsWith("수집 일시 정지 중"));
  const row = (name: string, value: string, hint?: string) => <div style={{ padding: "3px 0" }}><div style={{ display: "flex", flexWrap: "wrap", alignItems: "baseline", justifyContent: "space-between", gap: "2px 8px" }}><dt className="ds-muted" style={{ flexShrink: 0, whiteSpace: "nowrap" }}>{name}</dt><dd style={{ margin: 0, marginLeft: "auto", minWidth: 0, textAlign: "right", wordBreak: "keep-all", overflowWrap: "break-word" }}>{value}</dd></div>{hint ? <small className="ds-muted">{hint}</small> : null}</div>;
  const tile = (name: string, value: string, tone?: string) => <div className="ds-stat" style={{ minWidth: 0 }}><div className="ds-stat-label">{name}</div><div className="ds-stat-value" style={tone ? { color: tone } : undefined}>{value}</div></div>;
  return <section aria-label="시세 데이터 수집 상태" style={{ marginTop: 14 }}>
    <style>{".ing-obs-tiles .ds-stat-value { font-size: 18px; line-height: 1.25; white-space: nowrap; }"}</style>
    <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 8, marginBottom: 10 }}>
      <span className={`ds-badge ${overall.cls}`} style={{ flexShrink: 0, whiteSpace: "nowrap" }} role={overall.text === "정상" ? undefined : "status"}>{paused && !freshness.readFailed ? "수집 일시 정지 중" : overall.text}</span>
      <span className="ds-muted">{failureVisible ? `수집 상태 미확인 · ${lastSuccessLabel(freshness.lastSuccessAtMs ?? null)}` : paused ? "마지막 수집 기록에 일시 정지가 남아 있습니다. 아래 숫자는 당시 누적 기록입니다." : overall.text === "정상" ? "수집 기록이 최신입니다" : overall.text === "갱신 지연" ? "화면 자료가 15초 넘게 갱신되지 않았습니다" : overall.text === "지연" ? "수집 기록이 15분 넘게 갱신되지 않은 항목이 있습니다 (일시 중지일 수 있음)" : "일부 자료를 확인하지 못했습니다"}</span>
    </div>
    <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(260px, 100%), 1fr))", gap: 12 }}>
    {views.map(({ owner, block, view, health }) => {
      const v = block.status === "ok" ? block.value : null;
      const counts = v?.issue_counts;
      const issues = Object.entries(counts ?? {}).filter(([, count]) => count > 0).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
      const remaining = issues.slice(5).reduce((sum, [, count]) => sum + count, 0);
      const held = issues.reduce((sum, [, count]) => sum + count, 0);
      const totals = v?.recorded_totals ?? v;
      const pct = totals?.processing_rate_percent ?? null;
      const hasProgress = totals != null && totals.total !== null && totals.processed_count !== null;
      const stale = view.label === "관측 갱신 지연";
      return <article className="ds-card" key={owner} style={{ padding: 16, minWidth: 0, wordBreak: "keep-all", overflowWrap: "break-word", display: "flex", flexDirection: "column", gap: 12 }}>
        <div style={{ display: "flex", flexWrap: "wrap", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
          <h3 style={{ margin: 0, minWidth: 0 }}>{labels[owner]}</h3>
          {stale ? null : <span className={`ds-badge ${view.complete ? "ds-badge--success" : "ds-badge--muted"}`} data-coverage-complete={view.complete} style={{ whiteSpace: "normal", maxWidth: "100%" }}>{view.label}</span>}
        </div>
        {block.status !== "ok" && block.legacyDiagnostics ? <p className="ds-muted" style={{ margin: 0 }}>{block.legacyDiagnostics}</p> : null}
        {owner === "ectl" ? <>
          {pct === null ? <p style={{ margin: 0 }}>— · 처리율 자료를 확인할 수 없습니다.</p> : tile("처리율", pct === null ? "—" : `${pct.toFixed(1)}%`)}
          <p className="ds-muted" style={{ margin: 0 }}>요청이 끝나도 누락된 데이터가 있을 수 있습니다.</p>
        </> : <>
          {!hasProgress && pct === null ? <p style={{ margin: 0 }}>— · 수집 건수와 처리율을 확인할 수 없습니다.</p> : <>
          <div>
            {hasProgress ? <div className="ds-stat-value" style={{ fontSize: 22 }}>{totals!.processed_count!.toLocaleString("ko-KR")}<span className="ds-muted" style={{ fontSize: 14, fontWeight: 400 }}> / {totals!.total!.toLocaleString("ko-KR")} 처리</span></div> : <div className="ds-stat-value" style={{ fontSize: 22 }}>—</div>}
            <div className="ds-progress" style={{ marginTop: 6 }} role="progressbar" aria-label="처리율" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct ?? undefined}><span style={{ width: `${pct ?? 0}%` }} /></div>
          </div>
          <div className="ing-obs-tiles" style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(72px, 1fr))", gap: 8 }}>
            {tile("처리율", pct === null ? "—" : `${pct.toFixed(1)}%`)}
            {tile("보류", counts === undefined || counts === null ? "—" : held.toLocaleString("ko-KR"), held > 0 ? "var(--ds-down)" : undefined)}
            {tile("범위 차단", v?.blocker_count == null ? "—" : v.blocker_count.toLocaleString("ko-KR"))}
          </div>
          </>}
          <dl style={{ margin: 0 }}>
            {v?.recorded_totals ? <p className="ds-muted" style={{ margin: "0 0 8px" }}>당시 전체 범위 누적 기록 · 현재 제외 대상 {Number(v.excluded_count ?? 0).toLocaleString()}건 포함</p> : null}
            {row("저장 확보율", view.coverage)}
            {row("목표 거래일", shortDate(view.target))}
            {row("시작", shortTime(v?.started_at))}
            {v?.finished_at ? row("종료", shortTime(v.finished_at)) : null}
            {health.ageMs !== null ? row("최근 갱신", `${Math.floor(health.ageMs / 60_000).toLocaleString("ko-KR")}분 전`) : row("최근 갱신", shortTime(v?.source_updated_at))}
            {health.averagePerHour !== null ? row("평균 속도", `약 ${health.averagePerHour.toLocaleString("ko-KR", { maximumFractionDigits: 1 })}건/시간`, "시작 후 대기 시간 포함 누적 평균") : null}
            {row("진행 상태", health.label)}
          </dl>
          {counts ? <div>
            <div className="ds-stat-label" style={{ marginBottom: 6 }}>보류 사유 (건수 큰 순 · 누르면 목록 이동)</div>
            <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
              {issues.slice(0, 5).map(([kind, count]) => <Link key={kind} className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal", textDecoration: "underline" }} href={`/markets/candle-store?owner=${owner}&kind=${encodeURIComponent(kind)}#coordinate-issues`}>{issueKindLabel(kind)} {count.toLocaleString("ko-KR")}</Link>)}
              {remaining > 0 ? <span className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal" }}>그 외 {remaining.toLocaleString("ko-KR")}</span> : null}
            </div>
          </div> : null}
          {v?.degraded_reason ? <p className="ds-muted" style={{ margin: 0 }}>화면 갱신 보류: {coordinateStateLabel(v.degraded_reason)} · 마지막 기록을 표시합니다.</p> : null}
          {v?.isolated_truncated ? <p className="ds-muted" style={{ margin: 0 }} role="status">{typeof v.isolated_total_count === "number" ? `이월 보류 ${v.isolated_total_count.toLocaleString("ko-KR")}건 중 앞부분만 집계했습니다.` : "이월 보류 총수를 확인할 수 없습니다. 앞부분만 집계했습니다."} 미처리·지연 수치는 실제보다 작을 수 있습니다.</p> : null}
          <details>
            <summary className="ds-muted" style={{ cursor: "pointer" }}>안내 보기</summary>
            <div className="ds-muted" style={{ display: "grid", gap: 6, marginTop: 6 }}>
              {counts && (counts.ls_period_unconfirmed > 0 || counts.kis_scale_mismatch > 0) ? <p style={{ margin: 0 }}>가격 기준 불일치는 이 화면에서 처리할 수 없고 보기만 제공합니다.</p> : null}
              {counts && counts.generation_busy > 0 ? <p style={{ margin: 0 }}>저장소 점유로 보류된 항목입니다. 재시도 여부는 상태·다음 가능 시각에 따릅니다.</p> : null}
              {counts && counts.integrity_rejected > 0 ? <p style={{ margin: 0 }}>봉 단위 오류는 잘못된 봉 처리 화면에서 확인하세요. <Link className="ds-link" href="/provider-bad-rows">잘못된 봉 처리 열기</Link></p> : null}
              {owner !== "kr_incremental" && typeof v?.superseded_count === "number" && v.superseded_count > 0 ? <p style={{ margin: 0 }}>새 요청으로 대체된 횟수 {v.superseded_count}회 (마지막 {shortTime(v.last_superseded?.settled_at)})</p> : null}
              <p style={{ margin: 0 }}>최근 관측 기준이며{owner !== "kr_incremental" ? " 미국은 과거 수집에서 남은 보류를 포함합니다. " : " "}새 수집이 시작되면 달라질 수 있습니다. 현재 저장 파일의 누락 여부는 별도 확인이 필요합니다.</p>
              {v?.degraded_reason ? <p style={{ margin: 0 }}>갱신 지연 원인: {coordinateStateLabel(v.degraded_reason)}</p> : null}
              {v?.reason ? <p style={{ margin: 0 }}>{coordinateStateLabel(v.reason)}</p> : null}
              {v ? <p style={{ margin: 0 }} title={statusTimestamp(v.source_updated_at, "기록 없음")}>원본 갱신 {shortTime(v.source_updated_at)} (한국 시간)</p> : null}
            </div>
          </details>
        </>}
      </article>;
    })}
    </div>
  </section>;
}
