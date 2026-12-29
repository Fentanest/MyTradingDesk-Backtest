"use client";

import { useState } from "react";
import { Plus, X } from "../ui/icons";
import type { ParamValue } from "../strategy/file-types";
import type {
  BuilderIndicator,
  BuilderRuntimeParam,
  BuilderStateVariable,
} from "../strategy/builder-types";
import { INDICATORS, getIndicatorById } from "../strategy/constants";
import { formatIndicatorChipLabel, sanitizeParamName } from "./token-composer";
import { createIndicatorInstance } from "./flow-model";

interface IngredientsTrayProps {
  indicators: BuilderIndicator[];
  runtimeParams: BuilderRuntimeParam[];
  stateVariables: BuilderStateVariable[];
  onAddIndicator: (indicator: BuilderIndicator) => void;
  onUpdateIndicator: (alias: string, params: Record<string, ParamValue>, output: string) => void;
  onRemoveIndicator: (alias: string) => void;
  onUpsertParam: (param: BuilderRuntimeParam) => void;
  onRemoveParam: (name: string) => void;
  onAddStateVar: (name: string, valueType: BuilderStateVariable["valueType"], initialValue: ParamValue) => void;
  onRemoveStateVar: (id: string) => void;
}

const POPULAR_INDICATOR_IDS = ["sma", "ema", "rsi", "macd", "bbands", "atr", "highest", "lowest", "adx", "stochastic"];

