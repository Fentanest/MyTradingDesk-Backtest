"use client";

import { useEffect, useState, type CSSProperties } from "react";
import { Shield } from "../ui/icons";
import type { RiskManagement } from "../strategy/builder-types";
import { riskManagementErrors } from "../strategy/riskValidation";
import { canonicalizeHhmm, isValidOrEmptyHhmm } from "../strategy/yamlNormalization";
import {
  PORTFOLIO_RISK_FIELDS,
  TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE,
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

export function isValidNumericDraft(trimmed: string, integer?: boolean): boolean {
  if (trimmed === "") return false;
  if (integer) {
    return /^[+-]?\d+$/.test(trimmed) && Number.isSafeInteger(Number(trimmed));
  }
  return Number.isFinite(Number(trimmed));
}

export interface NumericDraftInputProps {
  value: number | null | undefined;
  emptyValue?: null | number;
  integer?: boolean;
  onChange: (next: number | null) => void;
  className?: string;
  style?: CSSProperties;
  disabled?: boolean;
  placeholder?: string;
  title?: string;
  ariaLabel?: string;
}

export function NumericDraftInput({
  value,
  emptyValue = null,
  integer,
  onChange,
  className,
  style,
  disabled,
  placeholder,
  title,
  ariaLabel,
}: NumericDraftInputProps) {
  const [draft, setDraft] = useState<string>(() =>
    value === null || value === undefined || Number.isNaN(value) ? "" : String(value),
  );

  useEffect(() => {
    setDraft((prev) => {
      const trimmed = prev.trim();
      if (value === null || value === undefined) {
        return trimmed === "" ? prev : "";
      }
      if (Number.isNaN(value)) {
        return trimmed === "" || !isValidNumericDraft(trimmed, integer) ? prev : "";
      }
      if (Number.isFinite(value)) {
        if (isValidNumericDraft(trimmed, integer) && Number(trimmed) === value) {
          return prev;
        }
        return String(value);
      }
      return "";
    });
  }, [value, integer]);

  return (
    <input
      type="text"
      inputMode={integer ? "numeric" : "decimal"}
      className={className}
      style={style}
      disabled={disabled}
      placeholder={placeholder}
      title={title}
      aria-label={ariaLabel}
      value={draft}
      onChange={(e) => {
        const raw = e.target.value;
        setDraft(raw);
        const trimmed = raw.trim();
        if (trimmed === "") {
          onChange(emptyValue ?? null);
          return;
        }
        if (!isValidNumericDraft(trimmed, integer)) {
          onChange(Number.NaN);
          return;
        }
        onChange(Number(trimmed));
      }}
    />
  );
}

function fmtNum(v: number | null | undefined): string {
  return typeof v === "number" && Number.isFinite(v) ? String(v) : "?";
}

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

export function StandingProtectionBar({ risk, outputRisk, onChangeRisk }: StandingProtectionBarProps) {
  const [openKey, setOpenKey] = useState<RuleKey | null>(null);

  const toggleOpen = (key: RuleKey) => {
    setOpenKey((prev) => (prev === key ? null : key));
  };

  const tpBasis = takeProfitBasisOf(risk.takeProfit);
  const trBasis = trailingBasisOf(risk.trailingStop);

  const stopLabel = risk.stopLoss.enabled
    ? risk.stopLoss.basis === "atr"
      ? `손절 ATR(${fmtNum(risk.stopLoss.atrPeriod)})×${fmtNum(risk.stopLoss.atrMultiplier)}`
      : risk.stopLoss.basis === "equity_pct"
        ? `손절 총자본 ${fmtNum(risk.stopLoss.percent)}%`
        : `손절 ${fmtNum(risk.stopLoss.percent)}%`
    : "손절";
  const trailingLabel = risk.trailingStop.enabled
    ? trBasis === "atr"
      ? `고점 추적 ATR×${fmtNum(risk.trailingStop.atrMultiplier)}`
      : `고점 추적 ${fmtNum(risk.trailingStop.percent)}%`
    : "고점 추적";
  const takeLabel = risk.takeProfit.enabled
    ? tpBasis === "atr"
      ? `익절 ATR×${fmtNum(risk.takeProfit.atrMultiplier)}`
      : tpBasis === "r_multiple"
        ? `익절 ${fmtNum(risk.takeProfit.rMultiple)}R`
        : `익절 ${fmtNum(risk.takeProfit.percent)}%`
    : "익절";
  const breakLabel = risk.breakEven.enabled ? `본전 이동 ${fmtNum(risk.breakEven.percent)}%` : "본전 이동";
  const profitProtectLabel = risk.profitProtect.enabled
    ? `이익 보호 ${fmtNum(risk.profitProtect.activationProfitPct)}%→${fmtNum(risk.profitProtect.protectProfitPct)}%`
    : "이익 보호";
  const regimeLabel = risk.regimeGuard.enabled
    ? `강세장 판정 (RSI≥${fmtNum(risk.regimeGuard.bullFloor)})`
    : "강세장 판정";
  const timeStopActive =
    risk.timeStop.enabled ||
    (typeof risk.timeStop.maxBars === "number" && Number.isFinite(risk.timeStop.maxBars) && risk.timeStop.maxBars >= 1) ||
    (typeof risk.timeStop.maxDays === "number" && Number.isFinite(risk.timeStop.maxDays) && risk.timeStop.maxDays >= 1);
  const timeParts: string[] = [];
  if (typeof risk.timeStop.maxBars === "number" && Number.isFinite(risk.timeStop.maxBars) && risk.timeStop.maxBars >= 1) {
    timeParts.push(`${risk.timeStop.maxBars}봉`);
  }
  if (typeof risk.timeStop.maxDays === "number" && Number.isFinite(risk.timeStop.maxDays) && risk.timeStop.maxDays >= 1) {
    timeParts.push(`${risk.timeStop.maxDays}일`);
  }
  if (risk.timeStop.enabled && risk.timeStop.forceExitAtHhmm) timeParts.push(risk.timeStop.forceExitAtHhmm);
  const timeLabel = timeStopActive && timeParts.length > 0 ? `시간 청산 (${timeParts.join("·")})` : "시간 청산";
  const cooldownLabel = risk.reentryCooldown?.enabled
    ? `쿨다운 ${fmtNum(risk.reentryCooldown.bars)}봉`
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
    (risk.timeStop.enabled && !isValidOrEmptyHhmm(risk.timeStop.forceExitAtHhmm)) ||
    (risk.entryWindow.enabled &&
      (!isValidOrEmptyHhmm(risk.entryWindow.allowEntryAfterHhmm) ||
        !isValidOrEmptyHhmm(risk.entryWindow.allowEntryBeforeHhmm)));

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
            <div key={i}>{msg.replace(/\s*\([A-Z_]+: [^)]+\)$/, "")}</div>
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
                <NumericDraftInput
                  integer
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.stopLoss.atrPeriod}
                  emptyValue={null}
                  onChange={(v) =>
                    onChangeRisk({
                      ...risk,
                      stopLoss:
                        v === null
                          ? setAtrField(risk.stopLoss, "atrPeriod", null)
                          : { ...risk.stopLoss, atrPeriod: v },
                    })
                  }
                />
              </label>
              <label className="sfe-field">
                배수
                <NumericDraftInput
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.stopLoss.atrMultiplier}
                  emptyValue={null}
                  onChange={(v) =>
                    onChangeRisk({
                      ...risk,
                      stopLoss:
                        v === null
                          ? setAtrField(risk.stopLoss, "atrMultiplier", null)
                          : { ...risk.stopLoss, atrMultiplier: v },
                    })
                  }
                />
              </label>
            </>
          ) : (
            <label className="sfe-field">
              손절 폭 (%)
              <NumericDraftInput
                className="ds-input"
                style={{ width: 88 }}
                value={risk.stopLoss.percent}
                emptyValue={Number.NaN}
                onChange={(v) =>
                  onChangeRisk({ ...risk, stopLoss: { ...risk.stopLoss, percent: v ?? Number.NaN } })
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
                <NumericDraftInput
                  integer
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.trailingStop.atrPeriod}
                  emptyValue={null}
                  onChange={(v) =>
                    onChangeRisk({
                      ...risk,
                      trailingStop:
                        v === null
                          ? setAtrField(risk.trailingStop, "atrPeriod", null)
                          : { ...risk.trailingStop, atrPeriod: v },
                    })
                  }
                />
              </label>
              <label className="sfe-field">
                ATR 배수
                <NumericDraftInput
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.trailingStop.atrMultiplier}
                  emptyValue={null}
                  onChange={(v) =>
                    onChangeRisk({
                      ...risk,
                      trailingStop:
                        v === null
                          ? setAtrField(risk.trailingStop, "atrMultiplier", null)
                          : { ...risk.trailingStop, atrMultiplier: v },
                    })
                  }
                />
              </label>
            </>
          ) : (
            <label className="sfe-field">
              고점 대비 하락 (%)
              <NumericDraftInput
                className="ds-input"
                style={{ width: 92 }}
                value={risk.trailingStop.percent}
                emptyValue={Number.NaN}
                onChange={(v) =>
                  onChangeRisk({ ...risk, trailingStop: { ...risk.trailingStop, percent: v ?? Number.NaN } })
                }
              />
            </label>
          )}
          <label className="sfe-field">
            작동 수익률 (%, 선택)
            <NumericDraftInput
              className="ds-input"
              style={{ width: 96 }}
              value={risk.trailingStop.activationProfitPct}
              emptyValue={null}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  trailingStop: {
                    ...risk.trailingStop,
                    activationProfitPct: v,
                  },
                })
              }
            />
          </label>
          <label className="sfe-field" title="강세장 판정 활성화 시 사용 가능">
            강세장 추적 폭 (%, 선택)
            <NumericDraftInput
              className="ds-input"
              style={{ width: 96 }}
              disabled={!risk.regimeGuard.enabled && risk.trailingStop.bullPercent == null}
              value={risk.trailingStop.bullPercent}
              emptyValue={null}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  trailingStop: {
                    ...risk.trailingStop,
                    bullPercent: v,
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
                <NumericDraftInput
                  integer
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.takeProfit.atrPeriod}
                  emptyValue={null}
                  onChange={(v) =>
                    onChangeRisk({
                      ...risk,
                      takeProfit:
                        v === null
                          ? setAtrField(risk.takeProfit, "atrPeriod", null)
                          : { ...risk.takeProfit, atrPeriod: v },
                    })
                  }
                />
              </label>
              <label className="sfe-field">
                ATR 배수
                <NumericDraftInput
                  className="ds-input"
                  style={{ width: 80 }}
                  value={risk.takeProfit.atrMultiplier}
                  emptyValue={null}
                  onChange={(v) =>
                    onChangeRisk({
                      ...risk,
                      takeProfit:
                        v === null
                          ? setAtrField(risk.takeProfit, "atrMultiplier", null)
                          : { ...risk.takeProfit, atrMultiplier: v },
                    })
                  }
                />
              </label>
            </>
          ) : tpBasis === "r_multiple" ? (
            <label className="sfe-field">
              목표 R배수
              <NumericDraftInput
                className="ds-input"
                style={{ width: 88 }}
                value={risk.takeProfit.rMultiple}
                emptyValue={null}
                onChange={(v) =>
                  onChangeRisk({
                    ...risk,
                    takeProfit:
                      v === null
                        ? setAtrField(risk.takeProfit, "rMultiple", null)
                        : { ...risk.takeProfit, rMultiple: v },
                  })
                }
              />
            </label>
          ) : (
            <label className="sfe-field">
              목표 수익률 (%)
              <NumericDraftInput
                className="ds-input"
                style={{ width: 92 }}
                value={risk.takeProfit.percent}
                emptyValue={Number.NaN}
                onChange={(v) =>
                  onChangeRisk({ ...risk, takeProfit: { ...risk.takeProfit, percent: v ?? Number.NaN } })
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
            <NumericDraftInput
              className="ds-input"
              style={{ width: 92 }}
              value={risk.breakEven.percent}
              emptyValue={Number.NaN}
              onChange={(v) =>
                onChangeRisk({ ...risk, breakEven: { ...risk.breakEven, percent: v ?? Number.NaN } })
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
            <NumericDraftInput
              className="ds-input"
              style={{ width: 92 }}
              value={risk.profitProtect.activationProfitPct}
              emptyValue={Number.NaN}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  profitProtect: { ...risk.profitProtect, activationProfitPct: v ?? Number.NaN },
                })
              }
            />
          </label>
          <label className="sfe-field">
            보호 수익률 (%)
            <NumericDraftInput
              className="ds-input"
              style={{ width: 92 }}
              value={risk.profitProtect.protectProfitPct}
              emptyValue={Number.NaN}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  profitProtect: { ...risk.profitProtect, protectProfitPct: v ?? Number.NaN },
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
            <NumericDraftInput
              className="ds-input"
              style={{ width: 76 }}
              value={risk.regimeGuard.bullFloor}
              emptyValue={Number.NaN}
              onChange={(v) =>
                onChangeRisk({ ...risk, regimeGuard: { ...risk.regimeGuard, bullFloor: v ?? Number.NaN } })
              }
            />
          </label>
          <label className="sfe-field">
            확인 봉 수
            <NumericDraftInput
              integer
              className="ds-input"
              style={{ width: 76 }}
              value={risk.regimeGuard.regimeLookback}
              emptyValue={Number.NaN}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  regimeGuard: { ...risk.regimeGuard, regimeLookback: v ?? Number.NaN },
                })
              }
            />
          </label>
          <label className="sfe-field">
            RSI 기간
            <NumericDraftInput
              integer
              className="ds-input"
              style={{ width: 76 }}
              value={risk.regimeGuard.rsiPeriod}
              emptyValue={Number.NaN}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  regimeGuard: { ...risk.regimeGuard, rsiPeriod: v ?? Number.NaN },
                })
              }
            />
          </label>
          <label className="sfe-field">
            추세 EMA 기간
            <NumericDraftInput
              integer
              className="ds-input"
              style={{ width: 76 }}
              value={risk.regimeGuard.trendPeriod}
              emptyValue={Number.NaN}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  regimeGuard: { ...risk.regimeGuard, trendPeriod: v ?? Number.NaN },
                })
              }
            />
          </label>
          <label className="sfe-field">
            강세장 매도 비율 (0~1, 선택)
            <NumericDraftInput
              className="ds-input"
              style={{ width: 88 }}
              value={risk.regimeGuard.bullSellFraction}
              emptyValue={null}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  regimeGuard: { ...risk.regimeGuard, bullSellFraction: v },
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
            <NumericDraftInput
              integer
              className="ds-input"
              style={{ width: 92 }}
              value={risk.timeStop.maxBars}
              emptyValue={null}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  timeStop:
                    v === null
                      ? setTimeStopLimit(risk.timeStop, "maxBars", null)
                      : { ...risk.timeStop, maxBars: v },
                })
              }
            />
          </label>
          <label className="sfe-field">
            최대 보유 거래일 수
            <NumericDraftInput
              integer
              className="ds-input"
              style={{ width: 92 }}
              value={risk.timeStop.maxDays}
              emptyValue={null}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  timeStop:
                    v === null
                      ? setTimeStopLimit(risk.timeStop, "maxDays", null)
                      : { ...risk.timeStop, maxDays: v },
                })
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
            <NumericDraftInput
              integer
              className="ds-input"
              style={{ width: 92 }}
              value={risk.reentryCooldown?.bars}
              emptyValue={null}
              onChange={(v) => {
                onChangeRisk({
                  ...risk,
                  reentryCooldown:
                    v === null
                      ? updateReentryCooldown(risk.reentryCooldown, { bars: null })
                      : { enabled: true, bars: v, after: risk.reentryCooldown?.after ?? null },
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
            <NumericDraftInput
              integer
              className="ds-input"
              style={{ width: 88 }}
              value={risk.maxDailyBuysPerSymbol}
              emptyValue={null}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  maxDailyBuysPerSymbol: v,
                })
              }
            />
          </label>
          <label className="sfe-field">
            최대 추가 매수 횟수
            <NumericDraftInput
              integer
              className="ds-input"
              style={{ width: 88 }}
              value={risk.maxScaleInCount}
              emptyValue={null}
              onChange={(v) =>
                onChangeRisk({
                  ...risk,
                  maxScaleInCount: v,
                })
              }
            />
          </label>
          {PORTFOLIO_RISK_FIELDS.map((field) => (
            <label key={field.key} className="sfe-field" title={field.hint}>
              {field.label} ({field.suffix})
              <NumericDraftInput
                integer={field.integer}
                className="ds-input"
                style={{ width: 92 }}
                value={risk[field.key]}
                emptyValue={null}
                onChange={(v) =>
                  onChangeRisk({
                    ...risk,
                    [field.key]: v,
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
                  <NumericDraftInput
                    className="ds-input"
                    style={{ width: 88 }}
                    value={risk.volatilityTarget.targetAnnualPct}
                    emptyValue={Number.NaN}
                    onChange={(v) =>
                      onChangeRisk({
                        ...risk,
                        volatilityTarget: {
                          ...risk.volatilityTarget,
                          targetAnnualPct: v ?? Number.NaN,
                        },
                      })
                    }
                  />
                </label>
                <label className="sfe-field">
                  측정 봉 수
                  <NumericDraftInput
                    integer
                    className="ds-input"
                    style={{ width: 80 }}
                    value={risk.volatilityTarget.lookbackBars}
                    emptyValue={Number.NaN}
                    onChange={(v) =>
                      onChangeRisk({
                        ...risk,
                        volatilityTarget: {
                          ...risk.volatilityTarget,
                          lookbackBars: v ?? Number.NaN,
                        },
                      })
                    }
                  />
                </label>
                <label className="sfe-field">
                  최대 배율
                  <NumericDraftInput
                    className="ds-input"
                    style={{ width: 80 }}
                    value={risk.volatilityTarget.maxScale}
                    emptyValue={Number.NaN}
                    onChange={(v) =>
                      onChangeRisk({
                        ...risk,
                        volatilityTarget: {
                          ...risk.volatilityTarget,
                          maxScale: v ?? Number.NaN,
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
