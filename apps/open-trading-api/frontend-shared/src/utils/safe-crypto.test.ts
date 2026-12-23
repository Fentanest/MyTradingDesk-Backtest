import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import {
  safeRandomUUID,
  sha256Bytes,
  sha256Hex,
  sha256PureBytes,
} from "./safe-crypto";

const V4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

async function withCrypto(value: unknown, run: () => void | Promise<void>) {
  const descriptor = Object.getOwnPropertyDescriptor(globalThis, "crypto");
  Object.defineProperty(globalThis, "crypto", {
    value,
    configurable: true,
    writable: true,
  });
  try {
    await run();
  } finally {
    if (descriptor) Object.defineProperty(globalThis, "crypto", descriptor);
    else delete (globalThis as { crypto?: unknown }).crypto;
  }
}

function hex(bytes: Uint8Array): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

test("safeRandomUUID 는 getRandomValues 만 있어도 RFC 4122 v4 UUID 를 중복 없이 만든다", async () => {
  let counter = 0;
  await withCrypto(
    {
      getRandomValues: (bytes: Uint8Array) => {
        for (let i = 0; i < bytes.length; i += 1) {
          counter += 1;
          bytes[i] = (counter * 31 + i * 17 + Math.floor(Math.random() * 256)) & 0xff;
        }
        return bytes;
      },
    },
    () => {
      const seen = new Set<string>();
      for (let i = 0; i < 100; i += 1) {
        const id = safeRandomUUID();
        assert.match(id, V4);
        seen.add(id);
      }
      assert.equal(seen.size, 100);
    },
  );
});

test("safeRandomUUID 는 crypto 자체가 없어도 RFC 4122 v4 UUID 를 만든다", async () => {
  await withCrypto(undefined, () => {
    const seen = new Set<string>();
    for (let i = 0; i < 100; i += 1) {
      const id = safeRandomUUID();
      assert.match(id, V4);
      seen.add(id);
    }
    assert.equal(seen.size, 100);
  });
});

test("sha256 구현은 node:crypto 와 패딩 경계·UTF-8 한글 입력에서 일치한다", async () => {
  const lengths = [0, 1, 55, 56, 63, 64, 65, 128];
  for (const length of lengths) {
    const input = Uint8Array.from({ length }, (_, index) => (index * 37 + 11) & 0xff);
    const expected = createHash("sha256").update(Buffer.from(input)).digest("hex");
    assert.equal(hex(sha256PureBytes(input)), expected, `pure len=${length}`);
    assert.equal(hex(await sha256Bytes(input)), expected, `bytes len=${length}`);
    assert.equal(await sha256Hex(input), expected, `hex len=${length}`);
  }

  const text = "한글 입력 테스트 — 삼성전자 005930 🚀\n";
  const expectedText = createHash("sha256").update(text, "utf8").digest("hex");
  assert.equal(await sha256Hex(text), expectedText);
  assert.equal(hex(await sha256Bytes(text)), expectedText);
  assert.equal(
    hex(sha256PureBytes(new TextEncoder().encode(text))),
    expectedText,
    "UTF-8 바이트와 문자열 해시가 같아야 한다",
  );
});

test("crypto.subtle = undefined (LAN HTTP) 에서도 sha256Bytes 가 pure 구현으로 일치한다", async () => {
  await withCrypto({ getRandomValues: (bytes: Uint8Array) => bytes }, async () => {
    for (const text of ["", "abc", "한글 LAN HTTP 해시", "x".repeat(128)]) {
      const expected = createHash("sha256").update(text, "utf8").digest("hex");
      assert.equal(await sha256Hex(text), expected);
      assert.equal(hex(await sha256Bytes(text)), expected);
    }
  });
});
