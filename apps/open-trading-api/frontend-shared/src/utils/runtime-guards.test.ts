import assert from "node:assert/strict";
import test from "node:test";

import {
  SHA256_HEX_RE,
  hasKeys,
  isFiniteNumber,
  isIsoWithZone,
  isNonEmptyString,
  isNullableIsoWithZone,
  isNullableString,
  isOneOf,
  isPlainObject,
  isSafeNonNegInt,
  isSha256Hex,
} from "./runtime-guards";

test("isPlainObject rejects null, arrays and primitives", () => {
  assert.equal(isPlainObject({}), true);
  assert.equal(isPlainObject({ a: 1 }), true);
  assert.equal(isPlainObject(null), false);
  assert.equal(isPlainObject([]), false);
  assert.equal(isPlainObject("x"), false);
  assert.equal(isPlainObject(3), false);
});

test("string, number and integer guards preserve boundary behavior", () => {
  assert.equal(isNonEmptyString("a"), true);
  assert.equal(isNonEmptyString(""), false);
  assert.equal(isNonEmptyString(1), false);
  assert.equal(isFiniteNumber(0), true);
  assert.equal(isFiniteNumber(NaN), false);
  assert.equal(isFiniteNumber(Infinity), false);
  assert.equal(isFiniteNumber("1"), false);
  assert.equal(isSafeNonNegInt(0), true);
  assert.equal(isSafeNonNegInt(1.5), false);
  assert.equal(isSafeNonNegInt(-1), false);
  assert.equal(isSafeNonNegInt(Number.MAX_SAFE_INTEGER + 1), false);
});

test("hash and ISO zone guards enforce protocol shapes", () => {
  const digest = "a".repeat(64);
  assert.equal(SHA256_HEX_RE.test(digest), true);
  assert.equal(isSha256Hex(digest), true);
  assert.equal(isSha256Hex(digest, "coord1:"), false);
  assert.equal(isSha256Hex(`coord1:${digest}`, "coord1:"), true);
  assert.equal(isSha256Hex("A".repeat(64)), false);
  assert.equal(isIsoWithZone("2026-10-26T03:14:31Z"), true);
  assert.equal(isIsoWithZone("2026-10-26T03:14:31+09:00"), true);
  assert.equal(isIsoWithZone("2026-10-26T03:14:31"), false);
  assert.equal(isIsoWithZone("not-a-dateZ"), false);
  assert.equal(isNullableIsoWithZone(null), true);
  assert.equal(isNullableIsoWithZone("2026-10-26T03:14:31"), false);
  assert.equal(isNullableString(null), true);
  assert.equal(isNullableString(1), false);
});

test("isOneOf and hasKeys narrow without coercing", () => {
  const allowed = ["a", "b"] as const;
  assert.equal(isOneOf("a", allowed), true);
  assert.equal(isOneOf("c", allowed), false);
  assert.equal(isOneOf(1, allowed), false);
  assert.equal(hasKeys({ a: 1, b: 2 }, ["a", "b"]), true);
  assert.equal(hasKeys({ a: 1 }, ["a", "b"]), false);
  assert.equal(hasKeys(Object.create({ a: 1 }), ["a"]), false);
});
