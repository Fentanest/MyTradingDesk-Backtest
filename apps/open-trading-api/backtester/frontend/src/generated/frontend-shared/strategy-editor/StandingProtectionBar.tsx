"use client";

import { useState } from "react";
import { Shield } from "../ui/icons";
import type { RiskManagement } from "../strategy/builder-types";

type RuleKey =
  | "stopLoss"
  | "trailingStop"
  | "takeProfit"
  | "breakEven"
  | "timeStop"
  | "reentryCooldown"
  | "portfolioLimits"
  | "entryWindow";

interface StandingProtectionBarProps {
  risk: RiskManagement;
  onChangeRisk: (next: RiskManagement) => void;
}

export function StandingProtectionBar({ risk, onChangeRisk }: StandingProtectionBarProps) {
  const [openKey, setOpenKey] = useState<RuleKey | null>(null);

  const toggleOpen = (key: RuleKey) => {
    setOpenKey((prev) => (prev === key ? null : key));
  };

  const stopLabel = risk.stopLoss.enabled
    ? risk.stopLoss.basis === "atr"
      ? `손절 ATR×${risk.stopLoss.atrMultiplier ?? 2}`
      : `손절 ${risk.stopLoss.percent}%`
    : "손절";
  const trailingLabel = risk.trailingStop.enabled ? `고점 추적 ${risk.trailingStop.percent}%` : "고점 추적";
  const takeLabel = risk.takeProfit.enabled ? `익절 ${risk.takeProfit.percent}%` : "익절";
  const breakLabel = risk.breakEven.enabled ? `본전 이동 ${risk.breakEven.percent}%` : "본전 이동";
  const timeLabel = risk.timeStop.enabled
    ? risk.timeStop.maxBars
      ? `최대 ${risk.timeStop.maxBars}봉`
      : `청산 ${risk.timeStop.forceExitAtHhmm}`
    : "시간 청산";
  const cooldownLabel = risk.reentryCooldown?.enabled
    ? `쿨다운 ${risk.reentryCooldown.bars ?? 3}봉`
    : "재진입 대기";
  const hasPortfolioLimits =
    risk.maxDailyBuysPerSymbol != null ||
    risk.maxOpenPositions != null ||
    risk.maxScaleInCount != null ||
    risk.dailyLossLimitPct != null;

  return (
    <section className="sfe-protection-bar" aria-label="상시 보호 규칙">
      <div className="sfe-block-header">
        <div className="sfe-block-title">
          <Shield className="ds-icon ds-icon--sm" size={16} />
          <span>상시 보호 규칙</span>
          <span style={{ fontSize: 12, fontWeight: 400, color: "var(--ds-ink-muted)" }}>
            조건 분기와 무관하게 보유 중 항상 감시
          </span>
        </div>
      </div>

      <div className="sfe-protection-pills">
        <button
          type="button"
          className={`sfe-prot-pill ${risk.stopLoss.enabled ? "sfe-prot-pill--on" : ""}`}
          onClick={() => toggleOpen("stopLoss")}
        >
          {stopLabel}
        </button>
        <button
          type="button"
          className={`sfe-prot-pill ${risk.trailingStop.enabled ? "sfe-prot-pill--on" : ""}`}
          onClick={() => toggleOpen("trailingStop")}
        >
          {trailingLabel}
        </button>
        <button
          type="button"
          className={`sfe-prot-pill ${risk.takeProfit.enabled ? "sfe-prot-pill--on" : ""}`}
          onClick={() => toggleOpen("takeProfit")}
        >
          {takeLabel}
        </button>
        <button
          type="button"
          className={`sfe-prot-pill ${risk.breakEven.enabled ? "sfe-prot-pill--on" : ""}`}
          onClick={() => toggleOpen("breakEven")}
        >
          {breakLabel}
        </button>
        <button
          type="button"
          className={`sfe-prot-pill ${risk.timeStop.enabled ? "sfe-prot-pill--on" : ""}`}
          onClick={() => toggleOpen("timeStop")}
        >
          {timeLabel}
        </button>
        <button
          type="button"
          className={`sfe-prot-pill ${risk.reentryCooldown?.enabled ? "sfe-prot-pill--on" : ""}`}
          onClick={() => toggleOpen("reentryCooldown")}
        >
          {cooldownLabel}
        </button>
        <button
          type="button"
          className={`sfe-prot-pill ${hasPortfolioLimits ? "sfe-prot-pill--on" : ""}`}
          onClick={() => toggleOpen("portfolioLimits")}
        >
          계좌 · 매수 한도
        </button>
        <button
          type="button"
          className={`sfe-prot-pill ${risk.entryWindow.enabled ? "sfe-prot-pill--on" : ""}`}
          onClick={() => toggleOpen("entryWindow")}
        >
          진입 허용 시간
        </button>
      </div>

      {openKey === "stopLoss" && (
        <div className="sfe-prot-editor">
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={risk.stopLoss.enabled}
              onChange={(e) => onChangeRisk({ ...risk, stopLoss: { ...risk.stopLoss, enabled: e.target.checked } })}
            />
            손절 사용
          </label>
          <label className="sfe-field">
            기준
            <select
              className="ds-select"
              value={risk.stopLoss.basis}
              onChange={(e) => {
                const basis = e.target.value as RiskManagement["stopLoss"]["basis"];
                onChangeRisk({
                  ...risk,
                  stopLoss: {
                    ...risk.stopLoss,
                    basis,
                    ...(basis === "atr"
                      ? { atrPeriod: risk.stopLoss.atrPeriod ?? 14, atrMultiplier: risk.stopLoss.atrMultiplier ?? 2 }
                      : {}),
                  },
                });
              }}
            >
              <option value="entry_pct">평균 매수가 대비 %</option>
              <option value="equity_pct">총 자본 대비 %</option>
              <option value="atr">ATR 배수</option>
            </select>
          </label>
          {risk.stopLoss.basis === "atr" ? (
            <>
              <label className="sfe-field">
                ATR 기간
                <input
                  type="number"
                  min={1}
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.stopLoss.atrPeriod ?? 14}
                  onChange={(e) =>
                    onChangeRisk({ ...risk, stopLoss: { ...risk.stopLoss, atrPeriod: Number(e.target.value) || 14 } })
                  }
                />
              </label>
              <label className="sfe-field">
                배수
                <input
                  type="number"
                  step="0.1"
                  min={0.1}
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.stopLoss.atrMultiplier ?? 2}
                  onChange={(e) =>
                    onChangeRisk({ ...risk, stopLoss: { ...risk.stopLoss, atrMultiplier: Number(e.target.value) || 2 } })
                  }
                />
              </label>
            </>
          ) : (
            <label className="sfe-field">
              손절 폭 (%)
              <input
                type="number"
                step="0.5"
                min={0.1}
                className="ds-input"
                style={{ width: 88 }}
                value={risk.stopLoss.percent}
                onChange={(e) =>
                  onChangeRisk({ ...risk, stopLoss: { ...risk.stopLoss, percent: Number(e.target.value) || 0 } })
                }
              />
            </label>
          )}
        </div>
      )}

      {openKey === "trailingStop" && (
        <div className="sfe-prot-editor">
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={risk.trailingStop.enabled}
              onChange={(e) =>
                onChangeRisk({ ...risk, trailingStop: { ...risk.trailingStop, enabled: e.target.checked } })
              }
            />
            고점 추적 사용
          </label>
          <label className="sfe-field">
            고점 대비 하락 (%)
            <input
              type="number"
              step="0.5"
              min={0.1}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.trailingStop.percent}
              onChange={(e) =>
                onChangeRisk({ ...risk, trailingStop: { ...risk.trailingStop, percent: Number(e.target.value) || 0 } })
              }
            />
          </label>
          <label className="sfe-field">
            작동 수익률 (%, 선택)
            <input
              type="number"
              step="0.5"
              className="ds-input"
              style={{ width: 96 }}
              value={risk.trailingStop.activationProfitPct ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  trailingStop: {
                    ...risk.trailingStop,
                    activationProfitPct: e.target.value === "" ? null : Number(e.target.value),
                  },
                })
              }
            />
          </label>
        </div>
      )}

      {openKey === "takeProfit" && (
        <div className="sfe-prot-editor">
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={risk.takeProfit.enabled}
              onChange={(e) =>
                onChangeRisk({ ...risk, takeProfit: { ...risk.takeProfit, enabled: e.target.checked } })
              }
            />
            익절 사용
          </label>
          <label className="sfe-field">
            목표 수익률 (%)
            <input
              type="number"
              step="0.5"
              min={0.1}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.takeProfit.percent}
              onChange={(e) =>
                onChangeRisk({ ...risk, takeProfit: { ...risk.takeProfit, percent: Number(e.target.value) || 0 } })
              }
            />
          </label>
        </div>
      )}

      {openKey === "breakEven" && (
        <div className="sfe-prot-editor">
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={risk.breakEven.enabled}
              onChange={(e) =>
                onChangeRisk({ ...risk, breakEven: { ...risk.breakEven, enabled: e.target.checked } })
              }
            />
            본전 이동 사용
          </label>
          <label className="sfe-field">
            활성 수익률 (%)
            <input
              type="number"
              step="0.5"
              min={0.1}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.breakEven.percent}
              onChange={(e) =>
                onChangeRisk({ ...risk, breakEven: { ...risk.breakEven, percent: Number(e.target.value) || 0 } })
              }
            />
          </label>
        </div>
      )}

      {openKey === "timeStop" && (
        <div className="sfe-prot-editor">
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={risk.timeStop.enabled}
              onChange={(e) =>
                onChangeRisk({ ...risk, timeStop: { ...risk.timeStop, enabled: e.target.checked } })
              }
            />
            시간 청산 사용
          </label>
          <label className="sfe-field">
            최대 보유 봉 수
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 96 }}
              value={risk.timeStop.maxBars ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  timeStop: { ...risk.timeStop, maxBars: e.target.value === "" ? null : Number(e.target.value) },
                })
              }
            />
          </label>
          <label className="sfe-field">
            강제 청산 시각 (HHMM)
            <input
              type="text"
              className="ds-input"
              style={{ width: 96 }}
              placeholder="1515"
              value={risk.timeStop.forceExitAtHhmm}
              onChange={(e) =>
                onChangeRisk({ ...risk, timeStop: { ...risk.timeStop, forceExitAtHhmm: e.target.value } })
              }
            />
          </label>
        </div>
      )}

      {openKey === "reentryCooldown" && (
        <div className="sfe-prot-editor">
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={Boolean(risk.reentryCooldown?.enabled)}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  reentryCooldown: {
                    enabled: e.target.checked,
                    bars: risk.reentryCooldown?.bars ?? 3,
                    after: risk.reentryCooldown?.after ?? "any_exit",
                  },
                })
              }
            />
            재진입 대기 사용
          </label>
          <label className="sfe-field">
            대기 봉 수
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 88 }}
              value={risk.reentryCooldown?.bars ?? 3}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  reentryCooldown: {
                    enabled: Boolean(risk.reentryCooldown?.enabled),
                    bars: Number(e.target.value) || 1,
                    after: risk.reentryCooldown?.after ?? "any_exit",
                  },
                })
              }
            />
          </label>
          <label className="sfe-field">
            적용 시점
            <select
              className="ds-select"
              value={risk.reentryCooldown?.after ?? "any_exit"}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  reentryCooldown: {
                    enabled: Boolean(risk.reentryCooldown?.enabled),
                    bars: risk.reentryCooldown?.bars ?? 3,
                    after: e.target.value as "any_exit" | "loss_exit",
                  },
                })
              }
            >
              <option value="any_exit">모든 청산 뒤</option>
              <option value="loss_exit">손절 청산 뒤</option>
            </select>
          </label>
        </div>
      )}

      {openKey === "portfolioLimits" && (
        <div className="sfe-prot-editor">
          <label className="sfe-field">
            종목당 일일 최대 매수
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.maxDailyBuysPerSymbol ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  maxDailyBuysPerSymbol: e.target.value === "" ? null : Number(e.target.value),
                })
              }
            />
          </label>
          <label className="sfe-field">
            최대 동시 보유 종목
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.maxOpenPositions ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  maxOpenPositions: e.target.value === "" ? null : Number(e.target.value),
                })
              }
            />
          </label>
          <label className="sfe-field">
            최대 추가 매수 횟수
            <input
              type="number"
              min={0}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.maxScaleInCount ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  maxScaleInCount: e.target.value === "" ? null : Number(e.target.value),
                })
              }
            />
          </label>
          <label className="sfe-field">
            일일 손실 한도 (%)
            <input
              type="number"
              step="0.5"
              className="ds-input"
              style={{ width: 92 }}
              value={risk.dailyLossLimitPct ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  dailyLossLimitPct: e.target.value === "" ? null : Number(e.target.value),
                })
              }
            />
          </label>
        </div>
      )}

      {openKey === "entryWindow" && (
        <div className="sfe-prot-editor">
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={risk.entryWindow.enabled}
              onChange={(e) =>
                onChangeRisk({ ...risk, entryWindow: { ...risk.entryWindow, enabled: e.target.checked } })
              }
            />
            진입 시간 제한
          </label>
          <label className="sfe-field">
            시작 (HHMM)
            <input
              type="text"
              className="ds-input"
              style={{ width: 88 }}
              placeholder="0905"
              value={risk.entryWindow.allowEntryAfterHhmm}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  entryWindow: { ...risk.entryWindow, allowEntryAfterHhmm: e.target.value },
                })
              }
            />
          </label>
          <label className="sfe-field">
            종료 (HHMM)
            <input
              type="text"
              className="ds-input"
              style={{ width: 88 }}
              placeholder="1500"
              value={risk.entryWindow.allowEntryBeforeHhmm}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  entryWindow: { ...risk.entryWindow, allowEntryBeforeHhmm: e.target.value },
                })
              }
            />
          </label>
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={risk.entryWindow.allowOvernight}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  entryWindow: { ...risk.entryWindow, allowOvernight: e.target.checked },
                })
              }
            />
            오버나잇 허용
          </label>
        </div>
      )}
    </section>
  );
}
