"use client";

import { useState } from "react";
import { Shield } from "../ui/icons";
import type { RiskManagement } from "../strategy/builder-types";
import { riskManagementErrors } from "../strategy/riskValidation";
import { canonicalizeHhmm, isValidOrEmptyHhmm } from "../strategy/yamlNormalization";
import {
  PORTFOLIO_RISK_FIELDS,
  TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE,
  portfolioRiskValue,
  setAtrField,
  setStopLossBasis,
  setTakeProfitBasis,
  setTimeStopLimit,
  setTrailingBasis,
  takeProfitBasisOf,
  takeProfitNeedsStopLoss,
  toggleVolatilityTarget,
  trailingBasisOf,
  updateReentryCooldown,
  type StopLossBasisChoice,
  type TakeProfitBasisChoice,
  type TrailingBasisChoice,
} from "./risk-sizing-helpers";

type RuleKey =
  | "stopLoss"
  | "trailingStop"
  | "takeProfit"
  | "breakEven"
  | "profitProtect"
  | "regimeGuard"
  | "timeStop"
  | "reentryCooldown"
  | "portfolioLimits"
  | "entryWindow";

interface StandingProtectionBarProps {
  risk: RiskManagement;
  outputRisk?: unknown;
  onChangeRisk: (next: RiskManagement) => void;
}

function parseOptionalNumber(raw: string): number | null {
  const trimmed = raw.trim();
  if (trimmed === "") return null;
  const num = Number(trimmed);
  return Number.isFinite(num) ? num : null;
}

