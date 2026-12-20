/** 모바일 하단 탐색 배지는 좁은 탭 안에서 4자리 이상이 넘치지 않게 축약한다. */
export function formatMobileBadgeCount(count: number): string {
  return count > 999 ? "999+" : String(count);
}
