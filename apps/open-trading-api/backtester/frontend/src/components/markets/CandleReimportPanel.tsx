"use client";
import { useEffect, useRef, useState } from "react";
import { useSearchParams } from "next/navigation";
import { useSymbolNames } from "@/lib/use-symbol-names";
import { safeRandomUUID } from "@/lib/safe-crypto";
import { apiPost } from "@/lib/api/client";
import { ensureOpsSession, opsAuthHeaders, withOpsSession } from "@/lib/api/ops-session";
import { formatOperatorError } from "@/lib/api/system-status";
import { candlePeriodLabel, candleMarketLabel } from "@/lib/api/ingestion-observability";
import { lastSuccessLabel, useStablePoll } from "@/lib/api/ingestion-stability";
import { searchTargetSymbols } from "@/lib/api/collection-targets";
import { CollectorControlBar } from "./CollectorControlBar";
import { ConfirmDialog } from "./ConfirmDialog";
import { DataStatusTabs } from "./DataStatusTabs";
import { ErrorNotice } from "./ErrorNotice";
import { collectorAction, evaluateReimportFreshness, getCollectors, getMaintenanceRun, getMaintenanceRuns, maintenanceAction, phaseValue, reimportFamily, resetPath, validateCoordinates, type Collectors, type MaintenanceRun, type ReimportCoordinate, type ReimportFamily } from "@/lib/api/candle-reimport";
import "./markets-redesign.css";

const phaseLabel: Record<string, string> = { complete: "완료", failed: "실패", stopped: "중단", interrupted: "중단 후 확인 필요", applying: "적용 중", accepted: "접수됨" };
// 계획 복원은 현재 탭 메모리에만 보관한다(브라우저 저장소 사용 안 함).
const storedPlans = new Map<string, ReimportCoordinate[]>();
const planKey = (family: ReimportFamily, id: string) => `${family}:${id}`;
const FLOW_STEPS = ["기존 데이터 백업", "수집 잠시 멈춤", "새로 받은 데이터 검사", "확인", "교체", "수집 재개"] as const;

