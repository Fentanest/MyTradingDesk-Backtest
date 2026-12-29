"use client";

import { useState } from "react";
import { Plus } from "../ui/icons";
import type {
  BuilderCandleReference,
  BuilderCandleTimeframe,
  BuilderCondition,
  BuilderIndicator,
  BuilderRuntimeParam,
  BuilderStageActionType,
  BuilderStageSizingBasis,
  ConditionOperand,
  ConditionOperator,
} from "../strategy/builder-types";
import {
  CANDLE_REFERENCE_OPTIONS,
  SERIES_TARGET_OPTIONS,
  SERIES_TIMEFRAME_OPTIONS,
  getIndicatorById,
} from "../strategy/constants";
import {
  EVENT_FIELD_OPTIONS,
  FUNDAMENTAL_FIELD_OPTIONS,
  OPERATOR_CHIP_LABELS,
  SESSION_FIELD_OPTIONS,
  formatIndicatorChipLabel,
  promoteLiteralToRuntimeParam,
} from "./token-composer";
import { parseBarsInput } from "./boolean-brackets";
import { createIndicatorInstance } from "./flow-model";

const PRICE_CHIPS: ReadonlyArray<{ field: NonNullable<ConditionOperand["priceField"]>; label: string }> = [
  { field: "close", label: "종가" },
  { field: "open", label: "시가" },
  { field: "high", label: "고가" },
  { field: "low", label: "저가" },
  { field: "volume", label: "거래량" },
];

const OPERATOR_PILLS: readonly ConditionOperator[] = [
  "greater_than",
  "greater_equal",
  "less_than",
  "less_equal",
  "cross_above",
  "cross_below",
  "equals",
  "not_equal",
  "between",
  "rising",
  "falling",
];

interface TokenConditionComposerProps {
  condition: BuilderCondition;
  stage: "entry" | "trading" | "exit";
  canEditStageAction: boolean;
  indicators: BuilderIndicator[];
  runtimeParams: BuilderRuntimeParam[];
  showLiveOptions: boolean;
  onUpdate: (updates: Partial<BuilderCondition>) => void;
  onAddIndicator: (indicator: BuilderIndicator) => void;
  onAddRuntimeParam: (param: BuilderRuntimeParam) => void;
  onClose: () => void;
}

