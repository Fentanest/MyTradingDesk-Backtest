import assert from "node:assert/strict";
import test from "node:test";
import {
  MAX_STRATEGY_HANDOFF_BYTES,
  applyThemeFromUrlQuery,
  decodeStrategyHandoffHash,
  encodeStrategyHandoffHash,
  readThemeFromUrlQuery,
  resolvePeerServiceUrl,
} from "./service-links";

test("resolvePeerServiceUrl 은 기본 포트·기본 경로를 target 별로 유도한다", () => {
  assert.equal(resolvePeerServiceUrl({ target: "backtest" }), "/backtest/");
  assert.equal(resolvePeerServiceUrl({ target: "wts" }), "/trading/markets");

  const location = { protocol: "http:", hostname: "192.0.2.10" };
  assert.equal(
    resolvePeerServiceUrl({ target: "backtest", currentLocation: location }),
    "http://192.0.2.10:8081/backtest/",
  );
  assert.equal(
    resolvePeerServiceUrl({ target: "wts", currentLocation: location }),
    "http://192.0.2.10:8080/trading/markets",
  );
  assert.equal(
    resolvePeerServiceUrl({
      target: "backtest",
      path: "/backtest/strategies",
      currentLocation: location,
    }),
    "http://192.0.2.10:8081/backtest/strategies",
  );
});

test("죽은 :8443 envOverride 는 무시하고 동적 호스트 유도로 폴백한다", () => {
  const location = { protocol: "https:", hostname: "192.0.2.10" };
  assert.equal(
    resolvePeerServiceUrl({
      target: "wts",
      envOverride: "https://192.0.2.10:8443",
      currentLocation: location,
    }),
    "https://192.0.2.10:8080/trading/markets",
  );
  assert.equal(
    resolvePeerServiceUrl({
      target: "backtest",
      envOverride: "https://192.0.2.10:8443",
      currentLocation: location,
    }),
    "https://192.0.2.10:8081/backtest/",
  );
  assert.equal(
    resolvePeerServiceUrl({ target: "wts", envOverride: "https://192.0.2.10:8443" }),
    "/trading/markets",
  );
});

test("LAN / localhost 정합성 — 서로 다른 loopback 계열 envOverride 는 무시한다", () => {
  const lan = { protocol: "http:", hostname: "192.0.2.10" };
  const local = { protocol: "http:", hostname: "localhost" };
  assert.equal(
    resolvePeerServiceUrl({
      target: "backtest",
      envOverride: "http://localhost:8081",
      currentLocation: lan,
    }),
    "http://192.0.2.10:8081/backtest/",
  );
  assert.equal(
    resolvePeerServiceUrl({
      target: "backtest",
      envOverride: "http://192.0.2.10:8081",
      currentLocation: local,
    }),
    "http://localhost:8081/backtest/",
  );
  assert.equal(
    resolvePeerServiceUrl({
      target: "backtest",
      envOverride: "http://192.0.2.10:9001",
      currentLocation: lan,
    }),
    "http://192.0.2.10:9001/backtest/",
  );
  assert.equal(
    resolvePeerServiceUrl({
      target: "backtest",
      envOverride: "https://bt.example.com",
      currentLocation: lan,
    }),
    "https://bt.example.com/backtest/",
  );
  // 다른 LAN IP 로 박힌 envOverride 는 현재 호스트와 어긋나므로 무시한다.
  assert.equal(
    resolvePeerServiceUrl({
      target: "backtest",
      envOverride: "http://192.0.2.20:8081",
      currentLocation: lan,
    }),
    "http://192.0.2.10:8081/backtest/",
  );
});

test("SSR(위치 없음)은 상대 경로 또는 유효 env origin 을 반환한다", () => {
  assert.equal(
    resolvePeerServiceUrl({ target: "backtest", path: "/backtest/strategies" }),
    "/backtest/strategies",
  );
  assert.equal(
    resolvePeerServiceUrl({
      target: "backtest",
      path: "/backtest/strategies",
      envOverride: "http://192.0.2.10:8081",
      query: { theme: "dark" },
    }),
    "http://192.0.2.10:8081/backtest/strategies?theme=dark",
  );
});

test("query 는 빈 값/undefined 를 제외하고 키를 정렬하며 hash 를 정규화한다", () => {
  const url = resolvePeerServiceUrl({
    target: "backtest",
    path: "/backtest/backtest",
    query: { symbol: "005930", market: "kr", theme: "dark", empty: "", missing: undefined },
    hash: "bt_yaml=abc",
    currentLocation: { protocol: "http:", hostname: "10.0.0.2" },
  });
  assert.equal(
    url,
    "http://10.0.0.2:8081/backtest/backtest?market=kr&symbol=005930&theme=dark#bt_yaml=abc",
  );
  assert.equal(
    resolvePeerServiceUrl({ target: "wts", path: "/trading/markets", query: { a: "", b: undefined } }),
    "/trading/markets",
  );
});

