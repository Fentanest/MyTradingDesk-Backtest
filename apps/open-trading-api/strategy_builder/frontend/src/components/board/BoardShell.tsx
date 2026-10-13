"use client";

/**
 * 보드 셸 — 데스크와 **동급 메뉴**인 독립 보드들의 공용 크롬.
 *
 * 정식 보드(구독 설정·투자자 집계·국민연금·TradingAgents)가 상단바·토큰을
 * 공유한다. 화면 목록은 바깥 `GlobalNavFrame`의 registry 레일 하나만 쓴다.
 * 보드 전용 sidebar와 모바일 하단 메뉴는 목록 누락을 재발시키므로 기각했다.
 *
 * 좁은 화면에서 숨긴 테마 글자에 접근 가능한 이름을 의존하지 않는다.
 * CSS selector로 이름 없는 버튼을 우회하는 테스트 수리는 기각했다.
 *
 * data-market="kr" 고정: 사이드바/상단바 자체는 시장 중립이지만 방향색 토큰
 * 기본값이 필요해 국장 관행(상승 빨강)을 기본으로 둔다 — 미장 콘텐츠 영역은
 * 페이지가 자체 스코프로 반전한다(미장 방향색 결정은 감사 문서 Q9 확정).
 */

import type { ReactNode } from "react";
import Link from "next/link";
import { ArrowLeft, Moon, Sun } from "@/generated/frontend-shared/ui/icons";
import type { ThemeName } from "@/generated/frontend-shared/design/tokens";
import { GlobalNavFrame } from "@/generated/frontend-shared/nav/GlobalNavRail";
import { currentGlobalNavigationId } from "@/generated/frontend-shared/nav/services";

export function BoardShell({
  title,
  subtitle,
  active,
  theme,
  onToggleTheme,
  status,
  children,
  backHref = "/builder",
}: {
  title: string;
  subtitle: string;
  active: string;
  theme: ThemeName;
  onToggleTheme: () => void;
  /** 상단바 우측 상태 칩 — 데이터 출처(실데이터/샘플)와 동기화 시각을 페이지가 넣는다. */
  status?: ReactNode;
  children: ReactNode;
  /** 뒤로가기 목적지. */
  backHref?: string;
}) {
  const globalNavigation = currentGlobalNavigationId(active) ?? "builder";

  return (
    <GlobalNavFrame current={globalNavigation} theme={theme} market="kr">
      {/* 이 두 보드는 국장 데이터라 방향색도 한국 관행을 따른다. */}
      <div
        data-theme={theme}
        data-market="kr"
        className="ds-root ds-board-root"
        style={{ height: "100%", overflow: "hidden" }}
      >
        <div className="ds-shell ds-board-shell" style={{ height: "100%" }}>
          <div className="ds-main">
            <header className="ds-topbar ds-board-topbar">
              <Link href={backHref} className="ds-icon-btn" aria-label="뒤로">
                <ArrowLeft className="ds-icon ds-icon--sm" />
              </Link>
              <span className="ds-topbar-title">{title}</span>
              <span
                className="ds-data-md ds-board-subtitle"
                style={{ color: "var(--ds-ink-muted)" }}
              >
                {subtitle}
              </span>
              <div className="ds-topbar-spacer" />
              {/* 예전엔 정적 "실시간" dot 이 항상 켜져 있었다 — 연결 상태를 속이므로
                  실제 상태는 페이지가 status 로 넣는다. */}
              <span className="ds-board-status">{status}</span>
              <button className="ds-btn ds-btn--utility" onClick={onToggleTheme}
                aria-label={theme === "light" ? "다크 테마로 전환" : "라이트 테마로 전환"}>
                {theme === "light" ? (
                  <Moon className="ds-icon ds-icon--sm" />
                ) : (
                  <Sun className="ds-icon ds-icon--sm" />
                )}
                <span className="ds-board-theme-label">{theme === "light" ? "다크" : "라이트"}</span>
              </button>
            </header>
            <div className="ds-content ds-stack ds-board-content">{children}</div>
          </div>
        </div>
      </div>
    </GlobalNavFrame>
  );
}
