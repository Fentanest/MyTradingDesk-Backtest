/**
 * WTS ↔ 백테스트 교차 링크·테마 전달·YAML 핸드오프 공용 정본.
 *
 * - 피어 기본 포트: WTS 8080 / 백테스트 8081.
 * - 구 devhost TLS 포트(:8443)는 죽은 주소이므로 envOverride 에 남아 있어도 무시한다.
 * - LAN IP ↔ localhost 혼선을 막기 위해 현재 접속 호스트와 envOverride 호스트의
 *   loopback 성질이 다르면 envOverride 를 무시하고 현재 호스트 기준으로 유도한다.
 */

export interface PeerLocationLike {
  protocol: string;
  hostname: string;
  port?: string;
}

export interface ResolvePeerServiceUrlOptions {
  target: "wts" | "backtest";
  path?: string;
  query?: Record<string, string | undefined>;
  hash?: string;
  envOverride?: string;
  currentLocation?: PeerLocationLike | null;
}

const PEER_DEFAULT_PORT: Record<"wts" | "backtest", string> = {
  wts: "8080",
  backtest: "8081",
};

const PEER_DEFAULT_PATH: Record<"wts" | "backtest", string> = {
  wts: "/trading/markets",
  backtest: "/backtest/",
};

function isLoopbackHost(hostname: string): boolean {
  const host = hostname.trim().toLowerCase();
  return host === "localhost" || host === "127.0.0.1" || host === "::1" || host === "[::1]";
}

function isIpLiteralHost(hostname: string): boolean {
  const host = hostname.trim();
  if (host.startsWith("[") || host.includes(":")) return true;
  return /^\d{1,3}(?:\.\d{1,3}){3}$/.test(host);
}

function normalizeProtocol(protocol?: string): string {
  const trimmed = (protocol ?? "").trim() || "http:";
  return trimmed.endsWith(":") ? trimmed : `${trimmed}:`;
}

function normalizePath(path: string | undefined, target: "wts" | "backtest"): string {
  const trimmed = path?.trim();
  if (!trimmed) return PEER_DEFAULT_PATH[target];
  return trimmed.startsWith("/") ? trimmed : `/${trimmed}`;
}

function parseEnvOrigin(value: string | undefined): string | null {
  const trimmed = value?.trim();
  if (!trimmed) return null;
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return null;
  // 죽은 devhost TLS 포트는 환경변수에 잔존해도 무력화한다.
  if (url.port === "8443") return null;
  return url.origin;
}

export function hostnameFromOrigin(origin: string): string {
  try {
    return new URL(origin).hostname;
  } catch {
    return "";
  }
}

function resolveOrigin(options: ResolvePeerServiceUrlOptions): string | null {
  const envOrigin = parseEnvOrigin(options.envOverride);
  const current = options.currentLocation;
  if (!current) return envOrigin;
  if (envOrigin) {
    const currentHost = current.hostname.trim().toLowerCase();
    const currentLoop = isLoopbackHost(current.hostname);
    const envHost = hostnameFromOrigin(envOrigin).trim().toLowerCase();
    const envLoop = isLoopbackHost(envHost);
    const sameHost = envHost === currentHost;
    if (currentLoop) {
      // 같은 loopback 호스트만 존중한다(다른 IP/호스트로 튀지 않게).
      if (envLoop && sameHost) return envOrigin;
    } else if (!envLoop && (sameHost || !isIpLiteralHost(envHost))) {
      // 같은 LAN 호스트 또는 유효 커스텀 도메인 오버라이드만 존중한다.
      return envOrigin;
    }
  }
  const protocol = normalizeProtocol(current.protocol);
  return `${protocol}//${current.hostname}:${PEER_DEFAULT_PORT[options.target]}`;
}

