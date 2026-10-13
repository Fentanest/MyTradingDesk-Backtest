/**
 * N13 stage-1 표시 계층 회귀.
 *
 * 결론: stage된 세 flavor만 같은-origin 후보에서 열고 색/테마/호가 치수를 DOM
 * 실측으로 판정한다. 후보는 실행 시 고정한 Git tree와 source digest로 증명하고,
 * 저장 테마×OS 네 조합의 열린 menu/toast 및 진입 뒤 125% 배율을 측정한다.
 * 운영 서버 재사용, helper만 통과시키고 실제 config의 발행값 덮어쓰기를 가리는
 * 방식, 테스트에서 높이/행 style 변경, 빈 성공 API 만능 fixture는 실제 회귀를
 * 숨기므로 기각했다. 긴 U10 문구는 이미 렌더된 안내 node의
 * ResizeObserver 자극일 뿐 의미/피드 배선 완료 증거로 쓰지 않는다.
 */

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import type { BrowserContext, Locator, Page, TestInfo } from "@playwright/test";
import { expect, test } from "../support/n13-offline";
import { assertMatchingSourceTrees, assertSourceSelection } from "../support/n13-source-proof.mjs";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";
const artifacts = process.env.N13_ARTIFACT_DIR ?? "/tmp/n13-step1-artifacts";
const repoRoot = "/home/better0101/projects/mytradingdesk";
const tsxLoader = path.join(
  repoRoot,
  "apps/open-trading-api/strategy_builder/frontend/node_modules/tsx/dist/loader.mjs",
);

type Theme = "light" | "dark";

function saveArtifact(testInfo: TestInfo, name: string, value: unknown) {
  const directory = path.join(artifacts, "measurements");
  mkdirSync(directory, { recursive: true });
  writeFileSync(
    path.join(directory, `${testInfo.project.name}-${name}.json`),
    `${JSON.stringify(value, null, 2)}\n`,
  );
}

function importN13Config(
  overrides: Record<string, string> = {},
  omitted: string[] = [],
) {
  const env = { ...process.env, ...overrides };
  for (const name of omitted) delete env[name];
  const result = spawnSync(
    process.execPath,
    ["--import", tsxLoader, "--input-type=module", "-e", "await import('./playwright.n13.config.ts')"],
    { cwd: path.join(repoRoot, "tests/e2e"), env, encoding: "utf8" },
  );
  return {
    status: result.status,
    output: `${result.stdout ?? ""}${result.stderr ?? ""}`,
  };
}

async function seedLocalStorage(page: Page, values: Record<string, string>) {
  await page.addInitScript((entries) => {
    const marker = `__n13_seeded__:${Object.keys(entries).sort().join("|")}`;
    if (sessionStorage.getItem(marker) === "1") return;
    for (const [key, value] of Object.entries(entries)) localStorage.setItem(key, value);
    sessionStorage.setItem(marker, "1");
  }, values);
}

async function expectTheme(page: Page, theme: Theme) {
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
  await expect.poll(() => page.evaluate(() => getComputedStyle(document.documentElement).colorScheme)).toContain(theme);
}

async function toggleWorkspaceTheme(page: Page) {
  const toggle = page.locator(
    ".ds-board-topbar button.ds-btn--utility, .ds-desk-topbar button.ds-btn--utility",
  );
  await expect(toggle).toBeVisible();
  await toggle.click();
}

async function surfaceMetrics(locator: Locator) {
  return locator.evaluate((node) => {
    const style = getComputedStyle(node);
    return {
      backgroundColor: style.backgroundColor,
      backgroundImage: style.backgroundImage,
      borderColor: style.borderColor,
      color: style.color,
    };
  });
}

