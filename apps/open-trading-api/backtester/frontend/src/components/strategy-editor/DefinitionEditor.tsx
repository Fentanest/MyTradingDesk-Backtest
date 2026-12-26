"use client";
import type {
  BuilderRuntimeParam,
  BuilderState,
  BuilderStateVariable,
  BuilderRuntimeParamType,
} from "@/generated/frontend-shared/strategy/builder-types";
import type { ParamValue } from "@/generated/frontend-shared/strategy/file-types";

const TYPE_OPTIONS: [BuilderRuntimeParamType, string][] = [
  ["int", "정수"],
  ["float", "소수"],
  ["number", "숫자"],
  ["string", "문자열"],
  ["boolean", "참·거짓"],
  ["select", "선택 목록"],
];

function numericValue(raw: string): ParamValue {
  return raw === "" ? "" : Number(raw);
}

function isNumericText(raw: string): boolean {
  return /^-?\d+(\.\d+)?$/.test(raw.trim());
}

function optionValueFromInput(raw: string): ParamValue {
  if (raw === "true") return true;
  if (raw === "false") return false;
  return isNumericText(raw) ? Number(raw) : raw;
}

export function nextUnusedDefinitionName(prefix: string, existing: readonly { name: string }[]): string {
  const used = new Set(existing.map((item) => item.name));
  let index = 1;
  while (used.has(`${prefix}_${index}`)) index += 1;
  return `${prefix}_${index}`;
}

