/** The server owns detailed user messages. Callers supply the minimal local fallback. */
export function userMessage(cause: unknown, fallback: string): string {
  const record = cause && typeof cause === "object" ? cause as Record<string, unknown> : undefined;
  const payload = record?.payload && typeof record.payload === "object"
    ? record.payload as Record<string, unknown> : record;
  const message = payload?.message ?? record?.message ?? cause;
  // Match the server's optional symbol prefix only for sentence detection.
  // Preserve the original message; the server owns internal-trace filtering.
  if (typeof message === "string" && /^[가-힣]/.test(message.trim().replace(/^[A-Z0-9][A-Z0-9.\-]{0,11}: /, ""))) return message;
  return fallback;
}
