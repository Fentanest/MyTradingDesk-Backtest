import type { StrategyCheckResult, WtsCompatibilityIssue } from "@/types/file";

export type WtsCompatibilityTone = "compatible" | "warning" | "incompatible" | "unavailable" | "unknown";
export interface WtsCompatibilityView {
  tone: WtsCompatibilityTone;
  badge: string;
  summary: string;
  signalTimeframe?: string;
  blockers: WtsCompatibilityIssue[];
  warnings: WtsCompatibilityIssue[];
}

const none: WtsCompatibilityIssue[] = [];
const ISSUE_TEXT: Record<string, string> = {
  WTS_SIGNAL_TIMEFRAME_UNSPECIFIED: "신호 주기 미지정 — 기본값(일봉)으로 판정합니다. 워치봇에서 신호 주기를 지정하세요.",
};
/** 사용자에게 보여 줄 한국어 설명. 원문 code/path 는 보조 기술 정보로만 남긴다. */
export function wtsIssueText(issue: WtsCompatibilityIssue): string {
  return ISSUE_TEXT[issue.code] ?? issue.message;
}

/** What the editor shows for one check result. An unreachable check is never presented as compatible. */
export function wtsCompatibilityView(check: StrategyCheckResult | null, checking: boolean): WtsCompatibilityView {
  if (!check) return { tone: "unknown", badge: checking ? "확인 중" : "미확인", summary: checking ? "WTS 호환성을 확인하고 있습니다…" : "아직 WTS 호환성을 확인하지 않았습니다.", blockers: none, warnings: none };
  if (!check.document) return { tone: "unavailable", badge: "확인 실패", summary: "WTS 호환성을 확인하지 못했습니다. 연결을 확인하고 다시 시도해 주세요.", blockers: none, warnings: none };
  if (!check.document.valid) return { tone: "unknown", badge: "판정 불가", summary: "전략 내용이 올바르지 않아 WTS 호환성을 판정하지 못했습니다. 오류 상세를 먼저 확인해 주세요.", blockers: none, warnings: none };
  const wts = check.wts_compatibility;
  if (!wts) return { tone: "unavailable", badge: "확인 실패", summary: "서버가 WTS 호환성 결과를 돌려주지 않았습니다. 서버 버전을 확인해 주세요.", blockers: none, warnings: none };
  const base = { signalTimeframe: wts.signal_timeframe, blockers: wts.blockers ?? none, warnings: wts.warnings ?? none };
  if (wts.status === "incompatible") return { ...base, tone: "incompatible", badge: "WTS 워치봇 차단", summary: `이 전략은 WTS 워치봇에서 저장·시작할 수 없습니다 (${base.blockers.length}건). 백테스트는 가능해도 실거래 환경에서는 차단됩니다.` };
  if (wts.status === "warning") return { ...base, tone: "warning", badge: "주의", summary: "WTS 워치봇에서 사용할 수 있지만 확인할 안내가 있습니다." };
  return { ...base, tone: "compatible", badge: "WTS 호환", summary: "WTS 워치봇 사전 검사를 통과했습니다." };
}
