/** N6 manual-order consent is browser-local and server-scoped. Broker changes
 * invalidate it permanently; calendar clocks and browser dates are not authority.
 * Storage failure poisons skips for this page, so an inaccessible old record
 * cannot revive when storage starts working again. Dry-run callers never enter.
 */
const PREFIX = "desk-order-confirm:v1:";
let storageFailed = false;
let policyRevision = 0;
export function orderConfirmationRevision(): number { return policyRevision; }

export function resetOrderConfirmation(market?: string): void {
  policyRevision += 1;
  try {
    const prefix = `${PREFIX}${market ? `${market}:` : ""}`;
    for (const key of Object.keys(window.localStorage)) {
      if (key.startsWith(prefix)) window.localStorage.removeItem(key);
    }
  } catch { storageFailed = true; }
}

export function canSkipOrderConfirmation(market: string, scope: string, known: boolean, marketOrder: boolean, hydrated: boolean): boolean {
  if (storageFailed || !hydrated || !known || !scope || marketOrder) return false;
  try {
    const value = window.localStorage.getItem(`${PREFIX}${market}:${scope}`);
    if (value === null) return false;
    const record = JSON.parse(value);
    if (record?.version !== 1 || record?.market !== market || record?.scope !== scope || record?.confirmed !== true) {
      resetOrderConfirmation(market); return false;
    }
    return true;
  } catch { storageFailed = true; resetOrderConfirmation(market); return false; }
}

export function rememberOrderConfirmation(market: string, scope: string): void {
  if (storageFailed || !scope) return;
  resetOrderConfirmation(market);
  try {
    window.localStorage.setItem(`${PREFIX}${market}:${scope}`, JSON.stringify({ version: 1, market, scope, confirmed: true }));
  } catch { storageFailed = true; }
}
