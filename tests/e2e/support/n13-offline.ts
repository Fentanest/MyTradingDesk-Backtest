/**
 * N13 브라우저 전송 차단 auto fixture.
 *
 * 후보 문서/정적 asset만 로컬 same-origin 서버로 통과시키고 API는 method+path
 * allowlist fixture 또는 명시적 503으로 끝낸다. 알 수 없는 API를 빈 성공으로
 * 만드는 방식과 실제 서버 continue는 기각했다. mutation은 각 spec이 소유한
 * page.route가 없으면 실패한다.
 */

import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { expect, test as base, type Request } from "@playwright/test";

type NetworkCounters = {
  fixtureRequests: number;
  deniedReads: number;
  deniedMutations: number;
  deniedWebSockets: number;
  externalRequests: number;
  deniedMutationRequests: string[];
  unexpectedRequests: string[];
};

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";
const gatewayOrigin = new URL(gateway).origin;
export const artifactDir = process.env.N13_ARTIFACT_DIR ?? "/tmp/n13-step1-artifacts";

function json(body: unknown, status = 200) {
  return { status, contentType: "application/json", body: JSON.stringify(body) };
}

function sha256Hex(value: string): string {
  return createHash("sha256").update(value).digest("hex");
}

function extractMultipartFileAndContext(request: Request): { source: string; context: string } {
  const raw = request.postDataBuffer()?.toString("utf8") ?? "";
  const contentType = request.headers()["content-type"] ?? "";
  const boundaryMatch = contentType.match(/boundary=(?:"([^"]+)"|([^;\s]+))/i);
  if (boundaryMatch) {
    const boundary = boundaryMatch[1] ?? boundaryMatch[2];
    let source: string | null = null;
    let context: string | null = null;
    for (const part of raw.split(`--${boundary}`)) {
      const sepIdx = part.indexOf("\r\n\r\n");
      if (sepIdx === -1) continue;
      const headers = part.slice(0, sepIdx);
      const body = part.slice(sepIdx + 4).replace(/\r\n$/, "");
      if (/\bname="file"/.test(headers)) source = body;
      else if (/\bname="context"/.test(headers)) context = body;
    }
    if (source !== null || context !== null) {
      return { source: source ?? "", context: context ?? "{}" };
    }
  }
  const fileMatch = raw.match(/filename="[^"]+"\r\nContent-Type:[^\r]+\r\n\r\n([\s\S]*?)\r\n--/);
  const ctxMatch = raw.match(/name="context"\r\n\r\n([^\r]*)/);
  return {
    source: fileMatch ? fileMatch[1] : raw,
    context: ctxMatch ? ctxMatch[1] : "{}",
  };
}

const deniedReadOwners: Array<[RegExp, string]> = [
  [/^\/api\/symbols(\/|$)/, "symbol search read"],
  [/^\/api\/backtest(\/|$)/, "backtester inactive job read"],
];

function fixtureFor(method: string, url: URL, request: Request) {
  const pathname = url.pathname.replace(/^\/(backtest)(?=\/api\/)/, "");
  if (method === "POST") {
    if (pathname === "/api/strategy/signal-preview") {
      return {
        kind: "fixture" as const,
        response: json({
          status: "success",
          candles: [],
          indicators: [],
          signals: [],
          meta: {
            market: "kr",
            symbol: "005930",
            timeframe: "1d",
            timezone: "Asia/Seoul",
            bar_count: 0,
            truncated: false,
            warnings: [],
          },
        }),
      };
    }
    if (pathname === "/api/backtest/check") {
      const rawBody = request.postData() ?? "";
      let yamlContent = "";
      try {
        const parsed = request.postDataJSON() as { yaml_content?: unknown } | null;
        if (parsed && typeof parsed.yaml_content === "string") yamlContent = parsed.yaml_content;
      } catch {
        yamlContent = "";
      }
      return {
        kind: "fixture" as const,
        response: json({
          data: {
            source_hash: sha256Hex(yamlContent),
            context_hash: sha256Hex(rawBody),
            document: { valid: true },
            execution: { target: "rust", status: "supported" },
          },
        }),
      };
    }
    if (pathname === "/api/files/validate") {
      const { source, context } = extractMultipartFileAndContext(request);
      return {
        kind: "fixture" as const,
        response: json({
          success: true,
          data: {
            valid: true,
            source_hash: sha256Hex(source),
            context_hash: sha256Hex(context),
            document: { valid: true },
            execution: { target: "rust", status: "supported" },
          },
        }),
      };
    }
    return { kind: "mutation" as const, pathname };
  }
  if (method !== "GET") return { kind: "mutation" as const, pathname };
  if (pathname === "/api/system/ops-session") return { kind: "fixture" as const, response: json({ authenticated: true, required: false }) };
  if (pathname === "/api/system/ops/candle-ingestion/collectors/status") return { kind: "fixture" as const, response: json({ paused: false, drained: false, maintenance: false, observed_at: "2026-12-20T00:00:00Z" }) };
  if (pathname === "/api/universes") return { kind: "fixture" as const, response: json({ universes: [] }) };
  if (pathname === "/api/strategies") return { kind: "fixture" as const, response: json({ strategies: [] }) };
  if (pathname === "/api/files/templates") return { kind: "fixture" as const, response: json({ success: true, data: [], templates: [], total: 0 }) };
  // 백테스트 화면이 입력 후보마다 부르는 증권사 오류 영향 요약: 오류 없음으로 고정한다(영향 표시가 필요한 spec 은 자체 page.route 가 우선한다).
  if (pathname === "/api/candles/provider-bad-rows/summary") return { kind: "fixture" as const, response: json({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0, unhandled_count: 0, approved_count: 0, resolved_count: 0 }) };
  // 수집 현황 화면의 보류 좌표 패널: 보류 없음. 보류 목록이 필요한 spec 은 자체 page.route 가 우선한다.
  if (pathname === "/api/candles/ingestion/coordinates") return { kind: "fixture" as const, response: json({ schema_version: 1, population: "retained_coordinate_states", owner: url.searchParams.get("owner"), snapshot_id: "n13-empty", observed_at: "2026-11-03T01:00:00Z", total: 0, returned_count: 0, next_cursor: null, rows: [] }) };
  // 수집 현황 화면의 주기별 진행률: 빈 정상 응답. 값이 필요한 spec 은 자체 page.route 가 우선한다.
  if (pathname === "/api/candles/ingestion/timeframe-progress") return { kind: "fixture" as const, response: json({ schema_version: 1, observed_at: "2026-12-12T00:00:00Z", cached: false, markets: [] }) };
  const denied = deniedReadOwners.find(([pattern]) => pattern.test(pathname));
  if (denied) return { kind: "denied-read" as const, pathname, owner: denied[1] };
  return { kind: "unknown" as const, pathname };
}

