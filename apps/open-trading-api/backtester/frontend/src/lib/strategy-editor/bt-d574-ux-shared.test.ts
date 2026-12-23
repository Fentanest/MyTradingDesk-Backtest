import assert from "node:assert/strict";
import fs from "node:fs";
import { createRequire } from "node:module";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type {
  BuilderCondition,
  BuilderIndicator,
  BuilderRuntimeParam,
} from "@/generated/frontend-shared/strategy/builder-types";
import { ALL_INDICATORS, CANDLESTICK_PATTERNS, INDICATORS, getIndicatorById } from "@/generated/frontend-shared/strategy/constants";
import * as sharedSafeCrypto from "@/generated/frontend-shared/utils/safe-crypto";
import * as sharedParticles from "@/generated/frontend-shared/utils/korean-particles";
import { applyThemeFromUrlQuery, decodeStrategyHandoffHash } from "@/generated/frontend-shared/utils/service-links";
import * as safeCrypto from "@/lib/safe-crypto";
import { withObjectParticle } from "../../components/markets/markets-format";
import * as intentStrip from "./intent-strip";
import {
  INTRADAY_ONLY_INDICATOR_IDS,
  PRICE_FIELD_LABELS,
  buildIndicatorNameCounts,
  compactIndicatorNameKo,
  getIndicatorDisplayName,
  getIndicatorOptionLabel,
  isIntradayOnlyIndicator,
} from "./display-labels";
import { generateAutoConditions } from "@/hooks/useStrategyBuilder";
import { ConditionBuilder } from "../../components/strategy-editor/editors/ConditionBuilder";
import { IndicatorSelector } from "../../components/strategy-editor/editors/IndicatorSelector";
import { buildWtsStrategyHandoffUrl } from "./wts-handoff";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");
const EXAMPLE_HOST = "192.0.2.10";
const EXAMPLE_LOCATION = { protocol: "http:", hostname: EXAMPLE_HOST, port: "8081" };

// BacktesterShell 은 CSS 를 직접 import 하므로 Node 테스트에서 CSS확장만 무시한다.
const requireWithCss = createRequire(import.meta.url) as unknown as {
  extensions: Record<string, (module: unknown, filename: string) => void>;
};
requireWithCss.extensions[".css"] = () => {};

function makeIndicator(alias: string, indicatorId: string, params: Record<string, number | string> = {}): BuilderIndicator {
  return { id: alias, indicatorId, alias, params, output: "value" };
}

function renderConditionBuilder(
  condition: BuilderCondition,
  indicators: BuilderIndicator[] = [],
  extra: Partial<React.ComponentProps<typeof ConditionBuilder>> = {},
) {
  return renderToStaticMarkup(React.createElement(ConditionBuilder, {
    title: "매수(진입) 조건",
    conditionGroup: { logic: "AND", conditions: [condition] },
    indicators,
    createIndicator: () => null,
    onAddIndicator: () => {},
    onAddCondition: () => {},
    onUpdateCondition: () => {},
    onRemoveCondition: () => {},
    onReorderConditions: () => {},
    onSetLogic: () => {},
    onOpenIndicatorCatalog: () => {},
    ...extra,
  }));
}

function renderIndicatorSelector(
  extra: Partial<React.ComponentProps<typeof IndicatorSelector>> = {},
) {
  return renderToStaticMarkup(React.createElement(IndicatorSelector, {
    selectedIndicators: [],
    onAddIndicator: () => {},
    onUpdateIndicator: () => {},
    onRemoveIndicator: () => {},
    createIndicator: () => null,
    strategyGoal: "",
    entry: { logic: "AND", conditions: [] },
    trading: { logic: "AND", conditions: [] },
    exit: { logic: "AND", conditions: [] },
    graph: { entryTrigger: "bar_close", entrypoints: [], nodes: [], edges: [] } as unknown as React.ComponentProps<typeof IndicatorSelector>["graph"],
    onOpenStage: () => {},
    ...extra,
  }));
}

// ============================================================
// B1. BT 내부 공통모듈화
// ============================================================

