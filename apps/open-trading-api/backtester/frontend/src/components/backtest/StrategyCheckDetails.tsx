import type { StrategyCheckError } from "@/types/file";

export function strategyCheckErrorSummary(error: StrategyCheckError, document: boolean): string {
  const locations: [string, string][] = [
    ["metadata.name", "전략 정보의 전략 이름"], ["metadata", "전략 정보"],
    ["strategy.graph.entrypoints", "평가 시점"], ["strategy.graph", "노드·연결"],
    ["strategy.entry", "진입 조건"], ["strategy.trading", "보유 중 조건"],
    ["strategy.exit", "청산 조건"], ["risk", "위험 관리"],
    ["params", "매개변수·상태"], ["context", "백테스트 설정"],
  ];
  const location = locations.find(([path]) => error.path === path || error.path.startsWith(`${path}.`))?.[1] ?? "전략 내용";
  switch (error.code) {
    case "LIVE_ONLY_TRIGGER":
    case "HISTORICAL_EVENT_UNSUPPORTED":
      return "평가 시점 · 실시간 사건을 사용하는 조건입니다. 봉 마감 등 과거 봉으로 확인할 수 있는 시점으로 바꿔 주세요.";
    case "HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE":
      return "펀더멘털 조건 · 과거 시점(PIT) 재무 원천이 없어 백테스트로 실행할 수 없습니다. 이 조건은 워치봇 실전 평가에서만 동작합니다. 재무 조건을 빼 주세요.";
    case "INVESTOR_FLOW_MARKET_UNSUPPORTED":
      return "투자자 수급 지표 · 외국인·기관·개인 순매수는 국내(KR) 시장 전용입니다. 미국 시장에서는 이 지표를 빼 주세요.";
    case "INVESTOR_FLOW_UNAVAILABLE": {
      const detail = error.message.replace(/^INVESTOR_FLOW_UNAVAILABLE:\s*/, "");
      return detail.includes("요청 기간") && detail.includes("확보 기간")
        ? `투자자 수급 지표 · ${detail}`
        : "투자자 수급 지표 · 선택한 종목의 한투 일별 투자자 수급 자료가 없습니다. 수급 자료를 먼저 수집해 주세요.";
    }
    case "LEAN_INVESTOR_FLOW_UNSUPPORTED":
      return "투자자 수급 지표 · 이 실행 방식에서는 지원하지 않습니다. 실행 방식에서 캔들 재생을 선택해 주세요.";
    case "DAILY_MA_PERIOD_EXCEEDED":
      return "지표의 계산 기간 · 확보된 일봉 수를 넘었습니다. 기간을 줄이거나 조회 기간을 넓혀 주세요.";
    case "CHECK_UNAVAILABLE":
      return "실행 가능 여부 확인 · 검사에 연결하지 못했습니다. 연결을 확인한 뒤 다시 시도해 주세요.";
    case "YAML_INVALID":
      return "전략 파일 · 파일 형식을 읽지 못했습니다. 들여쓰기와 입력 형식을 확인해 주세요.";
    case "SCHEMA_VERSION_UNSUPPORTED":
      return "전략 파일 · 지원하지 않는 형식 버전입니다. 편집기에서 전략을 다시 내보내 주세요.";
    case "DOCUMENT_SCHEMA_INVALID":
    case "DOCUMENT_INVALID":
      return `${location} · 필수 항목이나 입력 형식이 맞지 않습니다. 편집기에서 해당 항목을 확인해 주세요.`;
    case "INDICATOR_UNSUPPORTED":
      return `${location} · 과거 데이터로 계산할 수 없는 지표입니다. 지원하는 지표로 바꿔 주세요.`;
    case "PARAM_TYPE_MISMATCH":
    case "PARAM_REFERENCE_INVALID":
    case "PARAM_UNDEFINED":
      return "매개변수·상태 · 값의 유형이나 참조가 맞지 않습니다. 정의한 이름과 입력값을 확인해 주세요.";
    default:
      return `${location} · ${document ? "전략 내용을 읽지 못했습니다" : "현재 설정으로 과거 데이터를 시험할 수 없습니다"}. 편집기에서 해당 조건과 입력값을 확인해 주세요.`;
  }
}

export function StrategyCheckDetails({ documentError, executionError }: {
  documentError?: StrategyCheckError;
  executionError?: StrategyCheckError;
}) {
  if (!documentError && !executionError) return null;
  return <details>
    <summary>오류 상세</summary>
    <ul>{[documentError, executionError].map((error, index) => error && <li key={index}>{strategyCheckErrorSummary(error, index === 0)}</li>)}</ul>
    <details>
      <summary>기술 정보 보기</summary>
      {[documentError, executionError].map((error, index) => error && <pre key={index} style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{JSON.stringify(error, null, 2)}</pre>)}
    </details>
  </details>;
}
