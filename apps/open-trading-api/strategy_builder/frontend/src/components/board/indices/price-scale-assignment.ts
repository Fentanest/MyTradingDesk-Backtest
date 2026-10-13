/**
 * 지수 차트 절대값 계열의 축 배정 계약.
 *
 * 결론: primary는 값의 크기와 무관하게 right, 첫 comparison은 left, 이후
 * comparison은 각각 독립 overlay scale을 쓴다. 값의 격차로 primary까지
 * 재분류하던 방식은 primary 전환 때 축 의미와 색이 뒤집혀 기각한다.
 * 정규화(%) 모드는 모든 계열이 같은 right scale을 공유한다.
 */

export type IndicesPriceScaleId = "right" | "left" | `overlay:${string}`;

export function assignPriceScales(
  seriesKeys: string[],
  primaryKey: string | null,
  normalize: boolean,
): Map<string, IndicesPriceScaleId> {
  const uniqueKeys = seriesKeys.filter(
    (key, index) => seriesKeys.indexOf(key) === index,
  );
  const resolvedPrimary =
    (primaryKey && uniqueKeys.includes(primaryKey) ? primaryKey : null) ??
    uniqueKeys[0] ??
    null;
  const orderedKeys = resolvedPrimary
    ? [resolvedPrimary, ...uniqueKeys.filter((key) => key !== resolvedPrimary)]
    : uniqueKeys;
  const scales = new Map<string, IndicesPriceScaleId>();

  orderedKeys.forEach((key, index) => {
    if (normalize || index === 0) {
      scales.set(key, "right");
    } else if (index === 1) {
      scales.set(key, "left");
    } else {
      scales.set(key, `overlay:${key}`);
    }
  });
  return scales;
}
