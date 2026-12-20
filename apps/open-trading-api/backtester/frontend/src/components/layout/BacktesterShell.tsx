"use client";

/** SPLIT-P5G: 캔들 프로젝트의 거래 화면을 탐색한다.
 * 기존 ds 셸·공용 테마·단일 main 스크롤 소유권을 보존한다.
 * WTS 전역 레일과 브로커 인증 설정은 이 프로젝트 화면에서 제외한다.
 * Wave 3: 2그룹 사이드바·고유 아이콘·모바일 4탭·자동 운영 세션 연동.
 */

import { useEffect, useRef, useState, useSyncExternalStore, type CSSProperties, type FormEvent, type ReactNode } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import {
  AlertTriangle,
  BarChart3,
  LayoutGrid,
  ListPlus,
  Moon,
  Play,
  RotateCcw,
  Sparkles,
  Sun,
} from "@/generated/frontend-shared/ui/icons";
import { getUnhandledCount } from "@/lib/api/provider-bad-rows";
import { ensureOpsSession, registerOpsPasswordPrompt, submitOpsPassword } from "@/lib/api/ops-session";
import { formatMobileBadgeCount } from "@/lib/mobile-nav-badge";
import { useDsTheme } from "@/generated/frontend-shared/hooks/use-ds-theme";
import "./shell-redesign.css";

const SIDEBAR_GROUPS = [
  {
    label: "전략 · 시뮬레이션",
    items: [
      { href: "/backtest", label: "백테스트", icon: Play },
      { href: "/strategies", label: "전략 만들기", icon: Sparkles },
    ],
  },
  {
    label: "시세 데이터",
    items: [
      { href: "/markets/candle-store", label: "데이터 현황", icon: BarChart3 },
      { href: "/collection-targets", label: "수집 종목 설정", icon: ListPlus },
      { href: "/provider-bad-rows", label: "오류·누락 봉 점검", icon: AlertTriangle },
    ],
  },
] as const;

const AUX_NAV_ITEMS = [
  { href: "/markets/candle-reimport", label: "고급 데이터 정비", icon: RotateCcw },
] as const;

