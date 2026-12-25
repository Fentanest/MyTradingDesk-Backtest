"use client";

import type { ReactNode } from "react";
import { useFocusTrap } from "@/generated/frontend-shared/hooks/use-focus-trap";

/** Accessible modal surface: focus trap, Esc close, and focus return to opener. */
export function ModalDialog({
  open,
  onClose,
  labelledBy,
  className,
  variant = "center",
  children,
}: {
  open: boolean;
  onClose: () => void;
  labelledBy?: string;
  className?: string;
  variant?: "center" | "drawer";
  children: ReactNode;
}) {
  const panelRef = useFocusTrap<HTMLDivElement>(open, onClose);

  if (!open) return null;
  return (
    <div
      className={variant === "drawer" ? "mr-drawer-layer" : "mr-modal-layer"}
      onMouseDown={event => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={panelRef}
        className={`${variant === "drawer" ? "mr-drawer-panel" : "ds-card mr-modal"} ${className ?? ""}`.trim()}
        role="dialog"
        aria-modal="true"
        aria-labelledby={labelledBy}
        tabIndex={-1}
      >
        {children}
      </div>
    </div>
  );
}