async function resolvedThemeTokens(locator: Locator) {
  return locator.evaluate((node) => {
    const probe = document.createElement("span");
    probe.style.backgroundColor = "var(--ds-surface)";
    probe.style.border = "1px solid var(--ds-hairline)";
    probe.style.color = "var(--ds-ink)";
    probe.style.textDecorationColor = "var(--ds-ink-muted)";
    probe.style.outlineColor = "var(--ds-success)";
    node.appendChild(probe);
    const style = getComputedStyle(probe);
    const result = {
      surface: style.backgroundColor,
      hairline: style.borderColor,
      ink: style.color,
      inkMuted: style.textDecorationColor,
      success: style.outlineColor,
    };
    probe.remove();
    return result;
  });
}
test("후보 manifest가 기준 HEAD와 두 실제 Next build를 식별한다", async ({ page }, testInfo) => {
  const response = await page.goto(`${gateway}/__n13/candidate`, { waitUntil: "domcontentloaded" });
  expect(response?.status()).toBe(200);
  const manifest = JSON.parse(await page.locator("body").innerText());
  const expectedHead = process.env.N13_EXPECTED_HEAD ?? "";
  const expectedTree = process.env.N13_EXPECTED_TREE ?? "";
  const sourcePhase = process.env.N13_SOURCE_PHASE ?? "";
  expect(manifest).toMatchObject({
    ready: true,
    baseline_head: "fb678b006365f4a8fa042840f5e0fd3148e218ad",
    head: expectedHead,
    source: {
      phase: sourcePhase,
      expected_head: expectedHead,
      expected_tree: expectedTree,
      verified_head: expectedHead,
      verified_tree: expectedTree,
      proof_path: "candidate-source-proof.json",
    },
  });
  expect(assertSourceSelection("/home/better0101/projects/mytradingdesk", sourcePhase, expectedHead, expectedTree)).toEqual({
    phase: sourcePhase,
    head: expectedHead,
    tree: expectedTree,
  });
  expect(() => assertSourceSelection("/home/better0101/projects/mytradingdesk", sourcePhase, "0".repeat(40), expectedTree)).toThrow(/HEAD drift/);
  expect(() => assertSourceSelection("/home/better0101/projects/mytradingdesk", sourcePhase, expectedHead, "0".repeat(40))).toThrow(/tree drift/);
  const configHeadNegative = importN13Config({ N13_EXPECTED_HEAD: "0".repeat(40) });
  expect(configHeadNegative.status).not.toBe(0);
  expect(configHeadNegative.output).toMatch(/HEAD drift/);
  const configTreeNegative = importN13Config({ N13_EXPECTED_TREE: "0".repeat(40) });
  expect(configTreeNegative.status).not.toBe(0);
  expect(configTreeNegative.output).toMatch(/tree drift/);
  for (const required of ["N13_SOURCE_PHASE", "N13_EXPECTED_HEAD", "N13_EXPECTED_TREE"]) {
    const missing = importN13Config({}, [required]);
    expect(missing.status).not.toBe(0);
    expect(missing.output).toContain(`${required}를 발행자가 명시해야 합니다`);
  }
  expect(manifest.staged_diff_sha256).toMatch(/^[a-f0-9]{64}$/);
  const proofBytes = readFileSync(path.join(artifacts, manifest.source.proof_path));
  expect(createHash("sha256").update(proofBytes).digest("hex")).toBe(manifest.source.proof_sha256);
  for (const name of ["workspace", "backtester"] as const) {
    expect(manifest.builds[name]).toMatch(/^[A-Za-z0-9_-]+$/);
    expect(manifest.build_inputs[name]).toMatchObject({
      build_id: manifest.builds[name],
      source_digest_sha256: manifest.source.flavors[name].digest_sha256,
    });
    expect(manifest.build_inputs[name].environment_sha256).toMatch(/^[a-f0-9]{64}$/);
  }

  const snapshotRoot = path.join(artifacts, "candidate/source-snapshot");
  const workspaceRoot = path.join(artifacts, "candidate/workspace");
  const workspaceRoots = manifest.source.flavors.workspace.roots as string[];
  assertMatchingSourceTrees(snapshotRoot, workspaceRoot, workspaceRoots);
  const mutationTarget = path.join(workspaceRoot, "apps/open-trading-api/frontend-shared/src/design/tokens.css");
  const original = readFileSync(mutationTarget);
  try {
    writeFileSync(mutationTarget, Buffer.concat([original, Buffer.from("\n/* N13 negative control */\n")]));
    expect(() => assertMatchingSourceTrees(snapshotRoot, workspaceRoot, workspaceRoots)).toThrow(/candidate source drift/);
  } finally {
    writeFileSync(mutationTarget, original);
  }
  assertMatchingSourceTrees(snapshotRoot, workspaceRoot, workspaceRoots);
  saveArtifact(testInfo, "candidate-manifest", manifest);
});

