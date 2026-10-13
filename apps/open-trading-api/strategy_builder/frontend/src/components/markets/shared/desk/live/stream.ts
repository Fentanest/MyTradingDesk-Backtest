/**
 * 데스크 SSE 공용 배선 — 연결/재연결 · 200ms 배치 · 체결 테이프 리듀서.
 *
 * ── 왜 한 곳에 모으나 ──────────────────────────────────────────────────
 * 같은 EventSource 보일러플레이트(백오프, CLOSED 판정, 정리)가 `tape.ts`,
 * `investor.ts`, `useSelectedLiveOrderbook.ts`, `useContinuousTicker.ts` 에
 * 네 번 복붙돼 있었고 그때마다 세부가 조금씩 달랐다(어떤 곳은 CLOSED 를 안 보고,
 * 어떤 곳은 배치가 없다). 시세·호가 배선을 추가하면서 그 규약을 여기 한 번만
 * 적는다.
 *
 * ── 재연결 규약 ────────────────────────────────────────────────────────
 * EventSource 는 네트워크 오류에는 스스로 재접속하지만 **비 2xx 응답에는
 * 재접속하지 않고 즉시 CLOSED** 로 죽는다(게이트웨이 400/503). 오류 횟수만
 * 세면 errorStreak 이 1 에서 멈춰 스트림이 조용히 사라지므로 `readyState` 로
 * 영구 실패를 구분해 곧바로 백오프 재시도로 넘긴다 — `investor.ts` 선례.
 *
 * ── onopen 은 "살아 있음"의 근거가 아니다 ──────────────────────────────
 * onopen 은 응답 **헤더** 도착 시점이라, 프록시가 본문을 버퍼링하면 열린 채로
 * 굶는다. 그래서 이 파일은 onopen 에서 상태를 바꾸지 않는다. 신선도 판정은
 * 소비자가 "프레임을 실제로 반영한 시각"으로만 해야 한다
 * (`useSelectedLiveOrderbook.ts:80-83` 과 같은 원칙).
 *
 * Track 2에서 같은 EventSource 오류 임계값·2s→30s 지수 백오프를 쓰던
 * investor 스트림도 이 배선을 채택했다. KIS notice는 WebSocket 동적 import와
 * subscribe/close 순서 계약이 달라 이 EventSource 헬퍼에 합치지 않는다.
 */

import {
  realtimeQuoteStreamUrl,
  type LastKnownPriceQuote,
  type SessionQuoteMarket,
} from "@/lib/api/market";
import type { DeskTrade } from "../types";
import { marketRulesFor } from "./market-rules";
import {
  nowTimeLabel,
  type DeskLiveAxis,
  type DeskLiveQuoteFrame,
  type DeskLiveQuoteSnapshot,
} from "./types";

const ERROR_THRESHOLD = 5;
const BACKOFF_BASE_MS = 2_000;
const BACKOFF_MAX_MS = 30_000;

/**
 * 배치 flush 주기(ms). 기존 데스크 `useContinuousTicker` 의 SSE 배치와 같은 값.
 * 본장 실측 프레임률이 2종목 37.5/s 라 구독 6종목이면 100/s 대가 되는데, 그걸
 * 그대로 setState 로 흘리면 초당 100 리렌더다. 200ms 로 묶으면 5Hz 고정.
 */
export const DESK_STREAM_FLUSH_MS = 200;

function lastKnownEpoch(value: string | null): number | null {
  if (value == null) return null;
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? parsed : null;
}

/**
 * 표시 전용 REST 스냅샷을 고빈도 store 모양으로 정규화한다. `ts=0`이 의도적이다:
 * 서버 snapshot은 체결 이벤트가 아니므로 차트·테이프·평가의 freshness 근거가
 * 될 수 없다. 서버가 밝힌 축/날짜/시각/원천은 하나도 덮어쓰지 않는다.
 */
export function toLastKnownQuoteSnapshot(
  raw: LastKnownPriceQuote,
  market: "kr" | "us",
): DeskLiveQuoteSnapshot | null {
  if (raw.market !== market || raw.price == null || !(raw.price > 0)) return null;
  const rules = marketRulesFor(market);
  const axis: DeskLiveAxis | null = rules.lastKnownAxis(raw.quote_axis);
  const symbol = raw.symbol.trim().toUpperCase();
  if (!rules.lastKnownCodeAccepted(symbol)) return null;
  const code = market === "kr" && /^A\d{6}$/.test(symbol) ? symbol.slice(1) : symbol;
  if (!axis || !code) return null;
  return {
    kind: raw.kind,
    code,
    price: raw.price,
    change: null,
    changeRate: null,
    strength: null,
    tradeTime: "",
    ts: 0,
    axis,
    tradingDate: raw.price_date || null,
    source: raw.source,
    priceDate: raw.price_date,
    quotedAt: lastKnownEpoch(raw.quoted_at),
    observedAt: lastKnownEpoch(raw.observed_at),
    staleReason: raw.stale_reason,
    durableAt: lastKnownEpoch(raw.durable_at),
  };
}