/** 피어 서비스 URL을 해석한다. SSR 에서는 상대 경로 또는 유효 env origin 을 반환한다. */
export function resolvePeerServiceUrl(options: ResolvePeerServiceUrlOptions): string {
  const target = options.target;
  const origin = resolveOrigin(options);
  const path = normalizePath(options.path, target);
  let url = origin ? `${origin}${path}` : path;

  const query = options.query;
  if (query) {
    const params = new URLSearchParams();
    for (const key of Object.keys(query).sort()) {
      const value = query[key];
      if (value === undefined || value === "") continue;
      params.set(key, value);
    }
    const serialized = params.toString();
    if (serialized) url += `?${serialized}`;
  }

  const rawHash = options.hash?.trim();
  if (rawHash) {
    const cleaned = rawHash.replace(/^#+/, "");
    if (cleaned) url += `#${cleaned}`;
  }
  return url;
}

export type DsThemeName = "dark" | "light";

export interface ThemeLocationLike {
  search?: string;
  pathname?: string;
  hash?: string;
}

export interface ThemeHistoryLike {
  replaceState?: (data: unknown, unused: string, url?: string | URL | null) => void;
  state?: unknown;
}

export interface ThemeStorageLike {
  setItem(key: string, value: string): void;
}

export interface ReadThemeFromUrlQueryOptions {
  search?: string;
  location?: ThemeLocationLike | null;
}

export interface ApplyThemeFromUrlQueryOptions extends ReadThemeFromUrlQueryOptions {
  history?: ThemeHistoryLike | null;
  storage?: ThemeStorageLike | null;
}

/**
 * `?theme=dark|light` 쿼리만 순수하게 파싱한다(저장소·히스토리 부수효과 없음).
 */
export function readThemeFromUrlQuery(
  options: ReadThemeFromUrlQueryOptions = {},
): DsThemeName | null {
  const win = typeof window !== "undefined" ? window : undefined;
  const location =
    options.location !== undefined
      ? options.location
      : options.search !== undefined
        ? null
        : win?.location ?? null;
  const search = options.search ?? location?.search ?? "";
  if (!search && !location) return null;

  const searchBody = search.startsWith("?") ? search.slice(1) : search;
  const params = new URLSearchParams(searchBody);
  const rawTheme = params.get("theme");
  return rawTheme === "dark" || rawTheme === "light" ? rawTheme : null;
}

/**
 * `?theme=dark|light` 쿼리를 읽어 ds-theme 에 저장하고 URL 에서 theme 만 제거한다.
 * 다른 쿼리와 `#hash` 는 반드시 보존한다. 브라우저/히스토리 부재 환경에서는 안전한 no-op.
 */
export function applyThemeFromUrlQuery(
  options: ApplyThemeFromUrlQueryOptions = {},
): DsThemeName | null {
  const win = typeof window !== "undefined" ? window : undefined;
  const location =
    options.location !== undefined
      ? options.location
      : options.search !== undefined
        ? null
        : win?.location ?? null;
  const search = options.search ?? location?.search ?? "";
  const theme = readThemeFromUrlQuery({ search, location });
  if (!theme) return null;

  const storage = options.storage !== undefined ? options.storage : win?.localStorage;
  try {
    storage?.setItem("ds-theme", theme);
  } catch {
    // 저장소 차단 시에도 현재 문서의 메모리 테마는 계속 적용한다.
  }

  const searchBody = search.startsWith("?") ? search.slice(1) : search;
  const remaining = new URLSearchParams(searchBody);
  remaining.delete("theme");
  const nextSearchBody = remaining.toString();
  const nextSearch = nextSearchBody ? `?${nextSearchBody}` : "";
  const pathname = location?.pathname ?? "";
  const hash = location?.hash ?? "";
  const nextUrl = `${pathname}${nextSearch}${hash}`;
  const historyLike = options.history !== undefined ? options.history : win?.history;
  try {
    if (historyLike?.replaceState) {
      historyLike.replaceState(historyLike.state ?? null, "", nextUrl || undefined);
    }
  } catch {
    // history 접근이 막혀도 테마 적용 자체는 유지한다.
  }
  return theme;
}

export const MAX_STRATEGY_HANDOFF_BYTES = 256 * 1024;

const BASE64URL_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const BASE64URL_LOOKUP: Record<string, number> = Object.fromEntries(
  Array.from(BASE64URL_ALPHABET, (char, index) => [char, index]),
);

function encodeBase64Url(bytes: Uint8Array): string {
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const b0 = bytes[i];
    const has1 = i + 1 < bytes.length;
    const has2 = i + 2 < bytes.length;
    const b1 = has1 ? bytes[i + 1] : 0;
    const b2 = has2 ? bytes[i + 2] : 0;
    out += BASE64URL_ALPHABET[b0 >> 2];
    out += BASE64URL_ALPHABET[((b0 & 0x03) << 4) | (b1 >> 4)];
    if (has1) out += BASE64URL_ALPHABET[((b1 & 0x0f) << 2) | (b2 >> 6)];
    if (has2) out += BASE64URL_ALPHABET[b2 & 0x3f];
  }
  return out;
}

