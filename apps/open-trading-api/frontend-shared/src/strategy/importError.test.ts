import assert from "node:assert/strict";
import test from "node:test";
import { strategyImportError } from "./importError";

test("지원 불가 버전은 버전과 다시 내보내기 안내, 원래 오류를 보존한다", () => {
  const details = 'SCHEMA_VERSION_UNSUPPORTED: version="9.0"';
  assert.deepEqual(strategyImportError(details), {
    message: "이 파일의 형식 버전(9.0)은 지원하지 않습니다. 백테스트 편집기에서 다시 내보내 주세요.",
    details,
  });
});

test("위험 관리 오류는 안내와 전체 code/path를 함께 보존한다", () => {
  const details = "RISK_FIELD_INVALID: risk.profit_protect.protect_profit_pct";
  const result = strategyImportError(details);
  assert.match(result.message, /위험 관리.*백테스트 편집기/);
  assert.equal(result.details, details);
});

test("미매핑 사유는 공통 안내를 쓰고 여러 줄 기술 정보를 바꾸지 않는다", () => {
  const details = "TIMEFRAME_UNSUPPORTED: strategy.indicators[0].timeframe=\"2w\"\n원문 설명";
  assert.deepEqual(strategyImportError(details), {
    message: "가져올 수 없는 전략입니다. 백테스트 편집기에서 확인해 주세요.",
    details,
  });
});