export type DeskSseHandlers = {
  /** 기본 `message` 이벤트(네임드 이벤트가 없는 스트림). */
  onMessage?: (data: string) => void;
  /** 네임드 이벤트 핸들러 — `{ orderbook: fn, tick: fn }`. */
  events?: Record<string, (data: string) => void>;
  onDown: (error: string) => void;
  onDisconnect?: () => void;
  /** onDown 문구. `rejected`=게이트웨이가 요청 자체를 거절, `retrying`=재연결 중. */
  labels: { connectFailed?: string; rejected: string; retrying: string };
};

/**
 * SSE 연결 하나를 열고 정리 함수를 돌려준다. 프레임 파싱/배치는 호출자 몫이다
 * (스트림마다 프레임 모양이 달라 여기서 일반화하면 any 가 새어 나온다).
 */
export function openDeskSse(url: string, handlers: DeskSseHandlers): () => void {
  if (typeof window === "undefined" || typeof EventSource === "undefined") {
    handlers.onDown("이 환경에서는 SSE 를 사용할 수 없습니다");
    return () => {};
  }

  let source: EventSource | null = null;
  let retryTimer: number | null = null;
  let errorStreak = 0;
  let backoffMs = BACKOFF_BASE_MS;
  let closed = false;

  const connect = () => {
    if (closed) return;
    try {
      source = new EventSource(url);
    } catch {
      handlers.onDown(handlers.labels.connectFailed ?? handlers.labels.retrying);
      return;
    }
    source.onopen = () => {
      // 헤더만 왔을 뿐이므로 상태는 바꾸지 않는다(파일 상단 주석). 백오프만 초기화.
      errorStreak = 0;
      backoffMs = BACKOFF_BASE_MS;
    };
    if (handlers.onMessage) {
      const onMessage = handlers.onMessage;
      source.onmessage = (event) => onMessage(event.data as string);
    }
    if (handlers.events) {
      for (const [name, handler] of Object.entries(handlers.events)) {
        source.addEventListener(name, (event) =>
          handler((event as MessageEvent).data as string),
        );
      }
    }
    source.onerror = () => {
      handlers.onDisconnect?.();
      errorStreak += 1;
      // CLOSED = 브라우저가 재연결을 포기한 상태(비 2xx 등). 더 기다리지 않는다.
      const rejected = source?.readyState === EventSource.CLOSED;
      if (!rejected && errorStreak < ERROR_THRESHOLD) return;
      source?.close();
      source = null;
      handlers.onDown(rejected ? handlers.labels.rejected : handlers.labels.retrying);
      if (retryTimer != null) window.clearTimeout(retryTimer);
      retryTimer = window.setTimeout(() => {
        errorStreak = 0;
        connect();
      }, backoffMs);
      backoffMs = Math.min(backoffMs * 2, BACKOFF_MAX_MS);
    };
  };

  connect();

  return () => {
    closed = true;
    source?.close();
    source = null;
    if (retryTimer != null) window.clearTimeout(retryTimer);
  };
}

/* ── 배치 flush ────────────────────────────────────────────────────────── */

/**
 * 프레임을 모았다가 `DESK_STREAM_FLUSH_MS` 마다 한 번에 넘기는 버퍼.
 * `cancel()` 은 대기 중인 타이머까지 지운다 — 정리 후 늦은 flush 가 죽은 구독의
 * 값을 새 문맥에 흘리는 것을 막는다.
 */
export function createFlushBuffer<T>(
  flush: (batch: T[]) => void,
): { push: (item: T) => void; cancel: () => void } {
  let buffer: T[] = [];
  let timer: number | null = null;
  return {
    push(item: T) {
      buffer.push(item);
      if (timer != null) return;
      timer = window.setTimeout(() => {
        timer = null;
        if (buffer.length === 0) return;
        const batch = buffer;
        buffer = [];
        flush(batch);
      }, DESK_STREAM_FLUSH_MS);
    },
    cancel() {
      buffer = [];
      if (timer != null) window.clearTimeout(timer);
      timer = null;
    },
  };
}

/* ── 체결 테이프 리듀서 ────────────────────────────────────────────────── */

/** 테이프 최대 행 수 — 화면에 보이는 것보다 넉넉히. */
export const TAPE_MAX_ROWS = 60;

