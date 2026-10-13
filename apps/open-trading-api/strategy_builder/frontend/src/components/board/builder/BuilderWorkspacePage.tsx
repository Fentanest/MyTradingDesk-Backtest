"use client";

/**
 * N13 builder 표면 계약: 저장 테마가 OS 테마보다 우선하며 hero와 YAML 미리보기
 * 배경은 shared surface 토큰만 쓴다. 고정 흰 gradient를 dark background-color로
 * 덮는 방식과 광역 class-substring 보정은 background-image가 남으므로 기각했다.
 */

import { useState, useCallback, useMemo, useEffect } from "react";
import {
  Upload,
  Copy,
  Sparkles,
  Save,
  BarChart3,
  ArrowRight,
  ArrowLeft,
  Loader2,
  Info,
  Check,
  AlertTriangle,
  ExternalLink,
} from "@/generated/frontend-shared/ui/icons";
import { BoardShell } from "@/components/board/BoardShell";
import { useDsTheme } from "@/components/board/use-ds-theme";
import { useToast } from "@/components/ui";
import { cn } from "@/lib/utils";
import { FileDropZone } from "@/components/file";
import {
  IndicatorSelector,
  ConditionBuilder,
  RiskManager,
  MetadataEditor,
  PreviewPanel,
  CustomStrategyList,
  EvaluationTriggerSelector,
} from "@/components/board/builder/editors";
import { useStrategyBuilder } from "@/hooks/useStrategyBuilder";
import { useLocalStrategies } from "@/hooks/useLocalStrategies";
import {
  getStrategyTemplate,
  listStrategyTemplates,
} from "@/lib/api";
import { parseYamlToBuilderState } from "@/lib/builder/yamlImporter";
import { graphTriggerDefinitions } from "@/lib/builder/runtimeSupport";
import type { BuilderState, StoredStrategy } from "@/types/builder";

type BuilderTab = "timing" | "indicators" | "entry" | "trading" | "exit" | "risk" | "metadata";

const STEPS: readonly { id: BuilderTab; label: string; shortLabel: string; stepNum: number }[] = [
  { id: "timing", label: "평가 시점", shortLabel: "시점", stepNum: 1 },
  { id: "indicators", label: "지표", shortLabel: "지표", stepNum: 2 },
  { id: "entry", label: "진입 조건", shortLabel: "진입", stepNum: 3 },
  { id: "trading", label: "트레이딩 스테이지", shortLabel: "트레이딩", stepNum: 4 },
  { id: "exit", label: "청산 조건", shortLabel: "청산", stepNum: 5 },
  { id: "risk", label: "리스크 관리", shortLabel: "리스크", stepNum: 6 },
  { id: "metadata", label: "전략 정보", shortLabel: "정보", stepNum: 7 },
] as const;

function firstStageTabForState(state: BuilderState): BuilderTab {
  if (state.entry.conditions.length > 0) return "entry";
  if ((state.trading?.conditions.length ?? 0) > 0) return "trading";
  if (state.exit.conditions.length > 0) return "exit";
  if (state.indicators.length > 0) return "indicators";
  return "metadata";
}

interface BackendPresetStrategy {
  id: string;
  name: string;
  description: string;
  category: string;
  tags: string[];
  state: BuilderState;
}

type WorkspaceStrategySource = "preset" | "local" | "imported" | "scratch";

interface ActiveWorkspaceStrategy {
  id: string | null;
  source: WorkspaceStrategySource;
  readonly: boolean;
}

