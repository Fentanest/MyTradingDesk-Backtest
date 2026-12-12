/** 종목명 조회 캐시 순수 로직. 정상 응답만 캐시하고 일시 오류는 짧은 쿨다운 뒤 재시도한다. */
export const SYMBOL_FAILURE_COOLDOWN_MS = 5000;

export type SymbolNameStores = {
  cache: Map<string, string>;
  inflight: Set<string>;
  failedUntil: Map<string, number>;
};

export function createSymbolNameStores(): SymbolNameStores {
  return { cache: new Map(), inflight: new Set(), failedUntil: new Map() };
}

/** 키별로 한 번만 조회한다. 반환값: 조회를 시작해 끝난 경우 true(캐시 갱신), 건너뛰었거나 실패면 false. */
export async function fetchSymbolNameOnce(
  key: string,
  fetcher: () => Promise<string | undefined | null>,
  stores: SymbolNameStores,
  nowMs: number,
): Promise<boolean> {
  if (stores.cache.has(key) || stores.inflight.has(key)) return false;
  if ((stores.failedUntil.get(key) ?? 0) > nowMs) return false;
  stores.inflight.add(key);
  try {
    const name = await fetcher();
    stores.cache.set(key, name ?? "");
    stores.failedUntil.delete(key);
    return true;
  } catch {
    stores.failedUntil.set(key, nowMs + SYMBOL_FAILURE_COOLDOWN_MS);
    return false;
  } finally {
    stores.inflight.delete(key);
  }
}

/** 입력 순서를 보존하며 동시에 최대 limit 건만 실행한다. isCancelled 가 true 면 새 작업을 시작하지 않는다. */
export async function mapWithConcurrency<T, R>(
  items: readonly T[],
  limit: number,
  fn: (item: T, index: number) => Promise<R>,
  isCancelled: () => boolean = () => false,
): Promise<(R | undefined)[]> {
  const results: (R | undefined)[] = new Array(items.length).fill(undefined);
  let next = 0;
  const worker = async () => {
    while (!isCancelled()) {
      const i = next++;
      if (i >= items.length) return;
      results[i] = await fn(items[i], i);
    }
  };
  await Promise.all(Array.from({ length: Math.max(1, Math.min(limit, items.length)) }, worker));
  return results;
}
