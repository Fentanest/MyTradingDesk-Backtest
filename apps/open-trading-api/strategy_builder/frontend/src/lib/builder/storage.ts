/**
 * Volume-backed Helper for Custom Strategies
 */

import {
  listBuilderCustomStrategies,
  syncBuilderCustomStrategies,
} from "@/lib/api/workspace-state";
import type { StoredStrategy, BuilderState } from "@/types/builder";

const STORAGE_KEY = "kis2_custom_strategies";
const MAX_STRATEGIES = 50;

function generateId(): string {
  return `custom_${Date.now()}_${Math.random().toString(36).substring(2, 9)}`;
}

function normalizeStrategy(strategy: StoredStrategy): StoredStrategy | null {
  const id = strategy.id?.trim();
  if (!id || !strategy.state?.metadata?.name) {
    return null;
  }
  return {
    ...strategy,
    id,
    name: strategy.name?.trim() || strategy.state.metadata.name,
    createdAt: strategy.createdAt?.trim() || strategy.updatedAt?.trim() || new Date().toISOString(),
    updatedAt: strategy.updatedAt?.trim() || strategy.createdAt?.trim() || new Date().toISOString(),
  };
}

function sortStrategies(strategies: StoredStrategy[]): StoredStrategy[] {
  return [...strategies].sort(
    (a, b) =>
      new Date(b.updatedAt || b.createdAt).getTime() -
      new Date(a.updatedAt || a.createdAt).getTime()
  );
}

function limitStrategies(strategies: StoredStrategy[]): StoredStrategy[] {
  return sortStrategies(strategies).slice(0, MAX_STRATEGIES);
}

function mergeStrategies(primary: StoredStrategy[], secondary: StoredStrategy[]): StoredStrategy[] {
  const merged = new Map<string, StoredStrategy>();
  for (const source of [primary, secondary]) {
    for (const candidate of source) {
      const normalized = normalizeStrategy(candidate);
      if (!normalized) continue;
      const existing = merged.get(normalized.id);
      if (!existing) {
        merged.set(normalized.id, normalized);
        continue;
      }
      const existingTime = new Date(existing.updatedAt || existing.createdAt).getTime();
      const incomingTime = new Date(normalized.updatedAt || normalized.createdAt).getTime();
      if (incomingTime >= existingTime) {
        merged.set(normalized.id, normalized);
      }
    }
  }
  return limitStrategies(Array.from(merged.values()));
}

function readCachedStrategies(): StoredStrategy[] {
  if (typeof window === "undefined") {
    return [];
  }
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (!stored) {
      return [];
    }
    const parsed = JSON.parse(stored) as StoredStrategy[];
    return mergeStrategies(parsed, []);
  } catch {
    return [];
  }
}

function strategiesEqual(left: StoredStrategy[], right: StoredStrategy[]): boolean {
  return JSON.stringify(limitStrategies(left)) === JSON.stringify(limitStrategies(right));
}

function persistCachedStrategies(strategies: StoredStrategy[]): void {
  if (typeof window === "undefined") {
    return;
  }

  const normalized = limitStrategies(strategies);
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(normalized));
  } catch (error) {
    if (error instanceof Error && error.name === "QuotaExceededError") {
      const reduced = normalized.slice(0, Math.max(1, Math.floor(normalized.length / 2)));
      localStorage.setItem(STORAGE_KEY, JSON.stringify(reduced));
    }
  }
}

async function syncStrategiesToVolume(strategies: StoredStrategy[]): Promise<StoredStrategy[]> {
  const normalized = limitStrategies(strategies);
  try {
    const response = await syncBuilderCustomStrategies(normalized);
    const remote = mergeStrategies(response.strategies || [], []);
    persistCachedStrategies(remote);
    return remote;
  } catch {
    persistCachedStrategies(normalized);
    return normalized;
  }
}

export async function loadAllStrategies(): Promise<StoredStrategy[]> {
  const cached = readCachedStrategies();
  try {
    const response = await listBuilderCustomStrategies();
    const remote = mergeStrategies(response.strategies || [], []);
    const merged = mergeStrategies(remote, cached);
    if (!strategiesEqual(remote, merged)) {
      return syncStrategiesToVolume(merged);
    }
    persistCachedStrategies(remote);
    return remote;
  } catch {
    return cached;
  }
}

export async function getStrategy(id: string): Promise<StoredStrategy | null> {
  const strategies = await loadAllStrategies();
  return strategies.find((strategy) => strategy.id === id) || null;
}

export async function saveStrategy(
  state: BuilderState,
  existingId?: string,
): Promise<StoredStrategy> {
  const strategies = await loadAllStrategies();
  const now = new Date().toISOString();

  if (existingId) {
    const index = strategies.findIndex((strategy) => strategy.id === existingId);
    if (index !== -1) {
      const updated: StoredStrategy = {
        ...strategies[index],
        name: state.metadata.name,
        updatedAt: now,
        state,
      };
      const nextStrategies = [...strategies];
      nextStrategies[index] = updated;
      const synced = await syncStrategiesToVolume(nextStrategies);
      return synced.find((strategy) => strategy.id === existingId) || updated;
    }
  }

  const created: StoredStrategy = {
    id: generateId(),
    name: state.metadata.name,
    createdAt: now,
    updatedAt: now,
    state,
  };
  const synced = await syncStrategiesToVolume([created, ...strategies]);
  return synced.find((strategy) => strategy.id === created.id) || created;
}

export async function deleteStrategy(id: string): Promise<boolean> {
  const strategies = await loadAllStrategies();
  const filtered = strategies.filter((strategy) => strategy.id !== id);
  if (filtered.length === strategies.length) {
    return false;
  }
  await syncStrategiesToVolume(filtered);
  return true;
}

export async function duplicateStrategy(id: string): Promise<StoredStrategy | null> {
  const original = await getStrategy(id);
  if (!original) {
    return null;
  }

  const newState: BuilderState = {
    ...original.state,
    metadata: {
      ...original.state.metadata,
      id: generateId(),
      name: `${original.name} (복사본)`,
    },
  };

  return saveStrategy(newState);
}

export async function exportAsJson(id: string): Promise<string | null> {
  const strategy = await getStrategy(id);
  if (!strategy) {
    return null;
  }
  return JSON.stringify(strategy.state, null, 2);
}

export async function importFromJson(json: string): Promise<StoredStrategy | null> {
  try {
    const state = JSON.parse(json) as BuilderState;
    if (!state.metadata?.name || !state.indicators || !state.entry || !state.exit) {
      return null;
    }
    return saveStrategy(state);
  } catch {
    return null;
  }
}

export async function clearAllStrategies(): Promise<void> {
  await syncStrategiesToVolume([]);
  if (typeof window !== "undefined") {
    localStorage.removeItem(STORAGE_KEY);
  }
}

export function isStorageAvailable(): boolean {
  if (typeof window === "undefined") {
    return false;
  }

  try {
    const test = "__storage_test__";
    localStorage.setItem(test, test);
    localStorage.removeItem(test);
    return true;
  } catch {
    return false;
  }
}

export function getStorageInfo(): { used: number; count: number } {
  if (typeof window === "undefined") {
    return { used: 0, count: 0 };
  }

  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    const strategies = stored ? (JSON.parse(stored) as StoredStrategy[]) : [];
    return {
      used: stored ? new Blob([stored]).size : 0,
      count: strategies.length,
    };
  } catch {
    return { used: 0, count: 0 };
  }
}
