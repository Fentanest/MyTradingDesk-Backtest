// F1 A1·B — 실시간 키 현황(LS 10/1 유량제어: 앱키당 세션 3·세션당 구독 200, 한투 키 추가).
// 게이트웨이 /api/markets/realtime/keys·assignments·reconnect 의 얇은 클라이언트.
import { apiGet, apiPost } from "./client";

export type RealtimeKeySymbol = {
  id: string; // kr:005930 | us:AAPL
  code: string;
  name?: string;
  market: string;
  orderbook: boolean;
  bot: boolean;
  live: boolean;
  pinned?: string;
};

export type RealtimeKeySession = {
  shard_id: number;
  role: "system" | "symbols" | "investor" | string;
  connected: boolean;
  registrations: number;
  budget: number;
  trade_slots: number;
  orderbook_slots: number;
  market_slots: number;
  /** 한투 세션의 예약 호가칸을 쓰는 데스크 종목(kr:005930 등). */
  desk_orderbook?: string;
  symbols: RealtimeKeySymbol[] | null;
};

export type RealtimeKeyProvider = "ls" | "kis";

export type RealtimeFillNotice = {
  tr_cds: string[];
  registered_at: number; // Unix ms; 0 before the first successful ACK
  last_notice_at: number; // Unix ms; 0 before the first notice
  session_state: "registered" | "registered_partial" | "unconfirmed" | "closed" | "reconnecting" | "unknown";
  // unconfirmed: sent but LS sent no ACK (not a rejection); frame_confirmed: a data frame proved it.
  tr_states?: Record<string, { state?: "pending" | "registered" | "unavailable" | "unconfirmed" | "closed"; rsp_cd?: string; rsp_msg?: string; ack_at?: number; frame_confirmed?: boolean; last_frame_at?: number }>;
  last_rsp_cd?: string;
  last_rsp_msg?: string;
  last_ack_at?: number; // Unix ms; 0 before the first registration ACK
};

export type RealtimeKeyReport = {
  id: string; // ls:0 = 주문 키, ls:<n>, kis:<n>
  provider?: RealtimeKeyProvider;
  name: string;
  order?: boolean;
  active: boolean;
  shared_with_order?: boolean;
  session_limit: number;
  session_subscription_budget?: number; // unopened session's symbol capacity, supplied by the feed
  sessions_used: number;
  error?: string;
  fill_notice?: RealtimeFillNotice;
  sessions?: RealtimeKeySession[] | null;
};

export type RealtimeKeysResponse = {
  keys: RealtimeKeyReport[] | null;
  /** 어느 세션에도 칸이 없어 구독되지 않은 종목(kr:005930 | us:AAPL). 미장은 LS 키로만 옮길 수 있다. */
  overflow?: string[] | null;
  assignments: Record<string, string> | null;
  demand: Record<string, string | undefined>;
  apply: string;
};

export function getRealtimeKeys(): Promise<RealtimeKeysResponse> {
  return apiGet<RealtimeKeysResponse>("/api/markets/realtime/keys");
}

/** key 가 빈 문자열이면 고정 배정을 해제한다. */
export function assignRealtimeSymbol(symbol: string, key: string) {
  return apiPost<{ status: string; symbol: string; key: string; applies: string }>(
    "/api/markets/realtime/assignments",
    { symbol, key },
  );
}

export function reconnectRealtimeFeed() {
  return apiPost<{ status: string; shards?: number; error?: string }>("/api/markets/realtime/reconnect");
}

export function realtimeKeyProvider(key: Pick<RealtimeKeyReport, "id" | "provider">): RealtimeKeyProvider {
  return key.provider ?? (key.id.startsWith("kis:") ? "kis" : "ls");
}

/** UC-1: 한투의 미장 시세 구독은 피드에서 거부한다. 저장된 예전 pin은 유지한다. */
export function realtimeUnsupportedAssignment(symbolId: string, keyId: string) {
  return symbolId.startsWith("us:") && keyId.startsWith("kis:");
}

