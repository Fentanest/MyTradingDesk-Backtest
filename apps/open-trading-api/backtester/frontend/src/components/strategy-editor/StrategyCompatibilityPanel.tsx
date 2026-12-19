"use client";
import type { StrategyCheckResult } from "@/types/file";
import { wtsCompatibilityView, wtsIssueText, type WtsCompatibilityTone } from "@/lib/strategy-editor/wts-compat";

const badgeClass: Record<WtsCompatibilityTone, string> = {
  compatible: "ds-badge--success",
  warning: "ds-badge--warning",
  incompatible: "ds-badge--danger",
  unavailable: "ds-badge--danger",
  unknown: "ds-badge--muted",
};

/** WTS 워치봇 호환성: 한국·미국 전략 공용. 연결 실패는 숨기지 않고 그대로 표시한다. */
export function StrategyCompatibilityPanel({ check, checking }: { check: StrategyCheckResult | null; checking: boolean }) {
  const view = wtsCompatibilityView(check, checking);
  const issues = [...view.blockers.map(issue => ({ issue, kind: "차단" })), ...view.warnings.map(issue => ({ issue, kind: "안내" }))];
  return <section className="se-stack" aria-label="WTS 호환성" data-testid="wts-compatibility" data-tone={view.tone}>
    <p role="status"><span className={`ds-badge ${badgeClass[view.tone]}`}>{view.badge}</span> {view.summary}{view.signalTimeframe && <span className="ds-muted"> · 신호 주기 {view.signalTimeframe}</span>}</p>
    {issues.length > 0 && <ul>{issues.map(({ issue, kind }, index) => <li key={`${issue.code}-${issue.path}-${index}`} className="ds-compat-issue"><strong>{kind}</strong> {wtsIssueText(issue)} <details className="ds-muted"><summary>기술 정보</summary><code>{issue.code}{issue.path ? ` · ${issue.path}` : ""}</code></details></li>)}</ul>}
  </section>;
}
