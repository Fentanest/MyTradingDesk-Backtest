"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { getOldUnhandledCount } from "@/lib/api/provider-bad-rows";

export type DataStatusTab = "overview" | "bad-rows" | "reimport";

const TABS: Array<{ key: DataStatusTab; href: string; label: string }> = [
  { key: "overview", href: "/markets/candle-store", label: "한눈에" },
  { key: "bad-rows", href: "/provider-bad-rows", label: "오류·빈 봉" },
  { key: "reimport", href: "/markets/candle-reimport", label: "다시 받기 기록" },
];

export function DataStatusTabs({ active, badRowsCount }: { active: DataStatusTab; badRowsCount?: number | null }) {
  const [fetchedCount, setFetchedCount] = useState<number | null>(null);
  useEffect(() => {
    if (badRowsCount !== undefined) return;
    const controller = new AbortController();
    void getOldUnhandledCount(controller.signal).then(count => {
      if (!controller.signal.aborted && count !== undefined) setFetchedCount(count);
    });
    return () => controller.abort();
  }, [badRowsCount]);

  const effectiveCount = badRowsCount !== undefined ? badRowsCount : fetchedCount;

  return (
    <nav className="mr-underline-tabs" role="tablist" aria-label="데이터 상태 보기">
      {TABS.map(tab => {
        const isActive = tab.key === active;
        const label = tab.key === "bad-rows" && effectiveCount !== undefined && effectiveCount !== null
          ? `${tab.label} ${effectiveCount.toLocaleString("ko-KR")}`
          : tab.label;
        return (
          <Link
            key={tab.key}
            href={tab.href}
            role="tab"
            aria-selected={isActive}
            aria-current={isActive ? "page" : undefined}
            className={`mr-underline-tab${isActive ? " is-active" : ""}`}
          >
            {label}
          </Link>
        );
      })}
    </nav>
  );
}
