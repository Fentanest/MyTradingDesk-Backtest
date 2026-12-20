#!/usr/bin/env node
/**
 * Permanent read-only BT UI regression gate.
 *
 * Every write method (POST/PUT/PATCH/DELETE) is intercepted before it can
 * reach the backend and recorded in `blockedWrites`.  The only synthetic
 * response is the signal-preview chart fixture needed to exercise the
 * client-side canvas renderer without calling the write endpoint.
 *
 * Target: BT_UI_URL (default http://127.0.0.1:8081).
 * Output: a single summary JSON document on stdout; non-zero exit on failure.
 */

import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const BASE_URL = (process.env.BT_UI_URL || "http://127.0.0.1:8081").replace(/\/+$/, "");
const WRITE_METHODS = new Set(["POST", "PUT", "PATCH", "DELETE"]);
const ROUTES = [
  "/backtest",
  "/backtest/backtest",
  "/backtest/strategies",
  "/backtest/markets/candle-store",
  "/backtest/markets/candle-reimport",
  "/backtest/collection-targets",
  "/backtest/provider-bad-rows",
];
const FORBIDDEN_TEXT_PATTERNS = [
  { name: "NaN", pattern: String.raw`\bNaN\b` },
  { name: "undefined", pattern: String.raw`\bundefined\b` },
  { name: "[object Object]", pattern: String.raw`\[object Object\]` },
  { name: "Traceback", pattern: String.raw`Traceback` },
  { name: "net::ERR_", pattern: String.raw`net::ERR_` },
  { name: "ERR_BLOCKED_BY_CLIENT", pattern: String.raw`ERR_BLOCKED_BY_CLIENT` },
  { name: "TypeError", pattern: String.raw`\bTypeError\b` },
  { name: "ReferenceError", pattern: String.raw`\bReferenceError\b` },
  { name: "Internal Server Error", pattern: String.raw`Internal Server Error` },
  { name: "__next_error__", pattern: String.raw`__next_error__` },
  { name: "운영자 토큰", pattern: String.raw`운영자 토큰` },
  { name: "운영자 런북", pattern: String.raw`운영자 런북` },
  { name: "비 SLA", pattern: String.raw`비 SLA` },
  { name: "req/s", pattern: String.raw`req/s` },
  { name: "후보 검사", pattern: String.raw`후보 검사` },
  { name: "내부 저장 ID", pattern: String.raw`내부 저장 ID` },
  { name: "self 1d", pattern: String.raw`self 1d` },
];

const failures = [];
const blockedWrites = [];
const abortedWriteUrls = new Set();
const guardState = { allowSignalPreviewFixture: false };
const allConsoleErrors = [];
const allPageErrors = [];
const allHttpErrors = [];

function fail(label, detail) {
  failures.push(`${label}: ${detail}`);
}

const require = createRequire(import.meta.url);

function loadPlaywright() {
  const errors = [];
  try {
    return require("playwright");
  } catch (error) {
    errors.push(String(error?.message || error));
  }
  for (const dir of (process.env.NODE_PATH || "").split(path.delimiter).filter(Boolean)) {
    try {
      return require(require.resolve("playwright", { paths: [dir] }));
    } catch (error) {
      errors.push(String(error?.message || error));
    }
  }
  const candidates = [];
  const cacheRoot = process.env.NPM_CONFIG_CACHE || path.join(os.homedir(), ".npm");
  const npxRoot = path.join(cacheRoot, "_npx");
  try {
    for (const entry of fs.readdirSync(npxRoot)) {
      const pkg = path.join(npxRoot, entry, "node_modules", "playwright", "package.json");
      if (!fs.existsSync(pkg)) continue;
      candidates.push({ dir: path.dirname(pkg), mtime: fs.statSync(pkg).mtimeMs });
    }
  } catch {
    // cache directory is optional
  }
  candidates.sort((a, b) => b.mtime - a.mtime);
  for (const { dir } of candidates) {
    try {
      return require(require.resolve("playwright", { paths: [dir] }));
    } catch (error) {
      errors.push(String(error?.message || error));
    }
  }
  throw new Error(`playwright module not found (set NODE_PATH to a node_modules with playwright): ${errors.join("; ")}`);
}

function findInstalledChromium() {
  const envExecutable = process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH;
  if (envExecutable && fs.existsSync(envExecutable)) return envExecutable;
  const roots = [];
  if (process.env.PLAYWRIGHT_BROWSERS_PATH) roots.push(process.env.PLAYWRIGHT_BROWSERS_PATH);
  roots.push(path.join(os.homedir(), ".cache", "ms-playwright"));
  const revisions = [];
  for (const root of roots) {
    let entries = [];
    try {
      entries = fs.readdirSync(root, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      if (!entry.isDirectory()) continue;
      const match = /^(chromium|chromium_headless_shell)-(\d+)$/.exec(entry.name);
      if (!match) continue;
      const version = Number(match[2]);
      const base = path.join(root, entry.name);
      const probes = [
        path.join(base, "chrome-linux64", "chrome"),
        path.join(base, "chrome-linux", "chrome"),
        path.join(base, "chrome-headless-shell-linux64", "chrome-headless-shell"),
        path.join(base, "chrome-linux", "headless_shell"),
      ];
      for (const executable of probes) {
        if (fs.existsSync(executable)) {
          revisions.push({ version, executable, mtime: fs.statSync(executable).mtimeMs });
          break;
        }
      }
    }
  }
  revisions.sort((a, b) => b.version - a.version || b.mtime - a.mtime);
  return revisions[0]?.executable || null;
}

async function launchBrowser(chromium) {
  const candidates = [];
  try {
    const expected = chromium.executablePath();
    if (expected && fs.existsSync(expected)) candidates.push(expected);
  } catch {
    // executablePath may throw when the package has no browser metadata
  }
  const installed = findInstalledChromium();
  if (installed) candidates.push(installed);
  candidates.push(undefined);
  let lastError;
  for (const executablePath of [...new Set(candidates)]) {
    try {
      return await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    } catch (error) {
      lastError = error;
    }
  }
  throw lastError;
}

function makeSignalPreviewFixture() {
  const start = Date.UTC(2026, 0, 5);
  const dates = [];
  for (let i = 0; i < 28; i += 1) {
    const d = new Date(start + i * 24 * 60 * 60 * 1000);
    dates.push(d.toISOString().slice(0, 10));
  }
  const candles = dates.map((date, i) => {
    const base = 70000 + i * 90 + Math.round(Math.sin(i / 2) * 650);
    const open = base;
    const close = base + (i % 2 === 0 ? 240 : -180);
    return {
      ts: Math.floor(Date.UTC(2026, 0, 5 + i) / 1000),
      date,
      label: date,
      open,
      high: Math.max(open, close) + 180,
      low: Math.min(open, close) - 180,
      close,
      volume: 100000 + i * 1200,
    };
  });
  const tsList = candles.map((c) => c.ts);
  const ma = (n) => candles.map((c, i) => {
    if (i < n - 1) return { ts: c.ts, value: null };
    const window = candles.slice(i - n + 1, i + 1);
    return { ts: c.ts, value: window.reduce((sum, row) => sum + row.close, 0) / n };
  });
  const rsi = candles.map((c, i) => {
    if (i < 5) return { ts: c.ts, value: null };
    return { ts: c.ts, value: 45 + (i % 10) * 2 };
  });
  return {
    status: "success",
    meta: {
      market: "kr",
      symbol: "000250",
      timeframe: "1d",
      timezone: "Asia/Seoul",
      bar_count: candles.length,
      truncated: false,
      warnings: [],
    },
    candles,
    indicators: [
      { alias: "MA5", indicator_id: "sma", pane: "price", series: ma(5) },
      { alias: "RSI14", indicator_id: "rsi", pane: "separate", series: rsi },
    ],
    signals: [
      { ts: tsList[8], action: "BUY", reason: "golden cross", price: candles[8].close, filled: true },
      { ts: tsList[18], action: "SELL", reason: "dead cross", price: candles[18].close, filled: true },
    ],
  };
}

function isBlockedWriteConsoleNoise(text, locationUrl) {
  if (!/ERR_BLOCKED_BY_CLIENT|net::ERR_FAILED/i.test(text)) return false;
  if (!locationUrl) return false;
  if (abortedWriteUrls.has(locationUrl)) return true;
  for (const url of abortedWriteUrls) {
    if (locationUrl.startsWith(url) || url.startsWith(locationUrl)) return true;
  }
  return false;
}

function attachObservers(page, bucket) {
  const record = {
    consoleErrors: [],
    pageErrors: [],
    httpErrors: [],
    httpResponses: [],
  };
  page.on("console", (message) => {
    if (message.type() !== "error") return;
    const text = message.text();
    const locationUrl = message.location()?.url || "";
    if (isBlockedWriteConsoleNoise(text, locationUrl)) return;
    record.consoleErrors.push(text.slice(0, 300));
  });
  page.on("pageerror", (error) => {
    record.pageErrors.push(String(error?.message || error).slice(0, 300));
  });
  page.on("response", (response) => {
    const status = response.status();
    const url = response.url();
    record.httpResponses.push({ url, status });
    if (status >= 400) record.httpErrors.push({ url, status });
  });
  if (bucket) bucket.push(record);
  return record;
}

function pushObserverFailures(prefix, record) {
  for (const message of record.consoleErrors) fail(`${prefix} console.error`, message);
  for (const message of record.pageErrors) fail(`${prefix} pageerror`, message);
  for (const entry of record.httpErrors) fail(`${prefix} HTTP ${entry.status}`, entry.url);
}

async function guardRoute(route) {
  const request = route.request();
  if (!WRITE_METHODS.has(request.method())) return route.continue();
  const url = request.url();
  const entry = { method: request.method(), url, blocked: true };
  blockedWrites.push(entry);
  if (guardState.allowSignalPreviewFixture && url.includes("/api/strategy/signal-preview")) {
    entry.handled = "local-fixture";
    return route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(makeSignalPreviewFixture()),
    });
  }
  entry.handled = "aborted";
  abortedWriteUrls.add(url);
  return route.abort("blockedbyclient");
}

