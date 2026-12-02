import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import ts from "typescript";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

const source = fs.readFileSync(new URL("../../app/backtest/page.tsx", import.meta.url), "utf8");
const tree = ts.createSourceFile("page.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
let expression = "";
let confidenceInitializer = "";
function visit(node: ts.Node) {
  if (ts.isVariableDeclaration(node) && node.name.getText(tree) === "isLowConfidence") {
    confidenceInitializer = node.initializer!.getText(tree);
  }
  if (ts.isConditionalExpression(node) && node.getText(tree).includes("result.data_warnings.map")) {
    expression = node.getText(tree);
  }
  ts.forEachChild(node, visit);
}
visit(tree);
assert.ok(expression);
const compiled = ts.transpileModule(
  `const isLowConfidence = ${confidenceInitializer || "undefined"}; return (${expression});`,
  { compilerOptions: { target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.React } },
).outputText;
const renderWarning = new Function("React", "result", compiled);

for (const [kind, warning] of [
  ["unverified", "AAPL: 실행 기간의 종목 구성에 포함되었는지 확인할 수 없습니다."],
  ["read-error", "AAPL: 구성 이력 읽기 실패: read symbol-lifecycle.json: Permission denied (os error 13). 이 결과는 구성 이력을 읽지 못한 채 계산됐습니다."],
] as const) {
  test(`saved membership ${kind} warning remains visible in actual result markup`, () => {
    const result = JSON.parse(JSON.stringify({ data_warnings: [warning] }));
    const markup = renderToStaticMarkup(renderWarning(React, result));
    assert.ok(markup.includes(warning), markup);
    assert.equal(markup.includes("구성 이력 읽기 실패"), kind === "read-error");
    assert.ok(markup.includes("신뢰 낮음"), markup);
  });
}

test("ledger failure evidence alone shows a low-confidence warning and reason", () => {
  const result = { membership_evidence: [{ status: "ledger_unavailable" }] };
  const markup = renderToStaticMarkup(renderWarning(React, result));
  assert.ok(markup.includes("신뢰 낮음"), markup);
  assert.ok(markup.includes("구성 이력 읽기 실패"), markup);
  assert.equal(renderToStaticMarkup(renderWarning(React, {})), "");
});
