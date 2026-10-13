"use client";

import { useEffect, useState } from "react";
import {
  getLsMarketStatus,
  getLsRealtimeVI,
  type LsMarketStatus,
  type LsRealtimeVI,
} from "@/lib/api/market";

// 공용 폴링 스캐폴딩: setTimeout 체인으로 load를 반복 호출하고, 실패 시 마지막
// 상태를 유지한 채 조용히 다음 tick을 기다린다(bus unavailable — stay quiet).
// load는 모듈 레벨 함수로 넘겨 effect가 pollMs 변경 시에만 재구독되게 한다.
//
// enabled=false 면 폴을 아예 시작하지 않는다 — LS 경보 버스는 국장 전용이라
// 미장 화면에서는 응답이 항상 비는 8~10초 헛폴이 되기 때문이다(규칙 7 — 불필요
// 호출 금지). 꺼진 동안 값은 initial(모듈 상수) 그대로라 참조 identity 도
// 고정된다. 기존 무인자 호출자는 기본값 true 로 동작이 변하지 않는다.
function usePolledValue<T>(
  load: () => Promise<T>,
  initial: T,
  pollMs: number,
  enabled = true,
): T {
  const [value, setValue] = useState<T>(initial);

  useEffect(() => {
    if (!enabled) {
      return;
    }
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const tick = async () => {
      try {
        const next = await load();
        if (cancelled) {
          return;
        }
        setValue(next);
      } catch {
        // bus unavailable / not configured — keep last state, stay quiet.
      } finally {
        if (!cancelled) {
          timer = setTimeout(tick, pollMs);
        }
      }
    };

    void tick();
    return () => {
      cancelled = true;
      if (timer) {
        clearTimeout(timer);
      }
    };
  }, [load, pollMs, enabled]);

  return value;
}

async function loadActiveMarketStatusAlerts(): Promise<LsMarketStatus[]> {
  const res = await getLsMarketStatus();
  return (res.markets ?? []).filter(
    (m) => m.sidecar === "on" || m.circuit === "on",
  );
}

async function loadActiveVIsByCode(): Promise<Map<string, LsRealtimeVI>> {
  const res = await getLsRealtimeVI();
  const next = new Map<string, LsRealtimeVI>();
  for (const vi of res.active ?? []) {
    if (vi.active) {
      next.set(vi.code, vi);
    }
  }
  return next;
}

const NO_MARKET_STATUS_ALERTS: LsMarketStatus[] = [];
const NO_ACTIVE_VIS = new Map<string, LsRealtimeVI>();

// Polls the LS feed for market-wide 장운영정보 (사이드카/서킷브레이커). Returns the
// markets that currently have an active sidecar or circuit breaker. Self-quiet: an
// empty array means nothing is firing, so the banner stays hidden.
// enabled=false 면 폴을 끈다(국장 전용 버스 — 미장 화면용 스위치).
export function useMarketStatusAlerts(pollMs = 10_000, enabled = true): LsMarketStatus[] {
  return usePolledValue(loadActiveMarketStatusAlerts, NO_MARKET_STATUS_ALERTS, pollMs, enabled);
}

// Polls the LS feed for currently-active VIs and returns them keyed by 6-digit code,
// so any stock view can badge a halt with one lookup.
// enabled=false 면 폴을 끈다(국장 전용 버스 — 미장 화면용 스위치).
export function useActiveVIs(pollMs = 8_000, enabled = true): Map<string, LsRealtimeVI> {
  return usePolledValue(loadActiveVIsByCode, NO_ACTIVE_VIS, pollMs, enabled);
}
