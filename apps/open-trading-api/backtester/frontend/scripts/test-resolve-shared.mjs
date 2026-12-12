// frontend-shared/src 의 bare import(js-yaml 등)를 frontend-shared/node_modules 가 없어도
// backtester/frontend/node_modules 에서 찾게 하는 시험 전용 해석 훅.
import { registerHooks } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";

const sharedSrc = pathToFileURL(fileURLToPath(new URL("../../../frontend-shared/src/", import.meta.url))).href;
const ownParent = pathToFileURL(fileURLToPath(new URL("../package.json", import.meta.url))).href;
const bare = /^(?![./]|[a-z]+:|#)/i;

registerHooks({
  resolve(specifier, context, nextResolve) {
    try {
      return nextResolve(specifier, context);
    } catch (error) {
      if (error?.code === "ERR_MODULE_NOT_FOUND" && bare.test(specifier) && context.parentURL?.startsWith(sharedSrc)) {
        return nextResolve(specifier, { ...context, parentURL: ownParent });
      }
      throw error;
    }
  },
});