export function IngredientsTray({
  indicators,
  runtimeParams,
  stateVariables,
  onAddIndicator,
  onUpdateIndicator,
  onRemoveIndicator,
  onUpsertParam,
  onRemoveParam,
  onAddStateVar,
  onRemoveStateVar,
}: IngredientsTrayProps) {
  const [popover, setPopover] = useState<"none" | "add_ind" | "edit_ind" | "add_param" | "edit_param" | "add_state">("none");
  const [editingIndAlias, setEditingIndAlias] = useState<string | null>(null);
  const [indSearch, setIndSearch] = useState("");
  const [newIndId, setNewIndId] = useState("sma");
  const [paramDraft, setParamDraft] = useState<{
    originalName?: string;
    name: string;
    label: string;
    defaultValue: string;
    min: string;
    max: string;
    step: string;
    type: "int" | "float";
  }>({ name: "", label: "", defaultValue: "14", min: "2", max: "60", step: "1", type: "int" });
  const [stateDraft, setStateDraft] = useState<{
    name: string;
    valueType: BuilderStateVariable["valueType"];
    initialValue: string;
  }>({ name: "", valueType: "number", initialValue: "0" });

  const editingIndicator = editingIndAlias ? indicators.find((i) => i.alias === editingIndAlias) ?? null : null;
  const editingIndDef = editingIndicator ? getIndicatorById(editingIndicator.indicatorId) : null;

  const filteredCatalog = (() => {
    const q = indSearch.trim().toLowerCase();
    const list = q
      ? INDICATORS.filter((d) => `${d.id} ${d.name} ${d.nameKo}`.toLowerCase().includes(q))
      : [
          ...POPULAR_INDICATOR_IDS.map((id) => INDICATORS.find((d) => d.id === id)).filter(Boolean),
          ...INDICATORS.filter((d) => !POPULAR_INDICATOR_IDS.includes(d.id)),
        ];
    return list.filter((d): d is NonNullable<typeof d> => Boolean(d)).slice(0, 30);
  })();

  const handleCreateIndicator = (indicatorId: string) => {
    const inst = createIndicatorInstance(indicatorId, indicators);
    if (!inst) return;
    onAddIndicator(inst);
    setPopover("none");
    setIndSearch("");
  };

  const handleSaveParam = () => {
    const fallbackName = paramDraft.originalName || sanitizeParamName(paramDraft.name || paramDraft.label || "param", runtimeParams.map((p) => p.name));
    const numDefault = Number(paramDraft.defaultValue);
    const numMin = Number(paramDraft.min);
    const numMax = Number(paramDraft.max);
    const numStep = Number(paramDraft.step);
    onUpsertParam({
      id: `param_${fallbackName}`,
      name: fallbackName,
      label: paramDraft.label.trim() || fallbackName,
      title: paramDraft.label.trim() || fallbackName,
      type: paramDraft.type,
      defaultValue: Number.isFinite(numDefault) ? numDefault : 0,
      min: Number.isFinite(numMin) ? numMin : undefined,
      max: Number.isFinite(numMax) ? numMax : undefined,
      step: Number.isFinite(numStep) && numStep > 0 ? numStep : 1,
      runtimeInput: true,
    });
    setPopover("none");
  };

  const handleAddState = () => {
    const clean = stateDraft.name.trim();
    if (!clean) return;
    const initial: ParamValue =
      stateDraft.valueType === "number"
        ? Number.isFinite(Number(stateDraft.initialValue))
          ? Number(stateDraft.initialValue)
          : 0
        : stateDraft.valueType === "boolean"
          ? stateDraft.initialValue === "true"
          : stateDraft.initialValue;
    onAddStateVar(clean, stateDraft.valueType, initial);
    setStateDraft({ name: "", valueType: "number", initialValue: "0" });
    setPopover("none");
  };

  return (
    <section className="sfe-ingredients" aria-label="사용 재료">
      <div className="sfe-ingredients-row">
        <span className="sfe-ingredients-label">지표</span>
        {indicators.map((ind) => (
          <span key={ind.alias} className="sfe-chip sfe-chip--indicator">
            <button
              type="button"
              className="sfe-chip-btn"
              title="클릭해 기간·출력 수정"
              onClick={() => {
                setEditingIndAlias(ind.alias);
                setPopover(popover === "edit_ind" && editingIndAlias === ind.alias ? "none" : "edit_ind");
              }}
            >
              {formatIndicatorChipLabel(ind)}
            </button>
            <button
              type="button"
              className="sfe-chip-remove"
              aria-label={`${formatIndicatorChipLabel(ind)} 제거`}
              onClick={() => onRemoveIndicator(ind.alias)}
            >
              <X className="ds-icon ds-icon--sm" size={12} />
            </button>
          </span>
        ))}
        <button
          type="button"
          className="sfe-chip-add"
          onClick={() => setPopover(popover === "add_ind" ? "none" : "add_ind")}
        >
          <Plus className="ds-icon ds-icon--sm" size={12} /> 지표 추가
        </button>
      </div>

      <div className="sfe-ingredients-row">
        <span className="sfe-ingredients-label">매개변수</span>
        {runtimeParams.map((param) => (
          <span key={param.name} className="sfe-chip sfe-chip--param">
            <button
              type="button"
              className="sfe-chip-btn"
              title={`범위 ${param.min ?? "-"} ~ ${param.max ?? "-"}`}
              onClick={() => {
                setParamDraft({
                  originalName: param.name,
                  name: param.name,
                  label: param.label || param.title || param.name,
                  defaultValue: String(param.defaultValue ?? 0),
                  min: param.min !== undefined ? String(param.min) : "",
                  max: param.max !== undefined ? String(param.max) : "",
                  step: param.step !== undefined ? String(param.step) : "1",
                  type: param.type === "float" ? "float" : "int",
                });
                setPopover("edit_param");
              }}
            >
              ${param.label || param.name}={String(param.defaultValue ?? "")}
            </button>
            <button
              type="button"
              className="sfe-chip-remove"
              aria-label={`$${param.name} 제거`}
              onClick={() => onRemoveParam(param.name)}
            >
              <X className="ds-icon ds-icon--sm" size={12} />
            </button>
          </span>
        ))}
        <button
          type="button"
          className="sfe-chip-add"
          onClick={() => {
            setParamDraft({ name: "", label: "", defaultValue: "14", min: "2", max: "60", step: "1", type: "int" });
            setPopover(popover === "add_param" ? "none" : "add_param");
          }}
        >
          <Plus className="ds-icon ds-icon--sm" size={12} /> $매개변수
        </button>
      </div>

      <div className="sfe-ingredients-row">
        <span className="sfe-ingredients-label">상태 변수</span>
        {stateVariables.map((v) => (
          <span key={v.id} className="sfe-chip sfe-chip--state" title="종목별 상태 기억 (per_symbol)">
            <span>
              {v.name}={String(v.initialValue)}
            </span>
            <button
              type="button"
              className="sfe-chip-remove"
              aria-label={`상태 변수 ${v.name} 제거`}
              onClick={() => onRemoveStateVar(v.id)}
            >
              <X className="ds-icon ds-icon--sm" size={12} />
            </button>
          </span>
        ))}
        <button
          type="button"
          className="sfe-chip-add"
          onClick={() => setPopover(popover === "add_state" ? "none" : "add_state")}
        >
          <Plus className="ds-icon ds-icon--sm" size={12} /> 변수 추가
        </button>
      </div>

      {popover === "add_ind" && (
        <div className="sfe-inline-popover">
          <label className="sfe-field" style={{ flex: "1 1 180px" }}>
            지표 검색
            <input
              type="text"
              className="ds-input"
              placeholder="예: RSI, 이동평균, 볼린저"
              value={indSearch}
              onChange={(e) => setIndSearch(e.target.value)}
            />
          </label>
          <label className="sfe-field" style={{ flex: "1 1 200px" }}>
            종류 선택
            <select
              className="ds-select"
              value={newIndId}
              onChange={(e) => setNewIndId(e.target.value)}
            >
              {filteredCatalog.map((def) => (
                <option key={def.id} value={def.id}>
                  {def.nameKo} ({def.id})
                </option>
              ))}
            </select>
          </label>
          <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" onClick={() => handleCreateIndicator(newIndId)}>
            추가
          </button>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setPopover("none")}>
            닫기
          </button>
        </div>
      )}

      {popover === "edit_ind" && editingIndicator && editingIndDef && (
        <div className="sfe-inline-popover">
          <strong style={{ fontSize: 12, marginRight: 6 }}>{editingIndDef.nameKo}</strong>
          {editingIndDef.params.map((p) => (
            <label key={p.name} className="sfe-field">
              {p.description || p.name}
              {p.options ? (
                <select
                  className="ds-select"
                  value={String(editingIndicator.params[p.name] ?? p.default)}
                  onChange={(e) =>
                    onUpdateIndicator(
                      editingIndicator.alias,
                      { ...editingIndicator.params, [p.name]: e.target.value },
                      editingIndicator.output,
                    )
                  }
                >
                  {p.options.map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  type="text"
                  className="ds-input"
                  style={{ width: 92 }}
                  value={String(editingIndicator.params[p.name] ?? p.default)}
                  onChange={(e) => {
                    const raw = e.target.value.trim();
                    const parsed: ParamValue = raw.startsWith("$")
                      ? raw
                      : raw !== "" && Number.isFinite(Number(raw))
                        ? Number(raw)
                        : raw;
                    onUpdateIndicator(
                      editingIndicator.alias,
                      { ...editingIndicator.params, [p.name]: parsed },
                      editingIndicator.output,
                    );
                  }}
                />
              )}
            </label>
          ))}
          {editingIndDef.outputs.length > 1 && (
            <label className="sfe-field">
              출력선
              <select
                className="ds-select"
                value={editingIndicator.output}
                onChange={(e) => onUpdateIndicator(editingIndicator.alias, editingIndicator.params, e.target.value)}
              >
                {editingIndDef.outputs.map((out) => (
                  <option key={out.id} value={out.id}>
                    {out.name}
                  </option>
                ))}
              </select>
            </label>
          )}
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setPopover("none")}>
            완료
          </button>
        </div>
      )}

      {(popover === "add_param" || popover === "edit_param") && (
        <div className="sfe-inline-popover">
          <label className="sfe-field">
            코드명 ($)
            <input
              type="text"
              className="ds-input"
              style={{ width: 120 }}
              disabled={popover === "edit_param"}
              placeholder="fast_period"
              value={paramDraft.name}
              onChange={(e) => setParamDraft((prev) => ({ ...prev, name: e.target.value }))}
            />
          </label>
          <label className="sfe-field">
            표시 이름
            <input
              type="text"
              className="ds-input"
              style={{ width: 120 }}
              placeholder="단기 기간"
              value={paramDraft.label}
              onChange={(e) => setParamDraft((prev) => ({ ...prev, label: e.target.value }))}
            />
          </label>
          <label className="sfe-field">
            기본값
            <input
              type="number"
              className="ds-input"
              style={{ width: 84 }}
              value={paramDraft.defaultValue}
              onChange={(e) => setParamDraft((prev) => ({ ...prev, defaultValue: e.target.value }))}
            />
          </label>
          <label className="sfe-field">
            최소
            <input
              type="number"
              className="ds-input"
              style={{ width: 72 }}
              value={paramDraft.min}
              onChange={(e) => setParamDraft((prev) => ({ ...prev, min: e.target.value }))}
            />
          </label>
          <label className="sfe-field">
            최대
            <input
              type="number"
              className="ds-input"
              style={{ width: 72 }}
              value={paramDraft.max}
              onChange={(e) => setParamDraft((prev) => ({ ...prev, max: e.target.value }))}
            />
          </label>
          <label className="sfe-field">
            간격
            <input
              type="number"
              className="ds-input"
              style={{ width: 64 }}
              value={paramDraft.step}
              onChange={(e) => setParamDraft((prev) => ({ ...prev, step: e.target.value }))}
            />
          </label>
          <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" onClick={handleSaveParam}>
            저장
          </button>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setPopover("none")}>
            닫기
          </button>
        </div>
      )}

      {popover === "add_state" && (
        <div className="sfe-inline-popover">
          <label className="sfe-field">
            변수명 (종목별 기억)
            <input
              type="text"
              className="ds-input"
              style={{ width: 140 }}
              placeholder="streak_count"
              value={stateDraft.name}
              onChange={(e) => setStateDraft((prev) => ({ ...prev, name: e.target.value }))}
            />
          </label>
          <label className="sfe-field">
            자료형
            <select
              className="ds-select"
              value={stateDraft.valueType}
              onChange={(e) =>
                setStateDraft((prev) => ({
                  ...prev,
                  valueType: e.target.value as BuilderStateVariable["valueType"],
                  initialValue: e.target.value === "boolean" ? "false" : e.target.value === "number" ? "0" : "",
                }))
              }
            >
              <option value="number">숫자</option>
              <option value="boolean">참/거짓</option>
              <option value="string">문자</option>
            </select>
          </label>
          <label className="sfe-field">
            초기값
            <input
              type="text"
              className="ds-input"
              style={{ width: 96 }}
              value={stateDraft.initialValue}
              onChange={(e) => setStateDraft((prev) => ({ ...prev, initialValue: e.target.value }))}
            />
          </label>
          <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" onClick={handleAddState}>
            변수 추가
          </button>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setPopover("none")}>
            닫기
          </button>
        </div>
      )}
    </section>
  );
}
