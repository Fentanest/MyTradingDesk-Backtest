"use client";

import { useSyncExternalStore } from "react";

export const subscribeNone = () => () => {};

const getClientMountedSnapshot = () => true;
const getServerMountedSnapshot = () => false;

/** SSR-safe "has mounted on the client" flag without hydration mismatch. */
export function useMounted(): boolean {
  return useSyncExternalStore(
    subscribeNone,
    getClientMountedSnapshot,
    getServerMountedSnapshot,
  );
}
