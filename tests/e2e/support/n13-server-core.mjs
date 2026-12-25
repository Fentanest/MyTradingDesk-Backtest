/**
 * N13 stage-1 candidate build/same-origin proxy shared server core.
 *
 * Both repositories keep only their flavor/port/source configuration in
 * `n13-server.mjs`; the build snapshot, gateway, readiness polling and shutdown
 * lifecycle live here byte-for-byte so the isolation contract cannot drift.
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
  gitEnv,
  inventorySourceTree,
  verifyRuntimeSources,
} from "./n13-source-proof.mjs";

export { gitEnv };

export function valueAfter(args, flag) {
  const index = args.indexOf(flag);
  return index >= 0 ? args[index + 1] : "";
}

export function git(root, ...gitArgs) {
  // Match the source-proof helper's existing bounded Git output budget.
  // Default spawnSync 1 MiB cannot represent the admitted staged fixture diff.
  const result = spawnSync("git", gitArgs, { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024, env: gitEnv() });
  if (result.status !== 0) throw new Error(result.error?.message || result.stderr || `git ${gitArgs.join(" ")} 실패`);
  return result.stdout.trim();
}

export function hash(value) {
  return createHash("sha256").update(value).digest("hex");
}

export function assertPortFree(port) {
  return new Promise((resolve, reject) => {
    const probe = net.createServer();
    probe.once("error", () => reject(new Error(`N13 고정 포트 ${port}가 이미 점유됐습니다`)));
    probe.listen(port, "127.0.0.1", () => probe.close(resolve));
  });
}

export function proxyTo(port, request, response) {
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

export function copyTree(source, destination) {
  cpSync(source, destination, {
    recursive: true,
    filter: (entry) => {
      const name = path.basename(entry);
      return name !== ".next" && name !== "node_modules" && !name.startsWith(".env");
    },
  });
}

export function materializeSelectedTree(root, sourceSnapshotRoot, expectedTree, materializedRoots) {
  const archive = spawnSync("git", ["archive", "--format=tar", expectedTree, "--", ...materializedRoots], {
    cwd: root,
    maxBuffer: 512 * 1024 * 1024,
    env: gitEnv(),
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

export function prepareFlavor(runtime, flavor) {
  const flavorRoot = path.join(runtime.candidateRoot, flavor.dir);
  const apiRoot = path.join(flavorRoot, "apps/open-trading-api");
  mkdirSync(apiRoot, { recursive: true });
  copyTree(path.join(runtime.sourceSnapshotRoot, runtime.sharedRoot), path.join(apiRoot, "frontend-shared"));
  copyTree(path.join(runtime.sourceSnapshotRoot, runtime.scriptsRoot), path.join(apiRoot, "scripts"));
  const sourceApp = path.join(runtime.sourceSnapshotRoot, flavor.appRelative);
  const targetApp = path.join(flavorRoot, flavor.appRelative);
  mkdirSync(path.dirname(targetApp), { recursive: true });
  copyTree(sourceApp, targetApp);
  if (runtime.nodeModulesMode === "symlink") {
    symlinkSync(path.join(runtime.root, flavor.appRelative, "node_modules"), path.join(targetApp, "node_modules"), "dir");
  } else {
    cpSync(path.join(runtime.root, flavor.appRelative, "node_modules"), path.join(targetApp, "node_modules"), { recursive: true, dereference: true });
  }
  return targetApp;
}

function nextSpawn(nextMode, cwd, extraArgs) {
  if (nextMode === "node") {
    return [process.execPath, [path.join(cwd, "node_modules/next/dist/bin/next"), ...extraArgs]];
  }
  return [path.join(cwd, "node_modules/.bin/next"), extraArgs];
}

export function runBuild(artifacts, nextMode, label, cwd, env) {
  return new Promise((resolve, reject) => {
    const logPath = path.join(artifacts, `${label}-build.log`);
    const [command, args] = nextSpawn(nextMode, cwd, ["build", "--webpack"]);
    const child = spawn(command, args, {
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

export function startApp(children, artifacts, nextMode, label, cwd, port, env) {
  const output = path.join(artifacts, `${label}-server.log`);
  const [command, args] = nextSpawn(nextMode, cwd, ["start", "--hostname", "127.0.0.1", "-p", String(port)]);
  const child = spawn(command, args, {
    cwd,
    env: { ...process.env, ...env },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const chunks = [];
  child.stdout.on("data", (chunk) => { chunks.push(chunk); writeFileSync(output, Buffer.concat(chunks)); });
  child.stderr.on("data", (chunk) => { chunks.push(chunk); writeFileSync(output, Buffer.concat(chunks)); });
  children.push(child);
}

export function waitFor(url, timeoutMs = 60_000) {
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

export function shutdown(runtime, exitCode = 0) {
  runtime.ready = false;
  runtime.persistStats();
  for (const child of runtime.children) child.kill("SIGTERM");
  if (runtime.gateway) {
    runtime.gateway.close(() => process.exit(exitCode));
  } else {
    process.exit(exitCode);
  }
  setTimeout(() => process.exit(exitCode), 2_000).unref();
}

function initialize(config) {
  const root = path.resolve(valueAfter(process.argv.slice(2), "--root"));
  const artifacts = path.resolve(valueAfter(process.argv.slice(2), "--artifacts"));
  const sourcePhase = valueAfter(process.argv.slice(2), "--source-phase");
  const expectedHead = valueAfter(process.argv.slice(2), "--expected-head");
  const expectedTree = valueAfter(process.argv.slice(2), "--expected-tree");

  if (process.env.N13_OFFLINE_E2E !== "1") throw new Error("N13_OFFLINE_E2E=1 이 필요합니다");
  if (!root || !existsSync(path.join(root, ".git"))) throw new Error("유효한 --root가 필요합니다");
  const allowedArtifacts = config.artifactPrefixes.some((prefix) =>
    artifacts.startsWith(prefix.startsWith("/") ? prefix : path.join(root, prefix)),
  );
  if (!allowedArtifacts) throw new Error("artifact 경로는 /tmp/n13-step1-artifacts 아래여야 합니다");

  const sourceSelection = assertSourceSelection(root, sourcePhase, expectedHead, expectedTree);
  const runtimeSources = verifyRuntimeSources(root, expectedTree, config.runtimeSources);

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

  const runtime = {
    root,
    artifacts,
    sourcePhase,
    expectedHead,
    expectedTree,
    candidateRoot,
    sourceSnapshotRoot,
    sharedRoot: "apps/open-trading-api/frontend-shared",
    scriptsRoot: "apps/open-trading-api/scripts",
    nextMode: config.nextMode,
    nodeModulesMode: config.nodeModulesMode,
    ready: false,
    manifest: { ready: false },
    children: [],
    stats,
    persistStats,
    gateway: null,
    sourceSelection,
    runtimeSources,
  };
  return runtime;
}

async function main(runtime, config) {
  const { root, artifacts, sourcePhase, expectedHead, expectedTree, candidateRoot, sourceSnapshotRoot } = runtime;
  const ports = config.ports;

  const gateway = http.createServer((request, response) => {
    const url = new URL(request.url ?? "/", `http://127.0.0.1:${ports.gateway}`);
    if (url.pathname === "/__n13/candidate") {
      response.writeHead(runtime.ready ? 200 : 503, { "content-type": "application/json", "cache-control": "no-store" });
      response.end(JSON.stringify(runtime.manifest));
      return;
    }
    if (url.pathname === "/__n13/stats") {
      response.writeHead(200, { "content-type": "application/json", "cache-control": "no-store" });
      response.end(JSON.stringify(runtime.stats));
      return;
    }
    if (url.pathname === "/api" || url.pathname.startsWith("/api/") || config.gatewayApiPattern.test(url.pathname)) {
      runtime.stats.unexpected_request_count += 1;
      runtime.stats.denied_api_requests.push(`${request.method} ${url.pathname}${url.search}`);
      runtime.persistStats();
      response.writeHead(451, { "content-type": "application/json" });
      response.end(JSON.stringify({ error: "n13_route_not_fixture_owned" }));
      return;
    }
    for (const proxy of config.gatewayProxies) {
      if (url.pathname === proxy.prefix || url.pathname.startsWith(`${proxy.prefix}/`)) {
        return proxyTo(proxy.port, request, response);
      }
    }
    runtime.stats.unexpected_request_count += 1;
    runtime.persistStats();
    response.writeHead(404, { "content-type": "text/plain; charset=utf-8" });
    response.end("N13 candidate route not found");
  });
  gateway.on("upgrade", (request, socket) => {
    runtime.stats.unexpected_request_count += 1;
    runtime.stats.denied_api_requests.push(`WS ${request.url ?? ""}`);
    runtime.persistStats();
    socket.end("HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n");
  });
  runtime.gateway = gateway;

  for (const port of Object.values(ports)) await assertPortFree(port);
  await new Promise((resolve, reject) => {
    gateway.once("error", reject);
    gateway.listen(ports.gateway, "127.0.0.1", resolve);
  });

  materializeSelectedTree(root, sourceSnapshotRoot, expectedTree, config.materializedRoots);
  const flavorRoots = {};
  const flavorPaths = {};
  const flavorEnvs = {};
  const commonEnv = {
    NEXT_TELEMETRY_DISABLED: "1",
    NEXT_PUBLIC_API_URL: `http://127.0.0.1:${ports.gateway}`,
    API_GATEWAY_PROXY_TARGET: `http://127.0.0.1:${ports.gateway}`,
    NEXT_PUBLIC_SAME_ORIGIN_WS: "1",
  };
  for (const flavor of config.flavors) {
    const prepared = prepareFlavor(runtime, flavor);
    flavorRoots[flavor.key] = flavor.sourceRoots;
    flavorPaths[flavor.key] = prepared;
    flavorEnvs[flavor.key] = flavor.env(commonEnv);
  }
  for (const [name, flavorRoot] of Object.entries(flavorPaths)) {
    assertMatchingSourceTrees(sourceSnapshotRoot, flavorRoot, flavorRoots[name]);
  }

  for (const flavor of config.flavors) {
    await runBuild(artifacts, config.nextMode, flavor.dir, flavorPaths[flavor.key], flavorEnvs[flavor.key]);
  }

  const sourceProof = {
    schema_version: 1,
    selection: assertSourceSelection(root, sourcePhase, expectedHead, expectedTree),
    runtime_sources: verifyRuntimeSources(root, expectedTree, config.runtimeSources),
    snapshot: inventorySourceTree(sourceSnapshotRoot, config.materializedRoots),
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

  for (const flavor of config.flavors) {
    startApp(runtime.children, artifacts, config.nextMode, flavor.dir, flavorPaths[flavor.key], ports[flavor.portKey], flavorEnvs[flavor.key]);
  }
  await Promise.all(
    config.flavors.map((flavor) => waitFor(`http://127.0.0.1:${ports[flavor.portKey]}${flavor.readyPath}`)),
  );

  const head = git(root, "rev-parse", "HEAD");
  const stagedDiff = git(root, "diff", "--cached", "--binary");
  const sourceProofBytes = readFileSync(sourceProofPath);
  const buildInput = (name, buildId, env) => ({
    build_id: buildId,
    source_digest_sha256: sourceProof.flavors[name].digest_sha256,
    environment_sha256: hash(JSON.stringify(Object.entries(env).sort(([left], [right]) => left.localeCompare(right)))),
  });
  const buildIds = {};
  for (const flavor of config.flavors) {
    buildIds[flavor.key] = readFileSync(path.join(flavorPaths[flavor.key], ".next/BUILD_ID"), "utf8").trim();
  }
  runtime.manifest = {
    ready: true,
    baseline_head: "fb678b006365f4a8fa042840f5e0fd3148e218ad",
    head,
    source: {
      phase: sourcePhase,
      expected_head: expectedHead,
      expected_tree: expectedTree,
      verified_head: runtime.sourceSelection.head,
      verified_tree: runtime.sourceSelection.tree,
      runtime_sources: runtime.runtimeSources,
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
    build_inputs: Object.fromEntries(config.flavors.map((flavor) => [
      flavor.key,
      buildInput(flavor.key, buildIds[flavor.key], flavorEnvs[flavor.key]),
    ])),
    source_roots: config.manifestSourceRoots,
  };
  writeFileSync(path.join(artifacts, "candidate-manifest.json"), `${JSON.stringify(runtime.manifest, null, 2)}\n`);
  runtime.ready = true;
}

export function runN13Server(config) {
  const runtime = initialize(config);
  process.on("SIGTERM", () => shutdown(runtime, 0));
  process.on("SIGINT", () => shutdown(runtime, 0));
  main(runtime, config).catch((error) => {
    writeFileSync(path.join(runtime.artifacts, "server-error.log"), `${error.stack ?? error}\n`);
    shutdown(runtime, 1);
  });
}
