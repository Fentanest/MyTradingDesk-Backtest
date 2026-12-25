"use client";

import Link from "next/link";
import type { ReactNode } from "react";

/** Shared Next.js error/global-error fallback body. */
export function ErrorFallback({
  title,
  message,
  reset,
  children,
}: {
  title: string;
  message: ReactNode;
  reset: () => void;
  children?: ReactNode;
}) {
  return (
    <main className="ds-stack" style={{ padding: 24 }} role="alert">
      <h1 className="ds-prose-title">{title}</h1>
      <p>{message}</p>
      <div className="ds-row">
        <button type="button" className="ds-btn ds-btn--secondary" onClick={() => reset()}>다시 시도</button>
        {children}
      </div>
    </main>
  );
}

export function BacktestHomeLink() {
  return <Link className="ds-btn ds-btn--utility" href="/backtest">백테스트로 이동</Link>;
}
