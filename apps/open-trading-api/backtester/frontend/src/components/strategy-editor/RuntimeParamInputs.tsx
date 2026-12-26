"use client";
import type { BuilderRuntimeParam } from "@/generated/frontend-shared/strategy/builder-types";

const PARAM_LABELS: Record<string, string> = {
  fast_period: "단기 이동평균 기간",
  slow_period: "장기 이동평균 기간",
  period: "기간",
  k_period: "K 기간",
  d_period: "D 기간",
  rsi_period: "RSI 기간",
  atr_period: "ATR 기간",
  atr_long_period: "장기 ATR 기간",
  lookback_bars: "조회 기간 (봉)",
  fast: "단기 기간",
  slow: "장기 기간",
  signal: "시그널 기간",
  min_score: "최소 점수",
  threshold_ratio: "기준 비율",
};

/** 표시 전용 라벨. 파라미터 키(p.name)와 제출 값은 그대로 유지한다. */
export function runtimeParamLabel(param: Pick<BuilderRuntimeParam, "name" | "label" | "title" | "description">): string {
  const friendly = PARAM_LABELS[param.name] ?? param.label ?? param.title ?? param.description ?? param.name;
  return friendly || param.name;
}

export function RuntimeParamInputs({
  params,
  values,
  onChange,
  description = "이번 실행에만 적용하며 전략 정의는 바뀌지 않습니다. 선택 목록에 없는 값도 입력할 수 있습니다.",
}: {
  params: BuilderRuntimeParam[];
  values: Record<string, number | string | boolean>;
  onChange: (name: string, value: number | string | boolean) => void;
  description?: string;
}) {
  return <div className="ds-card ds-stack"><h3 className="ds-prose-title">실행 매개변수</h3><p className="ds-caption">{description}</p>{params.map(p => {
    const value = values[p.name] ?? p.defaultValue ?? "";
    return <label className="ds-field" key={p.name}><span className="ds-label">{runtimeParamLabel(p)}</span>
      {p.type === "boolean" ? <select className="ds-select" value={String(value)} onChange={e => onChange(p.name, e.target.value === "true")}><option value="true">참</option><option value="false">거짓</option></select>
      : <><input className="ds-input" list={p.options ? `run-param-${p.name}` : undefined} type={["int","float","number"].includes(p.type ?? "number") ? "number" : "text"} value={String(value)} min={p.min} max={p.max} step={p.step ?? (p.type === "int" ? 1 : "any")} onChange={e => { const raw=e.target.value; const option=p.options?.find(o => String(o.value) === raw); onChange(p.name, option ? option.value as number | string | boolean : ["int","float","number"].includes(p.type ?? "number") ? Number(raw) : raw); }} />{p.options && <datalist id={`run-param-${p.name}`}>{p.options.map((o,i) => <option key={i} value={String(o.value)}>{o.label}</option>)}</datalist>}</>}
    </label>;
  })}</div>;
}