/**
 * LS tick 프레임에는 체결 방향 필드가 없다. 업틱/다운틱 규칙으로 추정한다
 * (직전 체결가 대비 상승=매수, 하락=매도, 동일=직전 방향 유지) — 실 데스크
 * 체결창과 같은 관행이다.
 *
 * 순수 리듀서로 떼어 둔 이유: 시세 스트림 1연결에서 나온 프레임으로 테이프를
 * 만들어야 하기 때문에(체결 전용 연결을 따로 열지 않는다) 연결 코드와 분리가
 * 필요했다.
 */
export function createTapeReducer(): {
  push: (row: { price: number; qty: number; tradeTime: string }) => void;
  rows: () => DeskTrade[];
  reset: () => void;
} {
  let trades: DeskTrade[] = [];
  let lastPrice: number | null = null;
  let lastSide: DeskTrade["side"] = "매수";
  return {
    push({ price, qty, tradeTime }) {
      if (!(price > 0) || !(qty > 0)) return;
      if (lastPrice != null) {
        if (price > lastPrice) lastSide = "매수";
        else if (price < lastPrice) lastSide = "매도";
      }
      lastPrice = price;
      trades = [{ t: tradeTime, px: price, qty, side: lastSide }, ...trades].slice(
        0,
        TAPE_MAX_ROWS,
      );
    },
    rows: () => trades,
    reset() {
      trades = [];
      lastPrice = null;
      lastSide = "매수";
    },
  };
}

/** LS `trade_time`("HHMMSS") → "HH:MM:SS". 못 읽으면 로컬 시각으로 대체. */
export function frameTimeLabel(raw: string | undefined): string {
  const digits = `${raw ?? ""}`.replace(/\D/g, "");
  if (digits.length >= 6) {
    return `${digits.slice(0, 2)}:${digits.slice(2, 4)}:${digits.slice(4, 6)}`;
  }
  return nowTimeLabel();
}

/* ── 시세 스트림(md:tick) 공용 배선 ────────────────────────────────────── */

/**
 * 게이트웨이가 흘리는 `LsRealtimeQuote` 원본. 국장 6자리 코드든 미장 심볼이든
 * **같은 채널·같은 모양**이라(실측: `{"code":"TSLA","feed_mode":"unified",…}`)
 * 두 시장이 이 매퍼 하나를 공유한다 — 부호 보정·양수 가드를 두 벌로 두면
 * 시장마다 다르게 어긋난다.
 */
export type LsTickFrame = {
  code?: string;
  feed_mode?: string;
  price?: number;
  change?: number;
  change_pct?: number;
  trade_volume?: number;
  acc_volume?: number;
  open?: number;
  high?: number;
  low?: number;
  strength?: number;
  trade_time?: string;
  /**
   * 피드가 프레임의 **현지 시각으로** 판정한 세션 코드(국장 `regular|nxt_after…`,
   * 미장 `daytime|premarket|regular|after|closed`). ls-market-feed `sessions_us.go`
   * → `redisbus.go` → 게이트웨이 `marketdata.Quote.SessionCode` → SSE 원문.
   * 미장 세션 축의 1순위 근거다 — 수신 시각이 아니라 체결 시각으로 라벨링된다.
   */
  session_code?: string;
  /** 화면용 한글 세션 라벨. 축 판정에는 쓰지 않는다(문구 하나에 로직이 깨진다). */
  session?: string;
  /** `date`/`trade_time` 이 어느 현지 벽시계인지(`Asia/Seoul` | `America/New_York`). */
  tz?: string;
  /** 스냅샷의 현지 거래일 YYYYMMDD — `trade_time` 에는 날짜가 없다. */
  date?: string;
  kor_date?: string;
  kor_time?: string;
  price_basis?: string;
  recv_ts?: number;
  present?: boolean;
};

export type LsQuoteFrameOptions = {
  /** 프레임 코드를 데스크 표기로 맞춘다(국장 A 접두 제거 / 미장 대문자화). */
  normalizeCode: (code: string) => string;
  /**
   * 프레임 자기서술 축 — **프레임 전체를 넘긴다.** 종전에는 `feed_mode` 하나만
   * 넘겨서 미장이 축을 낼 방법이 없었다(미장 프레임도 `feed_mode:"unified"` 를
   * 싣지만 그건 LS 피드 모드일 뿐 거래소 축이 아니다). 미장 축은 시각 창이라
   * `session_code`/`date`+`trade_time` 이 근거이고, 그 필드들은 프레임 안에 있다.
   *
   * 요청 세션에서 축을 찍는 것은 여전히 금지다(규칙 12) — 이 콜백에는 요청
   * 문맥이 들어오지 않는다.
   */
  axisOf: (frame: LsTickFrame) => DeskLiveAxis | null;
  /** Optional source-clock proof. Absence is preserved as null. */
  tradeTsOf?: (frame: LsTickFrame) => number | null;
  /** Optional source-described trading date. Absence is preserved as null. */
  tradingDateOf?: (frame: LsTickFrame) => string | null;
};

