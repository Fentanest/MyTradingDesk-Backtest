#!/usr/bin/env node

/**
 * N13 stage-1 후보 빌드/같은-origin 프록시.
 *
 * 실행 시 고정한 commit/index tree를 /tmp 격리 사본으로 풀어
 * workspace/backtester 두 flavor를 직렬 빌드한다. 실행 support와 후보
 * 파일을 같은 tree에 대조하며 운영 `.next`·`.env*`·data·secret은 복사하지 않고
 * 8080/2997 fallback도 없다. 알 수 없는 프로세스를 종료하거나 점유 포트를
 * 바꾸는 방식은 기각했다. Turbopack은 후보 root 밖의 설치 의존성 symlink를
 * 거부하므로, 의존성을 복제하지 않고 재사용할 수 있는 webpack build를 쓴다.
 */

import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import http from "node:http";
import net from "node:net";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
import {
  assertMatchingSourceTrees,
  assertSourceSelection,
  inventorySourceTree,
  verifyRuntimeSources,
} from "./n13-source-proof.mjs";

const PORTS = { gateway: 18080, workspace: 13000, backtester: 13001 };
const args = process.argv.slice(2);
const valueAfter = (flag) => {
  const index = args.indexOf(flag);
  return index >= 0 ? args[index + 1] : "";
};
const root = path.resolve(valueAfter("--root"));
const artifacts = path.resolve(valueAfter("--artifacts"));
const sourcePhase = valueAfter("--source-phase");
const expectedHead = valueAfter("--expected-head");
const expectedTree = valueAfter("--expected-tree");

const SHARED_ROOT = "apps/open-trading-api/frontend-shared";
const SCRIPTS_ROOT = "apps/open-trading-api/scripts";
const STRATEGY_ROOT = "apps/open-trading-api/strategy_builder/frontend";
const BACKTESTER_ROOT = "apps/open-trading-api/backtester/frontend";
const MATERIALIZED_ROOTS = [SHARED_ROOT, SCRIPTS_ROOT, STRATEGY_ROOT, BACKTESTER_ROOT];
const RUNTIME_SOURCES = [
  "tests/e2e/playwright.n13.config.ts",
  "tests/e2e/specs/n13-theme.spec.ts",
  "tests/e2e/specs/indices.desktop.spec.ts",
  "tests/e2e/support/n13-u9-fixture.ts",
  "tests/fixtures/n13-stage3/page-v3.json",
  "tests/fixtures/n13-stage3/projection-v2.json",
  "apps/open-trading-api/contracts/fixtures/intraday-evidence-v1/unknown-valid.json",
  "apps/open-trading-api/api-gateway-go/handlers/testdata/n13-u11-today-J.json",
  "apps/open-trading-api/api-gateway-go/handlers/testdata/n13-u11-today-NX.json",
  "apps/open-trading-api/api-gateway-go/handlers/testdata/n13-u11-today-UN.json",
  "apps/open-trading-api/strategy_builder/frontend/src/lib/api/aftermarket-support.ts",
  "apps/open-trading-api/strategy_builder/frontend/src/lib/api/market.ts",
  "apps/open-trading-api/strategy_builder/frontend/src/lib/api/today-minute.ts",
  "apps/open-trading-api/strategy_builder/frontend/src/lib/api/order-resolution.ts",
  "apps/open-trading-api/contracts/domestic-session-contract.json",
  "apps/open-trading-api/strategy_builder/frontend/src/generated/domestic-session-contract.json",
  "apps/open-trading-api/strategy_builder/frontend/src/lib/markets/domestic-market-time.ts",
  "apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/types.ts",
  "apps/open-trading-api/strategy_builder/frontend/src/components/markets/shared/desk/live/stream.ts",
  "tests/e2e/support/n13-offline.ts",
  "tests/e2e/support/n13-server.mjs",
  "tests/e2e/support/n13-source-proof.mjs",
];

if (process.env.N13_OFFLINE_E2E !== "1") throw new Error("N13_OFFLINE_E2E=1 이 필요합니다");
if (!root || !existsSync(path.join(root, ".git"))) throw new Error("유효한 --root가 필요합니다");
if (!artifacts.startsWith("/tmp/n13-step1-artifacts") && !artifacts.startsWith(path.join(root, ".sol-logs/UC-2/"))) throw new Error("artifact 경로는 /tmp/n13-step1-artifacts 아래여야 합니다");

const sourceSelection = assertSourceSelection(root, sourcePhase, expectedHead, expectedTree);
const runtimeSources = verifyRuntimeSources(root, expectedTree, RUNTIME_SOURCES);

