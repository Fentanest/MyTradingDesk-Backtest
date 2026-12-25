"use client";

import { useState } from "react";
import type { ScreenerMode, ScreenerRequest, UniverseMarket } from "@/lib/api/universes";

export interface ScreenerProps {
  market: UniverseMarket;
  stocks: string[];
  /** Replaces the backtest stock list (shared by the KR and US pages). */
  onApply: (codes: string[]) => void;
}

export type ScreenerRankBy = NonNullable<ScreenerRequest["rank_by"]> | "";

export interface ScreenerFormValues {
  mode: ScreenerMode;
  asOf: string;
  preset: boolean;
  minPrice: string;
  maxPrice: string;
  advDays: string;
  minAdv: string;
  returnDays: string;
  minReturn: string;
  maxVol: string;
  rankBy: ScreenerRankBy;
  limit: string;
  industry: string;
}

export interface ScreenerRequestInput extends ScreenerFormValues {
  market: UniverseMarket;
}

export function parseScreenerNumber(raw: string): number | undefined {
  return raw.trim() === "" || Number.isNaN(Number(raw)) ? undefined : Number(raw);
}

export function buildScreenerRequest(input: ScreenerRequestInput): ScreenerRequest {
  const num = parseScreenerNumber;
  const request: ScreenerRequest = {
    mode: input.mode,
    market: input.market,
    preset: input.preset ? "collection-targets" : undefined,
    as_of: input.mode === "pit" ? input.asOf : undefined,
    min_price: num(input.minPrice),
    max_price: num(input.maxPrice),
    adv_days: num(input.minAdv) !== undefined || input.rankBy === "adv" ? num(input.advDays) : undefined,
    min_adv: num(input.minAdv),
    return_days: num(input.minReturn) !== undefined || input.rankBy === "return_pct" ? num(input.returnDays) : undefined,
    min_return_pct: num(input.minReturn),
    volatility_days: num(input.maxVol) !== undefined || input.rankBy === "volatility_pct" ? 20 : undefined,
    max_volatility_pct: num(input.maxVol),
    rank_by: input.rankBy || undefined,
    rank_order: "desc",
    limit: num(input.limit),
    industry_code: input.mode === "current_snapshot" && input.industry.trim() ? input.industry.trim() : undefined,
  };
  return Object.fromEntries(Object.entries(request).filter(([, value]) => value !== undefined)) as unknown as ScreenerRequest;
}

export function useScreenerForm(market: UniverseMarket) {
  const [mode, setMode] = useState<ScreenerMode>("pit");
  const [asOf, setAsOf] = useState("");
  const [preset, setPreset] = useState(true);
  const [minPrice, setMinPrice] = useState("");
  const [maxPrice, setMaxPrice] = useState("");
  const [advDays, setAdvDays] = useState("20");
  const [minAdv, setMinAdv] = useState("");
  const [returnDays, setReturnDays] = useState("20");
  const [minReturn, setMinReturn] = useState("");
  const [maxVol, setMaxVol] = useState("");
  const [rankBy, setRankBy] = useState<ScreenerRankBy>("");
  const [limit, setLimit] = useState("50");
  const [industry, setIndustry] = useState("");

  return {
    mode, setMode,
    asOf, setAsOf,
    preset, setPreset,
    minPrice, setMinPrice,
    maxPrice, setMaxPrice,
    advDays, setAdvDays,
    minAdv, setMinAdv,
    returnDays, setReturnDays,
    minReturn, setMinReturn,
    maxVol, setMaxVol,
    rankBy, setRankBy,
    limit, setLimit,
    industry, setIndustry,
    buildRequest: () => buildScreenerRequest({
      mode, asOf, preset, minPrice, maxPrice, advDays, minAdv, returnDays, minReturn, maxVol,
      rankBy, limit, industry, market,
    }),
  };
}

export type ScreenerForm = ReturnType<typeof useScreenerForm>;
