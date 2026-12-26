"use client";

import { useCallback, type ReactNode } from "react";
import { Shield, ShieldCheck, TrendingDown, TrendingUp, Activity, Clock3, TimerReset, Wallet, Repeat } from "@/generated/frontend-shared/ui/icons";
import { cn } from "@/lib/utils";
import { DEFAULT_POSITION_SIZING } from "@/generated/frontend-shared/strategy/builder-types";
import type {
  PositionSizing,
  PositionSizingBasis,
  RiskManagement,
  StrategyOrderConfig,
} from "@/generated/frontend-shared/strategy/builder-types";
import { strategyOrderBacktestOnlyNotice } from "@/generated/frontend-shared/strategy/riskValidation";
import {
  TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE,
  setAtrField,
  setStopLossBasis,
  setStrategyOrderOffset,
  setStrategyOrderTimeInForce,
  setStrategyOrderType,
  setTakeProfitBasis,
  setTimeStopLimit,
  setTrailingBasis,
  strategyOrderOffsetModeOf,
  strategyOrderTypeOf,
  takeProfitBasisOf,
  takeProfitNeedsStopLoss,
  trailingBasisOf,
  updateReentryCooldown,
  type StopLossBasisChoice,
  type StrategyOrderOffsetMode,
  type StrategyOrderTypeChoice,
  type TakeProfitBasisChoice,
  type TrailingBasisChoice,
} from "@/lib/strategy-editor/risk-rule-edit";
import {
  PORTFOLIO_RISK_FIELDS,
  atrRiskSizingErrors,
  portfolioRiskValue,
  sizingBasisChange,
  toggleVolatilityTarget,
} from "@/lib/strategy-editor/portfolio-risk-edit";
import type { KisStrategyFile } from "@/generated/frontend-shared/strategy/file-types";
import { applyDefaultStopLoss } from "@/lib/strategy-editor/intent-strip";

type WatchBotConfig = NonNullable<KisStrategyFile["watch_bot"]>;

/** 워치봇 신호 봉 선택지. 목록에 없는 기존 값은 그대로 보존해 보인다. */
const WATCH_BOT_TIMEFRAMES = ["1m", "3m", "5m", "10m", "15m", "30m", "60m", "1d"] as const;

const EXECUTION_COST_FIELDS: { key: "commission_rate_pct" | "tax_rate_pct" | "slippage_rate_pct"; label: string }[] = [
  { key: "commission_rate_pct", label: "수수료율 (%)" },
  { key: "tax_rate_pct", label: "세금율 (%)" },
  { key: "slippage_rate_pct", label: "슬리피지율 (%)" },
];

interface RiskManagerProps {
  risk: RiskManagement;
  /** 실제 출력될 risk 로 계산한 오류(useStrategyBuilder.riskErrors). */
  riskErrors?: string[];
  onChange: (updates: Partial<RiskManagement>) => void;
  positionSizing?: PositionSizing;
  onPositionSizingChange?: (updates: Partial<PositionSizing>) => void;
  /** YAML risk.max_position_size (0~1 비율). */
  maxPositionSize?: number;
  onMaxPositionSizeChange?: (value: number | undefined) => void;
  /** YAML watch_bot (signal_timeframe · execution_costs). time_window 는 진입 시간대·시간 청산 칸이 맡는다. */
  watchBot?: KisStrategyFile["watch_bot"];
  onWatchBotChange?: (value: KisStrategyFile["watch_bot"]) => void;
  /** YAML strategy.order (O1). undefined = 시장가(기본, 키 없음). */
  strategyOrder?: StrategyOrderConfig;
  onStrategyOrderChange?: (value: StrategyOrderConfig | undefined) => void;
  /** 주문 유형 입력의 계약 오류(useStrategyBuilder.orderErrors). */
  orderErrors?: string[];
  /** 상위 4단계 핵심 카드(진입 비중·손절·익절·트레일링)를 다른 곳에서 편집할 때 숨긴다. */
  hideCoreRules?: boolean;
}

const ORDER_TYPE_OPTIONS: { value: StrategyOrderTypeChoice; label: string; hint: string }[] = [
  { value: "market", label: "시장가 (기본)", hint: "주문 유형을 적지 않습니다. 기존 전략과 같은 방식으로 체결합니다." },
  { value: "limit", label: "지정가", hint: "신호 봉 종가에 오프셋을 더한 가격 이하(매수)·이상(매도)에서만 다음 봉부터 체결합니다." },
  { value: "stop", label: "스톱", hint: "신호 봉 종가에 오프셋을 더한 가격을 돌파(매수는 위로, 매도는 아래로)하면 체결합니다." },
];

const ORDER_OFFSET_OPTIONS: { value: StrategyOrderOffsetMode; label: string; hint: string }[] = [
  { value: "pct", label: "% 오프셋", hint: "신호 봉 종가의 ±% 만큼 떨어진 가격입니다(-20~20)." },
  { value: "ticks", label: "틱 오프셋", hint: "호가 단위 ±N틱만큼 떨어진 가격입니다(-500~500, 정수)." },
];

const ORDER_TIF_OPTIONS: { value: "BAR" | "DAY"; label: string; hint: string }[] = [
  { value: "BAR", label: "다음 1봉 (BAR)", hint: "신호 다음 1봉 안에 체결되지 않으면 취소합니다." },
  { value: "DAY", label: "당일 (DAY)", hint: "같은 거래일 안의 다음 봉들로 이월하고, 거래일이 바뀌면 취소합니다." },
];

/** 손절 기준 — 같은 5%라도 재는 대상이 완전히 다르다. */
const STOP_LOSS_BASIS_OPTIONS: {
  value: StopLossBasisChoice;
  label: string;
  hint: string;
}[] = [
  {
    value: "entry_pct",
    label: "진입가 대비 (기본값)",
    hint: "산 가격보다 설정한 %만큼 떨어지면 청산합니다.",
  },
  {
    value: "equity_pct",
    label: "전체 자본 대비",
    hint: "평가손실이 계좌 전체 자산의 설정 비율에 도달하면 청산합니다. 보유 비중에 따라 같은 주가 하락률에도 손절 여부가 달라집니다.",
  },
  {
    value: "atr",
    label: "ATR 기준",
    hint: "진입가에서 ATR × 배수만큼 떨어지면 청산합니다. 퍼센트 값은 쓰지 않습니다.",
  },
];

const TAKE_PROFIT_BASIS_OPTIONS: { value: TakeProfitBasisChoice; label: string; hint: string }[] = [
  { value: "entry_pct", label: "진입가 대비 (기본값)", hint: "산 가격보다 설정한 %만큼 오르면 청산합니다." },
  { value: "atr", label: "ATR 기준", hint: "진입가에서 ATR × 배수만큼 오르면 청산합니다. 퍼센트 값은 쓰지 않습니다." },
  { value: "r_multiple", label: "R배수", hint: "손절 거리의 R배만큼 오르면 청산합니다. 손절이 켜져 있어야 합니다." },
];

const TRAILING_BASIS_OPTIONS: { value: TrailingBasisChoice; label: string; hint: string }[] = [
  { value: "high_pct", label: "고점 대비 % (기본값)", hint: "고점에서 설정한 %만큼 내려오면 청산합니다." },
  { value: "atr", label: "ATR 기준", hint: "고점에서 ATR × 배수만큼 내려오면 청산합니다. 퍼센트 값은 쓰지 않습니다." },
];

