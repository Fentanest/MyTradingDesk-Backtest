/**
 * 서비스 레지스트리 — 단일 포트(web-gateway) 아래 경로 라우팅의 단일 진실.
 *
 * 종전에는 2999·3000·3001·3002·3003·3004 로 포트를 나눠 서빙했다. 서비스가
 * 늘 때마다 포트를 하나씩 더 열어야 했고, 사용자는 어느 포트가 무엇인지
 * 외워야 했다. 이제 `web-gateway` 한 포트 아래 `/trading`, `/watch-live`처럼
 * 경로로 가른다.
 *
 * 이 파일이 갈라지면 라우팅이 조용히 어긋난다. 세 곳이 같은 값을 봐야 한다:
 *   1. `apps/web-gateway/nginx.conf`      — 실제 프록시 경로
 *   2. `apps/web-gateway/html/index.html` — 입구 페이지 카드
 *   3. 각 Next 앱의 전역 네비 레일        — 이 모듈을 직접 import
 * nginx/입구 페이지는 TS 를 못 읽으므로 값을 손으로 맞춘다. 바꿀 때 셋 다 본다.
 *
 * P5 결론: 서비스(basePath)와 최상위 화면(page)은 다른 계층이다. `SERVICES`는
 * 프록시 경계를, `GLOBAL_NAVIGATION`은 사용자가 들어갈 화면을 소유한다. 새
 * 최상위 화면은 후자에 등재하고 desktop/mobile Playwright route 표에도 넣는다.
 * 화면마다 링크 배열을 따로 만드는 방식은 캔들스토어가 middleware 허용목록과
 * 메뉴에서 빠졌던 원인이므로 전역 레일에서는 기각한다.
 */

import { resolvePeerServiceUrl } from "../utils/service-links";

export type ServiceId =
  | "builder"
  | "trading"
  | "agents"
  | "watch-dry"
  | "watch-live";

export type ServiceEntry = {
  id: ServiceId;
  /** 게이트웨이 기준 공개 경로. 논리 화면은 하나의 Next basePath를 공유할 수 있다. */
  path: string;
  label: string;
  description: string;
  /** 실계좌 주문이 나가는 워크스페이스는 눈에 띄게 구분한다. */
  danger?: boolean;
};

export type GlobalNavigationId =
  | "market-kr"
  | "market-us"
  | "market-indices"
  | "market-investors"
  | "market-watchlist"
  | "system-status"
  | "portfolio"
  | "settings"
  | "builder"
  | "backtest"
  | "agents"
  | "watch-dry"
  | "watch-live";

export type GlobalNavigationIcon =
  | "desk"
  | "globe"
  | "chart"
  | "users"
  | "landmark"
  | "list"
  | "database"
  | "activity"
  | "settings"
  | "sparkles"
  | "layout"
  | "bot"
  | "radar"
  | "shield";

/**
 * 백테스트는 별도 프로젝트라 게이트웨이 밖 주소다. `NEXT_PUBLIC_BACKTEST_URL` 이
 * 있으면 그 값(죽은 :8443 은 무시), 없으면 지금 접속한 호스트명 + 8081 + `/backtest/` 로 유도한다.
 * 서버 렌더·hydration 첫 렌더는 `derive=false` 로 호출해 `/backtest/` 상대 경로를 쓰고,
 * 마운트 뒤 `derive=true`(기본: 브라우저면 true)로 호스트 유도 주소를 반영한다.
 */
export interface BacktestUrlOptions {
  path?: string;
  query?: Record<string, string | undefined>;
  hash?: string;
}

export function backtestUrl(
  derive: boolean = typeof window !== "undefined",
  options: BacktestUrlOptions = {},
): string {
  return resolvePeerServiceUrl({
    target: "backtest",
    path: options.path,
    query: options.query,
    hash: options.hash,
    envOverride: process.env.NEXT_PUBLIC_BACKTEST_URL,
    currentLocation: derive && typeof window !== "undefined" ? window.location : null,
  });
}

