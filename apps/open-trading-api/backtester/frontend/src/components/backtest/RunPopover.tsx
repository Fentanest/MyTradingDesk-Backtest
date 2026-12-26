"use client";

import { useRef, type ReactNode } from "react";
import { useOutsideClick } from "@/generated/frontend-shared/hooks/use-outside-click";
import { useFocusTrap } from "@/lib/strategy-editor/useFocusTrap";

export interface RunPopoverProps {
  id: string;
  label: ReactNode;
  dialogLabel: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  children: ReactNode;
  align?: "left" | "right";
  className?: string;
}

/** 상단 실행 바의 팝오버 버튼 + 포커스 트랩 대화상자. */
export function RunPopover({
  id,
  label,
  dialogLabel,
  open,
  onOpenChange,
  children,
  align = "left",
  className = "",
}: RunPopoverProps) {
  const triggerRef = useRef<HTMLButtonElement>(null);
  const popoverRef = useFocusTrap<HTMLDivElement>(open, () => onOpenChange(false), triggerRef);
  useOutsideClick([triggerRef, popoverRef], () => onOpenChange(false), open);
  return (
    <div className={`se-bt-popover-wrap ${align === "right" ? "is-right" : ""} ${className}`.trim()} data-popover={id}>
      <button
        ref={triggerRef}
        type="button"
        className={`ds-btn ds-btn--secondary ds-btn--sm se-bt-popover-trigger${open ? " is-active" : ""}`}
        aria-expanded={open}
        aria-haspopup="dialog"
        aria-controls={open ? `backtest-popover-${id}` : undefined}
        onClick={() => onOpenChange(!open)}
      >
        {label}
        <span aria-hidden="true"> ▾</span>
      </button>
      {open && (
        <div
          ref={popoverRef}
          id={`backtest-popover-${id}`}
          className="ds-card se-bt-popover"
          role="dialog"
          aria-label={dialogLabel}
          tabIndex={-1}
        >
          {children}
        </div>
      )}
    </div>
  );
}