export function toLsQuoteFrame(
  raw: LsTickFrame,
  opts: LsQuoteFrameOptions,
): DeskLiveQuoteFrame | null {
  if (!raw || raw.present === false) return null;
  const code = opts.normalizeCode(raw.code ?? "");
  const price = Number(raw.price);
  if (!code || !(price > 0)) return null;
  const changeRate = Number.isFinite(raw.change_pct) ? Number(raw.change_pct) : 0;
  // LS `change` 는 부호가 빠져 오는 경우가 있어 change_pct 로 부호를 맞춘다
  // (domestic-ticker-data.normalizeSignedQuoteChange 와 같은 규약).
  let change = Number.isFinite(raw.change) ? Number(raw.change) : 0;
  if (changeRate < 0 && change > 0) change = -change;
  else if (changeRate > 0 && change < 0) change = Math.abs(change);
  const positive = (v: number | undefined) =>
    typeof v === "number" && Number.isFinite(v) && v > 0 ? v : null;
  return {
    code,
    price,
    change,
    changeRate,
    tradeVolume: Number.isFinite(raw.trade_volume) ? Number(raw.trade_volume) : 0,
    accVolume: positive(raw.acc_volume),
    open: positive(raw.open),
    high: positive(raw.high),
    low: positive(raw.low),
    // 미장 프레임에는 `strength` 필드 자체가 없다 — 이 가드가 null 로 남긴다
    // (미장 NBBO 에 체결강도 개념이 없으므로 지어내지 않는다).
    strength:
      typeof raw.strength === "number" && Number.isFinite(raw.strength) ? raw.strength : null,
    // 라벨은 원본 체결시각이다. 미장은 **현지(미 동부)** HHMMSS 가 실려 온다
    // (실측: KST 10:03 프레임의 trade_time="210338") — 로컬 시계로 고치지 않는다.
    tradeTime: frameTimeLabel(raw.trade_time),
    ts: Number.isFinite(raw.recv_ts) ? Number(raw.recv_ts) : Date.now(),
    axis: opts.axisOf(raw),
    tradeTs: opts.tradeTsOf?.(raw) ?? null,
    tradingDate: opts.tradingDateOf?.(raw) ?? null,
    priceBasis:
      typeof raw.price_basis === "string" && raw.price_basis.trim() !== "" && raw.price_basis !== "unknown"
        ? raw.price_basis
        : null,
  };
}

/**
 * 시세 스트림 — **구독 전 종목 1연결**, 200ms 배치. 국장/미장이 같은 경로다.
 *
 * `market` 은 국장 세션 축(J/NX/UN)일 때만 넘긴다. 게이트웨이는 요청 축이 버스
 * 축과 다르면 틱을 흘리지 않는데(규칙 12 계약), 미장 세션 id(`pre`/`regular`/
 * `after`)를 그대로 넘기면 `venueForMarket` 이 전부 `krx` 로 읽어 통합 버스와
 * 불일치 판정 → **틱을 하나도 못 받는다.** 미장은 축 개념이 없으므로 생략한다.
 */
export function openLsQuoteStream(opts: {
  codes: string[];
  market?: SessionQuoteMarket;
  onFrames: (frames: DeskLiveQuoteFrame[], syncedAt: string) => void;
  onDown: (error: string) => void;
  onDisconnect?: () => void;
} & LsQuoteFrameOptions): () => void {
  if (opts.codes.length === 0) {
    opts.onDown("구독 종목이 없어 시세 스트림을 열지 않습니다");
    return () => {};
  }
  // 배치 안 순서를 보존해야 테이프의 업틱/다운틱 판정이 실제 체결 순서를 따른다.
  const buffer = createFlushBuffer<DeskLiveQuoteFrame>((batch) =>
    opts.onFrames(batch, nowTimeLabel()),
  );
  const close = openDeskSse(realtimeQuoteStreamUrl(opts.codes, opts.market), {
    onMessage: (data) => {
      try {
        const frame = toLsQuoteFrame(JSON.parse(data) as LsTickFrame, opts);
        if (frame) buffer.push(frame);
      } catch {
        // 손상 프레임은 버린다.
      }
    },
    onDown: opts.onDown,
    labels: {
      rejected: "시세 스트림 거절됨 — 폴링으로 복귀",
      retrying: "시세 스트림 재연결 중 — 폴링으로 복귀",
    },
  });
  return () => {
    close();
    // 정리 이후 늦은 flush 가 죽은 구독의 프레임을 새 문맥에 흘리지 않게 한다.
    buffer.cancel();
  };
}
