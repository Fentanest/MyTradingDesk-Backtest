import type { BuilderConditionGroup } from "@/generated/frontend-shared/strategy/builder-types";

export const FUNDAMENTAL_PIT_BADGE = "워치봇 실전 전용(백테스트 과거 재무 미지원)";
export const FUNDAMENTAL_PIT_NOTICE =
  "과거 시점(PIT) 재무 원천이 없어 백테스트 실행은 거절되며, WTS 워치봇 실전 평가에서만 동작합니다.";

/** True when any condition (root or nested group) compares a `fund.*` operand. */
export function groupUsesFundamental(group: BuilderConditionGroup): boolean {
  return (
    group.conditions.some((c) => c.left?.type === "fundamental" || c.right?.type === "fundamental") ||
    (group.groups ?? []).some(groupUsesFundamental)
  );
}
