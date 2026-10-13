/**
 * UC-4 — the core's periodic-check verdict (`desk_chart.periodic_check`).
 *
 * The server decides whether the tail it fetched connected to the prior
 * observation's API authority boundary. The browser only reads the verdict:
 * `applied` / `full_recompletion` carry a new observation to apply,
 * `skipped` / `prefix_not_connected` / `error` mean "nothing was confirmed" —
 * the displayed series and its boundary stay as they are.
 */
export type PeriodicCheckState =
  | "applied"
  | "skipped"
  | "prefix_not_connected"
  | "error"
  | "full_recompletion";

export type PeriodicCheck = {
  contract: "uc4_periodic_check_v1";
  state: PeriodicCheckState;
  reason: string;
  priorRequestGeneration: number | null;
  priorApiAuthorityBefore: number | null;
  requestGeneration: number | null;
  apiAuthorityBefore: number | null;
  boundaryAdvanced: boolean;
  pages: number;
  confirmedFrom: number | null;
  confirmedTo: number | null;
  corrected: { matched: number; priceMismatch: number; apiOnly: number; priorOnly: number };
  newlyAuthoritativeRows: number;
  journalId: string | null;
};

const STATES = new Set<PeriodicCheckState>([
  "applied", "skipped", "prefix_not_connected", "error", "full_recompletion",
]);
const int = (value: unknown): number | null =>
  typeof value === "number" && Number.isSafeInteger(value) ? value : null;
const count = (value: unknown): number => {
  const n = int(value);
  return n != null && n >= 0 ? n : 0;
};

/** null = absent or not this contract (never guessed into a state). */
export function decodePeriodicCheck(raw: unknown): PeriodicCheck | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const v = raw as Record<string, unknown>;
  if (v.contract !== "uc4_periodic_check_v1" || typeof v.state !== "string" ||
      !STATES.has(v.state as PeriodicCheckState)) return null;
  const corrected = v.corrected && typeof v.corrected === "object"
    ? v.corrected as Record<string, unknown>
    : {};
  return {
    contract: "uc4_periodic_check_v1",
    state: v.state as PeriodicCheckState,
    reason: typeof v.reason === "string" ? v.reason : "",
    priorRequestGeneration: int(v.prior_request_generation),
    priorApiAuthorityBefore: int(v.prior_api_authority_before),
    requestGeneration: int(v.request_generation),
    apiAuthorityBefore: int(v.api_authority_before),
    boundaryAdvanced: v.boundary_advanced === true,
    pages: count(v.pages),
    confirmedFrom: int(v.confirmed_from),
    confirmedTo: int(v.confirmed_to),
    corrected: {
      matched: count(corrected.matched),
      priceMismatch: count(corrected.price_mismatch),
      apiOnly: count(corrected.api_only),
      priorOnly: count(corrected.prior_only),
    },
    newlyAuthoritativeRows: count(v.newly_authoritative_rows),
    journalId: typeof v.journal_id === "string" ? v.journal_id : null,
  };
}
