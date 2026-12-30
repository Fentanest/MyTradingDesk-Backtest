import type { CSSProperties } from "react";
import type { Metadata, Viewport } from "next";
import "./globals.css";
// 캔들 관리와 백테스터는 기존 디자인 토큰/프리미티브를 공유한다.
import "@/generated/frontend-shared/design/tokens.css";
import "@/generated/frontend-shared/design/primitives.css";
import "@/generated/frontend-shared/design/strategy-flow-editor.css";
import { BacktesterShell } from "@/components/layout";
import { VIEWPORT_THEME_COLORS } from "@/generated/frontend-shared/design/tokens";

// F-4: 탭 제목은 통합 제품명을 소유자로 둔다. 특정 브로커 이름을 앱명에
// 재사용하면 멀티 브로커 기능 표기와 제품 브랜딩이 다시 섞이므로 기각한다.
const BACKTEST_APP_TITLE = "MyTradingDesk Backtest";

// N13 R5: 검증·운영 빌드가 Google Fonts 가용성에 의존하지 않도록 workspace와
// 같은 시스템 fallback stack을 쓴다. next/font/google의 빌드 시 원격 조회와
// 검증자 전용 mock response로 성공시키는 경로는 오프라인 후보 계약을 숨겨 기각한다.
const fallbackFontVars = {
  "--font-geist-sans": "'Pretendard Variable', 'Pretendard', 'Noto Sans KR', 'Apple SD Gothic Neo', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif",
  "--font-geist-mono": "'SFMono-Regular', 'JetBrains Mono', Menlo, Monaco, Consolas, 'Liberation Mono', monospace",
} as CSSProperties;

export const metadata: Metadata = {
  title: BACKTEST_APP_TITLE,
  description: "MyTradingDesk 백테스트 워크벤치",
  icons: {
    icon: [
      { url: `${process.env.NEXT_PUBLIC_BASE_PATH || ""}/icon.svg`, type: "image/svg+xml" },
      { url: `${process.env.NEXT_PUBLIC_BASE_PATH || ""}/icon.png`, type: "image/png", sizes: "512x512" },
    ],
    shortcut: `${process.env.NEXT_PUBLIC_BASE_PATH || ""}/favicon.ico?v=bt-20261104`,
  },
};

export const viewport: Viewport = {
  width: "device-width",
  initialScale: 1,
  viewportFit: "cover",
  themeColor: [
    { media: "(prefers-color-scheme: light)", color: VIEWPORT_THEME_COLORS.light },
    { media: "(prefers-color-scheme: dark)", color: VIEWPORT_THEME_COLORS.dark },
  ],
};

const THEME_INIT_SCRIPT = `(function(){try{var p=new URLSearchParams(window.location.search).get("theme");var t=p==="dark"||p==="light"?p:window.localStorage.getItem("ds-theme");if(t==="dark"||t==="light"){document.documentElement.setAttribute("data-theme",t);document.documentElement.style.colorScheme=t;}}catch(e){}})();`;

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <html lang="ko" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: THEME_INIT_SCRIPT }} />
      </head>
      <body className="antialiased min-h-screen" style={fallbackFontVars}>
        <BacktesterShell>{children}</BacktesterShell>
      </body>
    </html>
  );
}