/** 진입 크기 기준. 조건 단위 사이징(추가매수/분할매도)과는 다른 층이다. */
const SIZING_BASIS_OPTIONS: {
  value: PositionSizingBasis;
  label: string;
  hint: string;
  suffix: string;
  max: number;
}[] = [
  {
    value: "equity_pct",
    label: "평가금액 + 현금의 비중",
    hint: "계좌의 현금과 보유종목 평가금액을 합한 금액 기준입니다.",
    suffix: "%",
    max: 100,
  },
  {
    value: "cash_pct",
    label: "보유 중인 현금의 비중",
    hint: "남은 현금 기준입니다. 다른 종목 매수로 현금이 줄면 진입 금액도 줄어듭니다.",
    suffix: "%",
    max: 100,
  },
  {
    value: "fixed_qty",
    label: "고정 수량",
    hint: "가격과 무관하게 매번 같은 주식 수를 삽니다.",
    suffix: "주",
    max: 1_000_000,
  },
  {
    value: "risk_pct",
    label: "손절폭 기준 (감수 리스크)",
    hint: "한 번에 계좌의 설정한 %만 잃도록 손절폭에서 수량을 역산합니다. 손절이 켜져 있어야 합니다.",
    suffix: "%",
    max: 100,
  },
  {
    value: "atr_risk",
    label: "ATR 위험 비율",
    hint: "한 트레이드에서 계좌의 설정한 %만 잃도록 ATR × 배수를 손절 거리로 보고 수량을 역산합니다. 값은 트레이드당 위험 %(0 초과 100 이하)입니다.",
    suffix: "%",
    max: 100,
  },
];