const MOBILE_NAV_ITEMS = [
  { href: "/backtest", label: "백테스트", icon: Play },
  { href: "/strategies", label: "전략", icon: Sparkles },
  { href: "/markets/candle-store", label: "데이터", icon: BarChart3 },
  { href: "/provider-bad-rows", label: "오류 봉", icon: AlertTriangle },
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
  const [passwordOpen, setPasswordOpen] = useState(false);
  const [password, setPassword] = useState("");
  const [passwordError, setPasswordError] = useState("");
  const [passwordBusy, setPasswordBusy] = useState(false);
  const passwordResolve = useRef<((ok: boolean) => void) | null>(null);

  useEffect(() => {
    let active = true; let timer: ReturnType<typeof setTimeout>;
    const load = async () => {
      if (document.visibilityState === "visible") { const n = await getUnhandledCount(); if (active) setUnhandled(n); }
      if (active) timer = setTimeout(load, 60000);
    };
    void load();
    return () => { active = false; clearTimeout(timer); };
  }, []);

  useEffect(() => {
    void ensureOpsSession().catch(() => undefined);
    const unregister = registerOpsPasswordPrompt(() => new Promise<boolean>(resolve => {
      passwordResolve.current = resolve;
      setPassword("");
      setPasswordError("");
      setPasswordOpen(true);
    }));
    return () => {
      unregister();
      passwordResolve.current?.(false);
      passwordResolve.current = null;
    };
  }, []);

  const activeHref = strategiesPage ? "/strategies" : reimportPage ? "/markets/candle-reimport" : badRowsPage ? "/provider-bad-rows" : targetsPage ? "/collection-targets" : candlePage ? "/markets/candle-store" : "/backtest";
  const title = strategiesPage ? "전략 만들기" : reimportPage ? "데이터 다시 받기" : badRowsPage ? "오류·누락 봉 점검" : targetsPage ? "수집 종목 설정" : candlePage ? "데이터 현황" : "백테스트 워크벤치";
  const topbarBadge = targetsPage || candlePage || badRowsPage || reimportPage ? "시세 데이터" : "전략 · 시뮬레이션";
  useEffect(() => {
    // 360px 미만 좁은 화면에서도 활성 탭이 보이도록 안전하게 맞춘다.
    activeItemRef.current?.scrollIntoView({ inline: "nearest", block: "nearest" });
  }, [activeHref]);

  async function submitPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (passwordBusy) return;
    setPasswordBusy(true);
    setPasswordError("");
    try {
      await submitOpsPassword(password);
      setPasswordOpen(false);
      setPassword("");
      passwordResolve.current?.(true);
      passwordResolve.current = null;
    } catch (cause) {
      setPasswordError(cause instanceof Error && cause.message ? cause.message : "관리 비밀번호를 확인하지 못했습니다. 다시 시도해 주세요.");
    } finally {
      setPasswordBusy(false);
    }
  }

  function cancelPassword() {
    if (passwordBusy) return;
    setPasswordOpen(false);
    setPassword("");
    setPasswordError("");
    passwordResolve.current?.(false);
    passwordResolve.current = null;
  }

  const mutedCountBadge = (className: string, style?: CSSProperties) =>
    unhandled ? (
      <span className={`ds-badge ds-badge--muted ${className}`.trim()} style={style} aria-label={`미처리 ${unhandled}건`}>
        {formatMobileBadgeCount(unhandled)}
      </span>
    ) : null;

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
        {SIDEBAR_GROUPS.map(group => (
          <div key={group.label} className="mr-shell-nav-group">
            <div className="ds-sidebar-group">{group.label}</div>
            {group.items.map(item => {
              const active = item.href === activeHref;
              return (
                <Link
                  key={item.href}
                  href={item.href}
                  className={`ds-nav-row ${active ? "ds-nav-row--active" : ""}`}
                  aria-current={active ? "page" : undefined}
                >
                  <item.icon className="ds-icon ds-icon--md" />
                  <span className="mr-shell-nav-label">{item.label}</span>
                  {item.href === "/provider-bad-rows" ? mutedCountBadge("mr-shell-nav-badge") : null}
                </Link>
              );
            })}
          </div>
        ))}
        <div className="mr-shell-sidebar-aux">
          <div className="mr-shell-sidebar-divider" role="separator" />
          {AUX_NAV_ITEMS.map(item => {
            const active = item.href === activeHref;
            return (
              <Link
                key={item.href}
                href={item.href}
                className={`ds-nav-row mr-shell-aux-link ${active ? "ds-nav-row--active" : ""}`}
                aria-current={active ? "page" : undefined}
              >
                <item.icon className="ds-icon ds-icon--md" />
                <span className="mr-shell-nav-label">{item.label}</span>
              </Link>
            );
          })}
        </div>
      </aside>

      <div className="ds-main">
        <header className="ds-topbar ds-backtester-topbar">
          <div className="ds-backtester-mobile-brand">
            <LayoutGrid className="ds-icon ds-icon--md ds-primary-icon" />
            <strong>MTD Backtest</strong>
          </div>
          <span className="ds-topbar-title">{title}</span>
          <span className="ds-badge ds-badge--muted">{topbarBadge}</span>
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

        <main className="ds-backtester-main">
          {children}
          <footer className="mr-shell-disclaimer ds-backtester-footer--inline">
            투자에는 원금 손실 위험이 있으며 과거 성과는 미래 성과를 보장하지
            않습니다.
          </footer>
        </main>
      </div>

      <nav className="ds-backtester-mobile-nav ds-m-nav" aria-label="모바일 주요 탐색">
        {MOBILE_NAV_ITEMS.map(item => {
          const active = item.href === activeHref;
          return <Link key={item.href} href={item.href} ref={active ? activeItemRef : undefined}
            className={`ds-backtester-mobile-nav-item ds-m-nav-item${active ? " is-active" : ""}`}
            aria-current={active ? "page" : undefined}>
            <span style={{ position: "relative", display: "inline-flex" }}>
              <item.icon className="ds-icon ds-icon--md" />
              {item.href === "/provider-bad-rows" && (unhandled ?? 0) > 0
                ? <span className="ds-badge ds-badge--muted ds-backtester-mobile-nav-badge" style={{ position: "absolute", top: -7, right: -12 }} aria-label={`미처리 ${unhandled}건`}>{formatMobileBadgeCount(unhandled ?? 0)}</span>
                : null}
            </span>
            <span>{item.label}</span>
          </Link>;
        })}
      </nav>
      </div>
      </div>
      {passwordOpen ? (
        <div className="mr-session-modal-layer">
          <form
            className="ds-card mr-session-modal"
            role="dialog"
            aria-modal="true"
            aria-label="관리 비밀번호 입력"
            onSubmit={(event) => void submitPassword(event)}
          >
            <h2 className="mr-session-modal-title">관리 비밀번호 입력</h2>
            <p className="mr-session-modal-note">
              이 서버는 관리 비밀번호로 보호되어 있습니다. 한 번 확인하면 이 브라우저 세션 동안 데이터 설정과 재수집을 계속 사용할 수 있습니다.
            </p>
            <label className="ds-stack">관리 비밀번호
              <input
                className="ds-input"
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={event => setPassword(event.target.value)}
                autoFocus
                disabled={passwordBusy}
              />
            </label>
            {passwordError ? <p role="alert" className="ds-negative">{passwordError}</p> : null}
            <div className="mr-session-modal-actions">
              <button type="submit" className="ds-btn ds-btn--primary" disabled={passwordBusy || password.length === 0}>
                {passwordBusy ? "확인 중…" : "확인"}
              </button>
              <button type="button" className="ds-btn ds-btn--secondary" disabled={passwordBusy} onClick={cancelPassword}>
                취소
              </button>
            </div>
          </form>
        </div>
      ) : null}
    </div>
  );
}
