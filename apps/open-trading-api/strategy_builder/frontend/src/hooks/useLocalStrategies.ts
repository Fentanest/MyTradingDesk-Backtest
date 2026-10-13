/**
 * Hook for managing localStorage strategies
 */

import { useState, useEffect, useCallback } from "react";
import type { StoredStrategy, BuilderState } from "@/types/builder";
import {
  loadAllStrategies,
  saveStrategy,
  deleteStrategy,
  duplicateStrategy,
  isStorageAvailable,
  getStorageInfo,
} from "@/lib/builder/storage";

export function useLocalStrategies() {
  const [strategies, setStrategies] = useState<StoredStrategy[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [storageAvailable, setStorageAvailable] = useState(false);

  const refresh = useCallback(async () => {
    const loaded = await loadAllStrategies();
    setStrategies(loaded);
    return loaded;
  }, []);

  useEffect(() => {
    let cancelled = false;
    const frame = requestAnimationFrame(() => {
      setStorageAvailable(isStorageAvailable());
      refresh()
        .catch(() => {
          if (!cancelled) {
            setStrategies([]);
          }
        })
        .finally(() => {
          if (!cancelled) {
            setIsLoading(false);
          }
        });
    });
    return () => {
      cancelled = true;
      cancelAnimationFrame(frame);
    };
  }, [refresh]);

  const save = useCallback(
    async (state: BuilderState, existingId?: string): Promise<StoredStrategy> => {
      const saved = await saveStrategy(state, existingId);
      await refresh();
      return saved;
    },
    [refresh]
  );

  const remove = useCallback(
    async (id: string): Promise<boolean> => {
      const success = await deleteStrategy(id);
      if (success) {
        await refresh();
      }
      return success;
    },
    [refresh]
  );

  const duplicate = useCallback(
    async (id: string): Promise<StoredStrategy | null> => {
      const duplicated = await duplicateStrategy(id);
      if (duplicated) {
        await refresh();
      }
      return duplicated;
    },
    [refresh]
  );

  const storageInfo = useCallback(() => {
    return getStorageInfo();
  }, []);

  return {
    strategies,
    isLoading,
    storageAvailable,
    save,
    remove,
    duplicate,
    refresh,
    storageInfo,
  };
}

export type UseLocalStrategiesReturn = ReturnType<typeof useLocalStrategies>;