test("U5 빌더의 hero·YAML·조건 패널과 열린 menu·toast가 저장 테마×OS 행렬을 따른다", async ({ page, context, isMobile }, testInfo) => {
  test.setTimeout(180_000);
  await page.close();
  const hydrationErrors: string[] = [];
  const matrix = isMobile
    ? [["dark", "light"]] as const
    : [["dark", "light"], ["dark", "dark"], ["light", "light"], ["light", "dark"]] as const;
  const measurements: Record<string, unknown> = {};

  for (const [theme, osTheme] of matrix) {
    const probe = await context.newPage();
    probe.on("console", (message) => { if (message.type() === "error" && /hydrat/i.test(message.text())) hydrationErrors.push(message.text()); });
    probe.on("pageerror", (error) => { if (/hydrat/i.test(error.message)) hydrationErrors.push(error.message); });
    await probe.emulateMedia({ colorScheme: osTheme });
    await probe.addInitScript((storedTheme) => localStorage.setItem("ds-theme", storedTheme), theme);
    await probe.goto(`${gateway}/trading/builder`, { waitUntil: "networkidle" });
    await expectTheme(probe, theme);
    await probe.getByRole("button", { name: "새 전략", exact: true }).click();
    await probe.getByRole("button", { name: /단순 이동평균/ }).first().click();
    await probe.getByRole("tab", { name: /진입 조건/ }).click();
    await probe.getByRole("button", { name: "빠른 추가 패널 토글" }).click();
    await probe.getByRole("button", { name: "YAML 미리보기 토글" }).click();

    const hero = probe.getByTestId("builder-theme-hero");
    const yaml = probe.getByTestId("builder-yaml-surface");
    const condition = probe.getByTestId("builder-condition-surface");
    const surfaces: Record<string, unknown> = {};
    for (const [name, surface] of [["hero", hero], ["yaml", yaml], ["condition", condition]] as const) {
      await expect(surface).toBeVisible();
      const metrics = await surfaceMetrics(surface);
      expect(metrics.color).not.toBe("rgba(0, 0, 0, 0)");
      expect(metrics.borderColor).not.toBe("rgba(0, 0, 0, 0)");
      if (theme === "dark") expect(metrics.backgroundColor).not.toBe("rgb(255, 255, 255)");
      surfaces[name] = metrics;
    }
    expect((await surfaceMetrics(hero)).backgroundImage).not.toContain("255, 255, 255");

    const strategyName = `N13 ${theme} ${osTheme} ${Date.now().toString(36)}`;
    await probe.getByRole("tab", { name: /전략 정보/ }).click();
    await probe.getByLabel("전략 이름 *").fill(strategyName);
    await probe.getByRole("button", { name: "저장", exact: true }).click();
    const toastText = probe.getByText(`"${strategyName}" 전략이 저장되었습니다.`, { exact: true });
    await expect(toastText).toBeVisible();
    const toast = toastText.locator("..");
    const tokens = await resolvedThemeTokens(toast);
    const toastSurface = await surfaceMetrics(toast);
    const toastTextColor = await toast.locator("p").evaluate((node) => getComputedStyle(node).color);
    const closeColor = await toast.getByRole("button", { name: "알림 닫기" }).evaluate((node) => getComputedStyle(node).color);
    const iconMetrics = await surfaceMetrics(toast.locator("div").first());
    await expect(probe.getByTestId("ds-toast-container")).toHaveAttribute("data-theme", theme);
    expect(toastSurface.backgroundColor).toBe(tokens.surface);
    expect(toastSurface.borderColor).toBe(tokens.hairline);
    expect(toastTextColor).toBe(tokens.ink);
    expect(closeColor).toBe(tokens.inkMuted);
    expect(iconMetrics.backgroundColor).toBe(tokens.success);
    expect(iconMetrics.color).toBe(tokens.surface);

    let popover: unknown = null;
    if (!isMobile) {
      const entry = probe.locator("aside").getByText(strategyName, { exact: true }).last();
      await expect(entry).toBeVisible();
      await entry.locator("../../..").locator("button").last().click();
      const menu = probe.getByRole("button", { name: "삭제", exact: true }).locator("..");
      await expect(menu).toBeVisible();
      popover = await surfaceMetrics(menu);
      expect(popover.backgroundColor).toBe(tokens.surface);
      expect(popover.borderColor).toBe(tokens.hairline);
      expect(popover.color).toBe(tokens.ink);
    }
    await probe.screenshot({ path: path.join(artifacts, `n13-u5-${testInfo.project.name}-${theme}-os-${osTheme}.png`), fullPage: false });
    measurements[`${theme}-os-${osTheme}`] = { surfaces, toast: toastSurface, toastTextColor, closeColor, iconMetrics, tokens, popover };
    await probe.close();
  }

  if (!isMobile) {
    for (const theme of ["light", "dark"] as const) {
      const osLight = measurements[`${theme}-os-light`] as Record<string, unknown>;
      const osDark = measurements[`${theme}-os-dark`] as Record<string, unknown>;
      for (const key of ["toast", "toastTextColor", "closeColor", "iconMetrics", "tokens", "popover"]) {
        expect(osDark[key], `${theme} 저장 테마의 ${key}는 OS와 무관해야 한다`).toEqual(osLight[key]);
      }
    }
  }
  expect(hydrationErrors).toEqual([]);
  saveArtifact(testInfo, "builder-theme-surfaces", { matrix: measurements, hydrationErrors });
});

