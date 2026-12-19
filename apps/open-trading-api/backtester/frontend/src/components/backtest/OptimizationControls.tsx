"use client";

import { useState } from "react";
import {
  buildParameterGrid, countCandidates, generateRange, MAX_GRID_CANDIDATES,
  OPTIMIZATION_OBJECTIVES, RISK_GRID_OPTIONS, type WalkForwardDraft,
} from "@/lib/api/backtest-optimization";
import type { OptimizationObjective } from "@/types/backtest";

type Drafts = Record<string, string | Array<number | string | boolean>>;

interface Props {
  /** 전략 설정(`strategy.params`) 이름과 화면 표시 이름. */
  params: Array<{ name: string; label: string }>;
  drafts: Drafts;
  onDraftsChange: (next: Drafts) => void;
  objective: OptimizationObjective;
  onObjectiveChange: (next: OptimizationObjective) => void;
  walk: WalkForwardDraft;
  onWalkChange: (next: WalkForwardDraft) => void;
}

function draftText(draft: Drafts[string] | undefined): string {
  return Array.isArray(draft) ? draft.join(", ") : draft ?? "";
}

function GridRow({ label, value, onChange, onRemove }: {
  label: string; value: string; onChange: (next: string) => void; onRemove?: () => void;
}) {
  const [range, setRange] = useState({ min: "", max: "", step: "" });
  const [rangeError, setRangeError] = useState<string | null>(null);
  const fill = () => {
    const made = generateRange(Number(range.min), Number(range.max), Number(range.step));
    if ("error" in made) { setRangeError(made.error); return; }
    setRangeError(null);
    onChange(made.values.join(", "));
  };
  return (
    <div className="ds-field" data-testid="optimization-grid-row">
      <span className="ds-caption">{label} 탐색 후보</span>
      <input className="ds-input" aria-label={`${label} 탐색 후보`} placeholder="예: 10, 20, 30" value={value} onChange={event => onChange(event.target.value)} />
      <div style={{ display: "flex", gap: 4, flexWrap: "wrap", alignItems: "center" }}>
        <input className="ds-input ds-num" style={{ width: 72 }} aria-label={`${label} 최솟값`} placeholder="최솟값" value={range.min} onChange={e => setRange({ ...range, min: e.target.value })} />
        <input className="ds-input ds-num" style={{ width: 72 }} aria-label={`${label} 최댓값`} placeholder="최댓값" value={range.max} onChange={e => setRange({ ...range, max: e.target.value })} />
        <input className="ds-input ds-num" style={{ width: 72 }} aria-label={`${label} 간격`} placeholder="간격" value={range.step} onChange={e => setRange({ ...range, step: e.target.value })} />
        <button type="button" className="ds-btn ds-btn--secondary" onClick={fill}>범위로 채우기</button>
        {onRemove ? <button type="button" className="ds-btn ds-btn--secondary" onClick={onRemove}>제거</button> : null}
      </div>
      {rangeError ? <p className="ds-hint" role="alert">{rangeError}</p> : null}
    </div>
  );
}

export function OptimizationControls({ params, drafts, onDraftsChange, objective, onObjectiveChange, walk, onWalkChange }: Props) {
  const setDraft = (key: string, text: string) => {
    const next = { ...drafts };
    if (text.trim()) next[key] = text; else delete next[key];
    onDraftsChange(next);
  };
  const removeDraft = (key: string) => {
    const next = { ...drafts };
    delete next[key];
    onDraftsChange(next);
  };
  const activeRisk = RISK_GRID_OPTIONS.filter(option => option.key in drafts);
  const addableRisk = RISK_GRID_OPTIONS.filter(option => !(option.key in drafts));
  let count: number | null = null;
  try { count = countCandidates(buildParameterGrid(drafts)); } catch { count = null; }
  return (
    <>
      {params.map(({ name, label }) => (
        <GridRow key={name} label={label} value={draftText(drafts[name])} onChange={text => setDraft(name, text)} />
      ))}
      {activeRisk.map(option => (
        <GridRow key={option.key} label={option.label} value={draftText(drafts[option.key])}
          onChange={text => onDraftsChange({ ...drafts, [option.key]: text })} onRemove={() => removeDraft(option.key)} />
      ))}
      {addableRisk.length ? (
        <label className="ds-field">
          <span className="ds-caption">위험 관리 항목 탐색 추가</span>
          <select className="ds-input" aria-label="위험 관리 탐색 항목 추가" value="" onChange={event => { if (event.target.value) onDraftsChange({ ...drafts, [event.target.value]: " " }); }}>
            <option value="">항목 선택</option>
            {addableRisk.map(option => <option key={option.key} value={option.key}>{option.label}</option>)}
          </select>
        </label>
      ) : null}
      <p className="ds-hint">
        비교할 숫자를 쉼표로 구분하거나 범위로 채우세요. 빈칸은 현재 설정을 사용합니다.
        {count !== null && count > 1 ? ` 조합 ${count}개${count > MAX_GRID_CANDIDATES ? ` — 최대 ${MAX_GRID_CANDIDATES}개를 넘어 실행할 수 없습니다.` : "."}` : ""}
      </p>
      <label className="ds-field">
        <span className="ds-caption">최적화 목적함수</span>
        <select className="ds-input" aria-label="최적화 목적함수" value={objective} onChange={event => onObjectiveChange(event.target.value as OptimizationObjective)}>
          {OPTIMIZATION_OBJECTIVES.map(option => <option key={option.value} value={option.value}>{option.label}</option>)}
        </select>
      </label>
      <label className="ds-field">
        <span className="ds-caption">워크포워드 검증</span>
        <select className="ds-input" aria-label="워크포워드 방식" value={walk.mode} onChange={event => onWalkChange({ ...walk, mode: event.target.value as WalkForwardDraft["mode"] })}>
          <option value="off">사용 안 함</option>
          <option value="rolling">롤링 (학습 구간 길이 고정)</option>
          <option value="anchored">앵커드 (학습 구간 확장)</option>
        </select>
      </label>
      {walk.mode !== "off" ? (
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <label className="ds-field">
            <span className="ds-caption">폴드 수 (2~10)</span>
            <input type="number" min="2" max="10" className="ds-input ds-num" aria-label="워크포워드 폴드 수" value={walk.folds} onChange={event => onWalkChange({ ...walk, folds: Number(event.target.value) })} />
          </label>
          <label className="ds-field">
            <span className="ds-caption">폴드 검증 구간 비율 % (10~50, 전체 기간 대비)</span>
            <input type="number" min="10" max="50" className="ds-input ds-num" aria-label="워크포워드 검증 구간 비율" value={walk.oosRatioPct} onChange={event => onWalkChange({ ...walk, oosRatioPct: Number(event.target.value) })} />
          </label>
        </div>
      ) : null}
    </>
  );
}
