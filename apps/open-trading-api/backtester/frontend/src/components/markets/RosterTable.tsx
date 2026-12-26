"use client";

import type { Market, TargetView } from "@/lib/api/collection-targets";
import { useSymbolNames } from "@/lib/use-symbol-names";
import type { RosterFilter } from "./RosterToolbar";

export type RosterRow = { code: string; excluded?: boolean };

export function RosterTable({
  market,
  mode,
  rows,
  loading,
  targetsLoaded,
  selected,
  busy,
  draftMode = false,
  filter,
  progress,
  minuteRaw,
  onSelect,
  onToggleMinute,
  onRemove,
  onExclude,
  onInclude,
}: {
  market: Market;
  mode: "all" | "list";
  rows: RosterRow[];
  loading: boolean;
  targetsLoaded: boolean;
  selected: string[];
  busy: boolean;
  draftMode?: boolean;
  filter: RosterFilter;
  progress?: TargetView["progress"];
  minuteRaw: (code: string) => boolean | undefined;
  onSelect: (code: string, checked: boolean) => void;
  onToggleMinute: (code: string, enabled: boolean) => void;
  onRemove: (code: string, label?: string) => void;
  onExclude: (code: string, label?: string) => void;
  onInclude: (code: string, label?: string) => void;
}) {
  const names = useSymbolNames(rows.map(row => ({ market, code: row.code })));
  const excludedView = filter === "excluded";
  const showSkeleton = loading && !targetsLoaded;
  const selectableCodes = excludedView ? [] : rows.filter(row => !row.excluded).map(row => row.code);
  const allSelected = selectableCodes.length > 0 && selectableCodes.every(code => selected.includes(code));

  if (showSkeleton) {
    return (
      <div className="mr-table-scroll mr-roster-scroll" aria-busy="true" aria-label="받는 종목을 준비하고 있어요">
        <table className="ds-table mr-roster-table">
          <thead>
            <tr>
              <th className="mr-col-check" aria-label="선택" />
              <th>종목명·코드</th>
              <th>분봉 스위치</th>
              <th>상태</th>
              <th className="mr-col-action">제외</th>
            </tr>
          </thead>
          <tbody>
            {Array.from({ length: 8 }, (_, index) => (
              <tr key={index} className="mr-skeleton-row" aria-hidden="true">
                <td className="mr-col-check"><span className="mr-skeleton-line mr-skeleton-line--short" /></td>
                <td className="mr-col-name"><span className="mr-skeleton-line mr-skeleton-line--wide" /><span className="mr-skeleton-line mr-skeleton-line--short" /></td>
                <td className="mr-col-minute"><span className="mr-skeleton-line mr-skeleton-line--short" /></td>
                <td className="mr-col-status"><span className="mr-skeleton-line mr-skeleton-line--short" /></td>
                <td className="mr-col-action"><span className="mr-skeleton-line mr-skeleton-line--short" /></td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }

  if (rows.length === 0) {
    const emptyText = excludedView
      ? "제외한 종목이 없어요."
      : mode === "list" && filter === "all"
        ? "아직 고른 종목이 없어요. 위 검색창에서 종목을 찾아 추가하세요."
        : "조건에 맞는 종목이 없어요.";
    return (
      <div className="mr-empty-state">
        <p className="mr-status-line">{emptyText}</p>
        {mode === "list" && filter === "all" ? (
          <button
            type="button"
            className="ds-btn ds-btn--secondary ds-btn--sm"
            onClick={() => document.getElementById("symbol-omnibox")?.focus()}
          >
            종목 찾기
          </button>
        ) : null}
      </div>
    );
  }

  return (
    <div className="mr-table-scroll mr-roster-scroll">
      <table className="ds-table mr-roster-table" aria-busy={loading}>
        <thead>
          <tr>
            <th className="mr-col-check" aria-label="선택">
              {selectableCodes.length > 0 ? (
                <label className="mr-checkbox-hit">
                  <input
                    type="checkbox"
                    aria-label="현재 페이지 전체 선택"
                    checked={allSelected}
                    disabled={busy}
                    onChange={event => {
                      const checked = event.target.checked;
                      for (const code of selectableCodes) onSelect(code, checked);
                    }}
                  />
                </label>
              ) : null}
            </th>
            <th>종목명·코드</th>
            <th>분봉 스위치</th>
            <th>상태</th>
            <th className="mr-col-action">제외</th>
          </tr>
        </thead>
        <tbody>
          {rows.map(row => {
            const label = names(market, row.code) || row.code;
            const excluded = Boolean(row.excluded) || excludedView;
            const enabledRaw = minuteRaw(row.code);
            const minuteKnown = enabledRaw !== undefined;
            const minuteEnabled = enabledRaw === true;
            const running = excluded ? undefined : progress?.symbols.find(symbol => symbol.code === row.code && symbol.state === "running");
            const percent = running?.requests.find(request => request.progress_percent !== null)?.progress_percent ?? null;
            const progressText = running ? `과거 봉 받는 중${percent !== null ? ` ${Math.round(percent)}%` : ""}` : "";
            return (
              <tr key={row.code}>
                <td className="mr-col-check">
                  {excluded ? null : (
                    <label className="mr-checkbox-hit">
                      <input
                        type="checkbox"
                        aria-label={`${row.code} 선택`}
                        checked={selected.includes(row.code)}
                        disabled={busy}
                        onChange={event => onSelect(row.code, event.target.checked)}
                      />
                    </label>
                  )}
                </td>
                <td className="mr-col-name">
                  <strong>{names(market, row.code) || "종목명 미확인"}</strong>
                  <br />
                  <small className="ds-muted">{row.code}</small>
                  <span className="mr-mobile-minute">
                    {" · "}
                    {excluded ? "제외한 종목" : minuteKnown ? (minuteEnabled ? "분봉 켜짐" : "일봉만") : "분봉 설정 확인 중"}
                  </span>
                </td>
                <td className="mr-col-minute">
                  {excluded ? (
                    <span className="mr-caption">—</span>
                  ) : minuteKnown ? (
                    <button
                      type="button"
                      className="ds-btn ds-btn--ghost ds-btn--sm"
                      aria-label={`${row.code} 분봉 수집`}
                      aria-pressed={minuteEnabled}
                      disabled={busy}
                      onClick={() => onToggleMinute(row.code, !minuteEnabled)}
                    >
                      분봉 ({minuteEnabled ? "●" : "○"})
                    </button>
                  ) : (
                    <span className="mr-caption">확인 중</span>
                  )}
                </td>
                <td className="mr-col-status">
                  {progressText ? (
                    <span className="ds-badge ds-badge--primary">{progressText}</span>
                  ) : excluded ? (
                    <span className="ds-badge ds-badge--muted">제외됨</span>
                  ) : draftMode ? (
                    selected.includes(row.code)
                      ? <span className="ds-badge ds-badge--primary">초안 추가</span>
                      : <span className="ds-badge ds-badge--muted">수집 대상</span>
                  ) : (
                    <span className="ds-badge ds-badge--success">수집 대상</span>
                  )}
                </td>
                <td className="mr-col-action">
                  {excluded ? (
                    <button
                      type="button"
                      className="ds-btn ds-btn--secondary ds-btn--sm"
                      disabled={busy}
                      onClick={() => onInclude(row.code, label)}
                    >
                      다시 포함
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="ds-btn ds-btn--secondary ds-btn--sm"
                      disabled={busy}
                      onClick={() => {
                        if (mode === "all") onExclude(row.code, label);
                        else onRemove(row.code, label);
                      }}
                    >
                      제외
                    </button>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
