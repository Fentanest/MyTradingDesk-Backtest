/** Extract syntax nodes from TypeScript function bodies for architecture tests. */
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const repositoryRoot = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const ts = require(resolve(
  repositoryRoot,
  "apps/open-trading-api/strategy_builder/frontend/node_modules/typescript/lib/typescript.js",
));

if (process.argv.length !== 3) {
  throw new Error("usage: node ts_ast_extract.mjs <source.ts>");
}

const filename = process.argv[2];
const source = ts.createSourceFile(
  filename,
  readFileSync(filename, "utf8"),
  ts.ScriptTarget.Latest,
  true,
  ts.ScriptKind.TS,
);
if (source.parseDiagnostics.length > 0) {
  throw new Error(source.parseDiagnostics.map((diagnostic) =>
    ts.flattenDiagnosticMessageText(diagnostic.messageText, "\n")
  ).join("\n"));
}

const functions = {};
for (const statement of source.statements) {
  if (!ts.isFunctionDeclaration(statement) || !statement.name || !statement.body) continue;
  const name = statement.name.text;
  if (Object.hasOwn(functions, name)) throw new Error(`duplicate function body: ${name}`);
  const calls = [];
  const deletes = [];
  function visit(node) {
    if (ts.isCallExpression(node)) calls.push(node.expression.getText(source));
    if (ts.isDeleteExpression(node)) deletes.push(node.expression.getText(source));
    ts.forEachChild(node, visit);
  }
  visit(statement.body);
  functions[name] = { calls, deletes };
}
process.stdout.write(JSON.stringify({ functions }) + "\n");
