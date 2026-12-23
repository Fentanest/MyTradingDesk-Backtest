import {
  encodeStrategyHandoffHash,
  resolvePeerServiceUrl,
  type PeerLocationLike,
} from "@/generated/frontend-shared/utils/service-links";

export function buildWtsStrategyHandoffUrl(
  yaml: string,
  theme: "dark" | "light",
  currentLocation?: PeerLocationLike | null,
  envOverride: string | undefined = process.env.NEXT_PUBLIC_WTS_URL,
): string {
  const hash = encodeStrategyHandoffHash(yaml);
  return resolvePeerServiceUrl({
    target: "wts",
    path: "/trading/builder",
    envOverride,
    currentLocation,
    query: { theme },
    hash,
  });
}