export function StandingProtectionBar({ risk, outputRisk, onChangeRisk }: StandingProtectionBarProps) {
  const [openKey, setOpenKey] = useState<RuleKey | null>(null);

  const toggleOpen = (key: RuleKey) => {
    setOpenKey((prev) => (prev === key ? null : key));
  };

  const tpBasis = takeProfitBasisOf(risk.takeProfit);
  const trBasis = trailingBasisOf(risk.trailingStop);

  const stopLabel = risk.stopLoss.enabled
    ? risk.stopLoss.basis === "atr"
      ? `손절 ATR(${risk.stopLoss.atrPeriod ?? 14})×${risk.stopLoss.atrMultiplier ?? 2}`
      : risk.stopLoss.basis === "equity_pct"
        ? `손절 총자본 ${risk.stopLoss.percent}%`
        : `손절 ${risk.stopLoss.percent}%`
    : "손절";
  const trailingLabel = risk.trailingStop.enabled
    ? trBasis === "atr"
      ? `고점 추적 ATR×${risk.trailingStop.atrMultiplier ?? 2}`
      : `고점 추적 ${risk.trailingStop.percent}%`
    : "고점 추적";
  const takeLabel = risk.takeProfit.enabled
    ? tpBasis === "atr"
      ? `익절 ATR×${risk.takeProfit.atrMultiplier ?? 2}`
      : tpBasis === "r_multiple"
        ? `익절 ${risk.takeProfit.rMultiple ?? 2}R`
        : `익절 ${risk.takeProfit.percent}%`
    : "익절";
  const breakLabel = risk.breakEven.enabled ? `본전 이동 ${risk.breakEven.percent}%` : "본전 이동";
  const profitProtectLabel = risk.profitProtect.enabled
    ? `이익 보호 ${risk.profitProtect.activationProfitPct}%→${risk.profitProtect.protectProfitPct}%`
    : "이익 보호";
  const regimeLabel = risk.regimeGuard.enabled
    ? `강세장 판정 (RSI≥${risk.regimeGuard.bullFloor})`
    : "강세장 판정";
  const timeStopActive =
    risk.timeStop.enabled || (risk.timeStop.maxBars ?? 0) >= 1 || (risk.timeStop.maxDays ?? 0) >= 1;
  const timeParts: string[] = [];
  if ((risk.timeStop.maxBars ?? 0) >= 1) timeParts.push(`${risk.timeStop.maxBars}봉`);
  if ((risk.timeStop.maxDays ?? 0) >= 1) timeParts.push(`${risk.timeStop.maxDays}일`);
  if (risk.timeStop.enabled && risk.timeStop.forceExitAtHhmm) timeParts.push(risk.timeStop.forceExitAtHhmm);
  const timeLabel = timeStopActive && timeParts.length > 0 ? `시간 청산 (${timeParts.join("·")})` : "시간 청산";
  const cooldownLabel = risk.reentryCooldown?.enabled
    ? `쿨다운 ${risk.reentryCooldown.bars ?? 3}봉`
    : "재진입 대기";
  const hasPortfolioLimits =
    risk.maxDailyBuysPerSymbol != null ||
    risk.maxOpenPositions != null ||
    risk.maxScaleInCount != null ||
    risk.dailyLossLimitPct != null ||
    risk.maxDrawdownLimitPct != null ||
    risk.minCashReservePct != null ||
    risk.volatilityTarget.enabled;

  const riskErrors = outputRisk !== undefined ? riskManagementErrors(risk, outputRisk) : [];
  const tpNeedsSl = takeProfitNeedsStopLoss(risk);
  const hasInvalidHhmm =
    !isValidOrEmptyHhmm(risk.timeStop.forceExitAtHhmm) ||
    !isValidOrEmptyHhmm(risk.entryWindow.allowEntryAfterHhmm) ||
    !isValidOrEmptyHhmm(risk.entryWindow.allowEntryBeforeHhmm);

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
        <button type="button" className={`sfe-prot-pill ${risk.stopLoss.enabled ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("stopLoss")}>
          {stopLabel}
        </button>
        <button type="button" className={`sfe-prot-pill ${risk.trailingStop.enabled ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("trailingStop")}>
          {trailingLabel}
        </button>
        <button type="button" className={`sfe-prot-pill ${risk.takeProfit.enabled ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("takeProfit")}>
          {takeLabel}
        </button>
        <button type="button" className={`sfe-prot-pill ${risk.breakEven.enabled ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("breakEven")}>
          {breakLabel}
        </button>
        <button type="button" className={`sfe-prot-pill ${risk.profitProtect.enabled ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("profitProtect")}>
          {profitProtectLabel}
        </button>
        <button type="button" className={`sfe-prot-pill ${risk.regimeGuard.enabled ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("regimeGuard")}>
          {regimeLabel}
        </button>
        <button type="button" className={`sfe-prot-pill ${timeStopActive ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("timeStop")}>
          {timeLabel}
        </button>
        <button type="button" className={`sfe-prot-pill ${risk.reentryCooldown?.enabled ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("reentryCooldown")}>
          {cooldownLabel}
        </button>
        <button type="button" className={`sfe-prot-pill ${hasPortfolioLimits ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("portfolioLimits")}>
          계좌 · 매수 한도 · 변동성
        </button>
        <button type="button" className={`sfe-prot-pill ${risk.entryWindow.enabled ? "sfe-prot-pill--on" : ""}`} onClick={() => toggleOpen("entryWindow")}>
          진입 허용 시간
        </button>
      </div>

      {(tpNeedsSl || riskErrors.length > 0 || hasInvalidHhmm) && (
        <div role="alert" style={{ fontSize: 12, color: "var(--ds-danger)", marginTop: 6, display: "grid", gap: 4 }}>
          {tpNeedsSl && <div>{TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE}</div>}
          {hasInvalidHhmm && (
            <div>시각은 00:00~23:59 범위의 HH:MM(예: 15:15) 형식으로 입력해 주세요.</div>
          )}
          {riskErrors.map((msg, i) => (
            <div key={i}>{msg}</div>
          ))}
        </div>
      )}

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
              onChange={(e) =>
                onChangeRisk({ ...risk, stopLoss: setStopLossBasis(risk.stopLoss, e.target.value as StopLossBasisChoice) })
              }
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
                    onChangeRisk({ ...risk, stopLoss: setAtrField(risk.stopLoss, "atrPeriod", parseOptionalNumber(e.target.value)) })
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
                    onChangeRisk({ ...risk, stopLoss: setAtrField(risk.stopLoss, "atrMultiplier", parseOptionalNumber(e.target.value)) })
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
                  onChangeRisk({ ...risk, stopLoss: { ...risk.stopLoss, percent: parseOptionalNumber(e.target.value) ?? 0 } })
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
            기준
            <select
              className="ds-select"
              value={trBasis}
              onChange={(e) =>
                onChangeRisk({ ...risk, trailingStop: setTrailingBasis(risk.trailingStop, e.target.value as TrailingBasisChoice) })
              }
            >
              <option value="high_pct">고점 대비 %</option>
              <option value="atr">ATR 배수</option>
            </select>
          </label>
          {trBasis === "atr" ? (
            <>
              <label className="sfe-field">
                ATR 기간
                <input
                  type="number"
                  min={1}
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.trailingStop.atrPeriod ?? 14}
                  onChange={(e) =>
                    onChangeRisk({ ...risk, trailingStop: setAtrField(risk.trailingStop, "atrPeriod", parseOptionalNumber(e.target.value)) })
                  }
                />
              </label>
              <label className="sfe-field">
                ATR 배수
                <input
                  type="number"
                  step="0.1"
                  min={0.1}
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.trailingStop.atrMultiplier ?? 2}
                  onChange={(e) =>
                    onChangeRisk({ ...risk, trailingStop: setAtrField(risk.trailingStop, "atrMultiplier", parseOptionalNumber(e.target.value)) })
                  }
                />
              </label>
            </>
          ) : (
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
                  onChangeRisk({ ...risk, trailingStop: { ...risk.trailingStop, percent: parseOptionalNumber(e.target.value) ?? 0 } })
                }
              />
            </label>
          )}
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
                    activationProfitPct: parseOptionalNumber(e.target.value),
                  },
                })
              }
            />
          </label>
          <label className="sfe-field" title="강세장 판정 활성화 시 사용 가능">
            강세장 추적 폭 (%, 선택)
            <input
              type="number"
              step="0.5"
              min={0}
              className="ds-input"
              style={{ width: 96 }}
              disabled={!risk.regimeGuard.enabled}
              value={risk.trailingStop.bullPercent ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  trailingStop: {
                    ...risk.trailingStop,
                    bullPercent: parseOptionalNumber(e.target.value),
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
            기준
            <select
              className="ds-select"
              value={tpBasis}
              onChange={(e) =>
                onChangeRisk({ ...risk, takeProfit: setTakeProfitBasis(risk.takeProfit, e.target.value as TakeProfitBasisChoice) })
              }
            >
              <option value="entry_pct">평균 매수가 대비 %</option>
              <option value="atr">ATR 배수</option>
              <option value="r_multiple">R배수 (손절폭 대비)</option>
            </select>
          </label>
          {tpBasis === "atr" ? (
            <>
              <label className="sfe-field">
                ATR 기간
                <input
                  type="number"
                  min={1}
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.takeProfit.atrPeriod ?? 14}
                  onChange={(e) =>
                    onChangeRisk({ ...risk, takeProfit: setAtrField(risk.takeProfit, "atrPeriod", parseOptionalNumber(e.target.value)) })
                  }
                />
              </label>
              <label className="sfe-field">
                ATR 배수
                <input
                  type="number"
                  step="0.1"
                  min={0.1}
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.takeProfit.atrMultiplier ?? 2}
                  onChange={(e) =>
                    onChangeRisk({ ...risk, takeProfit: setAtrField(risk.takeProfit, "atrMultiplier", parseOptionalNumber(e.target.value)) })
                  }
                />
              </label>
            </>
          ) : tpBasis === "r_multiple" ? (
            <label className="sfe-field">
              목표 R배수
              <input
                type="number"
                step="0.1"
                min={0.1}
                className="ds-input"
                style={{ width: 88 }}
                value={risk.takeProfit.rMultiple ?? 2}
                onChange={(e) =>
                  onChangeRisk({ ...risk, takeProfit: setAtrField(risk.takeProfit, "rMultiple", parseOptionalNumber(e.target.value)) })
                }
              />
            </label>
          ) : (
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
                  onChangeRisk({ ...risk, takeProfit: { ...risk.takeProfit, percent: parseOptionalNumber(e.target.value) ?? 0 } })
                }
              />
            </label>
          )}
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
                onChangeRisk({ ...risk, breakEven: { ...risk.breakEven, percent: parseOptionalNumber(e.target.value) ?? 0 } })
              }
            />
          </label>
        </div>
      )}

      {openKey === "profitProtect" && (
        <div className="sfe-prot-editor">
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={risk.profitProtect.enabled}
              onChange={(e) =>
                onChangeRisk({ ...risk, profitProtect: { ...risk.profitProtect, enabled: e.target.checked } })
              }
            />
            이익 보호 사용
          </label>
          <label className="sfe-field">
            활성 수익률 (%)
            <input
              type="number"
              step="0.5"
              min={0.1}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.profitProtect.activationProfitPct}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  profitProtect: { ...risk.profitProtect, activationProfitPct: parseOptionalNumber(e.target.value) ?? 0 },
                })
              }
            />
          </label>
          <label className="sfe-field">
            보호 수익률 (%)
            <input
              type="number"
              step="0.5"
              min={0}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.profitProtect.protectProfitPct}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  profitProtect: { ...risk.profitProtect, protectProfitPct: parseOptionalNumber(e.target.value) ?? 0 },
                })
              }
            />
          </label>
        </div>
      )}

      {openKey === "regimeGuard" && (
        <div className="sfe-prot-editor">
          <label className="sfe-live-switch">
            <input
              type="checkbox"
              checked={risk.regimeGuard.enabled}
              onChange={(e) => {
                const enabled = e.target.checked;
                onChangeRisk({
                  ...risk,
                  regimeGuard: { ...risk.regimeGuard, enabled },
                  ...(!enabled && risk.trailingStop.bullPercent != null
                    ? { trailingStop: { ...risk.trailingStop, bullPercent: null } }
                    : {}),
                });
              }}
            />
            강세장 판정 사용
          </label>
          <label className="sfe-field">
            RSI 하한
            <input
              type="number"
              min={0}
              max={100}
              className="ds-input"
              style={{ width: 76 }}
              value={risk.regimeGuard.bullFloor}
              onChange={(e) =>
                onChangeRisk({ ...risk, regimeGuard: { ...risk.regimeGuard, bullFloor: parseOptionalNumber(e.target.value) ?? 0 } })
              }
            />
          </label>
          <label className="sfe-field">
            확인 봉 수
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 76 }}
              value={risk.regimeGuard.regimeLookback}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  regimeGuard: { ...risk.regimeGuard, regimeLookback: Math.trunc(parseOptionalNumber(e.target.value) ?? 1) },
                })
              }
            />
          </label>
          <label className="sfe-field">
            RSI 기간
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 76 }}
              value={risk.regimeGuard.rsiPeriod}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  regimeGuard: { ...risk.regimeGuard, rsiPeriod: Math.trunc(parseOptionalNumber(e.target.value) ?? 1) },
                })
              }
            />
          </label>
          <label className="sfe-field">
            추세 EMA 기간
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 76 }}
              value={risk.regimeGuard.trendPeriod}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  regimeGuard: { ...risk.regimeGuard, trendPeriod: Math.trunc(parseOptionalNumber(e.target.value) ?? 1) },
                })
              }
            />
          </label>
          <label className="sfe-field">
            강세장 매도 비율 (0~1, 선택)
            <input
              type="number"
              step="0.1"
              min={0.1}
              max={1}
              className="ds-input"
              style={{ width: 88 }}
              value={risk.regimeGuard.bullSellFraction ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  regimeGuard: { ...risk.regimeGuard, bullSellFraction: parseOptionalNumber(e.target.value) },
                })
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
              style={{ width: 92 }}
              value={risk.timeStop.maxBars ?? ""}
              onChange={(e) =>
                onChangeRisk({ ...risk, timeStop: setTimeStopLimit(risk.timeStop, "maxBars", parseOptionalNumber(e.target.value)) })
              }
            />
          </label>
          <label className="sfe-field">
            최대 보유 거래일 수
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.timeStop.maxDays ?? ""}
              onChange={(e) =>
                onChangeRisk({ ...risk, timeStop: setTimeStopLimit(risk.timeStop, "maxDays", parseOptionalNumber(e.target.value)) })
              }
            />
          </label>
          <label className="sfe-field">
            강제 청산 시각 (HH:MM)
            <input
              type="text"
              className="ds-input"
              style={{ width: 92 }}
              placeholder="15:15"
              value={risk.timeStop.forceExitAtHhmm}
              onChange={(e) =>
                onChangeRisk({ ...risk, timeStop: { ...risk.timeStop, forceExitAtHhmm: e.target.value } })
              }
              onBlur={(e) => {
                const next = canonicalizeHhmm(e.target.value) ?? "";
                if (next !== risk.timeStop.forceExitAtHhmm) {
                  onChangeRisk({ ...risk, timeStop: { ...risk.timeStop, forceExitAtHhmm: next } });
                }
              }}
            />
          </label>
        </div>
      )}

      {openKey === "reentryCooldown" && (
        <div className="sfe-prot-editor">
          <label className="sfe-field">
            대기 봉 수 (비우면 꺼짐)
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 92 }}
              value={risk.reentryCooldown?.bars ?? ""}
              onChange={(e) => {
                const raw = parseOptionalNumber(e.target.value);
                onChangeRisk({
                  ...risk,
                  reentryCooldown: updateReentryCooldown(risk.reentryCooldown, {
                    bars: raw === null ? null : Math.trunc(raw),
                  }),
                });
              }}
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
                  reentryCooldown: updateReentryCooldown(risk.reentryCooldown, {
                    after: e.target.value as "any_exit" | "loss_exit",
                  }),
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
              style={{ width: 88 }}
              value={risk.maxDailyBuysPerSymbol ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  maxDailyBuysPerSymbol: portfolioRiskValue(true, parseOptionalNumber(e.target.value)),
                })
              }
            />
          </label>
          <label className="sfe-field">
            최대 추가 매수 횟수
            <input
              type="number"
              min={1}
              className="ds-input"
              style={{ width: 88 }}
              value={risk.maxScaleInCount ?? ""}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  maxScaleInCount: portfolioRiskValue(true, parseOptionalNumber(e.target.value)),
                })
              }
            />
          </label>
          {PORTFOLIO_RISK_FIELDS.map((field) => (
            <label key={field.key} className="sfe-field" title={field.hint}>
              {field.label} ({field.suffix})
              <input
                type="number"
                min={field.min}
                max={field.max}
                step={field.step}
                className="ds-input"
                style={{ width: 92 }}
                value={risk[field.key] ?? ""}
                onChange={(e) =>
                  onChangeRisk({
                    ...risk,
                    [field.key]: portfolioRiskValue(field.integer, parseOptionalNumber(e.target.value)),
                  })
                }
              />
            </label>
          ))}
          <div style={{ flexBasis: "100%", display: "flex", flexWrap: "wrap", gap: 10, paddingTop: 6, borderTop: "1px dashed var(--ds-hairline)" }}>
            <label className="sfe-live-switch">
              <input
                type="checkbox"
                checked={risk.volatilityTarget.enabled}
                onChange={() => onChangeRisk({ ...risk, volatilityTarget: toggleVolatilityTarget(risk.volatilityTarget) })}
              />
              변동성 목표 사이징
            </label>
            {risk.volatilityTarget.enabled && (
              <>
                <label className="sfe-field">
                  목표 연율 변동성 (%)
                  <input
                    type="number"
                    min={0.1}
                    step="0.5"
                    className="ds-input"
                    style={{ width: 88 }}
                    value={risk.volatilityTarget.targetAnnualPct}
                    onChange={(e) =>
                      onChangeRisk({
                        ...risk,
                        volatilityTarget: {
                          ...risk.volatilityTarget,
                          targetAnnualPct: parseOptionalNumber(e.target.value) ?? 0,
                        },
                      })
                    }
                  />
                </label>
                <label className="sfe-field">
                  측정 봉 수
                  <input
                    type="number"
                    min={3}
                    className="ds-input"
                    style={{ width: 80 }}
                    value={risk.volatilityTarget.lookbackBars}
                    onChange={(e) =>
                      onChangeRisk({
                        ...risk,
                        volatilityTarget: {
                          ...risk.volatilityTarget,
                          lookbackBars: Math.trunc(parseOptionalNumber(e.target.value) ?? 3),
                        },
                      })
                    }
                  />
                </label>
                <label className="sfe-field">
                  최대 배율
                  <input
                    type="number"
                    min={0.1}
                    step="0.1"
                    className="ds-input"
                    style={{ width: 80 }}
                    value={risk.volatilityTarget.maxScale}
                    onChange={(e) =>
                      onChangeRisk({
                        ...risk,
                        volatilityTarget: {
                          ...risk.volatilityTarget,
                          maxScale: parseOptionalNumber(e.target.value) ?? 0,
                        },
                      })
                    }
                  />
                </label>
              </>
            )}
          </div>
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
            시작 (HH:MM)
            <input
              type="text"
              className="ds-input"
              style={{ width: 88 }}
              placeholder="09:05"
              value={risk.entryWindow.allowEntryAfterHhmm}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  entryWindow: { ...risk.entryWindow, allowEntryAfterHhmm: e.target.value },
                })
              }
              onBlur={(e) => {
                const next = canonicalizeHhmm(e.target.value) ?? "";
                if (next !== risk.entryWindow.allowEntryAfterHhmm) {
                  onChangeRisk({
                    ...risk,
                    entryWindow: { ...risk.entryWindow, allowEntryAfterHhmm: next },
                  });
                }
              }}
            />
          </label>
          <label className="sfe-field">
            종료 (HH:MM)
            <input
              type="text"
              className="ds-input"
              style={{ width: 88 }}
              placeholder="15:00"
              value={risk.entryWindow.allowEntryBeforeHhmm}
              onChange={(e) =>
                onChangeRisk({
                  ...risk,
                  entryWindow: { ...risk.entryWindow, allowEntryBeforeHhmm: e.target.value },
                })
              }
              onBlur={(e) => {
                const next = canonicalizeHhmm(e.target.value) ?? "";
                if (next !== risk.entryWindow.allowEntryBeforeHhmm) {
                  onChangeRisk({
                    ...risk,
                    entryWindow: { ...risk.entryWindow, allowEntryBeforeHhmm: next },
                  });
                }
              }}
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
