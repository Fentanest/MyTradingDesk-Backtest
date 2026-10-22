#!/usr/bin/env node

import { readFile } from "node:fs/promises";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const DEFAULT_BASE_URL = `http://127.0.0.1:${process.env.API_GATEWAY_PORT || "3097"}`;
const EXPECTED_CATEGORY_COUNTS = {
  domestic_stock: 25,
  domestic_futureoption: 20,
  overseas_stock: 4,
  overseas_futureoption: 4,
  domestic_bond: 3,
  elw: 3,
  etfetn: 1,
};

function parseArgs(argv) {
  const args = {
    baseUrl: DEFAULT_BASE_URL,
    mode: "prod",
    timeoutMs: 4500,
    pauseMs: 180,
    user: `ws-validator-${Date.now()}`,
    category: "",
  };

  for (let index = 0; index < argv.length; index += 1) {
    const current = argv[index];
    const next = argv[index + 1];
    switch (current) {
      case "--base-url":
        args.baseUrl = next;
        index += 1;
        break;
      case "--mode":
        args.mode = next;
        index += 1;
        break;
      case "--timeout-ms":
        args.timeoutMs = Number(next);
        index += 1;
        break;
      case "--pause-ms":
        args.pauseMs = Number(next);
        index += 1;
        break;
      case "--user":
        args.user = next;
        index += 1;
        break;
      case "--category":
        args.category = next;
        index += 1;
        break;
      default:
        break;
    }
  }

  return args;
}

async function readRegistryEntries() {
  const raw = await readFile(path.join(ROOT, "tr_registry.json"), "utf8");
  const parsed = JSON.parse(raw);
  return parsed.entries;
}

async function fetchJson(url) {
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`HTTP ${response.status}: ${await response.text()}`);
  }
  return response.json();
}

function compareCatalogWithRegistry(catalogEntries, registryEntries) {
  const issues = [];
  const byCategory = new Map();

  for (const entry of catalogEntries) {
    byCategory.set(entry.category, (byCategory.get(entry.category) || 0) + 1);
    const registry = registryEntries[entry.key];
    if (!registry) {
      issues.push(`missing registry entry for ${entry.key}`);
      continue;
    }

    if (registry.protocol !== "websocket") {
      issues.push(`registry entry ${entry.key} is not websocket`);
    }
    if (registry.slug !== entry.slug) {
      issues.push(`slug mismatch for ${entry.key}`);
    }
    if (registry.category !== entry.category) {
      issues.push(`category mismatch for ${entry.key}`);
    }
    if (registry.title !== entry.title) {
      issues.push(`title mismatch for ${entry.key}`);
    }
    if (registry.stream_kind !== entry.stream_kind) {
      issues.push(`stream_kind mismatch for ${entry.key}`);
    }
    if ((registry.tr_id?.real || "") !== entry.tr_id_real) {
      issues.push(`real tr_id mismatch for ${entry.key}`);
    }
    if ((registry.tr_id?.paper || "") !== entry.tr_id_paper) {
      issues.push(`paper tr_id mismatch for ${entry.key}`);
    }

    const registryColumns = Array.isArray(registry.columns) ? registry.columns : [];
    if (registryColumns.length !== entry.columns.length) {
      issues.push(`column length mismatch for ${entry.key}`);
    } else {
      for (let index = 0; index < registryColumns.length; index += 1) {
        if (registryColumns[index] !== entry.columns[index]) {
          issues.push(`column mismatch for ${entry.key} at index ${index}`);
          break;
        }
      }
    }
  }

  for (const [category, expectedCount] of Object.entries(EXPECTED_CATEGORY_COUNTS)) {
    const actual = byCategory.get(category) || 0;
    if (actual !== expectedCount) {
      issues.push(`category count mismatch for ${category}: expected ${expectedCount}, got ${actual}`);
    }
  }

  if (catalogEntries.length !== 60) {
    issues.push(`catalog entry count mismatch: expected 60, got ${catalogEntries.length}`);
  }

  return issues;
}

async function extractExampleKey(entry) {
  if (entry?.stream_kind === "notice" && process.env.KIS_HTS_ID) {
    return process.env.KIS_HTS_ID;
  }

  const sourceFile = entry?.source?.file;
  if (!sourceFile) {
    return fallbackSampleKey(entry);
  }

  const sourcePath = path.join(ROOT, sourceFile);
  const text = await readFile(sourcePath, "utf8");

  if (/trenv\.my_htsid|my_htsid/.test(text)) {
    return process.env.KIS_HTS_ID || fallbackSampleKey(entry);
  }

  const explicit = text.match(/>>>\s*.*\("1",\s*"([^"]+)"/);
  if (explicit?.[1]) {
    return explicit[1];
  }

  return fallbackSampleKey(entry);
}

function fallbackSampleKey(entry) {
  if (!entry) return null;
  if (entry.stream_kind === "notice") {
    return process.env.KIS_HTS_ID || null;
  }
  if (entry.category === "domestic_futureoption") {
    return entry.key.includes("krx_ngt") ? "101W9000" : "101S12";
  }
  if (entry.category === "overseas_stock") {
    return "DNASAAPL";
  }
  if (entry.category === "overseas_futureoption") {
    return entry.stream_kind === "notice"
      ? process.env.KIS_HTS_ID || null
      : "DNASAAPL";
  }
  if (entry.category === "etfetn") {
    return "069500";
  }
  return "005930";
}

