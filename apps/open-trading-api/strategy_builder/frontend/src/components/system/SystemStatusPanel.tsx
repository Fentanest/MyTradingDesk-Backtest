"use client";

/**
 * Phase-3 system operations board.
 * N9-13 adds one aggregate line to the existing response; another timer, card,
 * or per-job polling flow was rejected.
 *
 * Status polling is visibility-aware and deliberately low-frequency. Operator
 * tokens live only in this mounted component's memory. Mutation controls use
 * the gateway challenge then E-CTL path; direct worker state and automatic
 * credential pings were rejected. F5 keeps the mechanism unchanged while the
 * UI names the control as candle backfill and explains the Kiwoom live-account
 * exclusion instead of presenting an unexplained disabled action.
 */

import { useCallback, useEffect, useMemo, useState } from "react";

import { BoardShell } from "@/components/board/BoardShell";
import { useDsTheme } from "@/components/board/use-ds-theme";
import {
  getSystemStatus,
  formatOperatorError,
  issueOperatorChallenge,
  manualCredentialTarget,
  mutateCandleIngestion,
  validateCredentialNow,
  type OperatorChallenge,
  type OperatorScope,
  type SystemCredential,
  type SystemStatus,
} from "@/lib/api/system-status";

import { IngestionObservationCards } from "../markets/IngestionObservationCards";
import { RealtimeKeyPanel } from "./RealtimeKeyPanel";
import { decodeIngestionObservability } from "@/lib/api/ingestion-observability";

const QUEUE_STATES = ["new", "queued", "running", "pausing", "paused", "completed", "failed"] as const;
const ACTION_LABELS = { start: "시작", pause: "일시정지", resume: "재개", restart: "재시작" } as const;
type ControlAction = keyof typeof ACTION_LABELS;
type ScopeKind = "all" | "asset" | "symbol" | "request_id";

const messageOf = formatOperatorError;

function statusTone(status: string): string {
  return ["healthy", "fresh", "success", "ready", "idle", "waiting"].includes(status)
    ? "var(--ds-positive)"
    : ["unavailable", "unreachable", "unhealthy", "timeout", "stale", "degraded"].includes(status)
      ? "var(--ds-negative)"
      : "var(--ds-ink-muted)";
}

function credentialLabel(item: SystemCredential): string {
  return item.credential_kind === "client_identity" ? `${item.id} · client identity` : item.id;
}

