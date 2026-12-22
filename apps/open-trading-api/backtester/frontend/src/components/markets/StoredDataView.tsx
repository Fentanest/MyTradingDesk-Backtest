"use client";

import { useState } from "react";
import {
  coordinateLabels,
  displayTargetSymbol,
  type DataPage,
  type Market,
  type StoredSymbol,
} from "@/lib/api/collection-targets";
import { candleMarketLabel, candlePeriodLabel, coordinateStateLabel } from "@/lib/api/ingestion-observability";
import { formatCollectionDateLabel as dateLabel } from "@/lib/backtest-time";
import { useSymbolNames } from "@/lib/use-symbol-names";
import { ConfirmDialog } from "./ConfirmDialog";
import { formatStorageSize, formatYears } from "./markets-format";
import { TrashHistoryView } from "./TrashHistoryView";
import type { TrashPage } from "@/lib/api/collection-targets";

function isMinuteTimeframe(timeframe: string): boolean {
  return /^\d+m$/i.test(timeframe);
}

export function storedSymbolSummary(item: StoredSymbol) {
  const coordinates = item.coordinates.map(value => {
    const labels = coordinateLabels(value);
    return {
      coordinate: labels.coordinate,
      venue: labels.venue,
      timeframe: labels.timeframe,
      range: value.range,
      bytes: value.bytes,
    };
  });
  const totalBytes = coordinates.reduce((sum, row) => sum + (Number.isFinite(row.bytes) ? row.bytes : 0), 0);
  const rangeText = (rows: typeof coordinates) => {
    const froms = rows.map(row => row.range.from_ts).filter((value): value is number => typeof value === "number" && Number.isFinite(value));
    const tos = rows.map(row => row.range.to_ts).filter((value): value is number => typeof value === "number" && Number.isFinite(value));
    if (froms.length === 0 || tos.length === 0) return "기간 미확인";
    const representative = rows[0]?.timeframe ?? "D";
    const from = dateLabel(Math.min(...froms), representative, item.market);
    const to = dateLabel(Math.max(...tos), representative, item.market);
    return formatYears(from, to);
  };
  const daily = coordinates.filter(row => !isMinuteTimeframe(row.timeframe));
  const minute = coordinates.filter(row => isMinuteTimeframe(row.timeframe));
  const parts: string[] = [];
  if (daily.length > 0) parts.push(`일봉 ${rangeText(daily)}`);
  if (minute.length > 0) parts.push(`1분봉 ${rangeText(minute)}`);
  if (parts.length === 0) parts.push("보관 봉 없음");
  parts.push(formatStorageSize(totalBytes));
  return { coordinates, totalBytes, parts };
}

