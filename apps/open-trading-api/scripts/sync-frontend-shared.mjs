import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const openTradingApiRoot = path.resolve(scriptDir, "..");
const sourceDir = path.join(openTradingApiRoot, "frontend-shared", "src");
// Each repository owns only one frontend app; detect it instead of diverging.
const frontendApps = ["strategy_builder", "backtester"].filter((name) =>
  existsSync(path.join(openTradingApiRoot, name, "frontend")),
);
const targets = frontendApps.map((name) =>
  path.join(
    openTradingApiRoot,
    name,
    "frontend",
    "src",
    "generated",
    "frontend-shared",
  ),
);

for (const targetDir of targets) {
  if (existsSync(targetDir)) {
    rmSync(targetDir, { recursive: true, force: true });
  }
  mkdirSync(path.dirname(targetDir), { recursive: true });
  cpSync(sourceDir, targetDir, {
    recursive: true,
    filter: (source) => !/\.test\.tsx?$/.test(source),
  });
}

console.log(`Synced frontend shared sources from ${sourceDir}`);
