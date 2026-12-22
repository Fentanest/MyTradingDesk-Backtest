import { candlePeriodLabel } from "@/lib/api/ingestion-observability";
import { capacityRows, formatDurationHours, summarizeCapacityProjection, type CapacityProjection, type Market, type TargetView } from "@/lib/api/collection-targets";

type Scenario = NonNullable<TargetView["call_budget_scenario"]>;
const n = (value: number | null | undefined) => value === null || value === undefined ? "해당 없음" : value.toLocaleString();
const RATE_UNIT_PATTERN = new RegExp("(\\d+(?:\\.\\d+)?)\\s*req" + "/s", "gi");
export function humanizeProviderLabel(label: string): string {
  return label.replace(RATE_UNIT_PATTERN, "초당 $1회");
}

/** KR·US 공용 수집 용량 추정. 시장별 컴포넌트를 따로 두지 않는다. */
export function CapacityProjectionCard({ market, projection, scenario }: { market: Market; projection?: CapacityProjection | null; scenario?: Scenario | null }) {
  const summary = summarizeCapacityProjection(projection);
  if (!projection || !summary) return null;
  const { daily, minute, keys } = capacityRows(projection);
  const badge = summary.severity === "ok" ? ["ds-badge--success", "예산 내"]
    : summary.severity === "warn" ? ["ds-badge--warning", "증권사 API 키 2개 필요"] : ["ds-badge--danger", "예산 초과"];
  const range = (min?: number, max?: number) => min === max ? n(min) : `${n(min)}~${n(max)}`;
  return <section className="ds-stack mr-projection" aria-label={`${market === "kr" ? "국장" : "미장"} 수집 용량 추정`} data-testid="capacity-projection">
    <div className="mr-row">
      <strong>수집 용량 추정</strong>
      <span className={`ds-badge ${badge[0]}`}>{badge[1]}</span>
      <span className="mr-caption">대략적인 예상 · 실제와 다를 수 있음</span>
      {projection.provider_label && <span className="ds-muted">{humanizeProviderLabel(projection.provider_label)}</span>}
    </div>
    <p>일봉 {n(projection.effective_daily_symbols)}종목 · 분봉 {n(projection.effective_minute_symbols)}종목 · 활성 분봉 주기 {projection.active_minute_periods.length ? projection.active_minute_periods.map(candlePeriodLabel).join(", ") : "없음"}</p>
    <p>예상 호출: 일봉 {n(daily?.estimated_calls)}회 · 분봉 {range(minute?.min_calls, minute?.max_calls)}회</p>
    {summary.overBudget && <p role="status" className="ds-negative">{summary.advice}</p>}
    <div className="mr-table-scroll mr-projection-scroll"><table className="ds-table">
      <thead><tr><th>증권사 API 키 개수</th><th>일봉 소요(창 비율)</th><th>일봉 상한 종목</th><th>분봉 소요(최소~최대)</th><th>분봉 창 비율</th><th>분봉 상한 종목(보수적/낙관적)</th></tr></thead>
      <tbody>{keys.map(row => <tr key={row.keys}>
        <td>{row.keys}개</td>
        <td>{row.daily ? `${formatDurationHours(row.daily.estimated_seconds)} (${row.daily.pct_of_window}%)` : "미확인"}</td>
        <td>{n(row.daily?.max_symbols_in_budget)}</td>
        <td>{row.minute ? `${formatDurationHours(row.minute.min_seconds)}~${formatDurationHours(row.minute.max_seconds)}` : "미확인"}</td>
        <td>{row.minute ? `${row.minute.min_pct_of_window}~${row.minute.max_pct_of_window}%` : "미확인"}</td>
        <td>{n(row.minute?.max_symbols_in_budget_conservative)} / {n(row.minute?.max_symbols_in_budget_optimistic)}</td>
      </tr>)}</tbody>
    </table></div>
    {scenario && <details className="ds-muted"><summary>기준 시나리오 참고</summary>
      <p>{scenario.symbols.toLocaleString()}종목 · 7주기 기준 거래일당 {scenario.seven_period_calls_per_day_min.toLocaleString()}–{scenario.seven_period_calls_per_day_max.toLocaleString()}회 호출. 단일 키 호출당 {scenario.seconds_per_call.toFixed(2)}초 적용 시 {formatDurationHours(scenario.seven_period_calls_per_day_min * scenario.seconds_per_call)}–{formatDurationHours(scenario.seven_period_calls_per_day_max * scenario.seconds_per_call)}.</p>
      <p>120·240분을 더한 9주기는 거래일당 {scenario.nine_period_additional_calls_per_day.toLocaleString()}회 추가. 재시도·겹침 등 추정 보정계수 {scenario.overhead_factor}.</p>
    </details>}
  </section>;
}
