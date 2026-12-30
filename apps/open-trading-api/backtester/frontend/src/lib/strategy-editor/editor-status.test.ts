import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { strategyEditorDirty, strategyEditorStatusText } from "./editor-status";
import { wtsCompatibilityView, wtsIssueText } from "./wts-compat";
import { RuntimeParamInputs, runtimeParamLabel } from "../../components/strategy-editor/RuntimeParamInputs";
import { IngredientsTray } from "../../generated/frontend-shared/strategy-editor/IngredientsTray";

test("BT-UI-02: initial default strategy and unmodified readonly preset are not dirty", () => {
  assert.equal(strategyEditorDirty("strategy: default", "strategy: default", null), false);
  assert.equal(strategyEditorDirty("strategy: default", "strategy: default", "edited yaml"), true);
  assert.equal(strategyEditorDirty("strategy: edited", "strategy: default", null), true);

  assert.equal(strategyEditorStatusText(null, false), "새 전략");
  assert.equal(strategyEditorStatusText(null, true), "저장하지 않은 전략 · 수정 중");
  assert.equal(strategyEditorStatusText({ readonly: false }, false), "저장됨");
  assert.equal(strategyEditorStatusText({ readonly: true }, false), "프리셋 · 새 저장 이름으로 저장하세요");
  assert.equal(strategyEditorStatusText({ readonly: true }, true), "프리셋 · 수정 중 · 새 저장 이름으로 저장하세요");

  const source = fs.readFileSync(new URL("../../generated/frontend-shared/strategy-editor/StrategyFlowEditor.tsx", import.meta.url), "utf8");
  assert.match(source, /savedSource/);
  assert.match(source, /const dirty = buildError !== null \|\| yaml !== savedSource;/);
  assert.match(source, /전략 삭제 확인/);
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

test("MAJOR-4: IngredientsTray preserves enum/boolean parameter types and refuses empty numeric coercion to 0", () => {
  const html = renderToStaticMarkup(React.createElement(IngredientsTray, {
    indicators: [],
    runtimeParams: [
      {
        id: "param_src",
        name: "src",
        label: "가격 기준",
        type: "select",
        defaultValue: "close",
        options: [
          { value: "close", label: "종가" },
          { value: "open", label: "시가" },
        ],
      },
      {
        id: "param_flag",
        name: "flag",
        label: "필터 사용",
        type: "boolean",
        defaultValue: true,
      },
    ],
    stateVariables: [],
    onAddIndicator: () => {},
    onUpdateIndicator: () => {},
    onRemoveIndicator: () => {},
    onUpsertParam: () => {},
    onRemoveParam: () => {},
    onAddStateVar: () => {},
    onRemoveStateVar: () => {},
  }));
  assert.match(html, /가격 기준/);
  assert.match(html, /close/);
  assert.match(html, /필터 사용/);
  assert.match(html, /true/);

  const traySource = fs.readFileSync(new URL("../../generated/frontend-shared/strategy-editor/IngredientsTray.tsx", import.meta.url), "utf8");
  assert.match(traySource, /paramDraft\.type === "select"/);
  assert.match(traySource, /paramDraft\.type === "boolean"/);
  assert.match(traySource, /숫자 기본값을 올바르게 입력해 주세요/);
});
