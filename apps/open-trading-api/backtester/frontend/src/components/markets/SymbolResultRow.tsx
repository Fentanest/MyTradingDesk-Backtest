"use client";

type SymbolResultRowProps = {
  code: string;
  name: string;
  mode: "all" | "list";
  draftMode: boolean;
  drafted: boolean;
  inList: boolean;
  inEffective: boolean;
  excluded: boolean;
  minuteKnown: boolean;
  minuteEnabled: boolean;
  selected: boolean;
  busy: boolean;
  onAdd: () => void;
  onRemove: () => void;
  onExclude: () => void;
  onInclude: () => void;
  onDraftAdd: () => void;
  onDraftRemove: () => void;
  onToggleMinute: () => void;
};

export function SymbolResultRow({
  code,
  name,
  mode,
  draftMode,
  drafted,
  inList,
  inEffective,
  excluded,
  minuteKnown,
  minuteEnabled,
  selected,
  busy,
  onAdd,
  onRemove,
  onExclude,
  onInclude,
  onDraftAdd,
  onDraftRemove,
  onToggleMinute,
}: SymbolResultRowProps) {
  return (
    <div className="mr-result-row" id={`symbol-option-${code}`} role="option" aria-selected={selected} data-symbol={code}>
      <div className="mr-result-main">
        <span className="mr-result-name">{name || "종목명 미확인"}</span>
        <span className="mr-result-meta">{code}</span>
      </div>
      <div className="mr-result-actions">
        {draftMode ? (
          drafted ? (
            <>
              <span className="ds-muted">✓ 담김</span>
              <button type="button" className="ds-btn ds-btn--ghost ds-btn--sm" disabled={busy} onClick={onDraftRemove}>
                빼기
              </button>
            </>
          ) : (
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onDraftAdd}>
              담기
            </button>
          )
        ) : mode === "list" ? (
          inList ? (
            <>
              <span>{inEffective ? "✓ 받는 중" : "목록에 있지만 지금은 받지 않음"}</span>
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onRemove}>
                제외
              </button>
              {inEffective && minuteKnown ? (
                <button
                  type="button"
                  className="ds-btn ds-btn--ghost ds-btn--sm"
                  aria-label={`${code} 분봉 수집`}
                  aria-pressed={minuteEnabled}
                  disabled={busy}
                  onClick={onToggleMinute}
                >
                  분봉 ({minuteEnabled ? "●" : "○"})
                </button>
              ) : null}
            </>
          ) : (
            <>
              <span>받지 않음</span>
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onAdd}>
                추가
              </button>
            </>
          )
        ) : excluded && !inEffective ? (
          <>
            <span>제외한 종목</span>
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onInclude}>
              다시 포함
            </button>
          </>
        ) : inEffective ? (
          <>
            <span>✓ 전 종목 자동에 포함</span>
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onExclude}>
              제외
            </button>
            {minuteKnown ? (
              <button
                type="button"
                className="ds-btn ds-btn--ghost ds-btn--sm"
                aria-label={`${code} 분봉 수집`}
                aria-pressed={minuteEnabled}
                disabled={busy}
                onClick={onToggleMinute}
              >
                분봉 ({minuteEnabled ? "●" : "○"})
              </button>
            ) : null}
          </>
        ) : (
          <span>받지 않음</span>
        )}
      </div>
    </div>
  );
}
