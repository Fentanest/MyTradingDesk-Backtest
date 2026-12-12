export const CONFIRMED_END_DATE_MAX_LEN = 256;
export const TRADES_PAGE_SIZE = 100;
const CONFIRMED_END_DATE_CONCURRENCY = 4;

/** 쉼표로 이은 길이가 maxLen 이하가 되도록 종목을 묶는다(빈 값·중복 제거). */
export function chunkSymbolsByLength(
  symbols: readonly string[],
  maxLen = CONFIRMED_END_DATE_MAX_LEN,
): string[][] {
  const chunks: string[][] = [];
  let current: string[] = [];
  let length = 0;
  for (const symbol of new Set(symbols.filter(Boolean))) {
    const added = current.length === 0 ? symbol.length : symbol.length + 1;
    if (current.length > 0 && length + added > maxLen) {
      chunks.push(current);
      current = [];
      length = 0;
    }
    length += current.length === 0 ? symbol.length : symbol.length + 1;
    current.push(symbol);
  }
  if (current.length > 0) chunks.push(current);
  return chunks;
}

export type ConfirmedEndDateFetcher = (
  path: string,
  options?: { signal?: AbortSignal },
) => Promise<{ data: { end_date: string | null } }>;

/** 종목을 256자 단위로 나눠 조회하고, 모두 확정일이 있을 때만 가장 이른 날짜를 돌려준다. */
export async function fetchConfirmedEndDateChunked(
  symbols: readonly string[],
  params: Record<string, string>,
  fetcher: ConfirmedEndDateFetcher,
  signal?: AbortSignal,
): Promise<string | null> {
  const chunks = chunkSymbolsByLength(symbols);
  const dates: Array<string | null> = new Array(chunks.length).fill(null);
  let next = 0;
  const worker = async () => {
    while (next < chunks.length) {
      const index = next++;
      const query = new URLSearchParams({ symbols: chunks[index].join(","), ...params });
      const response = await fetcher(`/api/backtest/confirmed-end-date?${query}`, { signal });
      dates[index] = response.data.end_date;
    }
  };
  await Promise.all(
    Array.from({ length: Math.min(CONFIRMED_END_DATE_CONCURRENCY, chunks.length) }, worker),
  );
  if (dates.length === 0 || dates.some(date => date === null)) return null;
  return (dates as string[]).reduce((min, date) => (date < min ? date : min));
}

export function paginateTrades<T>(trades: readonly T[], page: number, pageSize = TRADES_PAGE_SIZE) {
  const total = trades.length;
  const totalPages = Math.max(1, Math.ceil(total / pageSize));
  const clamped = Math.min(Math.max(0, Math.trunc(page) || 0), totalPages - 1);
  const startIndex = clamped * pageSize;
  const endIndex = Math.min(startIndex + pageSize, total);
  return { items: trades.slice(startIndex, endIndex), page: clamped, totalPages, startIndex, endIndex, total };
}

interface LabeledStrategy {
  id?: string;
  name?: string;
  params?: Record<string, { label?: string } | undefined>;
}

/** strategy_id 일치를 우선하고, 없을 때만 이름으로 찾는다. */
export function resolveGridParamLabel(
  strategies: readonly LabeledStrategy[],
  strategyId: string | null | undefined,
  strategyName: string,
  paramKey: string,
): string {
  const byId = strategyId ? strategies.find(s => s.id === strategyId) : undefined;
  const label = byId?.params?.[paramKey]?.label
    ?? strategies.find(s => s.name === strategyName)?.params?.[paramKey]?.label;
  return label ?? paramKey;
}
