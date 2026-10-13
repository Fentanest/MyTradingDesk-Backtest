#!/usr/bin/env node

/**
 * 신 데스크 장중 실시간·모바일 성능 게이트.
 *
 * 정규장에 0.5초 간격으로 120회 DOM을 읽고, 같은 창의 Redis 원천 틱과
 * 브라우저 요청 타임라인을 대조한다. 이 파일은 구 데스크 삭제 전 반드시 실행한다.
 * 기본 URL은 nginx를 거친 정식 국장 데스크다.
 *
 * 유효한 정규장 측정은 data/diagnostics/desk/desk-realtime-measure-YYYYMMDD.json에
 * 자동 저장한다. 장외·휴장·원천 피드 미관측 결과는 진단용 stdout에만 남긴다.
 */

import { spawn } from "node:child_process";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const { chromium } = require("../tests/e2e/node_modules/@playwright/test");
const PROJECT_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const HELP = `Usage: node scripts/desk-realtime-measure.mjs [options]

Options:
  --url <url>           target (default: http://127.0.0.1:8080/trading/markets)
  --samples <n>         DOM samples (default: 120)
  --interval-ms <n>     sample interval (default: 500)
  --output <path>       valid-session JSON path (default: dated data path)
  --no-fallback-test    skip the separate stream-loss badge check
  --mobile              Pixel 7 viewport (412x839) and touch input
  --cpu-throttle <n>    CDP CPU throttling rate (default: 1)
  --headed              show Chromium
  --help                print this help

Environment:
  CHROMIUM_BIN          Chromium executable (default: /snap/bin/chromium)
`;

function parseArgs(argv) {
  const options = {
    url: "http://127.0.0.1:8080/trading/markets",
    samples: 120,
    intervalMs: 500,
    output: "",
    fallbackTest: true,
    mobile: false,
    cpuThrottle: 1,
    headed: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help") return { ...options, help: true };
    if (arg === "--no-fallback-test") options.fallbackTest = false;
    else if (arg === "--mobile") options.mobile = true;
    else if (arg === "--headed") options.headed = true;
    else if (arg === "--url") options.url = argv[++i] ?? "";
    else if (arg === "--samples") options.samples = Number(argv[++i]);
    else if (arg === "--interval-ms") options.intervalMs = Number(argv[++i]);
    else if (arg === "--output") options.output = argv[++i] ?? "";
    else if (arg === "--cpu-throttle") options.cpuThrottle = Number(argv[++i]);
    else throw new Error(`unknown option: ${arg}`);
  }
  if (!options.url) throw new Error("--url requires a value");
  if (!Number.isInteger(options.samples) || options.samples < 2) {
    throw new Error("--samples must be an integer >= 2");
  }
  if (!Number.isFinite(options.intervalMs) || options.intervalMs < 100) {
    throw new Error("--interval-ms must be >= 100");
  }
  if (!Number.isFinite(options.cpuThrottle) || options.cpuThrottle < 1) {
    throw new Error("--cpu-throttle must be >= 1");
  }
  return options;
}

function sleep(ms) {
  return new Promise((resolveSleep) => setTimeout(resolveSleep, ms));
}

function numberFromText(value) {
  if (typeof value !== "string") return null;
  const match = value.replaceAll(",", "").match(/-?\d+(?:\.\d+)?/);
  if (!match) return null;
  const parsed = Number(match[0]);
  return Number.isFinite(parsed) ? parsed : null;
}

function transitions(values) {
  let count = 0;
  let previous;
  for (const value of values) {
    if (value == null) continue;
    if (previous !== undefined && value !== previous) count += 1;
    previous = value;
  }
  return count;
}

function transitionTimes(samples, key) {
  const output = [];
  let previous;
  for (const sample of samples) {
    const value = sample[key];
    if (value == null) continue;
    if (previous !== undefined && value !== previous) output.push(sample.atMs);
    previous = value;
  }
  return output;
}

