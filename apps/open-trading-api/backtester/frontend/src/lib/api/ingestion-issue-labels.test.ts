import assert from "node:assert/strict";
import test from "node:test";
import {
  OBSERVATION_ISSUE_KINDS,
  OBSERVATION_ISSUE_LABELS,
  issueKindLabel,
  issueShortLabel,
} from "./ingestion-observability";

test("모든 ObservationIssueKind 는 짧은/전체 라벨을 단일 맵에서 함께 가진다", () => {
  assert.equal(OBSERVATION_ISSUE_KINDS.length, 17);
  assert.equal(Object.keys(OBSERVATION_ISSUE_LABELS).length, 17);
  for (const kind of OBSERVATION_ISSUE_KINDS) {
    assert.ok(OBSERVATION_ISSUE_LABELS[kind].short.length > 0, `${kind} short`);
    assert.ok(OBSERVATION_ISSUE_LABELS[kind].full.length > 0, `${kind} full`);
    assert.equal(issueShortLabel(kind), OBSERVATION_ISSUE_LABELS[kind].short);
    assert.equal(issueKindLabel(kind), OBSERVATION_ISSUE_LABELS[kind].full);
  }
});

test("issueShortLabel 과 issueKindLabel 은 기존 카드/관측 문구를 그대로 보존한다", () => {
  assert.equal(issueShortLabel("generation_busy"), "다른 작업과 겹쳐 대기");
  assert.equal(issueKindLabel("generation_busy"), "저장소 점유");
  assert.equal(issueShortLabel("provider_empty"), "증권사 응답에 봉 없음");
  assert.equal(issueKindLabel("provider_empty"), "증권사 봉 없음");
  assert.equal(issueShortLabel("other"), "그 밖의 사유");
  assert.equal(issueKindLabel("other"), "사유 추가 확인 필요");
  assert.equal(issueShortLabel("future_kind"), "원인 미확인");
  assert.equal(issueKindLabel("future_kind"), "원인 미확인");
  assert.equal(issueKindLabel(null), "원인 미확인");
});
