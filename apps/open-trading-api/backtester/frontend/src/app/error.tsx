"use client";

import { BacktestHomeLink, ErrorFallback } from "@/components/ErrorFallback";

export default function Error({ reset }: { error: Error & { digest?: string }; reset: () => void }) {
  return (
    <ErrorFallback
      title="화면을 표시하지 못했습니다"
      message="일시적인 오류가 발생했습니다. 다시 시도하거나 백테스트 화면으로 이동해 주세요."
      reset={reset}
    >
      <BacktestHomeLink />
    </ErrorFallback>
  );
}