export function RiskManager({
  risk,
  riskErrors = [],
  onChange,
  positionSizing,
  onPositionSizingChange,
  maxPositionSize,
  onMaxPositionSizeChange,
  watchBot,
  onWatchBotChange,
  strategyOrder,
  onStrategyOrderChange,
  orderErrors = [],
  hideCoreRules = false,
}: RiskManagerProps) {
  const orderType = strategyOrderTypeOf(strategyOrder);
  const orderOffsetMode = strategyOrderOffsetModeOf(strategyOrder);
  const orderNotice = strategyOrderBacktestOnlyNotice(strategyOrder);
  const sizing = positionSizing ?? DEFAULT_POSITION_SIZING;
  const updateWatchBot = (updates: Partial<WatchBotConfig>) => {
    if (!onWatchBotChange) return;
    const next: WatchBotConfig = { ...watchBot, ...updates };
    for (const key of Object.keys(next) as (keyof WatchBotConfig)[]) if (next[key] === undefined) delete next[key];
    onWatchBotChange(Object.keys(next).length > 0 ? next : undefined);
  };
  const updateExecutionCost = (key: (typeof EXECUTION_COST_FIELDS)[number]["key"], value: number | null) => {
    const costs = { ...watchBot?.execution_costs };
    if (value === null) delete costs[key]; else costs[key] = value;
    updateWatchBot({ execution_costs: Object.keys(costs).length > 0 ? costs : undefined });
  };
  const signalTimeframe = watchBot?.signal_timeframe;

  const handleStopLossBasisChange = useCallback(
    (basis: StopLossBasisChoice) => {
      // 리듀서가 최상위 얕은 병합이라 하위 객체는 여기서 펼쳐야
      // percent/enabled 가 날아가지 않는다.
      onChange({ stopLoss: setStopLossBasis(risk.stopLoss, basis) });
    },
    [onChange, risk.stopLoss]
  );
  const handleStopLossAtrChange = (key: "atrPeriod" | "atrMultiplier", value: number | null) =>
    onChange({ stopLoss: setAtrField(risk.stopLoss, key, value) });
  const handleTakeProfitBasisChange = (basis: TakeProfitBasisChoice) =>
    onChange({ takeProfit: setTakeProfitBasis(risk.takeProfit, basis) });
  const handleTakeProfitExtraChange = (key: "atrPeriod" | "atrMultiplier" | "rMultiple", value: number | null) =>
    onChange({ takeProfit: setAtrField(risk.takeProfit, key, value) });
  const handleTrailingBasisChange = (basis: TrailingBasisChoice) =>
    onChange({ trailingStop: setTrailingBasis(risk.trailingStop, basis) });
  const handleTrailingAtrChange = (key: "atrPeriod" | "atrMultiplier", value: number | null) =>
    onChange({ trailingStop: setAtrField(risk.trailingStop, key, value) });
  const handleTimeStopLimitChange = (key: "maxBars" | "maxDays", value: number | null) =>
    onChange({ timeStop: setTimeStopLimit(risk.timeStop, key, value) });
  const handleReentryChange = (updates: Parameters<typeof updateReentryCooldown>[1]) =>
    onChange({ reentryCooldown: updateReentryCooldown(risk.reentryCooldown, updates) });
  const handleMaxScaleInChange = (value: number | null) =>
    onChange({ maxScaleInCount: value === null ? undefined : value });
  const rNeedsStop = takeProfitNeedsStopLoss(risk);

  const handleBreakEvenToggle = useCallback(() => {
    onChange({ breakEven: { ...risk.breakEven, enabled: !risk.breakEven.enabled } });
  }, [onChange, risk.breakEven]);

  const handleBreakEvenChange = useCallback(
    (percent: number) => {
      onChange({ breakEven: { ...risk.breakEven, percent } });
    },
    [onChange, risk.breakEven]
  );

  const activeSizingOption = SIZING_BASIS_OPTIONS.find(
    (option) => option.value === sizing.basis
  );
  // 금액이 채워져 있으면 비율 선택을 잠근다 — 화면에 두 지시가 동시에
  // 살아 있으면 어느 쪽이 이기는지 사용자가 알 수 없다.
  const hasFixedCash = typeof sizing.fixedCash === "number" && sizing.fixedCash > 0;
  const needsStopLoss =
    sizing.enabled && !hasFixedCash && sizing.basis === "risk_pct" && !risk.stopLoss.enabled;
  const quickStopLoss = () => onChange({ stopLoss: applyDefaultStopLoss(risk).stopLoss });

  const handleSizingChange = useCallback(
    (updates: Partial<PositionSizing>) => {
      onPositionSizingChange?.(updates);
    },
    [onPositionSizingChange]
  );
  const handleStopLossToggle = useCallback(() => {
    onChange({
      stopLoss: {
        ...risk.stopLoss,
        enabled: !risk.stopLoss.enabled,
      },
    });
  }, [onChange, risk.stopLoss]);

  const handleStopLossChange = useCallback(
    (percent: number) => {
      onChange({
        stopLoss: {
          ...risk.stopLoss,
          percent,
        },
      });
    },
    [onChange, risk.stopLoss]
  );

  const handleTakeProfitToggle = useCallback(() => {
    onChange({
      takeProfit: {
        ...risk.takeProfit,
        enabled: !risk.takeProfit.enabled,
      },
    });
  }, [onChange, risk.takeProfit]);

  const handleTakeProfitChange = useCallback(
    (percent: number) => {
      onChange({
        takeProfit: {
          ...risk.takeProfit,
          percent,
        },
      });
    },
    [onChange, risk.takeProfit]
  );

  const handleTrailingStopToggle = useCallback(() => {
    onChange({
      trailingStop: {
        ...risk.trailingStop,
        enabled: !risk.trailingStop.enabled,
      },
    });
  }, [onChange, risk.trailingStop]);

  const handleTrailingStopChange = useCallback(
    (percent: number) => {
      onChange({
        trailingStop: {
          ...risk.trailingStop,
          percent,
        },
      });
    },
    [onChange, risk.trailingStop]
  );

  const handleTimeStopToggle = useCallback(() => {
    onChange({
      timeStop: {
        ...risk.timeStop,
        enabled: !risk.timeStop.enabled,
      },
    });
  }, [onChange, risk.timeStop]);

  const handleTimeStopChange = useCallback(
    (forceExitAtHhmm: string) => {
      onChange({
        timeStop: {
          ...risk.timeStop,
          forceExitAtHhmm,
        },
      });
    },
    [onChange, risk.timeStop]
  );

  const handleEntryWindowToggle = useCallback(() => {
    onChange({
      entryWindow: {
        ...risk.entryWindow,
        enabled: !risk.entryWindow.enabled,
      },
    });
  }, [onChange, risk.entryWindow]);

  const handleEntryWindowChange = useCallback(
    (updates: Partial<RiskManagement["entryWindow"]>) => {
      onChange({
        entryWindow: {
          ...risk.entryWindow,
          ...updates,
        },
      });
    },
    [onChange, risk.entryWindow]
  );

  const handleTrailingStopExtraChange = useCallback(
    (updates: Partial<RiskManagement["trailingStop"]>) => {
      onChange({ trailingStop: { ...risk.trailingStop, ...updates } });
    },
    [onChange, risk.trailingStop]
  );

  const handleProfitProtectToggle = useCallback(() => {
    onChange({
      profitProtect: {
        ...risk.profitProtect,
        enabled: !risk.profitProtect.enabled,
      },
    });
  }, [onChange, risk.profitProtect]);

  const handleProfitProtectChange = useCallback(
    (updates: Partial<RiskManagement["profitProtect"]>) => {
      onChange({
        profitProtect: {
          ...risk.profitProtect,
          ...updates,
        },
      });
    },
    [onChange, risk.profitProtect]
  );

  const handleRegimeGuardToggle = useCallback(() => {
    onChange({
      regimeGuard: {
        ...risk.regimeGuard,
        enabled: !risk.regimeGuard.enabled,
      },
    });
  }, [onChange, risk.regimeGuard]);

  const handleRegimeGuardChange = useCallback(
    (updates: Partial<RiskManagement["regimeGuard"]>) => {
      onChange({
        regimeGuard: {
          ...risk.regimeGuard,
          ...updates,
        },
      });
    },
    [onChange, risk.regimeGuard]
  );

  return (
    <div className="ds-builder-editor space-y-4">
      {/* 진입 크기가 맨 위다 — 트레이더의 결정 순서가 "얼마 넣을지 → 어디서
          자를지 → 어디서 먹을지"라서다. 손절 뒤에 두면 리스크의 절반(노출
          크기)을 정하기 전에 손절폭부터 고르게 된다. */}
      <RuleCard
        hidden={hideCoreRules}
        id="position-sizing"
        icon={<Wallet className="h-4 w-4" />}
        title="진입 크기"
        description="한 번 진입할 때 매수할 금액이나 수량을 정합니다. 끄면 미지정 상태가 되어 워치봇 실행 수량 설정(백테스트는 주문 가능 전액)을 따릅니다."
        enabled={sizing.enabled}
        onToggle={() => handleSizingChange({ enabled: !sizing.enabled })}
        color="sky"
      >
        <fieldset>
          <legend className="mb-1 block text-xs font-medium text-slate-600">
            매수 크기 기준
          </legend>
          <div className="flex flex-wrap gap-2">
            {SIZING_BASIS_OPTIONS.map((option) => (
              <button
                key={option.value}
                type="button"
                onClick={() => handleSizingChange(sizingBasisChange(sizing, option.value))}
                aria-pressed={sizing.basis === option.value}
                disabled={hasFixedCash}
                className={cn(
                  "rounded border px-2.5 py-1 text-xs focus-ring disabled:opacity-40",
                  sizing.basis === option.value
                    ? "border-[color-mix(in_srgb,var(--ds-sticker-sky)_55%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-sticker-sky)_18%,var(--ds-surface))] font-medium text-[var(--ds-ink)]"
                    : "border-slate-200 bg-white text-slate-600 hover:bg-slate-50"
                )}
              >
                {option.label}
              </button>
            ))}
          </div>
          <p className="mt-1.5 text-xs text-slate-500">{activeSizingOption?.hint}</p>
        </fieldset>

        <div className="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
          <NumericField
            label={sizing.basis === "atr_risk" ? "트레이드당 위험 (%)" : `값 (${activeSizingOption?.suffix ?? "%"})`}
            value={sizing.value}
            min={0}
            max={activeSizingOption?.max ?? 100}
            step={activeSizingOption?.value === "fixed_qty" ? 1 : sizing.basis === "atr_risk" ? 0.1 : 0.5}
            suffix={activeSizingOption?.suffix}
            onChange={(value) => handleSizingChange({ value })}
          />
          {sizing.basis !== "atr_risk" ? (
            <NumericField
              label="또는 금액으로 (원)"
              value={sizing.fixedCash ?? 0}
              min={0}
              max={1_000_000_000}
              step={100_000}
              suffix="원"
              onChange={(value) =>
                handleSizingChange({ fixedCash: value > 0 ? value : null })
              }
            />
          ) : null}
        </div>

        {sizing.basis === "atr_risk" && !hasFixedCash ? (
          <div className="mt-3">
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <NumericField
                label="ATR 기간 (기본 14)"
                value={sizing.atrPeriod ?? 14}
                min={1}
                max={500}
                step={1}
                suffix="봉"
                onChange={(value) => handleSizingChange({ atrPeriod: Math.trunc(value) })}
              />
              <NumericField
                label="ATR 배수 (기본 2.0)"
                value={sizing.atrMultiplier ?? 2}
                min={0.1}
                max={100}
                step={0.1}
                suffix="배"
                onChange={(value) => handleSizingChange({ atrMultiplier: value })}
              />
            </div>
            <p className="mt-2 text-xs text-slate-500">
              ATR 이 아직 계산되지 않았거나 0 이하면 수량을 정하지 않고 진입을 건너뜁니다. 금액(고정 금액)과는 함께 쓸 수 없습니다.
            </p>
            {atrRiskSizingErrors(sizing).map((message) => (
              <p key={message} role="alert" className="mt-1 text-xs text-[var(--ds-ink-secondary)]">⚠ {message}</p>
            ))}
          </div>
        ) : null}

        {hasFixedCash ? (
          <p className="mt-2 text-xs text-[var(--ds-ink-secondary)]">
            금액이 입력돼 있어 <strong>금액이 우선</strong>합니다. 비율로 돌리려면 금액을 0으로 설정해 주세요.
          </p>
        ) : null}

        {needsStopLoss ? (
          <p className="mt-2 text-xs text-[var(--ds-ink-secondary)]">
            손절폭 기준은 <strong>손절이 켜져 있어야</strong> 동작합니다. 지금은 진입이 건너뛰어집니다.
          </p>
        ) : null}
      </RuleCard>

      {needsStopLoss ? (
        <div className="flex flex-wrap items-center gap-2 rounded border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-3 py-2 text-xs text-[var(--ds-ink-secondary)]">
          <span>진입 크기가 <strong>손절폭 기준</strong>입니다. 진입하려면 손절을 켜 주세요.</span>
          <button type="button" className="se-smart-chip-btn" onClick={quickStopLoss}>손절 5% 켜기</button>
        </div>
      ) : null}

      <RiskItem
        hidden={hideCoreRules}
        id="stop-loss"
        icon={<TrendingDown className="w-4 h-4" />}
        title="손절"
        description="손실이 설정값에 도달하면 청산합니다."
        enabled={risk.stopLoss.enabled}
        percent={risk.stopLoss.percent}
        onToggle={handleStopLossToggle}
        onChange={handleStopLossChange}
        color="red"
        hidePercent={risk.stopLoss.basis === "atr"}
        extra={
          <>
          <fieldset>
            <legend className="mb-1 block text-xs font-medium text-slate-600">
              손절 기준
            </legend>
            <div className="flex flex-wrap gap-2">
              {STOP_LOSS_BASIS_OPTIONS.map((option) => (
                <button
                  key={option.value}
                  type="button"
                  onClick={() => handleStopLossBasisChange(option.value)}
                  aria-pressed={risk.stopLoss.basis === option.value}
                  className={cn(
                    "rounded border px-2.5 py-1 text-xs focus-ring",
                    risk.stopLoss.basis === option.value
                      ? "border-[color-mix(in_srgb,var(--ds-danger)_55%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-danger)_16%,var(--ds-surface))] font-medium text-[var(--ds-ink)]"
                      : "border-slate-200 bg-white text-slate-600 hover:bg-slate-50"
                  )}
                >
                  {option.label}
                </button>
              ))}
            </div>
            <p className="mt-1.5 text-xs text-slate-500">
              {
                STOP_LOSS_BASIS_OPTIONS.find(
                  (option) => option.value === risk.stopLoss.basis
                )?.hint
              }
            </p>
          </fieldset>
          {risk.stopLoss.basis === "atr" ? (
            <AtrFields
              period={risk.stopLoss.atrPeriod}
              multiplier={risk.stopLoss.atrMultiplier}
              onChange={handleStopLossAtrChange}
            />
          ) : null}
          </>
        }
      />

      <RiskItem
        hidden={hideCoreRules}
        id="take-profit"
        icon={<TrendingUp className="w-4 h-4" />}
        title="익절"
        description="수익이 설정값에 도달하면 청산합니다."
        enabled={risk.takeProfit.enabled}
        percent={risk.takeProfit.percent}
        onToggle={handleTakeProfitToggle}
        onChange={handleTakeProfitChange}
        color="green"
        hidePercent={takeProfitBasisOf(risk.takeProfit) !== "entry_pct"}
        extra={
          <div className="space-y-3">
            <BasisButtons
              legend="익절 기준"
              options={TAKE_PROFIT_BASIS_OPTIONS}
              value={takeProfitBasisOf(risk.takeProfit)}
              onSelect={handleTakeProfitBasisChange}
            />
            {risk.takeProfit.basis === "atr" ? (
              <AtrFields
                period={risk.takeProfit.atrPeriod}
                multiplier={risk.takeProfit.atrMultiplier}
                onChange={handleTakeProfitExtraChange}
              />
            ) : null}
            {risk.takeProfit.basis === "r_multiple" ? (
              <OptionalNumericField
                label="R배수"
                hint="손절 거리의 몇 배에서 익절할지 정합니다. 0보다 커야 합니다."
                value={risk.takeProfit.rMultiple ?? null}
                min={0.1}
                max={100}
                step={0.1}
                suffix="R"
                onChange={(value) => handleTakeProfitExtraChange("rMultiple", value)}
              />
            ) : null}
            {rNeedsStop ? (
              <div role="alert" className="flex flex-wrap items-center gap-2 rounded border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-3 py-2 text-xs text-[var(--ds-ink-secondary)]">
                <span>{TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE}</span>
                <button type="button" className="se-smart-chip-btn" onClick={quickStopLoss}>손절 5% 켜기</button>
              </div>
            ) : null}
          </div>
        }
      />

      <RiskItem
        hidden={hideCoreRules}
        id="trailing-stop"
        icon={<Activity className="w-4 h-4" />}
        title="고점 추적 청산"
        description="진입 이후 고점(완성봉 종가)에서 설정한 %만큼 내려온 완성봉 종가가 나오면 남은 물량을 팝니다. 청산선은 내려가지 않습니다."
        enabled={risk.trailingStop.enabled}
        percent={risk.trailingStop.percent}
        onToggle={handleTrailingStopToggle}
        onChange={handleTrailingStopChange}
        color="blue"
        hidePercent={risk.trailingStop.basis === "atr"}
        extra={
          <div className="space-y-3">
          <BasisButtons
            legend="추적 기준"
            options={TRAILING_BASIS_OPTIONS}
            value={trailingBasisOf(risk.trailingStop)}
            onSelect={handleTrailingBasisChange}
          />
          {risk.trailingStop.basis === "atr" ? (
            <AtrFields
              period={risk.trailingStop.atrPeriod}
              multiplier={risk.trailingStop.atrMultiplier}
              onChange={handleTrailingAtrChange}
            />
          ) : null}
          <div className="grid gap-3 sm:grid-cols-2">
            <OptionalNumericField
              label="강세장 폭 (선택)"
              hint={
                risk.regimeGuard.enabled
                  ? "강세장으로 판정된 봉에서는 이 폭으로 넓혀 추적합니다."
                  : "아래 「강세장 판정」을 켜야 쓸 수 있습니다."
              }
              value={risk.trailingStop.bullPercent}
              min={0}
              max={100}
              step={0.1}
              suffix="%"
              onChange={(bullPercent) => handleTrailingStopExtraChange({ bullPercent })}
            />
            <OptionalNumericField
              label="작동 수익률 (선택)"
              hint="고점이 평단 대비 이 수익률에 처음 닿은 뒤부터 추적합니다. 비우면 진입 직후부터 추적합니다."
              value={risk.trailingStop.activationProfitPct}
              min={0}
              max={100}
              step={0.1}
              suffix="%"
              onChange={(activationProfitPct) => handleTrailingStopExtraChange({ activationProfitPct })}
            />
          </div>
          </div>
        }
      />

      <RuleCard
        id="profit-protect"
        icon={<ShieldCheck className="w-4 h-4" />}
        title="수익 보호"
        description="고점이 평단 대비 활성 수익률에 닿으면, 그때 평단 기준 보호 수익률 가격에 보호선을 고정합니다."
        enabled={risk.profitProtect.enabled}
        onToggle={handleProfitProtectToggle}
        color="sky"
      >
        <div className="grid gap-3 sm:grid-cols-2">
          <NumericField
            label="활성 수익률"
            value={risk.profitProtect.activationProfitPct}
            min={0}
            max={100}
            step={0.1}
            suffix="%"
            onChange={(value) => handleProfitProtectChange({ activationProfitPct: value })}
          />
          <NumericField
            label="보호 수익률"
            value={risk.profitProtect.protectProfitPct}
            min={0}
            max={100}
            step={0.1}
            suffix="%"
            onChange={(value) => handleProfitProtectChange({ protectProfitPct: value })}
          />
        </div>
        <p className="mt-2 text-xs text-slate-500">
          보호선 아래 완성봉 종가가 나오면 남은 물량을 팝니다. 체결가는 보장하지 않습니다. 보호 수익률은 활성 수익률보다 작아야 합니다.
        </p>
      </RuleCard>

      <RiskItem
        id="break-even"
        icon={<Shield className="w-4 h-4" />}
        title="본전 청산"
        description="고점이 진입가 대비 설정 비율만큼 오른 뒤 진입가로 내려오면 청산합니다. 수수료와 가격 변동으로 손실이 날 수 있습니다."
        enabled={risk.breakEven.enabled}
        percent={risk.breakEven.percent}
        onToggle={handleBreakEvenToggle}
        onChange={handleBreakEvenChange}
        color="blue"
      />

      <RuleCard
        id="entry-window"
        icon={<Clock3 className="w-4 h-4" />}
        title="진입 시간 창"
        description="신규 진입을 허용할 시간대를 정합니다."
        enabled={risk.entryWindow.enabled}
        onToggle={handleEntryWindowToggle}
        color="amber"
      >
        <div className="grid gap-3 sm:grid-cols-2">
          <LabeledField label="신규 진입 시작">
            <input
              type="time"
              value={risk.entryWindow.allowEntryAfterHhmm}
              onChange={(e) => handleEntryWindowChange({ allowEntryAfterHhmm: e.target.value })}
              className="w-full rounded border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 focus-ring"
            />
          </LabeledField>
          <LabeledField label="신규 진입 마감">
            <input
              type="time"
              value={risk.entryWindow.allowEntryBeforeHhmm}
              onChange={(e) => handleEntryWindowChange({ allowEntryBeforeHhmm: e.target.value })}
              className="w-full rounded border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 focus-ring"
            />
          </LabeledField>
        </div>
        <label className="mt-3 flex items-center gap-2 text-sm text-slate-600">
          <input
            type="checkbox"
            checked={risk.entryWindow.allowOvernight}
            onChange={(e) => handleEntryWindowChange({ allowOvernight: e.target.checked })}
            className="h-4 w-4 rounded border-slate-300 text-slate-900 focus:ring-slate-400"
          />
          다음 거래일 보유 허용
        </label>
      </RuleCard>

      <RuleCard
        id="time-stop"
        icon={<TimerReset className="w-4 h-4" />}
        title="시간 기반 청산"
        description="설정한 시각이 되면 보유 포지션을 우선 정리합니다(장중 전략용)."
        enabled={risk.timeStop.enabled}
        onToggle={handleTimeStopToggle}
        color="violet"
      >
        <LabeledField label="강제 청산 시각">
          <input
            type="time"
            value={risk.timeStop.forceExitAtHhmm}
            onChange={(e) => handleTimeStopChange(e.target.value)}
            className="w-full rounded border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 focus-ring"
          />
        </LabeledField>
      </RuleCard>

      <div className="rounded-lg border border-slate-200 bg-slate-50 p-3">
        <p className="mb-1 text-sm font-medium text-slate-900">보유 기간 청산</p>
        <p className="mb-3 text-xs text-slate-500">
          입력 시 장마감 강제청산 스위치와 독립으로 적용됩니다(비움=미사용).
        </p>
        <div className="grid gap-3 sm:grid-cols-2">
          <OptionalNumericField
            label="최대 보유 봉 수"
            value={risk.timeStop.maxBars ?? null}
            min={1}
            max={100000}
            step={1}
            suffix="봉"
            onChange={(value) => handleTimeStopLimitChange("maxBars", value === null ? null : Math.trunc(value))}
          />
          <OptionalNumericField
            label="최대 보유 거래일 수"
            value={risk.timeStop.maxDays ?? null}
            min={1}
            max={10000}
            step={1}
            suffix="일"
            onChange={(value) => handleTimeStopLimitChange("maxDays", value === null ? null : Math.trunc(value))}
          />
        </div>
      </div>

      <div className="rounded-lg border border-slate-200 bg-slate-50 p-3">
        <p className="mb-1 text-sm font-medium text-slate-900">매도 후 재진입 대기</p>
        <p className="mb-3 text-xs text-slate-500">청산 뒤 설정한 봉 수 동안 같은 종목에 다시 진입하지 않습니다(비움=미사용).</p>
        <OptionalNumericField
          label="대기 봉 수"
          value={risk.reentryCooldown?.bars ?? null}
          min={1}
          max={100000}
          step={1}
          suffix="봉"
          onChange={(value) => handleReentryChange({ bars: value === null ? null : Math.trunc(value) })}
        />
        <label className="mt-3 flex items-center gap-2 text-sm text-slate-600">
          <input
            type="checkbox"
            checked={risk.reentryCooldown?.after === "loss_exit"}
            onChange={(e) => handleReentryChange({ after: e.target.checked ? "loss_exit" : null })}
            className="h-4 w-4 rounded border-slate-300 text-slate-900 focus:ring-slate-400"
          />
          손실 청산 후에만 대기
        </label>
      </div>

      <div className="rounded-lg border border-slate-200 bg-slate-50 p-3">
        <p className="mb-1 text-sm font-medium text-slate-900">최대 추가매수 횟수</p>
        <p className="mb-3 text-xs text-slate-500">한 포지션에 추가매수할 수 있는 최대 횟수입니다(비움=제한 없음).</p>
        <OptionalNumericField
          label="추가매수 횟수"
          value={risk.maxScaleInCount ?? null}
          min={1}
          max={1000}
          step={1}
          suffix="회"
          onChange={(value) => handleMaxScaleInChange(value === null ? null : Math.trunc(value))}
        />
      </div>

      <RuleCard
        id="regime-guard"
        icon={<Shield className="w-4 h-4" />}
        title="강세장 판정·일반 매도 비율"
        description="최근 확인 봉 동안 RSI 최저값이 하한 이상이고 종가가 추세 EMA 이상이면 강세장으로 봅니다. 강세장 봉의 일반 매도(조건 청산·익절)만 비율로 줄이며, 손절·보호 청산은 항상 전량입니다."
        enabled={risk.regimeGuard.enabled}
        onToggle={handleRegimeGuardToggle}
        color="slate"
      >
        <div className="grid gap-3 sm:grid-cols-2">
          <NumericField
            label="RSI 하한"
            value={risk.regimeGuard.bullFloor}
            min={0}
            max={100}
            step={0.5}
            onChange={(value) => handleRegimeGuardChange({ bullFloor: value })}
          />
          <NumericField
            label="확인 봉 수"
            value={risk.regimeGuard.regimeLookback}
            min={1}
            max={500}
            step={1}
            onChange={(value) => handleRegimeGuardChange({ regimeLookback: value })}
          />
          <NumericField
            label="RSI 기간"
            value={risk.regimeGuard.rsiPeriod}
            min={1}
            max={500}
            step={1}
            onChange={(value) => handleRegimeGuardChange({ rsiPeriod: value })}
          />
          <NumericField
            label="추세 EMA 기간"
            value={risk.regimeGuard.trendPeriod}
            min={1}
            max={500}
            step={1}
            onChange={(value) => handleRegimeGuardChange({ trendPeriod: value })}
          />
          <OptionalNumericField
            label="강세장 일반 매도 비율 (선택)"
            hint="0 초과 1 이하. 0.5 면 남은 수량의 절반(내림, 최소 1주)만 팝니다. 비우면 줄이지 않습니다."
            value={risk.regimeGuard.bullSellFraction}
            min={0}
            max={1}
            step={0.05}
            onChange={(bullSellFraction) => handleRegimeGuardChange({ bullSellFraction })}
          />
        </div>
      </RuleCard>

      <RuleCard
        id="max-daily-buys"
        icon={<Repeat className="w-4 h-4" />}
        title="종목별 하루 매수 횟수"
        description="이 전략이 한 종목을 하루에 매수하는 주문 수(체결된 주문 기준)를 제한합니다. 종목마다 따로 셉니다."
        enabled={risk.maxDailyBuysPerSymbol !== null}
        onToggle={() => onChange({ maxDailyBuysPerSymbol: risk.maxDailyBuysPerSymbol === null ? 1 : null })}
        color="amber"
      >
        <NumericField
          label="하루 최대 매수 횟수"
          value={risk.maxDailyBuysPerSymbol ?? 1}
          min={1}
          max={1000}
          step={1}
          suffix="회"
          onChange={(value) => onChange({ maxDailyBuysPerSymbol: value })}
        />
      </RuleCard>

      {onMaxPositionSizeChange ? (
        <RuleCard
          id="max-position-size"
          icon={<Wallet className="w-4 h-4" />}
          title="종목별 최대 포지션 비중"
          description="한 종목의 보유 금액이 계좌 기준 이 비율을 넘지 않게 매수를 제한합니다. 0 이상 1 이하 비율(0.2 = 20%)로 적습니다."
          enabled={maxPositionSize !== undefined}
          onToggle={() => onMaxPositionSizeChange(maxPositionSize === undefined ? 0.2 : undefined)}
          color="slate"
        >
          <NumericField
            label="최대 포지션 비중 (0~1)"
            value={maxPositionSize ?? 0.2}
            min={0}
            max={1}
            step={0.05}
            onChange={(value) => onMaxPositionSizeChange(value)}
          />
        </RuleCard>
      ) : null}

      {onWatchBotChange ? (
        <RuleCard
          id="watch-bot-execution"
          icon={<Clock3 className="w-4 h-4" />}
          title="워치봇 실행 설정"
          description="신호 봉과 백테스트·워치봇이 같은 뜻으로 읽는 거래 비용을 정합니다. 비우면 YAML 에 적지 않습니다."
          enabled={watchBot?.signal_timeframe !== undefined || watchBot?.execution_costs !== undefined}
          onToggle={() => (watchBot?.signal_timeframe !== undefined || watchBot?.execution_costs !== undefined
            ? updateWatchBot({ signal_timeframe: undefined, execution_costs: undefined })
            : updateWatchBot({ signal_timeframe: "1d" }))}
          color="slate"
        >
          <div className="grid gap-3 sm:grid-cols-2">
            <LabeledField label="신호 봉">
              <select
                value={signalTimeframe ?? ""}
                onChange={(e) => updateWatchBot({ signal_timeframe: e.target.value || undefined })}
                className="w-full rounded border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 focus-ring"
                aria-label="워치봇 신호 봉"
              >
                <option value="">지정 안 함</option>
                {signalTimeframe && !(WATCH_BOT_TIMEFRAMES as readonly string[]).includes(signalTimeframe)
                  ? <option value={signalTimeframe}>{signalTimeframe}</option> : null}
                {WATCH_BOT_TIMEFRAMES.map((value) => <option key={value} value={value}>{value}</option>)}
              </select>
            </LabeledField>
            {EXECUTION_COST_FIELDS.map(({ key, label }) => (
              <OptionalNumericField
                key={key}
                label={label}
                value={watchBot?.execution_costs?.[key] ?? null}
                min={0}
                max={100}
                step={0.01}
                onChange={(value) => updateExecutionCost(key, value)}
              />
            ))}
          </div>
        </RuleCard>
      ) : null}

      {onStrategyOrderChange ? (
        <RuleCard
          id="strategy-order"
          icon={<Repeat className="w-4 h-4" />}
          title="전략 주문 유형 (선택)"
          description="진입·청산 신호를 어떤 주문으로 낼지 정합니다. 시장가(기본)는 YAML 에 아무것도 적지 않습니다. 손절·보호 청산은 이 설정과 무관하게 즉시 나갑니다."
          enabled={orderType !== "market"}
          onToggle={() => onStrategyOrderChange(setStrategyOrderType(strategyOrder, orderType === "market" ? "limit" : "market"))}
          color="sky"
        >
          <div className="space-y-3">
            <BasisButtons
              legend="주문 유형"
              options={ORDER_TYPE_OPTIONS}
              value={orderType}
              onSelect={(value) => onStrategyOrderChange(setStrategyOrderType(strategyOrder, value))}
            />
            <BasisButtons
              legend="오프셋 방식"
              options={ORDER_OFFSET_OPTIONS}
              value={orderOffsetMode}
              onSelect={(mode) => onStrategyOrderChange(setStrategyOrderOffset(strategyOrder, mode, mode === "pct" ? (strategyOrder?.offset_ticks ?? null) : (strategyOrder?.offset_pct ?? null)))}
            />
            <OptionalNumericField
              label={orderOffsetMode === "pct" ? "가격 오프셋 (%)" : "가격 오프셋 (틱)"}
              hint={orderType === "stop" ? "스톱은 0이 아닌 오프셋이 필요합니다." : "비우면 0(신호 봉 종가)입니다."}
              value={(orderOffsetMode === "pct" ? strategyOrder?.offset_pct : strategyOrder?.offset_ticks) ?? null}
              min={orderOffsetMode === "pct" ? -20 : -500}
              max={orderOffsetMode === "pct" ? 20 : 500}
              step={orderOffsetMode === "pct" ? 0.1 : 1}
              suffix={orderOffsetMode === "pct" ? "%" : "틱"}
              onChange={(value) => onStrategyOrderChange(setStrategyOrderOffset(strategyOrder, orderOffsetMode, value))}
            />
            <BasisButtons
              legend="유효기간"
              options={ORDER_TIF_OPTIONS}
              value={strategyOrder?.time_in_force ?? "BAR"}
              onSelect={(value) => onStrategyOrderChange(setStrategyOrderTimeInForce(strategyOrder, value))}
            />
            {orderNotice ? (
              <p role="note" className="rounded border border-amber-300 bg-amber-50 px-2 py-1 text-xs text-amber-800">{orderNotice}</p>
            ) : null}
          </div>
        </RuleCard>
      ) : null}

      {orderErrors.length > 0 ? (
        <div role="alert" className="rounded border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-3 py-2 text-xs text-[var(--ds-ink-secondary)]">
          {orderErrors.map((message) => (
            <p key={message}>{message}</p>
          ))}
        </div>
      ) : null}

      <section
        id="portfolio-risk-limits"
        aria-labelledby="portfolio-risk-limits-title"
        className="rounded-lg border border-slate-200 bg-slate-50 p-3"
      >
        <div className="mb-2 flex items-center gap-2">
          <span className="text-slate-500" aria-hidden="true"><ShieldCheck className="h-4 w-4" /></span>
          <h3 id="portfolio-risk-limits-title" className="text-sm font-medium text-slate-900">포트폴리오 위험 한도</h3>
        </div>
        <p className="mb-3 text-xs text-slate-500">
          여러 종목을 한 현금 풀로 운용할 때(공유 현금) 적용하는 한도입니다. 칸을 비우면 꺼짐이며, 기본은 모두 꺼져 있습니다.
          한도가 발동해도 <strong>신규 진입만 막고</strong> 보유 종목의 손절·익절·매도 신호 청산은 계속 허용합니다.
        </p>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {PORTFOLIO_RISK_FIELDS.map((field) => (
            <OptionalNumericField
              key={field.key}
              label={field.label}
              hint={field.hint}
              value={risk[field.key]}
              min={field.min}
              max={field.max}
              step={field.step}
              suffix={field.suffix}
              onChange={(value) => onChange({ [field.key]: portfolioRiskValue(field.integer, value) })}
            />
          ))}
        </div>
      </section>

      <RuleCard
        id="volatility-target"
        icon={<Activity className="h-4 w-4" />}
        title="변동성 목표 스케일링"
        description="최근 실현 변동성이 목표보다 높으면 진입 수량을 줄이고, 낮아도 최대 배율을 넘겨 키우지 않습니다. 사이징 방식과 함께 쓰는 보정입니다."
        enabled={risk.volatilityTarget.enabled}
        onToggle={() => onChange({ volatilityTarget: toggleVolatilityTarget(risk.volatilityTarget) })}
        color="violet"
      >
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          <NumericField
            label="목표 연 변동성 (%)"
            value={risk.volatilityTarget.targetAnnualPct}
            min={0.1}
            max={500}
            step={0.5}
            suffix="%"
            onChange={(value) => onChange({ volatilityTarget: { ...risk.volatilityTarget, targetAnnualPct: value } })}
          />
          <NumericField
            label="측정 봉 수 (기본 20)"
            value={risk.volatilityTarget.lookbackBars}
            min={3}
            max={1000}
            step={1}
            suffix="봉"
            onChange={(value) => onChange({ volatilityTarget: { ...risk.volatilityTarget, lookbackBars: Math.trunc(value) } })}
          />
          <NumericField
            label="최대 배율 (기본 1.0)"
            value={risk.volatilityTarget.maxScale}
            min={0.1}
            max={10}
            step={0.1}
            suffix="배"
            onChange={(value) => onChange({ volatilityTarget: { ...risk.volatilityTarget, maxScale: value } })}
          />
        </div>
        <p className="mt-2 text-xs text-slate-500">
          목표 연 변동성은 0보다 커야 하고 측정 봉 수는 3 이상의 정수, 최대 배율은 0보다 커야 합니다. 데이터가 부족하거나 변동성이 0이면 진입 수량을 정하지 않고 건너뜁니다.
        </p>
      </RuleCard>

      {riskErrors.length > 0 ? (
        <div role="alert" className="rounded border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-3 py-2 text-xs text-[var(--ds-ink-secondary)]">
          {riskErrors.map((message) => (
            <p key={message}>{message}</p>
          ))}
        </div>
      ) : null}

      <div className="rounded-lg bg-slate-50 p-3">
        <div className="flex items-start gap-2">
          <Shield className="mt-0.5 h-4 w-4 text-slate-400" aria-hidden="true" />
          <div className="text-xs text-slate-500">
            <p>위험 관리 설정은 전략 YAML 에 저장되어 워치봇과 백테스트가 같은 뜻으로 읽습니다.</p>
            <p className="mt-1">익절은 진입가 대비 %, 고점 추적 청산은 진입 이후 완성봉 종가 고점 대비 %입니다. 손절은 위에서 고른 기준을 따릅니다.</p>
            <p className="mt-1">백테스트 설정에서 이 위험 규칙을 과거 데이터로 시험할 수 있는지 확인합니다. 지원되지 않는 조건은 실행 전에 알려드립니다.</p>
          </div>
        </div>
      </div>
    </div>
  );
}