test("B1: safe-crypto·조사 헬퍼·공통 표시 라벨이 frontend-shared 정본을 재사용한다", async () => {
  assert.equal(safeCrypto.safeRandomUUID, sharedSafeCrypto.safeRandomUUID);
  assert.equal(safeCrypto.sha256PureBytes, sharedSafeCrypto.sha256PureBytes);
  assert.equal(safeCrypto.sha256Bytes, sharedSafeCrypto.sha256Bytes);
  assert.equal(safeCrypto.sha256Hex, sharedSafeCrypto.sha256Hex);
  assert.equal(
    await safeCrypto.sha256Hex("abc"),
    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
  );

  assert.equal(withObjectParticle("005930"), "005930을");
  assert.equal(withObjectParticle("삼성전자"), "삼성전자를");

  assert.equal(intentStrip.hasBatchim, sharedParticles.hasBatchim);
  assert.equal(intentStrip.attachSubjectParticle, sharedParticles.attachSubjectParticle);
  assert.equal(intentStrip.attachObjectParticle, sharedParticles.attachObjectParticle);

  const stored = read("../../components/markets/StoredDataView.tsx");
  const quick = read("../../components/markets/SymbolQuickCheckCard.tsx");
  for (const source of [stored, quick]) {
    assert.ok(!source.includes("function isMinuteTimeframe"));
    assert.ok(source.includes('from "@/generated/frontend-shared/strategy/strategy-timeframes"'));
    assert.ok(source.includes("isMinuteTimeframe"));
  }

  const paramLabelsSource = read("./paramLabels.ts");
  assert.ok(paramLabelsSource.includes('from "@/generated/frontend-shared/strategy/paramLabels"'));
  assert.ok(!paramLabelsSource.includes("PARAM_LABELS_KO: Record"));
  const selectorSource = read("../../components/strategy-editor/editors/IndicatorSelector.tsx");
  assert.ok(selectorSource.includes('from "@/generated/frontend-shared/strategy/paramLabels"'));

  assert.equal(PRICE_FIELD_LABELS.close, "종가");
  assert.equal(PRICE_FIELD_LABELS.open, "시가");
  assert.equal(PRICE_FIELD_LABELS.high, "고가");
  assert.equal(PRICE_FIELD_LABELS.low, "저가");
  assert.equal(PRICE_FIELD_LABELS.price, "현재가");
  assert.equal(PRICE_FIELD_LABELS.volume, "거래량");
  assert.equal(compactIndicatorNameKo("RSI (상대강도지수)"), "RSI");
  assert.equal(compactIndicatorNameKo("MACD (이동평균 수렴·발산)"), "MACD");
  assert.equal(compactIndicatorNameKo("와일더 이동평균 (RMA)"), "와일더 이동평균 (RMA)");
  assert.equal(compactIndicatorNameKo("외국인 순매수 (국장)"), "외국인 순매수 (국장)");

  const macd = makeIndicator("macd_1", "macd");
  assert.equal(getIndicatorDisplayName(macd), "MACD");
  const counts = buildIndicatorNameCounts([macd, macd]);
  assert.equal(getIndicatorOptionLabel(macd, counts), "MACD · macd_1");

  for (const rel of ["./intent-summary.ts", "./intent-strip.ts", "./graph-node-summary.ts", "./condition-smart-hints.ts"]) {
    const source = read(rel);
    assert.ok(source.includes("PRICE_FIELD_LABELS"), `${rel} must reuse PRICE_FIELD_LABELS`);
    assert.ok(source.includes("compactIndicatorNameKo"), `${rel} must reuse compactIndicatorNameKo`);
  }

  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  const riskManager = read("../../components/strategy-editor/editors/RiskManager.tsx");
  assert.match(editor, /const quickStopLoss = \(\) => builder\.setRisk\(\{ stopLoss: applyDefaultStopLoss\(state\.risk\)\.stopLoss \}\);/);
  assert.match(riskManager, /const quickStopLoss = \(\) => onChange\(\{ stopLoss: applyDefaultStopLoss\(risk\)\.stopLoss \}\);/);
  assert.ok(!editor.includes('stopLoss: { ...state.risk.stopLoss, enabled: true, basis: "entry_pct", percent: 5 }'));
});

