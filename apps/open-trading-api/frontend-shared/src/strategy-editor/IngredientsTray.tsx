"use client";

import { useEffect, useState } from "react";
import { Plus, X } from "../ui/icons";
import type { ParamValue } from "../strategy/file-types";
import type {
  BuilderIndicator,
  BuilderRuntimeParam,
  BuilderStateVariable,
} from "../strategy/builder-types";
import { INDICATORS, PARAM_REF, getIndicatorById } from "../strategy/constants";
import { formatIndicatorChipLabel, sanitizeParamName } from "./token-composer";
import { createIndicatorInstance, isIntegerIndicatorParam } from "./flow-model";

function draftMatchesNumericOrParam(draft: string, val: ParamValue | undefined): boolean {
  const trimmed = draft.trim();
  if (val === undefined) return trimmed === "";
  if (typeof val === "number") {
    return trimmed !== "" && Number.isFinite(Number(trimmed)) && Number(trimmed) === val;
  }
  return trimmed === String(val);
}

function IndicatorParamInput({
  value,
  defaultValue,
  paramType,
  onChange,
}: {
  value: ParamValue | undefined;
  defaultValue: ParamValue;
  paramType: "number" | "string" | "boolean";
  onChange: (next: ParamValue) => void;
}) {
  const [draft, setDraft] = useState<string>(() => String(value ?? defaultValue));

  useEffect(() => {
    const target = value ?? defaultValue;
    setDraft((prev) => (draftMatchesNumericOrParam(prev, target) ? prev : String(target)));
  }, [value, defaultValue]);

  return (
    <input
      type="text"
      className="ds-input"
      style={{ width: 92 }}
      value={draft}
      onChange={(e) => {
        const raw = e.target.value;
        setDraft(raw);
        const trimmed = raw.trim();
        if (trimmed === "") {
          onChange("");
        } else if (trimmed.startsWith("$")) {
          onChange(trimmed);
        } else if (paramType === "number" && Number.isFinite(Number(trimmed))) {
          onChange(Number(trimmed));
        } else {
          onChange(trimmed);
        }
      }}
    />
  );
}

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
  onRemoveStateVar: (name: string) => void;
}

const POPULAR_INDICATOR_IDS = ["sma", "ema", "rsi", "macd", "bollinger", "atr", "highest", "lowest", "adx", "stochastic"];

