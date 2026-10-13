"use client";

import { cn } from "@/lib/utils";
import type { LsRealtimeVI } from "@/lib/api/market";

// VIBadge shows a 변동성완화장치(VI) halt pill on a stock when one is active. Renders
// nothing when there is no active VI, so it can be dropped next to any symbol header.
export function VIBadge({
  vi,
  className,
}: {
  vi?: LsRealtimeVI | null;
  className?: string;
}) {
  if (!vi || !vi.active) {
    return null;
  }
  const kind = vi.kind ? `VI ${vi.kind}` : "VI 발동";
  const title = [
    "변동성완화장치 발동",
    vi.trg_price ? `발동가 ${vi.trg_price}` : "",
    vi.time ? `${vi.time}` : "",
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <span
      title={title}
      className={cn(
        "inline-flex items-center gap-1 rounded-full border border-rose-300 bg-rose-50 px-2 py-0.5 text-[11px] font-bold text-rose-700",
        className,
      )}
    >
      <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-rose-500" />
      {kind}
    </span>
  );
}

export default VIBadge;