export function CandleReimportPanel() {
  const search = useSearchParams();
  const queryVenueRaw = search?.get("venue") ?? null;
  const queryMarketRaw = search?.get("market") ?? null;
  const queryVenue = queryVenueRaw && ["krx", "nxt", "unified", "index/krx", "us"].includes(queryVenueRaw) ? queryVenueRaw : null;
  const initialVenue = queryVenue ?? (queryMarketRaw === "us" ? "us" : "krx");
  const initialMarket: "kr" | "us" = queryMarketRaw === "us" ? "us" : queryMarketRaw === "kr" ? "kr" : initialVenue === "us" ? "us" : "kr";
  const queryPeriod = search?.get("period") ?? "D";
  const initialPeriod = ["1m", "D", "W", "M", "Y"].includes(queryPeriod) ? queryPeriod : "D";
  const initialCode = search?.get("symbol") ?? search?.get("code") ?? "";
  const prefilled = Boolean(search?.get("venue") || search?.get("period") || search?.get("code") || search?.get("symbol") || search?.get("market"));
  const [market, setMarket] = useState(initialMarket);
  const [venue, setVenue] = useState(initialVenue); const [period, setPeriod] = useState(initialPeriod);
  const [codes, setCodes] = useState(initialCode); const [start, setStart] = useState(""); const [target, setTarget] = useState("");
  const [symbolQuery, setSymbolQuery] = useState("");
  const [symbolMatches, setSymbolMatches] = useState<{ code: string; name: string }[]>([]);
  const [symbolSearching, setSymbolSearching] = useState(false);
  const symbolSearchSeq = useRef(0);
  const [plan, setPlan] = useState<ReimportCoordinate[]>([]);
  const [active, setActive] = useState<{ family: ReimportFamily; id: string } | null>(null);
  const collectorsPoll = useStablePoll<Collectors>();
  const runsPoll = useStablePoll<{ history: MaintenanceRun[]; run: MaintenanceRun | null }>();
  const { recordSuccess: recordCollectorsSuccess, recordFailure: recordCollectorsFailure, reset: resetCollectorsPoll } = collectorsPoll;
  const { recordSuccess: recordRunsSuccess, recordFailure: recordRunsFailure, reset: resetRunsPoll } = runsPoll;
  const [error, setError] = useState(""); const [notice, setNotice] = useState(""); const [busy, setBusy] = useState(false);
  const [manual, setManual] = useState([false, false, false]); const [confirm, setConfirm] = useState<"inspect" | "apply" | "receive" | "resume-inspect" | null>(null);
  const [approvedHash, setApprovedHash] = useState("");
  const [unknown, setUnknown] = useState(false); const [tick, setTick] = useState(0); const [collectorTick, setCollectorTick] = useState(0);
  const [, setFreshnessTick] = useState(0);
  const nameOf = useSymbolNames(plan.map(c => ({ market: c.venue === "us" ? "us" : "kr", code: c.code })));
  const loadedScope = useRef(""); const epoch = useRef(0); const gate = useRef(false);
  const family: ReimportFamily = reimportFamily(period);
  const chosenFamily = active?.family ?? family;
  function restorePlan(selected: ReimportCoordinate[]) {
    setPlan(selected);
    if (selected[0]) { setMarket(selected[0].venue === "us" ? "us" : "kr"); setVenue(selected[0].venue); setPeriod(selected[0].period); }
  }
  useEffect(() => { void ensureOpsSession().catch(() => undefined); }, []);
  useEffect(() => {
    // 수집기 상태는 작업 목록 조회와 독립적으로 2초마다 확인한다.
    const controller = new AbortController(); let timer: ReturnType<typeof setTimeout>;
    const load = async () => {
      if (document.visibilityState === "visible") {
        try {
          const c = await getCollectors("", controller.signal);
          if (controller.signal.aborted) return;
          recordCollectorsSuccess(c);
        } catch (cause) {
          if (!controller.signal.aborted) recordCollectorsFailure(formatOperatorError(cause));
        }
      }
      if (!controller.signal.aborted) timer = setTimeout(load, 2000);
    };
    const onVisibility = () => {
      if (document.visibilityState === "visible" && !controller.signal.aborted) {
        clearTimeout(timer);
        void load();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    void load();
    return () => { controller.abort(); clearTimeout(timer); document.removeEventListener("visibilitychange", onVisibility); };
  }, [collectorTick, recordCollectorsSuccess, recordCollectorsFailure]);
  useEffect(() => {
    const revision = ++epoch.current; const controller = new AbortController(); let timer: ReturnType<typeof setTimeout>;
    // 새로고침(tick)만 바뀐 때는 화면 상태를 지우지 않는다. 주기군·작업이 바뀔 때만 초기화한다.
    const scope = `${chosenFamily}|${active?.id ?? ""}`;
    if (scope !== loadedScope.current) resetRunsPoll();
    loadedScope.current = scope;
    const load = async () => {
      if (document.visibilityState === "visible") {
        try {
          const [h, r] = await Promise.all([getMaintenanceRuns(chosenFamily, "", controller.signal), active ? getMaintenanceRun(active.family, active.id, "", controller.signal) : Promise.resolve(null)]);
          if (controller.signal.aborted || revision !== epoch.current) return;
          recordRunsSuccess({ history: h, run: r });
          if (r?.target_coordinates) restorePlan(r.target_coordinates);
          setError("");
        } catch (cause) { if (!controller.signal.aborted && revision === epoch.current) recordRunsFailure(formatOperatorError(cause)); }
      }
      if (!controller.signal.aborted && revision === epoch.current) timer = setTimeout(load, 2000);
    };
    const onVisibility = () => {
      if (document.visibilityState === "visible" && !controller.signal.aborted && revision === epoch.current) {
        clearTimeout(timer);
        void load();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    void load();
    return () => { controller.abort(); clearTimeout(timer); document.removeEventListener("visibilitychange", onVisibility); };
  }, [chosenFamily, active, tick, recordRunsSuccess, recordRunsFailure, resetRunsPoll]);
  const livePerfNow = performance.now();
  const collectors = collectorsPoll.data;
  const history = runsPoll.data?.history ?? [];
  const run = runsPoll.data?.run ?? null;
  const { collectorsFresh, runsFresh, readyFresh, ready, initialLoadFailed } = evaluateReimportFreshness({ collectorsPoll, runsPoll, manual, livePerfNow });
  const running = !!run && (run.inspecting === true || run.applying);
  const anotherRunning = history.some(r => r.run_id !== active?.id && (r.inspecting || r.applying));
  const inspection = run ? phaseValue(run, "inspection") : "";
  const application = run ? phaseValue(run, "application") : "";
  const frozen = !!active || busy;
  const codeList = codes.split(/[\s,]+/).filter(Boolean);
  function preview() {
    try {
      const selected = codeList.map(code => ({ venue, period, code: code.toUpperCase(), start: start.replaceAll("-", ""), target: target.replaceAll("-", "") }));
      validateCoordinates(selected); setPlan(selected); setError("");
    } catch (cause) { setPlan([]); setError((cause as Error).message); }
  }
  function addCode(raw: string) {
    const code = raw.trim().toUpperCase();
    if (!code) return;
    setCodes(previous => {
      const list = previous.split(/[\s,]+/).filter(Boolean);
      if (list.includes(code)) return previous;
      return [...list, code].join(", ");
    });
    setPlan([]); setManual([false, false, false]);
  }
  function removeCode(code: string) {
    setCodes(previous => previous.split(/[\s,]+/).filter(item => item && item !== code).join(", "));
    setPlan([]); setManual([false, false, false]);
  }
  async function searchSymbolNames() {
    const text = symbolQuery.trim();
    if (!text) return;
    const sequence = ++symbolSearchSeq.current;
    setSymbolSearching(true);
    try {
      const found = await searchTargetSymbols(market, text);
      if (sequence !== symbolSearchSeq.current) return;
      setSymbolMatches(found.slice(0, 10));
    } catch {
      if (sequence === symbolSearchSeq.current) setSymbolMatches([]);
    } finally {
      if (sequence === symbolSearchSeq.current) setSymbolSearching(false);
    }
  }
  async function perform(action: "drain" | "resume" | "stop" | "inspect" | "apply" | "receive" | "resume-inspect") {
    if (gate.current) return; gate.current = true;
    const revision = epoch.current; setBusy(true); setConfirm(null); setError(""); setNotice("");
    try {
      if (action === "drain") {
        await collectorAction("drain", ""); setNotice("수집 일시 정지를 요청했습니다. 서버의 정지 완료 확인을 기다려 주세요.");
      } else if (action === "resume") {
        await collectorAction("resume", ""); setNotice("수집 재개를 요청했습니다. 상태를 다시 확인합니다.");
      } else if (action === "receive") {
        if (!active || !run || chosenFamily !== "period-reset" || application !== "complete" || !ready || run.unsettled_count !== 0 || !run.coordinates || run.coordinates.length !== plan.length || !plan.every(c => run.coordinates!.includes(resetPath(c)))) throw new Error("수신 대상을 확인해 주세요.");
        validateCoordinates(plan);
        await collectorAction("resume", "");
        for (const c of plan) {
          const epochDate = (date: string) => Date.parse(`${date.slice(0, 4)}-${date.slice(4, 6)}-${date.slice(6, 8)}T00:00:00Z`) / 1000;
          await withOpsSession(() => apiPost("/api/candles/ingestion/registrations", { asset: c.venue === "us" ? "equity_us" : c.venue === "index/krx" ? "index_kr" : "equity_kr", market: c.venue === "index/krx" ? "krx" : c.venue, symbol: c.code, timeframe: c.period, required_start_ts: epochDate(c.start), required_end_ts: epochDate(c.target) }, { headers: opsAuthHeaders() }));
        }
        setNotice("수신 요청을 등록했습니다. 다른 대기 수집도 함께 허용됩니다. 미수신 건수가 0이 될 때까지 완료가 아닙니다.");
      } else if (action === "stop" && chosenFamily === "period-reset" && application === "complete" && !running) {
        await collectorAction("drain", ""); setNotice("수신 중단을 요청했습니다. 수집기 정지 완료를 확인해 주세요. 다른 수집도 함께 정지합니다.");
      } else {
        if (action !== "stop" && !ready) throw new Error("준비 확인이 필요합니다.");
        if (!active) validateCoordinates(plan);
        if (action === "apply" && (running || !approvedHash || approvedHash !== run?.artifact_sha256)) throw new Error("검사 결과가 바뀌었습니다. 다시 확인해 주세요.");
        const id = active?.id ?? (family === "period-reset" ? `ui-${safeRandomUUID()}` : "");
        const response = await maintenanceAction(chosenFamily, action === "resume-inspect" ? "inspect" : action, "", id, action === "apply" ? approvedHash : action === "stop" && chosenFamily === "period-reset" ? run?.artifact_sha256 ?? "" : "", active ? [] : plan);
        if (revision !== epoch.current) return;
        if (!active && response.run_id) {
          storedPlans.set(planKey(chosenFamily, response.run_id), plan.map(item => ({ ...item })));
          setActive({ family, id: response.run_id });
        }
        setNotice(action === "stop" ? "중단을 요청했습니다. 현재 처리의 저장 반영 후 중단 여부를 확인합니다. 이미 적용한 자료와 백업은 보존됩니다." : "요청을 접수했습니다. 아래 서버 상태로 진행을 확인합니다.");
      }
      setCollectorTick(t => t + 1); setTick(t => t + 1);
    } catch (cause) {
      if (revision === epoch.current) {
        setUnknown(action !== "drain" && action !== "resume");
        if (action === "drain" || action === "resume") resetCollectorsPoll();
        else {
          resetRunsPoll();
          if (action === "receive" || action === "stop") resetCollectorsPoll();
        }
        setError(`${formatOperatorError(cause)} 결과는 미확인입니다. 작업 목록에서 같은 작업을 조회한 뒤 계속하세요.`);
        if (action === "receive") setNotice("수집이 이미 허용되었을 수 있습니다. 상단에서 수집 일시 정지 → 정지 완료 확인 → 기존 작업에서 같은 작업 열기 순서로 확인하세요. 준비 확인 후 고정 범위 수신을 다시 시작하세요. 등록된 일부 대상은 그대로 남습니다.");
        setCollectorTick(t => t + 1); setTick(t => t + 1);
      }
    } finally { gate.current = false; setBusy(false); }
  }
  function selectRun(id: string) {
    try {
      const saved = storedPlans.get(planKey(chosenFamily, id));
      if (saved) { const restored = saved.map(item => ({ ...item })) as ReimportCoordinate[]; validateCoordinates(restored); restorePlan(restored); }
      else setPlan([]);
    } catch { setPlan([]); }
    setManual([false, false, false]); setActive({ family: chosenFamily, id }); setUnknown(false); resetRunsPoll(); setNotice("기존 작업을 조회합니다. 수신 범위는 원래 계획과 대조해 주세요.");
  }
  useEffect(() => {
    const channels = [collectorsPoll, runsPoll];
    const remaining = channels.flatMap(channel => {
      if (channel.data === null || channel.failed || channel.failureSincePerfMs !== null || channel.lastSuccessPerfMs === null) return [];
      const left = 15_000 - (performance.now() - channel.lastSuccessPerfMs);
      return left > 0 ? [left + 1] : [];
    });
    if (remaining.length === 0) return;
    const timer = window.setTimeout(() => setFreshnessTick(value => value + 1), Math.min(...remaining));
    return () => window.clearTimeout(timer);
  }, [collectorsPoll.data, collectorsPoll.failed, collectorsPoll.failureSincePerfMs, collectorsPoll.lastSuccessPerfMs, runsPoll.data, runsPoll.failed, runsPoll.failureSincePerfMs, runsPoll.lastSuccessPerfMs]);
  const completed = run && !running && application === "complete" && run.unsettled_count === 0 && (chosenFamily === "reimport" ? run.settled_count === run.coordinate_count && run.applied_count === run.coordinate_count && run.failed_count === 0 : run.unreceived_count === 0);
  const permanentFailures = run?.permanent_failure_count ?? 0;
  const appliedWithPermanentFailures = chosenFamily === "reimport" && run && !running && application === "complete"
    && permanentFailures > 0 && permanentFailures === run.ineligible_count
    && run.unsettled_count === 0 && run.failed_count === 0
    && run.settled_count > 0 && run.applied_count === run.settled_count
    && run.settled_count + permanentFailures === run.coordinate_count;
  const allConfirmed = manual.every(Boolean);
  const confirmText = confirm === "apply" ? "검사한 데이터로 교체할까요?"
    : confirm === "receive" ? "고정 범위의 수신을 허용할까요?"
    : confirm === "resume-inspect" ? "같은 데이터 검사를 이어받을까요?"
    : family === "reimport" ? "새로 받을 데이터 검사를 시작할까요?" : "초기화 대상을 검사할까요?";
  const confirmDescription = confirm === "apply" ? "검사 당시 고정한 자료를 적용합니다. 원본 보관과 저장 반영 결과를 확인해야 합니다."
    : confirm === "receive" ? "수집기 정지가 풀리며 다른 대기 수집도 시작될 수 있습니다."
    : chosenFamily === "reimport" ? "공급자에게 실제 조회를 보내 새로 받을 데이터를 모읍니다. 교체는 검사 결과를 본 뒤 별도로 실행합니다."
    : "대상 파일과 재확보 가능성을 검사합니다. 초기화는 별도로 확인합니다.";
  return <div className="mr-page mr-page--narrow mr-stack">
    <DataStatusTabs active="reimport" />
    {initialLoadFailed ? (
      <div className="mr-inline-controls" role="status">
        <span>다시 받기 상태를 불러오지 못했어요</span>
        <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { resetCollectorsPoll(); resetRunsPoll(); setCollectorTick(t => t + 1); setTick(t => t + 1); }}>다시 시도</button>
      </div>
    ) : (
      <>
        <p className="mr-data-summary-line">
          수정주가 변동이나 누락 구간을 증권사 원본에서 다시 받아 교체합니다. 진행하면 <strong>기존 데이터 백업 → 수집 잠시 멈춤 → 새로 받아 검사 → (확인) → 교체 → 수집 재개</strong> 순서로 자동으로 진행합니다. 문제가 생기면 기존 데이터를 그대로 둡니다.
        </p>

        {error && <ErrorNotice message={error} />}
        {collectorsPoll.failed && collectorsPoll.pendingError && !initialLoadFailed ? <p role="status" className="ds-muted mr-status-line">{collectorsPoll.pendingError} · {lastSuccessLabel(collectorsPoll.lastSuccessAtMs)}</p> : null}
        {runsPoll.failed && runsPoll.pendingError && !initialLoadFailed ? <p role="status" className="ds-muted mr-status-line">{runsPoll.pendingError} · {lastSuccessLabel(runsPoll.lastSuccessAtMs)}</p> : null}
        {notice && <p role="status" className="ds-muted mr-status-line">{notice}</p>}

        <div className="mr-wizard">
          {/* 1단계 */}
          <section className="mr-wizard-step" aria-labelledby="reimport-step-1">
            <div className="mr-wizard-step-head">
              <span className="mr-step-num">1</span>
              <h2 id="reimport-step-1">다시 받을 대상 확인</h2>
              {prefilled ? <span className="ds-badge ds-badge--muted">알림에서 넘어온 대상</span> : null}
            </div>
            {prefilled ? <div className="mr-banner mr-banner--info">
              <p className="mr-muted">수정주가 변동 감지나 종목 퀵 체크에서 넘어온 종목·주기입니다. 시장·거래소·기간을 확인한 뒤 대상을 확인해 주세요.</p>
            </div> : null}
            <div className="mr-row mr-row--end">
              <label className="ds-stack">시장 <select aria-label="재적재 시장" className="ds-select" disabled={frozen} value={market} onChange={e => { const next = e.target.value === "us" ? "us" : "kr"; setMarket(next); setVenue(next === "us" ? "us" : "krx"); setPeriod("D"); setCodes(""); setPlan([]); setManual([false, false, false]); setConfirm(null); }}><option value="kr">국내 주식</option><option value="us">미국 주식</option></select></label>
              <label className="ds-stack">거래소 <select aria-label="재적재 거래소" className="ds-select" disabled={frozen} value={venue} onChange={e => { setVenue(e.target.value); setPlan([]); setManual([false, false, false]); }}>{market === "us" ? <option value="us">미국 정규장</option> : <><option value="krx">한국거래소</option><option value="nxt">넥스트레이드</option><option value="unified">통합</option><option value="index/krx">한국거래소 지수</option></>}</select></label>
              <label className="ds-stack">봉 주기 <select aria-label="재적재 봉 주기" className="ds-select" disabled={frozen} value={period} onChange={e => { setPeriod(e.target.value); setPlan([]); setManual([false, false, false]); }}>{(market === "us" || period === "1m" ? ["1m", "D", "W", "M", "Y"] : ["D", "W", "M", "Y"]).map(p => <option key={p} value={p}>{candlePeriodLabel(p)}</option>)}</select></label>
              <label className="ds-stack">시작일 <input aria-label="재적재 시작일" className="ds-input" type="date" disabled={frozen} value={start} onChange={e => { setStart(e.target.value); setPlan([]); setManual([false, false, false]); }} /></label>
              <label className="ds-stack">마지막 기간 <input aria-label="재적재 마지막 기간" className="ds-input" type="date" disabled={frozen} value={target} onChange={e => { setTarget(e.target.value); setPlan([]); setManual([false, false, false]); }} /></label>
            </div>
            <div className="mr-stack">
              <div className="mr-chip-row" aria-label="선택한 종목 코드">
                {codeList.length === 0 ? <span className="mr-caption">아직 선택한 종목이 없어요. 종목 이름을 검색하거나 코드를 직접 추가하세요.</span> : null}
                {codeList.map(code => (
                  <span key={code} className="mr-chip">
                    {code}
                    <button type="button" className="ds-btn ds-btn--ghost ds-btn--xs" aria-label={`${code} 제거`} disabled={frozen} onClick={() => removeCode(code)}>✕</button>
                  </span>
                ))}
              </div>
              <form className="mr-inline-controls" onSubmit={e => { e.preventDefault(); void searchSymbolNames(); }}>
                <input className="ds-input mr-reason-input" aria-label="종목 이름·코드 검색" placeholder="종목 이름·코드 검색" value={symbolQuery} disabled={frozen} onChange={e => { setSymbolQuery(e.target.value); setSymbolMatches([]); }} />
                <button type="submit" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={frozen || !symbolQuery.trim() || symbolSearching}>종목 검색</button>
                <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={frozen || !symbolQuery.trim()} onClick={() => { addCode(symbolQuery); setSymbolQuery(""); setSymbolMatches([]); }}>코드로 추가</button>
              </form>
              {symbolSearching ? <span className="mr-caption">찾는 중…</span> : null}
              {symbolMatches.length > 0 ? <div className="mr-chip-row" role="group" aria-label="종목 검색 결과">{symbolMatches.map(match => <button key={match.code} type="button" className="mr-chip" disabled={frozen} onClick={() => { addCode(match.code); setSymbolQuery(""); setSymbolMatches([]); }}>{match.name} {match.code}</button>)}</div> : null}
            </div>
            <small className="ds-muted">주봉은 월요일, 월봉은 1일, 연봉은 1월 1일 기준입니다. 미국 주식 날짜는 뉴욕 현지 날짜이며, 1분봉은 전 세션 이력입니다. 닫히지 않은 기간은 서버가 보류할 수 있습니다.</small>
            <div className="mr-row"><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={frozen} onClick={preview}>대상 확인</button>{active && <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy || running || unknown} onClick={() => { setActive(null); setPlan([]); setManual([false, false, false]); }}>새 대상 준비</button>}</div>
            {plan.length > 0 && <div className="mr-table-scroll"><table className="ds-table"><thead><tr><th>종목</th><th>거래소</th><th>주기</th><th>시작</th><th>마지막</th></tr></thead><tbody>{plan.map(c => <tr key={resetPath(c)}><td><strong>{nameOf(c.venue === "us" ? "us" : "kr", c.code) || c.code}</strong>{nameOf(c.venue === "us" ? "us" : "kr", c.code) && <small className="ds-muted"><br />{c.code}</small>}</td><td>{candleMarketLabel(c.venue)}</td><td>{candlePeriodLabel(c.period)}</td><td>{c.start}</td><td>{c.target}</td></tr>)}</tbody></table></div>}
          </section>

          {/* 2단계 */}
          <section className="mr-wizard-step" aria-labelledby="reimport-step-2">
            <div className="mr-wizard-step-head">
              <span className="mr-step-num">2</span>
              <h2 id="reimport-step-2">안전 점검 및 수집 일시 정지</h2>
              <span className={`ds-badge ${collectors?.drained ? "ds-badge--success" : "ds-badge--muted"}`}>{collectors?.drained ? "수집 일시 정지 완료" : "수집 일시 정지 필요"}</span>
            </div>
            <div className="mr-banner mr-banner--info">
              <div className="mr-banner-body">
                <p className="mr-muted">다시 받기 전에 기존 저장 데이터는 자동으로 백업되며, 문제가 생기면 복구 경로를 안내합니다. 새로 받는 동안 다른 수집 작업이 겹치지 않도록 수집을 잠시 멈춘 뒤 진행합니다.</p>
                <p className="mr-caption">자동 백업 · 복구 경로: 다시 받기 작업 기록과 기존 보관 자료를 유지한 채 교체합니다.</p>
              </div>
            </div>
            <CollectorControlBar collectors={collectors} fresh={collectorsFresh} busy={busy} summaryPausedFallback={false} onDrain={() => void perform("drain")} onResume={() => void perform("resume")} onRefresh={() => { setCollectorTick(t => t + 1); setTick(t => t + 1); }} />
            <label className="mr-check-label">
              <input type="checkbox" checked={allConfirmed} disabled={busy || running} onChange={e => setManual([e.target.checked, e.target.checked, e.target.checked])} />
              <span>선택한 구간의 봉 데이터를 증권사에서 새로 받아 교체합니다. 자동 백업과 복구 경로 안내를 확인했습니다.</span>
            </label>
            <small className="ds-muted">수집 일시 정지가 완료되고 위 확인을 마치면 3단계에서 새로 받은 데이터 검사를 시작할 수 있습니다.</small>
          </section>

          {/* 3단계 */}
          <section className={`mr-wizard-step ${plan.length > 0 ? "is-active" : ""}`} aria-labelledby="reimport-step-3">
            <div className="mr-wizard-step-head">
              <span className="mr-step-num">3</span>
              <h2 id="reimport-step-3">새로 받은 데이터 검사 및 교체</h2>
            </div>
            <div className="mr-flow" aria-label="다시 받기 진행 단계">
              {FLOW_STEPS.map((step, index) => (
                <span key={step} className={`mr-flow-step ${inspection === "complete" && index <= 2 ? "is-done" : application === "complete" && index >= 4 ? "is-done" : index === 2 && inspection === "applying" ? "is-active" : index === 4 && application === "applying" ? "is-active" : ""}`}>
                  {index + 1}. {step}
                </span>
              ))}
            </div>
            <small className="ds-muted">문제가 생기면 기존 데이터를 그대로 둡니다.</small>
            <div className="mr-row">
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!ready || busy || !!active || !plan.length || unknown || anotherRunning} onClick={() => setConfirm("inspect")}>{family === "reimport" ? "새로 받을 데이터 검사 시작…" : "초기화 대상 검사…"}</button>
              {!active && <small className="ds-muted">1단계에서 대상을 확인하고 2단계에서 수집 일시 정지와 확인을 마치면 활성화됩니다.</small>}
            </div>
            {active && <>
              <div className="mr-row mr-row--between">
                <strong>{!runsFresh ? "상태를 확인하고 있어요" : completed ? "다시 받기 완료" : run?.stopped ? "중단 확인 · 미완료" : run?.stop_requested ? "중단 요청 · 저장 반영 중" : running ? "처리 중" : application === "failed" ? "적용 실패 · 미완료" : appliedWithPermanentFailures ? "정상 대상 적용 완료 · 영구 실패 제외" : application === "complete" ? chosenFamily === "period-reset" ? "초기화 완료 · 수신 미완료" : "일부 제외 · 미완료" : inspection === "failed" ? "데이터 검사 실패 · 미완료" : "다음 단계 확인"}</strong>
                <details className="mr-details"><summary>작업 참조</summary><code>{active.id}</code></details>
              </div>
              <div className="mr-kv-grid">
                {[["대상", run?.coordinate_count], ["적용", chosenFamily === "reimport" ? run?.applied_count : run?.settled_count], ["저장 반영 완료", run?.settled_count], ["저장 반영 중", run?.unsettled_count], ...(chosenFamily === "period-reset" ? [["미수신", run?.unreceived_count]] : [["검사 부적격", inspection === "complete" ? run?.ineligible_count : undefined], ["영구 실패", run?.permanent_failure_count]])].map(([label, value]) => <div key={String(label)}><small className="ds-muted">{label}</small><div className="mr-kv-value">{value ?? "—"}</div></div>)}
              </div>
              {run && <>{chosenFamily === "reimport" && <label className="mr-progress-label">새로 받은 데이터 검사 <progress className="mr-progress" max={Math.max(1, run.coordinate_count)} value={run.inspected_count ?? 0} /> {run.inspected_count ?? "—"} / {run.coordinate_count}</label>}<label className="mr-progress-label">{chosenFamily === "period-reset" ? "초기화 저장 반영" : "적용 저장 반영"} <progress className="mr-progress" max={Math.max(1, run.coordinate_count)} value={run.settled_count} /> {run.settled_count} / {run.coordinate_count}</label>{chosenFamily === "period-reset" && <label className="mr-progress-label">실제 수신 <progress className="mr-progress" max={Math.max(1, run.coordinate_count)} value={run.unreceived_count === undefined ? 0 : run.coordinate_count - run.unreceived_count} /> {run.unreceived_count === undefined ? "미확인" : `${run.coordinate_count - run.unreceived_count} / ${run.coordinate_count}`}</label>}</>}
              <small className="ds-muted">적용·초기화 완료와 전체 이력 수신 완료는 다릅니다. 중단은 현재 페이지·종목·봉 주기의 저장 반영 뒤에 확인되며 적용한 자료를 되돌리지 않습니다.</small>
              <div className="mr-row">
                <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!ready || busy || running || unknown || chosenFamily !== "reimport" || application === "complete"} onClick={() => setConfirm("resume-inspect")}>같은 데이터 검사 이어받기…</button>
                <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!ready || busy || running || unknown || !run?.artifact_sha256 || inspection !== "complete" || completed || (chosenFamily === "reimport" && !run?.eligible_count)} onClick={() => { setApprovedHash(run?.artifact_sha256 ?? ""); setConfirm("apply"); }}>{chosenFamily === "reimport" ? "검사한 데이터로 교체…" : "검사한 대상 초기화…"}</button>
                {chosenFamily === "period-reset" && <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!ready || busy || running || unknown || application !== "complete" || !plan.length || !run?.unreceived_count} onClick={() => setConfirm("receive")}>고정 범위 수신 시작…</button>}
                <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={!run || busy || run.stopped || !runsFresh} onClick={() => void perform("stop")}>다시 받기 중단</button>
              </div>
              {chosenFamily === "period-reset" && <div className="ds-caption">
                <p>수신 시작은 먼저 수집기 정지를 풀고 대상을 차례로 등록합니다. 다른 대기 수집도 함께 시작될 수 있으며, 등록 중 실패해도 수집기는 자동으로 멈추지 않습니다.</p>
                <strong>중단·실패 뒤 다시 시작하는 순서</strong>
                <ol>
                  <li>상단의 수집 일시 정지를 누르고 수집기 정지 완료를 확인하세요. 다른 수집도 함께 멈춥니다.</li>
                  <li>기존 작업에서 같은 작업을 열어 고정한 대상·미수신 건수를 확인하세요. 이미 적용한 자료와 등록된 대상은 남아 있습니다.</li>
                  <li>안전 점검 확인 항목을 다시 점검한 뒤 고정 범위 수신 시작을 누르세요. 미수신 0건을 확인해야 완료입니다.</li>
                </ol>
              </div>}
              {run?.coordinate_failures && run.coordinate_failures.length > 0 && <div className="mr-table-scroll"><table className="ds-table"><caption>검사에서 제외한 대상</caption><thead><tr><th>종목</th><th>주기</th><th>실패 이유</th></tr></thead><tbody>{run.coordinate_failures.map(f => <tr key={resetPath(f.coordinate)}><td>{f.coordinate.code}</td><td>{candlePeriodLabel(f.coordinate.period)}</td><td>{f.reason}</td></tr>)}</tbody></table></div>}
            </>}
          </section>
        </div>

        <ConfirmDialog
          open={confirm !== null}
          title={confirmText}
          description={confirmDescription}
          confirmLabel={busy ? "처리 중…" : "확인하고 실행"}
          cancelLabel="취소"
          busy={busy}
          onCancel={() => setConfirm(null)}
          onConfirm={() => { if (confirm) void perform(confirm); }}
        />

        <section className="ds-card mr-card mr-stack"><h2 className="mr-section-title">기존 다시 받기 작업</h2><small className="ds-muted">브라우저를 닫아도 서버 작업은 중단되지 않습니다. 응답이 끊겼다면 같은 작업부터 조회합니다.</small>
          {runsPoll.failed && runsPoll.data === null ? (
            <div className="mr-inline-controls" role="status">
              <span>작업 목록을 확인하지 못했어요</span>
              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => { resetRunsPoll(); setTick(t => t + 1); }}>다시 시도</button>
            </div>
          ) : !runsFresh ? <div className="mr-skeleton-block" aria-busy="true" aria-label="작업 목록을 준비하고 있어요"><span className="mr-skeleton-line mr-skeleton-line--wide" /><span className="mr-skeleton-line mr-skeleton-line--short" /></div> : history.length === 0 ? <p className="mr-status-line">기록된 작업이 없습니다.</p> : <div className="mr-table-scroll"><table className="ds-table"><thead><tr><th>작업</th><th>대상</th><th>저장 반영</th><th>상태</th><th>조회</th></tr></thead><tbody>{history.map((h, index) => <tr key={h.run_id}><td>{chosenFamily === "reimport" ? "데이터" : "기간봉"} 작업 {index + 1}</td><td>{h.coordinate_count}</td><td>{h.settled_count}</td><td>{phaseValue(h, "application") === "complete" && h.unsettled_count === 0 && (chosenFamily === "period-reset" ? h.unreceived_count === 0 : h.ineligible_count === 0 && h.settled_count === h.coordinate_count) ? "다시 받기 완료" : h.stopped ? "중단" : h.inspecting || h.applying ? "처리 중" : phaseValue(h, "application") === "complete" && (chosenFamily === "period-reset" ? h.unreceived_count !== 0 : h.ineligible_count !== 0 || h.settled_count !== h.coordinate_count) ? "일부 미완료" : phaseLabel[phaseValue(h, "application")] ?? "대기"}</td><td><button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" disabled={busy} onClick={() => selectRun(h.run_id)}>열기</button></td></tr>)}</tbody></table></div>}
        </section>
      </>
    )}
  </div>;
}
