"use client";
import type { BuilderState, BuilderRuntimeParam, BuilderStateVariable } from "@/generated/frontend-shared/strategy/builder-types";
import { useEffect, useState } from "react";

function JsonField({ label, value, onChange, onDraftError }: { label: string; value: unknown; onChange: (v: unknown) => void; onDraftError: (error: string) => void }) {
  const [error, setError] = useState("");
  const serialized = JSON.stringify(value, null, 2);
  const [text, setText] = useState(serialized);
  useEffect(() => { setText(serialized); setError(""); }, [serialized]);
  return <label>{label}<textarea rows={3} value={text} onChange={e => setText(e.target.value)} onBlur={e => { try { onChange(JSON.parse(e.target.value)); setError(""); onDraftError(""); } catch { setError("입력 형식을 확인해 주세요."); onDraftError("매개변수·상태의 입력 형식을 확인해 주세요."); } }} />{error && <span role="alert">{error}</span>}</label>;
}
export function DefinitionEditor({ state, onChange, onDraftError }: { state: BuilderState; onChange: (s: BuilderState) => void; onDraftError: (error: string) => void }) {
  const a = state.algorithm;
  const params = (runtimeParams: BuilderRuntimeParam[]) => onChange({ ...state, algorithm: { ...a, runtimeParams } });
  const variables = (stateVariables: BuilderStateVariable[]) => onChange({ ...state, algorithm: { ...a, stateVariables } });
  return <div className="se-stack"><h2>실행 매개변수 정의</h2><p>참조는 $이름 또는 $params.이름으로 입력합니다. 실행할 때의 값은 백테스트 설정에서 바꿀 수 있습니다.</p>
    {a.runtimeParams.map((p, i) => { const update = (v: Partial<typeof p>) => params(a.runtimeParams.map((x,j) => i === j ? { ...x, ...v } : x)); return <fieldset className="se-stack" key={p.id}><legend>매개변수 {i+1}</legend>
      <div className="se-row"><label>참조 이름<input value={p.name} onChange={e => update({ name: e.target.value })} /></label><label>표시 이름<input value={p.label ?? ""} onChange={e => update({ label: e.target.value })} /></label><label>유형<select value={p.type ?? "number"} onChange={e => update({ type: e.target.value as typeof p.type })}>{[["int","정수"],["float","소수"],["number","숫자"],["string","문자열"],["boolean","참·거짓"],["select","선택 목록"]].map(([v,t]) => <option key={v} value={v}>{t}</option>)}</select></label></div>
      <label>기본값<input aria-label={`기본값 ${i+1}`} value={String(p.defaultValue ?? "")} onChange={e => { const v=e.target.value; update({ defaultValue: p.type === "boolean" ? v === "true" : ["number","int","float"].includes(p.type ?? "number") ? Number(v) : p.type === "select" && /^(true|false|-?\d+(\.\d+)?)$/.test(v) ? JSON.parse(v) : v }); }} /></label>
      <div className="se-row"><label>그룹<input value={p.groupId ?? ""} onChange={e => update({ groupId: e.target.value || undefined })} /></label>{([['min','최솟값'],['max','최댓값'],['step','증가 간격']] as const).map(([key,text]) => <label key={key}>{text}<input type="number" value={p[key] ?? ""} onChange={e => update({ [key]: e.target.value === "" ? undefined : Number(e.target.value) })} /></label>)}</div>
      {p.type === "select" && <JsonField onDraftError={onDraftError} label="선택 목록 (JSON)" value={p.options ?? []} onChange={v => { if (!Array.isArray(v)) throw new Error(); update({ options: v }); }} />}
      <button onClick={() => { params(a.runtimeParams.filter((_,j) => i !== j)); onDraftError(""); }}>매개변수 삭제</button></fieldset>; })}
    <button className="ds-btn ds-btn--secondary" onClick={() => params([...a.runtimeParams, { id: `p_${Date.now()}`, name: `param_${a.runtimeParams.length+1}`, type: "number", defaultValue: 20 }])}>매개변수 추가</button>
    <h2>상태 변수</h2>{a.stateVariables.map((v,i) => { const update = (x: Partial<typeof v>) => variables(a.stateVariables.map((p,j) => j === i ? { ...p, ...x } : p)); return <fieldset key={v.id} className="se-stack"><label>변수 이름<input value={v.name} onChange={e => update({ name: e.target.value })} /></label><label>값의 유형<select value={v.valueType} onChange={e => update({ valueType: e.target.value as typeof v.valueType })}><option value="number">숫자</option><option value="string">문자열</option><option value="boolean">참·거짓</option></select></label><JsonField onDraftError={onDraftError} label="변수의 기본값 (JSON)" value={v.initialValue} onChange={value => { if (value !== null && !["number","string","boolean"].includes(typeof value)) throw new Error(); update({ initialValue: value as typeof v.initialValue }); }} /><label>적용 범위<select value={v.scope} onChange={e => update({ scope: e.target.value as typeof v.scope })}><option value="per_symbol">종목별</option><option value="strategy">전략 전체</option></select></label><button onClick={() => { variables(a.stateVariables.filter((_,j) => j !== i)); onDraftError(""); }}>변수 삭제</button></fieldset>; })}<button className="ds-btn ds-btn--secondary" onClick={() => variables([...a.stateVariables, { id: `v_${Date.now()}`, name: `state_${a.stateVariables.length+1}`, valueType: "number", initialValue: 0, scope: "per_symbol" }])}>상태 변수 추가</button>
  </div>;
}
