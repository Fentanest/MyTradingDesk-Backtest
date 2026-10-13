"use client";

import { useCallback, useEffect, useRef, useState } from "react";

/** Next App Router의 기존 history state를 보존한 채 덧붙이는 앱 전용 표식. */
export const SHEET_HISTORY_STATE_KEY = "__mytradingdeskSheet";

type NavigateAfterClose = () => void;

function navigateAfterPopRestore(navigate: NavigateAfterClose): void {
  // popstate 리스너가 모두 끝난 다음 두 번의 paint 경계를 넘겨 Next App Router가
  // 이전 트리를 복원·커밋할 시간을 준다. 바로 push하면 목적지 RSC가 200이어도
  // 늦게 끝난 pop 복원이 URL과 트리를 다시 덮는 경쟁이 실제 브라우저에서 발생한다.
  window.setTimeout(() => {
    window.requestAnimationFrame(() => {
      window.requestAnimationFrame(navigate);
    });
  }, 0);
}

function sheetMarker(state: unknown): string | null {
  if (!state || typeof state !== "object") return null;
  const marker = (state as Record<string, unknown>)[SHEET_HISTORY_STATE_KEY];
  return typeof marker === "string" ? marker : null;
}

function stateWithSheetMarker(state: unknown, sheetId: string): Record<string, unknown> {
  return {
    ...(state && typeof state === "object" ? state : {}),
    [SHEET_HISTORY_STATE_KEY]: sheetId,
  };
}

function stateWithoutSheetMarker(state: unknown): Record<string, unknown> {
  const next = state && typeof state === "object" ? { ...state } : {};
  delete (next as Record<string, unknown>)[SHEET_HISTORY_STATE_KEY];
  return next as Record<string, unknown>;
}

/**
 * 바텀시트·모바일 상세 화면을 브라우저 히스토리 한 칸과 결합한다.
 *
 * - 열기: 현재 URL 그대로 state 항목만 push한다(Next 내부 state 보존).
 * - 뒤로가기/닫기: popstate가 현재 표식을 벗어날 때 표현만 닫는다.
 * - 열린 채 링크 이동: 먼저 sheet 항목을 back으로 소비한 뒤 navigate를 실행해,
 *   목적지에서 한 번 뒤로 갔을 때 닫힌 원래 화면으로 곧장 돌아오게 한다.
 * - forward로 sheet 표식에 다시 들어오면 같은 표현을 복원한다.
 */
export function useSheetHistory(sheetId: string): {
  open: boolean;
  openSheet: () => void;
  closeSheet: () => void;
  closeSheetForNavigation: (navigate: NavigateAfterClose) => void;
  replaceSheetForNavigation: (navigate: NavigateAfterClose) => void;
} {
  const [open, setOpen] = useState(false);
  const openRef = useRef(false);
  const pendingNavigationRef = useRef<NavigateAfterClose | null>(null);

  const applyOpen = useCallback((next: boolean) => {
    openRef.current = next;
    setOpen(next);
  }, []);

  useEffect(() => {
    const onPopState = (event: PopStateEvent) => {
      if (sheetMarker(event.state) === sheetId) {
        if (!openRef.current) applyOpen(true);
        return;
      }
      if (!openRef.current) return;
      applyOpen(false);
      const navigate = pendingNavigationRef.current;
      pendingNavigationRef.current = null;
      // Next 16의 pop 복원이 목적지 push를 덮지 않도록 복원 paint 뒤에 이동한다.
      if (navigate) navigateAfterPopRestore(navigate);
    };

    window.addEventListener("popstate", onPopState);
    return () => {
      window.removeEventListener("popstate", onPopState);
      pendingNavigationRef.current = null;
    };
  }, [applyOpen, sheetId]);

  const openSheet = useCallback(() => {
    if (openRef.current) return;
    pendingNavigationRef.current = null;
    window.history.pushState(
      stateWithSheetMarker(window.history.state, sheetId),
      "",
      window.location.href,
    );
    applyOpen(true);
  }, [applyOpen, sheetId]);

  const closeSheet = useCallback(() => {
    if (!openRef.current) return;
    pendingNavigationRef.current = null;
    if (sheetMarker(window.history.state) === sheetId) {
      window.history.back();
      return;
    }
    applyOpen(false);
  }, [applyOpen, sheetId]);

  const closeSheetForNavigation = useCallback(
    (navigate: NavigateAfterClose) => {
      if (!openRef.current) {
        navigate();
        return;
      }
      if (sheetMarker(window.history.state) === sheetId) {
        pendingNavigationRef.current = navigate;
        window.history.back();
        return;
      }
      applyOpen(false);
      navigateAfterPopRestore(navigate);
    },
    [applyOpen, sheetId],
  );

  const replaceSheetForNavigation = useCallback(
    (navigate: NavigateAfterClose) => {
      pendingNavigationRef.current = null;
      if (!openRef.current) {
        navigate();
        return;
      }
      applyOpen(false);
      if (sheetMarker(window.history.state) === sheetId) {
        // 최상위 상세 화면에서 다른 페이지로 갈 때는 같은 URL의 시트 항목을
        // 목적지로 replace한다. back→router.push 경쟁 없이 뒤로가기는 원래 홈으로 간다.
        window.history.replaceState(
          stateWithoutSheetMarker(window.history.state),
          "",
          window.location.href,
        );
      }
      navigate();
    },
    [applyOpen, sheetId],
  );

  return {
    open,
    openSheet,
    closeSheet,
    closeSheetForNavigation,
    replaceSheetForNavigation,
  };
}
