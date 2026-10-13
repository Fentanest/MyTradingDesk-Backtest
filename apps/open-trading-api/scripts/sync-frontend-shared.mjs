import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const openTradingApiRoot = path.resolve(scriptDir, "..");
const sourceDir = path.join(openTradingApiRoot, "frontend-shared", "src");
const targets = [
  path.join(
    openTradingApiRoot,
    "strategy_builder",
    "frontend",
    "src",
    "generated",
    "frontend-shared",
  ),
  path.join(
    openTradingApiRoot,
    "backtester",
    "frontend",
    "src",
    "generated",
    "frontend-shared",
  ),
];

for (const targetDir of targets) {
  if (existsSync(targetDir)) {
    rmSync(targetDir, { recursive: true, force: true });
  }
  mkdirSync(path.dirname(targetDir), { recursive: true });
  cpSync(sourceDir, targetDir, { recursive: true });
}

console.log(`Synced frontend shared sources from ${sourceDir}`);
