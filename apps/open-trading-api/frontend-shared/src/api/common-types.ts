/** Cross-repo API unions and validation patterns. */
export type { MarketId } from "../design/tokens";
export type { UsSessionWindow } from "../utils/market-sessions";

export const UNIVERSE_ID_PATTERN = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