export function SystemStatusPanel() {
  const [theme, toggleTheme] = useDsTheme();
  const [status, setStatus] = useState<SystemStatus | null>(null);
  const [observationFreshness, setObservationFreshness] = useState<{ receivedAtMs: number | null; readFailed: boolean }>({ receivedAtMs: null, readFailed: false });
  const [readError, setReadError] = useState("");
  const [operatorToken, setOperatorToken] = useState("");
  const [action, setAction] = useState<ControlAction>("pause");
  const [scopeKind, setScopeKind] = useState<ScopeKind>("all");
  const [scopeValue, setScopeValue] = useState("");
  const [idempotencyKey, setIdempotencyKey] = useState("");
  const [restartMode, setRestartMode] = useState<"checkpoint" | "from_scratch">("checkpoint");
  const [challenge, setChallenge] = useState<OperatorChallenge | null>(null);
  const [operatorNotice, setOperatorNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [validating, setValidating] = useState("");

  const refresh = useCallback(async (signal?: AbortSignal) => {
    try {
      const next = await getSystemStatus(signal);
      if (signal?.aborted) return;
      setStatus(next);
      setObservationFreshness({ receivedAtMs: performance.now(), readFailed: false });
      setReadError("");
    } catch (cause) {
      if (!signal?.aborted) {
        setObservationFreshness(previous => ({ ...previous, readFailed: true }));
        setReadError(messageOf(cause));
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

  useEffect(() => {
    setChallenge(null);
  }, [action, scopeKind, scopeValue, idempotencyKey, restartMode]);

  const scope = useMemo<OperatorScope>(() => {
    if (scopeKind === "all") return { all: true };
    return { [scopeKind]: scopeValue.trim() };
  }, [scopeKind, scopeValue]);

  async function requestChallenge() {
    setBusy(true);
    setOperatorNotice("");
    try {
      const issued = await issueOperatorChallenge(operatorToken, {
        operation_class: `ingestion_${action}`,
        scope,
        idempotency_key: idempotencyKey,
      });
      setChallenge(issued);
      setOperatorNotice(`백필 실행 확인 준비 완료 · ${issued.ttl_seconds}초 안에 실행하세요.`);
    } catch (cause) {
      setOperatorNotice(messageOf(cause));
    } finally {
      setBusy(false);
    }
  }

  async function executeMutation() {
    if (!challenge) return;
    setBusy(true);
    setOperatorNotice("");
    try {
      const result = await mutateCandleIngestion(
        operatorToken,
        action,
        scope,
        idempotencyKey,
        challenge.challenge_id,
        restartMode,
      );
      setChallenge(null);
      setOperatorNotice(
        result.deduplicated
          ? `중복 실행 차단 · ${result.request_id}`
          : `백필 ${ACTION_LABELS[action]} 완료 · 영향 ${result.affected ?? 0}건 · ${result.request_id}`,
      );
      await refresh();
    } catch (cause) {
      setOperatorNotice(messageOf(cause));
    } finally {
      setBusy(false);
    }
  }

  async function validateCredential(item: SystemCredential) {
    const target = manualCredentialTarget(item.id);
    if (!target || !window.confirm(`${item.id}의 고정 읽기 전용 검증을 지금 실행할까요?`)) return;
    setValidating(item.id);
    setOperatorNotice("");
    const key = `credential-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
    try {
      const issued = await issueOperatorChallenge(operatorToken, {
        operation_class: "credential_validation",
        scope: { request_id: target },
        idempotency_key: key,
      });
      const result = await validateCredentialNow(operatorToken, target, key, issued.challenge_id);
      setOperatorNotice(`${item.id} 검증 ${result.result_class ?? "완료"} · ${result.request_id}`);
      await refresh();
    } catch (cause) {
      setOperatorNotice(messageOf(cause));
    } finally {
      setValidating("");
    }
  }

  const assets = Object.entries(status?.candle_store.asset_classes ?? {}).sort(([left], [right]) => left.localeCompare(right));
  const failures = status?.candle_store.failures ?? [];
  const feed = status?.market_feed;
  const cycles = status?.watch_bot_cycles;
  const cycleSeconds = (us: number | null | undefined) => us == null ? "—" : `${(us / 1_000_000).toFixed(3)}초`;

  return (
    <BoardShell
      title="시스템 현황"
      subtitle="서비스 · 수집 · 자격증명 · 캔들 백필"
      active="/system/status"
      theme={theme}
      onToggleTheme={toggleTheme}
      status={<span className="ds-badge ds-badge--muted">{status ? `${status.status} · 15초 폴링` : "동기화 중"}</span>}
    >
      <div style={{ width: "100%", maxWidth: 1500, margin: "0 auto" }}>
        {readError ? <div className="ds-card ds-negative" role="alert" style={{ padding: 12 }}>{readError}</div> : null}
        <div className="ds-muted" style={{ fontSize: 12, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
          워치봇 활성 {cycles?.active_jobs ?? "—"}개 · 사이클 p50/p95 {cycleSeconds(cycles?.logical_cycle_total.p50_us)}/{cycleSeconds(cycles?.logical_cycle_total.p95_us)} · 평가 p50/p95 {cycleSeconds(cycles?.evaluation_attempt_total.p50_us)}/{cycleSeconds(cycles?.evaluation_attempt_total.p95_us)}
        </div>

        <section aria-label="서비스 상태" style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))", gap: 10 }}>
          {(status?.services ?? []).map((service) => (
            <article className="ds-card" key={service.name} style={{ padding: 14 }}>
              <div className="ds-stat-label">{service.name}</div>
              <strong style={{ color: statusTone(service.status) }}>{service.status}</strong>
              <div className="ds-muted" style={{ fontSize: 11, marginTop: 5 }}>HTTP {service.http_status ?? "—"}</div>
            </article>
          ))}
        </section>

        <RealtimeKeyPanel feedStatus={feed?.status} recentErrors={feed?.recent_errors} />

        <section className="ds-card" style={{ padding: 16, marginTop: 14 }} aria-label="실데이터 소스">
          <h2 style={{ marginTop: 0 }}>실데이터 소스</h2>
          <p className="ds-muted">데스크의 실데이터 펼침과 함께 확인하는 TradingAgents 수집 정본입니다. 실패 시 빠지는 보고서 영역을 표시합니다.</p>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))", gap: 7 }}>
            {(status?.data_sources ?? []).map((source) => (
              <div key={source.key} className="ds-card ds-card--sunken" style={{ padding: 9 }}>
                <strong>{source.label}</strong>
                <div className="ds-muted" style={{ fontSize: 11 }}>{source.key} · 누락 영향: {source.impact || "미상"}</div>
              </div>
            ))}
            {!(status?.data_sources?.length) ? <div className="ds-empty">TradingAgents 소스 메타데이터를 불러오지 못했습니다.</div> : null}
          </div>
        </section>

        <section style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(300px, 1fr))", gap: 12, marginTop: 14 }}>
          <article className="ds-card" style={{ padding: 16 }}>
            <div className="ds-stat-label">READINESS</div>
            <h2 style={{ color: statusTone(status?.readiness.status ?? "unknown") }}>{status?.readiness.status ?? "unknown"}</h2>
            <p className="ds-muted">기존 /health/ready 하드 의존 5개 계약은 변경하지 않았습니다.</p>
          </article>
          <article className="ds-card" style={{ padding: 16 }}>
            <div className="ds-stat-label">NXT ARCHIVER</div>
            <h2 style={{ color: statusTone(status?.nxt_archiver.freshness ?? "unknown") }}>
              {status?.nxt_archiver.status ?? "unavailable"} · {status?.nxt_archiver.freshness ?? "unknown"}
            </h2>
            <p className="ds-muted">최근 {status?.nxt_archiver.latest_archived_trading_day ?? "—"} / 휴장 반영 기대 {status?.nxt_archiver.expected_latest_trading_day ?? "—"}</p>
          </article>
        </section>

        <IngestionObservationCards observations={status?.ingestion_observability ? decodeIngestionObservability(status.ingestion_observability, true) : null} freshness={observationFreshness} />
        <section className="ds-card" style={{ padding: 16, marginTop: 14 }}>
          <h2 style={{ marginTop: 0 }}>캔들스토어 · E6 inventory</h2>
          <div className="ds-row" style={{ flexWrap: "wrap", gap: 8 }}>
            <strong>처리율 {status?.candle_store.queue?.processing_rate_percent ?? 0}%</strong>
            {QUEUE_STATES.map((stateName) => <span className="ds-badge ds-badge--muted" key={stateName}>{stateName} {status?.candle_store.queue?.states[stateName] ?? 0}</span>)}
          </div>
          <p className="ds-muted">
            등록 종목은 E-CTL 중복 제거 기준, 1행 이상 시계열 {status?.candle_store.series_with_rows ?? 0}개,
            목표 범위 완료 {status?.candle_store.target_complete_series ?? 0}개입니다. 기존 E6 진단 조회에는 파일 검사가 포함됩니다. 위 캠페인 관측과 모집단이 다릅니다.
          </p>
          <div style={{ overflowX: "auto" }}>
            <table className="ds-table" style={{ width: "100%" }}>
              <thead><tr><th>자산군</th><th>등록 종목</th><th>등록 시계열</th><th>rows</th><th>등재율</th></tr></thead>
              <tbody>{assets.map(([asset, item]) => <tr key={asset}><td>{asset}</td><td>{item.registered_symbols}</td><td>{item.registered_series}</td><td>{item.rows_written.toLocaleString("ko-KR")}</td><td>{item.listing_percent == null ? "분모 없음" : `${item.listing_percent}%`}</td></tr>)}</tbody>
            </table>
          </div>
          <details style={{ marginTop: 12 }}>
            <summary>오류 드릴다운 {failures.length}건</summary>
            {failures.length === 0 ? <p className="ds-muted">기록된 E-CTL 오류가 없습니다.</p> : (
              <ul>{failures.map((failure) => <li key={failure.request_id}>{failure.asset}/{failure.symbol}/{failure.timeframe} · {failure.stage}:{failure.error_class} · {failure.resumable ? "재개 가능" : "재개 불가"}</li>)}</ul>
            )}
          </details>
        </section>

        <section className="ds-card" style={{ padding: 16, marginTop: 14 }}>
          <h2 style={{ marginTop: 0 }}>API 사용량</h2>
          {(status?.api_usage ?? []).map((usage) => (
            <div key={usage.id} style={{ marginBottom: 10 }}>
              <strong>{usage.id}</strong> <span className="ds-badge ds-badge--muted">{usage.classification}</span>
              {usage.classification === "estimated" ? <span> · ET 오늘 {usage.et_day_calls ?? 0} · 24h {usage.rolling_24h_calls ?? 0} · 보수적 잔여 {usage.estimated_remaining ?? 0}</span> : null}
              <div className="ds-muted" style={{ fontSize: 12 }}>{usage.description}</div>
            </div>
          ))}
        </section>

        <section className="ds-card" style={{ padding: 16, marginTop: 14, overflowX: "auto" }}>
          <div style={{ display: "flex", justifyContent: "space-between", gap: 12, alignItems: "end", flexWrap: "wrap" }}>
            <div><h2 style={{ margin: 0 }}>자격증명 현황</h2><p className="ds-muted">값은 표시하지 않습니다. 자동 주기 검증은 없으며 키움은 실계좌 안전 경계로 수동 검증에서 제외됩니다.</p></div>
            <label>운영자 토큰 (메모리 전용)<input className="ds-input" type="password" autoComplete="off" value={operatorToken} onChange={(event) => setOperatorToken(event.target.value)} /></label>
          </div>
          <table className="ds-table" style={{ width: "100%", minWidth: 900 }}>
            <thead><tr><th>자격증명</th><th>소유자</th><th>설정</th><th>최근 관측</th><th>최근 결과</th><th>수동 검증</th></tr></thead>
            <tbody>{(status?.credentials ?? []).map((item) => {
              const target = manualCredentialTarget(item.id);
              const excluded = item.id.startsWith("kiwoom");
              return <tr key={`${item.owner}:${item.id}`}><td>{credentialLabel(item)}</td><td>{item.owner}</td><td>{item.configured ? item.masked_value || "••••" : "미설정"}</td><td>{item.last_observed_at || "—"}</td><td>{item.last_operation_class || "—"} / {item.last_result_class || "—"}</td><td><button className="ds-btn" title={excluded ? "키움 실계좌에는 자동·수동 live ping을 실행하지 않습니다." : undefined} disabled={!operatorToken || !target || excluded || validating !== ""} onClick={() => void validateCredential(item)}>{excluded ? "실계좌 안전 경계 — 수동 검증 제외" : validating === item.id ? "검증 중" : "지금 검증"}</button></td></tr>;
            })}</tbody>
          </table>
        </section>

        <section className="ds-card" style={{ padding: 16, marginTop: 14 }}>
          <h2 style={{ marginTop: 0 }}>캔들 백필 제어</h2>
          <p className="ds-muted">백필 challenge는 principal·operation·scope·멱등키에 60초간 1회 결합됩니다. 캔들 수집 상태 전이는 E-CTL만 수행합니다.</p>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(170px, 1fr))", gap: 8 }}>
            <select className="ds-select" aria-label="백필 작업" value={action} onChange={(event) => setAction(event.target.value as ControlAction)}>{Object.entries(ACTION_LABELS).map(([value, label]) => <option key={value} value={value}>{label}</option>)}</select>
            <select className="ds-select" aria-label="범위 종류" value={scopeKind} onChange={(event) => setScopeKind(event.target.value as ScopeKind)}><option value="all">전체</option><option value="asset">자산군</option><option value="symbol">종목</option><option value="request_id">요청 ID</option></select>
            <input className="ds-input" aria-label="범위 값" disabled={scopeKind === "all"} value={scopeValue} onChange={(event) => setScopeValue(event.target.value)} placeholder="equity_kr / 005930 / request id" />
            <input className="ds-input" aria-label="멱등키" value={idempotencyKey} onChange={(event) => setIdempotencyKey(event.target.value)} placeholder="8자 이상 멱등키" />
            {action === "restart" ? <select className="ds-select" aria-label="재시작 방식" value={restartMode} onChange={(event) => setRestartMode(event.target.value as typeof restartMode)}><option value="checkpoint">checkpoint</option><option value="from_scratch">from scratch</option></select> : null}
            <button className="ds-btn" disabled={busy || !operatorToken || idempotencyKey.length < 8 || (scopeKind !== "all" && !scopeValue.trim())} onClick={() => void requestChallenge()}>1. 실행 확인 요청</button>
            <button className="ds-btn ds-btn--primary" disabled={busy || !challenge} onClick={() => void executeMutation()}>2. 백필 {ACTION_LABELS[action]} 실행</button>
          </div>
          {challenge ? <p className="ds-muted">challenge 만료 {challenge.expires_at}</p> : null}
          {operatorNotice ? <p role="status">{operatorNotice}</p> : null}
        </section>
      </div>
    </BoardShell>
  );
}