/** 종목을 옮길 수 있는 키(활성·오류 없음·세션 한도 있음·시장 지원). */
export function realtimeMoveTargets(keys: RealtimeKeyReport[], symbolId: string) {
  return keys.filter((key) => key.active && !key.error && key.session_limit > 0 && !realtimeUnsupportedAssignment(symbolId, key.id));
}

type SymbolWhere = { key: string; orderbook: boolean; live: boolean };

function symbolLocations(keys: RealtimeKeyReport[]) {
  const where = new Map<string, SymbolWhere>();
  for (const key of keys) {
    for (const session of key.sessions ?? []) {
      for (const symbol of session.symbols ?? []) {
        where.set(symbol.id, { key: key.id, orderbook: symbol.orderbook, live: symbol.live });
      }
    }
  }
  return where;
}

/** 지금 이 종목이 있는 키(없으면 undefined — 용량 초과로 미구독). */
export function realtimeSymbolKey(keys: RealtimeKeyReport[], symbolId: string) {
  return symbolLocations(keys).get(symbolId)?.key;
}

/**
 * 종목을 target 키로 옮기면 쓰는 칸 — 체결 1칸, 실전 봇 종목은 호가 1칸 더(LS·한투 같음, LS 호가 방식 B 9/24).
 * 데스크에서 연 종목의 호가는 세션 예약칸을 써서 이 계산에 넣지 않는다.
 * 어느 세션에도 없는 종목(용량 초과)은 2칸으로 본다. 이미 그 키에 있으면 0.
 * 게이트웨이 realtimeKeyCapacity 와 같은 규칙이다.
 */
export function realtimeMoveCost(keys: RealtimeKeyReport[], target: RealtimeKeyReport, symbolId: string) {
  const at = symbolLocations(keys).get(symbolId);
  if (at?.key === target.id) return 0;
  if (!at) return 2;
  return at.live ? 2 : 1;
}

/** target 키에 남은 칸 — 열리지 않은 세션은 예산만큼, 그 키로 이동 대기 중인 종목 칸은 뺀다. */
export function realtimeKeyFreeSlots(
  keys: RealtimeKeyReport[],
  target: RealtimeKeyReport,
  assignments: Record<string, string> | null | undefined,
  exceptSymbol?: string,
) {
  const where = symbolLocations(keys);
  const sessions = target.sessions ?? [];
  const perSession = target.session_subscription_budget ?? 0;
  const used = sessions.reduce((sum, session) => sum + session.registrations, 0);
  const budget =
    sessions.reduce((sum, session) => sum + session.budget, 0) +
    Math.max(0, target.session_limit - sessions.length) * perSession;
  let pending = 0;
  for (const [symbolId, pinned] of Object.entries(assignments ?? {})) {
    if (pinned !== target.id || symbolId === exceptSymbol || where.get(symbolId)?.key === target.id) continue;
    if (realtimeUnsupportedAssignment(symbolId, pinned)) continue;
    pending += realtimeMoveCost(keys, target, symbolId);
  }
  return budget - used - pending;
}

/** 저장된 이동 가운데 아직 반영되지 않은 것(다음 재접속 때 반영). */
export function realtimePendingMove(keys: RealtimeKeyReport[], assignments: Record<string, string> | null | undefined, symbolId: string) {
  const pinned = assignments?.[symbolId];
  if (!pinned) return undefined;
  if (realtimeUnsupportedAssignment(symbolId, pinned)) return { target: pinned, missing: false, unsupported: true };
  if (realtimeSymbolKey(keys, symbolId) === pinned) return undefined;
  const target = keys.find((key) => key.id === pinned);
  return { target: pinned, missing: !target || !target.active || target.session_limit <= 0, unsupported: false };
}

const KEY_ERRORS: Record<string, string> = {
  token_unavailable: "토큰 실패",
  app_or_secret_missing: "키 짝 없음",
  unified_mode_required: "통합 모드 필요",
};

