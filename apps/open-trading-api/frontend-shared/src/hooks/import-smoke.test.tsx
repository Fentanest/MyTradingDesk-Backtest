import assert from "node:assert/strict";
import test from "node:test";
import * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";

test("frontend-shared .test.tsx files execute through the tsx loader", () => {
  assert.equal(
    renderToStaticMarkup(<div data-testid="shared-tsx">ok</div>),
    '<div data-testid="shared-tsx">ok</div>',
  );
});
