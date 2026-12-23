import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  DEFAULT_POSITION_SIZING,
  DEFAULT_RISK_MANAGEMENT,
  type BuilderCondition,
  type BuilderIndicator,
  type BuilderState,
  type ConditionOperand,
} from "@/generated/frontend-shared/strategy/builder-types";
import { createInitialAlgorithmState } from "@/generated/frontend-shared/strategy/algorithmGraph";
import { INITIAL_STATE } from "@/hooks/useStrategyBuilder";
import { buildYamlString } from "./document";
import { CALENDAR_OPERATORS, applyOperatorChange } from "./conditionGroupHelpers";
import { buildStrategyIntentStrip } from "./intent-strip";
import {
  formatConditionScopePrefix,
  formatIntentCondition,
  summarizeStrategyIntent,
} from "./intent-summary";
import {
  getExternalSeriesPreviewNotice,
  getYamlExternalSeriesPreviewNotice,
} from "./signal-preview-sync";
import { buildStarterState } from "./strategy-starters";
import { ConditionBuilder } from "../../components/strategy-editor/editors/ConditionBuilder";
import { StrategyIntentSummaryCard } from "../../components/strategy-editor/StrategyIntentSummaryCard";

const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");

function makeState(patch: Partial<BuilderState> = {}): BuilderState {
  const metadata = { id: "test_strategy", name: "시험 전략", description: "", category: "custom", tags: [], author: "user" };
  const base: BuilderState = {
    metadata,
    indicators: [],
    entry: { logic: "AND", conditions: [] },
    trading: { logic: "AND", conditions: [] },
    exit: { logic: "AND", conditions: [] },
    risk: structuredClone(DEFAULT_RISK_MANAGEMENT),
    positionSizing: structuredClone(DEFAULT_POSITION_SIZING),
    algorithm: createInitialAlgorithmState({
      metadata,
      indicators: [],
      entry: { logic: "AND", conditions: [] },
      trading: { logic: "AND", conditions: [] },
      exit: { logic: "AND", conditions: [] },
      risk: structuredClone(DEFAULT_RISK_MANAGEMENT),
    }),
  };
  return { ...base, ...patch };
}

const calendarOperand: ConditionOperand = { type: "calendar", calendarField: "weekday" };

function renderConditionBuilder(condition: BuilderCondition, indicators: BuilderIndicator[] = []) {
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
  }));
}

