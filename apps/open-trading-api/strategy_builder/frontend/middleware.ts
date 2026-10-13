import type { NextRequest } from "next/server";
import { NextResponse } from "next/server";

import { APP_HOME_ROUTE, isFlavorRouteAllowed } from "@/lib/app-flavor";

export function middleware(request: NextRequest) {
  const { pathname } = request.nextUrl;

  if (pathname.startsWith("/api/") || pathname === "/api" || isFlavorRouteAllowed(pathname)) {
    return NextResponse.next();
  }

  const redirectUrl = request.nextUrl.clone();
  redirectUrl.pathname = APP_HOME_ROUTE;
  redirectUrl.search = "";

  return NextResponse.redirect(redirectUrl);
}

export const config = {
  matcher: ["/((?!api(?:/.*)?$|_next/static|_next/image|favicon.ico|.*\\..*).*)"],
};
