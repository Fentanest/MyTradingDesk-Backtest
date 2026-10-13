"use client";

// F1 A1·B — 소켓 대신 LS·한투 앱키 기준으로 실시간 구독을 보여 준다(사용자 요구 9/23).
// 키마다 세션 사용/한도, 체결·호가·시장 칸, 종목(봇 사용 표시)과 다른 키로 옮기기.
// 이동은 게이트웨이가 남은 칸(이동 대기 포함)을 검사하고, 다음 재접속 때 반영된다.
import { useCallback, useEffect, useState } from "react";

import {
  assignRealtimeSymbol,
  getRealtimeKeys,
  realtimeFillNoticeLabel,
  realtimeKeyFreeSlots,
  realtimeKeyProvider,
  realtimeKeySlotTotals,
  realtimeKeyStateLabel,
  realtimeMoveCost,
  realtimeMoveTargets,
  realtimePendingMove,
  realtimeUnsupportedAssignment,
  reconnectRealtimeFeed,
  type RealtimeKeyReport,
  type RealtimeKeysResponse,
} from "@/lib/api/realtime-keys";

function keyTitle(key: RealtimeKeyReport) {
  const provider = realtimeKeyProvider(key) === "kis" ? "한투" : "LS";
  // 9/24: 주문 키가 #1(주문·구독 겸용), 추가 구독 키는 #2부터. 이름은 피드가 번호를 붙여 보낸다.
  if (key.order) return `${provider} · ${key.name} (주문/구독 겸용)`;
  // 주문 비밀키 없이 구독 키에만 주문 키와 같은 값을 넣은 경우(한투)
  if (key.shared_with_order) return `${provider} · ${key.name} (주문 키와 같은 키 — 주문/구독 겸용)`;
  return `${provider} · ${key.name} (구독 전용)`;
}

export function MoveSelect({
  symbolId,
  label,
  keys,
  assignments,
  busy,
  onMove,
}: {
  symbolId: string;
  label: string;
  keys: RealtimeKeyReport[];
  assignments: Record<string, string> | null | undefined;
  busy: boolean;
  onMove: (symbolId: string, key: string) => void;
}) {
  const pinned = assignments?.[symbolId] ?? "";
  const unsupportedPin = realtimeUnsupportedAssignment(symbolId, pinned);
  const targets = realtimeMoveTargets(keys, symbolId);
  const pinnedKnown = !pinned || unsupportedPin || targets.some((target) => target.id === pinned);
  return (
    <select aria-label={`${label} 키 선택`} disabled={busy} value={unsupportedPin ? "" : pinned} onChange={(event) => onMove(symbolId, event.target.value)}>
      <option value="">자동 배정</option>
      {!pinnedKnown ? <option value={pinned}>{pinned} (없는 키)</option> : null}
      {targets.map((target) => {
        const cost = realtimeMoveCost(keys, target, symbolId);
        const free = realtimeKeyFreeSlots(keys, target, assignments, symbolId);
        const full = cost > 0 && free < cost;
        return (
          <option key={target.id} value={target.id} disabled={full && target.id !== pinned}>
            {keyTitle(target)} · 남은 {Math.max(0, free)}칸{cost > 0 ? ` (필요 ${cost})` : ""}{full ? " — 부족" : ""}
          </option>
        );
      })}
    </select>
  );
}

export function PendingBadge({ keys, assignments, symbolId }: { keys: RealtimeKeyReport[]; assignments: Record<string, string> | null | undefined; symbolId: string }) {
  const pending = realtimePendingMove(keys, assignments, symbolId);
  if (!pending) return null;
  const target = keys.find((key) => key.id === pending.target);
  return (
    <span className={`ds-badge ${pending.missing || pending.unsupported ? "ds-badge--down" : "ds-badge--muted"}`}>
      {pending.unsupported ? `저장된 배정 ${pending.target} 무시: 미장은 LS 전용` : pending.missing ? `배정 키 없음(${pending.target})` : `이동 대기 → ${target ? keyTitle(target) : pending.target}`}
    </span>
  );
}

