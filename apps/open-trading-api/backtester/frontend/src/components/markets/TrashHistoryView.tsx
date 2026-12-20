"use client";

import { coordinateLabels, displayTargetSymbol, type Market, type TrashPage } from "@/lib/api/collection-targets";
import { candleMarketLabel, candlePeriodLabel } from "@/lib/api/ingestion-observability";
import { useSymbolNames } from "@/lib/use-symbol-names";

export function TrashHistoryView({
  market,
  trash,
  loading,
  busy,
  offset,
  onPage,
  onRestore,
}: {
  market: Market;
  trash: TrashPage | null;
  loading: boolean;
  busy: boolean;
  offset: number;
  onPage: (offset: number) => void;
  onRestore: (code: string, label?: string) => void;
}) {
  const items = trash?.items ?? [];
  const names = useSymbolNames(items.map(item => ({ market, code: displayTargetSymbol(item) })));
  if (loading && !trash) {
    return (
      <div className="mr-skeleton-block" aria-busy="true" aria-label="지운 기록을 확인하고 있어요">
        <span className="mr-skeleton-line mr-skeleton-line--wide" />
        <span className="mr-skeleton-line mr-skeleton-line--short" />
      </div>
    );
  }
  if (!trash) return null;
  return (
    <section className="mr-detail-box" aria-label="지운 기록">
      <p className="mr-status-line">새 삭제 요청은 바로 처리합니다. 이전 휴지통 기록은 기존 복원 기한을 따릅니다.</p>
      {items.length === 0 ? (
        <p className="mr-status-line">지운 기록이 없어요.</p>
      ) : (
        <div className="mr-table-scroll">
          <table className="ds-table">
            <thead>
              <tr>
                <th>종목</th>
                <th>시장·봉 주기</th>
                <th>남은 기간</th>
                <th>복원</th>
              </tr>
            </thead>
            <tbody>
              {items.map(item => {
                const label = names(market, displayTargetSymbol(item)) || displayTargetSymbol(item);
                const remaining = item.state === "deleted"
                  ? "삭제 완료"
                  : item.state === "restored"
                    ? "복원됨"
                    : item.status === "permanent_delete_pending" || item.remaining_seconds <= 0
                      ? "영구 삭제 대기"
                      : `${Math.ceil(item.remaining_seconds / 86400)}일`;
                const canRestore = item.state === "trashed" && item.remaining_seconds > 0;
                return (
                  <tr key={item.id}>
                    <td>
                      <strong>{label}</strong>
                      <br />
                      <small className="ds-muted">{displayTargetSymbol(item)}</small>
                    </td>
                    <td>
                      {item.coordinates.map(value => {
                        const labels = coordinateLabels(value);
                        return (
                          <div key={labels.coordinate}>
                            {candleMarketLabel(labels.venue)} · {candlePeriodLabel(labels.timeframe)}
                          </div>
                        );
                      })}
                    </td>
                    <td>{remaining}</td>
                    <td>
                      {canRestore ? (
                        <button
                          type="button"
                          className="ds-btn ds-btn--secondary ds-btn--sm"
                          disabled={busy}
                          onClick={() => onRestore(item.symbol, label)}
                        >
                          복원
                        </button>
                      ) : (
                        <span className="mr-caption">{remaining}</span>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      <div className="mr-pagination">
        <span>전체 {trash.total.toLocaleString("ko-KR")}종목</span>
        <div className="mr-inline-controls">
          {offset > 0 ? (
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={loading || busy} onClick={() => onPage(Math.max(0, offset - 50))}>
              이전
            </button>
          ) : null}
          {offset + 50 < trash.total ? (
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={loading || busy} onClick={() => onPage(offset + 50)}>
              다음
            </button>
          ) : null}
        </div>
      </div>
    </section>
  );
}
