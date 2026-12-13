import { formatMarketMoney, formatTradeHolding } from "@/lib/api/backtest-report";
import type { OpenPositionSummary } from "@/types/backtest";

/** 백테스트 종료 시점에 남아 있는 미청산 포지션(평가손익은 종료 시점 평가가 기준). */
export function OpenPositionsTable({ positions, market, symbolName }: {
  positions?: readonly OpenPositionSummary[];
  market: "kr" | "us";
  symbolName?: (symbol: string) => string;
}) {
  if (!positions || positions.length === 0) return null;
  const pct = (v: number) => Number.isFinite(v) ? `${v > 0 ? "+" : ""}${v.toFixed(2)}%` : "—";
  const tone = (v: number) => v > 0 ? "ds-up" : v < 0 ? "ds-down" : "";
  return (
    <section className="ds-card ds-stack" data-testid="backtest-open-positions" aria-label="미청산 포지션">
      <h3 className="ds-prose-title">미청산 포지션 ({positions.length}종목)</h3>
      <div className="ds-backtest-table-scroll">
        <table className="ds-table">
          <thead>
            <tr>
              <th>종목</th>
              <th className="ds-t-right">수량</th>
              <th className="ds-t-right">평균 진입가</th>
              <th className="ds-t-right">평가 단가</th>
              <th className="ds-t-right">평가금액</th>
              <th className="ds-t-right">평가손익</th>
              <th className="ds-t-right">보유기간</th>
            </tr>
          </thead>
          <tbody>
            {positions.map(p => (
              <tr key={p.symbol}>
                <td>{symbolName?.(p.symbol) || p.symbol}<span className="ds-caption"> ({p.symbol})</span></td>
                <td className="ds-t-right ds-num">{p.quantity.toLocaleString()}주</td>
                <td className="ds-t-right ds-num">{formatMarketMoney(p.avg_entry_price, market)}</td>
                <td className="ds-t-right ds-num">{formatMarketMoney(p.mark_price, market)}</td>
                <td className="ds-t-right ds-num">{formatMarketMoney(p.market_value, market)}</td>
                <td className={`ds-t-right ds-num ${tone(p.unrealized_pnl)}`}>
                  {formatMarketMoney(p.unrealized_pnl, market)} ({pct(p.unrealized_pnl_pct)})
                </td>
                <td className="ds-t-right ds-num">{formatTradeHolding(p.holding_days, p.holding_bars)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
