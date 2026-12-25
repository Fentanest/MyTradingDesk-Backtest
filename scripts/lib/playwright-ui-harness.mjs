/**
 * Shared Playwright read-only UI regression harness.
 *
 * Both verification scripts use the same write guard, browser discovery and
 * observer/failure plumbing. Repository-specific routes and hooks are passed in
 * through options so each gate keeps its exact behavior.
 */
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

export const WRITE_METHODS = new Set(["POST", "PUT", "PATCH", "DELETE"]);

export function createPlaywrightUiHarness(options = {}) {
  const {
    settle = { waitUntil: "load", timeout: 5000, delayMs: 450 },
    observer = { recordAllResponses: false, skipAbortedResponseUrls: false },
    failOnConsoleErrors = false,
    blockedEntryExtended = false,
    isAllowedWrite = null,
    onBlockedWrite = null,
  } = options;

  const failures = [];
  const blockedWrites = [];
  const allowedReadLifecyclePosts = [];
  const abortedWriteUrls = new Set();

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
        const kindRank = match[1] === "chromium" ? 0 : 1;
        const base = path.join(root, entry.name);
        const probes = [
          path.join(base, "chrome-linux64", "chrome"),
          path.join(base, "chrome-linux", "chrome"),
          path.join(base, "chrome-headless-shell-linux64", "chrome-headless-shell"),
          path.join(base, "chrome-linux", "headless_shell"),
        ];
        for (const executable of probes) {
          if (fs.existsSync(executable)) {
            revisions.push({ version, kindRank, executable, mtime: fs.statSync(executable).mtimeMs });
            break;
          }
        }
      }
    }
    revisions.sort((a, b) => b.version - a.version || a.kindRank - b.kindRank || b.mtime - a.mtime);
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

  async function guardRoute(route) {
    const request = route.request();
    if (!WRITE_METHODS.has(request.method())) return route.continue();
    const url = request.url();
    if (isAllowedWrite && isAllowedWrite(request)) {
      allowedReadLifecyclePosts.push({ method: request.method(), url });
      return route.continue();
    }
    const entry = { method: request.method(), url };
    if (blockedEntryExtended) entry.blocked = true;
    blockedWrites.push(entry);
    if (onBlockedWrite) {
      const handled = await onBlockedWrite({ request, url, entry, route });
      if (handled) return handled;
    }
    if (blockedEntryExtended) entry.handled = "aborted";
    abortedWriteUrls.add(url);
    return route.abort("blockedbyclient");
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

  async function newGuardedPage(context) {
    const page = await context.newPage();
    await page.route("**/*", guardRoute);
    return page;
  }

  function attachObservers(page, bucket) {
    const record = {
      consoleErrors: [],
      pageErrors: [],
      httpErrors: [],
      ...(observer.recordAllResponses ? { httpResponses: [] } : {}),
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
      if (observer.recordAllResponses) record.httpResponses.push({ url, status });
      if (observer.skipAbortedResponseUrls && abortedWriteUrls.has(url)) return;
      if (status >= 400) record.httpErrors.push({ url, status });
    });
    if (bucket) bucket.push(record);
    return record;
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

  async function settlePage(page, timeout = settle.timeout) {
    await page.waitForLoadState(settle.waitUntil, { timeout }).catch(() => {});
    await page.waitForTimeout(settle.delayMs);
  }

  function findForbiddenMatches(text, patterns) {
    const matches = [];
    for (const item of patterns) {
      const regex = new RegExp(item.pattern);
      const match = regex.exec(text);
      if (match) {
        const start = Math.max(0, match.index - 40);
        matches.push({
          name: item.name,
          snippet: text.slice(start, match.index + match[0].length + 60).replace(/\s+/g, " "),
        });
      }
    }
    return matches;
  }

  function pushObserverFailures(prefix, record, result) {
    if (failOnConsoleErrors) {
      for (const message of record.consoleErrors) fail(`${prefix} console.error`, message);
    }
    for (const message of record.pageErrors) fail(`${prefix} pageerror`, message);
    for (const entry of record.httpErrors) fail(`${prefix} HTTP ${entry.status}`, entry.url);
    if (result) {
      result.consoleErrors = record.consoleErrors;
      result.pageErrors = record.pageErrors;
      result.httpErrors = record.httpErrors;
    }
  }

  return {
    failures,
    blockedWrites,
    allowedReadLifecyclePosts,
    abortedWriteUrls,
    fail,
    loadPlaywright,
    findInstalledChromium,
    launchBrowser,
    guardRoute,
    isBlockedWriteConsoleNoise,
    newGuardedPage,
    attachObservers,
    createContext,
    settlePage,
    findForbiddenMatches,
    pushObserverFailures,
  };
}