async function newGuardedPage(context) {
  const page = await context.newPage();
  await page.route("**/*", guardRoute);
  return page;
}

async function createContext(browser, profile) {
  const context = await browser.newContext({
    viewport: { width: profile.width, height: profile.height },
    ...(profile.mobile ? { hasTouch: true } : {}),
  });
  await context.addInitScript((theme) => {
    try {
      window.localStorage.setItem("ds-theme", theme);
    } catch {
      // storage may be unavailable in a bootstrap document
    }
  }, profile.theme);
  return context;
}

async function settlePage(page, timeout = 6000) {
  await page.waitForLoadState("networkidle", { timeout }).catch(() => {});
  await page.waitForTimeout(350);
}

async function waitForThemeHydration(page, theme, timeout = 10000) {
  await page
    .waitForFunction(
      (expectedTheme) =>
        Boolean(
          document.querySelector(
            '.ds-global-frame[data-theme="' + expectedTheme + '"]',
          ),
        ),
      theme,
      { timeout },
    )
    .catch(() => {});
}

async function checkMobileNav(page, label, route) {
  const geometry = await page.evaluate(() => {
    const nav = document.querySelector(".ds-backtester-mobile-nav");
    if (!nav) return { navFound: false };
    const navRect = nav.getBoundingClientRect();
    const items = [...nav.querySelectorAll("a")].map((anchor) => {
      const rect = anchor.getBoundingClientRect();
      const labelSpan = anchor.lastElementChild?.getBoundingClientRect?.() || null;
      return {
        label: anchor.lastElementChild?.textContent?.trim() || "",
        text: anchor.textContent?.trim() || "",
        left: rect.left,
        right: rect.right,
        top: rect.top,
        bottom: rect.bottom,
        width: rect.width,
        height: rect.height,
        scrollWidth: anchor.scrollWidth,
        clientWidth: anchor.clientWidth,
        labelLeft: labelSpan?.left ?? null,
        labelRight: labelSpan?.right ?? null,
      };
    });
    const badge = nav.querySelector(".ds-backtester-mobile-nav-badge");
    let badgeInfo = null;
    if (badge) {
      const rect = badge.getBoundingClientRect();
      const labelSpan = items.length ? nav.querySelectorAll("a")[items.length - 1]?.lastElementChild?.getBoundingClientRect?.() : null;
      badgeInfo = {
        text: badge.textContent?.trim() || "",
        visible: rect.width > 0 && rect.height > 0,
        left: rect.left,
        right: rect.right,
        top: rect.top,
        bottom: rect.bottom,
        width: rect.width,
        height: rect.height,
        lastLabel: labelSpan
          ? { left: labelSpan.left, right: labelSpan.right, top: labelSpan.top, bottom: labelSpan.bottom }
          : null,
      };
    }
    return {
      navFound: true,
      viewport: { width: window.innerWidth, height: window.innerHeight },
      nav: { left: navRect.left, right: navRect.right, top: navRect.top, bottom: navRect.bottom, width: navRect.width },
      items,
      badge: badgeInfo,
      docOverflowPx: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    };
  });

  const result = { route, ...geometry, checks: { itemsFit: false, badgeOverlap: false, docOverflowZero: false } };
  if (!geometry.navFound) {
    fail(`mobile ${label}`, `${route}: mobile navigation not found`);
    return result;
  }
  const expectedLabels = ["전략", "백테스트", "종목", "데이터"];
  const observedLabels = geometry.items.map((item) => item.label);
  result.expectedLabels = expectedLabels;
  result.observedLabels = observedLabels;
  if (geometry.items.length !== 4) {
    fail(`mobile ${label}`, `${route}: expected 4 nav tabs, found ${geometry.items.length}`);
  }
  if (
    observedLabels.length !== expectedLabels.length ||
    expectedLabels.some((expectedLabel, index) => observedLabels[index] !== expectedLabel)
  ) {
    fail(`mobile ${label}`, `${route}: mobile tab labels mismatch: expected ${JSON.stringify(expectedLabels)}, got ${JSON.stringify(observedLabels)}`);
  }
  const tolerance = 0.75;
  const clippedItems = geometry.items
    .map((item, index) => ({ index, ...item }))
    .filter((item) => {
      const horizontalInside =
        item.width > 0 &&
        item.height > 0 &&
        item.left >= geometry.nav.left - tolerance &&
        item.right <= geometry.nav.right + tolerance &&
        item.right <= geometry.viewport.width + tolerance &&
        item.left >= -tolerance;
      const textInside =
        (item.labelLeft === null || item.labelLeft >= item.left - tolerance) &&
        (item.labelRight === null || item.labelRight <= item.right + tolerance);
      const noScroll = item.scrollWidth <= item.clientWidth + 1;
      return !(horizontalInside && textInside && noScroll);
    });
  result.clippedItems = clippedItems;
  result.checks.itemsFit =
    geometry.items.length === 4 &&
    observedLabels.length === expectedLabels.length &&
    expectedLabels.every((expectedLabel, index) => observedLabels[index] === expectedLabel) &&
    clippedItems.length === 0;
  if (!result.checks.itemsFit) {
    fail(`mobile ${label}`, `${route}: clipped bottom tabs ${JSON.stringify(clippedItems.map((item) => item.label || item.text))}`);
  }

  result.checks.docOverflowZero = geometry.docOverflowPx <= 0;
  if (!result.checks.docOverflowZero) {
    fail(`mobile ${label}`, `${route}: docOverflow=${geometry.docOverflowPx}px`);
  }

  if (geometry.badge) {
    const badge = geometry.badge;
    const overlaps = [];
    const intersects = (a, b) => {
      const width = Math.min(a.right, b.right) - Math.max(a.left, b.left);
      const height = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
      return width > 0.5 && height > 0.5;
    };
    if (!badge.visible) {
      fail(`mobile ${label}`, `${route}: mobile nav badge is not visible`);
    }
    const badgeBox = { left: badge.left, right: badge.right, top: badge.top, bottom: badge.bottom };
    const insideNav =
      badge.left >= geometry.nav.left - tolerance &&
      badge.right <= geometry.nav.right + tolerance &&
      badge.top >= geometry.nav.top - tolerance &&
      badge.bottom <= geometry.nav.bottom + tolerance;
    if (!insideNav) overlaps.push("outside-nav");
    geometry.items.slice(0, -1).forEach((item, index) => {
      if (intersects(badgeBox, item)) overlaps.push(`tab-${index + 1}`);
    });
    if (badge.lastLabel && intersects(badgeBox, badge.lastLabel)) overlaps.push("last-tab-label");
    result.badgeOverlaps = overlaps;
    result.checks.badgeOverlap = badge.visible && overlaps.length === 0;
    if (!result.checks.badgeOverlap) {
      fail(`mobile ${label}`, `${route}: 4th tab(데이터) badge overlap ${JSON.stringify(overlaps)}`);
    }
  } else {
    result.badgeOverlaps = [];
    result.checks.badgeOverlap = true;
  }
  return result;
}

