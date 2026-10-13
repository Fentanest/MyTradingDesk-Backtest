/** RS 벤치마크 기간봉 조회 — 지수 보드와 5분 promise 캐시를 공유한다. */

import {
  MAJOR_INDICES,
  fetchCachedIndexSeries,
} from "@/lib/boards/indices-data";
import {
  foldIndexCloses,
  indexChartPointsToCloses,
  type IndexClosePoint,
  type RelativeStrengthBenchmarkId,
  type RelativeStrengthPeriod,
} from "./relative-strength";

export type RelativeStrengthIndexResult = {
  points: IndexClosePoint[];
  note?: string;
};

export async function fetchRelativeStrengthIndex(
  benchmarkId: RelativeStrengthBenchmarkId,
  period: RelativeStrengthPeriod,
  mode?: string,
): Promise<RelativeStrengthIndexResult> {
  const definition = MAJOR_INDICES.find((item) => item.id === benchmarkId);
  if (!definition) throw new Error("상대강도 벤치마크 정의가 없습니다");

  try {
    const exact = indexChartPointsToCloses(
      await fetchCachedIndexSeries(definition, period, mode),
    );
    if (exact.length > 0) return { points: exact };
    throw new Error(`${period} 지수 계열이 비어 있습니다`);
  } catch (error) {
    if (period === "D") throw error;
    const daily = indexChartPointsToCloses(
      await fetchCachedIndexSeries(definition, "D", mode),
    );
    const folded = foldIndexCloses(daily, period);
    if (folded.length === 0) throw error;
    return {
      points: folded,
      note: `RS 지수 ${period} 미지원 → 일봉 달력 재집계`,
    };
  }
}
