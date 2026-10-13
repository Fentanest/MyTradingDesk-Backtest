import assert from "node:assert/strict";
import test from "node:test";

import {
  PRICING_REVISION_EVENT_NAME,
  PRICING_REVISION_STORAGE_KEY,
  publishPricingRevision,
  subscribePricingRevision,
} from "./pricing-revision-sync";

function fakeWindow(storageThrows = false) {
  const events = new EventTarget();
  const writes: Array<[string, string]> = [];
  return {
    target: {
      addEventListener: events.addEventListener.bind(events),
      removeEventListener: events.removeEventListener.bind(events),
      dispatchEvent: events.dispatchEvent.bind(events),
      localStorage: {
        setItem(key: string, value: string) {
          if (storageThrows) throw new Error("storage disabled");
          writes.push([key, value]);
        },
      },
    } as unknown as Window,
    events,
    writes,
  };
}

test("설정 저장 revision은 storage와 같은 문서 구독자에 각각 한 번 전달된다", () => {
  const fake = fakeWindow();
  const received: string[] = [];
  const unsubscribe = subscribePricingRevision((revision) => received.push(revision), fake.target);
  publishPricingRevision(" pricing-new ", fake.target);
  unsubscribe();
  assert.deepEqual(fake.writes, [[PRICING_REVISION_STORAGE_KEY, "pricing-new"]]);
  assert.deepEqual(received, ["pricing-new"]);
});

test("storage 저장 실패도 서버 저장 성공 통지를 막지 않는다", () => {
  const fake = fakeWindow(true);
  const received: string[] = [];
  const unsubscribe = subscribePricingRevision((revision) => received.push(revision), fake.target);
  publishPricingRevision("pricing-new", fake.target);
  unsubscribe();
  assert.deepEqual(received, ["pricing-new"]);
});

test("다른 탭 storage 통지는 구독되고 해제 뒤에는 무시된다", () => {
  const fake = fakeWindow();
  const received: string[] = [];
  const unsubscribe = subscribePricingRevision((revision) => received.push(revision), fake.target);
  const event = new Event("storage") as Event & { key: string; newValue: string };
  event.key = PRICING_REVISION_STORAGE_KEY;
  event.newValue = "pricing-other-tab";
  fake.events.dispatchEvent(event);
  unsubscribe();
  fake.events.dispatchEvent(new CustomEvent(PRICING_REVISION_EVENT_NAME, { detail: { revision: "ignored" } }));
  assert.deepEqual(received, ["pricing-other-tab"]);
});

