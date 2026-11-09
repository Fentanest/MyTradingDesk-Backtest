import yaml from "js-yaml";
import { buildYamlStrategy, parseYamlToBuilderState, type BuilderState } from "./document";

const record = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
// Apply only changes made by the form. Fields the form cannot represent remain
// in the original document; the server still rejects unknown execution fields.
function patch(original: unknown, before: unknown, after: unknown): unknown {
  if (same(before, after)) return original;
  if (Array.isArray(before) && Array.isArray(after)) {
    const originals = Array.isArray(original) ? original : [];
    const key = (v: unknown) => record(v) ? v.id ?? v.alias ?? v.name : undefined;
    return after.map((value, i) => {
      const identity = key(value);
      const oldIndex = identity === undefined ? i : before.findIndex(v => key(v) === identity);
      return oldIndex < 0 ? value : patch(originals[oldIndex], before[oldIndex], value);
    });
  }
  if (record(before) && record(after)) {
    const result = { ...(record(original) ? original : {}) };
    for (const name of new Set([...Object.keys(before), ...Object.keys(after)])) {
      if (same(before[name], after[name])) continue;
      if (after[name] === undefined) delete result[name];
      else result[name] = patch(result[name], before[name], after[name]);
    }
    return result;
  }
  return after;
}
export function editDocument(source: string, baseline: BuilderState, state: BuilderState): string {
  if (same(baseline, state)) return source;
  return yaml.dump(patch(yaml.load(source), buildYamlStrategy(baseline), buildYamlStrategy(state)), { noRefs: true, lineWidth: -1 });
}
export function openDocument(source: string) {
  const parsed = parseYamlToBuilderState(source);
  if (parsed.validationErrors.length) throw new Error(parsed.validationErrors[0]);
  if (parsed.warnings.length) throw new Error("이 문서는 일부 항목을 자동 변경해야 합니다. YAML에서 해당 항목을 먼저 확인해 주세요.");
  return parsed.state;
}
