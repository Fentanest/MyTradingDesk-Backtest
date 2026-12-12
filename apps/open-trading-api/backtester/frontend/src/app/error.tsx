"use client";

import Link from "next/link";

export default function Error({ reset }: { error: Error & { digest?: string }; reset: () => void }) {
  return (
    <main className="ds-stack" style={{ padding: 24 }} role="alert">
      <h1 className="ds-prose-title">화면을 표시하지 못했습니다</h1>
      <p>일시적인 오류가 발생했습니다. 다시 시도하거나 백테스트 화면으로 이동해 주세요.</p>
      <div className="ds-row">
        <button type="button" className="ds-btn ds-btn--secondary" onClick={() => reset()}>다시 시도</button>
        <Link className="ds-btn ds-btn--utility" href="/backtest">백테스트로 이동</Link>
      </div>
    </main>
  );
}
