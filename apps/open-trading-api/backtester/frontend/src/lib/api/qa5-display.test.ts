import assert from "node:assert/strict";
import test from "node:test";
import { strategyText } from "../display";
import { coordinateStateLabel } from "./ingestion-observability";

test("QA5 saved template descriptions use user language and keep statistical terms", () => {
  assert.equal(strategyText("청산하는 다시계열 최소 표본. LEAN/Rust 교차검증용."), "청산하는 전략입니다.");
  assert.equal(strategyText("추가매수하는 stage builder 샘플"), "추가매수하는 전략");
  assert.equal(strategyText("검증 구간 30%"), "검증 구간 30%");
  assert.equal(coordinateStateLabel("certified"), "자료 확인 완료");
  assert.equal(coordinateStateLabel("calendar_proof_unlinked"), "거래일 달력을 확인하지 못했습니다.");
});
