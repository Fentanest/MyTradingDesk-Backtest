"use client";

import { useEffect, useRef, type RefObject } from "react";

export const FOCUSABLE_SELECTOR = [
  "a[href]",
  "button:not([disabled])",
  "input:not([disabled]):not([type=hidden])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "[tabindex]:not([tabindex='-1'])",
].join(",");

/** Collect keyboard-focusable descendants in DOM order. */
export function focusableElements(container: HTMLElement | null): HTMLElement[] {
  if (!container) return [];
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (element) =>
      !element.hasAttribute("disabled") &&
      !element.hasAttribute("hidden") &&
      element.getAttribute("aria-hidden") !== "true",
  );
}

/**
 * Pure wrap-around index helper for Tab/Shift+Tab trapping.
 * Returns `-1` when there is nothing to focus.
 */
export function getNextFocusIndex(
  currentIndex: number,
  count: number,
  shiftKey: boolean,
): number {
  if (count <= 0) return -1;
  if (currentIndex < 0 || currentIndex >= count) return shiftKey ? count - 1 : 0;
  return shiftKey ? (currentIndex - 1 + count) % count : (currentIndex + 1) % count;
}

/** Top-most open modal/focus trap handles Tab and Escape. */
const modalStack: symbol[] = [];

let bodyScrollLockCount = 0;
let bodyScrollLockPrevious: string | null = null;

/**
 * Ref-counted body scroll lock shared by nested modal surfaces.
 * Returns a release callback that is safe to call more than once.
 */
export function lockBodyScroll(): () => void {
  if (typeof document === "undefined") return () => {};
  if (bodyScrollLockCount === 0) {
    bodyScrollLockPrevious = document.body.style.overflow;
    document.body.style.overflow = "hidden";
  }
  bodyScrollLockCount += 1;
  let released = false;
  return () => {
    if (released) return;
    released = true;
    bodyScrollLockCount = Math.max(0, bodyScrollLockCount - 1);
    if (bodyScrollLockCount === 0) {
      document.body.style.overflow = bodyScrollLockPrevious ?? "";
      bodyScrollLockPrevious = null;
    }
  };
}

export interface FocusTrapOptions {
  /** Keep Tab/Shift+Tab inside the container. Defaults to true. */
  trapFocus?: boolean;
  /** Close on Escape when this trap is the top-most one. Defaults to true. */
  closeOnEscape?: boolean;
  /** Lock document body scrolling while open (ref-counted). Defaults to false. */
  lockBodyScroll?: boolean;
  /** Restore focus to the opener after close. Defaults to true. */
  restoreFocus?: boolean;
}

/**
 * Modal dialog/drawer/popover focus trap:
 * - focuses `[autofocus]` or the first focusable element inside on open,
 * - keeps Tab/Shift+Tab inside,
 * - closes on Escape and restores focus to the opening trigger,
 * - respects a shared top-most modal stack and optional ref-counted scroll lock.
 */
export function useFocusTrap<T extends HTMLElement>(
  open: boolean,
  onClose: () => void,
  returnFocusRef?: RefObject<HTMLElement | null>,
  options: FocusTrapOptions = {},
): RefObject<T | null> {
  const containerRef = useRef<T | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const optionsRef = useRef(options);
  optionsRef.current = options;
  const trapFocus = options.trapFocus ?? true;
  const closeOnEscape = options.closeOnEscape ?? true;
  const shouldLockBodyScroll = options.lockBodyScroll ?? false;
  const restoreFocus = options.restoreFocus ?? true;

  useEffect(() => {
    if (!open) return;
    const id = Symbol("focus-trap");
    modalStack.push(id);
    const releaseScrollLock = shouldLockBodyScroll ? lockBodyScroll() : null;
    const previous =
      returnFocusRef?.current ??
      (typeof document !== "undefined" &&
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null);
    const node = containerRef.current;

    const focusFirst = () => {
      const target =
        node?.querySelector<HTMLElement>("[autofocus]") ??
        focusableElements(node)[0] ??
        node;
      target?.focus({ preventScroll: true });
    };

    const timer =
      typeof window !== "undefined" ? window.setTimeout(focusFirst, 0) : null;

    const onKeyDown = (event: KeyboardEvent) => {
      if (modalStack[modalStack.length - 1] !== id) return;
      if (event.key === "Escape" && closeOnEscape) {
        event.preventDefault();
        event.stopPropagation();
        onCloseRef.current();
        return;
      }
      if (event.key !== "Tab" || !(optionsRef.current.trapFocus ?? true)) return;
      const items = focusableElements(node);
      if (items.length === 0) {
        event.preventDefault();
        node?.focus({ preventScroll: true });
        return;
      }
      const active = document.activeElement as HTMLElement | null;
      const index = active ? items.indexOf(active) : -1;
      if (index === -1) {
        event.preventDefault();
        (event.shiftKey ? items[items.length - 1] : items[0]).focus();
        return;
      }
      const next = getNextFocusIndex(index, items.length, event.shiftKey);
      const atEdge = event.shiftKey ? index === 0 : index === items.length - 1;
      if (atEdge && next >= 0) {
        event.preventDefault();
        items[next].focus();
      }
    };

    if (typeof document !== "undefined") {
      document.addEventListener("keydown", onKeyDown, true);
    }

    return () => {
      if (timer !== null && typeof window !== "undefined") {
        window.clearTimeout(timer);
      }
      if (typeof document !== "undefined") {
        document.removeEventListener("keydown", onKeyDown, true);
      }
      const stackIndex = modalStack.lastIndexOf(id);
      if (stackIndex !== -1) modalStack.splice(stackIndex, 1);
      releaseScrollLock?.();
      if (restoreFocus && typeof window !== "undefined") {
        window.setTimeout(() => {
          if (
            previous &&
            typeof document !== "undefined" &&
            document.contains(previous) &&
            typeof previous.focus === "function"
          ) {
            previous.focus({ preventScroll: true });
          }
        }, 0);
      }
    };
  }, [
    open,
    returnFocusRef,
    trapFocus,
    closeOnEscape,
    shouldLockBodyScroll,
    restoreFocus,
  ]);

  return containerRef;
}
