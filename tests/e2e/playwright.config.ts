import { defineConfig, devices } from "@playwright/test";

const config = defineConfig({
  testDir: "./specs",
  timeout: 45_000,
  expect: {
    timeout: 10_000,
  },
  fullyParallel: false,
  workers: 1,
  reporter: "list",
  use: {
    headless: true,
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
    video: "retain-on-failure",
  },
  projects: [
    {
      name: "desktop-chromium",
      use: {
        ...devices["Desktop Chrome"],
        viewport: { width: 1440, height: 1100 },
      },
    },
    {
      name: "mobile-chromium",
      use: {
        ...devices["Pixel 7"],
        browserName: "chromium",
      },
    },
  ],
});

// UC-2: discovery uses the same four-zone matrix even where the sandbox
// cannot freeze the N13 Git candidate. Listing is never execution evidence.
if (process.env.N15_FOUR_ZONES === "1") {
  config.projects = (config.projects ?? []).flatMap(project =>
    ["UTC", "Asia/Seoul", "America/New_York", "Pacific/Kiritimati"].map(timezoneId => ({
      ...project, name: `${project.name}-${timezoneId.replaceAll("/", "-").toLowerCase()}`,
      use: { ...(project.use ?? {}), timezoneId },
    })),
  );
}
export default config;
