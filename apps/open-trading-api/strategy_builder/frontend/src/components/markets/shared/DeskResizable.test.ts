import assert from "node:assert/strict";
import test from "node:test";

import { appliedResizableHeight } from "./DeskResizable";

test("N13 U4 저장 선호값보다 콘텐츠 최소 높이만 적용값을 올린다", () => {
  assert.equal(appliedResizableHeight(200, 438), 438);
  assert.equal(appliedResizableHeight(420, 438), 438);
  assert.equal(appliedResizableHeight(600, 438), 600);
  assert.equal(appliedResizableHeight(600, 0), 600);
});
