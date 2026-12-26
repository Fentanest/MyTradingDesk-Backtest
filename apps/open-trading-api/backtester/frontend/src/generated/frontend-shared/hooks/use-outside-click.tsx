"use client";

import { useEffect, useRef, type RefObject } from "react";

export type OutsideClickRef = RefObject<HTMLElement | null>;
export type OutsideClickRefs = OutsideClickRef | readonly OutsideClickRef[];

export interface OutsideClickContainer {
  contains(node: Node): boolean;
}

/** Pure target test exported for unit tests. */
export function isOutsideClickTarget(
  target: EventTarget | null,
  containers: ReadonlyArray<OutsideClickContainer | null | undefined>,
): boolean {
  if (!target) return true;
  return !containers.some((container) => {
    if (!container) return false;
    try {
      return container.contains(target as Node);
    } catch {
      return false;
    }
  });
}

function normalizeRefs(refs: OutsideClickRefs): readonly OutsideClickRef[] {
  return Array.isArray(refs) ? refs : [refs as OutsideClickRef];
}

/**
 * Call `onOutside` on `mousedown` outside every provided container ref.
 * The latest callback and refs are used without re-registering listeners.
 */
export function useOutsideClick(
  refs: OutsideClickRefs,
  onOutside: () => void,
  enabled = true,
): void {
  const onOutsideRef = useRef(onOutside);
  const refsRef = useRef<readonly OutsideClickRef[]>(normalizeRefs(refs));

  useEffect(() => {
    onOutsideRef.current = onOutside;
    refsRef.current = normalizeRefs(refs);
  });

  useEffect(() => {
    if (!enabled || typeof document === "undefined") return;
    const handleMouseDown = (event: MouseEvent) => {
      const containers = refsRef.current.map((ref) => ref.current);
      if (isOutsideClickTarget(event.target, containers)) onOutsideRef.current();
    };
    document.addEventListener("mousedown", handleMouseDown);
    return () => document.removeEventListener("mousedown", handleMouseDown);
  }, [enabled]);
}
