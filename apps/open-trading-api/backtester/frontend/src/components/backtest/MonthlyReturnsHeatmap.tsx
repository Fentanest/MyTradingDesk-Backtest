import { buildHeatmapRows, formatHeatmapCell } from "@/lib/api/backtest-report";
import type { MonthlyReturnRow, YearlyReturnRow } from "@/types/backtest";

const MONTHS = Array.from({ length: 12 }, (_, i) => `${i + 1}월`);
const MAX_INTENSITY_PCT = 10;

function cellStyle(value: number | null): React.CSSProperties | undefined {
  if (value === null || value === 0) return undefined;
  const alpha = Math.round(Math.min(Math.abs(value) / MAX_INTENSITY_PCT, 1) * 35) + 8;
  const token = value > 0 ? "--ds-up" : "--ds-down";
  return { background: `color-mix(in srgb, var(${token}) ${alpha}%, transparent)` };
}

function cellClass(value: number | null): string {
  return value === null || value === 0 ? "ds-t-right ds-num" : `ds-t-right ds-num ${value > 0 ? "ds-up" : "ds-down"}`;
}

/** 월별/연별 수익률 히트맵. 국장·미장 공용(색은 data-market 의 ds-up/ds-down 을 따른다). */
export function MonthlyReturnsHeatmap({ monthly, yearly }: {
  monthly?: readonly MonthlyReturnRow[];
  yearly?: readonly YearlyReturnRow[];
}) {
  const rows = buildHeatmapRows(monthly, yearly);
  if (rows.length === 0) return null;
  return (
    <section className="ds-card ds-stack" data-testid="backtest-monthly-heatmap" aria-label="월별 수익률">
      <h3 className="ds-prose-title">월별 수익률</h3>
      <div className="ds-backtest-table-scroll">
        <table className="ds-table">
          <thead>
            <tr>
              <th>연도</th>
              {MONTHS.map(label => <th key={label} className="ds-t-right">{label}</th>)}
              <th className="ds-t-right">연간</th>
            </tr>
          </thead>
          <tbody>
            {rows.map(row => (
              <tr key={row.year}>
                <td className="ds-data-md">{row.year}</td>
                {row.months.map((value, i) => (
                  <td key={i} className={cellClass(value)} style={cellStyle(value)}>{formatHeatmapCell(value)}</td>
                ))}
                <td className={cellClass(row.yearly)} style={cellStyle(row.yearly)}>{formatHeatmapCell(row.yearly)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