function resolveProbeTrId(spec, mode) {
  return mode === "prod"
    ? spec.tr_id_real || spec.tr_id_paper
    : spec.tr_id_paper || spec.tr_id_real;
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function connectRealtimeSocket(baseUrl, mode, user, timeoutMs) {
  const wsUrl = `${baseUrl.replace(/^http/, "ws")}/api/realtime?mode=${mode}&user=${user}`;
  const socket = new WebSocket(wsUrl);

  await new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      reject(new Error("websocket connect timeout"));
    }, timeoutMs);

    socket.addEventListener("open", () => {
      clearTimeout(timeout);
      resolve();
    }, { once: true });

    socket.addEventListener("error", () => {
      clearTimeout(timeout);
      reject(new Error("websocket connect failed"));
    }, { once: true });
  });

  await new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      reject(new Error("hello frame timeout"));
    }, timeoutMs);

    function onMessage(event) {
      try {
        const parsed = JSON.parse(event.data);
        if (parsed.type === "hello") {
          clearTimeout(timeout);
          socket.removeEventListener("message", onMessage);
          resolve();
        }
      } catch {
        // ignore non-json during handshake
      }
    }

    socket.addEventListener("message", onMessage);
  });

  return socket;
}

async function probeSubscription(socket, spec, sampleKey, timeoutMs, mode) {
  const trId = resolveProbeTrId(spec, mode);
  let browserAck = false;

  return new Promise((resolve) => {
    const timeout = setTimeout(() => {
      cleanup();
      resolve({
        status: browserAck ? "browser_ack_only" : "timeout",
        trId,
      });
    }, timeoutMs);

    function cleanup() {
      clearTimeout(timeout);
      socket.removeEventListener("message", onMessage);
    }

    function finish(result) {
      cleanup();
      resolve(result);
    }

    function onMessage(event) {
      let parsed;
      try {
        parsed = JSON.parse(event.data);
      } catch {
        return;
      }

      if (
        parsed.type === "subscribed" &&
        parsed.tr_id === trId &&
        parsed.tr_key === sampleKey
      ) {
        browserAck = true;
        return;
      }

      if (parsed.type === "system") {
        const raw = typeof parsed.data === "string"
          ? parsed.data
          : JSON.stringify(parsed.data || parsed);
        const sameTr = parsed.tr_id === trId || raw.includes(trId);
        if (!sameTr || !raw.includes("SUBSCRIBE")) {
          return;
        }
        if (raw.includes("SUBSCRIBE SUCCESS")) {
          finish({
            status: "system_success",
            trId,
            raw,
          });
          return;
        }
        if (raw.includes("SUBSCRIBE ERROR")) {
          finish({
            status: "system_error",
            trId,
            raw,
          });
        }
        return;
      }

      if (
        ["trade", "orderbook", "notice", "kis_frame"].includes(parsed.type) &&
        parsed.tr_id === trId
      ) {
        finish({
          status: "data_frame",
          trId,
          frameType: parsed.type,
        });
      }
    }

    socket.addEventListener("message", onMessage);
    socket.send(
      JSON.stringify({
        action: "subscribe",
        tr_id: trId,
        tr_key: sampleKey,
      }),
    );
  });
}

async function unsubscribe(socket, trId, trKey) {
  socket.send(
    JSON.stringify({
      action: "unsubscribe",
      tr_id: trId,
      tr_key: trKey,
    }),
  );
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const registryEntries = await readRegistryEntries();
  const catalogResponse = await fetchJson(`${args.baseUrl}/api/realtime/catalog`);
  const catalogEntries = Array.isArray(catalogResponse.data) ? catalogResponse.data : [];
  const schemaIssues = compareCatalogWithRegistry(catalogEntries, registryEntries);

  console.log(`catalog_count=${catalogEntries.length}`);
  if (schemaIssues.length > 0) {
    console.error("schema_issues:");
    for (const issue of schemaIssues) {
      console.error(`- ${issue}`);
    }
    process.exitCode = 1;
    return;
  }

  const targetEntries = args.category
    ? catalogEntries.filter((entry) => entry.category === args.category)
    : catalogEntries;

  const socket = await connectRealtimeSocket(
    args.baseUrl,
    args.mode,
    args.user,
    args.timeoutMs,
  );

  const results = [];

  try {
    for (const spec of targetEntries) {
      const registryEntry = registryEntries[spec.key];
      const sampleKey = await extractExampleKey(registryEntry);
      if (!sampleKey) {
        results.push({
          key: spec.key,
          status: "skipped",
          reason: "sample key unavailable",
        });
        continue;
      }

      const outcome = await probeSubscription(
        socket,
        spec,
        sampleKey,
        args.timeoutMs,
        args.mode,
      );
      results.push({
        key: spec.key,
        title: spec.title,
        category: spec.category,
        sampleKey,
        ...outcome,
      });
      await unsubscribe(socket, resolveProbeTrId(spec, args.mode), sampleKey);
      await sleep(args.pauseMs);
    }
  } finally {
    socket.close(1000, "validation complete");
  }

  const summary = results.reduce((acc, item) => {
    acc[item.status] = (acc[item.status] || 0) + 1;
    return acc;
  }, {});

  console.log(JSON.stringify({ summary, results }, null, 2));

  const failures = results.filter((item) =>
    !["system_success", "data_frame", "skipped"].includes(item.status),
  );
  if (failures.length > 0) {
    process.exitCode = 1;
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
