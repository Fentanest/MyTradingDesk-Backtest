"use client";

import { useId, type ReactNode } from "react";
import { ModalDialog } from "./ModalDialog";

export function ConfirmDialog({
  open,
  title,
  description,
  children,
  confirmLabel = "확인",
  cancelLabel = "취소",
  tone = "primary",
  busy = false,
  onConfirm,
  onCancel,
}: {
  open: boolean;
  title: string;
  description?: ReactNode;
  children?: ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: "primary" | "danger";
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const titleId = useId();
  const handleCancel = () => {
    if (!busy) onCancel();
  };
  return (
    <ModalDialog open={open} onClose={handleCancel} dismissible={!busy} labelledBy={titleId}>
      <h2 id={titleId} className="mr-modal-title">{title}</h2>
      {description ? <div className="mr-modal-note">{description}</div> : null}
      {children}
      <div className="mr-modal-actions">
        <button
          type="button"
          className={`ds-btn ${tone === "danger" ? "ds-btn--danger" : "ds-btn--primary"} ds-btn--sm`}
          disabled={busy}
          onClick={onConfirm}
        >
          {busy ? "처리 중…" : confirmLabel}
        </button>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={onCancel}>
          {cancelLabel}
        </button>
      </div>
    </ModalDialog>
  );
}
