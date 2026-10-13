"use client";

import { useEffect, type ReactNode } from "react";
import { Info, TriangleAlert, X } from "@/generated/frontend-shared/ui/icons";

export type DsConfirmSheetVariant = "info" | "primary" | "danger";

/**
 * 공용 모바일 확인/정보 시트.
 *
 * 히스토리 소유권은 호출자가 `useSheetHistory`로 가진다. 이 컴포넌트는 표현과
 * body scroll lock만 담당해 주문 controller나 라우팅 상태를 복제하지 않는다.
 */
export function DsConfirmSheet({
  open,
  title,
  description,
  children,
  variant = "primary",
  confirmLabel = "확인",
  cancelLabel = "닫기",
  onConfirm,
  onClose,
  layerIndex,
}: {
  open: boolean;
  title: string;
  description?: string;
  children?: ReactNode;
  variant?: DsConfirmSheetVariant;
  confirmLabel?: string;
  cancelLabel?: string;
  onConfirm?: () => void;
  onClose: () => void;
  /** Nested order confirmations must sit above the still-open order ticket. */
  layerIndex?: number;
}) {
  useEffect(() => {
    if (!open) return;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      document.body.style.overflow = previousOverflow;
    };
  }, [open]);

  if (!open) return null;

  const Icon = variant === "info" ? Info : TriangleAlert;
  return (
    <div className="ds-confirm-sheet-layer ds-m-sheet-layer" role="presentation" style={layerIndex ? { zIndex: layerIndex } : undefined}>
      <button type="button" className="ds-mobile-menu-backdrop ds-m-sheet-backdrop" onClick={onClose} aria-label={`${title} 닫기`} />
      <section className="ds-confirm-sheet ds-m-sheet" role="dialog" aria-modal="true" aria-label={title}>
        <header className="ds-mobile-menu-head">
          <div className="ds-row" style={{ flexDirection: "row" }}>
            <Icon className={`ds-icon ds-icon--md ${variant === "danger" ? "ds-down" : ""}`} />
            <strong>{title}</strong>
          </div>
          <button type="button" className="ds-icon-btn" onClick={onClose} aria-label={`${title} 닫기`}>
            <X className="ds-icon ds-icon--md" />
          </button>
        </header>
        <div className="ds-confirm-sheet-body">
          {description ? <p className="ds-prose-body">{description}</p> : null}
          {children}
        </div>
        <footer className="ds-confirm-sheet-actions">
          {variant !== "info" && onConfirm ? (
            <button type="button" className="ds-btn ds-btn--secondary" onClick={onClose}>{cancelLabel}</button>
          ) : null}
          <button
            type="button"
            className={`ds-btn ${variant === "danger" ? "ds-btn--danger" : "ds-btn--primary"}`}
            onClick={onConfirm ?? onClose}
          >
            {variant === "info" ? cancelLabel : confirmLabel}
          </button>
        </footer>
      </section>
    </div>
  );
}