export function BuilderWorkspacePage() {
  const [theme, toggleTheme] = useDsTheme();
  const [builderTab, setBuilderTab] = useState<BuilderTab>("indicators");
  const [showImport, setShowImport] = useState(false);
  const [showPreview, setShowPreview] = useState(false);
  const [activeWorkspace, setActiveWorkspace] = useState<ActiveWorkspaceStrategy>({
    id: null,
    source: "scratch",
    readonly: false,
  });
  const [presetStrategies, setPresetStrategies] = useState<BackendPresetStrategy[]>([]);
  const [isLoadingStrategies, setIsLoadingStrategies] = useState(true);

  const toast = useToast();
  const localStrategies = useLocalStrategies();
  const notifyLegacyRisk = useCallback(
    (message: string, warning: boolean) => (warning ? toast.warning : toast.info)(message),
    [toast.info, toast.warning],
  );
  const builder = useStrategyBuilder(undefined, notifyLegacyRisk);

  const activateWorkspace = useCallback(
    (source: WorkspaceStrategySource, id: string | null, readonly = false) => {
      setActiveWorkspace({ source, id, readonly });
    },
    [],
  );

  useEffect(() => {
    async function loadStrategies() {
      try {
        const response = await listStrategyTemplates();
        const templates = response.templates || response.data || [];
        const loaded = await Promise.allSettled(
          templates.map(async (template) => {
            const detail = await getStrategyTemplate(template.id);
            const parsed = parseYamlToBuilderState(detail.data.yaml);
            return {
              id: template.id,
              name: template.name,
              description: template.description,
              category: template.category,
              tags: template.tags || [],
              state: parsed.state,
            } satisfies BackendPresetStrategy;
          }),
        );
        setPresetStrategies(
          loaded.flatMap((item) =>
            item.status === "fulfilled" ? [item.value] : [],
          ),
        );
      } catch {
        // 기본 전략 로딩 실패는 편집 화면 자체를 막지 않습니다.
      } finally {
        setIsLoadingStrategies(false);
      }
    }
    loadStrategies();
  }, []);

  const handleImport = useCallback((_: File, content: string) => {
    try {
      const { state: newState, warnings } = parseYamlToBuilderState(content);
      builder.loadState(newState);
      setShowImport(false);
      setBuilderTab(firstStageTabForState(newState));
      activateWorkspace("imported", null, false);
      toast.success("전략을 불러왔습니다.");
      warnings.forEach((msg) => toast.warning(msg));
    } catch (error) {
      toast.error(
        `YAML 파싱 실패: ${error instanceof Error ? error.message : "알 수 없는 오류"}`,
      );
    }
  }, [activateWorkspace, builder, toast]);

  const handleSelectCustomStrategy = useCallback(
    (strategy: StoredStrategy) => {
      builder.loadState(strategy.state);
      setBuilderTab(firstStageTabForState(strategy.state));
      activateWorkspace("local", strategy.id, false);
    },
    [activateWorkspace, builder],
  );

  const handleSelectPreset = useCallback(
    (preset: BackendPresetStrategy) => {
      builder.loadState(preset.state);
      setBuilderTab(firstStageTabForState(preset.state));
      activateWorkspace("preset", preset.id, true);
    },
    [activateWorkspace, builder],
  );

  const handleDuplicatePreset = useCallback(
    async (preset: BackendPresetStrategy) => {
      const duplicatedState: BuilderState = {
        ...preset.state,
        metadata: {
          ...preset.state.metadata,
          id: "",
          name: `${preset.name} (복제본)`,
        },
      };
      const saved = await localStrategies.save(duplicatedState);
      builder.loadState(saved.state);
      setBuilderTab(firstStageTabForState(saved.state));
      activateWorkspace("local", saved.id, false);
      toast.success(`"${preset.name}" 기본 전략을 복제했습니다.`);
    },
    [activateWorkspace, builder, localStrategies, toast],
  );

  const handleSaveCustomStrategy = useCallback(() => {
    if (!builder.isValid) {
      toast.error(builder.validationErrors.join("\n"));
      return;
    }
    localStrategies
      .save(builder.state, activeWorkspace.source === "local" ? activeWorkspace.id || undefined : undefined)
      .then((saved) => {
        builder.loadState(saved.state);
        activateWorkspace("local", saved.id, false);
        toast.success(`"${builder.state.metadata.name}" 전략이 저장되었습니다.`);
      })
      .catch((err) => {
        console.error("전략 저장 실패:", err);
        toast.error("전략 저장 중 오류가 발생했습니다.");
      });
  }, [activateWorkspace, activeWorkspace.id, activeWorkspace.source, builder, localStrategies, toast]);

  const handleCreateNew = useCallback(() => {
    builder.reset();
    setBuilderTab("indicators");
    activateWorkspace("scratch", null, false);
  }, [activateWorkspace, builder]);

  const handleExportYaml = useCallback(() => {
    // 저장과 같은 위험 관리 검사: 1.2 이전 빌더 상태의 삭제 규칙·잘못된 값은 내보내지 않는다.
    if (builder.riskErrors.length > 0) return toast.error(builder.riskErrors.join("\n"));
    const content = builder.toYamlString;
    if (!content) return;
    const filename = builder.state.metadata.name
      ? `${builder.state.metadata.name.toLowerCase().replace(/\s+/g, "_")}.kis.yaml`
      : "strategy.kis.yaml";
    const blob = new Blob([content], { type: "application/x-yaml" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
  }, [builder.toYamlString, builder.state.metadata.name, builder.riskErrors, toast]);

  const builderYamlContent = useMemo(() => builder.toYamlString, [builder.toYamlString]);
  const tradingGroup = builder.state.trading ?? { logic: "AND" as const, conditions: [] };

  const handleApplyYaml = useCallback(
    (nextYaml: string): string | null => {
      try {
        const { state: nextState, warnings } = parseYamlToBuilderState(nextYaml);
        builder.loadState(nextState);
        setBuilderTab(firstStageTabForState(nextState));
        warnings.forEach((warning) => toast.warning(warning));
        toast.success("YAML을 전략 빌더 상태에 반영했습니다.");
        return null;
      } catch (error) {
        return error instanceof Error ? error.message : "YAML 적용 중 알 수 없는 오류가 발생했습니다.";
      }
    },
    [builder, toast],
  );

  const handleDuplicateCustomStrategy = useCallback(async (id: string) => {
    const duplicated = await localStrategies.duplicate(id);
    if (!duplicated) {
      toast.error("전략 복제에 실패했습니다.");
      return;
    }
    builder.loadState(duplicated.state);
    setBuilderTab(firstStageTabForState(duplicated.state));
    activateWorkspace("local", duplicated.id, false);
    toast.success(`"${duplicated.name}" 복제본을 불러왔습니다.`);
  }, [activateWorkspace, builder, localStrategies, toast]);

  const handleDeleteCustomStrategy = useCallback(async (id: string) => {
    const deleted = await localStrategies.remove(id);
    if (!deleted) {
      toast.error("전략 삭제에 실패했습니다.");
      return false;
    }
    if (activeWorkspace.source === "local" && activeWorkspace.id === id) {
      builder.reset();
      setBuilderTab("indicators");
      activateWorkspace("scratch", null, false);
    }
    toast.success("전략을 삭제했습니다.");
    return true;
  }, [activateWorkspace, activeWorkspace.id, activeWorkspace.source, builder, localStrategies, toast]);

  const getStepStatus = useCallback((tabId: BuilderTab): "complete" | "warning" | "empty" => {
    switch (tabId) {
      case "timing":
        return builder.state.algorithm.graph.entrypoints.length > 0 ? "complete" : "warning";
      case "metadata":
        return builder.state.metadata.name.trim() ? "complete" : "empty";
      case "indicators":
        return builder.state.indicators.length > 0 ? "complete" : "empty";
      case "entry":
        return builder.state.entry.conditions.length > 0 ? "complete" : "warning";
      case "trading":
        return tradingGroup.conditions.length > 0 ? "complete" : "empty";
      case "exit":
        return builder.state.exit.conditions.length > 0 ? "complete" : "warning";
      case "risk":
        // 본전이동·진입 크기도 이 탭의 설정이다 — 빼면 그것만 켠 전략이
        // "비어 있음"으로 표시된다.
        return builder.state.risk.stopLoss.enabled ||
               builder.state.risk.takeProfit.enabled ||
               builder.state.risk.trailingStop.enabled ||
               builder.state.risk.breakEven.enabled ||
               builder.state.positionSizing?.enabled
          ? "complete" : "empty";
      default:
        return "empty";
    }
  }, [builder.state, tradingGroup.conditions.length]);

  const currentStepIndex = STEPS.findIndex((step) => step.id === builderTab);
  const activeWorkspaceLabel = useMemo(() => {
    switch (activeWorkspace.source) {
      case "preset":
        return "기본 전략";
      case "local":
        return "내 전략";
      case "imported":
        return "가져온 YAML";
      default:
        return "새 전략";
    }
  }, [activeWorkspace.source]);
  const selectedTriggerDefinitions = useMemo(
    () => graphTriggerDefinitions(builder.state.algorithm.graph.entrypoints),
    [builder.state.algorithm.graph.entrypoints],
  );
  const eventFieldsEnabled = selectedTriggerDefinitions.some(
    (definition) =>
      definition.value === "order_fill" || definition.value === "position_closed",
  );

  const goToNextStep = useCallback(() => {
    const nextIndex = currentStepIndex + 1;
    if (nextIndex < STEPS.length) {
      setBuilderTab(STEPS[nextIndex].id);
    }
  }, [currentStepIndex]);

  const goToPrevStep = useCallback(() => {
    const prevIndex = currentStepIndex - 1;
    if (prevIndex >= 0) {
      setBuilderTab(STEPS[prevIndex].id);
    }
  }, [currentStepIndex]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (
        event.target instanceof HTMLInputElement ||
        event.target instanceof HTMLTextAreaElement ||
        event.target instanceof HTMLSelectElement
      ) {
        return;
      }
      if (event.key === "ArrowRight" && event.altKey) {
        event.preventDefault();
        goToNextStep();
      } else if (event.key === "ArrowLeft" && event.altKey) {
        event.preventDefault();
        goToPrevStep();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [goToNextStep, goToPrevStep]);

  return (
    <BoardShell
      title="전략 빌더"
      subtitle="BuilderState · YAML v2 · 6단 스테이지"
      active="/builder"
      theme={theme}
      onToggleTheme={toggleTheme}
      status={
        <span className="ds-badge">
          <span className={`ds-dot ${isLoadingStrategies ? "ds-dot--idle" : "ds-dot--live"}`} />
          {isLoadingStrategies ? "전략 동기화 중" : `실데이터 · 기본 전략 ${presetStrategies.length}개`}
        </span>
      }
    >
      <div className="ds-builder-workspace">
      <div className="ds-builder-toolbar">
        <div className="ds-row" style={{ gap: 8, flexWrap: "wrap" }}>
          <span className="ds-badge">{activeWorkspaceLabel}</span>
          <span className="ds-caption">
            실제 저장소와 YAML을 사용하는 정식 작업공간
          </span>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <a
            href="/backtest"
            target="_blank"
            rel="noopener noreferrer"
            className="ds-btn ds-btn--secondary"
            aria-label="LEAN 백테스터 열기 (새 탭)"
          >
            <ExternalLink className="ds-icon ds-icon--sm" aria-hidden="true" />
            LEAN 백테스터
          </a>
          <button
            onClick={() => setShowPreview((prev) => !prev)}
            className={cn(
              "flex items-center gap-1.5 rounded-lg px-3 py-2 text-sm font-medium transition-colors focus-ring",
              showPreview
                ? "bg-primary text-white"
                : "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300",
            )}
            aria-label="YAML 미리보기 토글"
          >
            <Info className="h-4 w-4" aria-hidden="true" />
            YAML
          </button>
          <button
            onClick={handleCreateNew}
            className="flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm font-medium text-slate-700 transition-colors hover:bg-slate-50 focus-ring dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200 dark:hover:bg-slate-800"
          >
            <Sparkles className="h-4 w-4" aria-hidden="true" />
            새 전략
          </button>
          <button
            onClick={handleSaveCustomStrategy}
            disabled={!builder.isValid}
            className="flex items-center gap-1.5 rounded-lg bg-primary px-4 py-2 text-sm font-semibold text-white transition-colors hover:bg-primary-dark disabled:cursor-not-allowed disabled:opacity-50 focus-ring"
          >
            <Save className="h-4 w-4" aria-hidden="true" />
            저장
          </button>
        </div>
      </div>

      <div className="grid min-w-0 gap-6 2xl:grid-cols-[360px_minmax(0,1fr)]">
        <aside className="min-w-0 space-y-4 2xl:sticky 2xl:top-6 2xl:self-start">
          <div className="rounded-[28px] border border-slate-200 bg-white p-5 shadow-sm dark:border-slate-700 dark:bg-slate-900">
            <div className="flex items-center gap-2">
              <span className="inline-flex items-center rounded-full bg-primary/10 px-2.5 py-1 text-[11px] font-semibold text-primary">
                {activeWorkspaceLabel}
              </span>
              {activeWorkspace.readonly ? (
                <span className="inline-flex items-center rounded-full bg-slate-100 px-2.5 py-1 text-[11px] font-semibold text-slate-500 dark:bg-slate-800 dark:text-slate-300">
                  읽기 전용 원본
                </span>
              ) : null}
            </div>
            <div className="mt-3 text-xl font-semibold text-slate-900 dark:text-white">{builder.state.metadata.name}</div>
            <div className="mt-2 text-sm leading-6 text-slate-500 dark:text-slate-400">
              {builder.state.metadata.description || "스테이지 방식으로 조건과 리스크를 명료하게 조합하는 전략 작업공간입니다."}
            </div>
            <div className="mt-4 grid grid-cols-2 gap-2 text-center sm:grid-cols-4">
              <div className="rounded-2xl border border-slate-200 bg-slate-50 px-3 py-3 dark:border-slate-700 dark:bg-slate-950">
                <div className="text-[11px] text-slate-500 dark:text-slate-400">지표</div>
                <div className="mt-1 text-lg font-semibold text-slate-900 dark:text-white">{builder.state.indicators.length}</div>
              </div>
              <div className="rounded-2xl border border-slate-200 bg-slate-50 px-3 py-3 dark:border-slate-700 dark:bg-slate-950">
                <div className="text-[11px] text-slate-500 dark:text-slate-400">진입</div>
                <div className="mt-1 text-lg font-semibold text-slate-900 dark:text-white">{builder.state.entry.conditions.length}</div>
              </div>
              <div className="rounded-2xl border border-slate-200 bg-slate-50 px-3 py-3 dark:border-slate-700 dark:bg-slate-950">
                <div className="text-[11px] text-slate-500 dark:text-slate-400">트레이딩</div>
                <div className="mt-1 text-lg font-semibold text-slate-900 dark:text-white">{tradingGroup.conditions.length}</div>
              </div>
              <div className="rounded-2xl border border-slate-200 bg-slate-50 px-3 py-3 dark:border-slate-700 dark:bg-slate-950">
                <div className="text-[11px] text-slate-500 dark:text-slate-400">청산</div>
                <div className="mt-1 text-lg font-semibold text-slate-900 dark:text-white">{builder.state.exit.conditions.length}</div>
              </div>
            </div>
          </div>

          <div className="rounded-[28px] border border-slate-200 bg-white p-5 shadow-sm dark:border-slate-700 dark:bg-slate-900">
            <h2 className="mb-4 flex items-center gap-2 text-subheading text-slate-900 dark:text-white">
              <Sparkles className="h-4 w-4 text-primary" aria-hidden="true" />
              기본 전략
              <span className="text-caption font-normal text-slate-400">({presetStrategies.length})</span>
            </h2>
            <div className="space-y-2 max-h-[420px] overflow-y-auto pr-1 scrollbar-thin">
              {isLoadingStrategies ? (
                <div className="flex items-center justify-center py-8 text-slate-400">
                  <Loader2 className="mr-2 h-5 w-5 animate-spin" aria-hidden="true" />
                  <span className="text-sm">전략 로딩 중...</span>
                </div>
              ) : presetStrategies.length === 0 ? (
                <div className="py-8 text-center text-sm text-slate-400">전략이 없습니다</div>
              ) : (
                presetStrategies.map((preset) => {
                  const isSelected = activeWorkspace.source === "preset" && activeWorkspace.id === preset.id;
                  return (
                    <div
                      key={preset.id}
                      className={cn(
                        "flex items-start gap-3 rounded-2xl border px-3 py-3 transition-all",
                        isSelected
                          ? "border-primary bg-primary/5 shadow-sm"
                          : "border-slate-200 hover:border-primary hover:bg-primary/5 dark:border-slate-700",
                      )}
                    >
                      <button
                        onClick={() => handleSelectPreset(preset)}
                        className="flex min-w-0 flex-1 items-start gap-3 rounded-xl text-left focus-ring"
                        aria-label={`${preset.name} 전략 불러오기`}
                      >
                        <div className="flex h-9 w-9 flex-shrink-0 items-center justify-center rounded-xl bg-primary/10">
                          <BarChart3 className="h-4 w-4 text-primary" aria-hidden="true" />
                        </div>
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <div className="truncate text-sm font-semibold text-slate-900 dark:text-white">{preset.name}</div>
                            <span className="inline-flex items-center rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-semibold text-slate-500 dark:bg-slate-800 dark:text-slate-300">
                              읽기 전용
                            </span>
                          </div>
                          <div className="mt-1 text-xs text-slate-500">{preset.category}</div>
                          {preset.description ? (
                            <div className="mt-1 line-clamp-2 text-[11px] text-slate-400">{preset.description}</div>
                          ) : null}
                          <div className="mt-2 flex flex-wrap gap-1">
                            <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-500 dark:bg-slate-800 dark:text-slate-300">
                              지표 {preset.state.indicators.length}
                            </span>
                            <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-500 dark:bg-slate-800 dark:text-slate-300">
                              진입 {preset.state.entry.conditions.length}
                            </span>
                            <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-500 dark:bg-slate-800 dark:text-slate-300">
                              트레이딩 {preset.state.trading?.conditions.length || 0}
                            </span>
                            <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-500 dark:bg-slate-800 dark:text-slate-300">
                              청산 {preset.state.exit.conditions.length}
                            </span>
                          </div>
                        </div>
                      </button>
                      <button
                        onClick={() => handleDuplicatePreset(preset)}
                        className="inline-flex flex-shrink-0 items-center gap-1.5 rounded-lg border border-primary/20 bg-primary/10 px-3 py-2 text-xs font-semibold text-primary transition-colors hover:bg-primary/15 focus-ring"
                        aria-label={`${preset.name} 전략 복제`}
                      >
                        <Copy className="h-3.5 w-3.5" aria-hidden="true" />
                        복제
                      </button>
                    </div>
                  );
                })
              )}
            </div>
          </div>

          <div className="rounded-[28px] border border-slate-200 bg-white p-5 shadow-sm dark:border-slate-700 dark:bg-slate-900">
            <div className="mb-4 flex items-center justify-between">
              <h2 className="flex items-center gap-2 text-subheading text-slate-900 dark:text-white">
                <Save className="h-4 w-4 text-primary" aria-hidden="true" />
                내 전략
              </h2>
              <button
                onClick={() => setShowImport((prev) => !prev)}
                className={cn(
                  "flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium transition-colors focus-ring",
                  showImport
                    ? "bg-primary text-white"
                    : "text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800",
                )}
                aria-label="YAML 파일 가져오기"
              >
                <Upload className="h-3.5 w-3.5" aria-hidden="true" />
                Import
              </button>
            </div>
            {showImport ? (
              <div className="mb-4">
                <FileDropZone onFileSelect={handleImport} />
              </div>
            ) : null}
            <CustomStrategyList
              strategies={localStrategies.strategies}
              selectedId={activeWorkspace.source === "local" ? activeWorkspace.id : null}
              onSelect={handleSelectCustomStrategy}
              onDelete={handleDeleteCustomStrategy}
              onDuplicate={handleDuplicateCustomStrategy}
              onCreateNew={handleCreateNew}
            />
          </div>
        </aside>

        <section className="min-w-0 space-y-4">
          <div
            className="rounded-[32px] border border-[var(--ds-hairline)] bg-[var(--ds-surface)] p-5 shadow-sm"
            data-testid="builder-theme-hero"
            style={{
              backgroundImage: "linear-gradient(135deg, color-mix(in srgb, var(--ds-primary) 8%, transparent), transparent 35%)",
            }}
          >
            <div className="flex flex-col gap-4 xl:flex-row xl:items-start xl:justify-between">
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="inline-flex items-center rounded-full bg-primary/10 px-2.5 py-1 text-[11px] font-semibold text-primary">
                    {activeWorkspaceLabel}
                  </span>
                  <span className="inline-flex items-center rounded-full bg-slate-100 px-2.5 py-1 text-[11px] font-semibold text-slate-500 dark:bg-slate-800 dark:text-slate-300">
                    category {builder.state.metadata.category || "custom"}
                  </span>
                  {builder.state.metadata.tags.slice(0, 3).map((tag) => (
                    <span
                      key={tag}
                      className="inline-flex items-center rounded-full bg-slate-100 px-2.5 py-1 text-[11px] font-medium text-slate-500 dark:bg-slate-800 dark:text-slate-300"
                    >
                      #{tag}
                    </span>
                  ))}
                  {selectedTriggerDefinitions.map((definition) => (
                    <span
                      key={definition.value}
                      className="inline-flex items-center rounded-full bg-sky-50 px-2.5 py-1 text-[11px] font-semibold text-sky-700 dark:bg-sky-950/40 dark:text-sky-300"
                    >
                      {definition.label}
                    </span>
                  ))}
                </div>
                <div className="mt-3 text-2xl font-semibold text-slate-900 dark:text-white">{builder.state.metadata.name}</div>
                <div className="mt-2 max-w-4xl text-sm leading-6 text-slate-500 dark:text-slate-400">
                  {builder.state.metadata.description || "조건마다 대상 시장, 봉 종류, 현재봉/완성봉 기준을 명시해 실행 의미를 분명하게 유지합니다."}
                </div>
              </div>

              <div className="grid grid-cols-3 gap-2 xl:min-w-[300px]">
                <div className="rounded-2xl border border-slate-200 bg-white px-3 py-3 text-center dark:border-slate-700 dark:bg-slate-900">
                  <div className="text-[11px] text-slate-500 dark:text-slate-400">스테이지</div>
                  <div className="mt-1 text-lg font-semibold text-slate-900 dark:text-white">{STEPS.length}</div>
                </div>
                <div className="rounded-2xl border border-slate-200 bg-white px-3 py-3 text-center dark:border-slate-700 dark:bg-slate-900">
                  <div className="text-[11px] text-slate-500 dark:text-slate-400">검증 경고</div>
                  <div className="mt-1 text-lg font-semibold text-slate-900 dark:text-white">{builder.validationErrors.length}</div>
                </div>
                <div className="rounded-2xl border border-slate-200 bg-white px-3 py-3 text-center dark:border-slate-700 dark:bg-slate-900">
                  <div className="text-[11px] text-slate-500 dark:text-slate-400">YAML</div>
                  <div className="mt-1 text-lg font-semibold text-slate-900 dark:text-white">stage</div>
                </div>
              </div>
            </div>
          </div>

          <div className="rounded-[32px] border border-slate-200 bg-white p-5 shadow-sm dark:border-slate-700 dark:bg-slate-900">
            <nav className="mb-5 flex items-center overflow-x-auto pb-1 scrollbar-thin" role="tablist" aria-label="전략 빌더 단계">
              {STEPS.map((step, index) => {
                const status = getStepStatus(step.id);
                const isActive = builderTab === step.id;
                const isPast = index < currentStepIndex;

                return (
                  <div key={step.id} className="flex flex-shrink-0 items-center">
                    <button
                      onClick={() => setBuilderTab(step.id)}
                      role="tab"
                      aria-selected={isActive}
                      aria-controls={`panel-${step.id}`}
                      id={`tab-${step.id}`}
                      className={cn(
                        "flex items-center gap-2 rounded-full px-3 py-2 text-sm font-medium transition-all whitespace-nowrap focus-ring",
                        isActive && "bg-primary text-white shadow-sm",
                        !isActive && status === "complete" && "text-emerald-600 hover:bg-emerald-50 dark:text-emerald-400 dark:hover:bg-emerald-900/20",
                        !isActive && status === "warning" && "text-amber-600 hover:bg-amber-50 dark:text-amber-400 dark:hover:bg-amber-900/20",
                        !isActive && status === "empty" && "text-slate-400 hover:bg-slate-50 dark:text-slate-500 dark:hover:bg-slate-800",
                      )}
                    >
                      {!isActive && status === "complete" ? (
                        <Check className="h-3.5 w-3.5 flex-shrink-0" />
                      ) : !isActive && status === "warning" ? (
                        <AlertTriangle className="h-3.5 w-3.5 flex-shrink-0" />
                      ) : (
                        <span className="inline-flex h-5 w-5 flex-shrink-0 items-center justify-center rounded-full bg-black/5 text-[11px] dark:bg-white/10">
                          {step.stepNum}
                        </span>
                      )}
                      <span>{step.label}</span>
                    </button>
                    {index < STEPS.length - 1 ? (
                      <div
                        className={cn(
                          "mx-1 h-px w-6 flex-shrink-0",
                          isPast ? "bg-emerald-300 dark:bg-emerald-700" : "bg-slate-200 dark:bg-slate-700",
                        )}
                        aria-hidden="true"
                      />
                    ) : null}
                  </div>
                );
              })}
            </nav>

            <div className="grid gap-4 xl:grid-cols-[minmax(0,1.12fr)_380px]">
              <div className="min-w-0" role="tabpanel" id={`panel-${builderTab}`} aria-labelledby={`tab-${builderTab}`}>
                {builderTab === "timing" ? (
                  <EvaluationTriggerSelector
                    entrypoints={builder.state.algorithm.graph.entrypoints}
                    onChange={builder.setGraphTriggers}
                    readonly={activeWorkspace.readonly}
                  />
                ) : null}

                {builderTab === "indicators" ? (
                  <IndicatorSelector
                    selectedIndicators={builder.state.indicators}
                    onAddIndicator={builder.addIndicatorWithAutoConditions}
                    onUpdateIndicator={builder.updateIndicator}
                    onRemoveIndicator={builder.removeIndicator}
                    createIndicator={builder.createIndicator}
                    strategyGoal={[builder.state.metadata.name, builder.state.metadata.description, ...builder.state.metadata.tags].filter(Boolean).join(" · ")}
                    entry={builder.state.entry}
                    trading={builder.state.trading}
                    exit={builder.state.exit}
                    graph={builder.state.algorithm.graph}
                    onOpenStage={(stage) => setBuilderTab(stage)}
                  />
                ) : null}

                {builderTab === "entry" ? (
                  <ConditionBuilder
                    title="진입 조건"
                    stage="entry"
                    conditionGroup={builder.state.entry}
                    indicators={builder.state.indicators}
                    onAddCondition={builder.addEntryCondition}
                    onAddIndicator={builder.addIndicator}
                    createIndicator={builder.createIndicator}
                    onUpdateCondition={builder.updateEntryCondition}
                    onRemoveCondition={builder.removeEntryCondition}
                    onReorderConditions={builder.reorderEntryConditions}
                    onSetLogic={builder.setEntryLogic}
                    eventFieldsEnabled={eventFieldsEnabled}
                  />
                ) : null}

                {builderTab === "trading" ? (
                  <ConditionBuilder
                    title="트레이딩 스테이지"
                    stage="trading"
                    conditionGroup={tradingGroup}
                    indicators={builder.state.indicators}
                    onAddCondition={builder.addTradingCondition}
                    onAddIndicator={builder.addIndicator}
                    createIndicator={builder.createIndicator}
                    onUpdateCondition={builder.updateTradingCondition}
                    onRemoveCondition={builder.removeTradingCondition}
                    onReorderConditions={builder.reorderTradingConditions}
                    onSetLogic={builder.setTradingLogic}
                    eventFieldsEnabled={eventFieldsEnabled}
                  />
                ) : null}

                {builderTab === "exit" ? (
                  <ConditionBuilder
                    title="청산 조건"
                    stage="exit"
                    conditionGroup={builder.state.exit}
                    indicators={builder.state.indicators}
                    onAddCondition={builder.addExitCondition}
                    onAddIndicator={builder.addIndicator}
                    createIndicator={builder.createIndicator}
                    onUpdateCondition={builder.updateExitCondition}
                    onRemoveCondition={builder.removeExitCondition}
                    onReorderConditions={builder.reorderExitConditions}
                    onSetLogic={builder.setExitLogic}
                    eventFieldsEnabled={eventFieldsEnabled}
                  />
                ) : null}

                {builderTab === "risk" ? (
                  <RiskManager
              risk={builder.state.risk}
              riskErrors={builder.riskErrors}
              onChange={builder.setRisk}
              positionSizing={builder.state.positionSizing}
              onPositionSizingChange={builder.setPositionSizing}
            />
                ) : null}

                {builderTab === "metadata" ? (
                  <MetadataEditor metadata={builder.state.metadata} onChange={builder.setMetadata} />
                ) : null}
              </div>

              <div className={cn("min-w-0", !showPreview && "hidden xl:block")}>
                <div
                  className="rounded-[28px] border border-[var(--ds-hairline)] bg-[var(--ds-surface-sunken)] p-4"
                  data-testid="builder-yaml-surface"
                >
                  <PreviewPanel
                    yamlContent={builderYamlContent}
                    onExport={handleExportYaml}
                    editable
                    onYamlApply={handleApplyYaml}
                    collapsible
                  />
                </div>
              </div>
            </div>

            <div className="mt-5 flex items-center justify-between border-t border-slate-100 pt-4 dark:border-slate-700">
              <button
                onClick={goToPrevStep}
                disabled={currentStepIndex === 0}
                className="flex items-center gap-1.5 rounded-lg px-3 py-2 text-sm font-medium text-slate-600 transition-colors hover:bg-slate-100 focus-ring disabled:cursor-not-allowed disabled:opacity-30 dark:text-slate-400 dark:hover:bg-slate-800"
                aria-label="이전 단계"
              >
                <ArrowLeft className="h-4 w-4" aria-hidden="true" />
                이전
              </button>

              {currentStepIndex < STEPS.length - 1 ? (
                <button
                  onClick={goToNextStep}
                  className="flex items-center gap-1.5 rounded-lg bg-primary px-4 py-2 text-sm font-medium text-white transition-colors hover:bg-primary-dark focus-ring"
                  aria-label="다음 단계"
                >
                  다음
                  <ArrowRight className="h-4 w-4" aria-hidden="true" />
                </button>
              ) : (
                <button
                  onClick={handleSaveCustomStrategy}
                  disabled={!builder.isValid}
                  className="flex items-center gap-1.5 rounded-lg bg-primary px-4 py-2 text-sm font-semibold text-white transition-colors hover:bg-primary-dark disabled:cursor-not-allowed disabled:opacity-50 focus-ring"
                  aria-label="전략 저장하기"
                >
                  <Save className="h-4 w-4" aria-hidden="true" />
                  저장하기
                </button>
              )}
            </div>
          </div>
        </section>
      </div>
      </div>
    </BoardShell>
  );
}
