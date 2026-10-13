"use client";

/**
 * 루트 레이아웃까지 무너졌을 때의 최후 경계 — 이 파일이 layout.tsx 를 통째로
 * 대체하므로 <html>/<body> 와 CSS 로드를 스스로 책임진다. 라우터 문맥이 남아
 * 있다는 보장이 없어 홈 링크는 <Link> 대신 <a>, 테마도 저장값을 읽지 않고
 * 기본(light)으로 둔다 — 최후 경계 자신이 다시 던지면 받아줄 곳이 없다.
 */

import "./globals.css";
import "@/generated/frontend-shared/design/tokens.css";
import "@/generated/frontend-shared/design/primitives.css";

export default function GlobalError({
  error, reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  return (
    <html lang="ko">
      <body>
        <div
          className="ds-root"
          style={{ minHeight: "100vh", display: "grid", placeItems: "center", padding: "var(--ds-space-xl)" }}
        >
          <div className="ds-card ds-stack" style={{ maxWidth: 560, alignItems: "flex-start" }}>
            <span className="ds-prose-h3">앱 전체를 그리는 중 오류가 발생했습니다</span>
            <span className="ds-data-md" style={{ color: "var(--ds-ink-muted)" }}>
              {error.message || "원인 미상의 렌더 예외입니다."}
              {error.digest ? ` (digest: ${error.digest})` : ""}
            </span>
            <div className="ds-row">
              <button className="ds-btn ds-btn--primary" onClick={() => reset()}>다시 시도</button>
              {/* 의도된 <a> — 클라이언트 상태가 통째로 의심스러운 상태라
                  SPA 내비게이션이 아니라 전체 리로드로 홈에 간다. */}
              {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
              <a href="/" className="ds-btn ds-btn--utility">홈으로</a>
            </div>
          </div>
        </div>
      </body>
    </html>
  );
}