function OperandPicker({
  label,
  operand,
  indicators,
  runtimeParams,
  showLiveOptions,
  allowValue,
  onChange,
  onQuickCreateIndicator,
  onPromoteNumberToParam,
}: {
  label: string;
  operand: ConditionOperand;
  indicators: BuilderIndicator[];
  runtimeParams: BuilderRuntimeParam[];
  showLiveOptions: boolean;
  allowValue: boolean;
  onChange: (next: ConditionOperand) => void;
  onQuickCreateIndicator: (indicatorId: string) => void;
  onPromoteNumberToParam: (num: number) => string;
}) {
  const numericVal =
    operand.type === "value" && typeof operand.value === "number"
      ? operand.value
      : operand.type === "value" && typeof operand.value === "string" && operand.value !== "" && !operand.value.startsWith("$") && Number.isFinite(Number(operand.value))
        ? Number(operand.value)
        : null;

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
      <span style={{ fontSize: 11, fontWeight: 700, color: "var(--ds-ink-muted)" }}>{label}</span>
      <div className="sfe-token-palette">
        {PRICE_CHIPS.map((p) => (
          <button
            key={p.field}
            type="button"
            className={`sfe-token-chip ${operand.type === "price" && operand.priceField === p.field ? "sfe-token-chip--active" : ""}`}
            onClick={() => onChange({ type: "price", priceField: p.field })}
          >
            {p.label}
          </button>
        ))}

        {indicators.flatMap((ind) => {
          const def = getIndicatorById(ind.indicatorId);
          const outputs = def && def.outputs.length > 1 ? def.outputs : [{ id: ind.output || "value", name: "" }];
          return outputs.map((out) => {
            const active =
              operand.type === "indicator" &&
              operand.indicatorAlias === ind.alias &&
              (operand.indicatorOutput || "value") === out.id;
            const text = out.name ? `${formatIndicatorChipLabel(ind)}·${out.name}` : formatIndicatorChipLabel(ind);
            return (
              <button
                key={`${ind.alias}:${out.id}`}
                type="button"
                className={`sfe-token-chip ${active ? "sfe-token-chip--active" : ""}`}
                onClick={() =>
                  onChange({
                    type: "indicator",
                    indicatorAlias: ind.alias,
                    indicatorOutput: out.id,
                  })
                }
              >
                {text}
              </button>
            );
          });
        })}

        <button
          type="button"
          className="sfe-token-chip"
          onClick={() => onQuickCreateIndicator("rsi")}
          title="RSI(14) 지표를 추가하고 바로 선택합니다"
        >
          <Plus className="ds-icon ds-icon--sm" size={11} /> RSI(14)
        </button>
        <button
          type="button"
          className="sfe-token-chip"
          onClick={() => onQuickCreateIndicator("sma")}
          title="SMA(20) 지표를 추가하고 바로 선택합니다"
        >
          <Plus className="ds-icon ds-icon--sm" size={11} /> SMA(20)
        </button>

        {SESSION_FIELD_OPTIONS.slice(0, 3).map((sf) => (
          <button
            key={sf.value}
            type="button"
            className={`sfe-token-chip ${operand.type === "session" && operand.sessionField === sf.value ? "sfe-token-chip--active" : ""}`}
            onClick={() => onChange({ type: "session", sessionField: sf.value })}
          >
            {sf.label}
          </button>
        ))}

        <button
          type="button"
          className={`sfe-token-chip ${operand.type === "calendar" ? "sfe-token-chip--active" : ""}`}
          onClick={() => onChange({ type: "calendar", calendarField: "weekday" })}
        >
          요일
        </button>

        {runtimeParams.map((p) => {
          const ref = `$${p.name}`;
          return (
            <button
              key={ref}
              type="button"
              className={`sfe-token-chip ${operand.type === "value" && operand.value === ref ? "sfe-token-chip--active" : ""}`}
              onClick={() => onChange({ type: "value", value: ref })}
            >
              ${p.label || p.name}
            </button>
          );
        })}

        {allowValue && (
          <span style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
            <input
              type="text"
              className="ds-input"
              style={{ width: 78, padding: "2px 6px", fontSize: 12 }}
              placeholder="숫자 / $값"
              value={operand.type === "value" ? String(operand.value ?? "") : ""}
              onChange={(e) => {
                const raw = e.target.value;
                const parsed =
                  raw.trim().startsWith("$")
                    ? raw.trim()
                    : raw.trim() !== "" && Number.isFinite(Number(raw))
                      ? Number(raw)
                      : raw;
                onChange({ type: "value", value: parsed });
              }}
            />
            {numericVal !== null && (
              <button
                type="button"
                className="sfe-mini-btn"
                title="이 숫자를 최적화·조정 가능한 $매개변수로 전환합니다"
                onClick={() => onChange({ type: "value", value: onPromoteNumberToParam(numericVal) })}
              >
                $ 매개변수로 전환
              </button>
            )}
          </span>
        )}
      </div>

      {showLiveOptions && (
        <div className="sfe-composer-row" style={{ fontSize: 11 }}>
          <span className="sfe-live-badge">실전 전용</span>
          <select
            className="ds-select"
            style={{ fontSize: 11, padding: "2px 6px" }}
            value={operand.type === "fundamental" ? operand.fundamentalField ?? "per" : ""}
            onChange={(e) => {
              if (e.target.value) {
                onChange({ type: "fundamental", fundamentalField: e.target.value as ConditionOperand["fundamentalField"] });
              }
            }}
          >
            <option value="">재무(fund.*) 선택…</option>
            {FUNDAMENTAL_FIELD_OPTIONS.map((f) => (
              <option key={f.value} value={f.value}>
                {f.label}
              </option>
            ))}
          </select>
          <select
            className="ds-select"
            style={{ fontSize: 11, padding: "2px 6px" }}
            value={operand.type === "event" ? operand.eventField ?? "side" : ""}
            onChange={(e) => {
              if (e.target.value) {
                onChange({ type: "event", eventField: e.target.value as ConditionOperand["eventField"] });
              }
            }}
          >
            <option value="">체결 이벤트(event.*) 선택…</option>
            {EVENT_FIELD_OPTIONS.map((ev) => (
              <option key={ev.value} value={ev.value}>
                {ev.label}
              </option>
            ))}
          </select>
        </div>
      )}
    </div>
  );
}

