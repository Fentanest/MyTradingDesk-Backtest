import assert from "node:assert/strict";
import test from "node:test";
import { issueKindLabel, issueKindNote } from "./coordinate-issue-labels";

test("OBS-W23 알 수 없는 issue_kind·구 응답은 「원인 미확인」", () => {
  assert.equal(issueKindLabel("future_kind_x"), "원인 미확인");
  assert.equal(issueKindLabel(undefined), "원인 미확인");
  assert.equal(issueKindLabel("toString"), "원인 미확인");
  assert.equal(issueKindNote("future_kind_x"), null);
  assert.equal(issueKindLabel("ls_missing_outblock"), "LS 응답 블록 누락");
});
