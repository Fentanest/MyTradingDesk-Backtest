/** contracts/strategy/semantics.md의 거부 사유 → 화면 안내. 검사·정규화는 하지 않는다. */
export interface StrategyImportError {
  message: string;
  details?: string;
}

const MESSAGES: Readonly<Record<string, string>> = {
  SCHEMA_VERSION_UNSUPPORTED: "이 파일의 형식 버전은 지원하지 않습니다. 백테스트 편집기에서 다시 내보내 주세요.",
  EXECUTION_TYPE_MISMATCH: "전략 설정값의 형식이 맞지 않습니다. 백테스트 편집기에서 설정을 확인해 주세요.",
  UNKNOWN_EXECUTION_KEY: "지원하지 않는 전략 설정이 있습니다. 백테스트 편집기에서 확인한 뒤 다시 내보내 주세요.",
  PARAM_UNDEFINED: "정의되지 않은 매개변수를 사용하고 있습니다. 백테스트 편집기에서 매개변수를 확인해 주세요.",
  PARAM_TYPE_MISMATCH: "매개변수 값의 형식이 맞지 않습니다. 백테스트 편집기에서 매개변수를 확인해 주세요.",
  PARAM_REFERENCE_INVALID: "매개변수를 참조하는 설정이 올바르지 않습니다. 백테스트 편집기에서 확인해 주세요.",
  INDICATOR_UNSUPPORTED: "지원하지 않는 지표가 있습니다. 백테스트 편집기에서 지표를 확인해 주세요.",
  OUTPUT_UNSUPPORTED: "지원하지 않는 지표 출력값이 있습니다. 백테스트 편집기에서 지표 설정을 확인해 주세요.",
  INDICATOR_PARAMETER_INVALID: "지표의 설정값이 올바르지 않습니다. 백테스트 편집기에서 지표 설정을 확인해 주세요.",
  RISK_LEGACY_KEY_REMOVED: "더 이상 지원하지 않는 위험 관리 설정이 있습니다. 백테스트 편집기에서 설정을 수정한 뒤 다시 내보내 주세요.",
  RISK_FIELD_INVALID: "위험 관리 설정값을 확인해야 합니다. 백테스트 편집기에서 값과 설정 간 조건을 확인해 주세요.",
  POSITION_SIZING_INVALID: "진입 크기(position_sizing) 설정이 올바르지 않습니다. 기준(basis)과 값(value) 또는 고정 금액(fixed_cash)을 확인해 주세요. ATR 위험 기준(atr_risk)은 값(0 초과 100 이하)·ATR 기간(atr_period)·ATR 배수(atr_multiplier)가 모두 필요하며 다른 기준과 함께 쓸 수 없습니다.",
  RISK_NODE_CONFIG_MISSING: "그래프의 위험 관리 노드에 짝이 되는 설정이 없습니다. 해당 규칙을 켜고 값을 입력했는지 확인해 주세요.",
  STATE_SEMANTICS_UNRESOLVED: "지원하지 않는 상태 저장 설정이 있습니다. 백테스트 편집기에서 확인해 주세요.",
};

/** 원래 code/path/설명은 접힌 기술 정보에 그대로 보존한다. 미매핑 코드는 공통 안내. */
export function strategyImportError(details: string): StrategyImportError {
  const code = /^([A-Z][A-Z_]+):/.exec(details)?.[1] ?? "";
  const version = /^SCHEMA_VERSION_UNSUPPORTED: version="([^"\n]+)"$/.exec(details)?.[1];
  return {
    message: version
      ? `이 파일의 형식 버전(${version})은 지원하지 않습니다. 백테스트 편집기에서 다시 내보내 주세요.`
      : MESSAGES[code] ?? "가져올 수 없는 전략입니다. 백테스트 편집기에서 확인해 주세요.",
    details,
  };
}
