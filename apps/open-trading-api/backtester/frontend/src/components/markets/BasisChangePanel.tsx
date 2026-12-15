"use client";

/** BT #150: 국장·미장 공용 「소급 변경 감지 — 다시 받기 필요」 목록.
 * summary 폴링 결과만 소비하고 마지막 정상 목록을 유지해 배경 갱신 중 문구가
 * 사라지거나 로딩 문구로 바뀌지 않는다. 다시 받기는 기존 이력 다시 적재 화면의
 * query 선채움 링크이며 mutation 을 직접 호출하지 않는다. */
import Link from "next/link";
import { useEffect, useState } from "react";
import {
  candleMarketLabel, candlePeriodLabel, issueKindLabel,
  type BasisChangeItem, type BasisChangesValue, type ObservationView,
} from "@/lib/api/ingestion-observability";
import { shortTime } from "@/lib/api/ingestion-display";
import { useSymbolNames } from "@/lib/use-symbol-names";

export function basisChangeDifference(item: BasisChangeItem): string {
  if (item.ratio !== null) {
    const ratio = `${item.ratio.toFixed(2)}배`;
    return item.reference_bucket ? `겹친 봉 ${item.reference_bucket} · 새/옛 가격 비율 ${ratio}` : `새/옛 가격 비율 ${ratio}`;
  }
  return `${issueKindLabel(item.issue_kind)} · 옛/새 값 대조 필요`;
}

export function basisReimportHref(item: BasisChangeItem): string {
  const query = new URLSearchParams({ venue: item.venue, period: item.period, code: item.symbol });
  return `/markets/candle-reimport?${query.toString()}`;
}

export function BasisChangePanel({ observations }: { observations: ObservationView | null }) {
  const decoded = observations?.basisChanges ?? null;
  const live = decoded?.status === "ok" ? decoded.value : null;
  const [stable, setStable] = useState<BasisChangesValue | null>(null);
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
  return (
    <section id="basis-changes" className="ds-card" aria-label="소급 변경 감지 — 다시 받기 필요"
      style={{ padding: 16, marginTop: 14, display: "flex", flexDirection: "column", gap: 12 }}>
      <div>
        <h2 style={{ margin: 0 }}>소급 변경 감지 — 다시 받기 필요</h2>
        <p className="ds-muted" style={{ margin: "4px 0 0" }}>
          저장된 봉과 새로 받은 봉의 가격 기준이 달라 다시 받기가 필요한 항목입니다.
          다시 받기 전까지 이 좌표를 쓰는 백테스트에 옛 배율 이력 포함 가능 경고가 표시됩니다.
        </p>
      </div>
      <div role="status" className="ds-muted">
        감지 <b>{total.toLocaleString("ko-KR")}</b>건{hidden > 0 ? ` · 외 ${hidden.toLocaleString("ko-KR")}건` : ""}
      </div>
      {value.error && (
        <p role="status" className="ds-muted" style={{ margin: 0 }}>
          {value.error === "basis_reimport_queue_unreadable"
            ? "자동 다시 받기 큐를 읽지 못했습니다. 지금은 관리자 다시 받기만 사용할 수 있습니다."
            : `자동 다시 받기 상태 오류: ${value.error}`}
        </p>
      )}
      {items.length === 0 ? <p className="ds-muted" style={{ margin: 0 }}>현재 다시 받기 필요한 소급 변경이 없습니다.</p> : (
        <div className="ds-table-scroll">
          <table className="ds-table ing-table" style={{ width: "100%", tableLayout: "fixed", overflowWrap: "anywhere" }}>
            <thead><tr>
              <th style={{ width: "22%" }}>종목</th>
              <th style={{ width: "10%" }}>주기</th>
              <th style={{ width: "16%" }}>감지 시각</th>
              <th style={{ width: "30%" }}>차이 요약</th>
              <th style={{ width: "22%" }}>다시 받기</th>
            </tr></thead>
            <tbody>{items.map(item => {
              const key = `${item.market}:${item.venue}:${item.symbol}:${item.period}`;
              return <tr key={key}>
                <td><b>{names(item.market, item.symbol, "equity") || "종목명 미확인"}</b><br /><small className="ds-muted">{item.symbol} · {candleMarketLabel(item.venue)}</small></td>
                <td>{candlePeriodLabel(item.period)}</td>
                <td>{shortTime(item.detected_at)}</td>
                <td>{basisChangeDifference(item)}</td>
                <td>{item.auto_reimport === "reimporting" ? <span className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal" }}>자동 다시 받는 중</span>
                  : item.auto_reimport === "failed" ? <><span className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal", marginRight: 6 }}>자동 다시 받기 실패</span><Link className="ds-btn ds-btn--sm" href={basisReimportHref(item)}>다시 받기</Link></>
                  : item.receiving ? <span className="ds-badge ds-badge--muted" style={{ whiteSpace: "normal" }}>다시 받는 중</span>
                  : <Link className="ds-btn ds-btn--sm" href={basisReimportHref(item)}>다시 받기</Link>}</td>
              </tr>;
            })}</tbody>
          </table>
        </div>
      )}
    </section>
  );
}
