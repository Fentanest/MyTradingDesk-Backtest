import type { BuilderCondition, YamlCondition } from "./builder-types";

/** Shared selection of condition metadata serialized into nodes and YAML. */
export function pickConditionMetadata(condition: BuilderCondition): {
  negate?: boolean;
  temporal?: BuilderCondition["temporal"];
  lookbackBars?: BuilderCondition["lookbackBars"];
  slopeBars?: BuilderCondition["slopeBars"];
} {
  return {
    negate: condition.negate,
    temporal: condition.temporal,
    lookbackBars: condition.lookbackBars,
    slopeBars: condition.slopeBars,
  };
}

/** Node-data form of negate/temporal/lookback/slope metadata. */
export function conditionExtraData(condition: BuilderCondition): Record<string, unknown> {
  const extra = pickConditionMetadata(condition);
  return {
    ...(extra.negate !== undefined ? { negate: extra.negate } : {}),
    ...(extra.temporal
      ? { temporal_kind: extra.temporal.kind, temporal_bars: extra.temporal.bars }
      : {}),
    ...(extra.lookbackBars !== undefined ? { lookback_bars: extra.lookbackBars } : {}),
    ...(extra.slopeBars !== undefined ? { slope_bars: extra.slopeBars } : {}),
  };
}

/** YAML form of negate/temporal/slope metadata. */
export function serializeConditionExtras(
  condition: BuilderCondition,
): Partial<YamlCondition> {
  const extra = pickConditionMetadata(condition);
  return {
    ...(extra.negate !== undefined ? { negate: extra.negate } : {}),
    ...(extra.temporal ? { temporal: extra.temporal } : {}),
    ...(extra.slopeBars !== undefined ? { slope_bars: extra.slopeBars } : {}),
  };
}
