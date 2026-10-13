export type SessionCacheEntry<T> = {
  syncedAt: number;
  data: T;
};

export function relativeTime(timestamp: number) {
  const seconds = Math.max(0, Math.floor((Date.now() - timestamp) / 1000));
  if (seconds < 3) return "방금 반영";
  if (seconds < 60) return `${seconds}초 전 반영`;
  return `${Math.floor(seconds / 60)}분 전 반영`;
}

export function sessionCacheKey(...segments: string[]) {
  return segments.join(":");
}

export function readSessionCacheEntry<T>(key: string, ttlMs: number) {
  if (typeof window === "undefined") {
    return null;
  }

  try {
    const raw = window.sessionStorage.getItem(key);
    if (!raw) {
      return null;
    }
    const parsed = JSON.parse(raw) as SessionCacheEntry<T>;
    if (!parsed || typeof parsed.syncedAt !== "number") {
      window.sessionStorage.removeItem(key);
      return null;
    }
    if (Date.now() - parsed.syncedAt > ttlMs) {
      window.sessionStorage.removeItem(key);
      return null;
    }
    return parsed;
  } catch {
    return null;
  }
}

export function writeSessionCacheEntry<T>(key: string, entry: SessionCacheEntry<T>) {
  if (typeof window === "undefined") {
    return;
  }
  try {
    window.sessionStorage.setItem(key, JSON.stringify(entry));
  } catch {
    // Ignore storage failures and fall back to in-memory state.
  }
}
