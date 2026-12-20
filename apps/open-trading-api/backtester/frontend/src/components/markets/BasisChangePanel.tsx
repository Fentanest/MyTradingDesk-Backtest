"use client";

/** BT #150: 국장·미장 공용 「수정주가 변동 감지 — 다시 받기 필요」 알림 배너.
 * summary 폴링 결과만 소비하고 마지막 정상 목록을 유지해 배경 갱신 중 문구가
 * 사라지거나 로딩 문구로 바뀌지 않는다. 다시 받기는 기존 데이터 다시 받기 화면의
 * query 선채움 링크이며 mutation 을 직접 호출하지 않는다. */
import Link from "next/link";
import { useEffect, useState } from "react";
import {
  candleMarketLabel, candlePeriodLabel, issueKindLabel,
  type BasisChangeItem, type BasisChangesValue, type ObservationView,
} from "@/lib/api/ingestion-observability";
import { basisReimportHref, shortTime } from "@/lib/api/ingestion-display";
export { basisReimportHref };
import { useSymbolNames } from "@/lib/use-symbol-names";

export function basisChangeDifference(item: BasisChangeItem): string {
  if (item.ratio !== null) {
    const ratio = `${item.ratio.toFixed(2)}배`;
    return item.reference_bucket ? `기준 구간 ${item.reference_bucket} · 새/옛 가격 비율 ${ratio}` : `새/옛 가격 비율 ${ratio}`;
  }
  return `${issueKindLabel(item.issue_kind)} · 옛/새 값 대조 필요`;
}

export function BasisChangePanel({ observations, embedded = false }: { observations: ObservationView | null; embedded?: boolean }) {
  const decoded = observations?.basisChanges ?? null;
  const live = decoded?.status === "ok" ? decoded.value : null;
  const [stable, setStable] = useState<BasisChangesValue | null>(null);
  const [expanded, setExpanded] = useState(false);
  useEffect(() => {
    if (live === null) return;
    setStable(previous => {
      if (previous && previous.total === live.total && previous.truncated === live.truncated
        && previous.error === live.error
        && JSON.stringify(previous.items) === JSON.stringify(live.items)) return previous;
      return live;
    });
  }, [live]);
  // 새 정상 응답은 즉시 보여 주고, 일시 오류/미지원 응답에서는 마지막 정상 목록을 유지한다.
  const value = live ?? stable;
  const items = value?.items ?? [];
  const names = useSymbolNames(items.map(item => ({ market: item.market, code: item.symbol, asset: "equity" })));
  if (value === null) return null;
  const total = value.total;
  const hidden = value.truncated ? Math.max(0, total - items.length) : 0;
  const actionable = items.find(item => item.auto_reimport !== "reimporting" && !item.receiving) ?? items[0] ?? null;
  const summaryItems = items.slice(0, 2).map(item => `${names(item.market, item.symbol, "equity") || item.symbol}(${candlePeriodLabel(item.period)})`);
  const body = (
    <div className="mr-banner-body">
      {!embedded ? (
        <div className="mr-row">
          <h2 className="mr-section-title">수정주가 변동 감지 ({total.toLocaleString("ko-KR")}건)</h2>
          <span className="ds-badge ds-badge--warning">다시 받기 권장</span>
          {hidden > 0 ? <span className="mr-caption">외 {hidden.toLocaleString("ko-KR")}건</span> : null}
        </div>
      ) : null}
      <p className="mr-muted">
        액면분할·배당 등으로 과거 가격 기준이 바뀐 종목입니다. 다시 받기 전까지 이 종목·주기를 쓰는 백테스트에 옛 가격 기준 이력 포함 가능 경고가 표시됩니다.
      </p>
      {items.length === 0 ? <p className="mr-muted">현재 다시 받기 필요한 수정주가 변동이 없습니다.</p> : (
        <p className="mr-muted">
          {summaryItems.join(", ")}{items.length > 2 ? ` 외 ${(items.length - 2).toLocaleString("ko-KR")}건` : ""}
        </p>
      )}
      {value.error && (
        <p role="status" className="mr-muted">
          {value.error === "basis_reimport_queue_unreadable"
            ? "자동 다시 받기 큐를 읽지 못했습니다. 지금은 관리자 다시 받기만 사용할 수 있습니다."
            : `자동 다시 받기 상태 오류: ${value.error}`}
        </p>
      )}
      {items.length > 0 ? (
        <div className="mr-inline-controls">
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" aria-expanded={expanded} onClick={() => setExpanded(v => !v)}>
            {expanded ? "목록 접기" : `목록 펼치기 (${items.length.toLocaleString("ko-KR")})`}
          </button>
          {!embedded && actionable ? <Link className="ds-btn ds-btn--secondary ds-btn--sm" href={basisReimportHref(actionable)}>다시 받기 →</Link> : null}
        </div>
      ) : null}
      {items.length > 0 ? (
        <div hidden={!expanded} className="mr-table-scroll">
          <table className="ds-table mr-table-fixed">
            <thead>
              <tr>
                <th>종목</th>
                <th>주기</th>
                <th>감지 시각</th>
                <th>차이 요약</th>
                <th>다시 받기</th>
              </tr>
            </thead>
            <tbody>
              {items.map(item => {
                const key = `${item.market}:${item.venue}:${item.symbol}:${item.period}`;
                return (
                  <tr key={key}>
                    <td><strong>{names(item.market, item.symbol, "equity") || "종목명 미확인"}</strong><br /><small className="ds-muted">{item.symbol} · {candleMarketLabel(item.venue)}</small></td>
                    <td>{candlePeriodLabel(item.period)}</td>
                    <td>{shortTime(item.detected_at)}</td>
                    <td>{basisChangeDifference(item)}</td>
                    <td>
                      {item.auto_reimport === "reimporting" ? <span className="ds-badge ds-badge--muted">자동 다시 받는 중</span>
                        : item.auto_reimport === "failed" ? <><span className="ds-badge ds-badge--muted">자동 다시 받기 실패</span> <Link className="ds-btn ds-btn--secondary ds-btn--sm" href={basisReimportHref(item)}>다시 받기</Link></>
                        : item.receiving ? <span className="ds-badge ds-badge--muted">다시 받는 중</span>
                        : <Link className="ds-btn ds-btn--secondary ds-btn--sm" href={basisReimportHref(item)}>다시 받기</Link>}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      ) : null}
    </div>
  );
  if (embedded) return <div className="mr-stack" aria-label="수정주가 변동 종목">{body}</div>;
  return (
    <section id="basis-changes" className="ds-card mr-banner mr-banner--warning" aria-label="수정주가 변동 감지 — 다시 받기 필요">
      {body}
    </section>
  );
}
