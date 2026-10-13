import assert from "node:assert/strict";
import test from "node:test";

import {
  DS_THEME_STORAGE_KEY,
  getDsThemeServerSnapshot,
  getDsThemeSnapshot,
  setDsTheme,
  subscribeDsTheme,
  themeFromStoredValue,
} from "../generated/frontend-shared/hooks/use-ds-theme";

class MemoryStorage {
  readonly values = new Map<string, string>();
  failGet = false;
  failSet = false;

  getItem(key: string): string | null {
    if (this.failGet) throw new DOMException("blocked", "SecurityError");
    return this.values.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    if (this.failSet) throw new DOMException("blocked", "SecurityError");
    this.values.set(key, value);
  }
}

test("N13 U6 shared theme store는 SSR·저장 실패·storage remove/clear를 처리한다", () => {
  assert.equal(themeFromStoredValue("dark"), "dark");
  assert.equal(themeFromStoredValue("broken"), "light");
  assert.equal(getDsThemeServerSnapshot(), "light");

  const previousWindow = globalThis.window;
  const localStorage = new MemoryStorage();
  localStorage.values.set(DS_THEME_STORAGE_KEY, "dark");
  const fakeWindow = new EventTarget() as EventTarget & { localStorage: MemoryStorage };
  fakeWindow.localStorage = localStorage;
  Object.defineProperty(globalThis, "window", { configurable: true, value: fakeWindow });

  let changes = 0;
  const unsubscribe = subscribeDsTheme(() => { changes += 1; });
  try {
    assert.equal(getDsThemeSnapshot(), "dark");
    localStorage.failSet = true;
    setDsTheme("light");
    assert.equal(changes, 1);
    assert.equal(getDsThemeSnapshot(), "light", "낡은 저장 dark가 메모리 토글을 되돌리면 안 된다");

    const storageEvent = new Event("storage");
    Object.defineProperties(storageEvent, {
      key: { value: DS_THEME_STORAGE_KEY },
      newValue: { value: "dark" },
      storageArea: { value: localStorage },
    });
    fakeWindow.dispatchEvent(storageEvent);
    assert.equal(getDsThemeSnapshot(), "dark");

    const removeEvent = new Event("storage");
    Object.defineProperties(removeEvent, {
      key: { value: DS_THEME_STORAGE_KEY },
      newValue: { value: null },
      storageArea: { value: localStorage },
    });
    fakeWindow.dispatchEvent(removeEvent);
    assert.equal(getDsThemeSnapshot(), "light");

    setDsTheme("dark");
    const clearEvent = new Event("storage");
    Object.defineProperties(clearEvent, {
      key: { value: null },
      newValue: { value: null },
      storageArea: { value: localStorage },
    });
    fakeWindow.dispatchEvent(clearEvent);
    assert.equal(getDsThemeSnapshot(), "light");
  } finally {
    unsubscribe();
    if (previousWindow === undefined) Reflect.deleteProperty(globalThis, "window");
    else Object.defineProperty(globalThis, "window", { configurable: true, value: previousWindow });
  }
});
