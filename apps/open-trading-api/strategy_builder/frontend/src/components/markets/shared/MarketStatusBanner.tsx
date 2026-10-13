"use client";

import { useMarketStatusAlerts } from "@/components/markets/shared/useMarketRealtimeAlerts";
import type { LsMarketStatus } from "@/lib/api/market";

const MARKET_LABEL: Record<string, string> = {
  kospi: "코스피",
  kosdaq: "코스닥",
  unknown: "시장",
};

function marketLabel(market: string): string {
  return MARKET_LABEL[market] ?? market.toUpperCase();
}

// MarketStatusBanner surfaces market-wide 사이드카(sidecar)/서킷브레이커(circuit
// breaker) events from the LS JIF feed, next to the top-right gear. It is self-quiet:
// when no market control is active it renders nothing, so it never clutters the bar.
export function MarketStatusBanner({
  alerts: alertsProp,
}: {
  /**
   * 이미 폴해 둔 경보 목록. 데스크처럼 상위 페이지가 폴 훅을 직접 소유한 경우
   * (규칙 7 — 같은 엔드포인트를 배너가 또 폴하지 않게) 여기로 내려주면 내부
   * 폴이 꺼진다. 무인자 사용처(Navigation)는 종전대로 내부 10초 폴로 동작한다.
   */
  alerts?: LsMarketStatus[];
} = {}) {
  const polledAlerts = useMarketStatusAlerts(undefined, alertsProp === undefined);
  const alerts = alertsProp ?? polledAlerts;
  if (alerts.length === 0) {
    return null;
  }

  const chips: Array<{ key: string; label: string; tone: "circuit" | "sidecar" }> =
    [];
  for (const alert of alerts) {
    const label = marketLabel(alert.market);
    if (alert.circuit === "on") {
      chips.push({
        key: `${alert.market}-circuit`,
        label: `${label} 써킷브레이커`,
        tone: "circuit",
      });
    }
    if (alert.sidecar === "on") {
      chips.push({
        key: `${alert.market}-sidecar`,
        label: `${label} 사이드카`,
        tone: "sidecar",
      });
    }
  }
  if (chips.length === 0) {
    return null;
  }

  return (
    <div
      role="status"
      aria-label="시장 운영 경보"
      className="flex flex-wrap items-center gap-1.5"
    >
      {chips.map((chip) => (
        <span
          key={chip.key}
          className={
            chip.tone === "circuit"
              ? "inline-flex items-center gap-1 rounded-full border border-rose-300 bg-rose-50 px-2.5 py-1 text-[11px] font-bold text-rose-700"
              : "inline-flex items-center gap-1 rounded-full border border-amber-300 bg-amber-50 px-2.5 py-1 text-[11px] font-bold text-amber-700"
          }
        >
          <span
            className={
              chip.tone === "circuit"
                ? "h-1.5 w-1.5 animate-pulse rounded-full bg-rose-500"
                : "h-1.5 w-1.5 animate-pulse rounded-full bg-amber-500"
            }
          />
          {chip.label}
        </span>
      ))}
    </div>
  );
}

export default MarketStatusBanner;
