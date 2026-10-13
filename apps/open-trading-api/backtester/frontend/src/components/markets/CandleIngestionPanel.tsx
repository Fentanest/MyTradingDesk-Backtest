"use client";

/**
 * 전 자산군 캔들 적재 현황·등재 보드.
 * N7-§9-O: summary 폴링과 불변 상세 페이지를 분리한다. 요청 종결을
 * coverage로 부르는 것과 status 전체 CSV 진단의 15초 반복은 기각했다.
 *
 * SPLIT-P5G: 표시 셸·테마는 backtester 루트 레이아웃이 소유한다.
 * 관측·등재·operator challenge와 단일 좌표 재시도 계약은 원본을 유지한다.
 */

import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";


import {
  CANDLE_ASSETS,
  registerCandleSeries,
  type CandleAsset,
} from "@/lib/api/candle-ingestion";

import { ApiError } from "@/lib/api/client";
import { coordinateStateLabel, getIngestionSummary, getIngestionPage, type ObservationView, type ObservationPage, type ObservationOwner } from "@/lib/api/ingestion-observability";
import {
  coordinateRetryRef,
  expectedRequestIsCurrent,
  expectedSnapshotUntrusted,
  getCoordinateRetry,
  getExpectedCoordinates,
  requestCoordinateRetry,
  retryPollDelayMs,
  type CoordinateRetry,
  type ExpectedCoordinatePage,
  type ExpectedCoordinateRow,
} from "@/lib/api/n7s9-lrh";
import { formatOperatorError, issueOperatorChallenge } from "@/lib/api/system-status";
import { collectSymbolMaster } from "@/lib/api/symbols";
import { IngestionObservationCards } from "./IngestionObservationCards";

const LABELS: Record<CandleAsset, string> = {
  equity_kr: "국장 주식",
  equity_us: "미장 주식",
  index_kr: "국내 지수",
  index_us: "해외 지수",
  derivative_kr: "국내 파생",
  derivative_overseas: "해외 파생",
  bond_security: "장내채권",
  bond_yield_indicator: "채권 금리",
};