async function runRouteMatrix(browser) {
  const profiles = [
    { id: "desktop-light", width: 1440, height: 900, theme: "light", mobile: false },
    { id: "desktop-dark", width: 1440, height: 900, theme: "dark", mobile: false },
    { id: "mobile-390x844", width: 390, height: 844, theme: "light", mobile: true },
  ];
  const routeResults = [];
  const mobileResults = [];
  for (const profile of profiles) {
    const context = await createContext(browser, profile);
    try {
      for (const route of ROUTES) {
        const page = await newGuardedPage(context);
        const record = attachObservers(page);
        allConsoleErrors.push(record.consoleErrors);
        allPageErrors.push(record.pageErrors);
        allHttpErrors.push(record.httpErrors);
        const label = `${route} [${profile.id}]`;
        const result = { profile: profile.id, route, url: `${BASE_URL}${route}` };
        try {
          const response = await page.goto(`${BASE_URL}${route}`, { waitUntil: "domcontentloaded", timeout: 30000 });
          await waitForThemeHydration(page, profile.theme);
          await settlePage(page);
          if (profile.mobile) {
            await page.waitForSelector(".ds-backtester-mobile-nav-badge", { timeout: 3500 }).catch(() => {});
          }
          const metrics = await page.evaluate((patterns) => {
            const text = document.body?.innerText || "";
            const forbiddenMatches = [];
            for (const item of patterns) {
              const regex = new RegExp(item.pattern);
              const match = regex.exec(text);
              if (match) {
                const start = Math.max(0, match.index - 40);
                forbiddenMatches.push({
                  name: item.name,
                  snippet: text.slice(start, match.index + match[0].length + 60).replace(/\s+/g, " "),
                });
              }
            }
            const frame = document.querySelector(".ds-global-frame");
            const theme = frame?.getAttribute("data-theme") || document.documentElement.getAttribute("data-theme");
            const docOverflowPx = document.documentElement.scrollWidth - document.documentElement.clientWidth;
            const operatorTokenCount = (text.match(/운영자 토큰/g) || []).length;
            const passwordInputCount = document.querySelectorAll('input[type="password"]').length;
            const sidebar = document.querySelector(".ds-backtester-sidebar");
            const sidebarRect = sidebar?.getBoundingClientRect();
            const sidebarStyle = sidebar ? getComputedStyle(sidebar) : null;
            const sidebarVisible = Boolean(
              sidebar &&
                sidebarStyle &&
                sidebarStyle.display !== "none" &&
                sidebarStyle.visibility !== "hidden" &&
                sidebarRect &&
                sidebarRect.width > 0 &&
                sidebarRect.height > 0,
            );
            const sidebarGroups = sidebar
              ? [...sidebar.querySelectorAll(".ds-sidebar-group")]
                  .map((element) => element.textContent?.trim() || "")
                  .filter(Boolean)
              : [];
            const auxLink = sidebar
              ? [...sidebar.querySelectorAll("a")].find((anchor) =>
                  (anchor.textContent || "").includes("실매매 화면으로"),
                ) || null
              : null;
            const auxRect = auxLink?.getBoundingClientRect();
            const auxStyle = auxLink ? getComputedStyle(auxLink) : null;
            const auxVisible = Boolean(
              auxLink &&
                auxStyle &&
                auxStyle.display !== "none" &&
                auxStyle.visibility !== "hidden" &&
                auxRect &&
                auxRect.width > 0 &&
                auxRect.height > 0,
            );
            const bareDsBtns = [...document.querySelectorAll(".ds-btn")].filter((element) => {
              const className = String(element.className || "");
              return !/\bds-btn--(primary|secondary|utility|ghost|danger)\b/.test(className);
            });
            return {
              forbiddenMatches,
              theme,
              docOverflowPx,
              operatorTokenCount,
              passwordInputCount,
              bareDsBtnCount: bareDsBtns.length,
              bareDsBtnSamples: bareDsBtns.slice(0, 5).map((element) => ({
                tag: element.tagName,
                className: String(element.className || ""),
                text: (element.textContent || "").trim().slice(0, 80),
              })),
              sidebar: {
                visible: sidebarVisible,
                groups: sidebarGroups,
                auxVisible,
                auxHref: auxLink?.getAttribute("href") || null,
              },
            };
          }, FORBIDDEN_TEXT_PATTERNS);
          result.status = response ? response.status() : null;
          result.theme = metrics.theme;
          result.forbiddenMatches = metrics.forbiddenMatches;
          result.docOverflowPx = metrics.docOverflowPx;
          result.operatorTokenCount = metrics.operatorTokenCount;
          result.passwordInputCount = metrics.passwordInputCount;
          result.bareDsBtnCount = metrics.bareDsBtnCount;
          result.bareDsBtnSamples = metrics.bareDsBtnSamples;
          result.sidebar = metrics.sidebar;
          result.consoleErrors = record.consoleErrors;
          result.pageErrors = record.pageErrors;
          result.httpErrors = record.httpErrors;
          if (result.status !== 200) fail(`route ${label}`, `HTTP ${result.status}`);
          for (const message of record.consoleErrors) fail(`route ${label} console.error`, message);
          for (const message of record.pageErrors) fail(`route ${label} pageerror`, message);
          for (const entry of record.httpErrors) fail(`route ${label} HTTP ${entry.status}`, entry.url);
          if (metrics.forbiddenMatches.length > 0) {
            fail(`route ${label} visible text`, JSON.stringify(metrics.forbiddenMatches));
          }
          if (metrics.docOverflowPx > 0) fail(`route ${label} horizontal overflow`, `${metrics.docOverflowPx}px`);
          if (metrics.theme !== profile.theme) {
            fail(`route ${label} theme`, `expected ${profile.theme}, got ${metrics.theme}`);
          }
          if (metrics.operatorTokenCount > 0) {
            fail(`route ${label}`, `운영자 토큰 text count=${metrics.operatorTokenCount}`);
          }
          if (metrics.passwordInputCount > 0) {
            fail(`route ${label}`, `password input count=${metrics.passwordInputCount}`);
          }
          if (metrics.bareDsBtnCount > 0) {
            fail(`route ${label}`, `bare .ds-btn without color modifier count=${metrics.bareDsBtnCount}: ${JSON.stringify(metrics.bareDsBtnSamples)}`);
          }
          if (!profile.mobile) {
            const expectedGroups = ["만들고 검증하기", "데이터"];
            const hasExpectedGroups =
              metrics.sidebar.groups.length === expectedGroups.length &&
              expectedGroups.every((groupLabel) => metrics.sidebar.groups.includes(groupLabel));
            if (!metrics.sidebar.visible) fail(`route ${label}`, "desktop sidebar is not visible");
            if (!hasExpectedGroups) {
              fail(
                `route ${label}`,
                `sidebar groups mismatch: expected ${JSON.stringify(expectedGroups)}, got ${JSON.stringify(metrics.sidebar.groups)}`,
              );
            }
            if (!metrics.sidebar.auxVisible) {
              fail(`route ${label}`, "desktop sidebar 보조 링크(실매매 화면으로) is not visible");
            }
            if (!metrics.sidebar.auxHref) {
              fail(`route ${label}`, "desktop sidebar 보조 링크(실매매 화면으로) has no href");
            }
          }
          if (profile.mobile) {
            const mobile = await checkMobileNav(page, profile.id, route);
            mobileResults.push(mobile);
          }
        } catch (error) {
          result.error = String(error?.message || error);
          fail(`route ${label}`, result.error);
        } finally {
          result.consoleErrors = record.consoleErrors;
          result.pageErrors = record.pageErrors;
          result.httpErrors = record.httpErrors;
          routeResults.push(result);
          await page.close().catch(() => {});
        }
      }
    } finally {
      await context.close().catch(() => {});
    }
  }
  return { routeResults, mobileResults };
}

async function runCollectionTargetsCheck(browser) {
  const viewports = [
    { id: "desktop-1440x900", width: 1440, height: 900 },
    { id: "desktop-1280x800", width: 1280, height: 800 },
  ];
  const results = [];
  for (const viewport of viewports) {
    const context = await createContext(browser, { ...viewport, theme: "light", mobile: false });
    const page = await newGuardedPage(context);
    const record = attachObservers(page);
    allConsoleErrors.push(record.consoleErrors);
    allPageErrors.push(record.pageErrors);
    allHttpErrors.push(record.httpErrors);
    const label = `collection-targets [${viewport.id}]`;
    const result = { viewport: viewport.id, ok: false };
    try {
      const response = await page.goto(`${BASE_URL}/backtest/collection-targets`, { waitUntil: "domcontentloaded", timeout: 30000 });
      await waitForThemeHydration(page, "light");
      await page.waitForSelector('input[role="combobox"], #symbol-omnibox', { state: "visible", timeout: 12000 });
      await settlePage(page);
      const metrics = await page.evaluate(() => {
        const search = document.querySelector("#symbol-omnibox") || document.querySelector('input[role="combobox"]');
        const rect = search?.getBoundingClientRect();
        const style = search ? getComputedStyle(search) : null;
        const searchVisible = Boolean(
          search &&
            rect &&
            rect.width > 0 &&
            rect.height > 0 &&
            style &&
            style.display !== "none" &&
            style.visibility !== "hidden",
        );
        const disabledActionButtons = [...document.querySelectorAll("button:disabled")]
          .filter((button) => /추가|제외/.test(button.textContent || ""))
          .map((button) => ({
            text: (button.textContent || "").trim().slice(0, 80),
            className: String(button.className || ""),
          }));
        return {
          searchVisible,
          searchTop: rect ? rect.top : null,
          searchHeight: rect ? rect.height : null,
          searchBottom: rect ? rect.top + rect.height : null,
          disabledActionButtons,
        };
      });
      result.status = response ? response.status() : null;
      result.search = {
        visible: metrics.searchVisible,
        top: metrics.searchTop,
        height: metrics.searchHeight,
        bottom: metrics.searchBottom,
      };
      result.disabledActionButtons = metrics.disabledActionButtons;
      if (result.status !== 200) fail(label, `HTTP ${result.status}`);
      if (!metrics.searchVisible) fail(label, "종목 검색창 not visible");
      if (metrics.searchBottom === null || metrics.searchBottom > 440) {
        fail(label, `종목 검색창 bottom=${metrics.searchBottom}px exceeds 440px`);
      }
      if (metrics.disabledActionButtons.length > 0) {
        fail(label, `disabled 추가/제외 buttons on initial load: ${JSON.stringify(metrics.disabledActionButtons)}`);
      }
      result.ok =
        result.status === 200 &&
        metrics.searchVisible &&
        metrics.searchBottom !== null &&
        metrics.searchBottom <= 440 &&
        metrics.disabledActionButtons.length === 0;
    } catch (error) {
      result.error = String(error?.message || error);
      fail(label, result.error);
    } finally {
      pushObserverFailures(`collection-targets ${viewport.id}`, record);
      result.consoleErrors = record.consoleErrors;
      result.pageErrors = record.pageErrors;
      result.httpErrors = record.httpErrors;
      results.push(result);
      await page.close().catch(() => {});
      await context.close().catch(() => {});
    }
  }
  return { ok: results.every((item) => item.ok), viewports: results };
}