export function RealtimeFillNoticeStatus({ keyReport }: { keyReport: RealtimeKeyReport }) {
  return <div className="ds-muted" style={{ fontSize: 11, marginTop: 4 }}>{realtimeFillNoticeLabel(keyReport)}</div>;
}

export function RealtimeKeyPanel({ feedStatus, recentErrors }: { feedStatus?: string; recentErrors?: number }) {
  const [data, setData] = useState<RealtimeKeysResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmReconnect, setConfirmReconnect] = useState(false);

  const load = useCallback(async () => {
    try {
      setData(await getRealtimeKeys());
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 15_000);
    // 다른 탭에서 옮긴 결과를 이 탭으로 돌아오자마자 보이게 한다.
    const onFocus = () => void load();
    const onVisible = () => {
      if (document.visibilityState === "visible") void load();
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [load]);

  const keys = data?.keys ?? [];
  const assignments = data?.assignments;
  const lsCount = keys.filter((key) => key.active && realtimeKeyProvider(key) === "ls").length;
  const kisCount = keys.filter((key) => key.active && realtimeKeyProvider(key) === "kis").length;
  const pendingMoves = Number(data?.demand?.demand_pending_moves ?? 0);
  const pendingRemovals = Number(data?.demand?.demand_pending_removals ?? 0);
  const overflow = Number(data?.demand?.demand_overflow_symbols ?? 0);
  const displayedSymbols = new Set([
    ...(data?.overflow ?? []),
    ...keys.flatMap((key) => (key.sessions ?? []).flatMap((session) => (session.symbols ?? []).map((symbol) => symbol.id))),
  ]);
  const unreportedUnsupportedPins = Object.entries(assignments ?? {}).filter(
    ([symbolId, keyId]) => realtimeUnsupportedAssignment(symbolId, keyId) && !displayedSymbols.has(symbolId),
  );

  const move = async (symbol: string, key: string) => {
    setBusy(true);
    try {
      // 저장 직전 최신 상태로 다시 읽는다 — 다른 탭에서 이미 옮겼을 수 있다.
      const latest = await getRealtimeKeys();
      setData(latest);
      await assignRealtimeSymbol(symbol, key);
      const target = (latest.keys ?? []).find((candidate) => candidate.id === key);
      const orderbookNote =
        target && realtimeMoveCost(latest.keys ?? [], target, symbol) === 1
          ? " 실전 봇 종목이 아니면 호가는 데스크에서 연 동안만 예약칸으로 받습니다."
          : "";
      setNotice(`${symbol} → ${target ? keyTitle(target) : key || "자동 배정"} 저장했습니다. 몇 초 안에 반영됩니다(옮길 키의 세션이 닫혀 있으면 다음 재접속 때).${orderbookNote}`);
      await load();
    } catch (err) {
      setNotice(`이동 실패: ${err instanceof Error ? err.message : String(err)}`);
      await load();
    } finally {
      setBusy(false);
    }
  };

  const applyNow = async () => {
    // 모든 세션이 잠깐 끊기므로 두 번 눌러야 실행한다(브라우저 확인창은 쓰지 않는다).
    if (!confirmReconnect) {
      setConfirmReconnect(true);
      setNotice("모든 실시간 세션이 몇 초간 끊겼다가 다시 연결됩니다. 반영하려면 한 번 더 누르세요.");
      return;
    }
    setConfirmReconnect(false);
    setBusy(true);
    try {
      const result = await reconnectRealtimeFeed();
      setNotice(result.status === "ok" ? "피드를 다시 연결했습니다. 이동·해제가 반영됩니다." : `재접속 실패: ${result.error ?? result.status}`);
      await load();
    } catch (err) {
      setNotice(`재접속 실패: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="ds-card" style={{ padding: 16, marginTop: 14, minWidth: 0, maxWidth: "100%" }} aria-label="실시간 키 현황">
      <div className="ds-row" style={{ flexWrap: "wrap", gap: 8 }}>
        <h2 style={{ margin: 0 }}>실시간 키 현황</h2>
        {/* 시스템 현황을 아직 못 받았으면 "확인 중" — 받지 못한 것을 "unavailable" 로 단정하지 않는다. */}
        <span className={`ds-badge ${feedStatus === "healthy" ? "ds-badge--up" : feedStatus ? "ds-badge--down" : "ds-badge--muted"}`}>{feedStatus ?? "확인 중"}</span>
        <span className="ds-data-sm">LS 키 {lsCount}개</span>
        <span className="ds-data-sm">한투 키 {kisCount}개</span>
        <span className={`ds-data-sm ${overflow > 0 ? "ds-down" : ""}`}>용량 초과 미구독 {overflow}</span>
        <span className={`ds-data-sm ${(recentErrors ?? 0) > 0 ? "ds-down" : ""}`}>최근 오류 {recentErrors ?? 0}</span>
      </div>
      <p className="ds-caption" style={{ marginTop: 6 }}>
        LS는 2026-10-01부터 앱키당 세션 3개·세션당 구독 200건(체결·호가 각 1건)만 허용합니다. 세션마다 195건까지 쓰고 5칸은 데스크에서 연 종목의 호가용으로 남깁니다.
        한투는 키당 세션 1개·세션당 41건(9/24 실측) 중 #1은 체결통보 2건·데스크 호가 1칸을 빼고 종목에 38건, 다른 키는 데스크 호가 1칸을 빼고 40건을 씁니다. 종목은 체결 1칸, 실전 봇 종목만 호가 1칸을 더 씁니다(LS·한투 같음).
        미장 시세·호가는 LS 전용입니다. 저장된 미장→한투 배정은 무시되며 자동 삭제하지 않습니다. 한투 주문 키 #1의 체결통보는 유지됩니다. 추가 구독 키는 #2부터입니다.
        {pendingMoves + pendingRemovals > 0 ? ` 반영 대기: 이동 ${pendingMoves} · 해제 ${pendingRemovals}.` : ""}
      </p>
      <div className="ds-row" style={{ gap: 8, flexWrap: "wrap" }}>
        <button type="button" className={`ds-btn ds-btn--sm${confirmReconnect ? " ds-btn--danger" : ""}`} disabled={busy} onClick={() => void applyNow()}>
          {confirmReconnect ? "확인: 지금 재접속" : "지금 재접속해 반영"}
        </button>
        {confirmReconnect ? (
          <button type="button" className="ds-btn ds-btn--sm ds-btn--ghost" onClick={() => { setConfirmReconnect(false); setNotice(null); }}>
            취소
          </button>
        ) : null}
        <span className="ds-muted" style={{ fontSize: 11 }}>{data?.apply}</span>
      </div>
      {error ? <div className="ds-negative" role="alert" style={{ marginTop: 8 }}>키 현황을 읽지 못했습니다: {error}</div> : null}
      {notice ? <div className="ds-muted" role="status" style={{ marginTop: 8 }}>{notice}</div> : null}
      {/* minmax(0,1fr)·minWidth 0: 넓은 표가 카드를 화면 밖으로 밀지 않고 표 안에서만 가로 스크롤한다(400px). */}
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", gap: 10, marginTop: 10 }}>
        {keys.map((key) => {
          const totals = realtimeKeySlotTotals(key);
          return (
            <article key={key.id} className="ds-card ds-card--sunken" style={{ padding: 10, minWidth: 0 }} aria-label={`키 ${key.name}`}>
              <div className="ds-row" style={{ flexWrap: "wrap", gap: 8 }}>
                <strong>{keyTitle(key)}</strong>
                <span className={`ds-badge ${key.active && !key.error ? "ds-badge--muted" : "ds-badge--down"}`}>
                  {realtimeKeyStateLabel(key)}
                </span>
                <span className="ds-data-sm">세션 {key.sessions_used}/{key.session_limit}</span>
                <span className="ds-data-sm">칸 {totals.registrations}/{totals.budget || "—"}</span>
                <span className="ds-data-sm">남은 {Math.max(0, realtimeKeyFreeSlots(keys, key, assignments))}칸</span>
                <span className="ds-data-sm">체결 {totals.trade}</span>
                <span className="ds-data-sm">호가 {totals.orderbook}</span>
                {totals.market > 0 ? <span className="ds-data-sm">시장 단위 {totals.market}</span> : null}
                <span className="ds-data-sm">종목 {totals.symbols}</span>
              </div>
              {(key.id === "ls:0" || key.id === "kis:0") ? (
                <RealtimeFillNoticeStatus keyReport={key} />
              ) : null}
              {(key.sessions ?? []).filter((session) => (session.symbols?.length ?? 0) > 0).map((session) => (
                <div key={session.shard_id} className="ds-table-scroll" style={{ marginTop: 8, maxHeight: 260, maxWidth: "100%", overflowX: "auto" }}>
                  <div className="ds-muted" style={{ fontSize: 11 }}>
                    세션 {session.role === "system" ? "시스템+종목" : "종목"} · {session.connected ? "연결" : "끊김"} · {session.registrations}/{session.budget}
                    {session.desk_orderbook ? ` · 데스크 호가(예약칸): ${session.desk_orderbook.split(",").join(", ")}` : ""}
                  </div>
                  <table className="ds-table">
                    <thead>
                      <tr><th>종목</th><th>시장</th><th>칸</th><th>호가</th><th>봇</th><th>다른 키로</th></tr>
                    </thead>
                    <tbody>
                      {(session.symbols ?? []).map((symbol) => (
                        <tr key={symbol.id}>
                          <td>
                            {symbol.name ? `${symbol.name} · ` : ""}{symbol.code}{" "}
                            <PendingBadge keys={keys} assignments={assignments} symbolId={symbol.id} />
                          </td>
                          <td>{symbol.market}</td>
                          <td title={symbol.orderbook ? "체결 1 + 호가 1" : "체결 1"}>{symbol.orderbook ? 2 : 1}</td>
                          <td>{symbol.orderbook ? "받음" : "—"}</td>
                          <td>{symbol.bot ? (symbol.live ? "실전 봇" : "봇") : "—"}</td>
                          <td>
                            <MoveSelect symbolId={symbol.id} label={symbol.code} keys={keys} assignments={assignments} busy={busy} onMove={(id, target) => void move(id, target)} />
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ))}
            </article>
          );
        })}
        {(data?.overflow?.length ?? 0) > 0 ? (
          <article className="ds-card ds-card--sunken" style={{ padding: 10, minWidth: 0 }} aria-label="용량 초과로 미구독">
            <div className="ds-row" style={{ flexWrap: "wrap", gap: 8 }}>
              <strong>용량 초과로 미구독</strong>
              <span className="ds-badge ds-badge--down">{data?.overflow?.length}종목</span>
              <span className="ds-caption">칸이 남은 키로 옮기면 다음 재접속 때 구독됩니다. 미장은 LS 키만 사용할 수 있습니다.</span>
            </div>
            <div className="ds-table-scroll" style={{ marginTop: 8, maxHeight: 260, maxWidth: "100%", overflowX: "auto" }}>
              <table className="ds-table">
                <thead>
                  <tr><th>종목</th><th>다른 키로</th></tr>
                </thead>
                <tbody>
                  {(data?.overflow ?? []).map((symbolId) => (
                    <tr key={symbolId}>
                      <td>
                        {symbolId} <PendingBadge keys={keys} assignments={assignments} symbolId={symbolId} />
                      </td>
                      <td>
                        <MoveSelect symbolId={symbolId} label={symbolId} keys={keys} assignments={assignments} busy={busy} onMove={(id, target) => void move(id, target)} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </article>
        ) : null}
        {unreportedUnsupportedPins.length > 0 ? (
          <article className="ds-card ds-card--sunken" style={{ padding: 10, minWidth: 0 }} aria-label="무시되는 기존 배정">
            <strong>무시되는 기존 배정</strong>
            {unreportedUnsupportedPins.map(([symbolId]) => (
              <div key={symbolId} className="ds-row" style={{ gap: 8, flexWrap: "wrap", marginTop: 8 }}>
                <span>{symbolId}</span>
                <PendingBadge keys={keys} assignments={assignments} symbolId={symbolId} />
                <MoveSelect symbolId={symbolId} label={symbolId} keys={keys} assignments={assignments} busy={busy} onMove={(id, target) => void move(id, target)} />
              </div>
            ))}
          </article>
        ) : null}
        {!keys.length && !error ? <div className="ds-empty">키 현황이 아직 발행되지 않았습니다.</div> : null}
      </div>
    </section>
  );
}