interface RiskItemProps {
  id: string;
  icon: ReactNode;
  title: string;
  description: string;
  enabled: boolean;
  percent: number;
  onToggle: () => void;
  onChange: (percent: number) => void;
  color: "red" | "green" | "blue";
  /** 켜졌을 때 퍼센트 입력 아래에 덧붙일 UI. **옵셔널** — 익절·트레일링도 이 컴포넌트를 쓴다. */
  extra?: ReactNode;
  /** ATR·R배수 기준에서는 퍼센트 입력을 숨긴다. */
  hidePercent?: boolean;
  hidden?: boolean;
}

function RiskItem({
  id,
  icon,
  title,
  description,
  enabled,
  percent,
  onToggle,
  onChange,
  color,
  extra,
  hidePercent,
  hidden = false,
}: RiskItemProps) {
  if (hidden) return null;
  // 켜진 카드의 옅은 색 바탕은 ds 토큰을 섞어 만든다. Tailwind `dark:` 는 OS 설정을 따라
  // 앱 어두운 테마에서 밝은 분홍 바탕 + 밝은 ds 글자(판독 불가)가 됐다(LIVE2 W07).
  const colorClasses = {
    red: {
      bg: "bg-[color-mix(in_srgb,var(--ds-danger)_10%,var(--ds-surface))]",
      border: "border-[color-mix(in_srgb,var(--ds-danger)_40%,var(--ds-hairline))]",
      icon: "text-red-500",
      toggle: "toggle-red",
      range: "range-red",
    },
    green: {
      bg: "bg-[color-mix(in_srgb,var(--ds-success)_10%,var(--ds-surface))]",
      border: "border-[color-mix(in_srgb,var(--ds-success)_40%,var(--ds-hairline))]",
      icon: "text-green-500",
      toggle: "toggle-green",
      range: "range-green",
    },
    blue: {
      bg: "bg-[color-mix(in_srgb,var(--ds-primary)_10%,var(--ds-surface))]",
      border: "border-[color-mix(in_srgb,var(--ds-primary)_40%,var(--ds-hairline))]",
      icon: "text-blue-500",
      toggle: "toggle-blue",
      range: "range-blue",
    },
  };

  const toggleId = `toggle-${id}`;
  const sliderId = `slider-${id}`;
  const numberId = `number-${id}`;

  return (
    <div
      className={cn(
        "rounded-lg border p-3 transition-colors",
        enabled ? colorClasses[color].bg : "bg-slate-50",
        enabled ? colorClasses[color].border : "border-slate-200"
      )}
    >
      <div className="mb-2 flex items-center justify-between">
        <div className="flex items-center gap-2">
          <span className={cn(enabled ? colorClasses[color].icon : "text-slate-400")} aria-hidden="true">
            {icon}
          </span>
          <label
            htmlFor={toggleId}
            className="cursor-pointer text-sm font-medium text-slate-900"
          >
            {title}
          </label>
        </div>
        <input
          type="checkbox"
          id={toggleId}
          checked={enabled}
          onChange={onToggle}
          className={cn("toggle-switch", colorClasses[color].toggle)}
          aria-label={`${title} ${enabled ? "활성화됨" : "비활성화됨"}`}
          role="switch"
          aria-checked={enabled}
        />
      </div>

      <p className="mb-2 text-xs text-slate-500">{description}</p>

      {enabled && !hidePercent && (
        <div className="flex items-center gap-2">
          <label htmlFor={sliderId} className="sr-only">{title} 퍼센트 슬라이더</label>
          <input
            id={sliderId}
            type="range"
            min={1}
            max={50}
            step={0.5}
            value={percent}
            onChange={(e) => onChange(parseFloat(e.target.value))}
            className={cn("flex-1", colorClasses[color].range)}
            aria-valuemin={1}
            aria-valuemax={50}
            aria-valuenow={percent}
            aria-label={`${title} 퍼센트`}
          />
          <div className="flex items-center gap-1">
            <label htmlFor={numberId} className="sr-only">{title} 퍼센트 입력</label>
            <input
              id={numberId}
              type="number"
              min={0.1}
              max={100}
              step={0.1}
              value={percent}
              onChange={(e) => onChange(parseFloat(e.target.value) || 0)}
              className="w-16 rounded border border-slate-200 bg-white px-2 py-1 text-center text-sm focus-ring"
              aria-label={`${title} 퍼센트 값`}
            />
            <span className="text-sm text-slate-500" aria-hidden="true">%</span>
          </div>
        </div>
      )}

      {enabled && extra ? <div className="mt-3">{extra}</div> : null}
    </div>
  );
}