async function readPreviewFields(page) {
  return page.evaluate(() => {
    const panel = document.querySelector('[data-testid="backtest-signal-preview"]');
    if (!panel) return null;
    const fields = {};
    for (const label of panel.querySelectorAll("label")) {
      const key = label.querySelector(".ds-label")?.textContent?.trim();
      const control = label.querySelector("select,input");
      if (key && control) fields[key] = control.value;
    }
    return {
      market: fields["시장"],
      symbol: fields["종목"],
      timeframe: fields["주기"],
      startDate: fields["시작일"],
      endDate: fields["종료일"],
    };
  });
}

async function waitForPreviewFields(page, expected, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  let last = null;
  while (Date.now() < deadline) {
    last = await readPreviewFields(page);
    if (
      last &&
      last.market === expected.market &&
      last.symbol === expected.symbol &&
      last.timeframe === expected.timeframe &&
      last.startDate === expected.startDate &&
      last.endDate === expected.endDate
    ) {
      return { ok: true, fields: last };
    }
    await page.waitForTimeout(150);
  }
  return { ok: false, fields: last };
}

function parseRgb(color) {
  const match = /rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)/.exec(color || "");
  if (!match) return null;
  return { r: Number(match[1]), g: Number(match[2]), b: Number(match[3]) };
}

function colorLuminance(rgb) {
  if (!rgb) return 0;
  const channel = (value) => {
    const c = value / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b);
}

function contrastRatio(foreground, background) {
  const l1 = colorLuminance(parseRgb(foreground));
  const l2 = colorLuminance(parseRgb(background));
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return (hi + 0.05) / (lo + 0.05);
}

async function readBacktestVerdict(page) {
  return page.evaluate(() => {
    const element = document.querySelector('[data-testid="backtest-executive-verdict"]');
    const headline = document.querySelector('[data-testid="backtest-verdict-headline"]');
    const detail = document.querySelector('[data-testid="backtest-verdict-detail"]');
    const grid = document.querySelector('[data-testid="backtest-kpi-grid"]');
    const items = grid ? [...grid.querySelectorAll(".se-bt-kpi-item")] : [];
    const isVisible = (node) => {
      if (!node) return false;
      const rect = node.getBoundingClientRect();
      const style = getComputedStyle(node);
      return rect.width > 0 && rect.height > 0 && style.display !== "none" && style.visibility !== "hidden";
    };
    return {
      verdictVisible: isVisible(element),
      headline: headline?.textContent?.trim() || "",
      detail: detail?.textContent?.trim() || "",
      kpiGridVisible: isVisible(grid),
      kpiCount: items.length,
      visibleKpiCount: items.filter(isVisible).length,
      kpiItems: items.map((item) => ({
        label: item.querySelector(".se-bt-kpi-label")?.textContent?.trim() || "",
        value: item.querySelector(".se-bt-kpi-value")?.textContent?.trim() || "",
      })),
    };
  });
}