interface ParamDraft {
  originalName?: string;
  name: string;
  label: string;
  defaultValue: string;
  min: string;
  max: string;
  step: string;
  type: BuilderRuntimeParam["type"];
  options?: BuilderRuntimeParam["options"];
  groupId?: string;
  description?: string;
  runtimeInput?: boolean;
}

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
  const [paramDraft, setParamDraft] = useState<ParamDraft>({
    name: "",
    label: "",
    defaultValue: "14",
    min: "2",
    max: "60",
    step: "1",
    type: "int",
    runtimeInput: true,
  });
  const [paramError, setParamError] = useState("");
  const [stateError, setStateError] = useState("");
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

  const effectiveNewIndId = filteredCatalog.some((d) => d.id === newIndId)
    ? newIndId
    : (filteredCatalog[0]?.id ?? newIndId);

  const handleCreateIndicator = (indicatorId: string) => {
    const inst = createIndicatorInstance(indicatorId, indicators);
    if (!inst) return;
    onAddIndicator(inst);
    setPopover("none");
    setIndSearch("");
  };

  const isNumericType = (t: BuilderRuntimeParam["type"]) => t === "int" || t === "float" || t === "number";

  const handleSaveParam = () => {
    setParamError("");
    const fallbackName =
      paramDraft.originalName ||
      sanitizeParamName(paramDraft.name || paramDraft.label || "param", runtimeParams.map((p) => p.name));
    const base: BuilderRuntimeParam = {
      id: `param_${fallbackName}`,
      name: fallbackName,
      label: paramDraft.label.trim() || fallbackName,
      title: paramDraft.label.trim() || fallbackName,
      type: paramDraft.type,
      defaultValue: paramDraft.defaultValue,
      ...(paramDraft.groupId !== undefined ? { groupId: paramDraft.groupId } : {}),
      ...(paramDraft.description !== undefined ? { description: paramDraft.description } : {}),
      runtimeInput: paramDraft.runtimeInput ?? true,
    };

    if (paramDraft.type === "select") {
      const opts = paramDraft.options ?? [];
      if (opts.length === 0) {
        setParamError("선택형 매개변수에 선택 목록(options)이 없습니다.");
        return;
      }
      const matched = opts.find((opt) => String(opt.value) === paramDraft.defaultValue);
      base.options = opts;
      base.defaultValue = matched ? matched.value : opts[0].value;
      onUpsertParam(base);
      setPopover("none");
      return;
    }

    if (paramDraft.type === "boolean") {
      if (paramDraft.defaultValue !== "true" && paramDraft.defaultValue !== "false") {
        setParamError("참/거짓 매개변수 기본값은 true 또는 false여야 합니다.");
        return;
      }
      base.defaultValue = paramDraft.defaultValue === "true";
      onUpsertParam(base);
      setPopover("none");
      return;
    }

    if (paramDraft.type === "string") {
      base.defaultValue = paramDraft.defaultValue;
      onUpsertParam(base);
      setPopover("none");
      return;
    }

    // Numeric types: never silently coerce empty or invalid text to 0.
    const rawDef = paramDraft.defaultValue.trim();
    const numDefault = Number(rawDef);
    if (rawDef === "" || !Number.isFinite(numDefault)) {
      setParamError("숫자 기본값을 올바르게 입력해 주세요.");
      return;
    }
    if (paramDraft.type === "int" && !Number.isInteger(numDefault)) {
      setParamError("정수형(int) 매개변수 기본값은 정수여야 합니다.");
      return;
    }
    base.defaultValue = numDefault;

    const parseOptionalNum = (raw: string, label: string): { ok: true; value: number | undefined } | { ok: false } => {
      const t = raw.trim();
      if (t === "") return { ok: true, value: undefined };
      const parsed = Number(t);
      if (!Number.isFinite(parsed)) {
        setParamError(`${label} 값을 올바른 숫자로 입력해 주세요.`);
        return { ok: false };
      }
      return { ok: true, value: parsed };
    };

    const minRes = parseOptionalNum(paramDraft.min, "최소");
    if (!minRes.ok) return;
    const maxRes = parseOptionalNum(paramDraft.max, "최대");
    if (!maxRes.ok) return;
    const stepRes = parseOptionalNum(paramDraft.step, "간격");
    if (!stepRes.ok) return;

    if (minRes.value !== undefined && maxRes.value !== undefined && minRes.value > maxRes.value) {
      setParamError("최소값은 최대값보다 클 수 없습니다.");
      return;
    }
    if (stepRes.value !== undefined && stepRes.value <= 0) {
      setParamError("간격은 0보다 큰 숫자여야 합니다.");
      return;
    }

    if (minRes.value !== undefined) base.min = minRes.value;
    if (maxRes.value !== undefined) base.max = maxRes.value;
    if (stepRes.value !== undefined) base.step = stepRes.value;

    onUpsertParam(base);
    setPopover("none");
  };

  const handleAddState = () => {
    setStateError("");
    const clean = stateDraft.name.trim();
    if (!clean) {
      setStateError("상태 변수 이름을 입력해 주세요.");
      return;
    }
    let initial: ParamValue;
    if (stateDraft.valueType === "number") {
      const trimmed = stateDraft.initialValue.trim();
      const num = Number(trimmed);
      if (trimmed === "" || !Number.isFinite(num)) {
        setStateError("숫자 초기값을 올바르게 입력해 주세요.");
        return;
      }
      initial = num;
    } else if (stateDraft.valueType === "boolean") {
      initial = stateDraft.initialValue === "true";
    } else {
      initial = stateDraft.initialValue;
    }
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
              title={isNumericType(param.type) ? `범위 ${param.min ?? "-"} ~ ${param.max ?? "-"}` : `형식: ${param.type}`}
              onClick={() => {
                setParamError("");
                setParamDraft({
                  originalName: param.name,
                  name: param.name,
                  label: param.label || param.title || param.name,
                  defaultValue: String(param.defaultValue ?? ""),
                  min: param.min !== undefined ? String(param.min) : "",
                  max: param.max !== undefined ? String(param.max) : "",
                  step: param.step !== undefined ? String(param.step) : "",
                  type: param.type,
                  options: param.options,
                  groupId: param.groupId,
                  description: param.description,
                  runtimeInput: param.runtimeInput,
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
            setParamError("");
            setParamDraft({
              name: "",
              label: "",
              defaultValue: "14",
              min: "2",
              max: "60",
              step: "1",
              type: "int",
              runtimeInput: true,
            });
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
              onClick={() => onRemoveStateVar(v.name)}
            >
              <X className="ds-icon ds-icon--sm" size={12} />
            </button>
          </span>
        ))}
        <button
          type="button"
          className="sfe-chip-add"
          onClick={() => {
            setStateError("");
            setPopover(popover === "add_state" ? "none" : "add_state");
          }}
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
              value={effectiveNewIndId}
              onChange={(e) => setNewIndId(e.target.value)}
            >
              {filteredCatalog.map((def) => (
                <option key={def.id} value={def.id}>
                  {def.nameKo} ({def.id})
                </option>
              ))}
            </select>
          </label>
          <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" onClick={() => handleCreateIndicator(effectiveNewIndId)}>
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
                <IndicatorParamInput
                  key={`${editingIndicator.alias}:${p.name}`}
                  value={editingIndicator.params[p.name]}
                  defaultValue={p.default}
                  paramType={p.type}
                  onChange={(parsed) =>
                    onUpdateIndicator(
                      editingIndicator.alias,
                      { ...editingIndicator.params, [p.name]: parsed },
                      editingIndicator.output,
                    )
                  }
                />
              )}
            </label>
          ))}
          {editingIndDef.params.map((p) => {
            if (p.type !== "number" || p.options) return null;
            const val = editingIndicator.params[p.name];
            if (val === undefined) return null;
            const paramLabel = p.description || p.name;
            if (
              val === "" ||
              (typeof val === "string" && !PARAM_REF.test(val.trim())) ||
              (typeof val === "number" && !Number.isFinite(val))
            ) {
              return (
                <span
                  key={`err:${p.name}`}
                  role="alert"
                  style={{ fontSize: 12, color: "var(--ds-danger)", flexBasis: "100%" }}
                >
                  {paramLabel}: 숫자 또는 $매개변수를 입력해 주세요.
                </span>
              );
            }
            if (typeof val === "number" && isIntegerIndicatorParam(p) && !Number.isInteger(val)) {
              return (
                <span
                  key={`err-int:${p.name}`}
                  role="alert"
                  style={{ fontSize: 12, color: "var(--ds-danger)", flexBasis: "100%" }}
                >
                  {paramLabel}: {(p.min ?? 0) > 0 ? `${p.min ?? 1} 이상의 정수로` : "정수로"} 입력해 주세요.
                </span>
              );
            }
            if (
              typeof val === "number" &&
              ((p.min !== undefined && val < p.min) || (p.max !== undefined && val > p.max))
            ) {
              return (
                <span
                  key={`warn:${p.name}`}
                  role="status"
                  data-testid="indicator-param-range-warning"
                  style={{ fontSize: 12, color: "var(--ds-warning)", flexBasis: "100%" }}
                >
                  {paramLabel}: 권장 범위({p.min ?? "-"} ~ {p.max ?? "-"})를 벗어났습니다.
                </span>
              );
            }
            return null;
          })}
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
            형식
            <select
              className="ds-select"
              value={paramDraft.type}
              disabled={paramDraft.type === "select" && Boolean(paramDraft.options?.length)}
              onChange={(e) => {
                const nextType = e.target.value as BuilderRuntimeParam["type"];
                setParamError("");
                setParamDraft((prev) => ({
                  ...prev,
                  type: nextType,
                  defaultValue:
                    nextType === "boolean"
                      ? "false"
                      : nextType === "string"
                        ? ""
                        : prev.defaultValue === "true" || prev.defaultValue === "false"
                          ? "14"
                          : prev.defaultValue,
                }));
              }}
            >
              <option value="int">정수 (int)</option>
              <option value="float">소수 (float)</option>
              <option value="number">숫자 (number)</option>
              <option value="boolean">참/거짓 (boolean)</option>
              <option value="string">문자열 (string)</option>
              {paramDraft.type === "select" && <option value="select">선택형 (select)</option>}
            </select>
          </label>

          {paramDraft.type === "select" ? (
            <label className="sfe-field">
              기본값
              <select
                className="ds-select"
                value={paramDraft.defaultValue}
                onChange={(e) => setParamDraft((prev) => ({ ...prev, defaultValue: e.target.value }))}
              >
                {(paramDraft.options ?? []).map((opt) => (
                  <option key={String(opt.value)} value={String(opt.value)}>
                    {opt.label}
                  </option>
                ))}
              </select>
            </label>
          ) : paramDraft.type === "boolean" ? (
            <label className="sfe-field">
              기본값
              <select
                className="ds-select"
                value={paramDraft.defaultValue === "true" ? "true" : "false"}
                onChange={(e) => setParamDraft((prev) => ({ ...prev, defaultValue: e.target.value }))}
              >
                <option value="true">참 (true)</option>
                <option value="false">거짓 (false)</option>
              </select>
            </label>
          ) : paramDraft.type === "string" ? (
            <label className="sfe-field">
              기본값
              <input
                type="text"
                className="ds-input"
                style={{ width: 120 }}
                value={paramDraft.defaultValue}
                onChange={(e) => setParamDraft((prev) => ({ ...prev, defaultValue: e.target.value }))}
              />
            </label>
          ) : (
            <>
              <label className="sfe-field">
                기본값
                <input
                  type="text"
                  className="ds-input"
                  style={{ width: 84 }}
                  value={paramDraft.defaultValue}
                  onChange={(e) => setParamDraft((prev) => ({ ...prev, defaultValue: e.target.value }))}
                />
              </label>
              <label className="sfe-field">
                최소
                <input
                  type="text"
                  className="ds-input"
                  style={{ width: 72 }}
                  placeholder="제한 없음"
                  value={paramDraft.min}
                  onChange={(e) => setParamDraft((prev) => ({ ...prev, min: e.target.value }))}
                />
              </label>
              <label className="sfe-field">
                최대
                <input
                  type="text"
                  className="ds-input"
                  style={{ width: 72 }}
                  placeholder="제한 없음"
                  value={paramDraft.max}
                  onChange={(e) => setParamDraft((prev) => ({ ...prev, max: e.target.value }))}
                />
              </label>
              <label className="sfe-field">
                간격
                <input
                  type="text"
                  className="ds-input"
                  style={{ width: 64 }}
                  placeholder="1"
                  value={paramDraft.step}
                  onChange={(e) => setParamDraft((prev) => ({ ...prev, step: e.target.value }))}
                />
              </label>
            </>
          )}

          {paramError && (
            <span role="alert" style={{ fontSize: 12, color: "var(--ds-danger)", flexBasis: "100%" }}>
              {paramError}
            </span>
          )}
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
              onChange={(e) => {
                setStateError("");
                setStateDraft((prev) => ({ ...prev, name: e.target.value }));
              }}
            />
          </label>
          <label className="sfe-field">
            자료형
            <select
              className="ds-select"
              value={stateDraft.valueType}
              onChange={(e) => {
                setStateError("");
                setStateDraft((prev) => ({
                  ...prev,
                  valueType: e.target.value as BuilderStateVariable["valueType"],
                  initialValue: e.target.value === "boolean" ? "false" : e.target.value === "number" ? "0" : "",
                }));
              }}
            >
              <option value="number">숫자</option>
              <option value="boolean">참/거짓</option>
              <option value="string">문자</option>
            </select>
          </label>
          <label className="sfe-field">
            초기값
            {stateDraft.valueType === "boolean" ? (
              <select
                className="ds-select"
                value={stateDraft.initialValue === "true" ? "true" : "false"}
                onChange={(e) => {
                  setStateError("");
                  setStateDraft((prev) => ({ ...prev, initialValue: e.target.value }));
                }}
              >
                <option value="false">거짓 (false)</option>
                <option value="true">참 (true)</option>
              </select>
            ) : (
              <input
                type="text"
                className="ds-input"
                style={{ width: 96 }}
                value={stateDraft.initialValue}
                onChange={(e) => {
                  setStateError("");
                  setStateDraft((prev) => ({ ...prev, initialValue: e.target.value }));
                }}
              />
            )}
          </label>
          {stateError && (
            <span role="alert" data-testid="state-var-error" style={{ fontSize: 12, color: "var(--ds-danger)", flexBasis: "100%" }}>
              {stateError}
            </span>
          )}
          <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" onClick={handleAddState}>
            변수 추가
          </button>
          <button
            type="button"
            className="ds-btn ds-btn--secondary ds-btn--sm"
            onClick={() => {
              setStateError("");
              setPopover("none");
            }}
          >
            닫기
          </button>
        </div>
      )}
    </section>
  );
}
