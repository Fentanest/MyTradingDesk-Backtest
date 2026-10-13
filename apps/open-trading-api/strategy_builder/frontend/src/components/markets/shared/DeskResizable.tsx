"use client";

/**
 * 드래그로 세로 크기를 조절하는 박스.
 *
 * 박스마다 내용량이 다르고(계산 지표 4그룹, 727거래일 수급표, 0440 전종목)
 * 화면 높이도 사용자마다 다르다. 고정 높이는 누구에게도 안 맞는다. 그래서
 * 아래 손잡이를 끌어 직접 늘리게 하고, 늘린 값은 브라우저에 저장해 다음에도
 * 그대로 열린다.
 *
 * 높이는 컴포넌트 state 가 아니라 **모듈 스토어**에 둔다:
 *   - 저장값을 effect 안에서 `setState` 로 되돌리면 첫 프레임이 기본 높이로
 *     깜빡이고, React 컴파일러 린트(`set-state-in-effect`)도 막는다.
 *   - `useSyncExternalStore` 는 서버 스냅샷을 따로 줘서 hydration 도 안 어긋난다.
 *   - 탭을 오가며 언마운트돼도 높이가 유지된다.
 * N13 호가 opt-in은 저장 선호값과 적용 높이를 분리한다. 초기값만 올리거나
 * overflow:hidden으로 행을 자르는 안, stretch된 부모 scrollHeight를 다시 최소로
 * 넣어 계속 커지는 안은 기각했다. 자연 높이 wrapper만 관찰해 적용값을 올리되,
 * 외부 body는 적용 높이의 남은 공간을 채워 손잡이가 항상 박스 하단을 따른다.
 */

import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";

const STORE_PREFIX = "ds-rsz:";

const cache = new Map<string, number>();
const listeners = new Map<string, Set<() => void>>();

function readStored(key: string, fallback: number, min: number, max: number): number {
  if (cache.has(key)) return cache.get(key) as number;
  let value = fallback;
  try {
    const raw = window.localStorage.getItem(STORE_PREFIX + key);
    const n = raw === null ? NaN : Number(raw);
    if (Number.isFinite(n) && n >= min && n <= max) value = n;
  } catch {
    // localStorage 차단(프라이빗 모드 등) — 기본 높이로 돈다.
  }
  cache.set(key, value);
  return value;
}

function publish(key: string, value: number) {
  cache.set(key, value);
  listeners.get(key)?.forEach((fn) => fn());
}

function subscribeTo(key: string, cb: () => void) {
  let set = listeners.get(key);
  if (!set) {
    set = new Set();
    listeners.set(key, set);
  }
  set.add(cb);
  return () => {
    set.delete(cb);
  };
}

const clamp = (v: number, min: number, max: number) => Math.max(min, Math.min(max, v));

export function appliedResizableHeight(preferred: number, contentMinimum: number): number {
  return Math.max(preferred, contentMinimum);
}

type DeskResizableProps = {
  /** 저장 키. 박스마다 고유해야 서로 높이를 덮어쓰지 않는다. */
  storageKey: string;
  /**
   * 저장 키 네임스페이스(예: `ds:kr:`) — 같은 storageKey 를 시장별로 분리해야
   * 할 때만 넘긴다. 구 사용처는 무인자 그대로(기존 키 유지). 기존 저장값
   * 마이그레이션은 하지 않는다 — 프리픽스가 새로 붙은 키는 기본 높이에서 시작.
   */
  storagePrefix?: string;
  initial?: number;
  min?: number;
  max?: number;
  /**
   * 화면에 표시할 최대 높이. 저장된 사용자 높이는 그대로 유지하며 CSS 표시만
   * 제한한다. 모바일 위성 보드가 데스크톱 저장값을 덮어쓰지 않기 위한 계약이다.
   */
  maxHeight?: number | string;
  /**
   * 모바일 데스크 탭처럼 바깥 단일 스크롤이 높이를 소유하는 곳에서는 리사이즈
   * 박스·내부 스크롤·localStorage 구독을 만들지 않고 내용만 그대로 렌더한다.
   */
  disabled?: boolean;
  /** 내용 자연 높이보다 낮은 저장값은 보존하되 화면에만 자연 높이를 적용한다. */
  contentMinimum?: boolean;
  children: ReactNode;
};

