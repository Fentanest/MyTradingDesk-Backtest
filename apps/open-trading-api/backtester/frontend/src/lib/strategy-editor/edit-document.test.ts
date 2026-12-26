import assert from "node:assert/strict";
import test from "node:test";
import yaml from "js-yaml";
import { editDocument, openDocument } from "./edit-document";
const source = `version: '1.2'
metadata: {name: original, custom_note: keep}
strategy:
  id: example
  params:
    source: {type: select, default: close, options: [{value: close, label: 종가}], label: 원천}
  entry: {logic: AND, conditions: [{indicator: close, operator: gt, compare_to: open}]}
ui: {canvas: {zoom: 0.8}, custom_note: keep}
`;
interface ParsedStrategyDoc {
  metadata: { name: string; custom_note?: string };
  strategy: { params: Record<string, unknown> };
  ui: { custom_note?: string; canvas: { zoom: number } };
}

test("form edits preserve fields outside the form and typed references; invalid imports keep failing", () => {
  const baseline = openDocument(source);
  assert.equal(editDocument(source, baseline, baseline), source);
  const next = structuredClone(baseline); next.metadata.name = "edited";
  const tree = yaml.load(editDocument(source, baseline, next)) as ParsedStrategyDoc;
  assert.equal(tree.metadata.name, "edited"); assert.equal(tree.metadata.custom_note, "keep");
  assert.deepEqual(tree.strategy.params, (yaml.load(source) as ParsedStrategyDoc).strategy.params);
  assert.equal(tree.ui.custom_note, "keep"); assert.equal(tree.ui.canvas.zoom, .8);
  assert.throws(() => openDocument(source + "risk: {adaptive_exit: {enabled: false}}\n"));
});
