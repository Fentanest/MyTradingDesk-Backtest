"use client";

import { useState } from "react";
import { Plus, Trash2 } from "../ui/icons";
import type {
  BuilderCondition,
  BuilderConditionGroup,
  BuilderIndicator,
  BuilderRuntimeParam,
} from "../strategy/builder-types";
import {
  addChildGroup,
  addConditionAt,
  bracketStyleForDepth,
  canAddChildGroup,
  groupKeyForPath,
  maxSubtreeDepth,
  removeChildGroup,
  removeConditionAt,
  toggleConditionNegate,
  toggleGroupLogic,
  toggleGroupNegate,
  unwrapGroup,
  updateConditionAt,
  wrapSelectedInGroup,
  type GroupPath,
} from "./boolean-brackets";
import { conditionUsesLiveOnly, formatConditionSummary } from "./token-composer";
import { TokenConditionComposer } from "./TokenConditionComposer";

interface BooleanBracketGroupProps {
  root: BuilderConditionGroup;
  path?: GroupPath;
  stage: "entry" | "trading" | "exit";
  indicators: BuilderIndicator[];
  runtimeParams: BuilderRuntimeParam[];
  showLiveOptions: boolean;
  hoveredGroupKey: string | null;
  onHoverGroup: (key: string | null) => void;
  onChangeRoot: (next: BuilderConditionGroup) => void;
  onAddIndicator: (indicator: BuilderIndicator) => void;
  onAddRuntimeParam: (param: BuilderRuntimeParam) => void;
  onNotice?: (message: string) => void;
}

function getNode(root: BuilderConditionGroup, path: GroupPath): BuilderConditionGroup {
  let node: BuilderConditionGroup = root;
  for (const idx of path) {
    node = node.groups?.[idx] ?? node;
  }
  return node;
}

function createBlankCondition(indicators: readonly BuilderIndicator[]): BuilderCondition {
  const firstInd = indicators[0];
  return {
    id: `c_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`,
    left: firstInd
      ? { type: "indicator", indicatorAlias: firstInd.alias, indicatorOutput: firstInd.output || "value" }
      : { type: "price", priceField: "close" },
    operator: "greater_than",
    right: { type: "value", value: 0 },
  };
}

