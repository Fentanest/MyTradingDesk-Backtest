import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { strategyEditorDirty, strategyEditorStatusText } from "./editor-status";
import { wtsCompatibilityView, wtsIssueText } from "./wts-compat";
import { RuntimeParamInputs, runtimeParamLabel } from "../../components/strategy-editor/RuntimeParamInputs";

test("BT-UI-02: initial default strategy and unmodified readonly preset are not dirty", () => {
  assert.equal(strategyEditorDirty("strategy: default", "strategy: default", null), false);
  assert.equal(strategyEditorDirty("strategy: default", "strategy: default", "edited yaml"), true);
  assert.equal(strategyEditorDirty("strategy: edited", "strategy: default", null), true);

  assert.equal(strategyEditorStatusText(null, false), "새 전략");
  assert.equal(strategyEditorStatusText(null, true), "저장하지 않은 전략 · 수정 중");
  assert.equal(strategyEditorStatusText({ readonly: false }, false), "저장됨");
  assert.equal(strategyEditorStatusText({ readonly: true }, false), "프리셋 · 새 저장 이름으로 저장하세요");
  assert.equal(strategyEditorStatusText({ readonly: true }, true), "프리셋 · 수정 중 · 새 저장 이름으로 저장하세요");

  const source = fs.readFileSync(new URL("../../components/strategy-editor/StrategyEditor.tsx", import.meta.url), "utf8");
  assert.match(source, /useState\(initialSource\)/, "initial clean baseline uses buildYamlString(INITIAL_STATE)");
  assert.match(source, /setSavedSource\(loaded \? source : savedSource\)/, "opening any loaded preset/strategy resets baseline to its source");
  assert.match(source, /setSavedSource\(initialSource\)/, "new strategy resets baseline to the default strategy source");
  for (const label of ["계속 편집", "저장하지 않고 이동", "저장 후 이동"]) {
    const button = source.match(new RegExp(`<button(?:(?!</button>)[\\s\\S])*?className="ds-btn[^"]*"(?:(?!</button>)[\\s\\S])*?>${label}</button>`));
    assert.ok(button, `dialog button ${label} has ds-btn styling`);
  }
});

test("BT-UI-11: WTS compatibility warning uses Korean explanation and keeps code as technical detail", () => {
  const check = {
    source_hash: "s", context_hash: "c", document: { valid: true }, execution: null,
    wts_compatibility: {
      status: "warning" as const, signal_timeframe: "1d", blockers: [],
      warnings: [{ code: "WTS_SIGNAL_TIMEFRAME_UNSPECIFIED", path: "watch_bot.signal_timeframe", message: "m" }],
    },
  };
  const view = wtsCompatibilityView(check, false);
  assert.equal(view.tone, "warning");
  assert.equal(view.warnings[0].code, "WTS_SIGNAL_TIMEFRAME_UNSPECIFIED");
  assert.equal(wtsIssueText(view.warnings[0]), "신호 주기 미지정 — 기본값(일봉)으로 판정합니다. 워치봇에서 신호 주기를 지정하세요.");
});

test("BT-UI-11: runtime parameter keys display friendly Korean labels without changing keys", () => {
  assert.equal(runtimeParamLabel({ name: "fast_period" }), "단기 이동평균 기간");
  assert.equal(runtimeParamLabel({ name: "slow_period" }), "장기 이동평균 기간");
  assert.equal(runtimeParamLabel({ name: "custom_param", title: "사용자 기간" }), "사용자 기간");
  assert.equal(runtimeParamLabel({ name: "unmapped" }), "unmapped");

  const html = renderToStaticMarkup(React.createElement(RuntimeParamInputs, {
    params: [
      { id: "fast_period", name: "fast_period", type: "int", defaultValue: 5 },
      { id: "slow_period", name: "slow_period", type: "int", defaultValue: 20 },
    ],
    values: {},
    onChange: () => {},
  }));
  assert.match(html, /단기 이동평균 기간/);
  assert.match(html, /장기 이동평균 기간/);
  assert.ok(!html.includes("(fast_period)"));
  assert.ok(!html.includes("(slow_period)"));
});
