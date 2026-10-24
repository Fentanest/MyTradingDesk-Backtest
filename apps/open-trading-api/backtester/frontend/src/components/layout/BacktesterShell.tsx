"use client";

/** SPLIT-P5G: 캔들 프로젝트의 거래 화면을 탐색한다.
 * 기존 ds 셸·공용 테마·단일 main 스크롤 소유권을 보존한다.
 * WTS 전역 레일과 브로커 인증 설정은 이 프로젝트 화면에서 제외한다.
 */

import { type ReactNode } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { Database, LayoutGrid, Moon, Play, Sun } from "@/generated/frontend-shared/ui/icons";
import { useDsTheme } from "@/generated/frontend-shared/hooks/use-ds-theme";

const NAV_ITEMS = [
  { href: "/backtest", label: "백테스트", icon: Play },
  { href: "/collection-targets", label: "수집 대상", icon: Database },
  { href: "/markets/candle-store", label: "캔들 관리", icon: Database },
] as const;

export function BacktesterShell({ children }: { children: ReactNode }) {
  const [theme, toggleTheme] = useDsTheme();
  const pathname = usePathname();
  const candlePage = pathname.endsWith("/markets/candle-store");
  const targetsPage = pathname.endsWith("/collection-targets");
  const activeHref = targetsPage ? "/collection-targets" : candlePage ? "/markets/candle-store" : "/backtest";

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
              {item.label}
            </Link>
          );
        })}
        <div className="ds-backtester-sidebar-note">
          <span className="ds-eyebrow">EXECUTION ENGINE</span>
          <strong>QuantConnect LEAN</strong>
          <span>
            전략 형식에 따라 Rust 그래프 런타임으로 명시 라우팅됩니다.
          </span>
        </div>
      </aside>

      <div className="ds-main">
        <header className="ds-topbar ds-backtester-topbar">
          <div className="ds-backtester-mobile-brand">
            <LayoutGrid className="ds-icon ds-icon--md ds-primary-icon" />
            <strong>MTD Backtest</strong>
          </div>
          <span className="ds-topbar-title">{targetsPage ? "수집 대상" : candlePage ? "캔들 관리" : "백테스트 워크벤치"}</span>
          <span className="ds-badge ds-badge--muted">{targetsPage || candlePage ? "CANDLE STORE" : "LEAN"}</span>
          <div className="ds-topbar-spacer" />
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

      <nav className="ds-backtester-mobile-nav ds-m-nav" aria-label="모바일 주요 탐색" style={{ gridTemplateColumns: "repeat(3, minmax(0, 1fr))" }}>
        {NAV_ITEMS.map(item => {
          const active = item.href === activeHref;
          return <Link key={item.href} href={item.href}
            className={`ds-backtester-mobile-nav-item ds-m-nav-item${active ? " is-active" : ""}`}
            aria-current={active ? "page" : undefined}>
            <item.icon className="ds-icon ds-icon--md" />
            <span>{item.label}</span>
          </Link>;
        })}
      </nav>
      </div>
      </div>
    </div>
  );
}