async function runBacktestChecks(browser) {
  const context = await createContext(browser, { width: 1440, height: 900, theme: "light", mobile: false });
  const page = await newGuardedPage(context);
  const record = attachObservers(page);
  allConsoleErrors.push(record.consoleErrors);
  allPageErrors.push(record.pageErrors);
  allHttpErrors.push(record.httpErrors);
  const result = {
    screener: { opened: false, inputCount: 0, clippedCount: 0, clipped: [] },
    signalPreviewSync: { steps: [], ok: false },
    verdict: { steps: [], ok: false },
    recharts: { svgCount: 0, pathCount: 0, badCoords: [], ok: false },
    priceSignalChart: { canvasCount: 0, nonBackgroundPixels: 0, uniqueColors: 0, ok: false },
  };
  try {
    await page.goto(`${BASE_URL}/backtest/backtest`, { waitUntil: "domcontentloaded", timeout: 30000 });
    await waitForThemeHydration(page, "light");
    await settlePage(page);

    // 2a. Screener drawer input clipping (10+ inputs after opening the real drawer).
    const stockTrigger = page.locator('[data-popover="stock"] button.se-bt-popover-trigger').first();
    if ((await stockTrigger.count()) === 0) {
      fail("backtest screener", '[data-popover="stock"] trigger not found');
    } else {
      await stockTrigger.click();
      await page.waitForSelector('[data-popover="stock"] [role="dialog"]', { state: "visible", timeout: 8000 });
      const drawer = page.locator("details.ds-backtest-screener-drawer");
      if ((await drawer.count()) === 0) {
        fail("backtest screener", "screener drawer <details> not found");
      } else {
        const alreadyOpen = await drawer.evaluate((element) => element.open);
        if (!alreadyOpen) {
          await drawer.locator("summary").first().click();
          result.screener.opened = true;
        } else {
          result.screener.opened = true;
        }
        await page.waitForSelector('[data-testid="backtest-screener-drawer"]', { state: "visible", timeout: 8000 });
        await page.waitForTimeout(200);
      }
    }
    const screener = await page.evaluate(() => {
      const root = document.querySelector('[data-testid="backtest-screener-drawer"]');
      if (!root) return { found: false, inputs: [] };
      const inputs = [...root.querySelectorAll("input, select")].map((el) => {
        el.scrollIntoView({ block: "center", inline: "center" });
        const rect = el.getBoundingClientRect();
        const clippedBy = [];
        let parent = el.parentElement;
        while (parent && parent !== document.body) {
          const style = getComputedStyle(parent);
          const parentRect = parent.getBoundingClientRect();
          const clipsX = /(hidden|clip|auto|scroll)/.test(style.overflowX);
          const clipsY = /(hidden|clip)/.test(style.overflowY);
          if (
            clipsX &&
            (rect.left < parentRect.left - 0.5 || rect.right > parentRect.right + 0.5)
          ) {
            clippedBy.push(`x:${parent.className || parent.tagName}`);
          }
          if (
            clipsY &&
            (rect.top < parentRect.top - 0.5 || rect.bottom > parentRect.bottom + 0.5)
          ) {
            clippedBy.push(`y:${parent.className || parent.tagName}`);
          }
          parent = parent.parentElement;
        }
        const outsideViewport =
          rect.width <= 0 ||
          rect.height <= 0 ||
          rect.left < -0.5 ||
          rect.right > window.innerWidth + 0.5 ||
          rect.top < -0.5 ||
          rect.bottom > window.innerHeight + 0.5;
        return {
          name: el.getAttribute("aria-label") || el.placeholder || el.tagName,
          width: rect.width,
          clippedBy,
          outsideViewport,
        };
      });
      return { found: true, inputs };
    });
    result.screener.inputCount = screener.inputs.length;
    if (!screener.found) {
      fail("backtest screener", "ScreenerDrawer panel not found after opening drawer");
    } else if (screener.inputs.length < 10) {
      fail("backtest screener", `expected 10+ screener inputs, found ${screener.inputs.length}`);
    }
    const clipped = screener.inputs.filter((item) => item.outsideViewport || item.clippedBy.length > 0);
    result.screener.clipped = clipped;
    result.screener.clippedCount = clipped.length;
    if (clipped.length > 0) {
      fail("backtest screener", `clipped inputs ${JSON.stringify(clipped)}`);
    }
    await page.keyboard.press("Escape");
    await page
      .waitForFunction(() => !document.querySelector('[data-popover="stock"] [role="dialog"]'), { timeout: 5000 })
      .catch(() => {});
    const stockPopoverClosed = await page.evaluate(() => !document.querySelector('[data-popover="stock"] [role="dialog"]'));
    result.screener.popoverClosed = stockPopoverClosed;
    if (!stockPopoverClosed) {
      fail("backtest screener", "stock popover did not close on Escape");
    }

    // 2b. Completed recent backtest KR <-> US verdict, 4 KPIs, and signal preview sync.
    const jobsPayload = await page.evaluate(async () => {
      const response = await fetch("/api/backtest/jobs");
      if (!response.ok) throw new Error(`jobs HTTP ${response.status}`);
      return response.json();
    });
    const completedJobs = (jobsPayload?.data || [])
      .filter((job) => job.state === "completed" && job.result_available !== false && Array.isArray(job.symbols) && job.symbols.length > 0)
      .sort((a, b) => String(b.created_at || "").localeCompare(String(a.created_at || "")))
      .slice(0, 10);
    const krJob = completedJobs.find((job) => /^\d{6}$/.test(String(job.symbols[0])));
    const usJob = completedJobs.find((job) => /^[A-Za-z][A-Za-z0-9.-]*$/.test(String(job.symbols[0])));
    if (!krJob || !usJob) {
      fail(
        "backtest signal preview sync",
        `completed recent backtests missing KR/US (KR=${Boolean(krJob)}, US=${Boolean(usJob)})`,
      );
    } else {
      guardState.allowSignalPreviewFixture = true;
      const clickJob = async (job, expectedMarket) => {
        const historyTrigger = page.locator(".se-bt-history-wrap button.se-bt-popover-trigger").first();
        await historyTrigger.waitFor({ state: "visible", timeout: 10000 });
        if ((await historyTrigger.getAttribute("aria-expanded")) !== "true") {
          await historyTrigger.click();
        }
        await page.waitForSelector('section[aria-label="최근 실행"]', { state: "visible", timeout: 10000 });
        const section = page.locator('section[aria-label="최근 실행"]');
        const row = section
          .locator(".se-bt-history-item")
          .filter({ hasText: String(job.symbols[0]) })
          .filter({ hasText: String(job.start_date) })
          .filter({ hasText: String(job.end_date) })
          .first();
        const button = row.getByRole("button", { name: "결과 보기", exact: true });
        await button.waitFor({ state: "visible", timeout: 10000 });
        await button.click();
        await page.waitForSelector('[data-testid="backtest-signal-preview"]', { state: "attached", timeout: 20000 });
        const expected = {
          market: expectedMarket,
          symbol: String(job.symbols[0]),
          timeframe: String(job.interval),
          startDate: String(job.start_date),
          endDate: String(job.end_date),
        };
        const observed = await waitForPreviewFields(page, expected, 20000);
        const signalStepTab = page.locator('.se-bt-underline-tabs [role="tab"]').filter({ hasText: "타점 차트" }).first();
        if ((await signalStepTab.count()) > 0) await signalStepTab.click();
        await page
          .waitForFunction(
            () => {
              const panel = document.querySelector('[data-testid="backtest-signal-preview"]');
              return Boolean(panel && panel.offsetParent !== null);
            },
            { timeout: 8000 },
          )
          .catch(() => {});
        const previewVisible = await page.evaluate(() => {
          const panel = document.querySelector('[data-testid="backtest-signal-preview"]');
          return Boolean(panel && panel.offsetParent !== null);
        });
        const verdict = await readBacktestVerdict(page);
        const verdictOk =
          verdict.verdictVisible &&
          verdict.headline.length > 0 &&
          verdict.detail.length > 0 &&
          verdict.kpiGridVisible &&
          verdict.kpiCount === 4 &&
          verdict.visibleKpiCount === 4 &&
          verdict.kpiItems.every((item) => item.label.length > 0 && item.value.length > 0);
        result.signalPreviewSync.steps.push({
          jobId: job.job_id,
          expectedMarket,
          expected,
          observed: observed.fields,
          previewVisible,
          ok: observed.ok && previewVisible,
        });
        result.verdict.steps.push({
          jobId: job.job_id,
          market: expectedMarket,
          ok: verdictOk,
          verdict,
        });
        if (!observed.ok) {
          fail(
            "backtest signal preview sync",
            `${expectedMarket} ${job.job_id}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(observed.fields)}`,
          );
        }
        if (!previewVisible) {
          fail("backtest signal preview sync", `${expectedMarket} ${job.job_id}: signal preview panel is not visible`);
        }
        if (!verdictOk) {
          fail("backtest verdict/KPI", `${expectedMarket} ${job.job_id}: ${JSON.stringify(verdict)}`);
        }
      };
      await clickJob(krJob, "kr");
      await clickJob(usJob, "us");
      await clickJob(krJob, "kr");
      result.signalPreviewSync.ok = result.signalPreviewSync.steps.length === 3 && result.signalPreviewSync.steps.every((step) => step.ok);
      result.verdict.ok = result.verdict.steps.length === 3 && result.verdict.steps.every((step) => step.ok);
    }

    // 2c. Recharts equity SVG paths exist and carry no NaN coordinates.
    const equityTab = page.locator('.se-bt-underline-tabs [role="tab"]').filter({ hasText: "자산 곡선" }).first();
    if ((await equityTab.count()) > 0) {
      await equityTab.click();
    } else {
      fail("backtest recharts", "자산 곡선 result tab not found");
    }
    await page
      .waitForFunction(
        () => document.querySelectorAll('[role="tabpanel"]:not([hidden]) .recharts-wrapper svg path').length > 0,
        { timeout: 12000 },
      )
      .catch(() => {});
    await page.waitForTimeout(300);
    const recharts = await page.evaluate(() => {
      const wrappers = [...document.querySelectorAll('[role="tabpanel"]:not([hidden]) .recharts-wrapper')];
      const paths = wrappers.flatMap((wrapper) => [...wrapper.querySelectorAll("svg path")]);
      const badCoords = [];
      for (const pathNode of paths) {
        const attributes = ["d", "x", "y", "x1", "y1", "x2", "y2", "cx", "cy", "width", "height"];
        for (const attr of attributes) {
          const value = pathNode.getAttribute(attr);
          if (value && /NaN|Infinity|undefined/.test(value)) {
            badCoords.push({ attr, value: value.slice(0, 120) });
          }
        }
      }
      return { svgCount: wrappers.length, pathCount: paths.length, badCoords };
    });
    result.recharts.svgCount = recharts.svgCount;
    result.recharts.pathCount = recharts.pathCount;
    result.recharts.badCoords = recharts.badCoords;
    result.recharts.ok = recharts.pathCount > 0 && recharts.badCoords.length === 0;
    if (recharts.pathCount === 0) fail("backtest recharts", "no Recharts SVG paths found");
    if (recharts.badCoords.length > 0) fail("backtest recharts", `NaN coordinates ${JSON.stringify(recharts.badCoords)}`);

    // 2d. PriceSignalChart canvas renders non-background pixels and >= 2 distinct colors.
    const signalsTab = page.locator('.se-bt-underline-tabs [role="tab"]').filter({ hasText: "타점 차트" }).first();
    if ((await signalsTab.count()) > 0) {
      await signalsTab.click();
    } else {
      fail("backtest price signal chart", "타점 차트 result tab not found");
    }
    const previewPanel = page.locator('[data-testid="backtest-signal-preview"]');
    if ((await previewPanel.count()) === 0) {
      fail("backtest price signal chart", "signal preview panel not visible");
    } else {
      await page.waitForTimeout(1200);
      const hasVisibleCanvas = await page.evaluate(() => {
        const panel = document.querySelector('[data-testid="backtest-signal-preview"]');
        const figure = panel?.querySelector("figure");
        const canvases = figure ? [...figure.querySelectorAll("canvas")] : [];
        return canvases.some((canvas) => canvas.width > 0 && canvas.height > 0 && canvas.getBoundingClientRect().width > 0);
      });
      if (!hasVisibleCanvas) {
        const runButton = previewPanel.getByRole("button", { name: "미리보기 실행", exact: true });
        if ((await runButton.count()) > 0 && !(await runButton.isDisabled())) {
          await runButton.click();
        }
      }
      try {
        await page.waitForFunction(
          () => {
            const panel = document.querySelector('[data-testid="backtest-signal-preview"]');
            const figure = panel?.querySelector("figure");
            const canvases = figure ? [...figure.querySelectorAll("canvas")] : [];
            return canvases.some((canvas) => canvas.width > 0 && canvas.height > 0 && canvas.getBoundingClientRect().width > 0);
          },
          { timeout: 12000 },
        );
        await page.waitForTimeout(900);
        const pixels = await page.evaluate(() => {
          const canvases = [...document.querySelectorAll('[data-testid="backtest-signal-preview"] canvas')];
          let nonBackgroundPixels = 0;
          let opaquePixels = 0;
          const colors = new Set();
          for (const canvas of canvases) {
            const width = canvas.width;
            const height = canvas.height;
            if (!width || !height) continue;
            let data;
            try {
              data = canvas.getContext("2d").getImageData(0, 0, width, height).data;
            } catch {
              continue;
            }
            const histogram = new Map();
            for (let i = 0; i < data.length; i += 4) {
              const alpha = data[i + 3];
              if (alpha < 24) continue;
              opaquePixels += 1;
              const key = (data[i] << 16) | (data[i + 1] << 8) | data[i + 2];
              histogram.set(key, (histogram.get(key) || 0) + 1);
            }
            let dominant = -1;
            let dominantCount = -1;
            for (const [color, count] of histogram) {
              if (count > dominantCount) {
                dominant = color;
                dominantCount = count;
              }
            }
            for (const [color, count] of histogram) {
              if (color !== dominant || histogram.size === 1) {
                colors.add(color);
                nonBackgroundPixels += color === dominant ? 0 : count;
              }
            }
          }
          return {
            canvasCount: canvases.length,
            opaquePixels,
            nonBackgroundPixels,
            uniqueColors: colors.size,
          };
        });
        result.priceSignalChart = {
          ...pixels,
          ok: pixels.canvasCount > 0 && pixels.nonBackgroundPixels > 0 && pixels.uniqueColors >= 2,
        };
        if (pixels.canvasCount === 0) fail("backtest price signal chart", "no <canvas> elements");
        if (pixels.nonBackgroundPixels <= 0) fail("backtest price signal chart", "no non-background pixels");
        if (pixels.uniqueColors < 2) {
          fail("backtest price signal chart", `expected >= 2 distinct colors, got ${pixels.uniqueColors}`);
        }
        if (!result.priceSignalChart.ok) {
          fail("backtest price signal chart", JSON.stringify(result.priceSignalChart));
        }
      } catch (error) {
        fail("backtest price signal chart", String(error?.message || error));
      }
    }
  } catch (error) {
    fail("backtest checks", String(error?.message || error));
  } finally {
    guardState.allowSignalPreviewFixture = false;
    pushObserverFailures("backtest page", record);
    result.consoleErrors = record.consoleErrors;
    result.pageErrors = record.pageErrors;
    result.httpErrors = record.httpErrors;
    await page.close().catch(() => {});
    await context.close().catch(() => {});
  }
  return result;
}

