"use client";

import { RefreshCw } from "@/generated/frontend-shared/ui/icons";
import { capacityRows, formatDurationHours, summarizeCapacityProjection, type CapacityProjection } from "@/lib/api/collection-targets";

function formatSpan(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return "0분";
  return seconds >= 3600 ? formatDurationHours(seconds) : `${Math.max(1, Math.round(seconds / 60))}분`;
}

export function ScopeBar({
  mode,
  minuteCount,
  projection,
  busy,
  loading,
  draftMode,
  draftCount,
  refreshTitle,
  onRefresh,
  onRequestMode,
  onOpenDrawer,
  onConfirmDraft,
  onCancelDraft,
  draftItems,
  onRemoveDraftCode,
  onClearDraft,
}: {
  mode: "all" | "list";
  minuteCount: number | null;
  projection?: CapacityProjection | null;
  busy: boolean;
  loading: boolean;
  draftMode: boolean;
  draftCount: number;
  refreshTitle: string;
  onRefresh: () => void;
  onRequestMode: (mode: "all" | "list") => void;
  onOpenDrawer: (focusAdvice?: boolean) => void;
  onConfirmDraft: () => void;
  onCancelDraft: () => void;
  draftItems?: ReadonlyArray<{ code: string; name?: string }>;
  onRemoveDraftCode?: (code: string) => void;
  onClearDraft?: () => void;
}) {
  if (draftMode) {
    const items = draftItems ?? [];
    return (
      <div className="mr-scopebar">
        <div className="mr-draft-panel" data-testid="draft-picked-panel">
          <div className="mr-draft-panel-head">
            <div className="mr-draft-panel-title">
              <strong>내가 담은 종목 {draftCount}개</strong>
              <span className="mr-caption">
                {draftCount === 0
                  ? "아래 검색창에서 [담기]를 누르거나 목록에서 체크해 종목을 골라 주세요."
                  : "목록을 확인한 뒤 오른쪽 적용 버튼을 누르면 이 종목들만 수집합니다."}
              </span>
            </div>
            <div className="mr-inline-controls">
              {draftCount > 0 ? (
                <>
                  <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" disabled={busy} onClick={onClearDraft}>
                    모두 비우기
                  </button>
                  <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" disabled={busy} onClick={onConfirmDraft}>
                    {draftCount}종목만 받기 적용
                  </button>
                </>
              ) : null}
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onCancelDraft}>
                취소
              </button>
            </div>
          </div>
          {items.length > 0 ? (
            <div className="mr-chip-row" role="list" aria-label="담은 종목 목록">
              {items.map(item => (
                <button
                  key={item.code}
                  type="button"
                  className="mr-chip mr-chip--active"
                  aria-label={`${item.name || item.code} 담기 해제`}
                  disabled={busy}
                  onClick={() => onRemoveDraftCode?.(item.code)}
                >
                  {item.name ? `${item.name} (${item.code})` : item.code} <span aria-hidden="true">×</span>
                </button>
              ))}
            </div>
          ) : null}
        </div>
      </div>
    );
  }

  const summary = summarizeCapacityProjection(projection);
  const keyRows = projection ? capacityRows(projection).keys : [];
  const one = keyRows.find(row => row.keys === 1) ?? keyRows[0];
  const dailySeconds = one?.daily?.estimated_seconds ?? 0;
  const minSeconds = dailySeconds + (one?.minute?.min_seconds ?? 0);
  const maxSeconds = dailySeconds + (one?.minute?.max_seconds ?? 0);
  const rangeText = minSeconds > 0 || maxSeconds > 0 ? `하루 약 ${formatSpan(minSeconds)}~${formatSpan(maxSeconds)}` : "";
  const severity = summary?.severity ?? null;
  const summaryClass = severity === "warn" ? "mr-scope-summary mr-scope-summary--warn" : severity === "over" ? "mr-scope-summary mr-scope-summary--over" : "mr-scope-summary";

  return (
    <div className="mr-scopebar">
      <div className="mr-scope-summary">
        <div className="ds-segment" role="radiogroup" aria-label="받는 범위">
          {(["all", "list"] as const).map(value => (
            <button
              key={value}
              type="button"
              role="radio"
              aria-checked={mode === value}
              className={mode === value ? "is-active" : undefined}
              onClick={() => {
                if (mode !== value) onRequestMode(value);
              }}
            >
              {value === "all" ? "전 종목 자동" : "고른 종목만"}
            </button>
          ))}
        </div>
        <div className={summaryClass}>
          {summary ? (
            <>
              <span className={`mr-scope-dot mr-scope-dot--${severity}`} aria-hidden="true" />
              <span>분봉 포함 {minuteCount === null ? "—" : minuteCount.toLocaleString("ko-KR")}</span>
              {rangeText ? <span>· {rangeText}</span> : null}
              {severity === "ok" ? <span>· 여유 있음</span> : null}
              {severity === "warn" ? <span>· API 키 1개로는 빠듯해요 (2개면 가능)</span> : null}
              {severity === "over" ? <span>· 수집 시간 안에 못 끝나요</span> : null}
            </>
          ) : (
            <span className="mr-caption">
              {loading ? "종목 목록과 수집 용량을 확인하고 있어요…" : "용량 정보를 확인하고 있어요"}
            </span>
          )}
        </div>
        {severity === "over" ? (
          <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" onClick={() => onOpenDrawer(true)}>
            줄이는 방법 보기
          </button>
        ) : null}
        {severity === "over" && summary?.advice ? <span className="mr-caption">{summary.advice}</span> : null}
      </div>
      <div className="mr-inline-controls">
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => onOpenDrawer(false)}>
          분봉·용량 설정
        </button>
        <button
          type="button"
          className="ds-icon-btn"
          aria-label="내 수집 종목 새로고침"
          title={refreshTitle}
          disabled={loading || busy}
          onClick={onRefresh}
        >
          <RefreshCw className="ds-icon ds-icon--sm" />
        </button>
      </div>
    </div>
  );
}