mkdirSync(artifacts, { recursive: true });
const candidateRoot = path.join(artifacts, "candidate");
rmSync(candidateRoot, { recursive: true, force: true });
mkdirSync(candidateRoot, { recursive: true });
const sourceSnapshotRoot = path.join(candidateRoot, "source-snapshot");
mkdirSync(sourceSnapshotRoot, { recursive: true });

const statsPath = path.join(artifacts, "network-counters.json");
const stats = {
  api_forward_count: 0,
  unexpected_request_count: 0,
  external_request_count: 0,
  broker_request_count: 0,
  order_send_count: 0,
  denied_api_requests: [],
};
const persistStats = () => writeFileSync(statsPath, `${JSON.stringify(stats, null, 2)}\n`);
persistStats();

let ready = false;
let manifest = { ready: false };
const children = [];

function git(...gitArgs) {
  // Match the source-proof helper's existing bounded Git output budget.
  // Default spawnSync 1 MiB cannot represent the admitted staged fixture diff.
  const result = spawnSync("git", gitArgs, { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  if (result.status !== 0) throw new Error(result.error?.message || result.stderr || `git ${gitArgs.join(" ")} 실패`);
  return result.stdout.trim();
}

function hash(value) {
  return createHash("sha256").update(value).digest("hex");
}

function assertPortFree(port) {
  return new Promise((resolve, reject) => {
    const probe = net.createServer();
    probe.once("error", () => reject(new Error(`N13 고정 포트 ${port}가 이미 점유됐습니다`)));
    probe.listen(port, "127.0.0.1", () => probe.close(resolve));
  });
}

function proxyTo(port, request, response) {
  const upstream = http.request({
    host: "127.0.0.1",
    port,
    method: request.method,
    path: request.url,
    headers: { ...request.headers, host: `127.0.0.1:${port}` },
  }, (upstreamResponse) => {
    response.writeHead(upstreamResponse.statusCode ?? 502, upstreamResponse.headers);
    upstreamResponse.pipe(response);
  });
  upstream.on("error", (error) => {
    if (!response.headersSent) response.writeHead(502, { "content-type": "text/plain; charset=utf-8" });
    response.end(`candidate upstream unavailable: ${error.message}`);
  });
  request.pipe(upstream);
}

const gateway = http.createServer((request, response) => {
  const url = new URL(request.url ?? "/", `http://127.0.0.1:${PORTS.gateway}`);
  if (url.pathname === "/__n13/candidate") {
    response.writeHead(ready ? 200 : 503, { "content-type": "application/json", "cache-control": "no-store" });
    response.end(JSON.stringify(manifest));
    return;
  }
  if (url.pathname === "/__n13/stats") {
    response.writeHead(200, { "content-type": "application/json", "cache-control": "no-store" });
    response.end(JSON.stringify(stats));
    return;
  }
  if (url.pathname === "/api" || url.pathname.startsWith("/api/") || /\/(trading|backtest|watch-live)\/api\//.test(url.pathname)) {
    stats.unexpected_request_count += 1;
    stats.denied_api_requests.push(`${request.method} ${url.pathname}${url.search}`);
    persistStats();
    response.writeHead(451, { "content-type": "application/json" });
    response.end(JSON.stringify({ error: "n13_route_not_fixture_owned" }));
    return;
  }
  if (url.pathname === "/trading" || url.pathname.startsWith("/trading/")) return proxyTo(PORTS.workspace, request, response);
  if (url.pathname === "/backtest" || url.pathname.startsWith("/backtest/")) return proxyTo(PORTS.backtester, request, response);
  stats.unexpected_request_count += 1;
  persistStats();
  response.writeHead(404, { "content-type": "text/plain; charset=utf-8" });
  response.end("N13 candidate route not found");
});
gateway.on("upgrade", (request, socket) => {
  stats.unexpected_request_count += 1;
  stats.denied_api_requests.push(`WS ${request.url ?? ""}`);
  persistStats();
  socket.end("HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n");
});

function copyTree(source, destination) {
  cpSync(source, destination, {
    recursive: true,
    filter: (entry) => {
      const name = path.basename(entry);
      return name !== ".next" && name !== "node_modules" && !name.startsWith(".env");
    },
  });
}

function materializeSelectedTree() {
  const archive = spawnSync("git", ["archive", "--format=tar", expectedTree, "--", ...MATERIALIZED_ROOTS], {
    cwd: root,
    maxBuffer: 512 * 1024 * 1024,
  });
  if (archive.status !== 0) {
    throw new Error(archive.stderr?.toString() || "N13 git archive 실패");
  }
  const extract = spawnSync("tar", ["-xf", "-", "-C", sourceSnapshotRoot], {
    input: archive.stdout,
    maxBuffer: 64 * 1024 * 1024,
  });
  if (extract.status !== 0) {
    throw new Error(extract.stderr?.toString() || "N13 source tree 압축 해제 실패");
  }
}

function prepareFlavor(name, appRelative) {
  const flavorRoot = path.join(candidateRoot, name);
  const apiRoot = path.join(flavorRoot, "apps/open-trading-api");
  mkdirSync(apiRoot, { recursive: true });
  copyTree(path.join(sourceSnapshotRoot, SHARED_ROOT), path.join(apiRoot, "frontend-shared"));
  copyTree(path.join(sourceSnapshotRoot, SCRIPTS_ROOT), path.join(apiRoot, "scripts"));
  const sourceApp = path.join(sourceSnapshotRoot, appRelative);
  const targetApp = path.join(flavorRoot, appRelative);
  mkdirSync(path.dirname(targetApp), { recursive: true });
  copyTree(sourceApp, targetApp);
  symlinkSync(path.join(root, appRelative, "node_modules"), path.join(targetApp, "node_modules"), "dir");
  return targetApp;
}

function runBuild(label, cwd, env) {
  return new Promise((resolve, reject) => {
    const logPath = path.join(artifacts, `${label}-build.log`);
    const child = spawn(path.join(cwd, "node_modules/.bin/next"), ["build", "--webpack"], {
      cwd,
      env: { ...process.env, ...env },
      stdio: ["ignore", "pipe", "pipe"],
    });
    const chunks = [];
    child.stdout.on("data", (chunk) => chunks.push(chunk));
    child.stderr.on("data", (chunk) => chunks.push(chunk));
    child.on("error", reject);
    child.on("exit", (code) => {
      writeFileSync(logPath, Buffer.concat(chunks));
      if (code === 0) resolve();
      else reject(new Error(`${label} candidate build 실패(exit ${code}); ${logPath}`));
    });
  });
}

function startApp(label, cwd, port, env) {
  const output = path.join(artifacts, `${label}-server.log`);
  const child = spawn(path.join(cwd, "node_modules/.bin/next"), ["start", "--hostname", "127.0.0.1", "-p", String(port)], {
    cwd,
    env: { ...process.env, ...env },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const chunks = [];
  child.stdout.on("data", (chunk) => { chunks.push(chunk); writeFileSync(output, Buffer.concat(chunks)); });
  child.stderr.on("data", (chunk) => { chunks.push(chunk); writeFileSync(output, Buffer.concat(chunks)); });
  children.push(child);
}

function waitFor(url, timeoutMs = 60_000) {
  const deadline = Date.now() + timeoutMs;
  return new Promise((resolve, reject) => {
    const attempt = () => {
      http.get(url, (response) => {
        response.resume();
        if ((response.statusCode ?? 500) < 500) resolve();
        else if (Date.now() >= deadline) reject(new Error(`${url} readiness timeout`));
        else setTimeout(attempt, 250);
      }).on("error", () => {
        if (Date.now() >= deadline) reject(new Error(`${url} readiness timeout`));
        else setTimeout(attempt, 250);
      });
    };
    attempt();
  });
}

const commonEnv = {
  NEXT_TELEMETRY_DISABLED: "1",
  NEXT_PUBLIC_API_URL: `http://127.0.0.1:${PORTS.gateway}`,
  API_GATEWAY_PROXY_TARGET: `http://127.0.0.1:${PORTS.gateway}`,
  NEXT_PUBLIC_SAME_ORIGIN_WS: "1",
};

async function main() {
  for (const port of Object.values(PORTS)) await assertPortFree(port);
  await new Promise((resolve, reject) => {
    gateway.once("error", reject);
    gateway.listen(PORTS.gateway, "127.0.0.1", resolve);
  });

  materializeSelectedTree();
  const workspace = prepareFlavor("workspace", STRATEGY_ROOT);
  const backtester = prepareFlavor("backtester", BACKTESTER_ROOT);
  const flavorRoots = {
    workspace: [SHARED_ROOT, SCRIPTS_ROOT, STRATEGY_ROOT],
    backtester: [SHARED_ROOT, SCRIPTS_ROOT, BACKTESTER_ROOT],
  };
  const flavorPaths = {
    workspace: path.join(candidateRoot, "workspace"),
    backtester: path.join(candidateRoot, "backtester"),
  };
  for (const [name, flavorRoot] of Object.entries(flavorPaths)) {
    assertMatchingSourceTrees(sourceSnapshotRoot, flavorRoot, flavorRoots[name]);
  }
  const workspaceEnv = { ...commonEnv, NEXT_PUBLIC_BASE_PATH: "/trading", NEXT_PUBLIC_APP_FLAVOR: "workspace" };
  const backtesterEnv = { ...commonEnv, NEXT_PUBLIC_BASE_PATH: "/backtest" };

  await runBuild("workspace", workspace, workspaceEnv);
  await runBuild("backtester", backtester, backtesterEnv);

  const sourceProof = {
    schema_version: 1,
    selection: assertSourceSelection(root, sourcePhase, expectedHead, expectedTree),
    runtime_sources: verifyRuntimeSources(root, expectedTree, RUNTIME_SOURCES),
    snapshot: inventorySourceTree(sourceSnapshotRoot, MATERIALIZED_ROOTS),
    flavors: {},
  };
  for (const [name, flavorRoot] of Object.entries(flavorPaths)) {
    sourceProof.flavors[name] = assertMatchingSourceTrees(
      sourceSnapshotRoot,
      flavorRoot,
      flavorRoots[name],
    ).candidate;
  }
  const sourceProofPath = path.join(artifacts, "candidate-source-proof.json");
  writeFileSync(sourceProofPath, `${JSON.stringify(sourceProof, null, 2)}\n`);

  startApp("workspace", workspace, PORTS.workspace, workspaceEnv);
  startApp("backtester", backtester, PORTS.backtester, backtesterEnv);
  await Promise.all([
    waitFor(`http://127.0.0.1:${PORTS.workspace}/trading/builder`),
    waitFor(`http://127.0.0.1:${PORTS.backtester}/backtest/backtest`),
  ]);

  const head = git("rev-parse", "HEAD");
  const stagedDiff = git("diff", "--cached", "--binary");
  const sourceProofBytes = readFileSync(sourceProofPath);
  const buildInput = (name, buildId, env) => ({
    build_id: buildId,
    source_digest_sha256: sourceProof.flavors[name].digest_sha256,
    environment_sha256: hash(JSON.stringify(Object.entries(env).sort(([left], [right]) => left.localeCompare(right)))),
  });
  const buildIds = {
    workspace: readFileSync(path.join(workspace, ".next/BUILD_ID"), "utf8").trim(),
    backtester: readFileSync(path.join(backtester, ".next/BUILD_ID"), "utf8").trim(),
  };
  manifest = {
    ready: true,
    baseline_head: "fb678b006365f4a8fa042840f5e0fd3148e218ad",
    head,
    source: {
      phase: sourcePhase,
      expected_head: expectedHead,
      expected_tree: expectedTree,
      verified_head: sourceSelection.head,
      verified_tree: sourceSelection.tree,
      runtime_sources: runtimeSources,
      proof_path: "candidate-source-proof.json",
      proof_sha256: hash(sourceProofBytes),
      flavors: Object.fromEntries(Object.entries(sourceProof.flavors).map(([name, proof]) => [name, {
        roots: proof.roots,
        file_count: proof.file_count,
        byte_count: proof.byte_count,
        digest_sha256: proof.digest_sha256,
      }])),
    },
    staged_diff_sha256: hash(stagedDiff),
    builds: buildIds,
    build_inputs: {
      workspace: buildInput("workspace", buildIds.workspace, workspaceEnv),
      backtester: buildInput("backtester", buildIds.backtester, backtesterEnv),
    },
    source_roots: [
      "apps/open-trading-api/strategy_builder/frontend",
      "apps/open-trading-api/backtester/frontend",
      "apps/open-trading-api/frontend-shared",
    ],
  };
  writeFileSync(path.join(artifacts, "candidate-manifest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  ready = true;
}

function shutdown(exitCode = 0) {
  ready = false;
  persistStats();
  for (const child of children) child.kill("SIGTERM");
  gateway.close(() => process.exit(exitCode));
  setTimeout(() => process.exit(exitCode), 2_000).unref();
}

process.on("SIGTERM", () => shutdown(0));
process.on("SIGINT", () => shutdown(0));
main().catch((error) => {
  writeFileSync(path.join(artifacts, "server-error.log"), `${error.stack ?? error}\n`);
  shutdown(1);
});
