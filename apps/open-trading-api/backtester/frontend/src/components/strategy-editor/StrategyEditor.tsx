"use client";

import { useMemo } from "react";
import { StrategyFlowEditor } from "@/generated/frontend-shared/strategy-editor/StrategyFlowEditor";
import type {
  ActiveStrategyContext,
  StrategyEditorApiAdapter,
} from "@/generated/frontend-shared/strategy-editor/types";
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

interface StrategyEditorProps {
  selectedStrategyId?: string | null;
  newStrategyRequestKey?: number;
  previewContext?: {
    market?: PreviewMarket;
    symbol?: string;
    startDate?: string;
    endDate?: string;
  };
  onActiveStrategyChange?: (ctx: ActiveStrategyContext) => void;
  extraToolbarActions?: React.ReactNode;
}

export function StrategyEditor({
  selectedStrategyId,
  newStrategyRequestKey,
  previewContext,
  onActiveStrategyChange,
  extraToolbarActions,
}: StrategyEditorProps = {}) {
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
        const res = await saveStrategyYaml(id, yaml, expectedSha256 ?? null);
        return res.data;
      },
      async deleteStrategyYaml(id, expectedSha256) {
        await deleteStrategyYaml(id, expectedSha256 ?? null);
      },
      async validateYaml(yaml, signal) {
        const result = await validator.check(yaml, "document", "rust", {}, signal);
        if (!result) {
          return { valid: false, message: "검사 대기 중", errors: [], warnings: [] };
        }
        const docValid = Boolean(result.document?.valid);
        const firstMsg =
          result.document?.first_error?.message ??
          result.execution?.first_error?.message ??
          (docValid ? "검증 통과" : "전략 조건을 확인해 주세요.");
        return {
          valid: docValid,
          message: firstMsg,
          errors: docValid ? [] : [firstMsg],
          warnings: [],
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
        return restoreStrategyVersion(id, versionId, expectedSha256);
      },
    };
  }, []);

  const defaultDates = useMemo(() => {
    const endDate = formatKstIsoDate(new Date());
    return { startDate: shiftMonthsYmd(endDate, -6), endDate };
  }, []);

  return (
    <StrategyFlowEditor
      productMode="backtest"
      defaultShowLiveOptions={false}
      api={api}
      selectedStrategyId={selectedStrategyId}
      newStrategyRequestKey={newStrategyRequestKey}
      onActiveStrategyChange={onActiveStrategyChange}
      onStrategiesMutated={() => workbenchStore.notifyStrategiesChanged()}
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
