import assert from "node:assert/strict";
import test from "node:test";

import type { DeskLiveAxis, DeskLiveQuoteFrame } from "./types";
import { createTapeReducer } from "./stream";

function frame(
  code: string,
  price: number,
  axis: DeskLiveAxis,
  overrides: Partial<DeskLiveQuoteFrame> = {},
): DeskLiveQuoteFrame {
  return {
    code,
    price,
    change: 1,
    changeRate: 0.1,
    tradeVolume: 2,
    accVolume: 10,
    open: price - 1,
    high: price,
    low: price - 2,
    strength: 101,
    tradeTime: "10:00:00",
    ts: 1_000,
    axis,
    tradeTs: 1,
    tradingDate: "2026-09-21",
    priceBasis: null,
    ...overrides,
  };
}


test("같은 초의 후속 체결은 store 최신가와 테이프 원문 순서를 모두 갱신한다", () => {
  const sameSecond = [
    frame("005930", 72_000, "UN", { tradeTime: "10:00:00", ts: 1_000 }),
    frame("005930", 72_100, "UN", { tradeTime: "10:00:00", ts: 1_001 }),
  ];
  const tape = createTapeReducer();
  for (const item of sameSecond) {
    tape.push({ price: item.price, qty: item.tradeVolume, tradeTime: item.tradeTime });
  }
  assert.deepEqual(tape.rows().map((item) => item.px), [72_100, 72_000]);
});

test("같은 초·같은 가격의 별도 체결도 중복 제거하지 않고 테이프에 두 건 보존한다", () => {
  const duplicates = [
    frame("005930", 72_000, "UN", { tradeTime: "10:00:00", tradeVolume: 2, ts: 1_000 }),
    frame("005930", 72_000, "UN", { tradeTime: "10:00:00", tradeVolume: 3, ts: 1_001 }),
  ];
  const tape = createTapeReducer();
  for (const item of duplicates) {
    tape.push({ price: item.price, qty: item.tradeVolume, tradeTime: item.tradeTime });
  }
  assert.deepEqual(tape.rows().map((item) => item.qty), [3, 2]);
});
