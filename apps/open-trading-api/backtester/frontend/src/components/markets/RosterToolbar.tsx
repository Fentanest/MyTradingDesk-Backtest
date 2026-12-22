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
  mode,
  draftMode = false,
  draftView = "all",
  draftCount = 0,
  onPickSelectedForDraft,
  onDraftViewChange,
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
  mode?: "all" | "list";
  draftMode?: boolean;
  draftView?: "all" | "picked";
  draftCount?: number;
  onPickSelectedForDraft?: () => void;
  onDraftViewChange?: (view: "all" | "picked") => void;
}) {
  if (draftMode) {
    return (
      <div className="mr-roster-toolbar">
        <div className="ds-segment" role="tablist" aria-label="받는 종목 필터">
          <button
            type="button"
            role="tab"
            aria-selected={draftView === "all"}
            className={draftView === "all" ? "is-active" : undefined}
            onClick={() => onDraftViewChange?.("all")}
          >
            {`전체 목록에서 고르기 (${counts.all.toLocaleString("ko-KR")})`}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={draftView === "picked"}
            className={draftView === "picked" ? "is-active" : undefined}
            onClick={() => onDraftViewChange?.("picked")}
          >
            {`담은 종목만 보기 (${draftCount.toLocaleString("ko-KR")})`}
          </button>
        </div>
      </div>
    );
  }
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
          {mode === "all" ? (
            <button
              type="button"
              className="ds-btn ds-btn--secondary ds-btn--sm"
              disabled={busy}
              onClick={() => onPickSelectedForDraft?.()}
            >
              선택한 {selectedCount}종목만 받기…
            </button>
          ) : null}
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