/** LS account TRs other than the stock fills SC1/AS1 (F2-18): status only, never fills. */
const LS_OTHER_ACCOUNT_TRS = ["SC0", "SC2", "SC3", "SC4", "AS0", "AS2", "AS3", "AS4", "O01", "C01", "H01", "TC1", "TC2", "TC3"];

/** #1's notice registration and receipt timestamp; no broker account data enters the UI. */
export function realtimeFillNoticeLabel(key: RealtimeKeyReport) {
  const provider = realtimeKeyProvider(key);
  const expected = provider === "ls" ? ["SC1", "AS1"] : ["H0STCNI0", "H0GSCNI0"];
  const notice = key.fill_notice;
  const trState = (tr: string) => {
    const status = notice?.tr_states?.[tr];
    return notice?.session_state === "closed" ? "closed" : status?.state ?? (notice?.tr_cds?.includes(tr) ? "registered" : "pending");
  };
  const trLabels = expected.map((tr) => {
    const status = notice?.tr_states?.[tr];
    const state = trState(tr);
    if (state === "registered" && (notice?.session_state === "reconnecting" || notice?.session_state === "unknown")) {
      const lastRegistered = status?.ack_at || notice.registered_at;
      const at = lastRegistered && lastRegistered > 0
        ? ` (마지막 등록 시각 ${new Date(lastRegistered).toLocaleString("ko-KR", { timeZone: "Asia/Seoul" })})`
        : "";
      return `${tr} 재연결 대기${at}`;
    }
    const response = status?.rsp_msg ? `: ${status.rsp_msg}` : "";
    if (state === "registered") return `${tr} 등록${status?.frame_confirmed ? "(수신 확인)" : ""}${response}`;
    if (state === "unavailable") return `${tr} 사용 불가${status?.rsp_cd ? ` (${status.rsp_cd})` : ""}${response}`;
    if (state === "unconfirmed") return `${tr} 응답 없음(미확인)`;
    if (state === "closed") return `${tr} 연결 끊김`;
    return `${tr} ${notice ? "등록 대기" : "상태 확인 중"}`;
  });
  if (provider === "ls" && notice) {
    const counts = new Map<string, number>();
    for (const tr of LS_OTHER_ACCOUNT_TRS) {
      const state = trState(tr);
      counts.set(state, (counts.get(state) ?? 0) + 1);
    }
    const names: Record<string, string> = { registered: "등록", unconfirmed: "미확인", unavailable: "사용 불가", pending: "대기", closed: "끊김" };
    const parts = Object.keys(names).filter((state) => counts.get(state)).map((state) => `${names[state]} ${counts.get(state)}`);
    trLabels.push(`기타 계좌 TR ${LS_OTHER_ACCOUNT_TRS.length}건 ${parts.join(" · ")}`);
  }
  const at = notice?.last_notice_at && notice.last_notice_at > 0
    ? new Date(notice.last_notice_at).toLocaleString("ko-KR", { timeZone: "Asia/Seoul" })
    : "수신 전";
  return `체결통보 ${provider === "ls" ? "LS" : "한투"} ${trLabels.join(" · ")} · 마지막 수신 시각 ${at}`;
}

/** 키 상태 배지 문구. */
export function realtimeKeyStateLabel(key: RealtimeKeyReport) {
  if (key.error) return KEY_ERRORS[key.error] ?? key.error;
  if (!key.active) return "비활성";
  return "활성";
}

/** 키 하나의 실제 등록 수와 세션의 물리적 계획 예산 합계. */
export function realtimeKeySlotTotals(key: RealtimeKeyReport) {
  const sessions = key.sessions ?? [];
  return sessions.reduce(
    (acc, session) => ({
      registrations: acc.registrations + session.registrations,
      budget: acc.budget + session.budget,
      trade: acc.trade + session.trade_slots,
      orderbook: acc.orderbook + session.orderbook_slots,
      market: acc.market + session.market_slots,
      symbols: acc.symbols + (session.symbols?.length ?? 0),
    }),
    { registrations: 0, budget: 0, trade: 0, orderbook: 0, market: 0, symbols: 0 },
  );
}
