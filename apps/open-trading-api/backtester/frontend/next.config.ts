import type { NextConfig } from "next";

const apiProxyTarget =
  process.env.API_GATEWAY_PROXY_TARGET || "http://127.0.0.1:2997";

/**
 * 단일 포트(web-gateway) 아래 `/builder`, `/trading` 처럼 경로로 갈라 서빙한다.
 * Next 의 `basePath` 는 빌드 타임 값이라 이미지마다 심어야 한다 — 워치봇
 * 모의/실전처럼 같은 flavor 를 두 경로에 올리면 이미지도 둘로 갈린다.
 *
 * 비워두면(개발 실행) 종전처럼 루트에서 돈다.
 */
const basePath = process.env.NEXT_PUBLIC_BASE_PATH || "";

const nextConfig: NextConfig = {
  output: "standalone",
  ...(basePath ? { basePath, assetPrefix: basePath } : {}),
  async rewrites() {
    return [
      {
        source: "/api/:path*",
        destination: `${apiProxyTarget}/api/:path*`,
      },
    ];
  },
};

export default nextConfig;
