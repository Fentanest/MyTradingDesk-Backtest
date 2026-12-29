"use client";

import { useEffect, useRef, useState } from "react";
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

function draftMatchesOperandValue(draft: string, val: ConditionOperand["value"]): boolean {
  if (val === undefined) return draft.trim() === "";
  if (typeof val === "number") {
    const trimmed = draft.trim();
    return trimmed !== "" && Number.isFinite(Number(trimmed)) && Number(trimmed) === val;
  }
  return draft.trim() === String(val);
}

function draftMatchesBars(draft: string, val: number | string | null | undefined, emptyAsZero = false): boolean {
  const trimmed = draft.trim();
  if (val === undefined || val === null) return trimmed === "";
  if (emptyAsZero && val === 0 && trimmed === "") return true;
  if (typeof val === "number") {
    return trimmed !== "" && /^\d+$/.test(trimmed) && Number(trimmed) === val;
  }
  return trimmed === val;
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
  const [valueDraft, setValueDraft] = useState<string>(() =>
    operand.type === "value" ? String(operand.value ?? "") : "",
  );
  useEffect(() => {
    if (operand.type !== "value") {
      setValueDraft("");
      return;
    }
    setValueDraft((prev) =>
      draftMatchesOperandValue(prev, operand.value) ? prev : String(operand.value ?? ""),
    );
  }, [operand.type, operand.value]);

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
              value={valueDraft}
              onChange={(e) => {
                const raw = e.target.value;
                setValueDraft(raw);
                const trimmed = raw.trim();
                if (trimmed === "") {
                  onChange({ type: "value", value: "" });
                  return;
                }
                const parsed =
                  trimmed.startsWith("$")
                    ? trimmed
                    : Number.isFinite(Number(trimmed))
                      ? Number(trimmed)
                      : trimmed;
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
  const prevCondIdRef = useRef<string>(condition.id);
  const [scalarDraft, setScalarDraft] = useState<string>(() =>
    condition.compareScalar !== undefined && Number.isFinite(condition.compareScalar)
      ? String(condition.compareScalar)
      : "",
  );
  const [lookbackDraft, setLookbackDraft] = useState<string>(() =>
    condition.lookbackBars !== undefined ? String(condition.lookbackBars) : "3",
  );
  const [temporalBarsDraft, setTemporalBarsDraft] = useState<string>(() =>
    condition.temporal ? String(condition.temporal.bars) : "",
  );
  const [offsetBarsDraft, setOffsetBarsDraft] = useState<string>(() =>
    condition.candleScope?.reference === "closed_offset"
      ? String(condition.candleScope.offsetBars ?? 1)
      : "",
  );
  const [slopeBarsDraft, setSlopeBarsDraft] = useState<string>(() =>
    condition.slopeBars !== undefined ? String(condition.slopeBars) : "",
  );
  const [stageActionValueDraft, setStageActionValueDraft] = useState<string>(() => {
    if (!condition.stageAction || condition.stageAction.type === "none") return "";
    const v = condition.stageAction.value;
    if (typeof v === "number" && Number.isNaN(v)) return "";
    return String(v ?? "");
  });

  useEffect(() => {
    const idChanged = prevCondIdRef.current !== condition.id;
    prevCondIdRef.current = condition.id;

    setLookbackDraft((prev) => {
      if (idChanged) return condition.lookbackBars !== undefined ? String(condition.lookbackBars) : "3";
      return draftMatchesBars(prev, condition.lookbackBars)
        ? prev
        : condition.lookbackBars !== undefined
          ? String(condition.lookbackBars)
          : "";
    });
    setTemporalBarsDraft((prev) => {
      if (!condition.temporal) return "";
      if (idChanged) return String(condition.temporal.bars);
      return draftMatchesBars(prev, condition.temporal.bars, true)
        ? prev
        : String(condition.temporal.bars);
    });
    setOffsetBarsDraft((prev) => {
      if (condition.candleScope?.reference !== "closed_offset") return "";
      if (idChanged) return String(condition.candleScope.offsetBars ?? 1);
      return draftMatchesBars(prev, condition.candleScope.offsetBars, true)
        ? prev
        : String(condition.candleScope.offsetBars ?? 1);
    });
    setSlopeBarsDraft((prev) => {
      if (idChanged) return condition.slopeBars !== undefined ? String(condition.slopeBars) : "";
      return draftMatchesBars(prev, condition.slopeBars)
        ? prev
        : condition.slopeBars !== undefined
          ? String(condition.slopeBars)
          : "";
    });
    setScalarDraft((prev) => {
      if (!condition.compareOperation || condition.compareScalar === undefined) return "";
      if (Number.isNaN(condition.compareScalar)) return idChanged ? "" : prev;
      if (idChanged) return String(condition.compareScalar);
      const trimmed = prev.trim();
      if (trimmed !== "" && Number.isFinite(Number(trimmed)) && Number(trimmed) === condition.compareScalar) {
        return prev;
      }
      return String(condition.compareScalar);
    });
    setStageActionValueDraft((prev) => {
      if (!condition.stageAction || condition.stageAction.type === "none") return "";
      const v = condition.stageAction.value;
      if (typeof v === "number" && Number.isNaN(v)) {
        if (idChanged) return "";
        const trimmed = prev.trim();
        return trimmed === "" || !Number.isFinite(Number(trimmed)) ? prev : "";
      }
      if (idChanged) return String(v ?? "");
      return draftMatchesOperandValue(prev, v) ? prev : String(v ?? "");
    });
  }, [
    condition.id,
    condition.lookbackBars,
    condition.temporal?.kind,
    condition.temporal?.bars,
    condition.candleScope?.reference,
    condition.candleScope?.offsetBars,
    condition.slopeBars,
    condition.compareOperation,
    condition.compareScalar,
    condition.stageAction?.type,
    condition.stageAction?.value,
  ]);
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
              value={lookbackDraft}
              onChange={(e) => {
                const raw = e.target.value;
                setLookbackDraft(raw);
                onUpdate({ lookbackBars: parseBarsInput(raw) });
              }}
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
              value={temporalBarsDraft}
              onChange={(e) => {
                const raw = e.target.value;
                setTemporalBarsDraft(raw);
                onUpdate({
                  temporal: {
                    kind: condition.temporal!.kind,
                    bars: parseBarsInput(raw) ?? 0,
                  },
                });
              }}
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
                  type="text"
                  inputMode="decimal"
                  className="ds-input"
                  style={{ width: 76 }}
                  value={scalarDraft}
                  onChange={(e) => {
                    const raw = e.target.value;
                    setScalarDraft(raw);
                    const trimmed = raw.trim();
                    if (trimmed === "") {
                      onUpdate({ compareScalar: Number.NaN });
                      return;
                    }
                    const n = Number(trimmed);
                    onUpdate({ compareScalar: Number.isFinite(n) ? n : Number.NaN });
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
                value={offsetBarsDraft}
                onChange={(e) => {
                  const raw = e.target.value;
                  setOffsetBarsDraft(raw);
                  onUpdate({
                    candleScope: {
                      ...condition.candleScope!,
                      offsetBars: parseBarsInput(raw) ?? 0,
                    },
                  });
                }}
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
                value={slopeBarsDraft}
                onChange={(e) => {
                  const raw = e.target.value;
                  setSlopeBarsDraft(raw);
                  const t = raw.trim();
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
              {condition.stageAction.sizingBasis !== "strategy_default" && (
                <label className="sfe-field">
                  값
                  <input
                    type="text"
                    inputMode="decimal"
                    className="ds-input"
                    style={{ width: 80 }}
                    value={stageActionValueDraft}
                    onChange={(e) => {
                      const raw = e.target.value;
                      setStageActionValueDraft(raw);
                      const trimmed = raw.trim();
                      const nextVal =
                        trimmed !== "" && Number.isFinite(Number(trimmed)) ? Number(trimmed) : Number.NaN;
                      onUpdate({
                        stageAction: {
                          ...condition.stageAction!,
                          value: nextVal,
                        },
                      });
                    }}
                  />
                </label>
              )}
              {condition.stageAction.sizingBasis !== "strategy_default" &&
                !(
                  typeof condition.stageAction.value === "number" &&
                  Number.isFinite(condition.stageAction.value) &&
                  condition.stageAction.value > 0
                ) && (
                  <span
                    role="alert"
                    data-testid="stage-action-value-error"
                    style={{ fontSize: 12, color: "var(--ds-danger)", flexBasis: "100%" }}
                  >
                    분할매매 비중·수량 값을 0보다 큰 숫자로 입력해 주세요.
                  </span>
                )}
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
