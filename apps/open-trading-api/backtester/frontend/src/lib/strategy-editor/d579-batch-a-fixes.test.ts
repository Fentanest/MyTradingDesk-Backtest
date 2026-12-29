import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

test("BB-FE-008: StrategyEditor 는 공유 StrategyFlowEditor 를 backtest 모드로 연결한다", () => {
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(editor, /StrategyFlowEditor/);
  assert.match(editor, /productMode="backtest"/);
  assert.match(editor, /defaultShowLiveOptions=\{false\}/);
  assert.doesNotMatch(editor, /GraphCanvas/);
  assert.doesNotMatch(editor, /GraphEditor/);
});

test("BB-FE-011 & BB-FE-012: ConditionBuilder 캔들스틱 left 동기화 및 미브리지 파스텔·dark:* 제거", () => {
  const cb = read("../../components/strategy-editor/editors/ConditionBuilder.tsx");
  assert.match(cb, /candlestickAlias:\s*nextAlias/);
  assert.match(cb, /indicatorAlias:\s*nextAlias/);
  assert.match(cb, /function normalizeCandleScope\(/);
  assert.match(cb, /function normalizeStageAction\(/);
  assert.ok(!/\bbg-(?:blue|emerald|amber|violet|cyan|rose|green|red)-50\b/.test(cb), "no unbridged pastel bg-*-50");
  assert.ok(!/\bdark:(?:bg|text|border)-/.test(cb), "no OS-dependent dark:* utility classes in ConditionBuilder");
});

test("BB-FE-032: 2D 자유 캔버스 GraphCanvas/GraphEditor 는 제거되고 RiskManager 단위 클래스는 유지된다", () => {
  assert.equal(fs.existsSync(new URL("../../components/strategy-editor/GraphCanvas.tsx", import.meta.url)), false);
  assert.equal(fs.existsSync(new URL("../../components/strategy-editor/GraphEditor.tsx", import.meta.url)), false);
  const risk = read("../../components/strategy-editor/editors/RiskManager.tsx");
  assert.match(risk, /shrink-0 whitespace-nowrap text-sm text-slate-500/);
});
