"use client";

/**
 * 라우트 전면 에러 경계 — 종전에는 error.tsx 가 0건이라 렌더 예외 1건에
 * 화면이 백지가 됐다. 패널 단위 격리는 `DeskPanelBoundary`, 루트 레이아웃
 * 자체의 예외는 `global-error.tsx` 가 받는다.
 */

import { useEffect } from "react";
import Link from "next/link";
import { useDsTheme } from "@/components/board/use-ds-theme";

export default function RouteError({
  error, reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  const [theme] = useDsTheme();

  // 서버 컴포넌트 예외는 message 가 digest 로 가려진다 — 콘솔에 원본을 남긴다.
  useEffect(() => {
    console.error("[app/error] 화면 렌더 오류", error);
  }, [error]);

  return (
    <div
      data-theme={theme}
      className="ds-root"
      style={{ minHeight: "100vh", display: "grid", placeItems: "center", padding: "var(--ds-space-xl)" }}
    >
      <div className="ds-card ds-stack" style={{ maxWidth: 560, alignItems: "flex-start" }}>
        <span className="ds-prose-h3">화면을 그리는 중 오류가 발생했습니다</span>
        <span className="ds-data-md" style={{ color: "var(--ds-ink-muted)" }}>
          {error.message || "원인 미상의 렌더 예외입니다."}
          {error.digest ? ` (digest: ${error.digest})` : ""}
        </span>
        <div className="ds-row">
          <button className="ds-btn ds-btn--primary" onClick={() => reset()}>다시 시도</button>
          <Link href="/" className="ds-btn ds-btn--utility">홈으로</Link>
        </div>
      </div>
    </div>
  );
}
