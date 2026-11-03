/** OBS-W23 임시 라벨. W1 이 사유 라벨 export 를 소유하면 그쪽으로 통합한다
 * (통합 지점: 이 파일의 issueKindLabel/issueKindNote). 미등록·미래 코드는 「원인 미확인」. */
const labels: Record<string, string> = {
  ls_period_unconfirmed: "LS 기간봉 확정·가격 기준 확인 필요",
  kis_scale_mismatch: "한투 가격 기준 불일치",
  basis_other: "자료 기준 불일치(기타)",
  generation_busy: "저장소 점유로 보류",
  ls_missing_outblock: "LS 응답 블록 누락",
  target_unproven: "수집 대상 증명 부족",
  integrity_rejected: "자료 검증 실패",
  kis_page_cap: "한투 페이지 한도 도달",
  other: "기타",
};
const notes: Record<string, string> = {
  ls_period_unconfirmed: "LS의 마지막 기간 봉이 확정됐다는 증명이 없거나 한투 값과 종가가 달라 안전을 위해 보류했습니다. 현재 기록으로는 둘을 구분할 수 없습니다.",
  kis_scale_mismatch: "한투 봉의 가격이 저장된 값과 달라(가격 기준 불일치) 보류했습니다.",
  generation_busy: "저장소 점유로 보류된 기록입니다. 재시도 여부는 상태·다음 가능 시각에 따릅니다.",
  ls_missing_outblock: "LS 가 성공 코드로 응답했지만 일봉 응답 블록이 없었습니다. 공급자 자료 부재인지 요청 문제인지 아직 확정되지 않았습니다. 재시도 대상·시점은 수집 정책과 현재 상태에 따릅니다. 오류 응답 보관 기능이 있으나 이 좌표의 보관 여부·원문 연결은 화면에서 확인할 수 없습니다.",
};
export const issueKindLabel = (kind: unknown) => typeof kind === "string" && Object.hasOwn(labels, kind) ? labels[kind] : "원인 미확인";
export const issueKindNote = (kind: unknown) => typeof kind === "string" && Object.hasOwn(notes, kind) ? notes[kind] : null;
