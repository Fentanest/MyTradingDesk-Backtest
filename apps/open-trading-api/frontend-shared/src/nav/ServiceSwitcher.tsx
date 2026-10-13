"use client";

/**
 * 좌측 상단 서비스 전환 메뉴.
 *
 * 단일 포트 게이트웨이 아래에서 여섯 화면이 경로로만 갈리므로, 각 화면에서
 * 다른 화면으로 바로 건너갈 수단이 필요하다. 포트를 외워 주소창에 치던 걸
 * 대체한다.
 *
 * 다른 서비스는 **다른 Next basePath** 라 `next/link` 로는 못 간다(클라이언트
 * 라우팅이 자기 basePath 안에서만 돈다). 그래서 평범한 `<a>` 로 전체 로드한다.
 *
 * 스타일은 `.ds-*` 프리미티브다 — 여섯 화면이 같은 토큰을 쓴다.
 */

import { useEffect, useRef, useState } from "react";
import { SERVICES, type ServiceId } from "./services";

export function ServiceSwitcher({
  current,
  /** 게이트웨이를 안 거치는 개발 실행에서는 숨긴다(경로가 존재하지 않는다). */
  enabled = true,
}: {
  current: ServiceId;
  enabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const boxRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (boxRef.current && !boxRef.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  if (!enabled) return null;

  const active = SERVICES.find((s) => s.id === current);

  return (
    <div className="ds-svc" ref={boxRef}>
      <button
        type="button"
        className="ds-svc-trigger"
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label="서비스 전환"
      >
        <svg className="ds-icon ds-icon--md" viewBox="0 0 24 24" fill="none" stroke="currentColor"
             strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <rect x="3" y="3" width="7" height="7" rx="1" />
          <rect x="14" y="3" width="7" height="7" rx="1" />
          <rect x="3" y="14" width="7" height="7" rx="1" />
          <rect x="14" y="14" width="7" height="7" rx="1" />
        </svg>
        <span className="ds-svc-current">{active?.label ?? "서비스"}</span>
        <svg className="ds-icon ds-icon--sm" viewBox="0 0 24 24" fill="none" stroke="currentColor"
             strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="m6 9 6 6 6-6" />
        </svg>
      </button>

      {open && (
        <div className="ds-svc-menu" role="menu">
          {/* `<Link>` 를 쓰면 Next 가 basePath 를 붙여 `/builder/` 로 간다.
              입구 페이지는 게이트웨이가 서빙하는 Next 바깥 문서다. */}
          {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
          <a className="ds-svc-item" href="/" role="menuitem">
            <span className="ds-svc-item-label">통합 입구</span>
            <span className="ds-svc-item-desc">서비스 전체 목록</span>
          </a>
          <hr className="ds-divider" style={{ margin: "4px 0" }} />
          {SERVICES.map((s) => (
            <a
              key={s.id}
              className={`ds-svc-item ${s.id === current ? "is-active" : ""}`}
              href={s.path}
              role="menuitem"
              aria-current={s.id === current ? "page" : undefined}
            >
              <span className="ds-svc-item-label">
                {s.label}
                {s.danger && <span className="ds-badge ds-badge--down">실주문</span>}
              </span>
              <span className="ds-svc-item-desc">{s.description}</span>
            </a>
          ))}
        </div>
      )}
    </div>
  );
}