test("U6 전역 검증 링크·직접 진입·새로고침과 양방향 토글이 한 저장값을 쓴다", async ({ page }, testInfo) => {
  const hydrationErrors: string[] = [];
  page.on("console", (message) => { if (message.type() === "error" && /hydrat/i.test(message.text())) hydrationErrors.push(message.text()); });
  await seedLocalStorage(page, { "ds-theme": "dark" });
  await page.goto(`${gateway}/trading/builder`, { waitUntil: "domcontentloaded" });
  await expectTheme(page, "dark");
  await page.locator("[data-nav-id='backtest']").click();
  await expect(page).toHaveURL(/\/backtest(?:\/backtest)?$/);
  await expect(page.locator(".ds-topbar-title")).toHaveText("백테스트 워크벤치");
  await expectTheme(page, "dark");
  const darkFontFamily = await page.locator(".ds-backtester-shell").evaluate((node) => getComputedStyle(node).fontFamily);
  const settingsButton = page.locator(".ds-backtester-topbar button[aria-label='설정 열기']");
  await settingsButton.click();
  const dialog = page.getByRole("dialog", { name: "설정" });
  await expect(dialog).toBeVisible();
  const settingsMetrics = await surfaceMetrics(dialog.locator(".ds-backtest-modal-panel"));
  expect(settingsMetrics.backgroundColor).not.toBe("rgb(255, 255, 255)");
  await dialog.getByRole("button", { name: "설정 닫기" }).click();
  await page.reload({ waitUntil: "domcontentloaded" });
  await expectTheme(page, "dark");
  await page.locator(".ds-backtester-topbar button[aria-label='테마 전환']").click();
  await expectTheme(page, "light");
  const lightFontFamily = await page.locator(".ds-backtester-shell").evaluate((node) => getComputedStyle(node).fontFamily);
  expect(lightFontFamily).toBe(darkFontFamily);
  expect(lightFontFamily).toContain("Pretendard");
  await page.locator("[data-nav-id='builder']").click();
  await expect(page).toHaveURL(/\/trading\/builder$/);
  await expectTheme(page, "light");
  await toggleWorkspaceTheme(page);
  await expectTheme(page, "dark");
  expect(hydrationErrors).toEqual([]);
  saveArtifact(testInfo, "cross-app-theme", { origin: new URL(page.url()).origin, settingsMetrics, darkFontFamily, lightFontFamily, hydrationErrors });
});

