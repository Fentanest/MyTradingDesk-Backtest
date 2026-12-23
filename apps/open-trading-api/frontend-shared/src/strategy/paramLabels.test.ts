import assert from "node:assert/strict";
import test from "node:test";
import { PARAM_LABELS_KO, humanizeParamName, paramLabelKo } from "./paramLabels";

test("오역 3건(volume_factor·sigma·offset)과 other_side_* 라벨을 교정한다", () => {
  assert.deepEqual(PARAM_LABELS_KO.volume_factor, {
    label: "평활 계수 (v-factor)",
    hint: "T3 이동평균 반응 속도 계수 (0~1, 기본 0.7)",
  });
  assert.deepEqual(PARAM_LABELS_KO.sigma, {
    label: "가우시안 폭 (σ)",
    hint: "ALMA 가우시안 가중치 분포 폭 (기본 6)",
  });
  assert.deepEqual(PARAM_LABELS_KO.offset, {
    label: "가중 중심 (offset)",
    hint: "ALMA 최근값 치우침 정도 (0~1, 기본 0.85)",
  });
  assert.deepEqual(PARAM_LABELS_KO.other_side_mode, {
    label: "반대편 극값 기준",
    hint: "고점·저점 반대편 밴드 계산 방식",
  });
  assert.deepEqual(PARAM_LABELS_KO.other_side_ratio, {
    label: "반대편 극값 비율",
    hint: "반대편 고저점 대비 비율",
  });
  assert.deepEqual(PARAM_LABELS_KO.other_side_percent, {
    label: "반대편 극값 퍼센트",
    hint: "반대편 고저점 대비 퍼센트(%)",
  });
  for (const key of ["other_side_mode", "other_side_ratio", "other_side_percent"] as const) {
    assert.doesNotMatch(PARAM_LABELS_KO[key].hint ?? "", /호가/);
  }
});

test("누락 4키(source·smooth_k·fast_period·slow_period)와 폴백을 제공한다", () => {
  assert.equal(PARAM_LABELS_KO.source.label, "기준 가격");
  assert.equal(PARAM_LABELS_KO.smooth_k.label, "%K 평활 기간");
  assert.equal(PARAM_LABELS_KO.fast_period.label, "단기 이평 기간");
  assert.equal(PARAM_LABELS_KO.slow_period.label, "장기 이평 기간");
  assert.equal(humanizeParamName("unknown_param"), "unknown param");
  assert.deepEqual(paramLabelKo("unknown_param"), { label: "unknown param" });
  assert.equal(paramLabelKo("period").label, "기간");
});
