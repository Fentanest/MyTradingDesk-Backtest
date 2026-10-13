/** Browser-local display preference only; no token, account, or pricing data. */

const AFTER_COST_STORAGE_KEY = "portfolio-after-cost-return-enabled";

export function loadAfterCostPreference(): boolean {
  try {
    return window.localStorage.getItem(AFTER_COST_STORAGE_KEY) === "true";
  } catch {
    return false;
  }
}

export function saveAfterCostPreference(value: boolean): void {
  try {
    window.localStorage.setItem(AFTER_COST_STORAGE_KEY, String(value));
  } catch {
    // Storage-disabled browsers keep the preference for the current mount only.
  }
}