function median(values) {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1
    ? sorted[middle]
    : (sorted[middle - 1] + sorted[middle]) / 2;
}

function maxPerSecond(marks) {
  const buckets = new Map();
  for (const mark of marks) {
    const bucket = Math.floor(mark / 1000);
    buckets.set(bucket, (buckets.get(bucket) ?? 0) + 1);
  }
  return Math.max(0, ...buckets.values());
}

function kstClock(date = new Date()) {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone: "Asia/Seoul",
    weekday: "short",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hourCycle: "h23",
  }).formatToParts(date);
  const get = (type) => parts.find((part) => part.type === type)?.value ?? "";
  const hour = Number(get("hour"));
  const minute = Number(get("minute"));
  const weekday = get("weekday");
  const minuteOfDay = hour * 60 + minute;
  return {
    iso: `${get("year")}-${get("month")}-${get("day")}T${get("hour")}:${get("minute")}:${get("second")}+09:00`,
    dateKey: `${get("year")}${get("month")}${get("day")}`,
    regularWindow: !["Sat", "Sun"].includes(weekday) && minuteOfDay >= 540 && minuteOfDay < 920,
  };
}

function serverBookKey(payload) {
  const entries = Object.entries(payload ?? {});
  const exact = (pattern) => entries.find(([key]) => pattern.test(key.toLowerCase()))?.[1] ?? null;
  return JSON.stringify([
    exact(/(^|_)offerrem1$/),
    exact(/(^|_)bidrem1$/),
    exact(/(^|_)ask_qty_?1$/),
    exact(/(^|_)bid_qty_?1$/),
  ]);
}

function startRedisProbe(code) {
  const stats = {
    available: true,
    error: "",
    tickFrames: 0,
    tickPrices: [],
    tickPoints: [],
    orderbookFrames: 0,
    orderbookBest: [],
  };
  let stopping = false;
  const child = spawn(
    "docker",
    ["compose", "exec", "-T", "redis", "redis-cli", "--json", "SUBSCRIBE", `md:tick:${code}`, `md:obtick:${code}`],
    { cwd: PROJECT_ROOT, stdio: ["ignore", "pipe", "pipe"] },
  );
  let stdoutBuffer = "";
  let stderrBuffer = "";
  const consumeLine = (line) => {
    if (!line.trim()) return;
    try {
      const row = JSON.parse(line);
      if (!Array.isArray(row) || row[0] !== "message") return;
      const channel = String(row[1] ?? "");
      const payload = JSON.parse(String(row[2] ?? "{}"));
      if (channel === `md:tick:${code}`) {
        stats.tickFrames += 1;
        const price = Number(payload.price);
        if (Number.isFinite(price)) {
          stats.tickPrices.push(price);
          stats.tickPoints.push({ at: Date.now(), price });
        }
      } else if (channel === `md:obtick:${code}`) {
        stats.orderbookFrames += 1;
        stats.orderbookBest.push(serverBookKey(payload));
      }
    } catch {
      // redis-cli의 구독 확인 행이나 부분 행은 다음 줄/통계에 영향을 주지 않는다.
    }
  };
  child.stdout.on("data", (chunk) => {
    stdoutBuffer += chunk.toString();
    const lines = stdoutBuffer.split("\n");
    stdoutBuffer = lines.pop() ?? "";
    for (const line of lines) consumeLine(line);
  });
  child.stderr.on("data", (chunk) => {
    stderrBuffer += chunk.toString();
  });
  child.on("error", (error) => {
    stats.available = false;
    stats.error = error.message;
  });
  child.on("exit", (codeValue) => {
    if (!stopping && codeValue !== 0 && !stats.error) {
      stats.available = false;
      stats.error = stderrBuffer.trim() || `redis probe exited ${codeValue}`;
    }
  });
  return {
    stats,
    priceAt(at) {
      for (let index = stats.tickPoints.length - 1; index >= 0; index -= 1) {
        if (stats.tickPoints[index].at <= at) return stats.tickPoints[index].price;
      }
      return null;
    },
    async stop() {
      stopping = true;
      if (stdoutBuffer) consumeLine(stdoutBuffer);
      if (child.exitCode == null && child.signalCode == null) child.kill("SIGTERM");
      await Promise.race([
        new Promise((resolveClose) => child.once("close", resolveClose)),
        sleep(1_000),
      ]);
      if (child.exitCode == null && child.signalCode == null) child.kill("SIGKILL");
    },
  };
}

