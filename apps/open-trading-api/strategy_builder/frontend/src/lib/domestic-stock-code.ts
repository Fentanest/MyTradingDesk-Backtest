export function normalizeDomesticStockCode(code: string | null | undefined) {
  const trimmed = `${code ?? ""}`.trim().toUpperCase().replace(/^A/, "");
  const digits = trimmed.replace(/\D/g, "");
  if (!digits) {
    return "";
  }
  if (digits.length > 6) {
    return "";
  }
  if (digits.length === 6) {
    return digits;
  }
  return digits.padStart(6, "0");
}

export function normalizeDomesticStockCodeWithPrefix(
  code: string | null | undefined,
) {
  const normalized = normalizeDomesticStockCode(code);
  return normalized ? `A${normalized}` : "";
}

export function displayDomesticStockCode(code: string | null | undefined) {
  return normalizeDomesticStockCode(code);
}
