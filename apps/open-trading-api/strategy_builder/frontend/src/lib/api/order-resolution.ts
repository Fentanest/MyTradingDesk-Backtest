/** N6 public capability + side-effect-free order preview. Broker headers belong
 * to the captured request, never to localStorage after a confirmation awaits. */
import { apiGet, apiPost, type ApiRequestOptions } from "./client";
import { decodeAftermarketSupport, type AftermarketSupport } from "./aftermarket-support";

export type OrderCapability = {
  broker: string;
  profile: string;
  stock_code: string;
  action: string;
  routing_mode: "sor_supported" | "explicit_exchange" | "account_level";
  allowed_venues: string[];
  venue_order_types?: Record<string, string[]>;
  default_venue: string;
  nxt_membership: "Listed" | "NotListed" | "Unknown";
  market_trading_date: string;
  confirmation_scope_id: string;
  basis: "confirmed" | "rule_projected" | "unverified";
  calendar_state: "KnownOpen" | "KnownClosed" | "Unknown";
  capability_revision: string;
  block_reason?: string;
  aftermarket_support: AftermarketSupport | null;
};
export type OrderResolutionRequest = {
  operation: "new" | "modify";
  market: string;
  stock_code: string;
  action: "BUY" | "SELL";
  quantity: number;
  price: number;
  order_type: "market" | "limit";
  requested_venue?: string;
  order_no?: string;
  org_no?: string;
};
export type OrderResolution = {
  capability: OrderCapability;
  capability_revision: string;
  resolved_venue: string;
  resolved_order_type_code: string;
  resolved_order_type_label: string;
  normalized_price: number;
  blocked: boolean;
  block_reason?: string;
};
export async function getOrderCapability(market: string, code: string, action: string, options?: ApiRequestOptions) {
  const qs = new URLSearchParams({ market, stock_code: code, action });
  const capability = await apiGet<OrderCapability>(`/api/domestic-stock/order/capability?${qs}`, options);
  return { ...capability, aftermarket_support: decodeAftermarketSupport(capability.aftermarket_support) };
}
export function previewOrder(request: OrderResolutionRequest, options?: ApiRequestOptions) {
  return apiPost<OrderResolution>("/api/domestic-stock/order/preview", request, options);
}
