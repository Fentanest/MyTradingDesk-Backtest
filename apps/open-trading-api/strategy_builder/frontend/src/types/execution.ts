export type ExecutionBrokerProvider = "kis" | "kiwoom" | "ls" | "toss";
export type ExecutionAccountProfile = "prod" | "paper";

export class InvalidExecutionBrokerProviderError extends Error {
  constructor(value?: string | null) {
    super(`지원하지 않는 실행 증권사 값입니다: ${String(value ?? "<empty>")}`);
    this.name = "InvalidExecutionBrokerProviderError";
  }
}

export function normalizeExecutionBrokerProvider(
  value?: string | null,
): ExecutionBrokerProvider {
  switch ((value || "").trim().toLowerCase()) {
    case "kiwoom":
      return "kiwoom";
    case "ls":
      return "ls";
    case "toss":
    case "tossinvest":
      return "toss";
    case "kis":
      return "kis";
    default:
      throw new InvalidExecutionBrokerProviderError(value);
  }
}

export function normalizeExecutionAccountProfile(
  value?: string | null,
): ExecutionAccountProfile {
  return (value || "").trim().toLowerCase() === "paper" ? "paper" : "prod";
}

export function executionBrokerLabel(
  provider: ExecutionBrokerProvider,
): string {
  switch (provider) {
    case "kiwoom":
      return "키움증권";
    case "ls":
      return "LS증권";
    case "toss":
      return "토스증권";
    default:
      return "한국투자증권";
  }
}

export function executionProfileLabel(
  profile: ExecutionAccountProfile,
): string {
  return profile === "paper" ? "모의투자계좌" : "실전투자계좌";
}
