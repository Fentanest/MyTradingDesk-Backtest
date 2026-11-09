import cases from "./param-ref-cases.json";
import yaml from "js-yaml";
import { parseYamlToBuilderState } from "./yamlImporter";
import { buildYamlStrategy, serializeYamlStrategy } from "./yamlSerializer";
import type { ParamValue } from "./file-types";

export type RefCase = {
  id: string; f10?: boolean; location: string; raw?: ParamValue; kind: string; status: string;
  params?: Record<string, ParamValue>; condition?: Record<string, ParamValue>; indicator?: Record<string, ParamValue>;
  stage?: "entry" | "trading"; expectedValue?: ParamValue; omitKeys?: string[];
  select?: { label: string; value: string; text: string }; summary?: string; inputLabel?: string;
  inputPlaceholder?: boolean; expand?: boolean; validation?: boolean;
};
export const f10Cases = (cases as RefCase[]).filter(row => row.f10);
export function referenceDocument(row: RefCase) {
  const condition: Record<string, ParamValue> = { indicator: "close", operator: "equals", compare_to: 20, ...row.condition };
  const indicator = { id: "bollinger", alias: "bands", params: { period: 20, std: 2 }, output: "middle", ...row.indicator };
  if (row.location === "indicator_output") indicator.output = row.raw as string;
  else if (row.location === "id") { indicator.id = row.raw as string; indicator.output = "value"; }
  else if (row.location.startsWith("params.")) indicator.params = { ...indicator.params, [row.location.slice(7)]: row.raw } as typeof indicator.params;
  else condition[row.location] = row.raw!;
  return { version: "1.2", metadata: { name: "F10" }, strategy: {
    id: "f10", builder_mode: "stage_builder", params: Object.fromEntries(Object.entries(row.params ?? {}).map(([k,v]) => [k, {default:v}])),
    indicators: [indicator, { id: "sma", alias: "ma", params: { period: 20 } }],
    [row.stage ?? "entry"]: { logic: "AND", conditions: [condition] },
  }};
}