test("UX-P0-2: 달력 조건은 종류 select를 유지하고 전용 연산자·한글 요일 드롭다운을 렌더한다", () => {
  assert.deepEqual([...CALENDAR_OPERATORS], ["equals", "not_equal", "between", "greater_equal", "less_equal"]);
  assert.ok(!CALENDAR_OPERATORS.includes("cross_above"));
  assert.ok(!CALENDAR_OPERATORS.includes("cross_below"));
  assert.ok(!CALENDAR_OPERATORS.includes("rising"));
  assert.ok(!CALENDAR_OPERATORS.includes("falling"));

  const between = applyOperatorChange({
    id: "cal_between",
    left: calendarOperand,
    operator: "greater_than",
    right: { type: "value", value: 0 },
  }, "between");
  assert.deepEqual(between.low, { type: "value", value: 1 });
  assert.deepEqual(between.high, { type: "value", value: 5 });

  const rightBetween = applyOperatorChange({
    id: "cal_right_between",
    left: { type: "value", value: 0 },
    operator: "greater_than",
    right: calendarOperand,
  }, "between");
  assert.deepEqual(rightBetween.low, { type: "value", value: 1 });
  assert.deepEqual(rightBetween.high, { type: "value", value: 5 });

  const html = renderConditionBuilder({
    id: "cal_1",
    left: calendarOperand,
    operator: "equals",
    right: { type: "value", value: 0 },
  });
  assert.match(html, /<select[^>]*aria-label="왼쪽 값 종류"/);
  assert.match(html, /aria-label="오른쪽 요일"/);
  for (const label of ["월요일 (1)", "화요일 (2)", "수요일 (3)", "목요일 (4)", "금요일 (5)", "토요일 (6)", "일요일 (7)"]) {
    assert.ok(html.includes(label), `missing weekday option: ${label}`);
  }
  assert.ok(!html.includes("event.undefined"), "calendar fallback must not leak event.undefined");
  assert.ok(!html.includes("상향돌파"), "calendar operator list must hide cross_above");
  assert.ok(!html.includes("연속 상승"), "calendar operator list must hide rising");
  assert.ok(html.includes("같음 (= 선택한 요일)"));
  assert.ok(html.includes("요일 구간 (예: 월~금)"));

  // 오류가 있어도 값 종류 select 헤더는 사라지지 않고 값 슬롯에만 안내를 표시한다.
  const errorHtml = renderConditionBuilder({
    id: "broken_1",
    left: { type: "value", value: "$missing_level" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
  });
  assert.match(errorHtml, /<select[^>]*aria-label="왼쪽 값 종류"/);
  assert.match(errorHtml, /placeholder="참조: \$missing_level\(해석 불가\)"/);
});

test("UX-P0-2: 달력 요일이 요약 띠와 상세 요약에서 한국어 자연어로 표시된다", () => {
  const equalsState = makeState({
    entry: {
      logic: "AND",
      conditions: [{ id: "weekday_equals", left: calendarOperand, operator: "equals", right: { type: "value", value: 1 } }],
    },
  });
  const equalsStrip = buildStrategyIntentStrip(equalsState, summarizeStrategyIntent(equalsState, null));
  assert.ok(equalsStrip.text.includes("거래 요일 = 월요일"));
  assert.equal(
    formatIntentCondition({ id: "weekday_equals", left: calendarOperand, operator: "equals", right: { type: "value", value: 1 } }, [], []),
    "거래 요일 = 월요일",
  );

  const betweenCondition: BuilderCondition = {
    id: "weekday_between",
    left: calendarOperand,
    operator: "between",
    low: { type: "value", value: 1 },
    high: { type: "value", value: 5 },
    right: { type: "value", value: 0 },
  };
  const betweenState = makeState({ entry: { logic: "AND", conditions: [betweenCondition] } });
  const betweenStrip = buildStrategyIntentStrip(betweenState, summarizeStrategyIntent(betweenState, null));
  assert.ok(betweenStrip.text.includes("거래 요일이 월요일 ~ 금요일 사이"));
  assert.equal(formatIntentCondition(betweenCondition, [], []), "거래 요일이 월요일 ~ 금요일 사이");

  const paramState = makeState({
    algorithm: {
      ...makeState().algorithm,
      runtimeParams: [{ id: "day_param", name: "trade_day", type: "int", defaultValue: 3 }],
    },
    entry: {
      logic: "AND",
      conditions: [{ id: "weekday_param", left: calendarOperand, operator: "equals", right: { type: "value", value: "$trade_day" } }],
    },
  });
  const paramStrip = buildStrategyIntentStrip(paramState, summarizeStrategyIntent(paramState, null));
  assert.ok(paramStrip.text.includes("거래 요일 = 수요일"));
});

test("UX-P1-2: 조건 카드 컨테이너 쿼리와 유연한 피연산자 그리드를 사용한다", () => {
  const css = read("../../app/globals.css");
  assert.match(css, /\.se-page \.condition-card\s*\{[^}]*container-type:\s*inline-size/);
  assert.match(css, /@container \(min-width: 620px\)\s*\{[\s\S]*?\.se-cond-operands-grid\s*\{[^}]*minmax\(0, 1fr\) minmax\(140px, 180px\) minmax\(0, 1fr\)/);
  const builder = read("../../components/strategy-editor/editors/ConditionBuilder.tsx");
  assert.ok(builder.includes('className="se-cond-operands-grid"'));
  assert.ok(builder.includes('className="se-cond-operator-cell"'));
  assert.ok(builder.includes('className="se-cond-operator-help"'));
  assert.ok(!builder.includes("sm:grid-cols-[1fr_auto_1fr]"));
});

test("UX-P1-4: 전략 실행 봉 주기 바·유령 문구 제거·인라인 지표·지수 병행 레시피가 연결된다", () => {
  const editor = read("../../components/strategy-editor/StrategyEditor.tsx");
  assert.match(editor, /data-testid="strategy-execution-timeframe-bar"/);
  assert.match(editor, /className="ds-card se-exec-bar"/);
  assert.match(editor, /signal_timeframe:\s*nextTf/);
  assert.match(editor, /timeframe:\s*effectiveTimeframe/);
  assert.match(editor, /normalizeStrategyTimeframe\(state\.watchBot\?\.signal_timeframe \?\? state\.signalTimeframe \?\? "1d"\)/);

  const builder = read("../../components/strategy-editor/editors/ConditionBuilder.tsx");
  assert.ok(!builder.includes("지표 단계에서 먼저"));
  assert.ok(!builder.includes("지표 탭에서 먼저"));
  assert.ok(builder.includes('data-testid="inline-indicator-quick-add"'));
  assert.ok(builder.includes('className="se-inline-ind-bar"'));
  assert.ok(builder.includes("지수·타주기 병행"));
  assert.ok(builder.includes("KOSPI 일봉 > 20일 이평선"));
  assert.ok(builder.includes("S&P 500 일봉 > 50일 이평선"));
  assert.ok(builder.includes("비교 대상·봉 기준"));
  assert.ok(builder.includes("지수·타주기 병행"));

  const html = renderConditionBuilder({
    id: "c1",
    left: { type: "price", priceField: "close" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
  });
  for (const text of ["inline-indicator-quick-add", "이평선 5", "이평선 20", "이평선 60", "RSI 14", "MACD", "볼린저밴드", "전체 지표 검색·편집 (178종)…"]) {
    assert.ok(html.includes(text), `missing inline indicator affordance: ${text}`);
  }
});

test("UX-P1-5: 요약 띠에 실행 주기와 [KOSPI 일봉] 범위를 표시하고 self 1d를 만들지 않는다", () => {
  const indicators: BuilderIndicator[] = [
    { id: "sma_2", indicatorId: "sma", alias: "sma_20", params: { period: 20, source: "close" }, output: "value" },
  ];
  const state = makeState({
    indicators,
    signalTimeframe: "5m",
    watchBot: { signal_timeframe: "5m" },
    entry: {
      logic: "AND",
      conditions: [{
        id: "kospi_filter",
        left: { type: "price", priceField: "close" },
        operator: "greater_than",
        right: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
        candleScope: { seriesTarget: "kospi", timeframe: "1d", reference: "last_closed", offsetBars: 1 },
      }],
    },
  });
  const summary = summarizeStrategyIntent(state, null);
  const strip = buildStrategyIntentStrip(state, summary);
  assert.ok(strip.text.startsWith("봉 마감마다 (5분봉)"), strip.text);
  assert.ok(strip.text.includes("[KOSPI 일봉] 종가 > 20일선"), strip.text);
  assert.ok(!strip.text.includes("self 1d"));
  assert.equal(formatConditionScopePrefix(state.entry.conditions[0].candleScope, []), "[KOSPI 일봉] ");
  assert.equal(formatConditionScopePrefix({ seriesTarget: "self", timeframe: "1d", reference: "last_closed" }, []), "[일봉] ");

  const blankStrip = buildStrategyIntentStrip(INITIAL_STATE, summarizeStrategyIntent(INITIAL_STATE, null));
  assert.equal(blankStrip.text, "봉 마감마다 · 손절 없음");
});

test("UX-P1-5: 외부 시리즈·벤치마크·다른 봉 주기는 미리보기 요청 전에 안내로 차단된다", () => {
  const indicators: BuilderIndicator[] = [
    { id: "sma_2", indicatorId: "sma", alias: "sma_20", params: { period: 20, source: "close" }, output: "value" },
  ];
  const kospiState = makeState({
    indicators,
    entry: {
      logic: "AND",
      conditions: [{
        id: "kospi_filter",
        left: { type: "price", priceField: "close" },
        operator: "greater_than",
        right: { type: "indicator", indicatorAlias: "sma_20", indicatorOutput: "value" },
        candleScope: { seriesTarget: "kospi", timeframe: "1d", reference: "last_closed", offsetBars: 1 },
      }],
    },
  });
  const kospiNotice = getExternalSeriesPreviewNotice(kospiState, "1d");
  assert.ok(kospiNotice && kospiNotice.includes("단일 차트 미리보기 대신"));
  const kospiYaml = buildYamlString(kospiState);
  assert.equal(getYamlExternalSeriesPreviewNotice(kospiYaml, "1d"), kospiNotice);

  const spxState = makeState({
    entry: {
      logic: "AND",
      conditions: [{
        id: "spx_filter",
        left: { type: "price", priceField: "close" },
        operator: "greater_than",
        right: { type: "value", value: 100 },
        candleScope: { seriesTarget: "spx", timeframe: "1d", reference: "last_closed", offsetBars: 1 },
      }],
    },
  });
  assert.ok(getExternalSeriesPreviewNotice(spxState, "1d")?.includes("병행 전략"));

  for (const indicatorId of ["beta", "alpha"]) {
    const benchmarkState = makeState({
      indicators: [{
        id: `${indicatorId}_1`,
        indicatorId,
        alias: `${indicatorId}_1`,
        params: {},
        output: "value",
        benchmarkTarget: "auto",
      }],
      entry: {
        logic: "AND",
        conditions: [{ id: "c1", left: { type: "price", priceField: "close" }, operator: "greater_than", right: { type: "value", value: 0 } }],
      },
    });
    assert.ok(getExternalSeriesPreviewNotice(benchmarkState, "1d")?.includes("시장 벤치마크"));
  }

  const timeframeState = makeState({
    entry: {
      logic: "AND",
      conditions: [{
        id: "daily_filter",
        left: { type: "price", priceField: "close" },
        operator: "greater_than",
        right: { type: "value", value: 100 },
        candleScope: { seriesTarget: "self", timeframe: "1d", reference: "last_closed", offsetBars: 1 },
      }],
    },
  });
  assert.equal(getExternalSeriesPreviewNotice(timeframeState, "1d"), null);
  const tfNotice = getExternalSeriesPreviewNotice(timeframeState, "5m");
  assert.ok(tfNotice && tfNotice.includes("다른 봉 주기(일봉)"));
  assert.ok(getYamlExternalSeriesPreviewNotice(buildYamlString(timeframeState), "5m")?.includes("다른 봉 주기(일봉)"));

  const panel = read("../../components/charts/SignalPreviewPanel.tsx");
  assert.match(panel, /getYamlExternalSeriesPreviewNotice\(yaml, timeframe\)/);
  assert.match(panel, /const effectivePreviewable = previewable && !externalNotice;/);
  assert.match(panel, /if \(!previewable \|\| !symbol\.trim\(\)[\s\S]*?Boolean\(externalNotice\)\) return;/);
  assert.match(panel, /\{previewable && externalNotice && <p role="status" className="ds-caption ds-signal-preview-empty" data-testid="signal-preview-empty">\{externalNotice\}<\/p>\}/);
  assert.match(panel, /\{!previewable && <p role="status" className="ds-caption ds-signal-preview-empty" data-testid="signal-preview-empty">\{emptyMessage\}<\/p>\}/);
  assert.match(panel, /aria-disabled=\{Boolean\(externalNotice\) \|\| undefined\}/);
  assert.match(panel, /if \(!effectivePreviewable\) return;/);

  const css = read("../../app/globals.css");
  assert.match(css, /\.ds-signal-preview-empty\s*\{/);
});

test("UX-P2-1: 호환성 배지 버튼·확장 높이·빠른 종목 칩·자동 갱신 정렬·로딩 안내를 보장한다", () => {
  const trend = buildStarterState("trend");
  const cardHtml = renderToStaticMarkup(React.createElement(StrategyIntentSummaryCard, {
    state: trend,
    check: null,
    checking: false,
    onFocusTarget: () => {},
  }));
  assert.match(cardHtml, /<button[^>]*type="button"[^>]*data-testid="strategy-intent-wts-badge"/);
  assert.match(cardHtml, /data-testid="strategy-intent-wts-badge"[^>]*aria-expanded="false"/);

  const css = read("../../app/globals.css");
  assert.match(css, /\.se-intent-wts-badge\s*\{[^}]*cursor:\s*pointer[^}]*font-family:\s*inherit/);
  assert.match(css, /\.se-intent-expanded\s*\{[^}]*max-height:\s*min\(78vh, calc\(100vh - 136px\)\)[^}]*overflow-y:\s*auto[^}]*overscroll-behavior:\s*contain/);
  assert.ok(!/\.se-signal-card \.se-signal-quick-row \.ds-btn--primary\s*\{[^}]*display:\s*none/.test(css));
  assert.match(css, /\.se-page \.se-signal-auto-toggle,\s*\.se-signal-auto-toggle\s*\{[^}]*display:\s*inline-flex[^}]*flex-direction:\s*row/);
  assert.match(css, /\.se-page \.se-signal-auto-toggle input\[type="checkbox"\]\s*\{[^}]*width:\s*16px[^}]*height:\s*16px/);

  const panelSource = read("../../components/charts/SignalPreviewPanel.tsx");
  assert.ok(panelSource.includes('{ code: "005930", name: "삼성전자", market: "kr" }'));
  assert.match(panelSource, /aria-pressed=\{isSelected\}/);
  assert.match(panelSource, /className=\{`ds-btn ds-btn--secondary ds-btn--sm\$\{isSelected \? " is-active" : ""\}`\}/);
  assert.match(panelSource, /data-testid=\{`signal-preview-quick-\$\{item\.code\}`\}/);
  assert.ok(!panelSource.includes("ds-btn--primary"));
  assert.match(panelSource, /data-testid="signal-preview-loading"/);
  assert.ok(panelSource.includes("{symbol} ({timeframe}) 봉 데이터를 불러와 매수·매도 타점을 계산하고 있어요…"));
});
