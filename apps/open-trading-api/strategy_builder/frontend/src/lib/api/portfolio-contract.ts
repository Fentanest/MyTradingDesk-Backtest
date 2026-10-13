/** N13 U8 page v3 and projection v2 transport boundary.
 * Persisted schemas are independent. An old response retains its old fields but
 * cannot manufacture newly required monetary evidence. A malformed new response
 * is rejected, not treated as an old server. No cash/account raw DTO is widened.
 */
import type { PortfolioProjection } from "./pricing";
export type DecimalMetric = { amount: string | null; status: "available" | "partial" | "unavailable"; as_of: string | null; basis: string };
export type PercentMetric = { value_pct: string | null; status: DecimalMetric["status"]; as_of: string | null; basis: string };
export type NativeHolding = { display_purchase_amount: DecimalMetric; purchase_amount: DecimalMetric; evaluation_amount: DecimalMetric; gross_profit_loss: DecimalMetric; gross_return_pct: PercentMetric };
export type NativeTotal = NativeHolding & { projected_liquidation_cost: DecimalMetric; currency: "KRW" | "USD"; display_purchase_amount: DecimalMetric; cash_amount: DecimalMetric; projected_after_cost_return_pct: PercentMetric };
export type PerformanceState = { status: string; reason: string; logical_date: string; expected_accounts: number; complete_accounts: number; unrecorded_accounts: number; recorded_points: number };
export type PortfolioPeriodReturns = {
  one_day: number | null;
  one_month: number | null;
  ytd: number | null;
  all: number | null;
};

export type PortfolioPageHolding = {
 native?: NativeHolding;
 broker_purchase_amount?: string | null;
 quantity_decimal?: string | null;
 average_price_decimal?: string | null;
  broker: string;
  broker_label: string;
  account_ref: string;
  market: "kr" | "us" | string;
  symbol: string;
  name: string;
  exchange: string;
  currency: string;
  quantity: number | null;
  average_price: number | null;
  current_price: number | null;
  evaluation_amount: number | null;
  profit_loss: number | null;
  unrealized_price_return_pct: number | null;
  return_unavailable: string;
};

export type PortfolioPageValuation = {
 native_currency_totals?: NativeTotal[];
  broker: string;
  broker_label: string;
  account_ref: string;
  nav_krw: number | null;
  status: string;
  holding_count: number;
  return_adjustment: string;
};

export type PortfolioTWRPoint = {
  date: string;
  daily_return_pct: number | null;
  cumulative_return_pct: number | null;
  status: string;
  adjusted: boolean;
  reason: string;
};

export type PortfolioTWR = {
  broker: string;
  account_ref: string;
  points: PortfolioTWRPoint[];
};

export type PortfolioPageData = {
 holding_generation?: string;
 valuation_generation?: string;
 native_currency_totals?: NativeTotal[];
 performance_state?: PerformanceState;
  schema_version: number;
  as_of: string;
  next_refresh_at: string;
  stale: boolean;
  holdings: PortfolioPageHolding[];
  valuations: PortfolioPageValuation[];
  twr: PortfolioTWR[];
  period_returns_pct: PortfolioPeriodReturns;
  broker_errors: Array<{ broker: string; error_class: string }>;
};

