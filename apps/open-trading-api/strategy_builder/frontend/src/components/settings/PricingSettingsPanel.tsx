"use client";

/**
 * N4 계좌별 비용 오버레이 화면.
 *
 * 기본 계약은 읽기 전용으로 그대로 보여 주고 계좌 파일에는 바뀐 숫자 leaf만
 * 저장한다. 세금 수정, 기본값 복사, operator 토큰 저장, 클라이언트의
 * verification 승격은 기각했다. 복원은 patch 삭제다.
 */

import { useCallback, useEffect, useMemo, useState } from "react";

import { BoardShell } from "@/components/board/BoardShell";
import { useDsTheme } from "@/components/board/use-ds-theme";
import {
  getPricingSettings,
  patchPricingProfile,
  patchPricingRow,
  restoreAllPricing,
  restorePricingRow,
  type PricingSettings,
  type PricingSettingsRow,
} from "@/lib/api/pricing";
import { formatOperatorError, issueOperatorChallenge } from "@/lib/api/system-status";
import { publishPricingRevision } from "@/lib/pricing-revision-sync";

function defaultValue(row: PricingSettingsRow): string {
  if (row.default.notional_rate != null) return row.default.notional_rate;
  if (row.default.per_share != null) return `${row.default.per_share}/주`;
  if (row.default.fixed != null) return row.default.fixed;
  if (row.default.rules?.length) {
    return row.default.rules.map((rule) => rule.otherwise
      ? `그 외 ${rule.charge.notional_rate ?? rule.charge.fixed ?? "—"}`
      : `${rule.when?.notional_lte ?? "?"} 이하 ${rule.charge.fixed ?? rule.charge.notional_rate ?? "—"}`).join(" / ");
  }
  return "미확보";
}

function currentValue(row: PricingSettingsRow): string {
  if (!row.current) return "unavailable";
  if (row.current.notional_rate != null) return row.current.notional_rate;
  if (row.current.per_share != null) return `${row.current.per_share}/주`;
  if (row.current.fixed != null) return row.current.fixed;
  if (row.current.rules?.length) return "조건 규칙 적용";
  return row.current.applicability_status === "not_applicable" ? "비과세" : "unavailable";
}

function rowAxis(row: PricingSettingsRow): string {
  return [row.broker?.toUpperCase(), row.market, row.listing_board, row.execution_venue, row.instrument_type, row.account_type, row.side, row.currency_pair]
    .filter(Boolean).join(" · ");
}

function editablePath(row: PricingSettingsRow): string | null {
  if (row.default.rules?.length) {
    const otherwiseIndex = row.default.rules.findIndex((rule) => rule.otherwise && rule.charge.notional_rate != null);
    if (otherwiseIndex >= 0) return `/rules/${otherwiseIndex}/charge/notional_rate`;
  }
  if (row.default.notional_rate != null || (row.owner_array === "broker_pricing" || row.owner_array === "fx_pricing") && !row.default.rules?.length) return "/notional_rate";
  if (row.default.per_share != null) return "/per_share";
  if (row.default.fixed != null) return "/fixed";
  return null;
}

function editableDefaultValue(row: PricingSettingsRow, path: string): string {
  if (path === "/notional_rate") return row.default.notional_rate ?? "";
  if (path === "/per_share") return row.default.per_share ?? "";
  if (path === "/fixed") return row.default.fixed ?? "";
  const match = path.match(/^\/rules\/(\d+)\/charge\/notional_rate$/);
  if (match) return row.default.rules?.[Number(match[1])]?.charge.notional_rate ?? "";
  return "";
}

