/** Human messages belong to the server; code-only rejections get a local label. */
const errorLabels: Record<string, string> = {
  DAILY_MA_PERIOD_EXCEEDED: "일봉 이동평균 기간은 240 이하여야 합니다.",
  COST_INPUT_INVALID: "수수료·세금·슬리피지 입력값을 확인해 주세요.",
  RISK_POLICY_UNRESOLVED: "위험 관리 정책의 설정 조합을 확인해 주세요.",
  SERIES_TARGET_UNSUPPORTED: "지원하지 않는 데이터 계열입니다.",
  SERIES_INPUT_UNAVAILABLE: "전략 실행에 필요한 저장 데이터가 없습니다.",
  INDICATOR_PARAMETER_INVALID: "지표의 설정값을 확인해 주세요.",
  RISK_LEGACY_KEY_REMOVED: "더 이상 지원하지 않는 위험 관리 설정이 있습니다.",
  RISK_FIELD_INVALID: "위험 관리 설정값을 확인해 주세요.",
  UNKNOWN_EXECUTION_KEY: "지원하지 않는 실행 설정이 있습니다.",
  SCHEMA_VERSION_UNSUPPORTED: "지원하지 않는 전략 파일 버전입니다.",
  EXECUTION_TYPE_MISMATCH: "전략 설정값의 자료형을 확인해 주세요.",
  PARAM_UNDEFINED: "정의되지 않은 설정값을 참조하고 있습니다.",
  PARAM_TYPE_MISMATCH: "설정값의 자료형을 확인해 주세요.",
  PARAM_REFERENCE_INVALID: "설정값 참조를 확인해 주세요.",
  INDICATOR_UNSUPPORTED: "지원하지 않는 지표입니다.",
  OUTPUT_UNSUPPORTED: "지원하지 않는 지표 출력입니다.",
  HISTORICAL_FORMING_UNSUPPORTED: "백테스트에는 완성된 봉만 사용할 수 있습니다.",
};

export function userMessage(cause: unknown, fallback: string): string {
  const record = cause && typeof cause === "object" ? cause as Record<string, unknown> : undefined;
  const payload = record?.payload && typeof record.payload === "object"
    ? record.payload as Record<string, unknown> : record;
  const message = payload?.message ?? record?.message ?? cause;
  if (typeof message === "string" && /[가-힣]/.test(message)) return message;
  const code = payload?.error_code;
  if (typeof code === "string" && errorLabels[code]) return errorLabels[code];
  return fallback;
}