const decimal = /^-?\d+(?:\.\d+)?$/;
function fail(): never { throw new Error("포트폴리오 응답 형식이 올바르지 않습니다."); }
function record(v: unknown): Record<string, unknown> { if (!v || typeof v !== "object" || Array.isArray(v)) return fail(); return v as Record<string, unknown>; }
function keys(v: Record<string, unknown>, required: readonly string[], optional: readonly string[] = []) { if (required.some(k => !(k in v)) || Object.keys(v).some(k => !required.includes(k) && !optional.includes(k))) fail(); }
function text(v: unknown) { if (typeof v !== "string") fail(); }
function number(v: unknown, nullable = false) { if (nullable && v === null) return; if (typeof v !== "number" || !Number.isFinite(v)) fail(); }
function strings(v: Record<string, unknown>, names: string[]) { names.forEach(k => text(v[k])); }
function dec(v: unknown, nullable = true) { if (nullable && v === null) return; if (typeof v !== "string" || !decimal.test(v)) fail(); }
function array(v: unknown): unknown[] { if (!Array.isArray(v)) return fail(); return v; }
function metric(value: unknown, percentage = false) { const v = record(value), key = percentage ? "value_pct" : "amount"; keys(v, [key, "status", "as_of", "basis"]); dec(v[key]); if (!["available", "partial", "unavailable"].includes(String(v.status))) fail(); if ((v.status === "available") !== (v[key] !== null)) fail(); text(v.basis); if (v.as_of !== null && (typeof v.as_of !== "string" || !/(Z|\+00:00)$/.test(v.as_of) || !Number.isFinite(Date.parse(v.as_of)))) fail(); }
function native(value: unknown, total = false) { const v = record(value); keys(v, ["purchase_amount", "display_purchase_amount", "evaluation_amount", "gross_profit_loss", "gross_return_pct", ...(total ? ["currency", "cash_amount", "projected_after_cost_return_pct", "projected_liquidation_cost"] : [])]); ["purchase_amount", "display_purchase_amount", "evaluation_amount", "gross_profit_loss"].forEach(k => metric(v[k])); metric(v.gross_return_pct, true); if (total) { if (v.currency !== "KRW" && v.currency !== "USD") fail(); metric(v.display_purchase_amount); metric(v.cash_amount);metric(v.projected_liquidation_cost); metric(v.projected_after_cost_return_pct, true); } }
function totals(value: unknown) { const rows = array(value); if (rows.length !== 2 || record(rows[0]).currency !== "KRW" || record(rows[1]).currency !== "USD") fail(); rows.forEach(v => native(v, true)); }
export function unavailableAmount(basis = "legacy_response_unverified"): DecimalMetric { return { amount: null, status: "unavailable", as_of: null, basis }; }
export function unavailablePercent(basis = "legacy_response_unverified"): PercentMetric { return { value_pct: null, status: "unavailable", as_of: null, basis }; }
export function unavailableNative(): NativeHolding { return { display_purchase_amount:unavailableAmount(),purchase_amount: unavailableAmount(), evaluation_amount: unavailableAmount(), gross_profit_loss: unavailableAmount(), gross_return_pct: unavailablePercent() }; }
export function unavailableTotals(): NativeTotal[] { return (["KRW", "USD"] as const).map(currency => ({ currency, projected_liquidation_cost:unavailableAmount(),...unavailableNative(), display_purchase_amount: unavailableAmount(), cash_amount: unavailableAmount(), projected_after_cost_return_pct: unavailablePercent() })); }
export function decodePortfolioPage(value: unknown): PortfolioPageData {
 const v = record(value), current = v.schema_version === 3; if (!current && v.schema_version !== 2) fail();
 keys(v, ["schema_version", "as_of", "next_refresh_at", "stale", "holdings", "valuations", "twr", "period_returns_pct", "broker_errors", ...(current ? ["holding_generation", "valuation_generation", "native_currency_totals", "performance_state"] : [])]);
 strings(v, ["as_of", "next_refresh_at"]); if (typeof v.stale !== "boolean") fail();
 for (const value of array(v.holdings)) { const h = record(value); keys(h, ["broker", "broker_label", "account_ref", "market", "symbol", "name", "exchange", "currency", "quantity", "average_price", "current_price", "evaluation_amount", "profit_loss", "unrealized_price_return_pct", "return_unavailable", ...(current ? ["native", "broker_purchase_amount", "quantity_decimal", "average_price_decimal"] : [])]); strings(h, ["broker", "broker_label", "account_ref", "market", "symbol", "name", "exchange", "currency", "return_unavailable"]); ["quantity", "current_price", "evaluation_amount", "profit_loss"].forEach(k => number(h[k],current)); number(h.average_price, true); number(h.unrealized_price_return_pct, true); if (current) { native(h.native); dec(h.broker_purchase_amount); dec(h.quantity_decimal); dec(h.average_price_decimal); } }
 for (const value of array(v.valuations)) { const a = record(value); keys(a, ["broker", "broker_label", "account_ref", "nav_krw", "status", "holding_count", "return_adjustment", ...(current ? ["native_currency_totals"] : [])]); if(current)totals(a.native_currency_totals); strings(a, ["broker", "broker_label", "account_ref", "status", "return_adjustment"]); number(a.nav_krw, true); number(a.holding_count); }
 for (const value of array(v.twr)) { const a = record(value); keys(a, ["broker", "account_ref", "points"]); strings(a, ["broker", "account_ref"]); for (const value of array(a.points)) { const p = record(value); keys(p, ["date", "daily_return_pct", "cumulative_return_pct", "status", "adjusted", "reason"]); strings(p, ["date", "status", "reason"]); number(p.daily_return_pct, true); number(p.cumulative_return_pct, true); if (typeof p.adjusted !== "boolean") fail(); } }
 const periods = record(v.period_returns_pct); keys(periods, ["one_day", "one_month", "ytd", "all"]); Object.values(periods).forEach(x => number(x, true));
 for (const value of array(v.broker_errors)) { const e = record(value); keys(e, ["broker", "error_class"]); strings(e, ["broker", "error_class"]); }
 if (current) { text(v.holding_generation);text(v.valuation_generation); totals(v.native_currency_totals); const p = record(v.performance_state); keys(p, ["status", "reason", "logical_date", "expected_accounts", "complete_accounts", "unrecorded_accounts", "recorded_points"]); strings(p, ["status", "reason", "logical_date"]); ["expected_accounts", "complete_accounts", "unrecorded_accounts", "recorded_points"].forEach(k => { number(p[k]); if (!Number.isInteger(p[k]) || Number(p[k]) < 0) fail(); }); }
 else { v.holding_generation = ""; v.valuation_generation=""; v.valuations=array(v.valuations).map(value=>({...record(value),native_currency_totals:unavailableTotals()})); v.native_currency_totals = unavailableTotals(); v.performance_state = { status: "unavailable", reason: "legacy_coverage_unverified", logical_date: "", expected_accounts: 0, complete_accounts: 0, unrecorded_accounts: 0, recorded_points: 0 }; v.holdings = array(v.holdings).map(value => ({ ...record(value), native: unavailableNative(), quantity_decimal: null, average_price_decimal: null, broker_purchase_amount: null })); }
 return v as unknown as PortfolioPageData;
}
export function decodePortfolioProjection(value: unknown): PortfolioProjection {
 const v = record(value), current = v.schema_version === 2;
 if (!current && v.schema_version !== undefined) fail();
 keys(v, ["calculated_at", "projection_as_of", "pricing_revision", "projections", ...(current ? ["schema_version", "holding_generation", "valuation_generation", "native_currency_totals", "account_valuations", "venue_axis", "valuation_basis", "next_revaluation_at", "recalc_identity"] : [])], current ? ["next_revaluation_state", "next_revaluation_reason"] : []); strings(v, ["calculated_at", "pricing_revision"]); if (v.projection_as_of !== null) text(v.projection_as_of);
 for (const value of array(v.projections)) { const r = record(value); keys(r, ["market", "symbol", "projection_price", "currency", "projected_after_cost_return_pct", "status", "conservative_venue_assumption", "components", ...(current ? ["account_ref", "broker", "native", "liquidation_cost", "applied_venue", "missing_venue", "assumption_kind", "missing_venue_reason", "quoted_at", "price_date", "source", "observed_at", "axis", "day_change_direction"] : [])], ["reason", ...(current ? ["axis_state", "prev_close"] : [])]); strings(r, ["market", "symbol", "currency", "status"]); if (r.reason !== undefined) text(r.reason); dec(r.projection_price); dec(r.projected_after_cost_return_pct); if (typeof r.conservative_venue_assumption !== "boolean") fail(); for (const value of array(r.components)) { const c = record(value); keys(c, ["component_id", "amount", "currency", "status", "source"]); strings(c, ["component_id", "currency", "status"]); dec(c.amount); if (c.source !== null && !["broker", "overlay", "default"].includes(String(c.source))) fail(); } if (current) { strings(r, ["account_ref", "broker", "applied_venue", "missing_venue", "assumption_kind", "missing_venue_reason", "price_date", "source", "axis", "day_change_direction"]); if (r.axis_state !== undefined && !["open", "closed", "unknown"].includes(String(r.axis_state))) fail(); if (r.prev_close !== undefined) dec(r.prev_close); if (r.quoted_at !== null && (typeof r.quoted_at !== "string" || !Number.isFinite(Date.parse(r.quoted_at)))) fail(); if (r.observed_at !== null && (typeof r.observed_at !== "string" || !Number.isFinite(Date.parse(r.observed_at)))) fail(); if (r.price_date !== "" && !/^\d{4}-\d{2}-\d{2}$/.test(String(r.price_date))) fail(); if (!["up", "down", "flat", "unknown"].includes(String(r.day_change_direction))) fail(); native(r.native);metric(r.liquidation_cost); } }
 if (current) { strings(v, ["holding_generation", "valuation_generation","venue_axis", "valuation_basis", "recalc_identity"]); if (v.next_revaluation_at !== null && (typeof v.next_revaluation_at !== "string" || !Number.isFinite(Date.parse(v.next_revaluation_at)))) fail(); if (v.next_revaluation_state !== undefined && !["scheduled", "unknown"].includes(String(v.next_revaluation_state))) fail(); if (v.next_revaluation_reason !== undefined) text(v.next_revaluation_reason); totals(v.native_currency_totals); for(const value of array(v.account_valuations)){const a=record(value);keys(a,["account_ref","broker","native_currency_totals"]);strings(a,["account_ref","broker"]);totals(a.native_currency_totals);} }
 else { v.holding_generation = ""; v.valuation_generation = ""; v.native_currency_totals = unavailableTotals(); v.projections = array(v.projections).map(value => ({ ...record(value), projected_after_cost_return_pct: null, status: "unavailable", reason: record(value).status === "unavailable" && record(value).reason ? record(value).reason : "legacy_projection_unverified", native: unavailableNative() })); }
 return v as unknown as PortfolioProjection;
}