export function BooleanBracketGroup({
  root,
  path = [],
  stage,
  indicators,
  runtimeParams,
  showLiveOptions,
  hoveredGroupKey,
  onHoverGroup,
  onChangeRoot,
  onAddIndicator,
  onAddRuntimeParam,
  onNotice,
}: BooleanBracketGroupProps) {
  const [editingId, setEditingId] = useState<string | null>(null);
  const [selected, setSelected] = useState<string[]>([]);

  const group = getNode(root, path);
  const depth = path.length;
  const bracket = depth > 0 ? bracketStyleForDepth(maxSubtreeDepth(group)) : null;
  const groupKey = groupKeyForPath(path);
  const isHovered = hoveredGroupKey === groupKey;
  const isEmpty = group.conditions.length === 0 && (group.groups?.length ?? 0) === 0;
  const canWrap = selected.length >= 2;
  const siblingCount = group.conditions.length + (group.groups?.length ?? 0);

  const toggleSelect = (token: string) => {
    setSelected((prev) => (prev.includes(token) ? prev.filter((item) => item !== token) : [...prev, token]));
  };

  const handleWrap = (logic: "AND" | "OR") => {
    const res = wrapSelectedInGroup(root, path, selected, logic);
    if (res.error) {
      onNotice?.(res.error);
      return;
    }
    onChangeRoot(res.group);
    setSelected([]);
  };

  const handleAddCondition = () => {
    const nextCond = createBlankCondition(indicators);
    onChangeRoot(addConditionAt(root, path, nextCond));
    setEditingId(nextCond.id);
  };

  const canEditStageAction = stage === "trading" && path.length === 0;

  return (
    <div
      className={`sfe-bracket-group ${bracket ? bracket.depthClass : ""}`}
      data-bracket-hover={isHovered ? "true" : undefined}
      onMouseEnter={(e) => {
        if (bracket) {
          e.stopPropagation();
          onHoverGroup(groupKey);
        }
      }}
      onMouseLeave={() => {
        if (bracket && hoveredGroupKey === groupKey) onHoverGroup(null);
      }}
    >
      <div className="sfe-bracket-head">
        {depth > 0 && (
          <input
            type="checkbox"
            aria-label={`${bracket?.label ?? "그룹"} 선택`}
            checked={false}
            style={{ display: "none" }}
            readOnly
          />
        )}
        {bracket && (
          <>
            <button
              type="button"
              className={`sfe-not-pill ${group.negate ? "sfe-not-pill--active" : ""}`}
              title="괄호 전체 조건 반전 (NOT)"
              onClick={() => onChangeRoot(toggleGroupNegate(root, path))}
            >
              {group.negate ? "NOT" : "not"}
            </button>
            <span className="sfe-bracket-glyph" aria-hidden="true">
              {bracket.open}
            </span>
          </>
        )}

        <button
          type="button"
          className={`sfe-logic-pill ${group.logic === "OR" ? "sfe-logic-pill--or" : "sfe-logic-pill--and"}`}
          onClick={() => onChangeRoot(toggleGroupLogic(root, path))}
          title="클릭해 AND ↔ OR 전환"
        >
          {group.logic === "AND" ? "모두 만족 (AND)" : "하나 이상 만족 (OR)"}
        </button>

        {canWrap && (
          <>
            <button type="button" className="sfe-mini-btn" onClick={() => handleWrap("AND")}>
              ( ) AND로 묶기
            </button>
            <button type="button" className="sfe-mini-btn" onClick={() => handleWrap("OR")}>
              ( ) OR로 묶기
            </button>
          </>
        )}

        {depth > 0 && (
          <>
            <button
              type="button"
              className="sfe-mini-btn"
              onClick={() => onChangeRoot(unwrapGroup(root, path))}
              title="괄호를 풀어 상위 그룹으로 합칩니다"
            >
              괄호 풀기
            </button>
            <button
              type="button"
              className="sfe-mini-btn sfe-mini-btn--danger"
              onClick={() => onChangeRoot(removeChildGroup(root, path))}
              aria-label="괄호 그룹 삭제"
            >
              <Trash2 className="ds-icon ds-icon--sm" size={12} />
            </button>
          </>
        )}
      </div>

      <div className={bracket ? "sfe-bracket-body" : ""}>
        {isEmpty && (
          <div style={{ fontSize: 12, color: "var(--ds-ink-muted)", padding: "4px 6px" }}>
            조건이 없습니다. 아래 버튼으로 조건을 추가해 주세요.
          </div>
        )}

        {group.conditions.map((cond, idx) => {
          const isEditing = editingId === cond.id;
          const selectToken = `cond:${cond.id}`;
          const liveFlag = conditionUsesLiveOnly(cond);
          return (
            <div key={cond.id} className="sfe-cond-row">
              {idx > 0 && (
                <div className="sfe-join-row">
                  <button
                    type="button"
                    className={`sfe-logic-pill ${group.logic === "OR" ? "sfe-logic-pill--or" : "sfe-logic-pill--and"}`}
                    onClick={() => onChangeRoot(toggleGroupLogic(root, path))}
                  >
                    {group.logic}
                  </button>
                </div>
              )}
              <div className={`sfe-cond-chip-bar ${isEditing ? "sfe-cond-chip-bar--editing" : ""}`}>
                {siblingCount >= 2 && (
                  <input
                    type="checkbox"
                    aria-label="괄호로 묶을 조건 선택"
                    checked={selected.includes(selectToken)}
                    onChange={() => toggleSelect(selectToken)}
                  />
                )}
                <button
                  type="button"
                  className={`sfe-not-pill ${cond.negate ? "sfe-not-pill--active" : ""}`}
                  title="조건 반전 (NOT)"
                  onClick={() => onChangeRoot(toggleConditionNegate(root, path, cond.id))}
                >
                  {cond.negate ? "NOT" : "not"}
                </button>
                <button
                  type="button"
                  className="sfe-cond-label"
                  onClick={() => setEditingId(isEditing ? null : cond.id)}
                >
                  <span>{formatConditionSummary(cond, indicators, runtimeParams)}</span>
                  {liveFlag && <span className="sfe-live-badge">실전 전용</span>}
                  {cond.stageAction && cond.stageAction.type !== "none" && (
                    <span className="sfe-branch-pill sfe-branch-pill--no">
                      {cond.stageAction.type === "scale_in" ? "추가매수" : "분할매도"} {cond.stageAction.value}
                    </span>
                  )}
                </button>
                <button
                  type="button"
                  className="sfe-mini-btn sfe-mini-btn--danger"
                  aria-label="조건 삭제"
                  onClick={() => {
                    if (editingId === cond.id) setEditingId(null);
                    onChangeRoot(removeConditionAt(root, path, cond.id));
                  }}
                >
                  <Trash2 className="ds-icon ds-icon--sm" size={12} />
                </button>
              </div>
              {isEditing && (
                <TokenConditionComposer
                  condition={cond}
                  stage={stage}
                  canEditStageAction={canEditStageAction}
                  indicators={indicators}
                  runtimeParams={runtimeParams}
                  showLiveOptions={showLiveOptions}
                  onUpdate={(updates) => onChangeRoot(updateConditionAt(root, path, cond.id, updates))}
                  onAddIndicator={onAddIndicator}
                  onAddRuntimeParam={onAddRuntimeParam}
                  onClose={() => setEditingId(null)}
                />
              )}
            </div>
          );
        })}

        {(group.groups ?? []).map((_child, childIdx) => {
          const childPath = [...path, childIdx];
          const selectToken = `grp:${childIdx}`;
          const showJoin = group.conditions.length > 0 || childIdx > 0;
          return (
            <div key={childPath.join(".")} className="sfe-cond-row">
              {showJoin && (
                <div className="sfe-join-row">
                  <button
                    type="button"
                    className={`sfe-logic-pill ${group.logic === "OR" ? "sfe-logic-pill--or" : "sfe-logic-pill--and"}`}
                    onClick={() => onChangeRoot(toggleGroupLogic(root, path))}
                  >
                    {group.logic}
                  </button>
                  {siblingCount >= 2 && (
                    <label style={{ display: "inline-flex", alignItems: "center", gap: 4, fontSize: 11, color: "var(--ds-ink-muted)" }}>
                      <input
                        type="checkbox"
                        checked={selected.includes(selectToken)}
                        onChange={() => toggleSelect(selectToken)}
                      />
                      묶기 선택
                    </label>
                  )}
                </div>
              )}
              <BooleanBracketGroup
                root={root}
                path={childPath}
                stage={stage}
                indicators={indicators}
                runtimeParams={runtimeParams}
                showLiveOptions={showLiveOptions}
                hoveredGroupKey={hoveredGroupKey}
                onHoverGroup={onHoverGroup}
                onChangeRoot={onChangeRoot}
                onAddIndicator={onAddIndicator}
                onAddRuntimeParam={onAddRuntimeParam}
                onNotice={onNotice}
              />
            </div>
          );
        })}

        <div className="sfe-join-row" style={{ marginTop: 4 }}>
          <button type="button" className="sfe-mini-btn" onClick={handleAddCondition}>
            <Plus className="ds-icon ds-icon--sm" size={11} /> 조건 추가
          </button>
          {canAddChildGroup(path) && (
            <button
              type="button"
              className="sfe-mini-btn"
              onClick={() => onChangeRoot(addChildGroup(root, path))}
            >
              <Plus className="ds-icon ds-icon--sm" size={11} /> 괄호 그룹 ( )
            </button>
          )}
        </div>
      </div>

      {bracket && (
        <div className="sfe-bracket-foot">
          <span className="sfe-bracket-glyph" aria-hidden="true">
            {bracket.close}
          </span>
        </div>
      )}
    </div>
  );
}