interface RuleCardProps {
  id: string;
  icon: ReactNode;
  title: string;
  description: string;
  enabled: boolean;
  onToggle: () => void;
  color: "amber" | "violet" | "sky" | "slate";
  children: ReactNode;
  hidden?: boolean;
}

function RuleCard({
  id,
  icon,
  title,
  description,
  enabled,
  onToggle,
  color,
  children,
  hidden = false,
}: RuleCardProps) {
  if (hidden) return null;
  // RiskItem 과 같이 ds 토큰 혼합색으로 칠한다. 회색(slate) 팔레트는 이미 ds 토큰에 묶여 있어
  // `dark:` 변형을 두면 OS 어두움 + 앱 밝음에서 거꾸로 칠해진다(LIVE2-FIX-W-UI-F1 B1).
  const colorClasses = {
    amber: {
      bg: "bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))]",
      border: "border-[color-mix(in_srgb,var(--ds-warning)_40%,var(--ds-hairline))]",
      icon: "text-amber-500",
    },
    violet: {
      bg: "bg-[color-mix(in_srgb,var(--ds-sticker-purple)_12%,var(--ds-surface))]",
      border: "border-[color-mix(in_srgb,var(--ds-sticker-purple)_40%,var(--ds-hairline))]",
      icon: "text-violet-500",
    },
    sky: {
      bg: "bg-[color-mix(in_srgb,var(--ds-sticker-sky)_12%,var(--ds-surface))]",
      border: "border-[color-mix(in_srgb,var(--ds-sticker-sky)_45%,var(--ds-hairline))]",
      icon: "text-sky-500",
    },
    slate: {
      bg: "bg-slate-100",
      border: "border-slate-300",
      icon: "text-slate-500",
    },
  };

  return (
    <div
      className={cn(
        "rounded-lg border p-3 transition-colors",
        enabled ? colorClasses[color].bg : "bg-slate-50",
        enabled ? colorClasses[color].border : "border-slate-200"
      )}
    >
      <div className="mb-2 flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <span className={cn(enabled ? colorClasses[color].icon : "text-slate-400")} aria-hidden="true">
            {icon}
          </span>
          <label htmlFor={`toggle-${id}`} className="cursor-pointer text-sm font-medium text-slate-900">
            {title}
          </label>
        </div>
        <input
          type="checkbox"
          id={`toggle-${id}`}
          checked={enabled}
          onChange={onToggle}
          className="toggle-switch"
          role="switch"
          aria-checked={enabled}
        />
      </div>
      <p className="mb-3 text-xs text-slate-500">{description}</p>
      {enabled ? children : null}
    </div>
  );
}

