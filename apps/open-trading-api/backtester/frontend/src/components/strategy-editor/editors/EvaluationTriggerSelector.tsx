"use client";

import { AlertTriangle, Check } from "@/generated/frontend-shared/ui/icons";
import {
  GRAPH_TRIGGER_DEFINITIONS,
  graphHasLiveOnlyTrigger,
} from "@/generated/frontend-shared/strategy/runtimeSupport";
import type { BuilderAlgorithmEntrypoint, BuilderGraphTrigger } from "@/generated/frontend-shared/strategy/builder-types";
import { cn } from "@/lib/utils";

interface EvaluationTriggerSelectorProps {
  entrypoints: readonly BuilderAlgorithmEntrypoint[];
  onChange: (triggers: BuilderGraphTrigger[]) => void;
  readonly?: boolean;
}

export function EvaluationTriggerSelector({
  entrypoints,
  onChange,
  readonly = false,
}: EvaluationTriggerSelectorProps) {
  const selected = entrypoints.map((entrypoint) => entrypoint.trigger);
  const hasBarAndSession =
    selected.includes("bar_close") &&
    (selected.includes("session_open") || selected.includes("session_close"));
  const hasFillAndClose =
    selected.includes("order_fill") && selected.includes("position_closed");
  const toggle = (trigger: BuilderGraphTrigger) => {
    if (readonly) return;
    const next = selected.includes(trigger)
      ? selected.filter((candidate) => candidate !== trigger)
      : [...selected, trigger];
    if (next.length > 0) onChange(next);
  };

  return (
    <section className="space-y-4" aria-labelledby="evaluation-trigger-title">
      <div>
        <h2 id="evaluation-trigger-title" className="text-lg font-semibold text-slate-900">
          평가 시점
        </h2>
        <p className="mt-1 text-sm leading-6 text-slate-500">
          전략을 언제 평가할지 고릅니다. 여러 개를 함께 고를 수 있습니다. 「주문 체결」·「포지션 전량 청산」은 이미 낸 주문의 결과로만
          생기므로, 첫 주문을 내려면 봉 마감·실시간 시세·세션 시작/종료 중 하나를 함께 고르세요.
        </p>
      </div>

      <div className="grid gap-3 md:grid-cols-2">
        {GRAPH_TRIGGER_DEFINITIONS.map((definition) => {
          const checked = selected.includes(definition.value);
          return (
            <label
              key={definition.value}
              className={cn(
                "flex gap-3 rounded-2xl border p-4 transition-colors",
                checked
                  ? "border-primary bg-primary/5"
                  : "border-slate-200 bg-white",
                readonly ? "cursor-default" : "cursor-pointer hover:border-primary/60",
              )}
            >
              <input
                type="checkbox"
                checked={checked}
                disabled={readonly || (checked && selected.length === 1)}
                onChange={() => toggle(definition.value)}
                className="mt-1"
              />
              <span className="min-w-0 flex-1">
                <span className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-semibold text-slate-900">
                    {definition.label}
                  </span>
                  <span
                    className={cn(
                      "rounded-full px-2 py-0.5 text-[10px] font-semibold",
                      definition.backtest === "supported"
                        ? "bg-[color-mix(in_srgb,var(--ds-success)_16%,var(--ds-surface))] text-[var(--ds-ink-secondary)]"
                        : "bg-[color-mix(in_srgb,var(--ds-warning)_16%,var(--ds-surface))] text-[var(--ds-ink-secondary)]",
                    )}
                  >
                    {definition.backtest === "supported" ? "백테스트 지원" : "라이브 전용"}
                  </span>
                </span>
                <span className="mt-1 block text-xs leading-5 text-slate-500">
                  {/* BD-12: 옆 배지가 이미 「라이브 전용」을 말하므로 설명 끝의 같은 표시는 뺀다. */}
                  {definition.description.replace(/\s*\(실전 전용\)$/, "")}
                </span>
              </span>
              {checked ? <Check className="mt-1 h-4 w-4 flex-none text-primary" aria-hidden="true" /> : null}
            </label>
          );
        })}
      </div>

      {graphHasLiveOnlyTrigger(entrypoints) ? (
        <div className="flex gap-2 rounded-xl border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-3 py-2 text-xs leading-5 text-[var(--ds-ink-secondary)]">
          <AlertTriangle className="mt-0.5 h-4 w-4 flex-none text-[var(--ds-warning)]" aria-hidden="true" />
          백테스트와 모의 실행에는 실제 체결 순서가 없어 실전에서만 생기는 사건으로는 평가하지 않습니다.
        </div>
      ) : null}
      {hasBarAndSession ? (
        <div className="flex gap-2 rounded-xl border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-3 py-2 text-xs leading-5 text-[var(--ds-ink-secondary)]">
          <AlertTriangle className="mt-0.5 h-4 w-4 flex-none text-[var(--ds-warning)]" aria-hidden="true" />
          봉 마감이 켜져 있으면 세션 옵션 조건이 사실상 항상 함께 열립니다
        </div>
      ) : null}
      {hasFillAndClose ? (
        <div className="flex gap-2 rounded-xl border border-[color-mix(in_srgb,var(--ds-warning)_45%,var(--ds-hairline))] bg-[color-mix(in_srgb,var(--ds-warning)_10%,var(--ds-surface))] px-3 py-2 text-xs leading-5 text-[var(--ds-ink-secondary)]">
          <AlertTriangle className="mt-0.5 h-4 w-4 flex-none text-[var(--ds-warning)]" aria-hidden="true" />
          최종 청산 체결에서는 두 번 평가됩니다
        </div>
      ) : null}
      {readonly ? (
        <p className="text-xs text-slate-500">읽기 전용 전략입니다. 복제하면 평가 시점을 편집할 수 있습니다.</p>
      ) : null}
    </section>
  );
}
