/**
 * Small external-store listener hub shared by WTS and BT modules.
 *
 * Pure TypeScript with no React dependency so it can be imported by both
 * browser stores and Node unit tests.
 */
export interface ListenerHub {
  subscribe(listener: () => void): () => void;
  notify(): void;
  size(): number;
  clear(): void;
}

export function createListenerHub(): ListenerHub {
  const listeners = new Set<() => void>();
  return {
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    notify() {
      listeners.forEach((listener) => listener());
    },
    size() {
      return listeners.size;
    },
    clear() {
      listeners.clear();
    },
  };
}
