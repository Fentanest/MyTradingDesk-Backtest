/**
 * Order Types
 */

export type OrderAction = "BUY" | "SELL";
export type OrderType = "market" | "limit";

export interface OrderRequest {
  capability_revision?: string;
  stock_code: string;
  stock_name: string;
  action: OrderAction;
  order_type: OrderType;
  price?: number;
  quantity: number;
  signal_reason?: string;
  dry_run?: boolean;
  execution_provider?: string;
  execution_profile?: string;
  /** 국장 주문 거래소. 토스는 주문 단위 venue가 없어 이 필드를 보내지 않는다. */
  venue?: "KRX" | "NXT" | "SOR";
}

export interface OrderResult {
  status: "success" | "error";
  order_id?: string;
  message: string;
  dry_run?: boolean;
  error_code?: string;
  retryable?: boolean;
  hint?: string;
  trace_id?: string;
  upstream_status?: string;
}

export interface OrderConfirmData {
  stock_code: string;
  stock_name: string;
  action: OrderAction;
  order_type: OrderType;
  price: number;
  quantity: number;
  estimated_amount: number;
}