function requestKind(rawUrl) {
  try {
    const path = new URL(rawUrl).pathname;
    if (path.endsWith("/api/markets/realtime/prices")) return "pricesRest";
    if (path.endsWith("/api/markets/realtime/orderbook")) return "orderbookRest";
    if (path.endsWith("/api/markets/realtime/stream")) return "pricesStream";
    if (path.endsWith("/api/markets/realtime/orderbook-stream")) return "orderbookStream";
  } catch {
    return "";
  }
  return "";
}

async function installRenderObserver(page) {
  await page.evaluate(() => {
    window.__deskRenderMarks = [];
    const selectors = [
      "[data-desk-current-price]",
      "[data-desk-best-ask-qty]",
      "[data-desk-best-bid-qty]",
      "[data-desk-chart-close]",
    ];
    const watched = (node) => {
      const element = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
      return Boolean(element && selectors.some((selector) => element.closest(selector)));
    };
    let lastMark = Number.NEGATIVE_INFINITY;
    const observer = new MutationObserver((mutations) => {
      if (mutations.some((mutation) => watched(mutation.target))) {
        const at = performance.now();
        // 한 React commit에서 파생된 인접 mutation callback은 한 렌더 파동이다.
        if (at - lastMark >= 175) {
          window.__deskRenderMarks.push(at);
          lastMark = at;
        }
      }
    });
    observer.observe(document.body, { childList: true, characterData: true, subtree: true });
    window.__deskRenderObserver = observer;
  });
}

async function readDeskSample(page) {
  return page.evaluate(() => {
    const text = (selector) => document.querySelector(selector)?.textContent?.trim() ?? null;
    const chart = document.querySelector("[data-desk-chart-timeframe]");
    return {
      priceText: text("[data-desk-current-price]"),
      bestAskText: text("[data-desk-best-ask-qty]"),
      bestBidText: text("[data-desk-best-bid-qty]"),
      chartCloseText: text("[data-desk-chart-close]"),
      chartTimeframe: chart?.getAttribute("data-desk-chart-timeframe") ?? null,
      chartLastTime: chart?.getAttribute("data-desk-chart-last-time") ?? null,
      chartLive: chart?.getAttribute("data-desk-chart-live") ?? null,
      orderbookSource: document.querySelector("[data-desk-orderbook-source]")?.getAttribute("data-desk-orderbook-source") ?? null,
    };
  });
}

function browserPageOptions(options) {
  if (!options.mobile) return { viewport: { width: 1920, height: 1080 } };
  return {
    viewport: { width: 412, height: 839 },
    screen: { width: 412, height: 915 },
    hasTouch: true,
    isMobile: true,
    deviceScaleFactor: 2.625,
  };
}

async function applyCpuThrottle(page, rate) {
  if (rate === 1) return;
  const session = await page.context().newCDPSession(page);
  await session.send("Emulation.setCPUThrottlingRate", { rate });
}

async function openMobileSymbol(page) {
  const firstSymbol = page.locator("button[data-desk-symbol]").first();
  if (await firstSymbol.count()) await firstSymbol.click();
}

