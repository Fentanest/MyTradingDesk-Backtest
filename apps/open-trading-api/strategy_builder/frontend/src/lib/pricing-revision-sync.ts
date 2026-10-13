/**
 * Pricing mutations publish an account revision through localStorage for other
 * tabs and a CustomEvent for the current document. The revision is a change
 * notification only: portfolio batch projections own a different, aggregate
 * revision and must never use this account value as their scheduler identity.
 */

export const PRICING_REVISION_STORAGE_KEY = "portfolio:pricing-revision";
export const PRICING_REVISION_EVENT_NAME = "portfolio:pricing-revision-updated";

type PricingRevisionTarget = Pick<Window, "addEventListener" | "removeEventListener" | "dispatchEvent" | "localStorage">;

export function publishPricingRevision(revision: string, target: PricingRevisionTarget | undefined = typeof window === "undefined" ? undefined : window) {
  const next = revision.trim();
  if (!next || !target) return;
  try {
    target.localStorage.setItem(PRICING_REVISION_STORAGE_KEY, next);
  } catch {
    // Storage can be disabled; the current document must still revalue.
  }
  target.dispatchEvent(new CustomEvent(PRICING_REVISION_EVENT_NAME, { detail: { revision: next } }));
}

export function subscribePricingRevision(onRevision: (revision: string) => void, target: PricingRevisionTarget | undefined = typeof window === "undefined" ? undefined : window) {
  if (!target) return () => {};
  const onLocal = (event: Event) => {
    const revision = (event as CustomEvent<{ revision?: string }>).detail?.revision?.trim();
    if (revision) onRevision(revision);
  };
  const onStorage = (event: StorageEvent) => {
    if (event.key !== PRICING_REVISION_STORAGE_KEY) return;
    const revision = event.newValue?.trim();
    if (revision) onRevision(revision);
  };
  target.addEventListener(PRICING_REVISION_EVENT_NAME, onLocal);
  target.addEventListener("storage", onStorage);
  return () => {
    target.removeEventListener(PRICING_REVISION_EVENT_NAME, onLocal);
    target.removeEventListener("storage", onStorage);
  };
}