// ============================================================
// B2. WTS↔BT 상호작용
// ============================================================

test("B2-P0-1: resolveBacktesterWtsUrl 은 죽은 :8443 을 무력화하고 현재 호스트 :8080 으로 theme 를 넘긴다", async () => {
  const shellModule = await import("../../components/layout/BacktesterShell");
  assert.equal(
    shellModule.resolveBacktesterWtsUrl("dark", EXAMPLE_LOCATION, `https://${EXAMPLE_HOST}:8443`),
    `http://${EXAMPLE_HOST}:8080/trading/markets?theme=dark`,
  );
  assert.equal(
    shellModule.resolveBacktesterWtsUrl("light", EXAMPLE_LOCATION, `https://${EXAMPLE_HOST}:8443`),
    `http://${EXAMPLE_HOST}:8080/trading/markets?theme=light`,
  );

  const shellSource = read("../../components/layout/BacktesterShell.tsx");
  assert.ok(shellSource.includes("resolvePeerServiceUrl"));
  assert.ok(shellSource.includes('target: "wts"'));
  assert.ok(shellSource.includes("query: { theme }"));
  assert.ok(shellSource.includes("useSyncExternalStore"));
  assert.ok(shellSource.includes("resolveBacktesterWtsUrl(theme, clientLocation)"));
  assert.ok(shellSource.includes("href={wtsUrl}"));
});