function LabeledField({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <label className="block">
      <span className="mb-1 block text-xs font-medium text-slate-600">{label}</span>
      {children}
    </label>
  );
}

function NumericField({
  label,
  value,
  min,
  max,
  step,
  suffix,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  suffix?: string;
  onChange: (value: number) => void;
}) {
  return (
    <LabeledField label={label}>
      <div className="flex items-center gap-2">
        <input
          type="number"
          min={min}
          max={max}
          step={step}
          value={value}
          onChange={(e) => onChange(parseFloat(e.target.value) || 0)}
          className="w-full rounded border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 focus-ring"
        />
        {suffix ? <span className="shrink-0 whitespace-nowrap text-sm text-slate-500">{suffix}</span> : null}
      </div>
    </LabeledField>
  );
}

/** 비우면 null(YAML 에 적지 않음). 선택 입력에 0 을 끼워 넣지 않는다. */
function OptionalNumericField({
  label,
  hint,
  value,
  min,
  max,
  step,
  suffix,
  onChange,
}: {
  label: string;
  hint?: string;
  value: number | null;
  min: number;
  max: number;
  step: number;
  suffix?: string;
  onChange: (value: number | null) => void;
}) {
  return (
    <LabeledField label={label}>
      <div className="flex items-center gap-2">
        <input
          type="number"
          min={min}
          max={max}
          step={step}
          value={value ?? ""}
          placeholder="없음"
          onChange={(e) => {
            const parsed = parseFloat(e.target.value);
            onChange(e.target.value.trim() === "" || Number.isNaN(parsed) ? null : parsed);
          }}
          className="w-full rounded border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 focus-ring"
        />
        {suffix ? <span className="shrink-0 whitespace-nowrap text-sm text-slate-500">{suffix}</span> : null}
      </div>
      {hint ? <span className="mt-1 block text-xs text-slate-500">{hint}</span> : null}
    </LabeledField>
  );
}

