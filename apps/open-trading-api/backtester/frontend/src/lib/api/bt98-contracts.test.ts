import assert from "node:assert/strict";
import test from "node:test";
import { buildGapPreviewParams } from "./backtest-run-check";
import { coordinateFailureText } from "./ingestion-observability";

const base = { symbol: "AAPL", period: "D", dateFrom: "2026-09-01", dateTo: "2026-09-03" };

test("BT98 gapPreview 미장은 선택 세션을 그대로 질의하고 전체 세션이면 session 을 생략한다", () => {
  for (const s of ["premarket", "daytime", "after", "regular"] as const)
    assert.equal(buildGapPreviewParams({ ...base, market: "us", venue: "krx", usSession: s }).get("session"), s);
  const all = buildGapPreviewParams({ ...base, market: "us", venue: "krx", usSession: undefined });
  assert.equal(all.has("session"), false);
  assert.equal(all.get("venue"), "us");
});

test("BT98 gapPreview 국장은 거래소별 세션 코드를 쓴다", () => {
  assert.equal(buildGapPreviewParams({ ...base, market: "kr", venue: "nxt", usSession: undefined }).get("session"), "NX");
  assert.equal(buildGapPreviewParams({ ...base, market: "kr", venue: "krx", usSession: "premarket" }).get("session"), "J");
});

test("BT98 보류 좌표 원인 문구: 구 응답은 보관된 오류 종류, 둘 다 없으면 대시", () => {
  const text = (row: Record<string, unknown>) => coordinateFailureText(row as never);
  assert.equal(text({ last_error_class: "basis_mismatch" }), "자료 기준 불일치");
  assert.equal(text({ last_error_class: null }), "—");
});