async function runStrategiesGraphChecks(browser) {
  const results = [];
  for (const theme of ["light", "dark"]) {
    const context = await createContext(browser, { width: 1440, height: 900, theme, mobile: false });
    const page = await newGuardedPage(context);
    const record = attachObservers(page);
    allConsoleErrors.push(record.consoleErrors);
    allPageErrors.push(record.pageErrors);
    allHttpErrors.push(record.httpErrors);
    const label = `strategies graph [${theme}]`;
    const result = { theme, ok: false };
    try {
      await page.goto(`${BASE_URL}/backtest/strategies`, { waitUntil: "domcontentloaded", timeout: 30000 });
      await waitForThemeHydration(page, theme);
      await settlePage(page);
      const intentSummary = await page.evaluate(() => {
        const card = document.querySelector('[data-testid="strategy-intent-summary"]');
        if (!card) return { present: false, visible: false, hasHeading: false, text: "" };
        const rect = card.getBoundingClientRect();
        const style = getComputedStyle(card);
        const text = card.innerText || "";
        return {
          present: true,
          visible:
            rect.width > 0 &&
            rect.height > 0 &&
            style.display !== "none" &&
            style.visibility !== "hidden",
          hasHeading: text.includes("요약:"),
          text: text.slice(0, 240),
        };
      });
      result.intentSummary = intentSummary;
      if (!intentSummary.visible || !intentSummary.hasHeading) {
        fail("strategies intent summary", JSON.stringify(intentSummary));
      }
      const advanced = page.locator("details.se-advanced").first();
      await advanced.waitFor({ state: "attached", timeout: 8000 });
      const advancedOpen = await advanced.evaluate((element) => element.open);
      if (!advancedOpen) {
        await advanced.locator("summary").first().click();
      }
      const structureButton = page.getByRole("button", { name: "구조도 보기", exact: true }).first();
      await structureButton.waitFor({ state: "visible", timeout: 8000 });
      await structureButton.click();
      await page.waitForSelector("#strategy-stage-graph", { timeout: 8000 });
      const switchButton = page.getByRole("button", { name: "노드 편집으로 전환", exact: true });
      if ((await switchButton.count()) > 0 && (await switchButton.isVisible())) {
        await switchButton.click();
      }
      await page.waitForSelector('[data-testid="graph-canvas"] [role="application"][aria-label="전략 노드 그래프 캔버스"]', { timeout: 10000 });
      await page.waitForTimeout(500);

      const readGraph = () =>
        page.evaluate(() => {
          const root = document.querySelector('[data-testid="graph-canvas"]');
          const canvas = root?.querySelector('[role="application"][aria-label="전략 노드 그래프 캔버스"]');
          if (!root || !canvas) return null;
          const canvasRect = canvas.getBoundingClientRect();
          const canvasStyle = getComputedStyle(canvas);
          const nodes = [...canvas.querySelectorAll('[role="button"][aria-label^="노드 "]')].map((node) => {
            const rect = node.getBoundingClientRect();
            const style = getComputedStyle(node);
            const title = node.children[1] || null;
            const titleStyle = title ? getComputedStyle(title) : null;
            return {
              label: node.getAttribute("aria-label"),
              inside:
                rect.left >= canvasRect.left - 0.5 &&
                rect.top >= canvasRect.top - 0.5 &&
                rect.right <= canvasRect.right + 0.5 &&
                rect.bottom <= canvasRect.bottom + 0.5,
              borderLeftWidth: style.borderLeftWidth,
              backgroundColor: style.backgroundColor,
              titleColor: titleStyle?.color || style.color,
              titleBackground: style.backgroundColor,
              title: title?.textContent || "",
            };
          });
          const ports = [...canvas.querySelectorAll(".se-graph-port")].map((port) => {
            const rect = port.getBoundingClientRect();
            const style = getComputedStyle(port);
            return {
              offsetWidth: port.offsetWidth,
              offsetHeight: port.offsetHeight,
              renderedWidth: rect.width,
              renderedHeight: rect.height,
              borderRadius: style.borderRadius,
            };
          });
          const toolbar = root.querySelector('[role="toolbar"]');
          const zoomLabel = toolbar
            ? [...toolbar.querySelectorAll("span")].find((span) => /%$/.test(span.textContent || ""))?.textContent?.trim() || ""
            : "";
          const rawControls = [...document.querySelectorAll("#strategy-stage-graph button, #strategy-stage-graph select, #strategy-stage-graph input, #strategy-stage-graph textarea")]
            .filter((element) => !element.closest(".se-graph-port"))
            .filter((element) => {
              const tag = element.tagName;
              const className = String(element.className || "");
              if (tag === "BUTTON") return !/\bds-btn\b/.test(className);
              if (tag === "SELECT") return !/\bds-select\b/.test(className);
              return !/\bds-input\b/.test(className);
            })
            .map((element) => ({ tag: element.tagName, className: String(element.className || "") }));
          return {
            canvasBackground: canvasStyle.backgroundColor,
            nodes,
            ports,
            zoomLabel,
            rawControls,
            fitButtonCount: [...root.querySelectorAll("button")].filter((button) => button.textContent?.trim() === "전체 맞춤").length,
          };
        });

      const initial = await readGraph();
      if (!initial) throw new Error("graph canvas not rendered after switching to node editing");
      const initialAllInside = initial.nodes.length > 0 && initial.nodes.every((node) => node.inside);
      const borderOk = initial.nodes.length > 0 && initial.nodes.every((node) => node.borderLeftWidth === "6px");
      const portsOk =
        initial.ports.length > 0 &&
        initial.ports.every((port) => {
          const radius = parseFloat(port.borderRadius);
          return (
            Math.abs(port.offsetWidth - 14) <= 1 &&
            Math.abs(port.offsetHeight - 14) <= 1 &&
            port.renderedWidth > 0 &&
            Math.abs(port.renderedWidth - port.renderedHeight) <= 1 &&
            Number.isFinite(radius) &&
            radius >= 6.5
          );
        });
      const contrasts = initial.nodes.map((node) => ({
        label: node.label,
        ratio: Number(contrastRatio(node.titleColor, node.titleBackground).toFixed(2)),
      }));
      const contrastOk = contrasts.length > 0 && contrasts.every((item) => item.ratio >= 4.5);
      const canvasDarkness = Number(colorLuminance(parseRgb(initial.canvasBackground)).toFixed(4));
      const darkCanvasOk = theme !== "dark" || canvasDarkness < 0.08;
      const rawControlsOk = initial.rawControls.length === 0;
      const fitButtonOk = initial.fitButtonCount === 1;

      let fitCheck = { initialZoom: initial.zoomLabel, zoomedLabel: "", fitZoom: "", allInsideAfterFit: false, changedOnZoom: false };
      try {
        const zoomIn = page.getByRole("button", { name: "확대", exact: true });
        const fitButton = page.getByRole("button", { name: "전체 맞춤", exact: true });
        await zoomIn.click();
        await zoomIn.click();
        await page.waitForFunction(
          (initialZoom) => {
            const root = document.querySelector('[data-testid="graph-canvas"]');
            const toolbar = root?.querySelector('[role="toolbar"]');
            const zoomLabel = toolbar ? [...toolbar.querySelectorAll("span")].find((span) => /%$/.test(span.textContent || ""))?.textContent?.trim() || "" : "";
            return zoomLabel !== initialZoom;
          },
          initial.zoomLabel,
          { timeout: 3000 },
        ).catch(() => {});
        const zoomed = await readGraph();
        fitCheck.zoomedLabel = zoomed?.zoomLabel || "";
        fitCheck.changedOnZoom = Boolean(zoomed && zoomed.zoomLabel !== initial.zoomLabel);
        await fitButton.click();
        await page.waitForTimeout(250);
        const fitted = await readGraph();
        fitCheck.fitZoom = fitted?.zoomLabel || "";
        fitCheck.allInsideAfterFit = Boolean(fitted && fitted.nodes.length > 0 && fitted.nodes.every((node) => node.inside));
        fitCheck.restoredZoom = fitted?.zoomLabel === initial.zoomLabel;
      } catch (error) {
        fitCheck.error = String(error?.message || error);
      }

      result.metrics = {
        canvasBackground: initial.canvasBackground,
        canvasDarkness,
        nodeCount: initial.nodes.length,
        portCount: initial.ports.length,
        initialAllInside,
        borderOk,
        portsOk,
        contrasts,
        contrastOk,
        darkCanvasOk,
        rawControls: initial.rawControls,
        rawControlsOk,
        fitButtonOk,
        fitCheck,
      };
      result.ok =
        intentSummary.visible &&
        intentSummary.hasHeading &&
        initialAllInside &&
        borderOk &&
        portsOk &&
        contrastOk &&
        darkCanvasOk &&
        rawControlsOk &&
        fitButtonOk &&
        fitCheck.allInsideAfterFit &&
        fitCheck.changedOnZoom;
      if (!intentSummary.visible || !intentSummary.hasHeading) {
        fail(label, `strategy intent summary card missing: ${JSON.stringify(intentSummary)}`);
      }
      if (!initialAllInside) fail(label, `initial nodes not all in canvas: ${JSON.stringify(initial.nodes)}`);
      if (!borderOk) fail(label, `borderLeftWidth not 6px: ${JSON.stringify(initial.nodes.map((node) => node.borderLeftWidth))}`);
      if (!portsOk) fail(label, `port size/shape mismatch: ${JSON.stringify(initial.ports)}`);
      if (!contrastOk) fail(label, `node title contrast below 4.5:1: ${JSON.stringify(contrasts)}`);
      if (!darkCanvasOk) fail(label, `dark canvas background not dark: ${initial.canvasBackground} luminance=${canvasDarkness}`);
      if (!rawControlsOk) fail(label, `bare raw controls in GraphEditor: ${JSON.stringify(initial.rawControls)}`);
      if (!fitButtonOk) fail(label, `전체 맞춤 button count=${initial.fitButtonCount}`);
      if (!fitCheck.allInsideAfterFit || !fitCheck.changedOnZoom || fitCheck.error) {
        fail(label, `전체 맞춤 behavior failed: ${JSON.stringify(fitCheck)}`);
      }
    } catch (error) {
      result.error = String(error?.message || error);
      fail(label, result.error);
    } finally {
      pushObserverFailures(`strategies ${theme}`, record);
      result.consoleErrors = record.consoleErrors;
      result.pageErrors = record.pageErrors;
      result.httpErrors = record.httpErrors;
      results.push(result);
      await page.close().catch(() => {});
      await context.close().catch(() => {});
    }
  }
  return results;
}