export function DeskResizable(props: DeskResizableProps) {
  if (props.disabled) return <>{props.children}</>;
  return <ActiveDeskResizable {...props} />;
}

function ActiveDeskResizable({
  storageKey,
  storagePrefix,
  initial = 260,
  min = 96,
  max = 1600,
  maxHeight,
  contentMinimum = false,
  children,
}: DeskResizableProps) {
  const key = (storagePrefix ?? "") + storageKey;
  const subscribe = useCallback(
    (cb: () => void) => subscribeTo(key, cb),
    [key],
  );
  const getSnapshot = useCallback(
    () => readStored(key, initial, min, max),
    [key, initial, min, max],
  );
  // 서버에는 localStorage 가 없다 — 기본 높이로 렌더하고 클라이언트가 이어받는다.
  const getServerSnapshot = useCallback(() => initial, [initial]);

  const preferredHeight = useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot);
  const [measuredMinimum, setMeasuredMinimum] = useState(0);
  const contentRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!contentMinimum) return;
    const node = contentRef.current;
    if (!node) return;

    let cancelled = false;
    const measure = () => {
      if (cancelled) return;
      const next = Math.ceil(node.getBoundingClientRect().height + 12);
      setMeasuredMinimum((current) => Math.abs(current - next) > 1 ? next : current);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    window.addEventListener("resize", measure);
    window.visualViewport?.addEventListener("resize", measure);
    void document.fonts?.ready.then(measure);
    measure();
    return () => {
      cancelled = true;
      observer.disconnect();
      window.removeEventListener("resize", measure);
      window.visualViewport?.removeEventListener("resize", measure);
    };
  }, [contentMinimum]);

  const height = appliedResizableHeight(preferredHeight, measuredMinimum);

  // 드래그 시작점. 렌더 중에는 건드리지 않는다(포인터 핸들러 전용).
  const dragRef = useRef<{ startY: number; startH: number; moved: boolean } | null>(null);

  const onPointerDown = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      e.preventDefault();
      e.currentTarget.setPointerCapture(e.pointerId);
      e.currentTarget.classList.add("is-dragging");
      dragRef.current = { startY: e.clientY, startH: height, moved: false };
    },
    [height],
  );

  const onPointerMove = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      const d = dragRef.current;
      if (!d) return;
      d.moved = true;
      publish(key, clamp(d.startH + (e.clientY - d.startY), min, max));
    },
    [key, min, max],
  );

  const endDrag = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      if (!dragRef.current) return;
      const drag = dragRef.current;
      dragRef.current = null;
      e.currentTarget.classList.remove("is-dragging");
      e.currentTarget.releasePointerCapture?.(e.pointerId);
      if (!drag.moved) return;
      try {
        window.localStorage.setItem(STORE_PREFIX + key, String(cache.get(key) ?? initial));
      } catch {
        // 저장 실패해도 이번 세션 높이는 유지된다.
      }
    },
    [key, initial],
  );

  // 잘못 늘렸을 때 되돌릴 길이 있어야 한다.
  const onDoubleClick = useCallback(() => {
    publish(key, initial);
    try {
      window.localStorage.removeItem(STORE_PREFIX + key);
    } catch {
      // 무시 — 화면 높이는 이미 기본값으로 돌아갔다.
    }
  }, [key, initial]);

  return (
    <div
      className={`ds-rsz${contentMinimum ? " ds-rsz--content-minimum" : ""}`}
      style={{ height, maxHeight: contentMinimum ? undefined : maxHeight }}
      data-desk-preferred-height={preferredHeight}
      data-desk-applied-height={height}
    >
      <div className="ds-rsz-body">
        {contentMinimum ? <div ref={contentRef} className="ds-rsz-content">{children}</div> : children}
      </div>
      <div
        className="ds-rsz-handle"
        role="separator"
        aria-orientation="horizontal"
        aria-label="박스 높이 조절 (더블클릭 시 기본값)"
        title="드래그해서 높이 조절 · 더블클릭하면 기본 높이"
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onDoubleClick={onDoubleClick}
      />
    </div>
  );
}
