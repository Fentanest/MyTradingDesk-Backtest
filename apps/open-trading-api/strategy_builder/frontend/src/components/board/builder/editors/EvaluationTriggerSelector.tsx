"use client";

import { AlertTriangle, Check } from "@/generated/frontend-shared/ui/icons";
import {
  GRAPH_TRIGGER_DEFINITIONS,
  graphHasLiveOnlyTrigger,
} from "@/lib/builder/runtimeSupport";
import type { BuilderAlgorithmEntrypoint, BuilderGraphTrigger } from "@/types/builder";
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
        <h2 id="evaluation-trigger-title" className="text-lg font-semibold text-slate-900 dark:text-white">
          평가 시점
        </h2>
        <p className="mt-1 text-sm leading-6 text-slate-500 dark:text-slate-400">
          여러 시작 사건을 함께 고를 수 있습니다. 체결 후속 사건만 고르면 최초 주문을 만들 수 없으므로
          봉 마감·실시간 시세·세션 경계 중 하나를 함께 선택하세요.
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
                  : "border-slate-200 bg-white dark:border-slate-700 dark:bg-slate-900",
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
                  <span className="text-sm font-semibold text-slate-900 dark:text-white">
                    {definition.label}
                  </span>
                  <span
                    className={cn(
                      "rounded-full px-2 py-0.5 text-[10px] font-semibold",
                      definition.backtest === "supported"
                        ? "bg-emerald-100 text-emerald-700 dark:bg-emerald-900/30 dark:text-emerald-300"
                        : "bg-amber-100 text-amber-700 dark:bg-amber-900/30 dark:text-amber-300",
                    )}
                  >
                    {definition.backtest === "supported" ? "백테스트 지원" : "라이브 전용"}
                  </span>
                </span>
                <span className="mt-1 block text-xs leading-5 text-slate-500 dark:text-slate-400">
                  {definition.description}
                </span>
              </span>
              {checked ? <Check className="mt-1 h-4 w-4 flex-none text-primary" aria-hidden="true" /> : null}
            </label>
          );
        })}
      </div>

      {graphHasLiveOnlyTrigger(entrypoints) ? (
        <div className="flex gap-2 rounded-xl border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-800 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200">
          <AlertTriangle className="mt-0.5 h-4 w-4 flex-none" aria-hidden="true" />
          실제 틱·체결 순서가 없는 OHLC 백테스트와 dry-run에서는 라이브 전용 사건을 만들어내지 않습니다.
        </div>
      ) : null}
      {hasBarAndSession ? (
        <div className="flex gap-2 rounded-xl border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-800 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200">
          <AlertTriangle className="mt-0.5 h-4 w-4 flex-none" aria-hidden="true" />
          봉 마감이 켜져 있으면 세션 옵션 조건이 사실상 항상 함께 열립니다
        </div>
      ) : null}
      {hasFillAndClose ? (
        <div className="flex gap-2 rounded-xl border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-800 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200">
          <AlertTriangle className="mt-0.5 h-4 w-4 flex-none" aria-hidden="true" />
          최종 청산 체결에서는 두 번 평가됩니다
        </div>
      ) : null}
      {readonly ? (
        <p className="text-xs text-slate-500">읽기 전용 전략입니다. 복제하면 평가 시점을 편집할 수 있습니다.</p>
      ) : null}
    </section>
  );
}
