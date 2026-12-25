#!/usr/bin/env node

/**
 * N13 stage-1 후보 빌드/같은-origin 프록시.
 *
 * 실행 시 고정한 commit/index tree를 지정 artifact 격리 사본으로 풀어
 * backtester flavor를 빌드한다. 실행 support와 후보
 * 파일을 같은 tree에 대조하며 운영 `.next`·`.env*`·data·secret은 복사하지 않고
 * 8080/2997 fallback도 없다. 알 수 없는 프로세스는 종료하지 않는다.
 * 병렬 worktree는 발주자가 지정한 로컬 포트만 사용한다(자동 탐색 없음). 의존성도 후보별로 복사하며
 * 저장소의 기존 webpack build를 쓴다.
 */

import { runN13Server } from "./n13-server-core.mjs";

const PORTS = {
  gateway: Number(new URL(process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080").port || 18080),
  backtester: Number(process.env.N13_BACKTESTER_PORT ?? 13001),
};

const SHARED_ROOT = "apps/open-trading-api/frontend-shared";
const SCRIPTS_ROOT = "apps/open-trading-api/scripts";
const BACKTESTER_ROOT = "apps/open-trading-api/backtester/frontend";
const RUNTIME_SOURCES = [
  "tests/e2e/playwright.n13.config.ts",
  "apps/open-trading-api/contracts/fixtures/intraday-evidence-v1/unknown-valid.json",
  "apps/open-trading-api/api-gateway-go/handlers/testdata/n13-u11-today-J.json",
  "apps/open-trading-api/api-gateway-go/handlers/testdata/n13-u11-today-NX.json",
  "apps/open-trading-api/api-gateway-go/handlers/testdata/n13-u11-today-UN.json",
  "apps/open-trading-api/contracts/domestic-session-contract.json",
  "tests/e2e/support/n13-offline.ts",
  "tests/e2e/support/n13-server.mjs",
  "tests/e2e/support/n13-server-core.mjs",
  "tests/e2e/support/n13-source-proof.mjs",
];

runN13Server({
  ports: PORTS,
  materializedRoots: [SHARED_ROOT, SCRIPTS_ROOT, BACKTESTER_ROOT],
  runtimeSources: RUNTIME_SOURCES,
  artifactPrefixes: [
    "docs/jobs/todo/BT-C5/",
    "/tmp/n13-step1-artifacts",
    ".sol-logs/UC-2/",
  ],
  flavors: [
    {
      key: "backtester",
      dir: "backtester",
      appRelative: BACKTESTER_ROOT,
      sourceRoots: [SHARED_ROOT, SCRIPTS_ROOT, BACKTESTER_ROOT],
      portKey: "backtester",
      readyPath: "/backtest/backtest",
      env: (commonEnv) => ({ ...commonEnv, NEXT_PUBLIC_BASE_PATH: "/backtest" }),
    },
  ],
  gatewayApiPattern: /\/backtest\/api\//,
  gatewayProxies: [{ prefix: "/backtest", port: PORTS.backtester }],
  manifestSourceRoots: [
    "apps/open-trading-api/backtester/frontend",
    "apps/open-trading-api/frontend-shared",
  ],
  nextMode: "node",
  nodeModulesMode: "copy",
});