test("applyThemeFromUrlQuery 는 theme 만 제거하고 다른 쿼리와 hash 를 보존한다", () => {
  const stored: Record<string, string> = {};
  const replaced: Array<string | URL | null | undefined> = [];
  const result = applyThemeFromUrlQuery({
    location: {
      search: "?foo=1&theme=dark&bar=2",
      pathname: "/backtest/strategies",
      hash: "#bt_yaml=abc",
    },
    history: {
      state: { keep: true },
      replaceState: (_data, _unused, url) => replaced.push(url),
    },
    storage: {
      setItem: (key, value) => {
        stored[key] = value;
      },
    },
  });
  assert.equal(result, "dark");
  assert.equal(stored["ds-theme"], "dark");
  assert.deepEqual(replaced, ["/backtest/strategies?foo=1&bar=2#bt_yaml=abc"]);
});

test("applyThemeFromUrlQuery 는 유효하지 않은 theme 과 브라우저 부재에서 안전하다", () => {
  let writes = 0;
  const result = applyThemeFromUrlQuery({
    location: { search: "?theme=blue", pathname: "/", hash: "" },
    history: { replaceState: () => { writes += 1; } },
    storage: { setItem: () => { writes += 1; } },
  });
  assert.equal(result, null);
  assert.equal(writes, 0);
  assert.equal(applyThemeFromUrlQuery(), null);

  const stored: Record<string, string> = {};
  const replaced: Array<string | URL | null | undefined> = [];
  assert.equal(
    applyThemeFromUrlQuery({
      search: "?theme=light",
      location: { pathname: "/trading/markets", hash: "#top" },
      history: { replaceState: (_d, _u, url) => replaced.push(url) },
      storage: { setItem: (key, value) => { stored[key] = value; } },
    }),
    "light",
  );
  assert.equal(stored["ds-theme"], "light");
  assert.deepEqual(replaced, ["/trading/markets#top"]);
});

test("readThemeFromUrlQuery 는 저장소·히스토리 부수효과 없이 theme 만 순수 파싱한다", () => {
  assert.equal(readThemeFromUrlQuery({ search: "?foo=1&theme=dark&bar=2" }), "dark");
  assert.equal(readThemeFromUrlQuery({ location: { search: "?theme=light" } }), "light");
  assert.equal(readThemeFromUrlQuery({ search: "?theme=invalid" }), null);
  assert.equal(readThemeFromUrlQuery(), null);

  let storageWrites = 0;
  let historyReplaces = 0;
  const hadWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      location: { search: "?theme=dark&foo=1", pathname: "/trading", hash: "#top" },
      localStorage: {
        setItem: () => {
          storageWrites += 1;
        },
      },
      history: {
        replaceState: () => {
          historyReplaces += 1;
        },
      },
    },
  });
  try {
    assert.equal(readThemeFromUrlQuery(), "dark");
    assert.equal(storageWrites, 0);
    assert.equal(historyReplaces, 0);
  } finally {
    if (hadWindow) Object.defineProperty(globalThis, "window", hadWindow);
    else Reflect.deleteProperty(globalThis, "window");
  }
});

test("전략 핸드오프 해시는 UTF-8 안전 base64url 로 인코딩/디코딩된다", () => {
  const yaml = 'version: "1.2"\nmetadata:\n  name: 한글 전략 🚀\n';
  const hash = encodeStrategyHandoffHash(yaml);
  assert.match(hash, /^#bt_yaml=[A-Za-z0-9_-]+$/);
  assert.deepEqual(decodeStrategyHandoffHash(hash), { ok: true, yaml });

  const aliasHash = hash.replace("#bt_yaml=", "#bt_import_yaml=");
  assert.deepEqual(decodeStrategyHandoffHash(aliasHash), { ok: true, yaml });
  assert.deepEqual(
    decodeStrategyHandoffHash(`#foo=1&bt_yaml=${hash.slice("#bt_yaml=".length)}`),
    { ok: true, yaml },
  );
  assert.equal(decodeStrategyHandoffHash("#other=abc"), null);
  assert.equal(decodeStrategyHandoffHash(""), null);
});

test("전략 핸드오프 해시는 fail-closed 로 빈 값·형식·크기 초과를 거부한다", () => {
  const empty = decodeStrategyHandoffHash("#bt_yaml=");
  assert.equal(empty?.ok, false);
  const badChars = decodeStrategyHandoffHash("#bt_yaml=@@@");
  assert.equal(badChars?.ok, false);
  const badLength = decodeStrategyHandoffHash("#bt_yaml=A");
  assert.equal(badLength?.ok, false);
  const whitespaceOnly = decodeStrategyHandoffHash(encodeStrategyHandoffHash("   \n"));
  assert.equal(whitespaceOnly?.ok, false);
  const tooLarge = decodeStrategyHandoffHash(
    encodeStrategyHandoffHash("x".repeat(MAX_STRATEGY_HANDOFF_BYTES + 1)),
  );
  assert.equal(tooLarge?.ok, false);
  if (tooLarge && !tooLarge.ok) assert.match(tooLarge.error, /초과/);
});
