"use client";

import { useEffect } from "react";
import { useRouter } from "next/navigation";

export default function StrategiesPage() {
  const router = useRouter();
  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    params.set("tab", "design");
    router.replace(`/backtest?${params.toString()}`);
  }, [router]);
  return (
    <div style={{ padding: 24, fontSize: 13, color: "var(--ds-ink-muted)" }}>
      통합 백테스트 · 전략 워크벤치로 이동 중…
    </div>
  );
}