async function measureSymbolSwitch(page, currentCode, mobile) {
  if (mobile) {
    await page.goBack();
    await page.waitForSelector("button[data-desk-symbol]", { timeout: 30_000 });
  }
  const candidates = page.locator("button[data-desk-symbol]");
  const count = await candidates.count();
  for (let index = 0; index < count; index += 1) {
    const candidate = candidates.nth(index);
    const targetCode = await candidate.getAttribute("data-desk-symbol");
    if (!targetCode || targetCode === currentCode) continue;
    const startedAt = Date.now();
    await candidate.click();
    await page.waitForFunction(
      (expectedCode) => {
        const selected = Array.from(document.querySelectorAll("[data-desk-selected-code]"))
          .some((element) => element.getAttribute("data-desk-selected-code") === expectedCode);
        const chart = Array.from(document.querySelectorAll("[data-desk-chart-code]"))
          .find((element) => element.getAttribute("data-desk-chart-code") === expectedCode);
        return selected && Boolean(chart?.parentElement?.querySelector("[data-desk-chart-viewport] canvas"));
      },
      targetCode,
      { timeout: 15_000 },
    );
    return { targetCode, chartRedisplayMs: Date.now() - startedAt };
  }
  return { targetCode: currentCode, chartRedisplayMs: null };
}