export function TokenConditionComposer({
  condition,
  stage,
  canEditStageAction,
  indicators,
  runtimeParams,
  showLiveOptions,
  onUpdate,
  onAddIndicator,
  onAddRuntimeParam,
  onClose,
}: TokenConditionComposerProps) {
  const [scalarDraft, setScalarDraft] = useState(
    condition.compareScalar !== undefined ? String(condition.compareScalar) : "",
  );
  const hasAdvancedScope = Boolean(
    (condition.candleScope?.seriesTarget && condition.candleScope.seriesTarget !== "self") ||
      (condition.candleScope?.timeframe && condition.candleScope.timeframe !== "context") ||
      condition.candleScope?.reference === "forming" ||
      condition.slopeBars !== undefined,
  );
  const [advancedOpen, setAdvancedOpen] = useState(hasAdvancedScope);

  const quickCreate = (side: "left" | "right" | "low" | "high", indicatorId: string) => {
    const inst = createIndicatorInstance(indicatorId, indicators);
    if (!inst) return;
    onAddIndicator(inst);
    onUpdate({
      [side]: {
        type: "indicator",
        indicatorAlias: inst.alias,
        indicatorOutput: inst.output,
      },
    } as Partial<BuilderCondition>);
  };

  const promote = (num: number) => {
    const { param, ref } = promoteLiteralToRuntimeParam(
      runtimeParams,
      num,
      `${stage}_threshold`,
      `${stage === "entry" ? "진입" : stage === "exit" ? "청산" : "분할"} 기준`,
    );
    onAddRuntimeParam(param);
    return ref;
  };

  return (
    <div className="sfe-composer" data-testid={`condition-composer-${condition.id}`}>
      <OperandPicker
        label="비교 대상 (좌변)"
        operand={condition.left}
        indicators={indicators}
        runtimeParams={runtimeParams}
        showLiveOptions={showLiveOptions}
        allowValue={false}
        onChange={(next) => onUpdate({ left: next })}
        onQuickCreateIndicator={(id) => quickCreate("left", id)}
        onPromoteNumberToParam={promote}
      />

      <div className="sfe-composer-row">
        <span style={{ fontSize: 11, fontWeight: 700, color: "var(--ds-ink-muted)" }}>조건 연산</span>
        {OPERATOR_PILLS.map((op) => (
          <button
            key={op}
            type="button"
            className={`sfe-token-chip ${condition.operator === op ? "sfe-token-chip--active" : ""}`}
            onClick={() => onUpdate({ operator: op })}
          >
            {OPERATOR_CHIP_LABELS[op]}
          </button>
        ))}
      </div>

      {condition.operator === "between" ? (
        <div style={{ display: "grid", gap: 10, gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))" }}>
          <OperandPicker
            label="하한 (이상)"
            operand={condition.low ?? { type: "value", value: 0 }}
            indicators={indicators}
            runtimeParams={runtimeParams}
            showLiveOptions={showLiveOptions}
            allowValue
            onChange={(next) => onUpdate({ low: next })}
            onQuickCreateIndicator={(id) => quickCreate("low", id)}
            onPromoteNumberToParam={promote}
          />
          <OperandPicker
            label="상한 (이하)"
            operand={condition.high ?? { type: "value", value: 100 }}
            indicators={indicators}
            runtimeParams={runtimeParams}
            showLiveOptions={showLiveOptions}
            allowValue
            onChange={(next) => onUpdate({ high: next })}
            onQuickCreateIndicator={(id) => quickCreate("high", id)}
            onPromoteNumberToParam={promote}
          />
        </div>
      ) : condition.operator === "rising" || condition.operator === "falling" ? (
        <div className="sfe-composer-row">
          <label className="sfe-field">
            연속 봉 수 (2~2000 또는 $매개변수)
            <input
              type="text"
              className="ds-input"
              style={{ width: 120 }}
              value={String(condition.lookbackBars ?? 3)}
              onChange={(e) => onUpdate({ lookbackBars: parseBarsInput(e.target.value) })}
            />
          </label>
        </div>
      ) : (
        <OperandPicker
          label="기준값 (우변)"
          operand={condition.right}
          indicators={indicators}
          runtimeParams={runtimeParams}
          showLiveOptions={showLiveOptions}
          allowValue
          onChange={(next) => onUpdate({ right: next })}
          onQuickCreateIndicator={(id) => quickCreate("right", id)}
          onPromoteNumberToParam={promote}
        />
      )}

      {/* Historical bar offset / temporal / slope chips */}
      <div className="sfe-composer-row" style={{ paddingTop: 6, borderTop: "1px solid var(--ds-hairline)" }}>
        <label className="sfe-field">
          과거 봉 오프셋
          <select
            className="ds-select"
            style={{ fontSize: 12 }}
            value={condition.candleScope?.reference === "closed_offset" ? String(condition.candleScope.offsetBars ?? 1) : ""}
            onChange={(e) => {
              if (!e.target.value) {
                onUpdate({ candleScope: undefined });
              } else {
                onUpdate({
                  candleScope: {
                    seriesTarget: condition.candleScope?.seriesTarget ?? "self",
                    timeframe: condition.candleScope?.timeframe ?? "context",
                    reference: "closed_offset",
                    offsetBars: Number(e.target.value),
                  },
                });
              }
            }}
          >
            <option value="">현재 완성봉</option>
            <option value="1">직전 1봉</option>
            <option value="2">직전 2봉</option>
            <option value="3">직전 3봉</option>
            <option value="5">직전 5봉</option>
            <option value="10">직전 10봉</option>
            <option value="20">직전 20봉</option>
          </select>
        </label>

        <label className="sfe-field">
          시간 조건
          <select
            className="ds-select"
            style={{ fontSize: 12 }}
            value={condition.temporal?.kind ?? ""}
            onChange={(e) => {
              const kind = e.target.value as "" | "within_bars" | "consecutive_bars";
              onUpdate({
                temporal: kind ? { kind, bars: condition.temporal?.bars ?? 3 } : undefined,
              });
            }}
          >
            <option value="">단일 봉 판정</option>
            <option value="consecutive_bars">N봉 연속 만족</option>
            <option value="within_bars">최근 N봉 내 1회</option>
          </select>
        </label>

        {condition.temporal && (
          <label className="sfe-field">
            봉 수 (N)
            <input
              type="text"
              className="ds-input"
              style={{ width: 68 }}
              value={String(condition.temporal.bars)}
              onChange={(e) =>
                onUpdate({
                  temporal: {
                    kind: condition.temporal!.kind,
                    bars: parseBarsInput(e.target.value) ?? 3,
                  },
                })
              }
            />
          </label>
        )}

        {condition.operator !== "rising" && condition.operator !== "falling" && condition.operator !== "between" && (
          <>
            <label className="sfe-field">
              우변 배수/보정
              <select
                className="ds-select"
                style={{ fontSize: 12 }}
                value={condition.compareOperation ?? ""}
                onChange={(e) => {
                  const op = e.target.value as "" | "mul" | "div" | "add" | "sub";
                  if (!op) {
                    setScalarDraft("");
                    onUpdate({ compareOperation: undefined, compareScalar: undefined });
                  } else {
                    const sc = scalarDraft && Number.isFinite(Number(scalarDraft)) ? Number(scalarDraft) : op === "mul" || op === "div" ? 1.5 : 0;
                    setScalarDraft(String(sc));
                    onUpdate({ compareOperation: op, compareScalar: sc });
                  }
                }}
              >
                <option value="">보정 없음</option>
                <option value="mul">× 곱하기</option>
                <option value="div">÷ 나누기</option>
                <option value="add">+ 더하기</option>
                <option value="sub">− 빼기</option>
              </select>
            </label>
            {condition.compareOperation && (
              <label className="sfe-field">
                보정값
                <input
                  type="number"
                  step="any"
                  className="ds-input"
                  style={{ width: 76 }}
                  value={scalarDraft}
                  onChange={(e) => {
                    setScalarDraft(e.target.value);
                    const n = Number(e.target.value);
                    if (Number.isFinite(n)) onUpdate({ compareScalar: n });
                  }}
                />
              </label>
            )}
          </>
        )}
      </div>

      {/* Advanced series / index / MTF / slope settings */}
      <div className="sfe-composer-row" style={{ paddingTop: 6, borderTop: "1px solid var(--ds-hairline)" }}>
        <button
          type="button"
          className="sfe-mini-btn"
          aria-expanded={advancedOpen}
          onClick={() => setAdvancedOpen((prev) => !prev)}
        >
          {advancedOpen ? "▾" : "▸"} 고급 봉 · 지수 · 기울기
          {hasAdvancedScope && !advancedOpen ? " (적용됨)" : ""}
        </button>
      </div>
      {advancedOpen && (
        <div className="sfe-composer-row">
          <label className="sfe-field">
            비교 계열 (종목·지수)
            <select
              className="ds-select"
              style={{ fontSize: 12 }}
              value={condition.candleScope?.seriesTarget ?? "self"}
              onChange={(e) => {
                const target = e.target.value;
                const tf = condition.candleScope?.timeframe ?? "context";
                const ref = condition.candleScope?.reference ?? "last_closed";
                if (target === "self" && tf === "context" && ref === "last_closed") {
                  onUpdate({ candleScope: undefined });
                } else {
                  onUpdate({
                    candleScope: {
                      seriesTarget: target,
                      timeframe: tf,
                      reference: ref,
                      ...(condition.candleScope?.offsetBars !== undefined ? { offsetBars: condition.candleScope.offsetBars } : {}),
                    },
                  });
                }
              }}
            >
              {SERIES_TARGET_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </label>
          <label className="sfe-field">
            보조 봉 주기
            <select
              className="ds-select"
              style={{ fontSize: 12 }}
              value={condition.candleScope?.timeframe ?? "context"}
              onChange={(e) => {
                const tf = e.target.value as BuilderCandleTimeframe;
                const target = condition.candleScope?.seriesTarget ?? "self";
                const ref = condition.candleScope?.reference ?? "last_closed";
                if (target === "self" && tf === "context" && ref === "last_closed") {
                  onUpdate({ candleScope: undefined });
                } else {
                  onUpdate({
                    candleScope: {
                      seriesTarget: target,
                      timeframe: tf,
                      reference: ref,
                      ...(condition.candleScope?.offsetBars !== undefined ? { offsetBars: condition.candleScope.offsetBars } : {}),
                    },
                  });
                }
              }}
            >
              {SERIES_TIMEFRAME_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </label>
          <label className="sfe-field">
            봉 참조 시점
            <select
              className="ds-select"
              style={{ fontSize: 12 }}
              value={condition.candleScope?.reference ?? "last_closed"}
              onChange={(e) => {
                const ref = e.target.value as BuilderCandleReference;
                const target = condition.candleScope?.seriesTarget ?? "self";
                const tf = condition.candleScope?.timeframe ?? "context";
                if (target === "self" && tf === "context" && ref === "last_closed") {
                  onUpdate({ candleScope: undefined });
                } else {
                  onUpdate({
                    candleScope: {
                      seriesTarget: target,
                      timeframe: tf,
                      reference: ref,
                      ...(ref === "closed_offset" ? { offsetBars: condition.candleScope?.offsetBars ?? 1 } : {}),
                    },
                  });
                }
              }}
            >
              {CANDLE_REFERENCE_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </label>
          {condition.candleScope?.reference === "closed_offset" && (
            <label className="sfe-field">
              오프셋 봉 수
              <input
                type="text"
                className="ds-input"
                style={{ width: 80 }}
                value={String(condition.candleScope.offsetBars ?? 1)}
                onChange={(e) =>
                  onUpdate({
                    candleScope: {
                      ...condition.candleScope!,
                      offsetBars: parseBarsInput(e.target.value) ?? 1,
                    },
                  })
                }
              />
            </label>
          )}
          {condition.operator !== "rising" && condition.operator !== "falling" && (
            <label className="sfe-field">
              좌변 기울기 (N봉)
              <input
                type="text"
                className="ds-input"
                style={{ width: 88 }}
                placeholder="미사용"
                value={condition.slopeBars !== undefined ? String(condition.slopeBars) : ""}
                onChange={(e) => {
                  const t = e.target.value.trim();
                  onUpdate({ slopeBars: t === "" ? undefined : parseBarsInput(t) });
                }}
              />
            </label>
          )}
        </div>
      )}

      {canEditStageAction && (
        <div className="sfe-composer-row" style={{ paddingTop: 6, borderTop: "1px solid var(--ds-hairline)" }}>
          <label className="sfe-field">
            분할매매 행동
            <select
              className="ds-select"
              value={condition.stageAction?.type ?? "none"}
              onChange={(e) => {
                const type = e.target.value as BuilderStageActionType;
                onUpdate({
                  stageAction:
                    type === "none"
                      ? undefined
                      : {
                          type,
                          sizingBasis: condition.stageAction?.sizingBasis ?? "holding_quantity_pct",
                          value: condition.stageAction?.value ?? 50,
                        },
                });
              }}
            >
              <option value="none">없음</option>
              <option value="scale_in">추가 매수</option>
              <option value="scale_out">분할 매도</option>
            </select>
          </label>
          {condition.stageAction && condition.stageAction.type !== "none" && (
            <>
              <label className="sfe-field">
                비중 기준
                <select
                  className="ds-select"
                  value={condition.stageAction.sizingBasis}
                  onChange={(e) =>
                    onUpdate({
                      stageAction: {
                        ...condition.stageAction!,
                        sizingBasis: e.target.value as BuilderStageSizingBasis,
                      },
                    })
                  }
                >
                  <option value="holding_quantity_pct">보유 수량 %</option>
                  <option value="entry_quantity_pct">초기 진입 수량 %</option>
                  <option value="available_cash_pct">가용 현금 %</option>
                  <option value="fixed_quantity">고정 수량(주)</option>
                  <option value="strategy_default">전략 기본 크기</option>
                </select>
              </label>
              <label className="sfe-field">
                값
                <input
                  type="text"
                  className="ds-input"
                  style={{ width: 80 }}
                  value={String(condition.stageAction.value)}
                  onChange={(e) => {
                    const raw = e.target.value.trim();
                    onUpdate({
                      stageAction: {
                        ...condition.stageAction!,
                        value: raw.startsWith("$") ? raw : Number.isFinite(Number(raw)) ? Number(raw) : raw,
                      },
                    });
                  }}
                />
              </label>
            </>
          )}
        </div>
      )}

      <div className="sfe-composer-row" style={{ justifyContent: "flex-end" }}>
        <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" onClick={onClose}>
          완료
        </button>
      </div>
    </div>
  );
}
