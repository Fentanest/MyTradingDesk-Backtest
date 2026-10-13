/**
 * N13 전용 후보 검증 설정.
 *
 * 운영 8080/2997 재사용은 브로커 refresh로 샐 수 있어 기각했다. 기존 프로젝트
 * 정의만 재사용하고, 선택한 Git tree를 빌드한 같은-origin 로컬 서버와 격리 산출물,
 * 차단된 service worker를 강제한다. 발행자가 pre-commit(staged) 또는
 * post-commit(commit) phase와 함께 고정한 HEAD/tree를 config 진입에서 검증한 뒤
 * 서버와 test worker에 그대로 넘긴다. config가 현재 HEAD/tree를 다시 읽어
 * 발행값을 자동 승인하거나, phase/expected 값 누락을 기본값으로 메우는 방식은
 * 기각했다.
 */

import path from "node:path";
import { defineConfig } from "@playwright/test";
import baseConfig from "./playwright.config";
import { assertSourceSelection } from "./support/n13-source-proof.mjs";

const repoRoot = path.resolve(__dirname, "../..");
const artifactDir = process.env.N13_ARTIFACT_DIR ?? "/tmp/n13-step1-artifacts";
const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";
const requiredEnv = (name: string) => {
  const value = process.env[name]?.trim();
  if (!value) throw new Error(`${name}를 발행자가 명시해야 합니다`);
  return value;
};
const sourcePhase = requiredEnv("N13_SOURCE_PHASE");

if (sourcePhase !== "commit" && sourcePhase !== "staged") {
  throw new Error("N13_SOURCE_PHASE는 commit 또는 staged여야 합니다");
}

const expectedHead = requiredEnv("N13_EXPECTED_HEAD");
const expectedTree = requiredEnv("N13_EXPECTED_TREE");
assertSourceSelection(repoRoot, sourcePhase, expectedHead, expectedTree);

const projects = baseConfig.projects;

// The selected builder save/delete cases only mutate their page-local storage.
// Run them in N13 instead of inheriting the ordinary opt-in skip.
process.env.BUILDER_MUTATION_E2E = "1";

export default defineConfig({
  ...baseConfig,
  workers: 1,
  outputDir: path.join(artifactDir, "playwright-results"),
  use: {
    ...(baseConfig.use ?? {}),
    baseURL: gateway,
    serviceWorkers: "block",
  },
  projects,
  webServer: {
    command: `node support/n13-server.mjs --root ${repoRoot} --artifacts ${artifactDir} --source-phase ${sourcePhase} --expected-head ${expectedHead} --expected-tree ${expectedTree}`,
    url: `${gateway}/__n13/candidate`,
    reuseExistingServer: false,
    timeout: 600_000,
    stdout: "pipe",
    stderr: "pipe",
    env: {
      ...process.env,
      N13_OFFLINE_E2E: "1",
      N13_ARTIFACT_DIR: artifactDir,
      N13_SOURCE_PHASE: sourcePhase,
      N13_EXPECTED_HEAD: expectedHead,
      N13_EXPECTED_TREE: expectedTree,
      NEXT_TELEMETRY_DISABLED: "1",
      npm_config_offline: "true",
      npm_config_update_notifier: "false",
    },
  },
});
