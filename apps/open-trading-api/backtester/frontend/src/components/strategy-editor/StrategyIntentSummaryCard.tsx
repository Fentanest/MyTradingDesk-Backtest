"use client";

import { useMemo } from "react";
import type { BuilderState } from "@/generated/frontend-shared/strategy/builder-types";
import type { StrategyCheckResult, StrategyCheckError } from "@/types/file";
import {
  summarizeStrategyIntent,
  type IntentTarget,
} from "@/lib/strategy-editor/intent-summary";
import { wtsCompatibilityView, type WtsCompatibilityTone } from "@/lib/strategy-editor/wts-compat";
import { strategyCheckErrorSummary } from "@/components/backtest/StrategyCheckDetails";
import { StrategyCompatibilityPanel } from "./StrategyCompatibilityPanel";

const TONE_BADGE: Record<WtsCompatibilityTone, string> = {
  compatible: "ds-badge--success",
  warning: "ds-badge--warning",
  incompatible: "ds-badge--danger",
  unavailable: "ds-badge--danger",
  unknown: "ds-badge--muted",
};

function targetForPath(path: string | undefined): IntentTarget {
  if (!path) return { stage: "entry" };
  if (path.startsWith("metadata")) return { stage: "metadata" };
  if (path.startsWith("strategy.graph.entrypoints")) return { stage: "timing" };
  if (path.startsWith("strategy.graph")) return { stage: "graph" };
  if (path.startsWith("strategy.entry")) return { stage: "entry" };
  if (path.startsWith("strategy.trading")) return { stage: "trading" };
  if (path.startsWith("strategy.exit")) return { stage: "exit" };
  if (path.startsWith("risk")) return { stage: "risk" };
  if (path.startsWith("params") || path.startsWith("strategy.params") || path.startsWith("strategy.state")) {
    return { stage: "params" };
  }
  return { stage: "entry" };
}

function sameTarget(a: IntentTarget | null | undefined, b: IntentTarget): boolean {
  if (!a || a.stage !== b.stage) return false;
  if (a.conditionId || b.conditionId) return a.conditionId === b.conditionId;
  if (a.nodeId || b.nodeId) return a.nodeId === b.nodeId;
  return true;
}

export interface StrategyIntentSummaryCardProps {
  state: BuilderState;
  check: StrategyCheckResult | null;
  checking: boolean;
  activeTarget?: IntentTarget | null;
  onFocusTarget: (target: IntentTarget) => void;
  onValidate?: () => void;
  validating?: boolean;
}