export const test = base.extend<{ n13Network: NetworkCounters }>({
  n13Network: [async ({ context }, use, testInfo) => {
    const counters: NetworkCounters = {
      fixtureRequests: 0,
      deniedReads: 0,
      deniedMutations: 0,
      deniedWebSockets: 0,
      externalRequests: 0,
      deniedMutationRequests: [],
      unexpectedRequests: [],
    };
    await context.routeWebSocket("**/*", async (webSocket) => {
      const url = new URL(webSocket.url());
      const gatewayUrl = new URL(gateway);
      if (url.host !== gatewayUrl.host) {
        counters.externalRequests += 1;
        counters.unexpectedRequests.push(`WS ${url.href}`);
      } else {
        counters.deniedWebSockets += 1;
      }
      await webSocket.close({ code: 1008, reason: "N13 offline fixture" });
    });
    await context.route("**/*", async (route) => {
      const request = route.request();
      const url = new URL(request.url());
      if (url.protocol === "data:" || url.protocol === "blob:") return route.continue();
      if (url.origin !== gatewayOrigin) {
        counters.externalRequests += 1;
        counters.unexpectedRequests.push(`${request.method()} ${url.href}`);
        return route.abort("blockedbyclient");
      }
      if (!url.pathname.includes("/api/") && url.pathname !== "/api") return route.continue();
      const pathname = url.pathname.replace(/^\/(backtest)(?=\/api\/)/, "");
      if (pathname === "/api/workspace/backtester/stocks" && request.method() === "GET") {
        counters.fixtureRequests += 1;
        return route.fulfill(json({ status: "success", data: { user: "n13-fixture", mode: "prod", count: 0, entries: [] } }));
      }
      const match = fixtureFor(request.method(), url, request);
      if (match.kind === "fixture") {
        counters.fixtureRequests += 1;
        return route.fulfill(match.response);
      }
      if (match.kind === "denied-read") {
        counters.deniedReads += 1;
        return route.fulfill(json({ error: "n13_fixture_unavailable", owner: match.owner, path: match.pathname }, 503));
      }
      if (match.kind === "mutation") {
        counters.deniedMutations += 1;
        counters.deniedMutationRequests.push(`${request.method()} ${url.pathname}${url.search}`);
        return route.fulfill(json({ error: "n13_mutation_not_owned_by_spec", path: match.pathname }, 451));
      }
      counters.externalRequests += 1;
      counters.unexpectedRequests.push(`${request.method()} ${url.pathname}${url.search}`);
      return route.fulfill(json({ error: "n13_unknown_api", path: match.pathname }, 599));
    });

    await use(counters);
    mkdirSync(path.join(artifactDir, "network-tests"), { recursive: true });
    writeFileSync(
      path.join(artifactDir, "network-tests", `${testInfo.project.name}-${testInfo.testId.replace(/[^a-zA-Z0-9_.-]/g, "_")}.json`),
      `${JSON.stringify(counters, null, 2)}\n`,
    );
    expect(counters.externalRequests, "외부·알 수 없는 API 요청").toBe(0);
    expect(counters.deniedMutations, "spec이 소유하지 않은 mutation").toBe(0);
  }, { auto: true }],
});

export { expect };
