import { Suspense } from "react";
import { CandleIngestionPanel } from "@/components/markets/CandleIngestionPanel";

export default function CandleStorePage() {
  // 좌표 목록이 useSearchParams 로 배지 링크 query 를 따른다.
  return <Suspense><CandleIngestionPanel /></Suspense>;
}