const BASIS_BUTTON_ON =
  "border-[color-mix(in_srgb,var(--ds-primary)_55%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-primary)_16%,var(--ds-surface))] font-medium text-[var(--ds-ink)]";

function BasisButtons<T extends string>({
  legend,
  options,
  value,
  onSelect,
}: {
  legend: string;
  options: { value: T; label: string; hint: string }[];
  value: T;
  onSelect: (value: T) => void;
}) {
  return (
    <fieldset>
      <legend className="mb-1 block text-xs font-medium text-slate-600">{legend}</legend>
      <div className="flex flex-wrap gap-2">
        {options.map((option) => (
          <button
            key={option.value}
            type="button"
            onClick={() => onSelect(option.value)}
            aria-pressed={value === option.value}
            className={cn(
              "rounded border px-2.5 py-1 text-xs focus-ring",
              value === option.value ? BASIS_BUTTON_ON : "border-slate-200 bg-white text-slate-600 hover:bg-slate-50"
            )}
          >
            {option.label}
          </button>
        ))}
      </div>
      <p className="mt-1.5 text-xs text-slate-500">{options.find((option) => option.value === value)?.hint}</p>
    </fieldset>
  );
}

function AtrFields({
  period,
  multiplier,
  onChange,
}: {
  period?: number | null;
  multiplier?: number | null;
  onChange: (key: "atrPeriod" | "atrMultiplier", value: number | null) => void;
}) {
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <OptionalNumericField
        label="ATR 기간"
        hint="1 이상의 정수입니다."
        value={period ?? null}
        min={1}
        max={500}
        step={1}
        suffix="봉"
        onChange={(value) => onChange("atrPeriod", value === null ? null : Math.trunc(value))}
      />
      <OptionalNumericField
        label="ATR 배수"
        hint="0보다 커야 합니다."
        value={multiplier ?? null}
        min={0.1}
        max={100}
        step={0.1}
        suffix="배"
        onChange={(value) => onChange("atrMultiplier", value)}
      />
    </div>
  );
}