export function StoredDataView({
  market,
  data,
  loading,
  busy,
  offset,
  trashOpen,
  trash,
  trashLoading,
  trashOffset,
  onPage,
  onDelete,
  onToggleTrash,
  onTrashPage,
  onRestore,
}: {
  market: Market;
  data: DataPage | null;
  loading: boolean;
  busy: boolean;
  offset: number;
  trashOpen: boolean;
  trash: TrashPage | null;
  trashLoading: boolean;
  trashOffset: number;
  onPage: (offset: number) => void;
  onDelete: (codes: string[]) => void;
  onToggleTrash: () => void;
  onTrashPage: (offset: number) => void;
  onRestore: (code: string, label?: string) => void;
}) {
  const [pendingDelete, setPendingDelete] = useState<{ item: StoredSymbol; totalBytes: number; label: string } | null>(null);
  const items = data?.items ?? [];
  const names = useSymbolNames(items.map(item => ({ market: item.market, code: displayTargetSymbol(item) })));
  const labelFor = (item: StoredSymbol) => names(item.market, displayTargetSymbol(item)) || displayTargetSymbol(item);

  if (loading && !data) {
    return (
      <div className="mr-stack">
        <p role="status" className="mr-status-line">저장된 시세 파일과 디스크 사용량을 확인하고 있어요…</p>
        <div className="mr-skeleton-block" aria-busy="true" aria-label="저장 공간을 준비하고 있어요">
          {Array.from({ length: 4 }, (_, index) => (
            <div key={index} className="mr-stack">
              <span className="mr-skeleton-line mr-skeleton-line--wide" />
              <span className="mr-skeleton-line mr-skeleton-line--short" />
            </div>
          ))}
        </div>
      </div>
    );
  }

  return (
    <div className="mr-stack">
      {items.length === 0 ? (
        <p className="mr-status-line">저장된 데이터가 없어요.</p>
      ) : (
        <div className="mr-stack">
          {items.map(item => {
            const summary = storedSymbolSummary(item);
            const displaySymbol = displayTargetSymbol(item);
            const label = names(item.market, displaySymbol) || displaySymbol;
            const reason = item.delete_reason
              ? (/[가-힣]/.test(item.delete_reason) ? item.delete_reason : coordinateStateLabel(item.delete_reason))
              : "지금은 지울 수 없어요.";
            return (
              <div className="mr-detail-box" key={item.symbol}>
                <div className="mr-row mr-row--between">
                  <details className="mr-details mr-storage-item">
                    <summary>
                      <strong>{label}</strong>{" "}
                      <span className="mr-caption">{displaySymbol} · {item.market === "kr" ? "국내 주식" : "미국 주식"}</span>{" "}
                      <span>{summary.parts.join(" · ")}</span>
                    </summary>
                    <div className="mr-details-body">
                      <div className="mr-table-scroll">
                        <table className="ds-table">
                          <thead>
                            <tr>
                              <th>거래소</th>
                              <th>봉 주기</th>
                              <th>기간</th>
                              <th>크기</th>
                            </tr>
                          </thead>
                          <tbody>
                            {summary.coordinates.map(coordinate => (
                              <tr key={coordinate.coordinate}>
                                <td>{candleMarketLabel(coordinate.venue)}</td>
                                <td>{candlePeriodLabel(coordinate.timeframe)}</td>
                                <td>
                                  {dateLabel(coordinate.range.from_ts, coordinate.timeframe, item.market)} ~{" "}
                                  {dateLabel(coordinate.range.to_ts, coordinate.timeframe, item.market)}
                                </td>
                                <td>{formatStorageSize(coordinate.bytes)}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  </details>
                  <div className="mr-inline-controls">
                    {item.delete_allowed ? (
                      <button
                        type="button"
                        className="ds-btn ds-btn--secondary ds-btn--sm"
                        disabled={busy}
                        onClick={() => setPendingDelete({ item, totalBytes: summary.totalBytes, label })}
                      >
                        삭제
                      </button>
                    ) : (
                      <span className="mr-caption">{reason}</span>
                    )}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {data ? (
        <div className="mr-pagination">
          <span>
            전체 {data.total.toLocaleString("ko-KR")}종목{data.total > 0 ? ` · ${offset + 1}부터` : ""}
            {" · "}데이터 기준 {data.data_observed_at ? data.data_observed_at.slice(0, 16).replace("T", " ") : "미확인"}
          </span>
          <div className="mr-inline-controls">
            {offset > 0 ? (
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={loading || busy} onClick={() => onPage(Math.max(0, offset - 50))}>
                이전
              </button>
            ) : null}
            {offset + 50 < data.total ? (
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={loading || busy} onClick={() => onPage(offset + 50)}>
                다음
              </button>
            ) : null}
          </div>
        </div>
      ) : null}

      <div className="mr-inline-controls">
        <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" aria-expanded={trashOpen} onClick={onToggleTrash}>
          {trashOpen ? "지운 기록 닫기" : "지운 기록 보기"}
        </button>
      </div>
      {trashOpen ? (
        <TrashHistoryView
          market={market}
          trash={trash}
          loading={trashLoading}
          busy={busy}
          offset={trashOffset}
          onPage={onTrashPage}
          onRestore={onRestore}
        />
      ) : null}

      <ConfirmDialog
        open={pendingDelete !== null}
        title="저장된 봉을 지울까요?"
        description={pendingDelete ? `${pendingDelete.label}의 저장된 봉 ${formatStorageSize(pendingDelete.totalBytes)}를 지웁니다. 받는 종목 목록에는 그대로 남습니다.` : ""}
        confirmLabel="삭제"
        cancelLabel="취소"
        tone="danger"
        busy={busy}
        onCancel={() => setPendingDelete(null)}
        onConfirm={() => {
          if (!pendingDelete) return;
          const code = pendingDelete.item.symbol;
          setPendingDelete(null);
          onDelete([code]);
        }}
      />
    </div>
  );
}