test("B2-P1-2: BT→WTS 원클릭 핸드오프 URL 이 theme·path·YAML 해시를 왕복 보존한다", () => {
  const yaml = "version: '1.2'\nstrategy:\n  name: 테스트\n";
  const url = buildWtsStrategyHandoffUrl(yaml, "dark", EXAMPLE_LOCATION, `https://${EXAMPLE_HOST}:8443`);
  assert.ok(url.startsWith(`http://${EXAMPLE_HOST}:8080/trading/builder?theme=dark#bt_yaml=`), url);
  assert.ok(!url.includes("8443"));
  const hash = url.slice(url.indexOf("#"));
  const decoded = decodeStrategyHandoffHash(hash);
  assert.deepEqual(decoded, { ok: true, yaml });

  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  const editorButton = editor.match(/<button\s+type="button"\s+data-testid="strategy-send-to-wts"[\s\S]*?<\/button>/)?.[0] ?? "";
  assert.ok(editorButton, "StrategyEditor must render strategy-send-to-wts button");
  assert.ok(editorButton.includes('className="ds-btn ds-btn--secondary ds-btn--sm"'));
  assert.ok(!editorButton.includes("ds-btn--primary"));
  assert.ok(editorButton.includes("buildWtsStrategyHandoffUrl(yaml, theme, window.location)"));
  assert.ok(editorButton.includes('window.open(url, "_blank", "noopener,noreferrer")'));
  assert.ok(editorButton.includes("실매매로 ↗"));
  assert.ok(editor.includes("useDsTheme"));

  const page = read("../../app/backtest/page.tsx");
  const pageButton = page.match(/<button\s+type="button"\s+data-testid="backtest-send-to-wts"[\s\S]*?<\/button>/)?.[0] ?? "";
  assert.ok(pageButton, "Backtest page must render backtest-send-to-wts button");
  assert.ok(pageButton.includes("ds-btn--secondary"));
  assert.ok(!pageButton.includes("ds-btn--primary"));
  assert.ok(pageButton.includes("buildWtsStrategyHandoffUrl(activeYaml, theme, window.location)"));
  assert.ok(pageButton.includes("실매매로 ↗"));
  assert.ok(page.includes("useDsTheme"));
  assert.match(page, /\{activeYaml \? \(/);
});

test("B2-P2-1: applyThemeFromUrlQuery 는 ?theme= 를 적용하고 다른 쿼리와 해시를 보존한다", () => {
  const stored: Record<string, string> = {};
  const replaced: string[] = [];
  const history = {
    replaceState: (_data: unknown, _unused: string, url?: string | URL | null) => {
      replaced.push(String(url ?? ""));
    },
    state: null,
  };
  const location = { pathname: "/backtest", search: "?theme=dark&symbol=005930", hash: "#result" };
  const applied = applyThemeFromUrlQuery({
    search: location.search,
    location,
    history,
    storage: { setItem: (key: string, value: string) => { stored[key] = value; } },
  });
  assert.equal(applied, "dark");
  assert.equal(stored["ds-theme"], "dark");
  assert.equal(replaced[0], "/backtest?symbol=005930#result");

  const writes: string[] = [];
  assert.equal(
    applyThemeFromUrlQuery({
      search: "?symbol=005930",
      location: { pathname: "/backtest", search: "?symbol=005930", hash: "#x" },
      history,
      storage: { setItem: (key: string, value: string) => { writes.push(`${key}=${value}`); } },
    }),
    null,
  );
  assert.deepEqual(writes, []);

  const themeSource = read("../../generated/frontend-shared/hooks/use-ds-theme.tsx");
  assert.match(themeSource, /const fromUrl = applyThemeFromUrlQuery\(\);/);
  assert.ok(themeSource.indexOf("applyThemeFromUrlQuery()") < themeSource.indexOf("localStorage.getItem(DS_THEME_STORAGE_KEY)"));
});

test("B2-P2-4: globals.css 실행 바 줄바꿈과 스타터 카드 한글 줄바꿈이 1024×768 잘림을 막는다", () => {
  const css = read("../../app/globals.css");
  assert.match(css, /\.se-bt-runbar-row\s*\{[^}]*flex-wrap:\s*wrap;/);
  assert.match(css, /\.se-bt-popover-trigger\s*\{[^}]*min-width:\s*0;[^}]*white-space:\s*nowrap;/);
  assert.match(css, /\.se-bt-runbar-value\s*\{[^}]*min-width:\s*48px;/);
  assert.match(css, /\.se-starter-grid\s*\{[^}]*grid-template-columns:\s*repeat\(auto-fit,\s*minmax\(120px,\s*1fr\)\);/);
  assert.match(css, /\.se-page \.se-starter-card\s*\{[^}]*word-break:\s*keep-all;/);
  assert.match(css, /\.se-starter-badge\s*\{[^}]*word-break:\s*keep-all;/);
  assert.match(css, /\.se-starter-title\s*\{[^}]*word-break:\s*keep-all;/);
});

// ============================================================
// B3. 178종 지표 & UI-only 전략
// ============================================================

test("B3-P0-1: 다중출력 지표의 서로 다른 출력 비교는 자기비교 경고를 띄우지 않는다", () => {
  const indicators: BuilderIndicator[] = [
    makeIndicator("macd_1", "macd"),
    makeIndicator("stoch_1", "stochastic"),
    makeIndicator("ichi_1", "ichimoku"),
    makeIndicator("adx_1", "adx"),
    makeIndicator("sma_20", "sma", { period: 20 }),
  ];
  const multiOutputs: Array<[string, string, string]> = [
    ["macd_1", "value", "signal"],
    ["stoch_1", "k", "d"],
    ["ichi_1", "tenkan", "kijun"],
    ["adx_1", "plus_di", "minus_di"],
  ];
  for (const [alias, leftOutput, rightOutput] of multiOutputs) {
    const html = renderConditionBuilder({
      id: `multi_${alias}`,
      left: { type: "indicator", indicatorAlias: alias, indicatorOutput: leftOutput },
      operator: "cross_above",
      right: { type: "indicator", indicatorAlias: alias, indicatorOutput: rightOutput },
    }, indicators);
    assert.ok(!html.includes("양쪽이 같은 지표입니다"), `${alias} ${leftOutput}/${rightOutput} must not warn`);
  }

  const sameOutput = renderConditionBuilder({
    id: "same_output",
    left: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
    operator: "greater_than",
    right: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
  }, indicators);
  assert.ok(sameOutput.includes("양쪽이 같은 지표입니다"));

  const omittedOutput = renderConditionBuilder({
    id: "omitted_output",
    left: { type: "indicator", indicatorAlias: "sma_20" },
    operator: "greater_than",
    right: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
  }, indicators);
  assert.ok(omittedOutput.includes("양쪽이 같은 지표입니다"));
});

test("B3-P0-2: $param 바인딩 UI 는 runtimeParams 가 있을 때만 나타나고 연결/해제를 제공한다", () => {
  const idleCondition: BuilderCondition = {
    id: "p0_idle",
    left: { type: "price", priceField: "close" },
    operator: "greater_than",
    right: { type: "value", value: 30 },
  };
  const idleHtml = renderConditionBuilder(idleCondition);
  assert.ok(!idleHtml.includes('data-testid="operand-param-ref-toggle"'));
  assert.ok(!idleHtml.includes('data-testid="operand-param-ref-select"'));

  const runtimeParams: BuilderRuntimeParam[] = [
    { id: "p1", name: "buy_level", type: "number", defaultValue: 30 },
  ];
  const readyHtml = renderConditionBuilder(idleCondition, [], { runtimeParams });
  assert.ok(readyHtml.includes('data-testid="operand-param-ref-toggle"'));
  assert.ok(readyHtml.includes('aria-label="오른쪽 매개변수 연결"'));
  assert.ok(!readyHtml.includes('data-testid="operand-param-ref-select"'));

  const linkedCondition: BuilderCondition = {
    ...idleCondition,
    right: { type: "value", value: "$buy_level" },
  };
  const linkedHtml = renderConditionBuilder(linkedCondition, [], { runtimeParams });
  assert.ok(linkedHtml.includes('data-testid="operand-param-ref-select"'));
  assert.ok(linkedHtml.includes('aria-label="오른쪽 런타임 매개변수"'));
  assert.ok(linkedHtml.includes('value="$buy_level"'));
  assert.ok(linkedHtml.includes('<option value="$buy_level"'));

  const rsi = makeIndicator("rsi_1", "rsi", { period: 14 });
  const idleSelector = renderIndicatorSelector({
    selectedIndicators: [rsi],
    initialExpandedIndicator: "rsi_1",
  });
  assert.ok(!idleSelector.includes('data-testid="indicator-param-ref-toggle-period"'));
  assert.ok(!idleSelector.includes('data-testid="indicator-param-ref-select-period"'));

  const readySelector = renderIndicatorSelector({
    selectedIndicators: [rsi],
    initialExpandedIndicator: "rsi_1",
    runtimeParams,
  });
  assert.ok(readySelector.includes('data-testid="indicator-param-ref-toggle-period"'));
  assert.ok(readySelector.includes('aria-label="기간 매개변수 연결"'));

  const linkedRsi = makeIndicator("rsi_1", "rsi", { period: "$buy_level" });
  const linkedSelector = renderIndicatorSelector({
    selectedIndicators: [linkedRsi],
    initialExpandedIndicator: "rsi_1",
    runtimeParams,
  });
  assert.ok(linkedSelector.includes('data-testid="indicator-param-ref-select-period"'));
  assert.ok(linkedSelector.includes('aria-label="기간 런타임 매개변수"'));
  assert.ok(linkedSelector.includes('value="$buy_level"'));
});

test("B3-P0-3: StrategyEditor 핵심 리스크 카드가 ATR·트레일링 선택 입력과 단위를 복원한다", () => {
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(editor, /aria-label="진입 비중 값"/);
  assert.match(editor, /\{sizingBasis === "fixed_qty" \? "주" : "%"\}/);
  assert.match(editor, /aria-label="진입 비중 ATR 기간"/);
  assert.match(editor, /aria-label="진입 비중 ATR 배수"/);
  assert.ok(editor.includes("ATR 기간"));
  assert.ok(editor.includes("ATR 배수"));
  assert.ok(editor.includes(">봉<"));
  assert.ok(editor.includes(">배<"));
  assert.match(editor, /sizingBasis === "atr_risk" \?\s*\(/);
  assert.ok(editor.includes("setSizing(basis === \"atr_risk\" ? { basis, fixedCash: null } : { basis })"));
  assert.match(editor, /aria-label="고정 금액\(선택\)"[\s\S]*?<span className="ds-caption">원<\/span>/);

  assert.match(editor, /aria-label="손절 ATR 기간"[\s\S]*?<span className="ds-caption">봉<\/span>/);
  assert.match(editor, /aria-label="손절 ATR 배수"[\s\S]*?<span className="ds-caption">배<\/span>/);
  assert.match(editor, /aria-label="익절 ATR 기간"[\s\S]*?<span className="ds-caption">봉<\/span>/);
  assert.match(editor, /aria-label="익절 ATR 배수"[\s\S]*?<span className="ds-caption">배<\/span>/);
  assert.match(editor, /aria-label="트레일링 ATR 기간"[\s\S]*?<span className="ds-caption">봉<\/span>/);
  assert.match(editor, /aria-label="트레일링 ATR 배수"[\s\S]*?<span className="ds-caption">배<\/span>/);
  assert.match(editor, /aria-label="트레일링 강세장 폭"[\s\S]*?value=\{risk\.trailingStop\.bullPercent \?\? ""\}/);
  assert.match(editor, /aria-label="트레일링 작동 수익률"[\s\S]*?value=\{risk\.trailingStop\.activationProfitPct \?\? ""\}/);
  assert.ok(editor.includes("강세장 폭 (선택, %)"));
  assert.ok(editor.includes("작동 수익률 (선택, %)"));
});

test("B3-P0-4: generateAutoConditions 는 112종 전체에서 유효한 출력과 비가격 지표 close 미비교를 지킨다", () => {
  assert.equal(INDICATORS.length, 112);
  assert.equal(CANDLESTICK_PATTERNS.length, 66);
  assert.equal(ALL_INDICATORS.length, 178);

  // close 와 비교해도 되는(가격 오버레이/가격 기준) 지표만 허용한다.
  const priceComparable = new Set([
    "sma", "ema", "dema", "tema", "hma", "kama", "alma", "lwma", "trima", "t3", "zlema", "wma", "frama", "vidya",
    "sar", "supertrend", "vwap", "session_vwap", "vwma", "higher_tf_ema", "atr_trailing_stop",
    "maximum", "minimum", "midpoint", "midprice", "regression", "highest_high", "lowest_low",
    "high_pullback_level", "low_rebound_level", "high_breakout_level",
    "bollinger", "keltner", "donchian", "accbands", "pivot", "price_source", "recent_extrema_band", "opening_range",
  ]);

  let checkedIndicators = 0;
  for (const def of INDICATORS) {
    checkedIndicators += 1;
    const indicator = makeIndicator(`${def.id}_1`, def.id);
    const { entry, exit } = generateAutoConditions([indicator]);
    const allConditions = [...entry, ...exit];
    const outputs = new Set(def.outputs.map((output) => output.id));

    if (def.id === "atr") {
      assert.equal(allConditions.length, 0, "atr auto generation is intentionally skipped");
      continue;
    }
    assert.ok(allConditions.length > 0, `${def.id} must generate auto conditions`);

    for (const condition of allConditions) {
      for (const side of ["left", "right"] as const) {
        const operand = condition[side];
        if (operand.type === "indicator" && operand.indicatorAlias === indicator.alias) {
          assert.ok(
            operand.indicatorOutput && outputs.has(operand.indicatorOutput),
            `${def.id}: invalid output ${String(operand.indicatorOutput)} in ${condition.id}`,
          );
        }
        if (operand.type === "price" && operand.priceField === "close") {
          assert.ok(priceComparable.has(def.id), `${def.id} must not compare close in ${condition.id}`);
        }
      }
      for (const operand of [condition.low, condition.high]) {
        if (operand?.type === "price" && operand.priceField === "close") {
          assert.ok(priceComparable.has(def.id), `${def.id} must not compare close in ${condition.id}`);
        }
      }
    }

    if (def.id === "consecutive") {
      assert.ok(
        exit.some((condition) =>
          condition.left.type === "indicator" &&
          condition.left.indicatorOutput === "value" &&
          condition.operator === "less_equal" &&
          condition.right.type === "value" &&
          condition.right.value === 0),
        "consecutive exit must be <= 0",
      );
      assert.ok(!exit.some((condition) => condition.operator === "less_than" && condition.right.type === "value" && Number(condition.right.value) < 0));
    }

    if (def.id === "std" || def.id === "variance") {
      assert.ok(entry.some((condition) => condition.operator === "rising" && condition.lookbackBars === 3));
      assert.ok(exit.some((condition) => condition.operator === "falling" && condition.lookbackBars === 3));
      assert.ok(!allConditions.some((condition) => condition.right.type === "value" && (condition.right.value === 1 || condition.right.value === 0.5)));
    }
  }
  assert.equal(checkedIndicators, 112);
});

test("B3-P1/P2: 파라미터 한글 라벨·178종 표기·일봉 장중 지표 1줄 칩·브로커/종료일 기본값", () => {
  const selectorSource = read("../../components/strategy-editor/editors/IndicatorSelector.tsx");
  assert.ok(selectorSource.includes("{paramLabelKo(param.name).label}"));
  assert.ok(selectorSource.includes("title={param.description || paramLabelKo(param.name).hint}"));
  assert.ok(!selectorSource.includes('? "volume" : null'));
  assert.ok(!selectorSource.includes('["sma", "rsi", "volume"]'));
  assert.equal((selectorSource.match(/"volume_ratio"/g) ?? []).length, 3);

  const baseCondition: BuilderCondition = {
    id: "c1",
    left: { type: "price", priceField: "close" },
    operator: "cross_above",
    right: { type: "indicator", indicatorAlias: "twg_1", indicatorOutput: "value" },
  };
  const twg = makeIndicator("twg_1", "time_window_guard");
  const sma = makeIndicator("sma_20", "sma", { period: 20 });
  assert.deepEqual([...INTRADAY_ONLY_INDICATOR_IDS].sort(), ["opening_range", "session_vwap", "time_window_guard"]);
  assert.equal(isIntradayOnlyIndicator("time_window_guard"), true);
  assert.equal(isIntradayOnlyIndicator("sma"), false);

  const baseHtml = renderConditionBuilder({
    ...baseCondition,
    right: { type: "value", value: 0 },
  });
  assert.ok(baseHtml.includes("전체 지표 검색·편집 (178종)…"));
  assert.ok(!baseHtml.includes("(80종)"));
  assert.ok(!baseHtml.includes('data-testid="intraday-only-indicator-hint"'));
  assert.ok(!baseHtml.includes("일봉에서는 작동하지 않아요"));

  const dailyIntradayHtml = renderConditionBuilder(baseCondition, [twg, sma]);
  assert.ok(dailyIntradayHtml.includes('data-testid="intraday-only-indicator-hint"'));
  assert.ok(dailyIntradayHtml.includes("일봉에서는 작동하지 않아요 · 분봉으로 바꾸면 활성화됩니다"));

  const minuteHtml = renderConditionBuilder(baseCondition, [twg, sma], { signalTimeframe: "5m" });
  assert.ok(!minuteHtml.includes('data-testid="intraday-only-indicator-hint"'));

  const normalHtml = renderConditionBuilder({
    ...baseCondition,
    right: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
  }, [sma]);
  assert.ok(!normalHtml.includes('data-testid="intraday-only-indicator-hint"'));

  const editorSource = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.ok((editorSource.match(/signalTimeframe=\{effectiveTimeframe\}/g) ?? []).length >= 4);
  assert.ok(!editorSource.includes("signalTimeframe={state.signalTimeframe}"));

  const page = read("../../app/backtest/page.tsx");
  assert.match(page, /const DEFAULT_BACKTEST_BROKER = "kis_bankis";/);
  assert.match(page, /useState<string>\(DEFAULT_BACKTEST_BROKER\)/);
  assert.match(page, /setBroker\(saved\);/);
  assert.ok(page.includes("mtd:last-broker"));
  assert.ok(page.includes('from "@/generated/frontend-shared/utils/desk-format"'));
  assert.match(page, /setEndDate\(\(previous\) => previous \|\| formatKstIsoDate\(\)\)/);
});
