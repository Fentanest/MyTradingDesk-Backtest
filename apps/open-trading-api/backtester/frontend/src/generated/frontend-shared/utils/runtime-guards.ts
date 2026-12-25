/**
 * Pure runtime type guards shared by WTS and BT API decoders.
 *
 * Protocol responses are untrusted JSON. These guards keep the checks small,
 * explicit and dependency-free so both apps reject malformed payloads the same
 * way instead of maintaining near-identical local helpers.
 */

export type JsonRecord = Record<string, unknown>;

export function isPlainObject(value: unknown): value is JsonRecord {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function isNonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.length > 0;
}

export function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

/** Safe non-negative integer (counts, timestamps, offsets). */
export function isSafeNonNegInt(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

export const SHA256_HEX_RE = /^[a-f0-9]{64}$/;

export function isSha256Hex(value: unknown, prefix = ""): value is string {
  if (typeof value !== "string") return false;
  if (!prefix) return SHA256_HEX_RE.test(value);
  return new RegExp(`^${prefix}[a-f0-9]{64}$`).test(value);
}

/** ISO-8601 instant carrying an explicit zone (`Z` or numeric offset). */
export const ISO_WITH_ZONE_RE = /(?:Z|[+-]\d{2}:?\d{2})$/i;

export function isIsoWithZone(value: unknown): value is string {
  return typeof value === "string" && ISO_WITH_ZONE_RE.test(value) && Number.isFinite(Date.parse(value));
}

export function isOneOf<T extends string>(
  value: unknown,
  allowed: readonly T[],
): value is T {
  return typeof value === "string" && (allowed as readonly string[]).includes(value);
}

export function hasKeys(
  value: JsonRecord,
  keys: readonly string[],
): boolean {
  return keys.every((key) => Object.prototype.hasOwnProperty.call(value, key));
}

export function isNullableString(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}

export function isNullableIsoWithZone(value: unknown): value is string | null {
  return value === null || isIsoWithZone(value);
}