function RuntimeParameterFields({
  param,
  update,
  onDraftError,
}: {
  param: BuilderRuntimeParam;
  update: (updates: Partial<BuilderRuntimeParam>) => void;
  onDraftError: (error: string) => void;
}) {
  const type = param.type ?? "number";
  const options = param.options ?? [];
  const setOptions = (next: BuilderRuntimeParam["options"]) => {
    update({ options: next });
    onDraftError("");
  };
  const defaultValue = param.defaultValue;
  const defaultControl = (() => {
    if (type === "boolean") {
      return (
        <select
          className="ds-select"
          value={String(defaultValue === true)}
          onChange={(event) => update({ defaultValue: event.target.value === "true" })}
        >
          <option value="true">참</option>
          <option value="false">거짓</option>
        </select>
      );
    }
    if (type === "select" && options.length > 0) {
      return (
        <select
          className="ds-select"
          value={String(defaultValue ?? "")}
          onChange={(event) => {
            const raw = event.target.value;
            const found = options.find((option) => String(option.value) === raw);
            update({ defaultValue: found ? found.value : raw });
          }}
        >
          {options.some((option) => String(option.value) === String(defaultValue ?? "")) ? null : (
            <option value={String(defaultValue ?? "")}>{String(defaultValue ?? "(선택)")} (현재 값)</option>
          )}
          {options.map((option, index) => (
            <option key={`${String(option.value)}-${index}`} value={String(option.value)}>
              {option.label || String(option.value)}
            </option>
          ))}
        </select>
      );
    }
    if (["number", "int", "float"].includes(type)) {
      return (
        <input
          className="ds-input"
          type="number"
          value={typeof defaultValue === "number" || typeof defaultValue === "string" ? defaultValue : ""}
          step={type === "int" ? 1 : "any"}
          onChange={(event) => update({ defaultValue: numericValue(event.target.value) })}
        />
      );
    }
    return (
      <input
        className="ds-input"
        value={defaultValue === undefined || defaultValue === null ? "" : String(defaultValue)}
        onChange={(event) => update({ defaultValue: event.target.value })}
      />
    );
  })();

  return (
    <>
      <div className="se-row">
        <label>참조 이름<input className="ds-input" value={param.name} onChange={(event) => update({ name: event.target.value })} /></label>
        <label>표시 이름<input className="ds-input" value={param.label ?? ""} onChange={(event) => update({ label: event.target.value })} /></label>
        <label>
          유형
          <select
            className="ds-select"
            value={type}
            onChange={(event) => {
              const nextType = event.target.value as BuilderRuntimeParamType;
              update({
                type: nextType,
                ...(nextType === "boolean" ? { defaultValue: defaultValue === true || defaultValue === "true" } : {}),
                ...(nextType === "select" && !options.length ? { options: [{ value: defaultValue ?? "", label: "" }] } : {}),
              });
            }}
          >
            {TYPE_OPTIONS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </label>
      </div>
      <label>
        기본값
        {defaultControl}
      </label>
      <div className="se-row">
        <label>그룹<input className="ds-input" value={param.groupId ?? ""} onChange={(event) => update({ groupId: event.target.value || undefined })} /></label>
        {([["min", "최솟값"], ["max", "최댓값"], ["step", "증가 간격"]] as const).map(([key, text]) => (
          <label key={key}>
            {text}
            <input
              className="ds-input"
              type="number"
              value={param[key] ?? ""}
              onChange={(event) => update({ [key]: event.target.value === "" ? undefined : Number(event.target.value) })}
            />
          </label>
        ))}
      </div>
      {type === "select" && (
        <fieldset className="se-stack">
          <legend>선택 목록</legend>
          {options.length === 0 && <p className="ds-hint">아직 선택지가 없습니다. 아래에서 값을 추가하세요.</p>}
          {options.map((option, index) => (
            <div className="se-row" key={index}>
              <label>
                값
                <input
                  className="ds-input"
                  value={String(option.value ?? "")}
                  onChange={(event) => {
                    const next = [...options];
                    next[index] = { ...option, value: optionValueFromInput(event.target.value) };
                    setOptions(next);
                  }}
                />
              </label>
              <label>
                표시 이름
                <input
                  className="ds-input"
                  value={option.label ?? ""}
                  onChange={(event) => {
                    const next = [...options];
                    next[index] = { ...option, label: event.target.value };
                    setOptions(next);
                  }}
                />
              </label>
              <button
                type="button"
                className="ds-btn ds-btn--secondary ds-btn--sm"
                onClick={() => setOptions(options.filter((_, optionIndex) => optionIndex !== index))}
              >
                삭제
              </button>
            </div>
          ))}
          <div className="se-row">
            <button
              type="button"
              className="ds-btn ds-btn--secondary ds-btn--sm"
              onClick={() => setOptions([...options, { value: "", label: "" }])}
            >
              + 선택지 추가 (값/표시 이름)
            </button>
          </div>
        </fieldset>
      )}
    </>
  );
}

function StateVariableDefault({
  variable,
  update,
}: {
  variable: BuilderStateVariable;
  update: (updates: Partial<BuilderStateVariable>) => void;
}) {
  if (variable.valueType === "boolean") {
    return (
      <select
        className="ds-select"
        value={String(variable.initialValue === true)}
        onChange={(event) => update({ initialValue: event.target.value === "true" })}
      >
        <option value="true">참</option>
        <option value="false">거짓</option>
      </select>
    );
  }
  if (variable.valueType === "number") {
    return (
      <input
        className="ds-input"
        type="number"
        value={typeof variable.initialValue === "number" || typeof variable.initialValue === "string" ? variable.initialValue : ""}
        onChange={(event) => update({ initialValue: numericValue(event.target.value) })}
      />
    );
  }
  return (
    <input
      className="ds-input"
      value={variable.initialValue === undefined || variable.initialValue === null ? "" : String(variable.initialValue)}
      onChange={(event) => update({ initialValue: event.target.value })}
    />
  );
}

export function DefinitionEditor({
  state,
  onChange,
  onDraftError,
}: {
  state: BuilderState;
  onChange: (s: BuilderState) => void;
  onDraftError: (error: string) => void;
}) {
  const a = state.algorithm;
  const params = (runtimeParams: BuilderRuntimeParam[]) => onChange({ ...state, algorithm: { ...a, runtimeParams } });
  const variables = (stateVariables: BuilderStateVariable[]) => onChange({ ...state, algorithm: { ...a, stateVariables } });
  return (
    <div className="se-stack">
      <h2 className="ds-prose-title">실행 매개변수 정의</h2>
      <p className="ds-hint">참조는 $이름 또는 $params.이름으로 입력합니다. 실행할 때의 값은 백테스트 설정에서 바꿀 수 있습니다.</p>
      {a.runtimeParams.map((p, i) => {
        const update = (v: Partial<BuilderRuntimeParam>) => {
          params(a.runtimeParams.map((x, j) => (i === j ? { ...x, ...v } : x)));
          onDraftError("");
        };
        return (
          <fieldset className="se-stack" key={p.id}>
            <legend>매개변수 {i + 1}</legend>
            <RuntimeParameterFields param={p} update={update} onDraftError={onDraftError} />
            <div>
              <button
                type="button"
                className="ds-btn ds-btn--secondary ds-btn--sm"
                onClick={() => {
                  params(a.runtimeParams.filter((_, j) => j !== i));
                  onDraftError("");
                }}
              >
                매개변수 삭제
              </button>
            </div>
          </fieldset>
        );
      })}
      <div>
        <button
          className="ds-btn ds-btn--secondary"
          onClick={() => params([...a.runtimeParams, { id: `p_${Date.now()}`, name: nextUnusedDefinitionName("param", a.runtimeParams), type: "number", defaultValue: 20 }])}
        >
          매개변수 추가
        </button>
      </div>

      <h2 className="ds-prose-title">상태 변수</h2>
      {a.stateVariables.map((v, i) => {
        const update = (x: Partial<BuilderStateVariable>) => {
          variables(a.stateVariables.map((p, j) => (j === i ? { ...p, ...x } : p)));
          onDraftError("");
        };
        return (
          <fieldset key={v.id} className="se-stack">
            <legend>상태 변수 {i + 1}</legend>
            <div className="se-row">
              <label>변수 이름<input className="ds-input" value={v.name} onChange={(event) => update({ name: event.target.value })} /></label>
              <label>
                값의 유형
                <select
                  className="ds-select"
                  value={v.valueType}
                  onChange={(event) => {
                    const nextType = event.target.value as BuilderStateVariable["valueType"];
                    const nextValue = nextType === "number"
                      ? typeof v.initialValue === "number" ? v.initialValue : 0
                      : nextType === "boolean"
                        ? v.initialValue === true || v.initialValue === "true"
                        : typeof v.initialValue === "string" ? v.initialValue : String(v.initialValue ?? "");
                    update({ valueType: nextType, initialValue: nextValue });
                  }}
                >
                  <option value="number">숫자</option>
                  <option value="string">문자열</option>
                  <option value="boolean">참·거짓</option>
                </select>
              </label>
            </div>
            <label>
              기본값
              <StateVariableDefault variable={v} update={update} />
            </label>
            <div className="se-row">
              <label>
                적용 범위
                <select
                  className="ds-select"
                  value={v.scope}
                  onChange={(event) => update({ scope: event.target.value as BuilderStateVariable["scope"] })}
                >
                  <option value="per_symbol">종목별</option>
                  <option value="strategy">전략 전체</option>
                </select>
              </label>
              <button
                type="button"
                className="ds-btn ds-btn--secondary ds-btn--sm"
                onClick={() => {
                  variables(a.stateVariables.filter((_, j) => j !== i));
                  onDraftError("");
                }}
              >
                변수 삭제
              </button>
            </div>
          </fieldset>
        );
      })}
      <div>
        <button
          className="ds-btn ds-btn--secondary"
          onClick={() => variables([...a.stateVariables, { id: `v_${Date.now()}`, name: nextUnusedDefinitionName("state", a.stateVariables), valueType: "number", initialValue: 0, scope: "per_symbol" }])}
        >
          상태 변수 추가
        </button>
      </div>
    </div>
  );
}
