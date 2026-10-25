/** The server owns detailed user messages. Callers supply the minimal local fallback. */
export function userMessage(cause: unknown, fallback: string): string {
  const record = cause && typeof cause === "object" ? cause as Record<string, unknown> : undefined;
  const payload = record?.payload && typeof record.payload === "object"
    ? record.payload as Record<string, unknown> : record;
  const message = payload?.message ?? record?.message ?? cause;
  // Match the server's Korean sentence rule; an English diagnostic containing
  // one Korean word must not expose internal paths or implementation details.
  if (typeof message === "string" && /^[가-힣]/.test(message.trim())) return message;
  return fallback;
}