async function runCandleStoreCheck(browser) {
  const context = await createContext(browser, { width: 1440, height: 900, theme: "light", mobile: false });
  const page = await newGuardedPage(context);
  const record = attachObservers(page);
  allConsoleErrors.push(record.consoleErrors);
  allPageErrors.push(record.pageErrors);
  allHttpErrors.push(record.httpErrors);
  const result = {
    summaryStatuses: [],
    quickCheck: { visible: false },
    progressRows: { visible: false, rowCount: 0, markets: [], rowsVisible: false },
    attention: { visible: false },
    details: {
      found: false,
      initialOpen: null,
      matrixVisibleAfterOpen: false,
      heading: "",
      tableCount: 0,
      rowCount: 0,
    },
    ok: false,
  };
  try {
    const summaryResponsePromise = page
      .waitForResponse(
        (response) =>
          response.url().includes("/api/candles/ingestion/summary") &&
          response.request().method() === "GET",
        { timeout: 20000 },
      )
      .catch(() => null);
    await page.goto(`${BASE_URL}/backtest/markets/candle-store`, { waitUntil: "domcontentloaded", timeout: 30000 });
    await waitForThemeHydration(page, "light");
    await summaryResponsePromise;
    await page.waitForSelector('section[aria-label="종목 퀵 체크"]', { state: "visible", timeout: 15000 });
    await page
      .waitForFunction(
        () =>
          Boolean(document.querySelector('[aria-label="국내·미국 최신화 진행"] [data-market-row="kr"]')) &&
          Boolean(document.querySelector('[aria-label="국내·미국 최신화 진행"] [data-market-row="us"]')),
        { timeout: 15000 },
      )
      .catch(() => {});
    await settlePage(page);
    result.summaryStatuses = record.httpResponses
      .filter((entry) => entry.url.includes("/api/candles/ingestion/summary"))
      .map((entry) => entry.status);

    const initial = await page.evaluate(() => {
      const isVisible = (node) => {
        if (!node) return false;
        const rect = node.getBoundingClientRect();
        const style = getComputedStyle(node);
        return rect.width > 0 && rect.height > 0 && style.display !== "none" && style.visibility !== "hidden";
      };
      const quick = document.querySelector('section[aria-label="종목 퀵 체크"]');
      const progress = document.querySelector('[aria-label="국내·미국 최신화 진행"]');
      const progressRows = progress ? [...progress.querySelectorAll(".mr-progress-row")] : [];
      const attention = document.querySelector('section[aria-label="확인이 필요해요"]');
      const detailsSummary = [...document.querySelectorAll("details > summary")].find(
        (node) => node.textContent?.trim() === "시장·주기별 상세",
      );
      const details = detailsSummary?.parentElement || null;
      return {
        quickCheck: { visible: isVisible(quick) },
        progressRows: {
          visible: isVisible(progress),
          rowCount: progressRows.length,
          markets: progressRows.map((row) => row.getAttribute("data-market-row") || ""),
          rowsVisible: progressRows.length === 2 && progressRows.every(isVisible),
        },
        attention: { visible: isVisible(attention) },
        details: {
          found: Boolean(details),
          initialOpen: details ? details.open : null,
        },
      };
    });
    result.quickCheck = initial.quickCheck;
    result.progressRows = initial.progressRows;
    result.attention = initial.attention;
    result.details.found = initial.details.found;
    result.details.initialOpen = initial.details.initialOpen;

    const progressRowsOk =
      initial.progressRows.visible &&
      initial.progressRows.rowCount === 2 &&
      initial.progressRows.rowsVisible &&
      ["kr", "us"].every((market) => initial.progressRows.markets.includes(market));
    if (!initial.quickCheck.visible) {
      fail("candle-store", 'section[aria-label="종목 퀵 체크"] is not visible');
    }
    if (!progressRowsOk) {
      fail("candle-store", `KR/US progress rows invalid: ${JSON.stringify(initial.progressRows)}`);
    }
    if (!initial.attention.visible) {
      fail("candle-store", 'section[aria-label="확인이 필요해요"] is not visible');
    }
    if (!initial.details.found) {
      fail("candle-store", "시장·주기별 상세 details not found");
    }
    if (initial.details.found && initial.details.initialOpen !== false) {
      fail("candle-store", `시장·주기별 상세 should start collapsed, open=${initial.details.initialOpen}`);
    }

    let after = { matrixVisible: false, heading: "", tableCount: 0, rowCount: 0 };
    if (initial.details.found) {
      await page.locator("details > summary").filter({ hasText: /^시장·주기별 상세$/ }).first().click();
      await page
        .waitForFunction(
          () => {
            const details = [...document.querySelectorAll("details > summary")].find(
              (node) => node.textContent?.trim() === "시장·주기별 상세",
            )?.parentElement;
            const matrix = document.querySelector('section[aria-label="시장 × 봉 주기 수집 현황"]');
            if (!details || !details.open || !matrix) return false;
            const rect = matrix.getBoundingClientRect();
            return rect.width > 0 && rect.height > 0 && matrix.querySelectorAll("tbody tr").length > 0;
          },
          { timeout: 12000 },
        )
        .catch(() => {});
      after = await page.evaluate(() => {
        const matrix = document.querySelector('section[aria-label="시장 × 봉 주기 수집 현황"]');
        const rect = matrix?.getBoundingClientRect();
        const style = matrix ? getComputedStyle(matrix) : null;
        const visible = Boolean(
          matrix &&
            rect &&
            rect.width > 0 &&
            rect.height > 0 &&
            style &&
            style.display !== "none" &&
            style.visibility !== "hidden",
        );
        return {
          matrixVisible: visible,
          heading: matrix?.querySelector("h2")?.textContent?.trim() || "",
          tableCount: matrix ? matrix.querySelectorAll("table").length : 0,
          rowCount: matrix ? matrix.querySelectorAll("tbody tr").length : 0,
        };
      });
    }
    result.details.matrixVisibleAfterOpen = after.matrixVisible;
    result.details.heading = after.heading;
    result.details.tableCount = after.tableCount;
    result.details.rowCount = after.rowCount;

    const has200 = result.summaryStatuses.includes(200);
    const has503 = result.summaryStatuses.includes(503);
    if (!has200) {
      fail("candle-store", `ingestion/summary HTTP 200 not observed: ${JSON.stringify(result.summaryStatuses)}`);
    }
    if (has503) {
      fail("candle-store", `ingestion/summary returned 503: ${JSON.stringify(result.summaryStatuses)}`);
    }
    const matrixOk = after.matrixVisible && after.tableCount > 0 && after.rowCount > 0;
    if (!matrixOk) {
      fail("candle-store", `coverage matrix not shown after opening 시장·주기별 상세: ${JSON.stringify(after)}`);
    }
    result.ok =
      has200 &&
      !has503 &&
      initial.quickCheck.visible &&
      progressRowsOk &&
      initial.attention.visible &&
      initial.details.found &&
      initial.details.initialOpen === false &&
      matrixOk;
  } catch (error) {
    fail("candle-store", String(error?.message || error));
  } finally {
    pushObserverFailures("candle-store page", record);
    result.consoleErrors = record.consoleErrors;
    result.pageErrors = record.pageErrors;
    result.httpErrors = record.httpErrors;
    await page.close().catch(() => {});
    await context.close().catch(() => {});
  }
  return result;
}

