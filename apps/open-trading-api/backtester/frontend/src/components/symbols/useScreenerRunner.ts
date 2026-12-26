"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import {
  runScreener,
  type ScreenerRequest,
  type ScreenerResult,
  type UniverseMarket,
} from "@/lib/api/universes";

/**
 * Shared abortable screener execution state for both ScreenerDrawer and UniverseScreenerPanel.
 * Aborts any in-flight request and clears stale results/messages whenever `market` changes or on unmount.
 */
export function useScreenerRunner(market: UniverseMarket, fallbackError: string) {
  const [result, setResult] = useState<ScreenerResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const abortRef = useRef<AbortController | null>(null);
  const prevMarketRef = useRef(market);

  useEffect(() => {
    if (prevMarketRef.current === market) return;
    prevMarketRef.current = market;
    abortRef.current?.abort();
    abortRef.current = null;
    setResult(null);
    setMessage("");
    setBusy(false);
  }, [market]);

  useEffect(() => () => {
    abortRef.current?.abort();
    abortRef.current = null;
  }, []);

  const execute = useCallback(async (request: ScreenerRequest): Promise<ScreenerResult | null> => {
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;
    setBusy(true);
    setMessage("");
    try {
      const next = await runScreener(request, controller.signal);
      if (controller.signal.aborted) return null;
      setResult(next);
      return next;
    } catch (error) {
      if (controller.signal.aborted || (error instanceof DOMException && error.name === "AbortError")) {
        return null;
      }
      setMessage(error instanceof Error ? error.message : fallbackError);
      return null;
    } finally {
      if (abortRef.current === controller) {
        abortRef.current = null;
        setBusy(false);
      }
    }
  }, [fallbackError]);

  return { result, setResult, busy, setBusy, message, setMessage, execute };
}
