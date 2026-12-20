"use client";

/** SPLIT-P5G: 캔들 프로젝트의 거래 화면을 탐색한다.
 * 기존 ds 셸·공용 테마·단일 main 스크롤 소유권을 보존한다.
 * WTS 전역 레일과 브로커 인증 설정은 이 프로젝트 화면에서 제외한다.
 */

import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { Database, LayoutGrid, Moon, Play, Sun } from "@/generated/frontend-shared/ui/icons";
import { getUnhandledCount } from "@/lib/api/provider-bad-rows";
import { formatMobileBadgeCount } from "@/lib/mobile-nav-badge";
import { useDsTheme } from "@/generated/frontend-shared/hooks/use-ds-theme";

const NAV_ITEMS = [
  { href: "/backtest", label: "백테스트", icon: Play },
  { href: "/strategies", label: "전략 편집기", icon: LayoutGrid },
  { href: "/collection-targets", label: "봉 수집 설정", icon: Database },
  { href: "/markets/candle-store", label: "수집 현황", icon: Database },
  { href: "/markets/candle-reimport", label: "이력 다시 적재", icon: Database },
  { href: "/provider-bad-rows", label: "잘못된 봉 처리", icon: Database },
] as const;

const subscribeNever = () => () => {};
function getWtsUrl() {
  return process.env.NEXT_PUBLIC_WTS_URL || `${window.location.protocol}//${window.location.hostname}:8080`;
}

export function BacktesterShell({ children }: { children: ReactNode }) {
  const [theme, toggleTheme] = useDsTheme();
  const pathname = usePathname();
  const strategiesPage = pathname.endsWith("/strategies");
  const reimportPage = pathname.endsWith("/markets/candle-reimport");
  const candlePage = pathname.endsWith("/markets/candle-store");
  const targetsPage = pathname.endsWith("/collection-targets");
  const badRowsPage = pathname.endsWith("/provider-bad-rows");
  // 빌드 값(NEXT_PUBLIC_WTS_URL)이 없으면 현재 접속 호스트의 WTS 게이트웨이(8080)로 유도한다.
  const wtsUrl = useSyncExternalStore(subscribeNever, getWtsUrl, () => process.env.NEXT_PUBLIC_WTS_URL || "");
  const [unhandled, setUnhandled] = useState<number | undefined>();
  const activeItemRef = useRef<HTMLAnchorElement | null>(null);
  useEffect(() => {
    let active = true; let timer: ReturnType<typeof setTimeout>;
    const load = async () => {
      if (document.visibilityState === "visible") { const n = await getUnhandledCount(); if (active) setUnhandled(n); }
      if (active) timer = setTimeout(load, 60000);
    };
    void load();
    return () => { active = false; clearTimeout(timer); };
  }, []);
  const badge = (href: string) => href === "/provider-bad-rows" && unhandled ? <span className="ds-badge ds-badge--warning" aria-label={`미처리 ${unhandled}건`}>{unhandled}</span> : null;
  const activeHref = strategiesPage ? "/strategies" : reimportPage ? "/markets/candle-reimport" : badRowsPage ? "/provider-bad-rows" : targetsPage ? "/collection-targets" : candlePage ? "/markets/candle-store" : "/backtest";
  useEffect(() => {
    // 360px 미만 좁은 화면에서도 활성 탭이 보이도록 안전하게 맞춘다.
    activeItemRef.current?.scrollIntoView({ inline: "nearest", block: "nearest" });
  }, [activeHref]);

  return (
    <div className="ds-root ds-global-frame" data-theme={theme} data-market="kr">
      <div className="ds-global-content">
      <div className="ds-root ds-shell ds-backtester-shell" style={{ height: "100%" }}>
        <aside
          className="ds-sidebar ds-backtester-sidebar"
          aria-label="백테스터 탐색"
        >
        <Link href="/backtest" className="ds-sidebar-brand">
          <LayoutGrid className="ds-icon ds-icon--md ds-primary-icon" />
          <span>MTD Backtest</span>
        </Link>
        <div className="ds-sidebar-group">분석</div>
        {NAV_ITEMS.map((item) => {
          const active = item.href === activeHref;
          return (
            <Link
              key={item.href}
              href={item.href}
              className={`ds-nav-row ${active ? "ds-nav-row--active" : ""}`}
              aria-current={active ? "page" : undefined}
            >
              <item.icon className="ds-icon ds-icon--md" />
              {item.label}{badge(item.href)}
            </Link>
          );
        })}
        <div className="ds-backtester-sidebar-note">
          <span className="ds-eyebrow">백테스트 안내</span>
          <strong>실행 전 확인</strong>
          <span>
            종목·기간·거래 비용을 확인한 후 실행하세요.
          </span>
        </div>
      </aside>

      <div className="ds-main">
        <header className="ds-topbar ds-backtester-topbar">
          <div className="ds-backtester-mobile-brand">
            <LayoutGrid className="ds-icon ds-icon--md ds-primary-icon" />
            <strong>MTD Backtest</strong>
          </div>
          <span className="ds-topbar-title">{strategiesPage ? "전략 편집기" : reimportPage ? "이력 다시 적재" : badRowsPage ? "잘못된 봉 처리" : targetsPage ? "봉 수집 설정" : candlePage ? "수집 현황" : "백테스트 워크벤치"}</span>
          <span className="ds-badge ds-badge--muted">{targetsPage || candlePage || badRowsPage || reimportPage ? "캔들 데이터" : "백테스트"}</span>
          <div className="ds-topbar-spacer" />
          <a href={wtsUrl} className="ds-btn ds-btn--secondary ds-btn--sm">WTS로 돌아가기</a>
          <button
            className="ds-icon-btn"
            onClick={toggleTheme}
            aria-label="테마 전환"
          >
            {theme === "light" ? (
              <Moon className="ds-icon ds-icon--sm" />
            ) : (
              <Sun className="ds-icon ds-icon--sm" />
            )}
          </button>
        </header>

        <main className="ds-backtester-main">{children}</main>
        <footer className="ds-backtester-footer">
          투자에는 원금 손실 위험이 있으며 과거 성과는 미래 성과를 보장하지
          않습니다.
        </footer>
      </div>

      <nav className="ds-backtester-mobile-nav ds-m-nav" aria-label="모바일 주요 탐색">
        {NAV_ITEMS.map(item => {
          const active = item.href === activeHref;
          return <Link key={item.href} href={item.href} ref={active ? activeItemRef : undefined}
            className={`ds-backtester-mobile-nav-item ds-m-nav-item${active ? " is-active" : ""}`}
            aria-current={active ? "page" : undefined}>
            <span style={{ position: "relative", display: "inline-flex" }}>
              <item.icon className="ds-icon ds-icon--md" />
              {item.href === "/provider-bad-rows" && (unhandled ?? 0) > 0
                ? <span className="ds-badge ds-badge--warning ds-backtester-mobile-nav-badge" style={{ position: "absolute", top: -7, right: -12 }} aria-label={`미처리 ${unhandled}건`}>{formatMobileBadgeCount(unhandled ?? 0)}</span>
                : null}
            </span>
            <span>{item.label}</span>
          </Link>;
        })}
      </nav>
      </div>
      </div>
    </div>
  );
}