export function PricingSettingsPanel() {
  const [theme, toggleTheme] = useDsTheme();
  const [settings, setSettings] = useState<PricingSettings | null>(null);
  const [selectedAccount, setSelectedAccount] = useState("");
  const [operatorToken, setOperatorToken] = useState("");
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  const load = useCallback(async (accountRef = selectedAccount, signal?: AbortSignal) => {
    const next = await getPricingSettings(accountRef, signal);
    setSettings(next);
    setSelectedAccount(next.selected_account_ref ?? accountRef);
    setDrafts({});
    return next;
  }, [selectedAccount]);

  useEffect(() => {
    const controller = new AbortController();
    setBusy(true);
    void load("", controller.signal)
      .catch((cause) => { if (!controller.signal.aborted) setError(formatOperatorError(cause)); })
      .finally(() => { if (!controller.signal.aborted) setBusy(false); });
    return () => controller.abort();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- initial account discovery runs once

  const selectedBroker = settings?.accounts.find((account) => account.account_ref === selectedAccount)?.broker ?? "";
  const rows = useMemo(() => settings?.rows ?? [], [settings]);

  async function challengeFor(target: string) {
    if (!operatorToken || !selectedAccount) throw new Error("계좌와 operator 토큰을 먼저 선택하세요.");
    const idempotencyKey = `pricing-${Date.now()}-${crypto.randomUUID()}`;
    const challenge = await issueOperatorChallenge(operatorToken, {
      operation_class: "pricing_settings_update",
      scope: { request_id: `pricing:${selectedAccount}:${target}` },
      idempotency_key: idempotencyKey,
    });
    return { idempotency_key: idempotencyKey, challenge_id: challenge.challenge_id };
  }

  async function saveRow(row: PricingSettingsRow) {
    const path = editablePath(row);
    const value = drafts[row.row_id];
    if (!path || value == null || value.trim() === "") return;
    setBusy(true); setError(""); setNotice("");
    try {
      const auth = await challengeFor(row.row_id);
      const result = await patchPricingRow(operatorToken, selectedAccount, row.row_id, { [path]: value.trim() }, auth);
      publishPricingRevision(result.pricing_revision);
      await load(selectedAccount);
      setNotice(`저장 완료 · projection만 재계산 · revision ${result.pricing_revision.slice(0, 12)}`);
    } catch (cause) {
      setError(formatOperatorError(cause));
    } finally {
      setBusy(false);
    }
  }

  async function restoreRow(row: PricingSettingsRow) {
    if (!window.confirm(`${row.row_id} 오버레이를 삭제하고 기본값을 다시 따를까요?`)) return;
    setBusy(true); setError(""); setNotice("");
    try {
      const auth = await challengeFor(row.row_id);
      const result = await restorePricingRow(operatorToken, selectedAccount, row.row_id, auth);
      publishPricingRevision(result.pricing_revision);
      await load(selectedAccount);
      setNotice(`행 복원 완료 · revision ${result.pricing_revision.slice(0, 12)}`);
    } catch (cause) {
      setError(formatOperatorError(cause));
    } finally {
      setBusy(false);
    }
  }

  async function restoreAll() {
    if (!window.confirm("이 계좌의 수수료·환전 오버레이를 모두 삭제하고 기본값을 따를까요?")) return;
    setBusy(true); setError(""); setNotice("");
    try {
      const auth = await challengeFor("__all__");
      const result = await restoreAllPricing(operatorToken, selectedAccount, auth);
      publishPricingRevision(result.pricing_revision);
      await load(selectedAccount);
      setNotice(`전체 복원 완료 · revision ${result.pricing_revision.slice(0, 12)}`);
    } catch (cause) {
      setError(formatOperatorError(cause));
    } finally {
      setBusy(false);
    }
  }

  async function saveKISProfile(accountType: string) {
    setBusy(true); setError(""); setNotice("");
    try {
      const auth = await challengeFor("__profile__");
      const result = await patchPricingProfile(operatorToken, selectedAccount, accountType, auth);
      publishPricingRevision(result.pricing_revision);
      await load(selectedAccount);
      setNotice(`계좌 요율 프로필 저장 완료 · revision ${result.pricing_revision.slice(0, 12)}`);
    } catch (cause) {
      setError(formatOperatorError(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <BoardShell title="수수료·세금 설정" subtitle="계좌별 sparse override · 세금 읽기 전용" active="/settings" theme={theme} onToggleTheme={toggleTheme}
      status={<span className="ds-badge ds-badge--muted">{busy ? "처리 중" : settings?.writes_locked ? "키 변경 감지 · 설정 잠김" : "기본 계약 + 계좌 오버레이"}</span>}>
      <div style={{ width: "100%", maxWidth: 1500, margin: "0 auto" }} data-testid="pricing-settings-panel">
        <section className="ds-card" style={{ padding: 16 }}>
          <div className="ds-row" style={{ justifyContent: "space-between", alignItems: "flex-start", flexWrap: "wrap", gap: 12 }}>
            <div>
              <h1 style={{ margin: "0 0 6px" }}>비용 기본값과 현재 적용 값</h1>
              <p className="ds-muted" style={{ margin: 0 }}>미검증 기본값은 후보로 보이지만 계산에는 쓰이지 않습니다. 세금은 법령 시행일과 근거를 확인하는 읽기 전용 행입니다.</p>
            </div>
            <div className="ds-row" style={{ flexWrap: "wrap", gap: 8 }}>
              <label>계좌 <select aria-label="비용 설정 계좌" value={selectedAccount} onChange={(event) => { const value = event.target.value; setSelectedAccount(value); setBusy(true); void load(value).catch((cause) => setError(formatOperatorError(cause))).finally(() => setBusy(false)); }}>
                <option value="">계좌 선택</option>
                {(settings?.accounts ?? []).map((account) => <option key={account.account_ref} value={account.account_ref}>{account.broker_label} · {account.account_ref}</option>)}
              </select></label>
              <label>Operator token <input aria-label="Operator token" type="password" autoComplete="off" value={operatorToken} onChange={(event) => setOperatorToken(event.target.value)} /></label>
              <button className="ds-btn ds-btn--utility" disabled={busy || !selectedAccount || !operatorToken || settings?.writes_locked} onClick={() => void restoreAll()}>전체 기본값 복원</button>
            </div>
          </div>
          {selectedBroker === "kis" ? <div className="ds-row" style={{ marginTop: 12, gap: 8 }}>
            <span>한투 계좌 요율 유형</span>
            <button className="ds-btn ds-btn--utility" disabled={busy || !operatorToken} onClick={() => void saveKISProfile("bankis_direct")}>BanKIS 비대면으로 확인</button>
            <button className="ds-btn ds-btn--utility" disabled={busy || !operatorToken} onClick={() => void saveKISProfile("unknown")}>미확인으로 되돌림</button>
          </div> : null}
          <p className="ds-caption" data-testid="pricing-return-impact">revision {settings?.pricing_revision.slice(0, 12) || "대기"} · 저장 뒤 Overview/브로커 조회 없이 보유종목 projection만 다음 1초 throttle에 재계산합니다.</p>
          {notice ? <p role="status" style={{ color: "var(--ds-positive)" }}>{notice}</p> : null}
          {error ? <p role="alert" className="ds-negative">{error}</p> : null}
          {(settings?.warnings ?? []).map((warning) => <p key={warning} role="alert" className="ds-negative">{warning}</p>)}
        </section>

        <section className="ds-card" style={{ marginTop: 14, padding: 16, overflowX: "auto" }}>
          <table className="ds-table" style={{ width: "100%", minWidth: 1120 }}>
            <thead><tr><th>행·축</th><th>구성요소</th><th>현재 적용 값</th><th>기본값</th><th>근거</th><th>계산</th><th>시행기간</th><th>계좌 오버레이</th></tr></thead>
            <tbody>{rows.map((row) => {
              const path = editablePath(row);
              const sourceURL = row.default.source_url;
              return <tr key={row.row_id} data-testid={`pricing-row-${row.row_id}`}>
                <td><strong>{row.row_id}</strong><div className="ds-muted">{rowAxis(row)}</div></td>
                <td>{row.component_id}{row.default.applicability_status === "not_applicable" ? <div className="ds-muted">not_applicable</div> : null}</td>
                <td>{currentValue(row)}</td>
                <td>{defaultValue(row)}</td>
                <td><span className="ds-badge ds-badge--muted">{row.evidence_badge}</span>{sourceURL ? <div><a href={sourceURL} target="_blank" rel="noreferrer">원문</a></div> : null}</td>
                <td><span className={`ds-badge ${row.current?.resolver_eligible ? "ds-badge--solid" : "ds-badge--muted"}`}>{row.calculation_badge}</span></td>
                <td>{row.default.effective_from} ~ {row.default.effective_to ?? "현재"}<div className="ds-muted">{row.default.rounding_mode} / {row.default.rounding_increment} {row.default.currency}</div></td>
                <td>{row.editable && path ? <div className="ds-row" style={{ gap: 6 }}>
                  <input aria-label={`${row.row_id} 수정 값`} inputMode="decimal" value={drafts[row.row_id] ?? ""} placeholder={editableDefaultValue(row, path) || "값 입력"} onChange={(event) => setDrafts((current) => ({ ...current, [row.row_id]: event.target.value }))} />
                  <button className="ds-btn ds-btn--primary" disabled={busy || !operatorToken || !drafts[row.row_id]?.trim()} onClick={() => void saveRow(row)}>저장</button>
                  <button className="ds-btn ds-btn--utility" disabled={busy || !operatorToken} onClick={() => void restoreRow(row)}>행 복원</button>
                </div> : <span className="ds-muted">{row.owner_array === "market_charges" ? "세금 행 읽기 전용" : row.default.rules?.length ? "조건 규칙은 API 숫자 leaf로 편집" : "선택 계좌만 편집"}</span>}</td>
              </tr>;
            })}</tbody>
          </table>
        </section>
      </div>
    </BoardShell>
  );
}
