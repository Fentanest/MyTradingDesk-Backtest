"use client";

import { useMemo, useRef } from "react";
import { StrategyFlowEditor } from "@/generated/frontend-shared/strategy-editor/StrategyFlowEditor";
import type {
  ActiveStrategyContext,
  StrategyEditorApiAdapter,
  StrategyFlowEditorProps,
} from "@/generated/frontend-shared/strategy-editor/types";
import { normalizeStrategyTimeframe } from "@/generated/frontend-shared/strategy/strategy-timeframes";
import { humanizeServerValidationError } from "@/generated/frontend-shared/strategy/yamlNormalization";
import { parseYamlToBuilderState } from "@/lib/strategy-editor/document";
import {
  deleteStrategyYaml,
  getStrategyYaml,
  listStrategies,
  saveStrategyYaml,
} from "@/lib/api/strategies";
import {
  createStrategyValidationSession,
  getTemplate,
  listTemplates,
} from "@/lib/api/files";
import {
  getStrategyVersion,
  listStrategyVersions,
  restoreStrategyVersion,
} from "@/lib/api/strategy-history";
import { SignalPreviewPanel } from "@/components/charts/SignalPreviewPanel";
import type { PreviewMarket } from "@/lib/api/signal-preview";
import { formatKstIsoDate } from "@/lib/markets/shared/desk-format";
import { shiftMonthsYmd } from "@/lib/backtest-time";
import { workbenchStore } from "@/lib/strategy-editor/workbench-store";
import { strategyCheckErrorSummary } from "@/components/backtest/StrategyCheckDetails";
import { wtsIssueText } from "@/lib/strategy-editor/wts-compat";
import { resolveBacktestSession, resolveBacktestVenue } from "@/lib/api/backtest-run-check";
import type { UsOrderWindow } from "@/types";

function rethrowWithFirstErrorDetail(err: unknown, fallback: string): never {
  const firstErr = (err as { payload?: { first_error?: { message?: unknown } } } | null)?.payload?.first_error;
  const detailMsg = typeof firstErr?.message === "string" ? firstErr.message.trim() : "";
  if (detailMsg) {
    const detail = humanizeServerValidationError(detailMsg);
    const baseMsg = err instanceof Error && err.message ? err.message.trim() : fallback;
    if (/[가-힣]/.test(baseMsg) && !baseMsg.includes(detail)) {
      throw new Error(`${baseMsg} (${detail})`);
    }
    if (!/[가-힣]/.test(baseMsg)) {
      throw new Error(detail);
    }
  }
  throw err;
}

interface StrategyEditorProps {
  selectedStrategyId?: string | null;
  selectionRequestKey?: number;
  deletedStrategyEvent?: StrategyFlowEditorProps["deletedStrategyEvent"];
  newStrategyRequestKey?: number;
  onNewStrategyRequestHandled?: StrategyFlowEditorProps["onNewStrategyRequestHandled"];
  onDeletedStrategyEventHandled?: StrategyFlowEditorProps["onDeletedStrategyEventHandled"];
  externalOpenRequest?: StrategyFlowEditorProps["externalOpenRequest"];
  strategyOpenRequest?: StrategyFlowEditorProps["strategyOpenRequest"];
  previewContext?: {
    market?: PreviewMarket;
    symbol?: string;
    venue?: string;
    usSession?: UsOrderWindow | undefined;
    startDate?: string;
    endDate?: string;
  };
  onActiveStrategyChange?: (ctx: ActiveStrategyContext) => void;
  extraToolbarActions?: React.ReactNode;
}

