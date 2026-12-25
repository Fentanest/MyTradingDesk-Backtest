import assert from "node:assert/strict";
import test from "node:test";
import {
  coordinateIssuesHref,
  formatCoordinateRangeText,
  formatMinuteOverride,
  formatYears,
  isCursorExpiredError,
  loadWithCursorRecovery,
  readMinuteOverride,
} from "../components/markets/markets-format";
import { ApiError } from "./api/client";

const epoch = (date: string) => Date.parse(`${date}T00:00:00Z`) / 1000;

test("formatCoordinateRangeText 는 보관 좌표 구간을 연도 범위로 요약한다", () => {
  const rows = [
    { timeframe: "D", range: { from_ts: epoch("2024-01-02"), to_ts: epoch("2026-05-03") } },
    { timeframe: "D", range: { from_ts: epoch("2024-06-01"), to_ts: epoch("2026-05-03") } },
  ];
  assert.equal(formatCoordinateRangeText(rows, "kr"), "2024~2026");
  assert.equal(formatYears("2024-01-02", "2024-12-31"), "2024");
  assert.equal(formatCoordinateRangeText(rows), "2024~2026");
  assert.equal(formatCoordinateRangeText([{ timeframe: "D", range: { from_ts: null, to_ts: null } }]), "기간 미확인");
  assert.equal(formatCoordinateRangeText([]), "기간 미확인");
});

test("readMinuteOverride 와 formatMinuteOverride 는 override/기본값을 일관되게 다룬다", () => {
  const overrides = { "005930": true, AAPL: false };
  assert.equal(readMinuteOverride(overrides, "005930", false), true);
  assert.equal(readMinuteOverride(overrides, "AAPL", true), false);
  assert.equal(readMinuteOverride(overrides, "000660", false), false);
  assert.equal(readMinuteOverride(undefined, "005930"), undefined);
  assert.equal(readMinuteOverride({}, "toString", true), true);
  assert.equal(formatMinuteOverride(undefined), "분봉 설정 확인 중");
  assert.equal(formatMinuteOverride(true), "분봉도 받기");
  assert.equal(formatMinuteOverride(false), "일봉만");
});

test("coordinateIssuesHref 는 기존 쿼리를 보존하며 owner/kind/timeframe 을 갱신한다", () => {
  const href = coordinateIssuesHref(
    "/markets/candle-store",
    "owner=kr_incremental&kind=basis_other&timeframe=D&tab=issues",
    { owner: "us_incremental", kind: "", timeframe: "1m" },
  );
  const url = new URL(href, "https://example.test");
  assert.equal(url.pathname, "/markets/candle-store");
  assert.equal(url.hash, "#coordinate-issues");
  assert.equal(url.searchParams.get("owner"), "us_incremental");
  assert.equal(url.searchParams.get("kind"), null);
  assert.equal(url.searchParams.get("timeframe"), "1m");
  assert.equal(url.searchParams.get("tab"), "issues");

  const withKind = new URL(
    coordinateIssuesHref("/markets/candle-store", null, { owner: "kr_incremental", kind: "other" }),
    "https://example.test",
  );
  assert.equal(withKind.searchParams.get("owner"), "kr_incremental");
  assert.equal(withKind.searchParams.get("kind"), "other");
  assert.equal(withKind.searchParams.get("timeframe"), null);
});

test("loadWithCursorRecovery 는 커서 410 만료를 첫 페이지로 한 번 복구한다", async () => {
  assert.equal(isCursorExpiredError(new ApiError(410, "Gone")), true);
  assert.equal(isCursorExpiredError(new ApiError(404, "Not Found")), false);
  assert.equal(isCursorExpiredError(new Error("network")), false);

  const calls: Array<string | undefined> = [];
  let expiredCallbacks = 0;
  const recovered = await loadWithCursorRecovery(
    "cursor-1",
    async (cursor) => {
      calls.push(cursor);
      if (cursor) throw new ApiError(410, "Gone");
      return "fresh";
    },
    () => { expiredCallbacks += 1; },
  );
  assert.deepEqual(recovered, { page: "fresh", expired: true });
  assert.deepEqual(calls, ["cursor-1", undefined]);
  assert.equal(expiredCallbacks, 1);

  const firstPageCalls: Array<string | undefined> = [];
  const firstPage = await loadWithCursorRecovery(undefined, async (cursor) => {
    firstPageCalls.push(cursor);
    return "page-1";
  });
  assert.deepEqual(firstPage, { page: "page-1", expired: false });
  assert.deepEqual(firstPageCalls, [undefined]);

  await assert.rejects(
    () => loadWithCursorRecovery(undefined, async () => { throw new ApiError(410, "Gone"); }),
    /Gone/,
  );

  let nonExpiredCalls = 0;
  await assert.rejects(
    () => loadWithCursorRecovery("cursor-1", async () => { nonExpiredCalls += 1; throw new ApiError(500, "Boom"); }),
    /Boom/,
  );
  assert.equal(nonExpiredCalls, 1);
});