export type GlobalNavigationEntry = {
  id: GlobalNavigationId;
  /** web-gateway 기준 공개 경로. 레일은 basePath 경계를 넘어가므로 이 값을 쓴다. */
  path: string;
  /** 해당 Next 앱 안에서 `usePathname`/shell active가 표현하는 경로. */
  appPath: string;
  service: ServiceId;
  label: string;
  shortLabel: string;
  description: string;
  icon: GlobalNavigationIcon;
  danger?: boolean;
};

export const SERVICES: ServiceEntry[] = [
  {
    id: "builder",
    path: "/trading/builder",
    label: "전략 가져오기",
    description: "백테스트에서 만든 전략 YAML 가져오기",
  },
  {
    id: "trading",
    path: "/trading",
    label: "시세 · 주문 데스크",
    description: "국내 주식/미국 주식 실시간 시세, 호가, 주문",
  },
  {
    id: "agents",
    path: "/trading/markets/agents",
    label: "AI 분석",
    description: "여러 AI 분석가의 종목 분석과 보고서",
  },
  {
    id: "watch-dry",
    path: "/trading/watch-bot",
    label: "워치봇 (모의)",
    description: "자동매매 감시 워크스페이스 — 모의 주문",
  },
  {
    id: "watch-live",
    path: "/watch-live",
    label: "워치봇 (실전)",
    description: "자동매매 감시 워크스페이스 — 실주문",
    danger: true,
  },
];

export const SERVICE_BY_ID: Record<ServiceId, ServiceEntry> = Object.fromEntries(
  SERVICES.map((s) => [s.id, s]),
) as Record<ServiceId, ServiceEntry>;

/**
 * 전역 레일 페이지 등재 정본.
 *
 * 순서가 곧 desktop 세로 레일/mobile 가로 레일의 표시 순서다. 실주문 화면은
 * 모의 워치봇과 별도 항목이며 `danger` 표면을 잃지 않는다.
 */
export const GLOBAL_NAVIGATION: GlobalNavigationEntry[] = [
  {
    id: "market-kr",
    path: "/trading/markets",
    appPath: "/markets",
    service: "trading",
    label: "국내 주식 데스크",
    shortLabel: "국내 주식",
    description: "국내 주식 시세·호가·주문 데스크",
    icon: "desk",
  },
  {
    id: "market-us",
    path: "/trading/markets/overseas-stock",
    appPath: "/markets/overseas-stock",
    service: "trading",
    label: "미국 주식 데스크",
    shortLabel: "미국 주식",
    description: "미국 주식 시세·호가·주문 데스크",
    icon: "globe",
  },
  {
    id: "market-indices",
    path: "/trading/markets/indices",
    appPath: "/markets/indices",
    service: "trading",
    label: "지수",
    shortLabel: "지수",
    description: "국내·해외 지수 워크벤치",
    icon: "chart",
  },
  {
    id: "market-investors",
    path: "/trading/markets/investor-aggregates",
    appPath: "/markets/investor-aggregates",
    service: "trading",
    label: "투자자 집계",
    shortLabel: "수급",
    description: "시장별 투자자 수급 집계",
    icon: "users",
  },
  {
    id: "market-watchlist",
    path: "/trading/markets/watchlist",
    appPath: "/markets/watchlist",
    service: "trading",
    label: "구독 설정",
    shortLabel: "구독",
    description: "데스크 관심종목 구독 관리",
    icon: "list",
  },
  {
    id: "system-status",
    path: "/trading/system/status",
    appPath: "/system/status",
    service: "trading",
    label: "시스템 현황",
    shortLabel: "상태",
    description: "서비스·시세·계좌 연결 상태",
    icon: "activity",
  },
  {
    id: "portfolio",
    path: "/trading/portfolio",
    appPath: "/portfolio",
    service: "trading",
    label: "보유종목·수익률",
    shortLabel: "포트",
    description: "전 계좌 보유종목 실시간 평가와 일별 TWR",
    icon: "chart",
  },
  {
    id: "settings",
    path: "/trading/settings",
    appPath: "/settings",
    service: "trading",
    label: "수수료·세금 설정",
    shortLabel: "설정",
    description: "계좌별 수수료·세금 설정",
    icon: "settings",
  },
  {
    id: "builder",
    path: "/trading/builder",
    appPath: "/builder",
    service: "builder",
    label: "전략 가져오기",
    shortLabel: "가져오기",
    description: "전략 YAML 가져오기와 실행",
    icon: "sparkles",
  },
  {
    id: "backtest",
    get path() {
      return backtestUrl();
    },
    appPath: "/backtest",
    service: "trading",
    label: "백테스트",
    shortLabel: "백테스트",
    description: "과거 시세로 전략 성과 검증",
    icon: "chart",
  },
  {
    id: "agents",
    path: "/trading/markets/agents",
    appPath: "/markets/agents",
    service: "agents",
    label: "AI 분석",
    shortLabel: "AI",
    description: "여러 AI 분석가의 종목 분석과 보고서",
    icon: "bot",
  },
  {
    id: "watch-dry",
    path: "/trading/watch-bot",
    appPath: "/watch-bot",
    service: "watch-dry",
    label: "워치봇 모의",
    shortLabel: "모의",
    description: "주문을 보내지 않는 모의 자동매매 감시",
    icon: "radar",
  },
  {
    id: "watch-live",
    path: "/watch-live/watch-bot",
    appPath: "/watch-bot",
    service: "watch-live",
    label: "워치봇 실전",
    shortLabel: "실전",
    description: "실계좌 자동매매 감시",
    icon: "shield",
    danger: true,
  },
];