async function runProviderBadRowsCheck(browser) {
  const context = await createContext(browser, { width: 1440, height: 900, theme: "light", mobile: false });
  const page = await newGuardedPage(context);
  const record = attachObservers(page);
  allConsoleErrors.push(record.consoleErrors);
  allPageErrors.push(record.pageErrors);
  allHttpErrors.push(record.httpErrors);
  const result = {
    krListStatus: null,
    dataStatusNav: { visible: false, tabCount: 0, labels: [] },
    usListStatus: null,
    switchStatuses: [],
    activeMarketTab: "",
    activeTopTab: "",
    listSection: { visible: false, rowCount: 0, emptyText: "" },
    rowCount: 0,
    activeTab: "",
    has502: false,
    ok: false,
  };
  try {
    const initResponse = page
      .waitForResponse(
        (response) => {
          try {
            const url = new URL(response.url());
            return (
              url.pathname.endsWith("/api/candles/provider-bad-rows") &&
              url.searchParams.get("market") === "kr" &&
              response.request().method() === "GET"
            );
          } catch {
            return false;
          }
        },
        { timeout: 15000 },
      )
      .catch(() => null);
    await page.goto(`${BASE_URL}/backtest/provider-bad-rows`, { waitUntil: "domcontentloaded", timeout: 30000 });
    const initialResponse = await initResponse;
    result.krListStatus = initialResponse ? initialResponse.status() : null;
    await page.waitForSelector('nav[aria-label="데이터 상태 보기"]', { state: "visible", timeout: 15000 });
    await page.waitForSelector('[role="tablist"][aria-label="시장"]', { state: "visible", timeout: 15000 });
    await page.waitForSelector('section[aria-label="오류 행 목록"]', { state: "attached", timeout: 15000 });
    await settlePage(page);
    const nav = await page.evaluate(() => {
      const navElement = document.querySelector('nav[aria-label="데이터 상태 보기"]');
      const rect = navElement?.getBoundingClientRect();
      const style = navElement ? getComputedStyle(navElement) : null;
      const visible = Boolean(
        navElement &&
          rect &&
          rect.width > 0 &&
          rect.height > 0 &&
          style &&
          style.display !== "none" &&
          style.visibility !== "hidden",
      );
      const tabs = navElement ? [...navElement.querySelectorAll('[role="tab"]')] : [];
      return {
        visible,
        tabCount: tabs.length,
        labels: tabs.map((tab) => tab.textContent?.trim() || ""),
      };
    });
    result.dataStatusNav = nav;
    if (!nav.visible) fail("provider-bad-rows", 'nav[aria-label="데이터 상태 보기"] not visible');
    if (nav.tabCount !== 3) fail("provider-bad-rows", `데이터 상태 보기 tab count=${nav.tabCount}`);
    if (result.krListStatus !== 200) fail("provider-bad-rows", `KR list HTTP ${result.krListStatus}`);

    const startIndex = record.httpResponses.length;
    const isUsListResponse = (entry) => {
      try {
        const url = new URL(entry.url);
        return (
          url.pathname.endsWith("/api/candles/provider-bad-rows") &&
          url.searchParams.get("market") === "us"
        );
      } catch {
        return false;
      }
    };
    await page
      .locator('[role="tablist"][aria-label="시장"]')
      .getByRole("tab", { name: "미국 주식", exact: true })
      .click();
    const deadline = Date.now() + 20000;
    let usListEntry = null;
    let activeMarketTab = "";
    while (Date.now() < deadline) {
      usListEntry = record.httpResponses.slice(startIndex).find(isUsListResponse) || null;
      activeMarketTab = await page
        .locator('[role="tablist"][aria-label="시장"] [role="tab"][aria-selected="true"]')
        .first()
        .textContent({ timeout: 2000 })
        .then((text) => text?.trim() || "")
        .catch(() => "");
      if (usListEntry && activeMarketTab === "미국 주식") break;
      await page.waitForTimeout(120);
    }
    if (!usListEntry) {
      fail(
        "provider-bad-rows",
        `US list response not observed after tab switch (activeTab=${activeMarketTab}, statuses=${JSON.stringify(record.httpResponses.slice(startIndex).map((entry) => ({ url: entry.url, status: entry.status })))})`,
      );
    }
    result.usListStatus = usListEntry?.status ?? null;
    result.switchStatuses = record.httpResponses
      .slice(startIndex)
      .filter((entry) => entry.url.includes("/api/candles/provider-bad-rows"))
      .map((entry) => ({ url: entry.url, status: entry.status }));
    result.has502 = result.switchStatuses.some((entry) => entry.status === 502);
    await page.waitForSelector('section[aria-label="오류 행 목록"]', { state: "visible", timeout: 10000 }).catch(() => {});
    await page.waitForTimeout(400);
    const observed = await page.evaluate(() => {
      const isVisible = (node) => {
        if (!node) return false;
        const rect = node.getBoundingClientRect();
        const style = getComputedStyle(node);
        return rect.width > 0 && rect.height > 0 && style.display !== "none" && style.visibility !== "hidden";
      };
      const section = document.querySelector('section[aria-label="오류 행 목록"]');
      return {
        activeMarketTab:
          document.querySelector('[role="tablist"][aria-label="시장"] [role="tab"][aria-selected="true"]')?.textContent?.trim() || "",
        activeTopTab:
          document.querySelector('nav[aria-label="데이터 상태 보기"] [role="tab"][aria-selected="true"]')?.textContent?.trim() || "",
        listSectionVisible: isVisible(section),
        rowCount: section ? section.querySelectorAll("tbody tr").length : 0,
        emptyText: section?.querySelector(".mr-status-line")?.textContent?.trim() || "",
      };
    });
    result.activeMarketTab = observed.activeMarketTab;
    result.activeTab = observed.activeMarketTab;
    result.activeTopTab = observed.activeTopTab;
    result.rowCount = observed.rowCount;
    result.listSection = {
      visible: observed.listSectionVisible,
      rowCount: observed.rowCount,
      emptyText: observed.emptyText,
    };
    const listRenderedOk =
      observed.listSectionVisible && (observed.rowCount > 0 || observed.emptyText.length > 0);
    result.ok =
      result.krListStatus === 200 &&
      nav.visible &&
      nav.tabCount === 3 &&
      result.usListStatus === 200 &&
      !result.has502 &&
      observed.activeMarketTab === "미국 주식" &&
      listRenderedOk;
    if (result.usListStatus !== 200) fail("provider-bad-rows", `US list HTTP ${result.usListStatus}`);
    if (result.has502) fail("provider-bad-rows", "502 observed after US tab switch");
    if (observed.activeMarketTab !== "미국 주식") fail("provider-bad-rows", `active market tab=${observed.activeMarketTab}`);
    if (!listRenderedOk) {
      fail("provider-bad-rows", `section[aria-label="오류 행 목록"] not rendered: ${JSON.stringify(result.listSection)}`);
    }
  } catch (error) {
    fail("provider-bad-rows", String(error?.message || error));
  } finally {
    pushObserverFailures("provider-bad-rows page", record);
    result.consoleErrors = record.consoleErrors;
    result.pageErrors = record.pageErrors;
    result.httpErrors = record.httpErrors;
    await page.close().catch(() => {});
    await context.close().catch(() => {});
  }
  return result;
}

async function main() {
  const { chromium } = loadPlaywright();
  const browser = await launchBrowser(chromium);
  let routeMatrix = { routeResults: [], mobileResults: [] };
  let collectionTargets = null;
  let backtest = null;
  let strategiesGraph = [];
  let candleStore = null;
  let providerBadRows = null;
  try {
    routeMatrix = await runRouteMatrix(browser);
    collectionTargets = await runCollectionTargetsCheck(browser);
    backtest = await runBacktestChecks(browser);
    strategiesGraph = await runStrategiesGraphChecks(browser);
    candleStore = await runCandleStoreCheck(browser);
    providerBadRows = await runProviderBadRowsCheck(browser);
  } finally {
    await browser.close().catch(() => {});
  }

  const summary = {
    target: BASE_URL,
    generatedAt: new Date().toISOString(),
    ok: failures.length === 0,
    failures,
    blockedWrites,
    blockedWritesCount: blockedWrites.length,
    consoleErrors: allConsoleErrors.flat(),
    pageErrors: allPageErrors.flat(),
    httpErrors: allHttpErrors.flat(),
    checks: {
      routes: routeMatrix.routeResults,
      mobileNav: routeMatrix.mobileResults,
      collectionTargets,
      backtest,
      strategiesGraph,
      candleStore,
      providerBadRows,
    },
  };
  console.log(JSON.stringify(summary, null, 2));
  if (failures.length > 0) {
    console.error(`BT_UI_GATE_FAILED (${failures.length}):`);
    for (const failure of failures) console.error(`- ${failure}`);
    process.exitCode = 1;
  }
}

main().catch((error) => {
  const message = String(error?.stack || error?.message || error);
  failures.push(`fatal: ${message}`);
  const summary = {
    target: BASE_URL,
    generatedAt: new Date().toISOString(),
    ok: false,
    failures,
    blockedWrites,
    blockedWritesCount: blockedWrites.length,
    consoleErrors: allConsoleErrors.flat(),
    pageErrors: allPageErrors.flat(),
    httpErrors: allHttpErrors.flat(),
    checks: {},
  };
  console.log(JSON.stringify(summary, null, 2));
  console.error(`BT_UI_GATE_FAILED (${failures.length}):`);
  for (const failure of failures) console.error(`- ${failure}`);
  process.exitCode = 1;
});
