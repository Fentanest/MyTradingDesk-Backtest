const KR_SINGLE_CODE = /^\d{6}$/;
const KR_MULTI_CODE = /^(?=.*\d)[A-Z0-9]{6}$/i;
const US_UPPER_TICKER = /^[A-Z][A-Z0-9.-]{0,15}$/;

/**
 * Extract batch stock codes from pasted text only when the user pasted either:
 * - a multi-token list separated by commas/whitespace where every token is a valid code
 *   (KR 6-char codes with at least one digit, or US strictly uppercase tickers), or
 * - a single KR 6-digit numeric code.
 *
 * Returns `null` for ordinary symbol-name pastes (e.g. "삼성전자", "Apple", "Berkshire Hathaway")
 * so the native input paste runs and triggers autocomplete search.
 */
export function extractPastedStockCodes(
  pastedText: string,
  market: "kr" | "us",
): string[] | null {
  const trimmed = pastedText.trim();
  if (!trimmed) return null;
  const tokens = trimmed.split(/[,\s]+/).filter(Boolean);
  if (tokens.length === 0) return null;

  if (tokens.length === 1) {
    const raw = tokens[0];
    if (market === "kr" && KR_SINGLE_CODE.test(raw)) {
      return [raw];
    }
    return null;
  }

  if (market === "kr") {
    if (!tokens.every((token) => KR_MULTI_CODE.test(token))) return null;
    return [...new Set(tokens.map((token) => token.toUpperCase()))];
  }

  if (!tokens.every((token) => US_UPPER_TICKER.test(token))) return null;
  return [...new Set(tokens)];
}
