"use client";

import { useCallback, useEffect, useState } from "react";
import {
  buildSnapshot, deleteUniverse, exportUniverse, getUniverse, isBacktestSafe, listUniverses, runScreener, saveUniverse,
  type ScreenerResult, type UniverseSummary,
} from "@/lib/api/universes";
import { ScreenerCriteriaFields } from "./ScreenerCriteriaFields";
import { useScreenerForm, type ScreenerProps } from "./useScreenerForm";

export function UniverseScreenerPanel({ market, stocks, onApply }: ScreenerProps) {
  const form = useScreenerForm(market);
  const [result, setResult] = useState<ScreenerResult | null>(null);
  const [filters, setFilters] = useState<Record<string, unknown>>({});
  const [saved, setSaved] = useState<UniverseSummary[]>([]);
  const [saveId, setSaveId] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");

  const refresh = useCallback(async () => {
    try { setSaved((await listUniverses()).filter((u) => u.market === market)); }
    catch (e) { setMessage(e instanceof Error ? e.message : "유니버스 목록을 불러오지 못했습니다."); }
  }, [market]);
  useEffect(() => { void refresh(); }, [refresh]);

  const guard = async (work: () => Promise<void>) => {
    setBusy(true); setMessage("");
    try { await work(); } catch (e) { setMessage(e instanceof Error ? e.message : "요청에 실패했습니다."); }
    finally { setBusy(false); }
  };

  const run = () => guard(async () => {
    const clean = form.buildRequest();
    setFilters(clean as unknown as Record<string, unknown>);
    setResult(await runScreener(clean));
  });

  const download = (id: string, format: "json" | "csv") => guard(async () => {
    const url = URL.createObjectURL(await exportUniverse(id, format));
    const link = document.createElement("a");
    link.href = url; link.download = `${id}.${format}`; link.click();
    URL.revokeObjectURL(url);
  });

  return (
    <section className="ds-stack" aria-label="유니버스 스크리너" data-testid="universe-screener">
      <p className="ds-eyebrow">유니버스 스크리너 ({market === "kr" ? "국장" : "미장"})</p>
      <ScreenerCriteriaFields
        form={form}
        market={market}
        busy={busy}
        onRun={run}
        copy={{
          modePitLabel: "백테스트용 PIT (기준일 시점)",
          snapshotNotice: "현재 종목 추출 전용 — 백테스트 PIT 불가",
          advDaysLabel: "ADV 일수 (평균 거래대금 일수)",
          submitLabel: "종목 추출",
        }}
      />
      {message && <p role="alert">{message}</p>}
      {result && (
        <div className="ds-stack" data-testid="screener-result">
          <p>
            <span className="ds-badge">{result.kind === "static_pit" ? `PIT ${result.as_of}` : "현재 종목 추출 전용 — 백테스트 PIT 불가"}</span>{" "}
            {result.matched_count}종목 (표시 {result.symbols.length})
          </p>
          {result.warnings.map((w) => <p key={w} className="ds-eyebrow">{w}</p>)}
          <div className="ds-row ds-backtest-wrap">
            <button type="button" className="ds-btn ds-btn--utility ds-btn--sm" disabled={result.symbols.length === 0}
              onClick={() => onApply(result.symbols.map((s) => s.code))}>
              백테스트 종목에 반영{isBacktestSafe(result.kind) ? "" : " (PIT 아님)"}
            </button>
            <input className="ds-input" aria-label="저장 id" placeholder="저장 id (영문·숫자·._-)" value={saveId} onChange={(e) => setSaveId(e.target.value)} />
            <button type="button" className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy || !saveId || result.symbols.length === 0}
              onClick={() => guard(async () => { await saveUniverse(buildSnapshot(saveId, saveId, result, filters)); await refresh(); })}>
              유니버스 저장
            </button>
          </div>
        </div>
      )}
      {saved.length > 0 && (
        <ul className="ds-stack" aria-label="저장된 유니버스">
          {saved.map((u) => (
            <li key={u.id} className="ds-row ds-backtest-wrap">
              <span className="ds-num">{u.id}</span>
              <span className="ds-badge ds-badge--muted">{u.kind === "static_pit" ? `PIT ${u.as_of ?? ""}` : "현재 종목 전용"}</span>
              <span>{u.symbol_count}종목</span>
              <button type="button" className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy}
                onClick={() => guard(async () => { onApply((await getUniverse(u.id)).symbols.map((s) => s.code)); })}>불러오기</button>
              <button type="button" className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy} onClick={() => download(u.id, "json")}>JSON</button>
              <button type="button" className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy} onClick={() => download(u.id, "csv")}>CSV</button>
              <button type="button" className="ds-btn ds-btn--utility ds-btn--sm" disabled={busy}
                onClick={() => guard(async () => { await deleteUniverse(u.id); await refresh(); })}>삭제</button>
            </li>
          ))}
        </ul>
      )}
      <p className="ds-eyebrow">현재 선택 {stocks.length}종목</p>
    </section>
  );
}

export default UniverseScreenerPanel;
