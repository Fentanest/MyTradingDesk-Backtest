// TS 데스크 포맷의 안정 공개 경로.
//
// 정본은 frontend-shared/src/utils/desk-format.ts이고 sync 스크립트가 두 Next 앱에
// 배포한다. 출력 바이트가 같은 구현만 공유하며, 통화/부호/자릿수가 다른 표현은
// 각 호출부에 남긴다. KST와 ET를 한 임의-zone 함수로 합치지 않고, 분봉 UTC epoch와
// 일봉 UTC 자정 날짜 표현도 정본 함수 이름/단위로 구분한다.
export * from "@/generated/frontend-shared/utils/desk-format";

export const deskDirClass = (n: number | null) =>
  n != null && n > 0 ? "ds-up" : n != null && n < 0 ? "ds-down" : "ds-flat";
