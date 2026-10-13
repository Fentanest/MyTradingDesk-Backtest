/**
 * 국장 세션 계약 테스트.
 *
 * Rust/Go/desk가 읽는 같은 JSON v3에서 named boundary와 시행일 selector를 해석한다. 숫자 경계가
 * projection에 복제되거나 09:00:30·15:20·15:30·15:40 ±1초가 어긋나면 실패한다.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { describeMarketStatus } from "@/lib/markets/domestic-market-time";

type DeskWindow = {
  code: string;
  start_boundary: string;
  end_boundary: string;
  label: string;
  regular_open: boolean;
  nxt_open: boolean;
  single_price: boolean;
  tradeable: boolean;
  order_entry_only: boolean;
  execution_open: boolean;
};

type DomesticSessionContract = {
  version: number;
  timezone: string;
  boundaries: Record<string, number>;
  effective_selector: {
    rules: Array<{ effective_from: string; schedule: string }>;
    legacy_overrides: {
      boundaries: Record<string, number>;
      desk_window: DeskWindow;
    };
  };
  official_windows: {
    krx: unknown[];
    nxt: unknown[];
  };
  projections: {
    venue_phase_windows: {
      krx: unknown[];
      nxt: unknown[];
    };
    desk_windows: DeskWindow[];
  };
  required_boundary_probes: string[];
};

function locateDomesticSessionContract() {
  let dir = dirname(fileURLToPath(import.meta.url));
  for (let depth = 0; depth < 12; depth += 1) {
    const candidate = join(dir, "contracts", "domestic-session-contract.json");
    try {
      return readFileSync(candidate, "utf8");
    } catch {
      const parent = dirname(dir);
      if (parent === dir) break;
      dir = parent;
    }
  }
  throw new Error(
    "domestic-session-contract.json 을 찾지 못했다 — 국장 3구현 계약이 끊긴다",
  );
}

const contract = JSON.parse(
  locateDomesticSessionContract(),
) as DomesticSessionContract;

function boundary(name: string, legacy = false) {
  const value = legacy
    ? contract.effective_selector.legacy_overrides.boundaries[name] ??
      contract.boundaries[name]
    : contract.boundaries[name];
  assert.equal(typeof value, "number", `계약 경계 ${name}가 없다`);
  return value;
}

function expectedWindow(second: number, legacy = false) {
  const window = contract.projections.desk_windows.find(
    (candidate) =>
      boundary(candidate.start_boundary, legacy) <= second &&
      second < boundary(candidate.end_boundary, legacy),
  );
  assert.ok(window, `desk projection이 ${second}초를 덮지 않는다`);
  if (legacy && window.code === "nxt_after") {
    return { ...window, ...contract.effective_selector.legacy_overrides.desk_window };
  }
  return window;
}

function assertDeskSecond(second: number, date = "2026-09-14") {
  const legacy = date < contract.effective_selector.rules[0].effective_from;
  const base = Date.parse(`${date}T00:00:00+09:00`);
  const got = describeMarketStatus(new Date(base + second * 1000));
  const window = expectedWindow(second, legacy);
  assert.deepEqual(
    {
      label: got.label,
      regularOpen: got.regularOpen,
      nxtOpen: got.nxtOpen,
      singlePrice: got.singlePrice,
      tradeable: got.tradeable,
      orderEntryOnly: got.orderEntryOnly,
      executionOpen: got.executionOpen,
    },
    {
      label: window.label,
      regularOpen: window.regular_open,
      nxtOpen: window.nxt_open,
      singlePrice: window.single_price,
      tradeable: window.tradeable,
      orderEntryOnly: window.order_entry_only,
      executionOpen: window.execution_open,
    },
    `${window.code}@${second}`,
  );
}

test("국장 desk state가 named-boundary 계약본과 같다", () => {
  assert.equal(contract.version, 3);
  assert.equal(contract.timezone, "Asia/Seoul");
  assert.ok(contract.official_windows.krx.length > 0);
  assert.ok(contract.official_windows.nxt.length > 0);
  assert.ok(contract.projections.venue_phase_windows.krx.length > 0);
  assert.ok(contract.projections.venue_phase_windows.nxt.length > 0);
  assert.ok(contract.projections.desk_windows.length > 0);

  assert.equal(
    boundary(contract.projections.desk_windows[0].start_boundary),
    0,
  );
  assert.equal(
    boundary(
      contract.projections.desk_windows[
        contract.projections.desk_windows.length - 1
      ].end_boundary,
    ),
    24 * 60 * 60,
  );
  contract.projections.desk_windows.forEach((window, index) => {
    const start = boundary(window.start_boundary);
    const end = boundary(window.end_boundary);
    if (index > 0) {
      assert.equal(
        start,
        boundary(contract.projections.desk_windows[index - 1].end_boundary),
        `desk window ${index} 사이에 빈틈/겹침이 있다`,
      );
    }
    for (const second of new Set([start, Math.floor((start + end) / 2), end - 1])) {
      assertDeskSecond(second);
    }
  });
});

test("09:00:30·15:20·15:30·15:40 경계 ±1초가 계약본과 같다", () => {
  assert.deepEqual(contract.required_boundary_probes, [
    "nxt_main_open",
    "nxt_close_restriction_open",
    "nxt_after_order_open",
    "nxt_after_execution_open",
    "krx_after_open",
    "krx_after_close",
  ]);
  for (const name of contract.required_boundary_probes) {
    const at = boundary(name);
    for (const offset of [-1, 0, 1]) {
      assertDeskSecond(at + offset);
    }
  }
});

test("9/11 종전 슬롯과 9/14 애프터마켓 경계가 시행일 selector를 따른다", () => {
  const cases = [
    [15, 59, 59],
    [16, 0, 0],
    [17, 59, 59],
    [18, 0, 0],
    [19, 59, 59],
    [20, 0, 0],
  ] as const;
  for (const date of ["2026-09-11", "2026-09-14"]) {
    for (const [hour, minute, second] of cases) {
      assertDeskSecond(hour * 3600 + minute * 60 + second, date);
    }
  }
  assert.equal(
    describeMarketStatus(new Date("2026-09-11T18:00:00+09:00")).label,
    "NXT 애프터",
  );
  assert.equal(
    describeMarketStatus(new Date("2026-09-14T18:00:00+09:00")).label,
    "KRX + NXT 애프터마켓",
  );
});

test("주말에는 계약상 desk 상태가 전부 닫힌다", () => {
  const got = describeMarketStatus(new Date("2026-06-13T10:00:00+09:00"));
  assert.deepEqual(
    {
      label: got.label,
      regularOpen: got.regularOpen,
      nxtOpen: got.nxtOpen,
      singlePrice: got.singlePrice,
      tradeable: got.tradeable,
      orderEntryOnly: got.orderEntryOnly,
      executionOpen: got.executionOpen,
    },
    {
      label: "장 마감",
      regularOpen: false,
      nxtOpen: false,
      singlePrice: false,
      tradeable: false,
      orderEntryOnly: false,
      executionOpen: false,
    },
  );
});
