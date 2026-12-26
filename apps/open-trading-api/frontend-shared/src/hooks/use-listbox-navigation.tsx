"use client";

import { useCallback, useEffect, useRef, useState } from "react";

/**
 * Clamp a listbox highlight index into `[-1, count - 1]`.
 * Returns `-1` when `count <= 0` or `index < 0`.
 */
export function clampListboxIndex(index: number, count: number): number {
  if (count <= 0 || index < 0) return -1;
  return index >= count ? count - 1 : index;
}

/**
 * Pure next-index calculator for combobox/listbox keyboard navigation.
 * `direction = 1` moves down (`ArrowDown`), `direction = -1` moves up (`ArrowUp`).
 * Returns `-1` when `count <= 0`.
 */
export function getNextListboxIndex(
  currentIndex: number,
  count: number,
  direction: 1 | -1,
  wrap = true,
): number {
  if (count <= 0) return -1;
  if (currentIndex < 0 || currentIndex >= count) {
    return direction === 1 ? 0 : count - 1;
  }
  const next = currentIndex + direction;
  if (next < 0) return wrap ? count - 1 : 0;
  if (next >= count) return wrap ? 0 : count - 1;
  return next;
}

/** Build a stable DOM id for an option inside a named listbox. */
export function getListboxOptionId(
  listboxId: string | undefined,
  index: number,
): string | undefined {
  if (!listboxId || index < 0) return undefined;
  return `${listboxId}-option-${index}`;
}

export interface ListboxKeyboardEventLike {
  key: string;
  preventDefault: () => void;
  isComposing?: boolean;
  nativeEvent?: { isComposing?: boolean };
}

export interface UseListboxNavigationOptions {
  /** Number of selectable options currently rendered. */
  itemCount: number;
  /** Whether the listbox popup is currently open. */
  open: boolean;
  /** Optional base id used to build `aria-activedescendant` option ids. */
  listboxId?: string;
  /** Wrap around at the top and bottom edges. Defaults to true. */
  wrap?: boolean;
  /** Initial active index (`-1` means no option highlighted). Defaults to `-1`. */
  initialIndex?: number;
  /** Invoked when `Enter` is pressed on a valid active option. */
  onSelect?: (index: number) => void;
  /** Invoked when `Escape` is pressed while the listbox is open. */
  onClose?: () => void;
}

export interface UseListboxNavigationResult {
  /** Current active option index, safely clamped (`-1` when closed or empty). */
  activeIndex: number;
  /** Set the active option index (clamped on read). */
  setActiveIndex: (index: number) => void;
  /** Reset the active option index to `-1`. */
  resetActiveIndex: () => void;
  /** `aria-activedescendant` id for the combobox input, or `undefined`. */
  activeDescendantId: string | undefined;
  /** Build the option DOM `id` for a given option index. */
  getOptionId: (index: number) => string | undefined;
  /**
   * Keyboard handler for combobox inputs (`ArrowDown`, `ArrowUp`, `Enter`, `Escape`).
   * Returns `true` when the key event was handled.
   */
  onKeyDown: (event: ListboxKeyboardEventLike) => boolean;
}

/**
 * Shared combobox/listbox keyboard navigation hook.
 *
 * Keeps `activeIndex` safely derived when `open` or `itemCount` changes without
 * calling `setState` inside an effect, and synchronizes `onSelect`/`onClose`
 * refs inside `useEffect` so callbacks stay fresh without render-phase ref writes.
 */
export function useListboxNavigation(
  options: UseListboxNavigationOptions,
): UseListboxNavigationResult {
  const {
    itemCount,
    open,
    listboxId,
    wrap = true,
    initialIndex = -1,
    onSelect,
    onClose,
  } = options;

  const [rawActiveIndex, setRawActiveIndex] = useState<number>(initialIndex);
  const activeIndex = open ? clampListboxIndex(rawActiveIndex, itemCount) : -1;

  const onSelectRef = useRef(onSelect);
  const onCloseRef = useRef(onClose);

  useEffect(() => {
    onSelectRef.current = onSelect;
    onCloseRef.current = onClose;
  });

  const setActiveIndex = useCallback((index: number) => {
    setRawActiveIndex(index);
  }, []);

  const resetActiveIndex = useCallback(() => {
    setRawActiveIndex(-1);
  }, []);

  const getOptionId = useCallback(
    (index: number) => getListboxOptionId(listboxId, index),
    [listboxId],
  );

  const onKeyDown = useCallback(
    (event: ListboxKeyboardEventLike): boolean => {
      if (!open) return false;
      const composing = Boolean(event.isComposing || event.nativeEvent?.isComposing);
      if (event.key === "ArrowDown") {
        if (itemCount <= 0) return false;
        event.preventDefault();
        setRawActiveIndex(getNextListboxIndex(activeIndex, itemCount, 1, wrap));
        return true;
      }
      if (event.key === "ArrowUp") {
        if (itemCount <= 0) return false;
        event.preventDefault();
        setRawActiveIndex(getNextListboxIndex(activeIndex, itemCount, -1, wrap));
        return true;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setRawActiveIndex(-1);
        onCloseRef.current?.();
        return true;
      }
      if (event.key === "Enter") {
        if (composing || activeIndex < 0 || activeIndex >= itemCount) return false;
        event.preventDefault();
        onSelectRef.current?.(activeIndex);
        return true;
      }
      return false;
    },
    [activeIndex, itemCount, open, wrap],
  );

  return {
    activeIndex,
    setActiveIndex,
    resetActiveIndex,
    activeDescendantId: getListboxOptionId(listboxId, activeIndex),
    getOptionId,
    onKeyDown,
  };
}
