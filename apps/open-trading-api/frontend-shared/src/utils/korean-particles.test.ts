import assert from "node:assert/strict";
import test from "node:test";
import {
  attachObjectParticle,
  attachSubjectParticle,
  hasBatchim,
} from "./korean-particles";

test("hasBatchim 은 한글·숫자·영문 끝글자와 끝 공백/괄호를 처리한다", () => {
  assert.equal(hasBatchim("종가"), false);
  assert.equal(hasBatchim("5일선"), true);
  assert.equal(hasBatchim("005930"), true);
  assert.equal(hasBatchim("005930 "), true);
  assert.equal(hasBatchim("삼성전자 (005930)"), true);
  assert.equal(hasBatchim("종가 (현재가)"), false);
  assert.equal(hasBatchim("2459"), false);
  assert.equal(hasBatchim("MACD"), false);
  assert.equal(hasBatchim("MACD.signal"), true);
  assert.equal(hasBatchim("RSI"), false);
  assert.equal(hasBatchim("MACD (지표)"), false);
  assert.equal(hasBatchim(""), false);
});

test("조사 선택은 한글·숫자·영문·괄호/공백 케이스를 정확히 따른다", () => {
  assert.equal(attachObjectParticle("005930"), "005930을");
  assert.equal(attachSubjectParticle("005930"), "005930이");
  assert.equal(attachSubjectParticle("MACD"), "MACD가");
  assert.equal(attachObjectParticle("MACD.signal"), "MACD.signal을");
  assert.equal(attachSubjectParticle("종가"), "종가가");
  assert.equal(attachSubjectParticle("5일선"), "5일선이");
  assert.equal(attachObjectParticle("20일선"), "20일선을");
  assert.equal(attachObjectParticle("2"), "2를");
  assert.equal(attachSubjectParticle("5"), "5가");
  assert.equal(attachObjectParticle("005930 "), "005930 을");
  assert.equal(attachSubjectParticle("종가 (현재가)"), "종가 (현재가)가");
  assert.equal(attachObjectParticle("MACD(지표)"), "MACD(지표)를");
});
