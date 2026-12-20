"use client";

export type RosterFilter = "all" | "minute" | "period" | "excluded";

export function RosterToolbar({
  filter,
  onFilterChange,
  counts,
  showExcluded,
  selectedCount,
  busy,
  onBulkMinute,
  onBulkExclude,
  onClearSelection,
}: {
  filter: RosterFilter;
  onFilterChange: (filter: RosterFilter) => void;
  counts: { all: number; minute: number; period: number; excluded: number };
  showExcluded: boolean;
  selectedCount: number;
  busy: boolean;
  onBulkMinute: (enabled: boolean) => void;
  onBulkExclude: () => void;
  onClearSelection: () => void;
}) {
  const options: Array<[RosterFilter, string]> = [
    ["all", "전체"],
    ["minute", "분봉 포함"],
    ["period", "일봉만"],
    ...(showExcluded ? ([["excluded", `제외한 종목 ${counts.excluded.toLocaleString("ko-KR")}`]] as Array<[RosterFilter, string]>) : []),
  ];
  return (
    <div className="mr-roster-toolbar">
      <div className="ds-segment" role="tablist" aria-label="받는 종목 필터">
        {options.map(([value, label]) => (
          <button
            key={value}
            type="button"
            role="tab"
            aria-selected={filter === value}
            className={filter === value ? "is-active" : undefined}
            onClick={() => onFilterChange(value)}
          >
            {label}
          </button>
        ))}
      </div>
      {selectedCount > 0 ? (
        <div className="mr-roster-toolbar-group" role="group" aria-label="선택 종목 일괄 적용">
          <strong className="mr-status-line">{selectedCount}개 선택</strong>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={() => onBulkMinute(true)}>
            분봉 켜기
          </button>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={() => onBulkMinute(false)}>
            분봉 끄기
          </button>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onBulkExclude}>
            제외
          </button>
          <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" disabled={busy} onClick={onClearSelection}>
            선택 해제
          </button>
        </div>
      ) : null}
    </div>
  );
}