test("U6 두 탭은 storage set·remove·clear를 받고 sessionStorage는 무시한다", async ({ page, context }) => {
  await page.goto(`${gateway}/trading/builder`, { waitUntil: "domcontentloaded" });
  const backtester = await context.newPage();
  await backtester.goto(`${gateway}/backtest/backtest`, { waitUntil: "domcontentloaded" });
  await expectTheme(backtester, "light");
  await page.evaluate(() => localStorage.setItem("ds-theme", "dark"));
  await expectTheme(backtester, "dark");
  await page.evaluate(() => sessionStorage.setItem("ds-theme", "light"));
  await expectTheme(backtester, "dark");
  await page.evaluate(() => localStorage.removeItem("ds-theme"));
  await expectTheme(backtester, "light");
  await page.evaluate(() => localStorage.setItem("ds-theme", "dark"));
  await expectTheme(backtester, "dark");
  await page.evaluate(() => localStorage.clear());
  await expectTheme(backtester, "light");
  await backtester.close();
});

test("U6 get-only·set-only·전체 Storage 차단에도 현재 문서와 미인증 UI가 유지된다", async ({ page, context, isMobile }, testInfo) => {
  test.setTimeout(120_000);
  await page.close();
  const results: Array<{ mode: string; app: string; theme: string; unauthenticated: boolean }> = [];
  const modes = isMobile ? ["all"] : ["get", "set", "all"];
  for (const mode of modes) {
    await context.addInitScript((failureMode) => {
      const originalGet = Storage.prototype.getItem;
      const originalSet = Storage.prototype.setItem;
      const originalRemove = Storage.prototype.removeItem;
      Object.defineProperties(Storage.prototype, {
        getItem: { configurable: true, value(this: Storage, key: string) {
          if (this === localStorage && (failureMode === "all" || (failureMode === "get" && key === "ds-theme"))) throw new DOMException("N13 get blocked", "SecurityError");
          return originalGet.call(this, key);
        } },
        setItem: { configurable: true, value(this: Storage, key: string, value: string) {
          if (this === localStorage && (failureMode === "all" || (failureMode === "set" && key === "ds-theme"))) throw new DOMException("N13 set blocked", "QuotaExceededError");
          return originalSet.call(this, key, value);
        } },
        removeItem: { configurable: true, value(this: Storage, key: string) {
          if (this === localStorage && failureMode === "all") throw new DOMException("N13 remove blocked", "SecurityError");
          return originalRemove.call(this, key);
        } },
      });
    }, mode);

    const builder = await context.newPage();
    if (mode === "all") await builder.route("**/api/auth/status", (route) => route.fulfill({ status: 503, contentType: "application/json", body: JSON.stringify({ error: "auth unavailable" }) }));
    await builder.goto(`${gateway}/trading/builder`, { waitUntil: "domcontentloaded" });
    await expectTheme(builder, "light");
    if (!isMobile) {
      await toggleWorkspaceTheme(builder);
      await expectTheme(builder, "dark");
    }
    results.push({ mode, app: "workspace", theme: "dark", unauthenticated: true });
    await builder.close();

    const backtester = await context.newPage();
    if (mode === "all") await backtester.route("**/api/auth/status", (route) => route.fulfill({ status: 503, contentType: "application/json", body: JSON.stringify({ error: "auth unavailable" }) }));
    await backtester.goto(`${gateway}/backtest/backtest`, { waitUntil: "domcontentloaded" });
    const authStatus = backtester.getByLabel("인증 상태: 미인증");
    await expect(authStatus).toContainText("미인증");
    if (isMobile) await expect(backtester.getByText("API 서버에 연결할 수 없습니다.", { exact: true })).toBeVisible();
    else await expect(authStatus).toBeVisible();
    await expectTheme(backtester, "light");
    await backtester.locator(".ds-backtester-topbar button[aria-label='테마 전환']").click();
    await expectTheme(backtester, "dark");
    results.push({ mode, app: "backtester", theme: "dark", unauthenticated: true });
    await backtester.close();
  }
  saveArtifact(testInfo, "storage-failures", results);
});