function decodeBase64Url(value: string): Uint8Array | null {
  if (!value || !/^[A-Za-z0-9_-]+$/.test(value)) return null;
  if (value.length % 4 === 1) return null;
  const bytes: number[] = [];
  let buffer = 0;
  let bits = 0;
  for (const char of value) {
    const digit = BASE64URL_LOOKUP[char];
    if (digit === undefined) return null;
    buffer = (buffer << 6) | digit;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes.push((buffer >> bits) & 0xff);
      buffer &= (1 << bits) - 1;
    }
  }
  return new Uint8Array(bytes);
}

/** YAML 문자열을 `#bt_yaml=<base64url>` 핸드오프 해시로 인코딩한다. */
export function encodeStrategyHandoffHash(yaml: string): string {
  const bytes = new TextEncoder().encode(yaml);
  return `#bt_yaml=${encodeBase64Url(bytes)}`;
}

export type StrategyHandoffDecodeResult =
  | { ok: true; yaml: string }
  | { ok: false; error: string };

const HANDOFF_KEYS = ["bt_yaml", "bt_import_yaml"] as const;

/**
 * `#bt_yaml=<base64url>` 또는 `#bt_import_yaml=<base64url>` 를 디코딩한다.
 * 키가 없으면 null, 키가 있으나 형식·크기·빈 값 검증 실패 시 fail-closed 에러를 반환한다.
 */
export function decodeStrategyHandoffHash(
  hash: string | null | undefined,
): StrategyHandoffDecodeResult | null {
  if (typeof hash !== "string" || !hash) return null;
  const body = hash.replace(/^#/, "");
  let value: string | null = null;
  for (const part of body.split("&")) {
    const eq = part.indexOf("=");
    const key = eq === -1 ? part : part.slice(0, eq);
    if ((HANDOFF_KEYS as readonly string[]).includes(key)) {
      value = eq === -1 ? "" : part.slice(eq + 1);
      break;
    }
  }
  if (value === null) return null;
  if (!value) return { ok: false, error: "전달된 전략 YAML이 비어 있습니다." };
  if (value.length > Math.ceil((MAX_STRATEGY_HANDOFF_BYTES * 4) / 3) + 4) {
    return { ok: false, error: "전달된 전략 YAML이 최대 크기(256 KiB)를 초과했습니다." };
  }
  if (!/^[A-Za-z0-9_-]+$/.test(value)) {
    return { ok: false, error: "전달된 전략 YAML 인코딩(base64url)이 올바르지 않습니다." };
  }
  const bytes = decodeBase64Url(value);
  if (!bytes) {
    return { ok: false, error: "전달된 전략 YAML 인코딩(base64url)이 올바르지 않습니다." };
  }
  if (bytes.byteLength > MAX_STRATEGY_HANDOFF_BYTES) {
    return { ok: false, error: "전달된 전략 YAML이 최대 크기(256 KiB)를 초과했습니다." };
  }
  let yaml: string;
  try {
    yaml = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return { ok: false, error: "전달된 전략 YAML을 UTF-8로 해석하지 못했습니다." };
  }
  if (!yaml.trim()) return { ok: false, error: "전달된 전략 YAML이 비어 있습니다." };
  return { ok: true, yaml };
}
