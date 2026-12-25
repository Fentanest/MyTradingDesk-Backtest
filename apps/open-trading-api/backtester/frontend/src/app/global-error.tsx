"use client";

import { ErrorFallback } from "@/components/ErrorFallback";

export default function GlobalError({ reset }: { error: Error & { digest?: string }; reset: () => void }) {
  return (
    <html lang="ko">
      <body>
        <ErrorFallback
          title="앱을 표시하지 못했습니다"
          message="일시적인 오류가 발생했습니다. 다시 시도해 주세요."
          reset={reset}
        />
      </body>
    </html>
  );
}