async function fallbackBadgeCheck(browser, url, options) {
  const page = await browser.newPage(browserPageOptions(options));
  await applyCpuThrottle(page, options.cpuThrottle);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.route(/\/api\/markets\/realtime\/orderbook-stream(?:\?|$)/, (route) => route.abort("connectionfailed"));
  await page.goto(url, { waitUntil: "domcontentloaded", timeout: 60_000 });
  if (options.mobile) {
    await page.waitForSelector("button[data-desk-symbol]", { timeout: 30_000 });
    await openMobileSymbol(page);
  }
  let source = null;
  try {
    await page.waitForSelector('[data-desk-orderbook-source="rest-fallback"]', { timeout: 20_000 });
    source = "rest-fallback";
  } catch {
    source = await page.locator("[data-desk-orderbook-source]").getAttribute("data-desk-orderbook-source").catch(() => null);
  }
  await page.close();
  return { pass: source === "rest-fallback", source, pageErrors: errors };
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  if (options.help) {
    process.stdout.write(HELP);
    return 0;
  }

  const chromiumBin = process.env.CHROMIUM_BIN || "/snap/bin/chromium";
  const launchOptions = {
    headless: !options.headed,
    args: ["--no-sandbox", "--disable-dev-shm-usage"],
  };
  if (existsSync(chromiumBin)) launchOptions.executablePath = chromiumBin;
  const browser = await chromium.launch(launchOptions);
  const page = await browser.newPage(browserPageOptions(options));
  await applyCpuThrottle(page, options.cpuThrottle);
  const requests = [];
  const pageErrors = [];
  const consoleErrors = [];
  page.on("request", (request) => {
    const kind = requestKind(request.url());
    if (kind) requests.push({ at: Date.now(), kind, method: request.method(), url: request.url() });
  });
  page.on("pageerror", (error) => pageErrors.push(error.message));
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });

  await page.goto(options.url, { waitUntil: "domcontentloaded", timeout: 60_000 });
  if (options.mobile) {
    await page.waitForSelector("button[data-desk-symbol]", { timeout: 30_000 });
    await openMobileSymbol(page);
  }
  await page.waitForSelector("[data-desk-selected-code]", { timeout: 30_000 });
  await page.waitForSelector("[data-desk-current-price]", { timeout: 30_000 });
  await sleep(2_000);
  const initialCode = await page.locator("[data-desk-selected-code]").getAttribute("data-desk-selected-code");
  if (!initialCode) throw new Error("selected desk code is empty");
  const symbolSwitch = await measureSymbolSwitch(page, initialCode, options.mobile);
  const code = symbolSwitch.targetCode;
  const redisProbe = startRedisProbe(code);
  await installRenderObserver(page);
  const startedAt = Date.now();
  const samples = [];
  for (let index = 0; index < options.samples; index += 1) {
    const raw = await readDeskSample(page);
    samples.push({
      index,
      atMs: Date.now() - startedAt,
      // 200ms flush가 반영할 시간을 준 동일 0.5초 격자의 원천 가격이다. 원천의
      // 모든 수십 Hz 프레임을 2Hz DOM 표본과 1:1 비교하면 합격이 원천 불가능하다.
      serverPrice: redisProbe.priceAt(Date.now() - 250),
      price: numberFromText(raw.priceText),
      bestAskQty: numberFromText(raw.bestAskText),
      bestBidQty: numberFromText(raw.bestBidText),
      chartClose: numberFromText(raw.chartCloseText),
      chartTimeframe: raw.chartTimeframe,
      chartLastTime: Number(raw.chartLastTime) || null,
      chartLive: raw.chartLive === "true",
      orderbookSource: raw.orderbookSource,
    });
    if (index < options.samples - 1) await sleep(options.intervalMs);
  }
  await redisProbe.stop();
  const endedAt = Date.now();
  const renderMarks = await page.evaluate(() => window.__deskRenderMarks ?? []);

  const priceChangeTimes = transitionTimes(samples, "price");
  const priceGaps = priceChangeTimes.slice(1).map((at, index) => at - priceChangeTimes[index]);
  const uiPriceTransitions = priceChangeTimes.length;
  const uiBestTransitions = transitions(samples.map((sample) => `${sample.bestAskQty}|${sample.bestBidQty}`));
  const serverRawPriceTransitions = transitions(redisProbe.stats.tickPrices);
  const serverPriceTransitions = transitions(samples.map((sample) => sample.serverPrice));
  const serverBestTransitions = transitions(redisProbe.stats.orderbookBest);
  const priceCaptureRatio = serverPriceTransitions > 0 ? uiPriceTransitions / serverPriceTransitions : null;
  const dailySamples = samples.filter((sample) => sample.chartTimeframe === "D" && sample.price != null && sample.chartClose != null);
  const dailyMatches = dailySamples.filter((sample) => sample.price === sample.chartClose).length;
  const dailyFollowRatio = dailySamples.length > 0 ? dailyMatches / dailySamples.length : null;
  const renderRateHz = renderMarks.length / Math.max(1, (samples.at(-1)?.atMs ?? 0) / 1_000);
  const renderMaxPerSecond = maxPerSecond(renderMarks);

  await page.locator('[data-desk-timeframe-option="1m"]').click();
  await page.waitForFunction(
    () => document.querySelector("[data-desk-chart-timeframe]")?.getAttribute("data-desk-chart-timeframe") === "1m",
    null,
    { timeout: 15_000 },
  );
  await sleep(5_000);
  const minuteSample = await readDeskSample(page);
  const minuteLastTime = Number(minuteSample.chartLastTime) || null;
  const currentMinute = Math.floor(Date.now() / 60_000) * 60;
  const minuteBucketCurrent = minuteLastTime != null && Math.abs(minuteLastTime - currentMinute) <= 60;

  const fallback = options.fallbackTest
    ? await fallbackBadgeCheck(browser, options.url, options)
    : { pass: null, source: null, pageErrors: [] };
  await page.close();
  await browser.close();

  // 페이지 콜드스타트의 필수 스냅샷은 게이트 대상이 아니다. `startedAt` 이후
  // 정확히 60초 창에서 반복 REST가 stale-gate에 막혔는지를 센다.
  const measuredRequests = requests.filter(
    (request) => request.at >= startedAt && request.at <= endedAt,
  );
  const counts = Object.fromEntries(
    ["pricesRest", "orderbookRest", "pricesStream", "orderbookStream"].map((kind) => [
      kind,
      measuredRequests.filter((request) => request.kind === kind).length,
    ]),
  );
  const clock = kstClock();
  const measurable = clock.regularWindow && redisProbe.stats.available && serverPriceTransitions > 0 && redisProbe.stats.orderbookFrames > 0;
  const checks = {
    regularMarketWindow: clock.regularWindow,
    serverFeedObserved: redisProbe.stats.available && serverPriceTransitions > 0 && redisProbe.stats.orderbookFrames > 0,
    currentPriceAtLeast80PctOfServerTransitions: priceCaptureRatio == null ? null : priceCaptureRatio >= 0.8,
    bestLevelAtLeast100Changes: uiBestTransitions >= 100,
    currentMinuteBarOpened: minuteBucketCurrent,
    orderbookRestAtMost5: counts.orderbookRest <= 5,
    pricesRestAtMost5: counts.pricesRest <= 5,
    streamLossShowsRestFallback: fallback.pass,
    pageErrorsAbsent: pageErrors.length === 0 && fallback.pageErrors.length === 0,
    observedRenderAtMost5PerSecond: renderMaxPerSecond <= 5,
    symbolSwitchChartRedisplayAtMost3Seconds:
      symbolSwitch.chartRedisplayMs != null && symbolSwitch.chartRedisplayMs <= 3_000,
    dailyCloseFollowsPrice: dailyFollowRatio == null ? null : dailyFollowRatio >= 0.8,
  };
  const required = Object.entries(checks)
    .filter(([name]) => !["regularMarketWindow", "serverFeedObserved"].includes(name))
    .map(([, value]) => value);
  const passed = measurable && required.every((value) => value === true || value == null);
  const result = {
    gate: "new-desk-realtime-before-old-desk-deletion",
    status: !measurable ? "not-measurable" : passed ? "pass" : "fail",
    measuredAtKst: clock.iso,
    target: options.url,
    selectedCode: code,
    device: {
      mobile: options.mobile,
      viewport: options.mobile ? { width: 412, height: 839 } : { width: 1920, height: 1080 },
      hasTouch: options.mobile,
      cpuThrottle: options.cpuThrottle,
    },
    window: {
      samples: options.samples,
      intervalMs: options.intervalMs,
      durationMs: samples.at(-1)?.atMs ?? 0,
    },
    server: {
      redisAvailable: redisProbe.stats.available,
      redisError: redisProbe.stats.error,
      tickFrames: redisProbe.stats.tickFrames,
      rawPriceTransitions: serverRawPriceTransitions,
      priceTransitions: serverPriceTransitions,
      orderbookFrames: redisProbe.stats.orderbookFrames,
      bestLevelTransitions: serverBestTransitions,
    },
    ui: {
      priceTransitions: uiPriceTransitions,
      priceCaptureRatio,
      priceGapMedianMs: median(priceGaps),
      priceGapQuantizedTo5Seconds: priceGaps.length > 0 && priceGaps.every((gap) => Math.abs(gap / 5_000 - Math.round(gap / 5_000)) < 0.08),
      bestLevelTransitions: uiBestTransitions,
      dailyFollowSamples: dailySamples.length,
      dailyFollowRatio,
      observedRenderCallbacks: renderMarks.length,
      observedRenderRateHz: renderRateHz,
      observedRenderMaxPerSecond: renderMaxPerSecond,
      symbolSwitch,
      minuteChart: {
        lastTime: minuteLastTime,
        expectedCurrentMinute: currentMinute,
        currentBucketOpened: minuteBucketCurrent,
        live: minuteSample.chartLive === "true",
      },
    },
    network: { counts, timeline: measuredRequests, startupTimeline: requests.filter((request) => request.at < startedAt) },
    fallback,
    diagnostics: { pageErrors, consoleErrors },
    checks,
  };
  const json = `${JSON.stringify(result, null, 2)}\n`;
  process.stdout.write(json);
  if (measurable) {
    const outputPath = resolve(
      options.output || `data/diagnostics/desk/desk-realtime-measure-${clock.dateKey}.json`,
    );
    mkdirSync(dirname(outputPath), { recursive: true });
    writeFileSync(outputPath, json);
  }
  return result.status === "pass" ? 0 : result.status === "not-measurable" ? 2 : 1;
}

main()
  .then((code) => {
    process.exitCode = code;
  })
  .catch((error) => {
    process.stderr.write(`${error.stack ?? error.message}\n`);
    // Playwright/Redis 자식 프로세스가 남아 systemd 작업을 붙잡지 않게 실패 즉시 종료한다.
    process.exit(1);
  });