export const GLOBAL_NAVIGATION_BY_ID: Record<
  GlobalNavigationId,
  GlobalNavigationEntry
> = Object.fromEntries(GLOBAL_NAVIGATION.map((item) => [item.id, item])) as Record<
  GlobalNavigationId,
  GlobalNavigationEntry
>;

/**
 * 현재 앱의 basePath. Next `basePath` 와 같은 값을 빌드 시 심는다.
 * 게이트웨이를 안 거치는 개발 실행에서는 빈 문자열이라 기존과 동일하게 돈다.
 */
export function currentBasePath(): string {
  return process.env.NEXT_PUBLIC_BASE_PATH || "";
}

/** basePath 를 벗어나 다른 서비스로 갈 때 쓰는 절대 경로. */
export function serviceHref(id: ServiceId): string {
  return SERVICE_BY_ID[id].path || "/";
}

/** 입구 페이지. */
export const HOME_HREF = "/";

/**
 * 지금 보고 있는 논리 서비스. 통합 workspace는 pathname까지 함께 분류한다.
 * 게이트웨이를 안 거치면 basePath 가 비어 `null` 이고, 그때는 전환 메뉴를
 * 감춘다 — 그 경로들이 실제로 존재하지 않기 때문이다.
 */
export function currentServiceId(pathname = ""): ServiceId | null {
  const base = currentBasePath();
  if (!base) return null;
  if (base === "/trading") {
    if (pathname === "/builder" || pathname.startsWith("/builder/")) {
      return "builder";
    }
    if (pathname === "/watch-bot" || pathname.startsWith("/watch-bot/")) {
      return "watch-dry";
    }
    if (
      pathname === "/markets/agents" ||
      pathname.startsWith("/markets/agents/")
    ) {
      return "agents";
    }
    return "trading";
  }
  return SERVICES.find((s) => s.path === base)?.id ?? null;
}

function pathMatches(pathname: string, registeredPath: string): boolean {
  return pathname === registeredPath || pathname.startsWith(`${registeredPath}/`);
}

/** shell이 넘긴 앱 내부 경로를 전역 페이지 등재 id로 바꾼다. */
export function currentGlobalNavigationId(
  pathname: string,
): GlobalNavigationId | null {
  const service = currentServiceId(pathname);
  const candidates = GLOBAL_NAVIGATION
    .filter((item) => service === null || item.service === service)
    .filter((item) => pathMatches(pathname, item.appPath))
    .sort((left, right) => right.appPath.length - left.appPath.length);
  return candidates[0]?.id ?? null;
}
