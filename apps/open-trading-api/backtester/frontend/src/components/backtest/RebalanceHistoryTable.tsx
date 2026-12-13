import type { RebalanceEvent } from "@/types/backtest";

/** 동적 유니버스의 리밸런싱 시점별 편입·편출·유지 이력. */
export function RebalanceHistoryTable({ events, symbolName }: {
  events?: readonly RebalanceEvent[];
  symbolName?: (symbol: string) => string;
}) {
  if (!events || events.length === 0) return null;
  const names = (symbols: readonly string[]) => symbols.length ? symbols.map(code => symbolName?.(code) || code).join(", ") : "—";
  return (
    <section className="ds-card ds-stack" data-testid="backtest-rebalance-history" aria-label="리밸런싱 이력">
      <h3 className="ds-prose-title">리밸런싱 이력 ({events.length}회)</h3>
      <div className="ds-backtest-table-scroll">
        <table className="ds-table">
          <thead>
            <tr>
              <th>일자</th>
              <th>편입</th>
              <th>편출</th>
              <th>유지</th>
              <th className="ds-t-right">조건 통과</th>
            </tr>
          </thead>
          <tbody>
            {events.map(event => (
              <tr key={event.ts}>
                <td className="ds-num">{event.date}</td>
                <td>{names(event.added)}</td>
                <td>{names(event.removed)}</td>
                <td>{names(event.kept)}</td>
                <td className="ds-t-right ds-num">{event.matched}개</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
