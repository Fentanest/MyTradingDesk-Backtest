"use client";

/* eslint-disable @next/next/no-html-link-for-pages -- 전역 레일은 Next basePath를 넘으므로 문서 탐색이 계약이다. */

/**
 * P5 전역 아이콘 레일.
 *
 * 결론: 화면 목록·공개 URL은 `services.ts`의 `GLOBAL_NAVIGATION`만 소비하고,
 * desktop에서는 세로 레일, mobile에서는 본문 위 가로 레일로 같은 DOM을
 * 재배치한다. 별도 보드 sidebar/하단 메뉴는 화면 목록이 다시 갈라지므로
 * 기각했고, 레일을 프레임의 독립 flex sibling으로 둔다. 모바일 active 링크는
 * callback ref에서 가로 viewport 안으로 당긴다.
 *
 * 데스크의 5Hz 데이터나 세션 store를 구독하지 않는다. `current`만 받는 memo
 * 경계라 시세 본문이 리렌더되어도 레일은 다시 그려지지 않는다. `footer`는 셸이
 * 모듈 상수로 넘기는 고정 요소(로그아웃 메뉴)라 memo 경계를 깨지 않는다.
 */

import { memo, useSyncExternalStore, type MouseEvent, type ReactNode } from "react";
import {
  Activity,
  BarChart3,
  Bot,
  Database,
  Globe2,
  Landmark,
  LayoutGrid,
  LineChart,
  ListPlus,
  Radar,
  Settings,
  ShieldAlert,
  Sparkles,
  Users,
} from "../ui/icons";
import type { MarketId, ThemeName } from "../design/tokens";
import { getDsThemeSnapshot } from "../hooks/use-ds-theme";
import {
  GLOBAL_NAVIGATION,
  backtestUrl,
  type GlobalNavigationIcon,
  type GlobalNavigationId,
} from "./services";

const ICONS = {
  desk: BarChart3,
  globe: Globe2,
  chart: LineChart,
  users: Users,
  landmark: Landmark,
  list: ListPlus,
  database: Database,
  activity: Activity,
  settings: Settings,
  sparkles: Sparkles,
  layout: LayoutGrid,
  bot: Bot,
  radar: Radar,
  shield: ShieldAlert,
} satisfies Record<GlobalNavigationIcon, typeof BarChart3>;

const subscribeNone = () => () => {};

export const GlobalNavRail = memo(function GlobalNavRail({
  current,
  theme,
  onNavigate,
  footer,
}: {
  current: GlobalNavigationId;
  /** 현재 테마가 바뀌면 백테스트 교차 링크의 ?theme= 쿼리도 즉시 갱신한다. */
  theme?: ThemeName;
  /** 열린 상세 시트의 history 표식을 목적지로 교체한 뒤 이동한다. */
  onNavigate?: (navigate: () => void) => void;
  /** 레일 끝 고정 영역. 셸이 모듈 상수로 넘긴다. */
  footer?: ReactNode;
}) {
  const mounted = useSyncExternalStore(subscribeNone, () => true, () => false);
  const observeOverflow = (items: HTMLDivElement | null) => {
    if (!items) return;
    const rail = items.parentElement;
    const hint = rail?.querySelector(".ds-global-rail-scroll-hint");
    const measure = () => {
      const overflow = items.scrollWidth > items.clientWidth;
      rail?.setAttribute("data-overflow", String(overflow));
      hint?.setAttribute("aria-hidden", String(!overflow));
    };
    const observer = new ResizeObserver(measure);
    observer.observe(items);
    measure();
    return () => observer.disconnect();
  };

  const handleNavigation = (
    event: MouseEvent<HTMLAnchorElement>,
    href: string,
  ) => {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    ) {
      return;
    }
    event.preventDefault();
    const navigate = () => window.location.assign(href);
    if (onNavigate) onNavigate(navigate);
    else navigate();
  };

  const revealActiveOnMobile = (node: HTMLAnchorElement | null) => {
    if (!node || !window.matchMedia("(max-width: 900px)").matches) return;
    window.requestAnimationFrame(() => {
      node.scrollIntoView({ block: "nearest", inline: "center" });
    });
  };

  return (
    <nav
      className="ds-global-rail"
      aria-label="전역 주요 화면"
      data-testid="global-nav-rail"
      data-overflow="false"
    >
      <a
        href="/"
        className="ds-global-rail-home"
        aria-label="통합 입구"
        title="통합 입구"
        onClick={(event) => handleNavigation(event, "/")}
      >
        <LayoutGrid className="ds-icon ds-icon--lg" aria-hidden="true" />
        <span aria-hidden="true">MTD</span>
      </a>
      <div className="ds-global-rail-items" ref={observeOverflow}>
        {GLOBAL_NAVIGATION.map((item) => {
          const Icon = ICONS[item.icon];
          const active = item.id === current;
          // 백테스트 주소는 브라우저 호스트에서 유도하므로 hydration 전엔 서버와 같은 값을 쓴다.
          // 마운트 후에는 현재 테마를 ?theme= 로 전달해 BT 첫 화면 테마를 맞춘다.
          const resolvedTheme = theme ?? getDsThemeSnapshot();
          const href =
            item.id === "backtest"
              ? backtestUrl(
                  mounted,
                  mounted ? { query: { theme: resolvedTheme } } : undefined,
                )
              : item.path;
          return (
            <a
              key={item.id}
              href={href}
              ref={active ? revealActiveOnMobile : undefined}
              onClick={(event) => {
                const targetHref =
                  item.id === "backtest"
                    ? backtestUrl(true, { query: { theme: getDsThemeSnapshot() } })
                    : href;
                handleNavigation(event, targetHref);
              }}
              className={`ds-global-rail-link${active ? " is-active" : ""}${item.danger ? " is-danger" : ""}`}
              aria-label={item.label}
              aria-current={active ? "page" : undefined}
              title={`${item.label} — ${item.description}`}
              data-nav-id={item.id}
            >
              <Icon className="ds-icon ds-icon--md" aria-hidden="true" />
              <span>{item.shortLabel}</span>
            </a>
          );
        })}
      </div>
      <span className="ds-global-rail-scroll-hint" aria-hidden="true" role="img" aria-label="메뉴를 좌우로 밀어 보세요" title="메뉴를 좌우로 밀어 보세요">↔</span>
      {footer ? <div className="ds-global-rail-footer">{footer}</div> : null}
    </nav>
  );
});

export function GlobalNavFrame({
  current,
  theme,
  market,
  children,
  onNavigate,
  footer,
}: {
  current: GlobalNavigationId;
  theme: ThemeName;
  market: MarketId;
  children: ReactNode;
  onNavigate?: (navigate: () => void) => void;
  footer?: ReactNode;
}) {
  return (
    <div
      className="ds-root ds-global-frame"
      data-theme={theme}
      data-market={market}
    >
      <GlobalNavRail current={current} theme={theme} onNavigate={onNavigate} footer={footer} />
      <div className="ds-global-content" data-testid="global-nav-content">
        {children}
      </div>
    </div>
  );
}
