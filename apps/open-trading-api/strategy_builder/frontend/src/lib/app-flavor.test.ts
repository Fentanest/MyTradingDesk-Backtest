import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import test from "node:test";
import { fileURLToPath } from "node:url";

test("trading flavor의 기본 목적지가 허용되어 middleware 자기 리다이렉트가 없다", () => {
  const output = execFileSync(process.execPath, [
    "--import", "tsx", "-e",
    'const { APP_FLAVOR, APP_HOME_ROUTE, isFlavorRouteAllowed } = require("./src/lib/app-flavor.ts"); process.stdout.write(JSON.stringify({ flavor: APP_FLAVOR, home: APP_HOME_ROUTE, allowed: isFlavorRouteAllowed(APP_HOME_ROUTE) }));',
  ], {
    cwd: fileURLToPath(new URL("../../", import.meta.url)),
    env: { ...process.env, NEXT_PUBLIC_APP_FLAVOR: "trading" },
    encoding: "utf8",
  });
  assert.deepEqual(JSON.parse(output), { flavor: "trading", home: "/builder", allowed: true });
});