export function CandleIngestionPanel() {
  const [status, setStatus] = useState<ObservationView | null>(null);
  const [observationFreshness, setObservationFreshness] = useState<{ receivedAtMs: number | null; readFailed: boolean }>({ receivedAtMs: null, readFailed: false });
  const [detailOwner, setDetailOwner] = useState<ObservationOwner>("ectl");
  const [filterSymbol, setFilterSymbol] = useState("");
  const [filterState, setFilterState] = useState("");
  const pageSequence = useRef(0);
  const [page, setPage] = useState<ObservationPage | null>(null);
  const [detailError, setDetailError] = useState("");
  const [detailLoading, setDetailLoading] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [saving, setSaving] = useState(false);
  const [asset, setAsset] = useState<CandleAsset>("equity_kr");
  const [market, setMarket] = useState("krx");
  const [symbol, setSymbol] = useState("");
  const [timeframe, setTimeframe] = useState("D");
  const [expectedOwner, setExpectedOwner] = useState<ExpectedCoordinatePage["owner"]>("kr_incremental");
  const [expectedSymbol, setExpectedSymbol] = useState("");
  const [expectedTimeframe, setExpectedTimeframe] = useState("");
  const [expected, setExpected] = useState<ExpectedCoordinatePage | null>(null);
  const [expectedError, setExpectedError] = useState("");
  const [expectedLoading, setExpectedLoading] = useState(false);
  const expectedSequence = useRef(0);
  const [operatorToken, setOperatorToken] = useState("");
  const [retryByCoordinate, setRetryByCoordinate] = useState<Record<string, CoordinateRetry>>({});
  const [retryBusy, setRetryBusy] = useState("");
  const [masterBusy, setMasterBusy] = useState("");
  const [masterResults, setMasterResults] = useState<Partial<Record<"kr" | "us", string>>>({});
  const [clock, setClock] = useState(0);

  const refresh = useCallback(async (signal?: AbortSignal) => {
    try {
      const next = await getIngestionSummary(signal);
      if (signal?.aborted) return;
      setStatus(next);
      setObservationFreshness({ receivedAtMs: performance.now(), readFailed: false });
      setError("");
    } catch (cause) {
      if (!signal?.aborted) {
        setObservationFreshness(previous => ({ ...previous, readFailed: true }));
        setError(cause instanceof Error ? cause.message : String(cause));
      }
    }
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    void refresh(controller.signal);
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void refresh();
    }, 15_000);
    return () => {
      controller.abort();
      window.clearInterval(timer);
    };
  }, [refresh]);

  const loadPage = useCallback(async (cursor?: string, signal?: AbortSignal) => {
    const sequence = ++pageSequence.current;
    setDetailLoading(true);
    try {
      const filters: Record<string, string> = filterSymbol ? { symbol: filterSymbol } : {};
      if (filterState) filters[detailOwner === "ectl" ? "state" : "coverage_state"] = filterState;
      let next: ObservationPage;
      try { next = await getIngestionPage(detailOwner, filters, cursor, signal); }
      catch (cause) {
        if (!(cause instanceof ApiError) || cause.statusCode !== 410) throw cause;
        next = await getIngestionPage(detailOwner, filters, undefined, signal);
      }
      if (!signal?.aborted && sequence === pageSequence.current) { setPage(next); setDetailError(""); }
    } catch (cause) { if (!signal?.aborted && sequence === pageSequence.current) setDetailError(cause instanceof Error ? cause.message : String(cause)); }
    finally { if (!signal?.aborted && sequence === pageSequence.current) setDetailLoading(false); }
  }, [detailOwner, filterSymbol, filterState]);
  useEffect(() => {
    const controller = new AbortController(); setPage(null); void loadPage(undefined, controller.signal);
    return () => controller.abort();
  }, [loadPage]);

  const loadExpected = useCallback(async (cursor?: string, signal?: AbortSignal) => {
    const sequence = ++expectedSequence.current;
    setExpectedLoading(true);
    try {
      const filters: Record<string, string> = {};
      if (expectedSymbol.trim()) filters.symbol = expectedSymbol.trim();
      if (expectedTimeframe) filters.timeframe = expectedTimeframe;
      let next: ExpectedCoordinatePage;
      try { next = await getExpectedCoordinates(expectedOwner, filters, cursor, signal); }
      catch (cause) {
        if (!cursor || !(cause instanceof ApiError) || cause.statusCode !== 410) throw cause;
        next = await getExpectedCoordinates(expectedOwner, filters, undefined, signal);
      }
      if (expectedRequestIsCurrent(sequence, expectedSequence.current, signal?.aborted)) { setExpected(next); setExpectedError(""); setClock(Date.now()); }
    } catch (cause) {
      if (expectedRequestIsCurrent(sequence, expectedSequence.current, signal?.aborted)) setExpectedError(formatOperatorError(cause));
    } finally {
      if (expectedRequestIsCurrent(sequence, expectedSequence.current, signal?.aborted)) setExpectedLoading(false);
    }
  }, [expectedOwner, expectedSymbol, expectedTimeframe]);

  useEffect(() => {
    const controller = new AbortController();
    setExpected(null);
    void loadExpected(undefined, controller.signal);
    return () => controller.abort();
  }, [loadExpected]);

  useEffect(() => {
    const timer = window.setInterval(() => setClock(Date.now()), 1_000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    const active = Object.values(retryByCoordinate).filter(item => ["queued", "queued_for_next_window", "waiting", "running"].includes(item.state));
    if (!operatorToken || active.length === 0) return;
    const controller = new AbortController();
    let timer = 0;
    let failures = 0;
    const poll = () => {
      timer = window.setTimeout(() => {
        void Promise.all(active.map(item => getCoordinateRetry(operatorToken, item.retry_id, controller.signal)))
          .then(results => {
            failures = 0;
          setRetryByCoordinate(previous => {
            const next = { ...previous };
            for (const result of results) next[result.coordinate_id] = result;
            return next;
          });
          if (results.some(item => ["settled", "rejected", "superseded", "expired", "outcome_unknown"].includes(item.state))) void loadExpected();
          })
          .catch(cause => {
            if (controller.signal.aborted) return;
            failures += 1;
            setExpectedError(formatOperatorError(cause));
            poll();
          });
      }, retryPollDelayMs(failures));
    };
    poll();
    return () => { controller.abort(); window.clearTimeout(timer); };
  }, [operatorToken, retryByCoordinate, loadExpected]);

  const expectedUntrusted = expectedSnapshotUntrusted(expected, expectedError !== "", clock || Date.now());

  async function retryCoordinate(row: ExpectedCoordinateRow) {
    const revision = row.retry.coordinate_revision;
    if (!operatorToken || !revision || !expected || expectedUntrusted) return;
    setRetryBusy(row.coordinate_id); setExpectedError("");
    try {
      const idempotencyKey = `coordinate-retry-${crypto.randomUUID()}`;
      const challenge = await issueOperatorChallenge(operatorToken, {
        operation_class: "ingestion_coordinate_retry",
        scope: { coordinate_ref: await coordinateRetryRef(row) },
        idempotency_key: idempotencyKey,
      });
      const receipt = await requestCoordinateRetry(operatorToken, {
        schema_version: 1,
        owner: row.owner,
        origin_campaign_id: row.snapshot_campaign_id,
        coordinate_id: row.coordinate_id,
        coordinate_revision: revision,
        snapshot_id: expected.snapshot_id,
        idempotency_key: idempotencyKey,
        challenge_id: challenge.challenge_id,
      });
      setRetryByCoordinate(previous => ({ ...previous, [row.coordinate_id]: receipt }));
      await loadExpected();
    } catch (cause) {
      setExpectedError(formatOperatorError(cause));
      if (cause instanceof ApiError && [409, 410].includes(cause.statusCode)) await loadExpected();
    } finally {
      setRetryBusy("");
    }
  }

  async function refreshMaster(market: "kr" | "us") {
    if (!operatorToken || masterBusy) return;
    setMasterBusy(market);
    setMasterResults(previous => ({ ...previous, [market]: "갱신 중" }));
    try {
      const idempotencyKey = `symbols-${market}-${crypto.randomUUID()}`;
      const scope = { asset: `equity_${market}` };
      const challenge = await issueOperatorChallenge(operatorToken, {
        operation_class: `symbols_collect_${market}`,
        scope,
        idempotency_key: idempotencyKey,
      });
      const result = await collectSymbolMaster(market, operatorToken, {
        scope, idempotency_key: idempotencyKey, challenge_id: challenge.challenge_id,
      });
      if (!result.success) throw new Error(result.errors.join(" · ") || "마스터 갱신 실패");
      setMasterResults(previous => ({ ...previous, [market]: `갱신 완료 · ${result.total_count.toLocaleString()}행 · ${result.updated_at ?? "시각 미확인"}` }));
      window.dispatchEvent(new Event("symbols-collected"));
      void refresh();
    } catch (cause) {
      setMasterResults(previous => ({ ...previous, [market]: `갱신 실패 · ${new Date().toISOString()} · ${formatOperatorError(cause)}` }));
    } finally {
      setMasterBusy("");
    }
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setSaving(true);
    setNotice("");
    try {
      const result = await registerCandleSeries({ asset, market, symbol, timeframe });
      setNotice(result.duplicate ? `이미 등재됨 · ${result.request_id}` : `등재 완료 · ${result.request_id}`);
      setSymbol("");
      await refresh();
    } catch (cause) {
      setNotice(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSaving(false);
    }
  }

  return (
      <div style={{ width: "100%", maxWidth: 1500, margin: "0 auto", padding: 24 }}>
        <header style={{ marginBottom: 18 }}>
          <div className="ds-stat-label">CANDLE STORE</div>
          <h1 style={{ margin: "4px 0" }}>캔들 적재 현황</h1>
          <p className="ds-muted" style={{ margin: 0 }}>요청 처리와 캠페인이 기록한 완전성을 구별합니다. 현재 전체 파일의 완전성을 인증하는 화면은 아닙니다.</p>
        </header>

        {error ? <div className="ds-card ds-negative" role="alert" style={{ padding: 12, marginBottom: 14 }}>{error}</div> : null}

        <IngestionObservationCards observations={status} freshness={observationFreshness} />

        <section className="ds-card" style={{ padding: 16, marginTop: 14 }}>
          <h2 style={{ marginTop: 0 }}>종목 목록 갱신</h2>
          <p className="ds-muted">한투 공식 마스터 파일을 갱신합니다. 국장 목록은 수집 대상과 등재 분모에 즉시 반영됩니다. NXT 거래 종목 목록은 별도로 관리됩니다.</p>
          <label className="ds-stack">
            운영자 토큰
            <input className="ds-input" aria-label="operator 토큰" type="password" autoComplete="off" value={operatorToken} onChange={event => setOperatorToken(event.target.value)} placeholder="갱신·좌표 재시도용 operator 토큰 (메모리 전용)" />
          </label>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginTop: 8 }}>
            <button className="ds-btn" disabled={!operatorToken || !!masterBusy} onClick={() => void refreshMaster("kr")}>{masterBusy === "kr" ? "국장 목록 갱신 중" : "국장 종목 목록 갱신"}</button>
            <button className="ds-btn" disabled={!operatorToken || !!masterBusy} onClick={() => void refreshMaster("us")}>{masterBusy === "us" ? "미장 목록 갱신 중" : "미장 종목 목록 갱신"}</button>
          </div>
          <div role="status" aria-live="polite">
            {masterResults.kr ? <p>국장: {masterResults.kr}</p> : null}
            {masterResults.us ? <p>미장: {masterResults.us}</p> : null}
          </div>
        </section>

        <section className="ds-card" style={{ padding: 16, marginTop: 14 }}>
          <h2 style={{ marginTop: 0 }}>시계열 등재</h2>
          <p className="ds-muted">등재는 멱등이며 승인된 전용 큐에서 적재를 시작합니다. 일시정지·재시작 제어는 운영자 보호 계약이 열리는 다음 단계까지 비공개입니다.</p>
          <form onSubmit={submit} style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(160px, 1fr))", gap: 8 }}>
            <select className="ds-select" aria-label="자산군" value={asset} onChange={(event) => setAsset(event.target.value as CandleAsset)}>
              {CANDLE_ASSETS.map((item) => <option key={item} value={item}>{LABELS[item]}</option>)}
            </select>
            <input className="ds-input" aria-label="시장" required value={market} onChange={(event) => setMarket(event.target.value)} placeholder="krx / us / cme" />
            <input className="ds-input" aria-label="심볼" required value={symbol} onChange={(event) => setSymbol(event.target.value)} placeholder="005930 / AAPL / NQU26" />
            <input className="ds-input" aria-label="주기" required value={timeframe} onChange={(event) => setTimeframe(event.target.value)} placeholder="D / 1m" />
            <button className="ds-btn ds-btn--primary" disabled={saving}>{saving ? "등재 중" : "등재"}</button>
          </form>
          {notice ? <p role="status" style={{ marginBottom: 0 }}>{notice}</p> : null}
        </section>

        <section className="ds-card" style={{ padding: 16, marginTop: 14, overflowX: "auto" }}>
          <h2>전체 기대 좌표</h2>
          <p className="ds-muted">동결 캠페인의 전체 분모와 좌표별 원장·증거를 함께 봅니다. 아래 예외 목록과 별도이며, 재시도는 이 표의 단일 좌표와 현재 revision에만 결속됩니다.</p>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
            <select className="ds-select" aria-label="기대 좌표 소유자" value={expectedOwner} onChange={event => setExpectedOwner(event.target.value as ExpectedCoordinatePage["owner"])}>
              <option value="kr_incremental">국장 전체 기대 좌표</option><option value="us_incremental">미장 전체 기대 좌표</option><option value="us_period_incremental">미장 주·월·년봉 기대 좌표</option>
            </select>
            <input className="ds-input" aria-label="기대 좌표 심볼 필터" maxLength={128} value={expectedSymbol} onChange={event => setExpectedSymbol(event.target.value)} placeholder="심볼 일치" />
            <select className="ds-select" aria-label="기대 좌표 주기 필터" value={expectedTimeframe} onChange={event => setExpectedTimeframe(event.target.value)}>
              <option value="">모든 주기</option>{["D", "W", "M", "Y", "1m", "3m"].map(value => <option key={value}>{value}</option>)}
            </select>
            <button className="ds-btn" disabled={expectedLoading} onClick={() => void loadExpected()}>새 snapshot 읽기</button>
          </div>
          {expectedError ? <p role="alert" className="ds-negative">{expectedError}</p> : null}
          <p role="status">전체 {expected?.total ?? "—"} · 인증 {expected?.counts.certified ?? "—"} · 미완료 {expected?.counts.incomplete ?? "—"} · 검증 불가 {expected?.counts.unavailable ?? "—"} · 충돌 {expected?.counts.conflict ?? "—"}
            {expectedUntrusted && expected ? " · 인증 미확인—새 snapshot 필요" : ""}</p>
          <table className="ds-table" style={{ width: "100%" }}>
            <thead><tr><th>기대 좌표</th><th>실행 보고</th><th>증거 판정</th><th>단일 좌표 재시도</th></tr></thead>
            <tbody>{expected?.rows.map(row => {
              const retry = retryByCoordinate[row.coordinate_id];
              const terminalStale = retry && ["superseded", "expired"].includes(retry.state);
              return <tr key={row.row_id}>
                <td>{row.identity.symbol} / {row.identity.venue} / {row.identity.timeframe} / {row.identity.bucket_id}</td>
                <td>{String(row.reported.execution_state ?? "보고 없음")} · {String(row.reported.coverage_state ?? "보고 없음")}</td>
                <td>{expectedUntrusted ? "미확인" : row.evidence.coverage_complete ? "인증 완료" : row.evidence.coverage_state} · {expectedUntrusted ? "snapshot stale 또는 조회 실패" : row.evidence.reason ?? row.evidence.validation}</td>
                <td>
                  {retry ? <span>{retry.state}{retry.reason ? ` · ${retry.reason}` : ""} · LS {retry.attempts.ls}/KIS {retry.attempts.kis}</span> : null}
                  {row.retry.supported && row.retry.eligible && !terminalStale ? <button className="ds-btn" disabled={expectedUntrusted || !operatorToken || retryBusy === row.coordinate_id || Boolean(retry && ["queued", "queued_for_next_window", "waiting", "running"].includes(retry.state))} onClick={() => void retryCoordinate(row)}>{retryBusy === row.coordinate_id ? "보호 확인 중" : "이 좌표 재시도"}</button> : <span>{row.retry.reason ?? "재시도 불가"}</span>}
                  {retry?.not_before ? <small> · 다음 가능 {retry.not_before}</small> : null}
                </td>
              </tr>;
            })}</tbody>
          </table>
          <button className="ds-btn" disabled={expectedLoading || !expected?.next_cursor} onClick={() => void loadExpected(expected?.next_cursor ?? undefined)}>다음 기대 좌표</button>
        </section>

        <section className="ds-card" style={{ padding: 16, marginTop: 14, overflowX: "auto" }}>
          <h2>보존 예외 목록</h2>
          <select className="ds-select" aria-label="관측 원천" value={detailOwner} onChange={event => { setDetailOwner(event.target.value as ObservationOwner); setFilterState(""); }}>
            <option value="ectl">요청 이력</option><option value="kr_incremental">국장 보존 좌표</option><option value="us_incremental">미장 보존 좌표</option><option value="us_period_incremental">미장 주·월·년봉 보존 좌표</option>
          </select>
          <input className="ds-input" aria-label="목록 심볼 필터" maxLength={128} value={filterSymbol} onChange={event => setFilterSymbol(event.target.value)} placeholder="심볼 일치" />
          <select className="ds-select" aria-label="목록 상태 필터" value={filterState} onChange={event => setFilterState(event.target.value)}>
            <option value="">모든 상태</option>
            {(detailOwner === "ectl" ? ["new", "queued", "running", "pausing", "paused", "completed", "failed"] : ["complete_ls", "complete_kis", "no_trade_proved", "not_expected", "missing_retryable", "fallback_unsupported", "quarantined", "recovery_conflict", "missing_terminal", "supply_unavailable"]).map(value => <option key={value} value={value}>{coordinateStateLabel(value)}</option>)}
          </select>
          {detailOwner !== "ectl" ? <p className="ds-muted">예외만 표시합니다. 전체 기대 분모와 좌표 증거는 위 표가 정본입니다. 시도 수는 현재 영속 재시도 주기의 카운터입니다.</p> : <p className="ds-muted">행 수는 영속 체크포인트 회계이며 현재 CSV 행 수가 아닙니다.</p>}
          {detailError ? <p role="alert">{detailError}</p> : null}
          <p>보존된 필터 결과 {page?.total ?? "—"}건 · 이번 페이지 {page?.returned_count ?? "—"}건</p>
          <table className="ds-table" style={{ width: "100%" }}>
            <thead><tr><th>좌표</th><th>상태</th><th>원천</th><th>영속 회계·증거</th><th>오류 분류</th></tr></thead>
            <tbody>{page?.rows.map(row => {
              const key = (row.key ?? row) as Record<string, unknown>;
              return <tr key={String(row.row_id)}><td>{[key.asset, key.market, key.venue, key.symbol, key.timeframe].filter(Boolean).join(" / ")}</td>
                <td>{String(row.state ?? row.execution_state ?? "—")} · {coordinateStateLabel(row.coverage_state)}</td>
                <td>{String(row.source ?? "기록 없음")}</td>
                <td>{detailOwner === "ectl" ? `영속 기록 ${String(row.durable_rows_written)}행` : <details><summary>증거 참조 {Array.isArray(row.proof_ids) ? row.proof_ids.length : "—"}개 · 거래 ID 기록 없음</summary>
                  <p>원래 캠페인 {String(row.origin_campaign_id)} · 조회 캠페인 {String(row.snapshot_campaign_id)}</p>
                  <p>현재 재시도 주기 LS {String((row.attempts as Record<string, unknown>)?.ls)}회 / KIS {String((row.attempts as Record<string, unknown>)?.kis)}회 · 다음 시도 기록 {String(row.next_retry_at ?? "없음")}</p>
                  <p>격리 이력 {row.was_isolated === true ? "있음" : "없음"} · 해결 시각 {String(row.resolved_at ?? "없음")}</p>
                  <p style={{ overflowWrap: "anywhere" }}>{Array.isArray(row.proof_ids) ? row.proof_ids.join(" · ") : "기록 없음"}</p>
                </details>}</td>
                <td>{coordinateStateLabel(row.last_error_class)}</td></tr>;
            })}</tbody>
          </table>
          <button className="ds-btn" disabled={detailLoading} onClick={() => void loadPage()}>처음부터 갱신</button>
          <button className="ds-btn" disabled={detailLoading || !page?.next_cursor} onClick={() => void loadPage(page?.next_cursor ?? undefined)}>다음 페이지</button>
        </section>
      </div>
  );
}