export function StrategyEditor({
  selectedStrategyId,
  selectionRequestKey,
  deletedStrategyEvent,
  newStrategyRequestKey,
  onNewStrategyRequestHandled,
  onDeletedStrategyEventHandled,
  externalOpenRequest,
  strategyOpenRequest,
  previewContext,
  onActiveStrategyChange,
  extraToolbarActions,
}: StrategyEditorProps = {}) {
  const defaultDates = useMemo(() => {
    const endDate = formatKstIsoDate(new Date());
    return { startDate: shiftMonthsYmd(endDate, -6), endDate };
  }, []);

  const previewContextRef = useRef(previewContext);
  previewContextRef.current = previewContext;

  const api = useMemo<StrategyEditorApiAdapter>(() => {
    const validator = createStrategyValidationSession();
    return {
      async listStrategies() {
        const res = await listStrategies();
        return res.data.map((item) => ({
          id: item.id,
          name: item.name,
          description: item.description,
          category: item.category,
        }));
      },
      async listTemplates() {
        const res = await listTemplates();
        const items = res.data ?? [];
        return items.map((tpl) => ({
          id: tpl.id,
          name: tpl.name,
          description: tpl.description,
          category: tpl.category,
          tags: tpl.tags,
        }));
      },
      async getStrategyYaml(id) {
        const res = await getStrategyYaml(id);
        return res.data;
      },
      async getTemplateYaml(id) {
        const res = await getTemplate(id);
        return {
          id: res.data.id,
          name: res.data.name,
          yaml: res.data.yaml,
        };
      },
      async saveStrategyYaml(id, yaml, expectedSha256) {
        try {
          const res = await saveStrategyYaml(id, yaml, expectedSha256 ?? null);
          return res.data;
        } catch (err) {
          rethrowWithFirstErrorDetail(err, "전략을 저장하지 못했습니다.");
        }
      },
      async deleteStrategyYaml(id, expectedSha256) {
        await deleteStrategyYaml(id, expectedSha256 ?? null);
      },
      async validateYaml(yaml, signal) {
        const ctx = previewContextRef.current;
        const market: "kr" | "us" = ctx?.market === "us" ? "us" : "kr";
        const venueRaw = ctx?.venue || (market === "us" ? "us" : "krx");
        const symbol = ctx?.symbol || (market === "us" ? "AAPL" : "005930");
        let effectiveTimeframe = "1d";
        try {
          const parsed = parseYamlToBuilderState(yaml);
          effectiveTimeframe = normalizeStrategyTimeframe(parsed.state.signalTimeframe);
        } catch {
          effectiveTimeframe = "1d";
        }
        const session = resolveBacktestSession(market, venueRaw, ctx?.usSession ?? "regular");
        const result = await validator.check(
          yaml,
          "execution",
          "rust",
          {
            market,
            interval: effectiveTimeframe,
            symbols: [symbol],
            venue: resolveBacktestVenue(market, venueRaw),
            ...(session ? { session } : {}),
            start_date: ctx?.startDate || defaultDates.startDate,
            end_date: ctx?.endDate || defaultDates.endDate,
          },
          signal,
        );
        if (!result) {
          return { valid: false, message: "검사 대기 중", errors: [], warnings: [] };
        }
        const docValid = Boolean(result.document?.valid);
        const execStatus = result.execution?.status;
        const execValid = execStatus === "supported";
        const valid = docValid && execValid;
        const errors: string[] = [];
        if (!docValid && result.document?.first_error) {
          errors.push(
            /[가-힣]/.test(result.document.first_error.message ?? "")
              ? result.document.first_error.message
              : strategyCheckErrorSummary(result.document.first_error, true),
          );
        }
        if (docValid && !execValid) {
          const execErr = result.execution?.first_error;
          if (execErr) {
            errors.push(
              /[가-힣]/.test(execErr.message ?? "")
                ? execErr.message
                : strategyCheckErrorSummary(execErr, false),
            );
          } else {
            errors.push(
              execStatus === "needs_context"
                ? "실행 가능 여부 확인에 종목·기간 정보가 필요합니다."
                : "현재 설정으로 실행 계획을 확인하지 못했습니다.",
            );
          }
        }
        if (!valid && errors.length === 0) {
          errors.push("전략 조건을 확인해 주세요.");
        }
        const warnings = (result.wts_compatibility?.warnings ?? []).map((issue) => wtsIssueText(issue));
        const blockers = (result.wts_compatibility?.blockers ?? []).map((issue) => wtsIssueText(issue));
        const firstMsg = valid ? "검증 통과" : errors[0] ?? "전략 조건을 확인해 주세요.";
        return {
          valid,
          message: firstMsg,
          errors,
          warnings: [...blockers, ...warnings],
        };
      },
      async listVersions(id) {
        return listStrategyVersions(id);
      },
      async getVersionYaml(id, versionId) {
        const detail = await getStrategyVersion(id, versionId);
        return detail.yaml;
      },
      async restoreVersion(id, versionId, expectedSha256) {
        try {
          return await restoreStrategyVersion(id, versionId, expectedSha256);
        } catch (err) {
          rethrowWithFirstErrorDetail(err, "버전 복원에 실패했습니다.");
        }
      },
    };
  }, [defaultDates.endDate, defaultDates.startDate]);

  return (
    <StrategyFlowEditor
      productMode="backtest"
      defaultShowLiveOptions={false}
      api={api}
      selectedStrategyId={selectedStrategyId}
      selectionRequestKey={selectionRequestKey}
      deletedStrategyEvent={deletedStrategyEvent}
      newStrategyRequestKey={newStrategyRequestKey}
      onNewStrategyRequestHandled={onNewStrategyRequestHandled}
      onDeletedStrategyEventHandled={onDeletedStrategyEventHandled}
      externalOpenRequest={externalOpenRequest}
      strategyOpenRequest={strategyOpenRequest}
      onActiveStrategyChange={onActiveStrategyChange}
      onStrategiesMutated={(event) => {
        if (event.kind === "deleted") {
          workbenchStore.clearSelectedStrategyIfMatches(event.id);
          if (typeof window !== "undefined") {
            const url = new URL(window.location.href);
            if (url.searchParams.get("id") === event.id) {
              url.searchParams.delete("id");
              const nextUrl = `${url.pathname}${url.search}${url.hash}`;
              window.history.replaceState(null, "", nextUrl);
            }
          }
        }
        workbenchStore.notifyStrategiesChanged();
      }}
      extraToolbarActions={extraToolbarActions}
      renderSignalPreview={({ yaml, canPreview, effectiveTimeframe }) => (
        <SignalPreviewPanel
          yaml={yaml}
          previewable={canPreview}
          autoRun={canPreview}
          showQuickPicks
          showPeriodPresets
          initial={{
            market: previewContext?.market ?? "kr",
            symbol: previewContext?.symbol || "005930",
            timeframe: effectiveTimeframe,
            startDate: previewContext?.startDate || defaultDates.startDate,
            endDate: previewContext?.endDate || defaultDates.endDate,
          }}
        />
      )}
    />
  );
}
