"use client";

import { useState } from "react";
import {
  isBacktestSafe,
  runScreener,
  type ScreenerResult,
} from "@/lib/api/universes";
import { ScreenerCriteriaFields } from "@/components/symbols/ScreenerCriteriaFields";
import { useScreenerForm, type ScreenerProps } from "@/components/symbols/useScreenerForm";

/** 종목 검색 아래 접이식 서랍에 들어가는 경량 유니버스 스크리너. */
export function ScreenerDrawer({ market, stocks, onApply }: ScreenerProps) {
  const form = useScreenerForm(market);
  const [result, setResult] = useState<ScreenerResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");

  const run = async () => {
    setBusy(true);
    setMessage("");
    try {
      setResult(await runScreener(form.buildRequest()));
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "종목을 추출하지 못했습니다.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="ds-stack se-screener-drawer" aria-label="유니버스 스크리너" data-testid="backtest-screener-drawer">
      <ScreenerCriteriaFields
        form={form}
        market={market}
        busy={busy}
        onRun={run}
        copy={{
          modePitLabel: "당시 상장 종목 기준 (생존편향 방지)",
          snapshotNotice: "현재 종목 추출 전용 · 백테스트 생존편향 검증 불가",
          advDaysLabel: "ADV 일수",
          submitLabel: busy ? "추출 중…" : "종목 추출",
        }}
      />
      {message && <p role="alert">{message}</p>}
      {result && (
        <div className="ds-stack" data-testid="screener-result">
          <p>
            <span className="ds-badge">{result.kind === "static_pit" ? `기준일 ${result.as_of} 상장 종목` : "현재 종목 추출 전용"}</span>{" "}
            {result.matched_count}종목 (표시 {result.symbols.length})
          </p>
          {result.warnings.map((warning) => <p key={warning} className="ds-eyebrow">{warning}</p>)}
          <div className="ds-row ds-backtest-wrap">
            <button
              type="button"
              className="ds-btn ds-btn--utility ds-btn--sm"
              disabled={result.symbols.length === 0}
              onClick={() => onApply(result.symbols.map((symbol) => symbol.code))}
            >
              백테스트 종목에 반영{isBacktestSafe(result.kind) ? "" : " (생존편향 검증 불가)"}
            </button>
          </div>
        </div>
      )}
      <p className="ds-eyebrow">현재 선택 {stocks.length}종목</p>
    </section>
  );
}