/** 편집기 상단 고정 "이 전략은 이렇게 매매합니다" 카드 + 의도 점검 + 검증 상태 통합. */
export function StrategyIntentSummaryCard({
  state,
  check,
  checking,
  activeTarget,
  onFocusTarget,
  onValidate,
  validating = false,
}: StrategyIntentSummaryCardProps) {
  const summary = useMemo(() => summarizeStrategyIntent(state, check), [state, check]);
  const compatibility = wtsCompatibilityView(check, checking);
  const documentError: StrategyCheckError | undefined = check?.document?.first_error;
  const executionError: StrategyCheckError | undefined = check?.execution?.first_error;
  const errors: { key: string; label: string; text: string; target: IntentTarget }[] = [];
  if (documentError) {
    errors.push({
      key: "document",
      label: "전략 문서",
      text: strategyCheckErrorSummary(documentError, true),
      target: targetForPath(documentError.path),
    });
  }
  if (executionError && executionError.code !== documentError?.code) {
    errors.push({
      key: "execution",
      label: "실행 조건",
      text: strategyCheckErrorSummary(executionError, false),
      target: targetForPath(executionError.path),
    });
  }

  return (
    <section
      className="ds-card se-intent-card"
      aria-label="전략 의도 요약"
      data-testid="strategy-intent-summary"
    >
      <header className="se-intent-head">
        <div className="se-intent-heading">
          <span className="ds-eyebrow">실시간 자연어 매매 규칙</span>
          <h2 className="ds-prose-title">💡 이 전략은 이렇게 매매합니다</h2>
        </div>
        <div className="se-row se-intent-status">
          <span className={`ds-badge ${TONE_BADGE[compatibility.tone]}`} data-testid="strategy-intent-wts-badge">
            {compatibility.badge}
          </span>
          {checking && <span className="ds-caption" role="status">자동 검증 중…</span>}
        </div>
      </header>

      <ol className="se-intent-clauses">
        {summary.clauses.map((clause) => {
          const active = sameTarget(activeTarget, clause.target);
          return (
            <li
              key={clause.id}
              className={`se-intent-clause${active ? " is-active" : ""}`}
              data-clause={clause.id}
            >
              <span className="se-intent-step" aria-hidden="true">{clause.number}</span>
              <div className="se-intent-body">
                <button
                  type="button"
                  className="se-intent-label ds-btn ds-btn--ghost ds-btn--sm"
                  onClick={() => onFocusTarget(clause.target)}
                >
                  {clause.title}
                </button>
                <p className="se-intent-text">{clause.text}</p>
                {clause.chips.length > 0 && (
                  <div className="se-intent-chips">
                    {clause.chips.map((chip) => (
                      <button
                        key={`${clause.id}-${chip.id}-${chip.label}`}
                        type="button"
                        className={`ds-intent-chip${sameTarget(activeTarget, chip.target) ? " is-active" : ""}`}
                        data-stage={chip.target.stage}
                        data-condition-id={chip.target.conditionId}
                        data-node-id={chip.target.nodeId}
                        onClick={() => onFocusTarget(chip.target)}
                      >
                        {chip.label}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            </li>
          );
        })}
      </ol>

      {summary.warnings.length > 0 ? (
        <ul className="se-intent-warnings" aria-label="의도 점검">
          {summary.warnings.map((warning) => (
            <li
              key={warning.code}
              className={`se-intent-warning se-intent-warning--${warning.severity}`}
              data-warning-code={warning.code}
            >
              <div className="se-intent-warning-body">
                <strong>{warning.severity === "warning" ? "⚠ " : "ℹ "}{warning.title}</strong>
                <p>{warning.message}</p>
              </div>
              <button
                type="button"
                className="ds-btn ds-btn--secondary ds-btn--sm"
                onClick={() => onFocusTarget(warning.target)}
              >
                {warning.actionLabel}
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="ds-caption se-intent-ok" role="status">
          ✔ 의도 점검: 이상 없음 — 매수·매도·위험 관리 규칙이 정상 연결되어 있습니다.
        </p>
      )}

      {errors.length > 0 && (
        <div className="se-intent-errors" role="alert">
          {errors.map((item) => (
            <div key={item.key} className="se-intent-error-row">
              <p>
                <strong>{item.label}</strong> · {item.text}
              </p>
              <button
                type="button"
                className="ds-btn ds-btn--secondary ds-btn--sm"
                onClick={() => onFocusTarget(item.target)}
              >
                해당 단계로 이동
              </button>
            </div>
          ))}
        </div>
      )}

      <div className="se-intent-footer">
        <StrategyCompatibilityPanel check={check} checking={checking} />
        <div className="se-row">
          {onValidate && (
            <button
              type="button"
              className="ds-btn ds-btn--secondary ds-btn--sm"
              disabled={validating}
              onClick={onValidate}
            >
              {validating ? "확인 중…" : "저장 가능 여부 확인"}
            </button>
          )}
          <span className="ds-caption" role="status">
            {check?.document
              ? check.document.valid
                ? "전략 내용 형식이 올바릅니다. 백테스트 설정에서 실행 가능 여부를 확인합니다."
                : "전략 내용을 확인해 주세요."
              : check?.execution?.status === "unavailable"
                ? "저장 가능 여부를 확인하지 못했습니다. 연결을 확인하고 다시 시도해 주세요."
                : "아직 확인하지 않았습니다."}
          </span>
        </div>
      </div>
    </section>
  );
}
