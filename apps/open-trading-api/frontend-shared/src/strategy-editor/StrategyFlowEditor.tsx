"use client";

import { useCallback, useEffect, useMemo, useRef, useState, type ChangeEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  Download,
  FileCode,
  Plus,
  Save,
  Sparkles,
  Trash2,
  Upload,
} from "../ui/icons";
import type { ParamValue } from "../strategy/file-types";
import type {
  BuilderConditionGroup,
  BuilderIndicator,
  BuilderRuntimeParam,
  BuilderState,
  BuilderStateVariable,
  PositionSizingBasis,
} from "../strategy/builder-types";
import { buildYamlStrategy, serializeYamlStrategy } from "../strategy/yamlSerializer";
import { humanizeYamlBuildError, isValidOrEmptyHhmm } from "../strategy/yamlNormalization";
import { PARAM_REF, getIndicatorById } from "../strategy/constants";
import {
  riskManagementErrors,
  strategyOrderBacktestOnlyNotice,
  strategyOrderErrors,
} from "../strategy/riskValidation";
import {
  normalizeStrategyTimeframe,
  type CanonicalStrategyTimeframe,
} from "../strategy/strategy-timeframes";
import { hasAnyCondition } from "../strategy/condition-group";
import {
  POSITION_EXPRESSION_TOKENS,
  TRIGGER_OPTIONS,
  detectLiveOnlyFeatures,
  formatConditionSummary,
  validateExpressionSyntax,
} from "./token-composer";
import { formatBooleanFormulaTokens } from "./boolean-brackets";
import {
  STARTER_CARDS,
  addExpressionConditionNode,
  addStateVariable,
  buildYamlString,
  cloneStrategyWithNewId,
  createStarterState,
  detectFlowFeatures,
  editFlowDocument,
  findIngredientUsages,
  generateStrategySlug,
  hasUnmergeableForeignGraph,
  isIntegerIndicatorParam,
  parseYamlToBuilderState,
  removeElseIfBranch,
  removeGraphNode,
  removeIngredientWithUsages,
  removeStateVariableWrite,
  sanitizeStateVariableName,
  setTriggerSelection,
  summarizeFlowIntent,
  syncBuilderModeAndGraph,
  upsertElseIfBranch,
  upsertStateVariableWrite,
  type StarterKind,
} from "./flow-model";
import {
  POSITION_SIZING_BASIS_OPTIONS,
  TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE,
  atrRiskSizingErrors,
  formatPositionSizingSummary,
  setStrategyOrderOffset,
  setStrategyOrderTimeInForce,
  setStrategyOrderType,
  sizingBasisChange,
  strategyOrderOffsetModeOf,
  strategyOrderTypeOf,
  takeProfitNeedsStopLoss,
  type StrategyOrderOffsetMode,
  type StrategyOrderTypeChoice,
} from "./risk-sizing-helpers";
import { IngredientsTray } from "./IngredientsTray";
import { BooleanBracketGroup } from "./BooleanBracketGroup";
import { NumericDraftInput, StandingProtectionBar } from "./StandingProtectionBar";
import type {
  SignalPreviewDockLayout,
  StrategyFlowEditorProps,
  StrategyListItem,
  StrategyTemplateItem,
  StrategyValidationSummary,
  StrategyVersionMeta,
  StrategyYamlArtifact,
} from "./types";

const QUICK_TIMEFRAMES: readonly { value: CanonicalStrategyTimeframe; label: string }[] = [
  { value: "1d", label: "1일" },
  { value: "1m", label: "1분" },
  { value: "3m", label: "3분" },
  { value: "5m", label: "5분" },
  { value: "15m", label: "15분" },
  { value: "30m", label: "30분" },
  { value: "60m", label: "60분" },
  { value: "1w", label: "1주" },
];

const RAW_CODE_SUFFIX_RE = /\s*\([A-Z_]+: [^)]+\)$/;

function hasInvalidStageAction(group: BuilderConditionGroup | undefined): boolean {
  if (!group) return false;
  for (const c of group.conditions) {
    if (
      c.stageAction &&
      c.stageAction.type !== "none" &&
      c.stageAction.sizingBasis !== "strategy_default" &&
      !(typeof c.stageAction.value === "number" && Number.isFinite(c.stageAction.value) && c.stageAction.value > 0)
    ) {
      return true;
    }
  }
  if (group.groups) {
    for (const child of group.groups) {
      if (hasInvalidStageAction(child)) return true;
    }
  }
  return false;
}

export function StrategyFlowEditor({
  productMode,
  defaultShowLiveOptions,
  api,
  renderSignalPreview,
  selectedStrategyId,
  selectionRequestKey,
  deletedStrategyEvent,
  newStrategyRequestKey,
  onNewStrategyRequestHandled,
  onDeletedStrategyEventHandled,
  onActiveStrategyChange,
  onStrategiesMutated,
  legacyCustomStrategiesSlot,
  externalOpenRequest,
  strategyOpenRequest,
  extraToolbarActions,
}: StrategyFlowEditorProps<ReactNode>) {
  const initialState = useMemo(() => createStarterState("trend", []), []);
  const [state, setState] = useState<BuilderState>(initialState);
  const [baseDoc, setBaseDoc] = useState<{ source: string; state: BuilderState } | null>(null);
  const [artifact, setArtifact] = useState<StrategyYamlArtifact | null>(null);
  const [sessionKey, setSessionKey] = useState<number>(0);
  const [savedSource, setSavedSource] = useState<string>(() => buildYamlString(initialState));
  const [showLiveOptions, setShowLiveOptions] = useState<boolean>(defaultShowLiveOptions);
  const [dockLayout, setDockLayout] = useState<SignalPreviewDockLayout>("top");
  const [hoveredGroupKey, setHoveredGroupKey] = useState<string | null>(null);
  const [showTradingBlock, setShowTradingBlock] = useState<boolean>(false);
  const [sizingOpen, setSizingOpen] = useState<boolean>(false);
  const [mounted, setMounted] = useState<boolean>(false);
  useEffect(() => {
    setMounted(true);
  }, []);

  const [strategies, setStrategies] = useState<StrategyListItem[]>([]);
  const [templates, setTemplates] = useState<StrategyTemplateItem[]>([]);
  const [listError, setListError] = useState("");
  const [validation, setValidation] = useState<StrategyValidationSummary | null>(null);
  const [validating, setValidating] = useState(false);
  const [fetchBusy, setFetchBusy] = useState(false);
  const mutateCountRef = useRef(0);
  const [mutateBusy, setMutateBusy] = useState(false);
  const beginMutate = useCallback(() => {
    mutateCountRef.current += 1;
    setMutateBusy(true);
  }, []);
  const endMutate = useCallback(() => {
    mutateCountRef.current = Math.max(0, mutateCountRef.current - 1);
    setMutateBusy(mutateCountRef.current > 0);
  }, []);
  const busy = fetchBusy || mutateBusy;
  const [orderOffsetUnit, setOrderOffsetUnit] = useState<StrategyOrderOffsetMode>(() =>
    strategyOrderOffsetModeOf(initialState.strategyOrder),
  );
  const [notice, setNotice] = useState("");
  const [staleBaseWarning, setStaleBaseWarning] = useState("");
  const [error, setError] = useState("");
  const [bgError, setBgError] = useState("");
  const [dialogError, setDialogError] = useState("");

  // Dialog states
  const [templateDialogOpen, setTemplateDialogOpen] = useState(false);
  const [templateFilter, setTemplateFilter] = useState<"all" | "trend" | "reversal" | "multi">("all");
  const [yamlDialogOpen, setYamlDialogOpen] = useState(false);
  const [yamlDraft, setYamlDraft] = useState("");
  const [yamlDialogError, setYamlDialogError] = useState("");
  const [versions, setVersions] = useState<StrategyVersionMeta[]>([]);
  const [historyTargetId, setHistoryTargetId] = useState<string | null>(null);
  const [lastDeleted, setLastDeleted] = useState<{ id: string; name: string } | null>(null);
  const [deleteDialogOpen, setDeleteDialogOpen] = useState(false);
  const [unsavedDialogOpen, setUnsavedDialogOpen] = useState(false);
  const [usageConfirm, setUsageConfirm] = useState<{
    kind: "indicator" | "param" | "state";
    identifier: string;
    usages: string[];
  } | null>(null);

  // Else-If & State Write inline composer drafts
  const [elseDraftOpen, setElseDraftOpen] = useState<"entry" | "exit" | null>(null);
  const [elseExpr, setElseExpr] = useState("");
  const [elseAction, setElseAction] = useState<"buy" | "sell" | "wait">("wait");
  const [stateWriteOpen, setStateWriteOpen] = useState<"entry" | "exit" | null>(null);
  const [stateWriteVar, setStateWriteVar] = useState("");
  const [stateWriteExpr, setStateWriteExpr] = useState("0");
  const [exprDraftStage, setExprDraftStage] = useState<"entry" | "exit" | null>(null);
  const [exprDraftText, setExprDraftText] = useState("");

  const fileInputRef = useRef<HTMLInputElement>(null);
  const templateDialogRef = useRef<HTMLDialogElement>(null);
  const yamlDialogRef = useRef<HTMLDialogElement>(null);
  const deleteDialogRef = useRef<HTMLDialogElement>(null);
  const unsavedDialogRef = useRef<HTMLDialogElement>(null);
  const usageDialogRef = useRef<HTMLDialogElement>(null);

  const pendingActionRef = useRef<(() => void) | null>(null);
  const pendingCancelRef = useRef<(() => void) | null>(null);
  const bypassUnloadRef = useRef(false);
  const openSeqRef = useRef(0);
  const mutationSeqRef = useRef(0);
  const latestMutationByIdRef = useRef<Map<string, { seq: number; sha256: string }>>(new Map());
  const fetchingTargetIdRef = useRef<string | null>(null);
  const cancelInFlightFetch = useCallback((onlyIfTargetId?: string) => {
    if (onlyIfTargetId !== undefined && fetchingTargetIdRef.current !== onlyIfTargetId) {
      return false;
    }
    ++openSeqRef.current;
    fetchingTargetIdRef.current = null;
    setFetchBusy(false);
    return true;
  }, []);
  const saveMoveSeqRef = useRef(0);
  const sessionKeyRef = useRef(sessionKey);
  sessionKeyRef.current = sessionKey;
  const bumpSessionKey = useCallback(() => {
    ++saveMoveSeqRef.current;
    const next = sessionKeyRef.current + 1;
    sessionKeyRef.current = next;
    setSessionKey(next);
  }, []);
  const historySeqRef = useRef(0);
  const deleteDialogOpenRef = useRef(deleteDialogOpen);
  deleteDialogOpenRef.current = deleteDialogOpen;
  const unsavedDialogOpenRef = useRef(unsavedDialogOpen);
  unsavedDialogOpenRef.current = unsavedDialogOpen;
  const yamlDialogOpenRef = useRef(yamlDialogOpen);
  yamlDialogOpenRef.current = yamlDialogOpen;
  const stateRef = useRef(state);
  stateRef.current = state;
  const artifactRef = useRef(artifact);
  artifactRef.current = artifact;
  const savedBeforeProceedRef = useRef(false);
  const lastSelectionKeyRef = useRef<number | undefined>(selectionRequestKey);
  const lastSelectedIdRef = useRef<string | null | undefined>(undefined);
  const lastOpenedYamlRef = useRef<string | undefined>(undefined);
  const lastApplyErrorRef = useRef<string>("");
  const lastDeletedKeyRef = useRef<number | undefined>(deletedStrategyEvent?.key);
  const pendingExternalDeleteRef = useRef<
    Map<string, { sessionAtDelete: number; stateAtDelete: BuilderState; wasOpenAtStart: boolean }>
  >(new Map());
  const lastExternalKeyRef = useRef<number | undefined>(undefined);
  const lastStrategyOpenReqKeyRef = useRef<number | undefined>(undefined);
  const lastNewKeyRef = useRef<number | undefined>(undefined);

  useEffect(() => {
    const ord = state.strategyOrder;
    if (!ord || strategyOrderTypeOf(ord) === "market") {
      setOrderOffsetUnit("pct");
    } else if (ord.offset_ticks !== undefined) {
      setOrderOffsetUnit("ticks");
    } else if (ord.offset_pct !== undefined) {
      setOrderOffsetUnit("pct");
    }
  }, [state.strategyOrder]);

  const lastValidYamlRef = useRef<string>("");
  const yamlBuild = useMemo((): {
    yaml: string;
    outputRisk: ReturnType<typeof buildYamlStrategy>["risk"] | undefined;
    buildError: string | null;
  } => {
    const fallbackYaml = lastValidYamlRef.current || baseDoc?.source || "";
    if (!state.metadata.name.trim()) {
      return {
        yaml: fallbackYaml,
        outputRisk: undefined,
        buildError: "전략 이름을 입력해 주세요.",
      };
    }
    for (const ind of state.indicators) {
      const indDef = getIndicatorById(ind.indicatorId);
      if (!indDef) continue;
      for (const p of indDef.params) {
        if (p.type !== "number" || p.options) continue;
        const val = ind.params[p.name];
        if (val === undefined) continue;
        const invalidString =
          typeof val === "string" && (val.trim() === "" || !PARAM_REF.test(val.trim()));
        const invalidNumber =
          typeof val === "number" && (!Number.isFinite(val) || ((p.min ?? 0) > 0 && val <= 0));
        if (invalidString || invalidNumber) {
          const indLabel = indDef.nameKo || ind.alias;
          return {
            yaml: fallbackYaml,
            outputRisk: undefined,
            buildError: `${indLabel}의 ${p.description || p.name} 값을 올바른 숫자 또는 $매개변수로 입력해 주세요.`,
          };
        }
        if (typeof val === "number" && Number.isFinite(val) && isIntegerIndicatorParam(p) && !Number.isInteger(val)) {
          const indLabel = indDef.nameKo || ind.alias;
          return {
            yaml: fallbackYaml,
            outputRisk: undefined,
            buildError: `${indLabel}의 ${p.description || p.name} 값은 ${(p.min ?? 0) > 0 ? `${p.min ?? 1} 이상의 정수로` : "정수로"} 입력해 주세요.`,
          };
        }
      }
    }
    try {
      const built = buildYamlStrategy(state);
      if (takeProfitNeedsStopLoss(state.risk)) {
        return {
          yaml: fallbackYaml,
          outputRisk: built.risk,
          buildError: TAKE_PROFIT_NEEDS_STOP_LOSS_MESSAGE,
        };
      }
      if (
        (state.risk.timeStop.enabled && !isValidOrEmptyHhmm(state.risk.timeStop.forceExitAtHhmm)) ||
        (state.risk.entryWindow.enabled &&
          (!isValidOrEmptyHhmm(state.risk.entryWindow.allowEntryAfterHhmm) ||
            !isValidOrEmptyHhmm(state.risk.entryWindow.allowEntryBeforeHhmm)))
      ) {
        return {
          yaml: fallbackYaml,
          outputRisk: built.risk,
          buildError: "시각은 00:00~23:59 범위의 HH:MM(예: 15:15) 형식으로 입력해 주세요.",
        };
      }
      const rErrs = riskManagementErrors(state.risk, built.risk);
      if (rErrs.length > 0) {
        return {
          yaml: fallbackYaml,
          outputRisk: built.risk,
          buildError: rErrs[0].replace(RAW_CODE_SUFFIX_RE, ""),
        };
      }
      const oErrs = strategyOrderErrors(state.strategyOrder);
      if (oErrs.length > 0) {
        return {
          yaml: fallbackYaml,
          outputRisk: built.risk,
          buildError: oErrs[0].replace(RAW_CODE_SUFFIX_RE, ""),
        };
      }
      if (state.positionSizing?.enabled) {
        if (
          !(typeof state.positionSizing.fixedCash === "number" && state.positionSizing.fixedCash > 0) &&
          !(Number.isFinite(state.positionSizing.value) && state.positionSizing.value > 0)
        ) {
          return {
            yaml: fallbackYaml,
            outputRisk: built.risk,
            buildError: "진입 비중·수량 값을 0보다 큰 숫자로 입력해 주세요.",
          };
        }
        const sErrs = atrRiskSizingErrors(state.positionSizing);
        if (sErrs.length > 0) {
          return {
            yaml: fallbackYaml,
            outputRisk: built.risk,
            buildError: sErrs[0],
          };
        }
      }
      if (
        hasInvalidStageAction(state.entry) ||
        hasInvalidStageAction(state.trading) ||
        hasInvalidStageAction(state.exit)
      ) {
        return {
          yaml: fallbackYaml,
          outputRisk: built.risk,
          buildError: "분할매매 비중·수량 값을 0보다 큰 숫자로 입력해 주세요.",
        };
      }
      const nextYaml = baseDoc
        ? editFlowDocument(baseDoc.source, baseDoc.state, state)
        : serializeYamlStrategy(built);
      lastValidYamlRef.current = nextYaml;
      return { yaml: nextYaml, outputRisk: built.risk, buildError: null };
    } catch (err) {
      return {
        yaml: fallbackYaml,
        outputRisk: undefined,
        buildError: humanizeYamlBuildError(err),
      };
    }
  }, [baseDoc, state]);
  const yaml = yamlBuild.yaml;
  const outputRisk = yamlBuild.outputRisk;
  const buildError = yamlBuild.buildError;
  const dirty = buildError !== null || yaml !== savedSource;
  const effectiveValidation: StrategyValidationSummary | null = buildError
    ? { valid: false, message: buildError, errors: [buildError], warnings: [] }
    : validation;
  const dirtyRef = useRef(dirty);
  dirtyRef.current = dirty;
  const effectiveTimeframe = normalizeStrategyTimeframe(
    state.watchBot?.signal_timeframe ?? state.signalTimeframe ?? "1d",
  );
  const intentSummary = useMemo(() => summarizeFlowIntent(state), [state]);
  const liveReport = useMemo(() => detectLiveOnlyFeatures(state), [state]);
  const flowFeatures = useMemo(() => detectFlowFeatures(state), [state]);
  const isForeignGraph = useMemo(() => hasUnmergeableForeignGraph(state), [state]);
  const isTemplate = Boolean(artifact?.template || artifact?.readonly);
  const existingIds = useMemo(
    () => [...new Set([...strategies.map((s) => s.id), ...templates.map((t) => t.id)])],
    [strategies, templates],
  );
  const existingIdsRef = useRef(existingIds);
  existingIdsRef.current = existingIds;
  const orderErrors = useMemo(() => strategyOrderErrors(state.strategyOrder), [state.strategyOrder]);
  const orderBacktestNotice = useMemo(
    () => strategyOrderBacktestOnlyNotice(state.strategyOrder),
    [state.strategyOrder],
  );
  const sizingErrors = useMemo(() => {
    if (!state.positionSizing?.enabled) return [];
    const errs = atrRiskSizingErrors(state.positionSizing);
    if (
      errs.length === 0 &&
      !(typeof state.positionSizing.fixedCash === "number" && state.positionSizing.fixedCash > 0) &&
      !(Number.isFinite(state.positionSizing.value) && state.positionSizing.value > 0)
    ) {
      return ["진입 비중·수량 값을 0보다 큰 숫자로 입력해 주세요."];
    }
    return errs;
  }, [state.positionSizing]);

  // Sync modal dialogs
  useEffect(() => {
    const dlg = templateDialogRef.current;
    if (!dlg) return;
    if (templateDialogOpen) {
      if (!dlg.open && !dlg.closest("[hidden]")) dlg.showModal();
    } else if (dlg.open) {
      dlg.close();
    }
  }, [mounted, templateDialogOpen]);

  useEffect(() => {
    const dlg = yamlDialogRef.current;
    if (!dlg) return;
    if (yamlDialogOpen) {
      if (!dlg.open && !dlg.closest("[hidden]")) dlg.showModal();
    } else if (dlg.open) {
      dlg.close();
    }
  }, [mounted, yamlDialogOpen]);

  useEffect(() => {
    const dlg = deleteDialogRef.current;
    if (!dlg) return;
    if (deleteDialogOpen) {
      if (!dlg.open && !dlg.closest("[hidden]")) dlg.showModal();
    } else if (dlg.open) {
      dlg.close();
    }
  }, [mounted, deleteDialogOpen]);

  useEffect(() => {
    const dlg = unsavedDialogRef.current;
    if (!dlg) return;
    if (unsavedDialogOpen) {
      if (!dlg.open && !dlg.closest("[hidden]")) dlg.showModal();
    } else if (dlg.open) {
      dlg.close();
    }
  }, [mounted, unsavedDialogOpen]);

  useEffect(() => {
    const dlg = usageDialogRef.current;
    if (!dlg) return;
    if (usageConfirm) {
      if (!dlg.open && !dlg.closest("[hidden]")) dlg.showModal();
    } else if (dlg.open) {
      dlg.close();
    }
  }, [mounted, usageConfirm]);

  const confirmIfDirty = useCallback(
    (action: () => void, onCancel?: () => void) => {
      bypassUnloadRef.current = false;
      if (!dirtyRef.current) {
        action();
        return;
      }
      ++saveMoveSeqRef.current;
      setDialogError("");
      pendingActionRef.current = action;
      pendingCancelRef.current = onCancel ?? null;
      unsavedDialogOpenRef.current = true;
      setUnsavedDialogOpen(true);
    },
    [],
  );

  // Protect against accidental tab close / navigation when dirty
  useEffect(() => {
    const onBeforeUnload = (e: BeforeUnloadEvent) => {
      if (bypassUnloadRef.current) return;
      if (dirty) e.preventDefault();
    };
    const onCaptureClick = (e: MouseEvent) => {
      if (!dirty || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
      const anchor = (e.target as Element | null)?.closest?.("a[href]") as HTMLAnchorElement | null;
      if (!anchor || anchor.target === "_blank") return;
      const href = anchor.getAttribute("href") ?? "";
      if (!href || href.startsWith("#")) return;
      if (anchor.origin === window.location.origin && anchor.pathname === window.location.pathname) {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
      confirmIfDirty(() => {
        bypassUnloadRef.current = true;
        window.location.href = anchor.href;
      });
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    document.addEventListener("click", onCaptureClick, true);
    return () => {
      window.removeEventListener("beforeunload", onBeforeUnload);
      document.removeEventListener("click", onCaptureClick, true);
    };
  }, [confirmIfDirty, dirty]);

  const refreshLists = useCallback(async () => {
    setListError("");
    const [sRes, tRes] = await Promise.allSettled([api.listStrategies(), api.listTemplates()]);
    if (sRes.status === "fulfilled") setStrategies(sRes.value);
    if (tRes.status === "fulfilled") setTemplates(tRes.value);
    if (sRes.status === "rejected" || tRes.status === "rejected") {
      setListError("전략 목록을 불러오지 못했습니다. 작성 중인 내용은 유지됩니다.");
    }
  }, [api]);

  useEffect(() => {
    void refreshLists();
  }, [refreshLists]);

  // Notify host workbench on state/YAML changes
  useEffect(() => {
    const persisted = Boolean(artifact && !artifact.template && !artifact.readonly);
    onActiveStrategyChange?.({
      id: persisted ? artifact!.id : null,
      artifactId: artifact?.id ?? null,
      persisted,
      sessionKey,
      name: state.metadata.name,
      yaml,
      state,
      dirty,
      readonly: Boolean(artifact?.readonly),
      template: isTemplate,
      sourceSha256: artifact?.source_sha256 ?? null,
      effectiveTimeframe,
      intentSummary,
      validation: effectiveValidation,
      buildError,
    });
  }, [
    artifact,
    buildError,
    dirty,
    effectiveTimeframe,
    effectiveValidation,
    intentSummary,
    isTemplate,
    onActiveStrategyChange,
    sessionKey,
    state,
    yaml,
  ]);

  // Debounced server validation (500ms)
  useEffect(() => {
    if (buildError) {
      setValidating(false);
      return;
    }
    const controller = new AbortController();
    setValidating(true);
    const timer = setTimeout(() => {
      api
        .validateYaml(yaml, controller.signal)
        .then((res) => {
          if (!controller.signal.aborted) setValidation(res);
        })
        .catch(() => {
          if (!controller.signal.aborted) {
            setValidation({
              valid: false,
              message: "전략 검증 서버에 연결하지 못했습니다.",
              errors: [],
              warnings: [],
            });
          }
        })
        .finally(() => {
          if (!controller.signal.aborted) setValidating(false);
        });
    }, 500);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [api, buildError, yaml]);

  const applyOpenedYaml = useCallback(
    (
      source: string,
      loadedArtifact: StrategyYamlArtifact | null,
      successNotice?: string,
      options?: { preserveClean?: boolean; asDraftEdit?: boolean },
    ) => {
      let parsed: ReturnType<typeof parseYamlToBuilderState>;
      try {
        parsed = parseYamlToBuilderState(source);
      } catch (err) {
        const errMsg = humanizeYamlBuildError(err);
        lastApplyErrorRef.current = errMsg;
        setError(errMsg);
        return false;
      }
      if (parsed.validationErrors.length > 0) {
        const errMsg = parsed.validationErrors
          .map((msg) => (/[가-힣]/.test(msg) ? msg : humanizeYamlBuildError(msg)))
          .join("\n");
        lastApplyErrorRef.current = errMsg;
        setError(errMsg);
        return false;
      }
      lastApplyErrorRef.current = "";
      const nextState = parsed.state;
      const detectedLive = detectLiveOnlyFeatures(nextState);
      let normalizedSource: string;
      try {
        normalizedSource = editFlowDocument(source, nextState, nextState);
      } catch (err) {
        const errMsg = humanizeYamlBuildError(err);
        lastApplyErrorRef.current = errMsg;
        setError(errMsg);
        return false;
      }
      lastOpenedYamlRef.current = normalizedSource;
      lastValidYamlRef.current = normalizedSource;
      if (!options?.asDraftEdit) {
        lastSelectedIdRef.current =
          loadedArtifact && !loadedArtifact.template && !loadedArtifact.readonly ? loadedArtifact.id : null;
        artifactRef.current = loadedArtifact;
        ++historySeqRef.current;
        setVersions([]);
      }
      setState(nextState);
      setOrderOffsetUnit(strategyOrderOffsetModeOf(nextState.strategyOrder));
      setBaseDoc({ source, state: nextState });
      if (!options?.asDraftEdit) {
        setArtifact(loadedArtifact);
        bumpSessionKey();
        setSavedSource(loadedArtifact || options?.preserveClean ? normalizedSource : "");
        setStaleBaseWarning("");
      }
      setShowTradingBlock(hasAnyCondition(nextState.trading));
      setSizingOpen(Boolean(nextState.positionSizing?.enabled));
      if (detectedLive.hasLiveOnly) {
        setShowLiveOptions(true);
      }
      setError("");
      setNotice(
        detectedLive.hasLiveOnly && productMode === "backtest"
          ? `${successNotice ? `${successNotice} ` : ""}실전 전용 항목(${detectedLive.summary.join(", ")})을 감지해 자동으로 표시했습니다.`
          : (successNotice ?? ""),
      );
      return true;
    },
    [bumpSessionKey, productMode],
  );

  const confirmIfDirtyRef = useRef(confirmIfDirty);
  confirmIfDirtyRef.current = confirmIfDirty;

  const openStrategyById = useCallback(
    async (
      id: string,
      options?: { alreadyConfirmedDirty?: boolean },
    ): Promise<{
      outcome: "applied" | "cancelled" | "failed";
      error?: string;
      artifact?: { id: string; name: string; template: boolean; readonly: boolean };
    }> => {
      const seq = ++openSeqRef.current;
      let baselineState = stateRef.current;
      let alreadyConfirmed = Boolean(options?.alreadyConfirmedDirty);
      const wasDirtyBeforeInitialFetch = dirtyRef.current;
      let isInitialFetch = true;
      let loaded: StrategyYamlArtifact | null = null;
      setError("");
      try {
        for (let attempt = 0; attempt < 4; attempt += 1) {
          fetchingTargetIdRef.current = id;
          setFetchBusy(true);
          let mutationSeqBeforeFetch = mutationSeqRef.current;
          loaded = await api.getStrategyYaml(id);
          if (seq !== openSeqRef.current) return { outcome: "cancelled" };
          const newer = latestMutationByIdRef.current.get(id);
          if (newer && newer.seq > mutationSeqBeforeFetch && newer.sha256 !== loaded.source_sha256) {
            mutationSeqBeforeFetch = mutationSeqRef.current;
            loaded = await api.getStrategyYaml(id);
            if (seq !== openSeqRef.current) return { outcome: "cancelled" };
          }
          fetchingTargetIdRef.current = null;
          setFetchBusy(false);
          const editedDuringFetch =
            dirtyRef.current &&
            (stateRef.current !== baselineState ||
              (isInitialFetch && !alreadyConfirmed && wasDirtyBeforeInitialFetch));
          isInitialFetch = false;
          if (editedDuringFetch) {
            if (unsavedDialogOpenRef.current) {
              return { outcome: "cancelled" };
            }
            const confirmed = await new Promise<"proceed" | "saved" | "cancelled">((resolve) => {
              confirmIfDirtyRef.current(
                () => resolve(savedBeforeProceedRef.current ? "saved" : "proceed"),
                () => resolve("cancelled"),
              );
            });
            if (confirmed === "cancelled" || seq !== openSeqRef.current) {
              return { outcome: "cancelled" };
            }
            if (confirmed === "saved" && artifactRef.current?.id === loaded.id) {
              const savedArt = artifactRef.current;
              return {
                outcome: "applied",
                artifact: {
                  id: savedArt.id,
                  name: savedArt.name,
                  template: Boolean(savedArt.template || savedArt.readonly),
                  readonly: Boolean(savedArt.readonly),
                },
              };
            }
            baselineState = stateRef.current;
            alreadyConfirmed = true;
            const newerAfter = latestMutationByIdRef.current.get(id);
            if (newerAfter && newerAfter.seq > mutationSeqBeforeFetch && newerAfter.sha256 !== loaded.source_sha256) {
              continue;
            }
          }
          break;
        }
        if (!loaded) return { outcome: "cancelled" };
        const ok = applyOpenedYaml(loaded.yaml, loaded, `'${loaded.name}' 전략을 불러왔습니다.`);
        if (!ok) {
          return {
            outcome: "failed",
            error: lastApplyErrorRef.current || "전략을 불러오지 못했습니다.",
          };
        }
        return {
          outcome: "applied",
          artifact: {
            id: loaded.id,
            name: loaded.name,
            template: Boolean(loaded.template || loaded.readonly),
            readonly: Boolean(loaded.readonly),
          },
        };
      } catch (err) {
        if (seq !== openSeqRef.current) return { outcome: "cancelled" };
        const msg = err instanceof Error ? err.message : "전략을 불러오지 못했습니다.";
        setError(msg);
        return { outcome: "failed", error: msg };
      } finally {
        if (seq === openSeqRef.current) {
          fetchingTargetIdRef.current = null;
          setFetchBusy(false);
        }
      }
    },
    [api, applyOpenedYaml],
  );

  const handleOpenTemplate = useCallback(
    async (id: string, options?: { alreadyConfirmedDirty?: boolean }) => {
      const seq = ++openSeqRef.current;
      fetchingTargetIdRef.current = id;
      const stateBeforeFetch = stateRef.current;
      const wasDirtyBeforeFetch = dirtyRef.current;
      setFetchBusy(true);
      setError("");
      try {
        const tpl = await api.getTemplateYaml(id);
        if (seq !== openSeqRef.current) return;
        fetchingTargetIdRef.current = null;
        setFetchBusy(false);
        const editedDuringFetch =
          dirtyRef.current &&
          (stateRef.current !== stateBeforeFetch ||
            (!options?.alreadyConfirmedDirty && wasDirtyBeforeFetch));
        if (editedDuringFetch) {
          if (unsavedDialogOpenRef.current) return;
          const confirmed = await new Promise<"proceed" | "saved" | "cancelled">((resolve) => {
            confirmIfDirtyRef.current(
              () => resolve(savedBeforeProceedRef.current ? "saved" : "proceed"),
              () => resolve("cancelled"),
            );
          });
          if (confirmed === "cancelled" || seq !== openSeqRef.current) return;
        }
        const ok = applyOpenedYaml(
          tpl.yaml,
          {
            id: tpl.id,
            name: tpl.name,
            yaml: tpl.yaml,
            source_sha256: "",
            readonly: true,
            template: true,
          },
          `'${tpl.name}' 템플릿을 불러왔습니다. 수정 후 [저장]하면 새 전략으로 복제됩니다.`,
        );
        if (ok) setTemplateDialogOpen(false);
      } catch (err) {
        if (seq !== openSeqRef.current) return;
        setError(err instanceof Error ? err.message : "템플릿을 불러오지 못했습니다.");
      } finally {
        if (seq === openSeqRef.current) {
          fetchingTargetIdRef.current = null;
          setFetchBusy(false);
        }
      }
    },
    [api, applyOpenedYaml],
  );

  const openStrategyByIdRef = useRef(openStrategyById);
  openStrategyByIdRef.current = openStrategyById;

  // Sync controlled sidebar selection from host (BacktesterShell), supporting re-click of same ID
  useEffect(() => {
    if (!selectedStrategyId) return;
    const keyChanged = selectionRequestKey !== undefined && selectionRequestKey !== lastSelectionKeyRef.current;
    const idChanged = selectedStrategyId !== lastSelectedIdRef.current;
    if (!keyChanged && !idChanged) return;
    lastSelectionKeyRef.current = selectionRequestKey;
    cancelInFlightFetch();
    const wasDirty = dirtyRef.current;
    confirmIfDirtyRef.current(() => {
      void openStrategyByIdRef.current(selectedStrategyId, { alreadyConfirmedDirty: wasDirty });
    });
  }, [cancelInFlightFetch, selectedStrategyId, selectionRequestKey]);

  const finalizeDeletedStrategy = useCallback(
    (
      deletedId: string,
      deletedName: string,
      opts: {
        isDeletedStrategyOpen: boolean;
        hasUnsavedEdits: boolean;
        closeInternalDialog?: boolean;
      },
    ) => {
      latestMutationByIdRef.current.delete(deletedId);
      cancelInFlightFetch(deletedId);
      setLastDeleted({ id: deletedId, name: deletedName });
      if (!opts.isDeletedStrategyOpen) {
        setNotice(`'${deletedName}' 전략을 목록에서 삭제했습니다. 현재 편집 중인 내용은 유지됩니다.`);
        return;
      }
      setStaleBaseWarning("");
      if (opts.hasUnsavedEdits) {
        if (opts.closeInternalDialog) {
          setDeleteDialogOpen(false);
          setDialogError("");
        }
        lastSelectedIdRef.current = null;
        artifactRef.current = null;
        setArtifact(null);
        setBaseDoc(null);
        setSavedSource("");
        setNotice(`'${deletedName}' 서버 전략이 삭제되어 현재 수정 내용은 미저장 초안으로 유지됩니다.`);
        return;
      }
      ++historySeqRef.current;
      setVersions([]);
      const fresh = createStarterState("blank", existingIdsRef.current.filter((id) => id !== deletedId));
      const freshYaml = buildYamlString(fresh);
      if (opts.closeInternalDialog) {
        setDeleteDialogOpen(false);
        setDialogError("");
      }
      lastSelectedIdRef.current = null;
      lastValidYamlRef.current = freshYaml;
      artifactRef.current = null;
      setState(fresh);
      setOrderOffsetUnit(strategyOrderOffsetModeOf(fresh.strategyOrder));
      setArtifact(null);
      setBaseDoc(null);
      bumpSessionKey();
      setSavedSource(freshYaml);
      setNotice(`'${deletedName}' 전략을 삭제했습니다. YAML · 이력 창에서 복원할 수 있습니다.`);
    },
    [bumpSessionKey, cancelInFlightFetch],
  );

  // Handle strategy deleted from host tree
  useEffect(() => {
    if (!deletedStrategyEvent) return;
    if (deletedStrategyEvent.key === lastDeletedKeyRef.current) {
      if (deletedStrategyEvent.phase !== "started") {
        onDeletedStrategyEventHandled?.(deletedStrategyEvent.key);
      }
      return;
    }
    lastDeletedKeyRef.current = deletedStrategyEvent.key;
    if (deletedStrategyEvent.phase === "started") {
      pendingExternalDeleteRef.current.set(deletedStrategyEvent.id, {
        sessionAtDelete: sessionKeyRef.current,
        stateAtDelete: stateRef.current,
        wasOpenAtStart: artifactRef.current?.id === deletedStrategyEvent.id,
      });
      return;
    }
    if (deletedStrategyEvent.phase === "failed") {
      pendingExternalDeleteRef.current.delete(deletedStrategyEvent.id);
      onDeletedStrategyEventHandled?.(deletedStrategyEvent.key);
      return;
    }
    const snap = pendingExternalDeleteRef.current.get(deletedStrategyEvent.id);
    pendingExternalDeleteRef.current.delete(deletedStrategyEvent.id);
    const isDeletedStrategyOpen = artifactRef.current?.id === deletedStrategyEvent.id;
    const hasUnsavedEdits =
      isDeletedStrategyOpen &&
      (snap && snap.wasOpenAtStart && sessionKeyRef.current === snap.sessionAtDelete
        ? stateRef.current !== snap.stateAtDelete
        : dirtyRef.current);
    const deletedName =
      deletedStrategyEvent.name ||
      (isDeletedStrategyOpen ? artifactRef.current?.name : undefined) ||
      deletedStrategyEvent.id;
    finalizeDeletedStrategy(deletedStrategyEvent.id, deletedName, {
      isDeletedStrategyOpen,
      hasUnsavedEdits,
    });
    onDeletedStrategyEventHandled?.(deletedStrategyEvent.key);
    void refreshLists();
  }, [deletedStrategyEvent, finalizeDeletedStrategy, onDeletedStrategyEventHandled, refreshLists]);

  useEffect(() => {
    if (!newStrategyRequestKey || newStrategyRequestKey === lastNewKeyRef.current) return;
    lastNewKeyRef.current = newStrategyRequestKey;
    cancelInFlightFetch();
    setTemplateDialogOpen(true);
    onNewStrategyRequestHandled?.(newStrategyRequestKey);
  }, [cancelInFlightFetch, newStrategyRequestKey, onNewStrategyRequestHandled]);

  useEffect(() => {
    if (!externalOpenRequest || externalOpenRequest.key === lastExternalKeyRef.current) return;
    lastExternalKeyRef.current = externalOpenRequest.key;
    cancelInFlightFetch();
    confirmIfDirty(() => {
      applyOpenedYaml(
        externalOpenRequest.yaml,
        externalOpenRequest.asNewCopy ? null : artifact,
        externalOpenRequest.notice,
        { preserveClean: externalOpenRequest.preserveClean },
      );
    });
  }, [applyOpenedYaml, artifact, cancelInFlightFetch, confirmIfDirty, externalOpenRequest]);

  useEffect(() => {
    if (!strategyOpenRequest || strategyOpenRequest.key === lastStrategyOpenReqKeyRef.current) return;
    lastStrategyOpenReqKeyRef.current = strategyOpenRequest.key;
    cancelInFlightFetch();
    const wasDirty = dirtyRef.current;
    confirmIfDirtyRef.current(
      () => {
        if (strategyOpenRequest.kind === "saved" && strategyOpenRequest.strategyId) {
          void openStrategyByIdRef
            .current(strategyOpenRequest.strategyId, { alreadyConfirmedDirty: wasDirty })
            .then((res) => {
              strategyOpenRequest.onSettled?.(
                res.outcome,
                res.outcome === "applied" ? lastOpenedYamlRef.current : undefined,
                res.error,
                res.outcome === "applied" ? (res.artifact ?? null) : null,
              );
            });
        } else if (strategyOpenRequest.kind === "inline" && strategyOpenRequest.yaml !== undefined) {
          const ok = applyOpenedYaml(
            strategyOpenRequest.yaml,
            strategyOpenRequest.asNewCopy ? null : artifact,
            strategyOpenRequest.notice,
            { preserveClean: strategyOpenRequest.preserveClean },
          );
          strategyOpenRequest.onSettled?.(
            ok ? "applied" : "failed",
            ok ? lastOpenedYamlRef.current : undefined,
            ok ? undefined : lastApplyErrorRef.current || "전략을 불러오지 못했습니다.",
          );
        } else {
          strategyOpenRequest.onSettled?.("failed", undefined, "열 전략 정보가 비어 있습니다.");
        }
      },
      () => {
        strategyOpenRequest.onSettled?.("cancelled");
      },
    );
  }, [applyOpenedYaml, artifact, cancelInFlightFetch, strategyOpenRequest]);

  const mutateState = useCallback((updater: (prev: BuilderState) => BuilderState) => {
    setState((prev) => (hasUnmergeableForeignGraph(prev) ? prev : syncBuilderModeAndGraph(updater(prev))));
    setNotice("");
  }, []);

  const handleSave = async (options?: { fromUnsavedDialog?: boolean; moveSeq?: number }): Promise<boolean> => {
    if (buildError) {
      if (options?.fromUnsavedDialog && unsavedDialogOpenRef.current && options.moveSeq === saveMoveSeqRef.current) {
        setDialogError(buildError);
      }
      setError(buildError);
      return false;
    }
    const sessionAtSave = sessionKeyRef.current;
    const openSeqAtSave = openSeqRef.current;
    const wasTemplate = isTemplate;
    const targetState = wasTemplate ? cloneStrategyWithNewId(state, existingIds) : state;
    const expectedHash: string | null =
      wasTemplate ? null : artifact && !artifact.readonly ? artifact.source_sha256 : null;
    const stateAtSave = stateRef.current;
    const id = targetState.metadata.id || generateStrategySlug(targetState.metadata.name, existingIds);
    const targetName = targetState.metadata.name || id;
    const nextYaml =
      !wasTemplate && baseDoc
        ? editFlowDocument(baseDoc.source, baseDoc.state, targetState)
        : buildYamlString({ ...targetState, metadata: { ...targetState.metadata, id } });
    beginMutate();
    setError("");
    if (options?.fromUnsavedDialog) setDialogError("");
    setNotice("");
    try {
      const saved = await api.saveStrategyYaml(id, nextYaml, expectedHash);
      latestMutationByIdRef.current.set(saved.id, {
        seq: ++mutationSeqRef.current,
        sha256: saved.source_sha256,
      });
      setLastDeleted((prev) => (prev?.id === saved.id ? null : prev));
      await refreshLists();
      onStrategiesMutated?.({ kind: wasTemplate ? "duplicated" : "saved", id: saved.id });
      if (sessionKeyRef.current !== sessionAtSave) {
        if (artifactRef.current?.id === saved.id) {
          const alreadyOnSavedVersion = artifactRef.current.source_sha256 === saved.source_sha256;
          artifactRef.current = saved;
          setArtifact(saved);
          setSavedSource(saved.yaml);
          setBaseDoc({ source: saved.yaml, state: targetState });
          if (!dirtyRef.current && !unsavedDialogOpenRef.current) {
            setState(targetState);
            setOrderOffsetUnit(strategyOrderOffsetModeOf(targetState.strategyOrder));
            lastOpenedYamlRef.current = saved.yaml;
            lastValidYamlRef.current = saved.yaml;
            setStaleBaseWarning("");
            setNotice(
              wasTemplate ? `'${saved.name}' 새 전략으로 복제 저장했습니다.` : `'${saved.name}' 전략을 저장했습니다.`,
            );
          } else if (alreadyOnSavedVersion) {
            setStaleBaseWarning("");
            setNotice(
              wasTemplate ? `'${saved.name}' 새 전략으로 복제 저장했습니다.` : `'${saved.name}' 전략을 저장했습니다.`,
            );
          } else {
            setStaleBaseWarning(
              `'${saved.name}' 전략의 앞서 요청한 저장이 서버에 반영되었습니다. 현재 화면은 이전 버전에서 수정 중이므로 그대로 [저장]하면 현재 화면 내용으로 덮어쓰며, 둘 다 남기려면 [복제]를 사용하세요.`,
            );
          }
        }
        return true;
      }
      setStaleBaseWarning("");
      const editedDuringSave = stateRef.current !== stateAtSave;
      lastSelectedIdRef.current = saved.id;
      artifactRef.current = saved;
      setArtifact(saved);
      setSavedSource(saved.yaml);
      if (!editedDuringSave) {
        if (wasTemplate) setState(targetState);
        lastOpenedYamlRef.current = saved.yaml;
        lastValidYamlRef.current = saved.yaml;
        setBaseDoc({ source: saved.yaml, state: targetState });
      } else {
        if (wasTemplate) {
          setState((prev) => ({
            ...prev,
            metadata: { ...prev.metadata, id: saved.id, name: targetState.metadata.name },
          }));
        }
        setBaseDoc({ source: saved.yaml, state: targetState });
      }
      setNotice(
        wasTemplate ? `'${saved.name}' 새 전략으로 복제 저장했습니다.` : `'${saved.name}' 전략을 저장했습니다.`,
      );
      return true;
    } catch (err) {
      const rawMsg = err instanceof Error ? err.message : "전략을 저장하지 못했습니다.";
      const movedOrMovingAway =
        sessionKeyRef.current !== sessionAtSave || openSeqRef.current !== openSeqAtSave;
      if (movedOrMovingAway) {
        setBgError(`'${targetName}' 전략 저장에 실패했습니다: ${rawMsg}`);
      } else {
        if (options?.fromUnsavedDialog && unsavedDialogOpenRef.current && options.moveSeq === saveMoveSeqRef.current) {
          setDialogError(rawMsg);
        }
        setError(rawMsg);
      }
      return false;
    } finally {
      endMutate();
    }
  };

  const handleDuplicate = async () => {
    if (buildError) {
      setError(buildError);
      return;
    }
    const seqAtStart = (cancelInFlightFetch(), openSeqRef.current);
    const sessionAtStart = sessionKeyRef.current;
    const stateAtStart = stateRef.current;
    const cloned = cloneStrategyWithNewId(state, existingIds);
    const sourceName = stateAtStart.metadata.name || stateAtStart.metadata.id || cloned.metadata.name;
    const nextYaml = buildYamlString(cloned);
    beginMutate();
    setError("");
    try {
      const saved = await api.saveStrategyYaml(cloned.metadata.id, nextYaml, null);
      await refreshLists();
      onStrategiesMutated?.({ kind: "duplicated", id: saved.id });
      if (
        seqAtStart === openSeqRef.current &&
        sessionKeyRef.current === sessionAtStart &&
        stateRef.current === stateAtStart &&
        !unsavedDialogOpenRef.current
      ) {
        lastSelectedIdRef.current = saved.id;
        lastOpenedYamlRef.current = saved.yaml;
        lastValidYamlRef.current = saved.yaml;
        artifactRef.current = saved;
        setState(cloned);
        setOrderOffsetUnit(strategyOrderOffsetModeOf(cloned.strategyOrder));
        setArtifact(saved);
        setBaseDoc({ source: saved.yaml, state: cloned });
        setSavedSource(saved.yaml);
        bumpSessionKey();
        setStaleBaseWarning("");
        setNotice(`'${saved.name}' 전략으로 복제했습니다.`);
      } else {
        setNotice(`'${saved.name}' 전략을 목록에 복제 저장했습니다. 현재 편집 중인 내용은 유지됩니다.`);
      }
    } catch (err) {
      // Never replace the currently open strategy on failed duplicate save.
      const rawMsg = err instanceof Error ? err.message : "복제에 실패했습니다.";
      const movedOrMovingAway =
        sessionKeyRef.current !== sessionAtStart || openSeqRef.current !== seqAtStart;
      if (movedOrMovingAway) {
        setBgError(`'${sourceName}' 전략 복제에 실패했습니다: ${rawMsg}`);
      } else {
        setError(`복제에 실패했습니다: ${rawMsg}`);
      }
    } finally {
      endMutate();
    }
  };

  const handleConfirmDelete = async () => {
    if (!artifact || isTemplate) return;
    const openSeqAtDelete = (cancelInFlightFetch(), openSeqRef.current);
    const sessionAtDelete = sessionKeyRef.current;
    const stateAtDelete = stateRef.current;
    const deletedId = artifact.id;
    const deletedName = artifact.name;
    const deletedSha = artifact.source_sha256;
    beginMutate();
    setError("");
    setDialogError("");
    try {
      await api.deleteStrategyYaml(deletedId, deletedSha);
      const isDeletedStrategyOpen = artifactRef.current?.id === deletedId;
      const hasUnsavedEdits =
        isDeletedStrategyOpen &&
        (sessionKeyRef.current === sessionAtDelete ? stateRef.current !== stateAtDelete : dirtyRef.current);
      finalizeDeletedStrategy(deletedId, deletedName, {
        isDeletedStrategyOpen,
        hasUnsavedEdits,
        closeInternalDialog: true,
      });
      await refreshLists();
      onStrategiesMutated?.({ kind: "deleted", id: deletedId });
    } catch (err) {
      const rawMsg = err instanceof Error ? err.message : "전략을 삭제하지 못했습니다.";
      const movedOrMovingAway =
        sessionKeyRef.current !== sessionAtDelete || openSeqRef.current !== openSeqAtDelete;
      if (movedOrMovingAway) {
        setBgError(`'${deletedName}' 전략 삭제에 실패했습니다: ${rawMsg}`);
      } else {
        if (deleteDialogOpenRef.current) {
          setDialogError(rawMsg);
        }
        setError(rawMsg);
      }
    } finally {
      endMutate();
    }
  };

  const handleOpenStarter = (kind: StarterKind) => {
    cancelInFlightFetch();
    confirmIfDirty(() => {
      const starter = createStarterState(kind, existingIds);
      const starterYaml = buildYamlString(starter);
      ++historySeqRef.current;
      setVersions([]);
      lastSelectedIdRef.current = null;
      lastValidYamlRef.current = starterYaml;
      artifactRef.current = null;
      setState(starter);
      setOrderOffsetUnit(strategyOrderOffsetModeOf(starter.strategyOrder));
      setBaseDoc(null);
      setArtifact(null);
      bumpSessionKey();
      setSavedSource(starterYaml);
      setShowTradingBlock(false);
      setSizingOpen(false);
      setTemplateDialogOpen(false);
      setStaleBaseWarning("");
      setNotice(`'${starter.metadata.name}' 초안을 열었습니다.`);
    });
  };

  const loadHistoryForId = useCallback(
    async (targetId: string | null) => {
      const hSeq = ++historySeqRef.current;
      setHistoryTargetId(targetId);
      setVersions([]);
      if (yamlDialogOpenRef.current) setYamlDialogError("");
      if (targetId && api.listVersions) {
        try {
          const list = await api.listVersions(targetId);
          if (hSeq !== historySeqRef.current) return;
          setVersions(list);
        } catch (err) {
          if (hSeq !== historySeqRef.current) return;
          setVersions([]);
          const msg = err instanceof Error ? err.message : "버전 이력을 불러오지 못했습니다.";
          if (yamlDialogOpenRef.current) {
            setYamlDialogError((prev) => (prev && !prev.includes(msg) ? `${prev}\n${msg}` : msg));
          }
          setError(msg);
        }
      }
    },
    [api],
  );

  const handleOpenYamlDialog = async () => {
    setYamlDraft(yaml);
    setYamlDialogError("");
    yamlDialogOpenRef.current = true;
    setYamlDialogOpen(true);
    const targetId = artifact && !artifact.readonly ? artifact.id : lastDeleted?.id ?? null;
    await loadHistoryForId(targetId);
  };

  const handleExportFile = () => {
    const blob = new Blob([yaml], { type: "application/x-yaml;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${state.metadata.id || "strategy"}.kis.yaml`;
    a.click();
    URL.revokeObjectURL(url);
    setNotice("YAML 파일을 내려받았습니다.");
  };

  const handleImportFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    if (!/\.(ya?ml)$/i.test(file.name)) {
      setError("YAML(.yaml, .yml, .kis.yaml) 파일만 가져올 수 있습니다.");
      return;
    }
    cancelInFlightFetch();
    const text = await file.text();
    confirmIfDirty(() => {
      const ok = applyOpenedYaml(text, null, `'${file.name}' 파일을 가져왔습니다. [저장]을 눌러 보관하세요.`);
      if (ok) {
        setYamlDialogError("");
        yamlDialogOpenRef.current = false;
        setYamlDialogOpen(false);
      } else {
        setYamlDialogError(lastApplyErrorRef.current || "YAML 파일을 확인해 주세요.");
      }
    });
  };

  const handleCopyYaml = async () => {
    try {
      await navigator.clipboard.writeText(yaml);
      setNotice("YAML을 클립보드에 복사했습니다.");
    } catch {
      setNotice("복사에 실패했습니다. 아래 텍스트 영역에서 직접 복사해 주세요.");
    }
  };

  const handleApplyYamlDraft = () => {
    cancelInFlightFetch();
    const ok = applyOpenedYaml(
      yamlDraft,
      artifact && !artifact.readonly ? artifact : null,
      "YAML 변경 내용을 흐름도에 반영했습니다.",
      { asDraftEdit: true },
    );
    if (ok) {
      setYamlDialogError("");
      yamlDialogOpenRef.current = false;
      setYamlDialogOpen(false);
    } else {
      setYamlDialogError(lastApplyErrorRef.current || "YAML 내용을 확인해 주세요.");
    }
  };

  const handleRestoreVersion = async (versionId: string) => {
    if (!historyTargetId || !api.restoreVersion) return;
    const targetIdAtCall = historyTargetId;
    const targetLabel =
      (artifactRef.current?.id === targetIdAtCall
        ? artifactRef.current.name
        : strategies.find((s) => s.id === targetIdAtCall)?.name ?? lastDeleted?.name) || targetIdAtCall;
    cancelInFlightFetch();
    const run = async () => {
      const seqAtStart = (cancelInFlightFetch(), openSeqRef.current);
      const sessionAtStart = sessionKeyRef.current;
      const stateAtStart = stateRef.current;
      const live = artifactRef.current;
      const expectedHash =
        live && !live.readonly && !live.template && live.id === targetIdAtCall ? live.source_sha256 : null;
      beginMutate();
      setError("");
      if (yamlDialogOpenRef.current) setYamlDialogError("");
      try {
        const restored = await api.restoreVersion!(targetIdAtCall, versionId, expectedHash);
        latestMutationByIdRef.current.set(restored.id, {
          seq: ++mutationSeqRef.current,
          sha256: restored.source_sha256,
        });
        if (sessionKeyRef.current === sessionAtStart) setYamlDialogError("");
        setLastDeleted((prev) => (prev?.id === restored.id ? null : prev));
        await refreshLists();
        onStrategiesMutated?.({ kind: "saved", id: restored.id });
        const isRestoredStrategyOpen = artifactRef.current?.id === restored.id;
        const hasUnsavedEditsOnRestored =
          isRestoredStrategyOpen &&
          (sessionKeyRef.current === sessionAtStart ? stateRef.current !== stateAtStart : dirtyRef.current);
        if (
          (seqAtStart === openSeqRef.current &&
            sessionKeyRef.current === sessionAtStart &&
            stateRef.current === stateAtStart &&
            !unsavedDialogOpenRef.current) ||
          (isRestoredStrategyOpen &&
            !hasUnsavedEditsOnRestored &&
            !unsavedDialogOpenRef.current)
        ) {
          applyOpenedYaml(restored.yaml, restored, `'${restored.name}' 전략을 선택한 버전으로 복원했습니다.`);
          if (yamlDialogOpenRef.current) {
            await loadHistoryForId(restored.id);
            yamlDialogOpenRef.current = false;
            setYamlDialogOpen(false);
          }
        } else if (isRestoredStrategyOpen) {
          const alreadyOnRestoredVersion = artifactRef.current?.source_sha256 === restored.source_sha256;
          artifactRef.current = restored;
          setArtifact(restored);
          setSavedSource(restored.yaml);
          try {
            const parsed = parseYamlToBuilderState(restored.yaml);
            setBaseDoc(parsed.validationErrors.length === 0 ? { source: restored.yaml, state: parsed.state } : null);
          } catch {
            setBaseDoc(null);
          }
          if (alreadyOnRestoredVersion) {
            setStaleBaseWarning("");
            setNotice(`'${restored.name}' 전략을 선택한 버전으로 복원했습니다.`);
          } else {
            setStaleBaseWarning(
              `'${restored.name}' 서버 파일이 선택한 버전으로 복원되었습니다. 현재 편집 중인 수정 내용은 유지되며 바로 [저장]하거나 [복제]할 수 있습니다.`,
            );
          }
        } else {
          setNotice(`'${restored.name}' 전략을 선택한 버전으로 복원했습니다. 현재 편집 중인 내용은 유지됩니다.`);
        }
      } catch (err) {
        const rawMsg = err instanceof Error ? err.message : "버전 복원에 실패했습니다.";
        const movedOrMovingAway =
          sessionKeyRef.current !== sessionAtStart || openSeqRef.current !== seqAtStart;
        if (movedOrMovingAway) {
          setBgError(`'${targetLabel}' 전략 버전 복원에 실패했습니다: ${rawMsg}`);
        } else {
          if (yamlDialogOpenRef.current) {
            setYamlDialogError(rawMsg);
          }
          setError(rawMsg);
        }
      } finally {
        endMutate();
      }
    };
    confirmIfDirty(() => {
      void run();
    });
  };

  const handleAddIndicator = (ind: BuilderIndicator) => {
    mutateState((prev) => ({ ...prev, indicators: [...prev.indicators, ind] }));
  };

  const handleUpdateIndicator = (alias: string, params: Record<string, ParamValue>, output: string) => {
    mutateState((prev) => ({
      ...prev,
      indicators: prev.indicators.map((ind) => (ind.alias === alias ? { ...ind, params, output } : ind)),
    }));
  };

  const requestRemoveIngredient = (kind: "indicator" | "param" | "state", identifier: string) => {
    const usages = findIngredientUsages(state, kind, identifier);
    if (usages.length === 0) {
      mutateState((prev) => removeIngredientWithUsages(prev, kind, identifier));
      return;
    }
    setUsageConfirm({ kind, identifier, usages });
  };

  const handleUpsertParam = (param: BuilderRuntimeParam) => {
    mutateState((prev) => {
      const exists = prev.algorithm.runtimeParams.some((p) => p.name === param.name);
      return {
        ...prev,
        algorithm: {
          ...prev.algorithm,
          runtimeParams: exists
            ? prev.algorithm.runtimeParams.map((p) => (p.name === param.name ? param : p))
            : [...prev.algorithm.runtimeParams, param],
        },
      };
    });
  };

  const handleAddStateVar = (name: string, valueType: BuilderStateVariable["valueType"], initialValue: ParamValue) => {
    setState((prev) => (hasUnmergeableForeignGraph(prev) ? prev : addStateVariable(prev, name, valueType, initialValue)));
  };

  const updateGroup = (stage: "entry" | "trading" | "exit", next: BuilderConditionGroup) => {
    mutateState((prev) => ({ ...prev, [stage]: next }));
  };

  const filteredTemplates = templates.filter((tpl) => {
    if (templateFilter === "all") return true;
    if (templateFilter === "reversal") return tpl.category === "mean_reversion";
    if (templateFilter === "multi") return tpl.category === "intraday" || tpl.category === "composite";
    return tpl.category !== "mean_reversion" && tpl.category !== "intraday" && tpl.category !== "composite";
  });

  const renderFormulaTokens = (group: BuilderConditionGroup) => {
    const tokens = formatBooleanFormulaTokens(group, (c) =>
      formatConditionSummary(c, state.indicators, state.algorithm.runtimeParams),
    );
    if (tokens.length === 0) return <span style={{ color: "var(--ds-ink-muted)" }}>조건을 추가해 주세요</span>;
    return tokens.map((tok, i) => (
      <span
        key={i}
        style={
          tok.isBracket
            ? {
                fontWeight: 800,
                color: tok.depth === 1 ? "#4f46e5" : tok.depth === 2 ? "#0d9488" : "#d97706",
                background: tok.groupKey && hoveredGroupKey === tok.groupKey ? "rgba(99,102,241,0.16)" : undefined,
                borderRadius: 3,
                padding: "0 1px",
              }
            : undefined
        }
        onMouseEnter={() => {
          if (tok.groupKey) setHoveredGroupKey(tok.groupKey);
        }}
        onMouseLeave={() => setHoveredGroupKey(null)}
      >
        {tok.text}
      </span>
    ));
  };

  const appendPositionToken = (token: string, target: "expr" | "else") => {
    if (target === "expr") setExprDraftText((prev) => (prev ? `${prev} ${token}` : token));
    else setElseExpr((prev) => (prev ? `${prev} ${token}` : token));
  };

  const currentTrigger = state.algorithm.graph.entryTrigger ?? "bar_close";
  const visibleTriggers = TRIGGER_OPTIONS.filter((t) => showLiveOptions || !t.liveOnly || t.id === currentTrigger);
  const canPreviewSignals = !buildError && !error && !liveReport.hasLiveOnly && hasAnyCondition(state.entry);

  const entryElseIfs = flowFeatures.elseIfNodes.filter((n) => n.id.startsWith("else_cond_entry_"));
  const exitElseIfs = flowFeatures.elseIfNodes.filter((n) => n.id.startsWith("else_cond_exit_"));
  const entryWrites = flowFeatures.stateUpdateNodes.filter((n) => n.id.startsWith("state_write_entry_"));
  const exitWrites = flowFeatures.stateUpdateNodes.filter((n) => n.id.startsWith("state_write_exit_"));
  const entryExprs = flowFeatures.expressionNodes.filter((n) => n.id.startsWith("expr_entry_"));
  const exitExprs = flowFeatures.expressionNodes.filter((n) => n.id.startsWith("expr_exit_"));
  const templateIds = new Set(templates.map((t) => t.id));
  const userStrategies = strategies.filter((s) => !templateIds.has(s.id));

  const orderType = strategyOrderTypeOf(state.strategyOrder);
  const orderTif = state.strategyOrder?.time_in_force === "DAY" ? "DAY" : "BAR";
  const orderOffsetVal = orderOffsetUnit === "ticks" ? state.strategyOrder?.offset_ticks : state.strategyOrder?.offset_pct;

  const previewNode = renderSignalPreview ? (
    <aside className="sfe-preview-dock" aria-label="예상 매수·매도 타점 미리보기">
      <div className="sfe-preview-dock-header">
        <span>실시간 예상 타점 미리보기</span>
        <div className="sfe-dock-tabs" role="tablist" aria-label="타점 차트 배치">
          {(
            [
              ["top", "상단 전폭"],
              ["right", "우측 분할"],
              ["collapsed", "접기"],
            ] as const
          ).map(([mode, label]) => (
            <button
              key={mode}
              type="button"
              role="tab"
              aria-selected={dockLayout === mode}
              className={`sfe-dock-tab ${dockLayout === mode ? "sfe-dock-tab--active" : ""}`}
              onClick={() => setDockLayout(mode)}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      {dockLayout !== "collapsed" && (
        <div className="sfe-preview-dock-body">
          {renderSignalPreview({
            yaml,
            state,
            canPreview: canPreviewSignals,
            effectiveTimeframe,
            dockLayout,
            onChangeDockLayout: setDockLayout,
          })}
        </div>
      )}
    </aside>
  ) : null;

  return (
    <div className="sfe-root" data-testid="strategy-flow-editor" data-product-mode={productMode}>
      {/* Top Editor Toolbar */}
      <header className="sfe-toolbar">
        <div className="sfe-toolbar-left">
          <select
            className="ds-select"
            aria-label="저장된 전략 선택"
            data-testid="strategy-quick-switcher"
            value=""
            onChange={(e) => {
              const id = e.target.value;
              if (!id) return;
              cancelInFlightFetch();
              const wasDirty = dirtyRef.current;
              confirmIfDirty(() => {
                if (templateIds.has(id) && !userStrategies.some((s) => s.id === id)) {
                  void handleOpenTemplate(id, { alreadyConfirmedDirty: wasDirty });
                } else {
                  void openStrategyById(id, { alreadyConfirmedDirty: wasDirty });
                }
              });
            }}
            style={{ maxWidth: 220 }}
          >
            <option value="">{artifact ? `현재: ${artifact.name}` : "새 전략 (미저장)"}</option>
            {userStrategies.length > 0 && (
              <optgroup label="내 저장 전략">
                {userStrategies.map((s) => (
                  <option key={s.id} value={s.id}>{s.name}</option>
                ))}
              </optgroup>
            )}
            {templates.length > 0 && (
              <optgroup label="기본 템플릿">
                {templates.map((t) => (
                  <option key={t.id} value={t.id}>{t.name}</option>
                ))}
              </optgroup>
            )}
          </select>
          <input
            type="text"
            className="sfe-name-input"
            aria-label="전략 이름"
            value={state.metadata.name}
            onChange={(e) => {
              const name = e.target.value;
              setState((prev) => ({
                ...prev,
                metadata: {
                  ...prev.metadata,
                  name,
                  ...(!artifact || isTemplate ? { id: generateStrategySlug(name, existingIds) } : {}),
                },
              }));
              setNotice("");
            }}
          />
          <span className="sfe-slug-pill">{state.metadata.id}</span>
          <span
            className={`sfe-mode-pill ${state.algorithm.builderMode === "algorithm_graph" ? "sfe-mode-pill--graph" : ""}`}
            title={
              state.algorithm.builderMode === "algorithm_graph"
                ? `고급 흐름 사용 중: ${flowFeatures.reasons.join(", ")}`
                : "단순 흐름 (LEAN · Rust 호환)"
            }
          >
            {state.algorithm.builderMode === "algorithm_graph" ? "자동 확장 모드" : "표준 흐름 모드"}
          </span>
          {dirty && <span className="sfe-live-badge">저장 필요</span>}
          {isTemplate && <span className="sfe-mode-pill">기본 템플릿 (읽기 전용)</span>}
        </div>

        <div className="sfe-toolbar-actions">
          <label className="sfe-live-switch" data-testid="toggle-live-options">
            <input
              type="checkbox"
              checked={showLiveOptions}
              onChange={(e) => setShowLiveOptions(e.target.checked)}
            />
            실전 전용 옵션 표시
          </label>
          <button
            type="button"
            className="ds-btn ds-btn--secondary ds-btn--sm"
            onClick={() => {
              cancelInFlightFetch();
              setTemplateDialogOpen(true);
            }}
          >
            <Sparkles className="ds-icon ds-icon--sm" size={14} /> 새 전략 / 템플릿
          </button>
          <button
            type="button"
            className="ds-btn ds-btn--secondary ds-btn--sm"
            onClick={() => void handleOpenYamlDialog()}
          >
            <FileCode className="ds-icon ds-icon--sm" size={14} /> YAML · 이력
          </button>
          <button
            type="button"
            className="ds-btn ds-btn--secondary ds-btn--sm"
            disabled={busy || Boolean(buildError)}
            onClick={() => void handleDuplicate()}
          >
            <Copy className="ds-icon ds-icon--sm" size={14} /> 복제
          </button>
          <button
            type="button"
            className="ds-btn ds-btn--danger ds-btn--sm"
            disabled={busy || !artifact || isTemplate}
            title={isTemplate ? "기본 제공 템플릿은 삭제할 수 없습니다" : !artifact ? "저장된 전략만 삭제할 수 있습니다" : "전략 삭제"}
            onClick={() => {
              setDialogError("");
              setDeleteDialogOpen(true);
            }}
          >
            <Trash2 className="ds-icon ds-icon--sm" size={14} /> 삭제
          </button>
          <button
            type="button"
            className={`ds-btn ds-btn--sm ${dirty || !artifact ? "ds-btn--primary" : "ds-btn--secondary"}`}
            disabled={busy || Boolean(buildError)}
            onClick={() => {
              cancelInFlightFetch();
              void handleSave();
            }}
          >
            <Save className="ds-icon ds-icon--sm" size={14} /> {busy ? "처리 중…" : isTemplate ? "복제 저장" : "저장"}
          </button>
          {extraToolbarActions}
        </div>
      </header>

      {/* 1-Line Natural-Language Intent Summary + Validation Status */}
      <div className="sfe-summary-bar" data-testid="strategy-intent-summary">
        <span className="sfe-summary-text">{intentSummary}</span>
        <span
          className={`sfe-summary-status ${
            !buildError && validating
              ? "sfe-status--warn"
              : effectiveValidation?.valid
                ? "sfe-status--ok"
                : effectiveValidation
                  ? "sfe-status--error"
                  : ""
          }`}
          role="status"
        >
          {!buildError && validating ? (
            "검사 중…"
          ) : effectiveValidation?.valid ? (
            <>
              <CheckCircle2 className="ds-icon ds-icon--sm" size={14} /> 검증 통과
            </>
          ) : effectiveValidation ? (
            <>
              <AlertTriangle className="ds-icon ds-icon--sm" size={14} /> {effectiveValidation.message}
            </>
          ) : null}
        </span>
      </div>

      {buildError && (
        <div className="sfe-banner sfe-banner--error" role="alert" data-testid="strategy-build-error">
          <span>{buildError}</span>
        </div>
      )}

      {listError && (
        <div className="sfe-banner sfe-banner--error" role="alert">
          <span>{listError}</span>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => void refreshLists()}>
            다시 시도
          </button>
        </div>
      )}

      {isForeignGraph && (
        <div className="sfe-banner" role="alert" data-testid="foreign-graph-warning">
          <span>
            이 전략은 편집기 외부에서 작성된 사용자 정의 그래프 노드를 포함합니다. 그래프 손상을 막기 위해 시각 블록 편집이
            잠겼으며, [YAML · 이력] 창에서 원본을 수정할 수 있습니다.
          </span>
        </div>
      )}

      {liveReport.hasLiveOnly && productMode === "backtest" && (
        <div className="sfe-banner" role="alert" data-testid="live-only-warning">
          <span>
            이 전략에는 실전 전용 항목({liveReport.summary.join(", ")})이 포함되어 있습니다. 백테스트 과거 시세로는
            정확히 재현되지 않을 수 있습니다.
          </span>
          {!showLiveOptions && (
            <button
              type="button"
              className="ds-btn ds-btn--secondary ds-btn--sm"
              onClick={() => setShowLiveOptions(true)}
            >
              실전 전용 옵션 켜서 보기
            </button>
          )}
        </div>
      )}

      {bgError && (
        <div className="sfe-banner sfe-banner--error" role="alert" data-testid="strategy-bg-error">
          <span style={{ whiteSpace: "pre-wrap" }}>{bgError}</span>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setBgError("")}>
            닫기
          </button>
        </div>
      )}
      {error && (
        <div className="sfe-banner sfe-banner--error" role="alert">
          <span style={{ whiteSpace: "pre-wrap" }}>{error}</span>
          <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setError("")}>
            닫기
          </button>
        </div>
      )}
      {staleBaseWarning && (
        <div className="sfe-banner" role="status" data-testid="strategy-stale-base-warning">
          <span>{staleBaseWarning}</span>
          <button
            type="button"
            className="ds-btn ds-btn--secondary ds-btn--sm"
            onClick={() => setStaleBaseWarning("")}
          >
            확인
          </button>
        </div>
      )}
      {notice && (
        <div className="sfe-summary-bar" role="status" style={{ padding: "8px 14px" }}>
          <span>{notice}</span>
          <button type="button" className="sfe-mini-btn" onClick={() => setNotice("")}>
            확인
          </button>
        </div>
      )}

      {/* Main Split: Top Dock or Right Split */}
      <div className={`sfe-body ${renderSignalPreview && dockLayout === "right" ? "sfe-body--right" : ""}`}>
        {renderSignalPreview && dockLayout !== "right" && previewNode}

        <div
          className="sfe-flow-column"
          inert={isForeignGraph ? true : undefined}
          aria-disabled={isForeignGraph || undefined}
          style={isForeignGraph ? { opacity: 0.72, pointerEvents: "none" } : undefined}
        >
          {/* Top Ingredients Tray (사용 재료) */}
          <IngredientsTray
            indicators={state.indicators}
            runtimeParams={state.algorithm.runtimeParams}
            stateVariables={state.algorithm.stateVariables}
            onAddIndicator={handleAddIndicator}
            onUpdateIndicator={handleUpdateIndicator}
            onRemoveIndicator={(alias) => requestRemoveIngredient("indicator", alias)}
            onUpsertParam={handleUpsertParam}
            onRemoveParam={(name) => requestRemoveIngredient("param", name)}
            onAddStateVar={handleAddStateVar}
            onRemoveStateVar={(name) => requestRemoveIngredient("state", name)}
          />

          {/* Step 1: 평가 시점 (Trigger) */}
          <section className="sfe-trigger-bar" aria-label="평가 시점">
            <span className="sfe-node-eyebrow">평가 시점</span>
            <select
              className="ds-select"
              aria-label="조건 평가 트리거"
              value={currentTrigger}
              onChange={(e) =>
                setState((prev) =>
                  hasUnmergeableForeignGraph(prev)
                    ? prev
                    : setTriggerSelection(prev, e.target.value as BuilderState["algorithm"]["graph"]["entryTrigger"]),
                )
              }
            >
              {visibleTriggers.map((opt) => (
                <option key={opt.id} value={opt.id}>
                  {opt.label}
                </option>
              ))}
            </select>
            <div className="sfe-tf-pills" role="group" aria-label="기준 봉 주기">
              {QUICK_TIMEFRAMES.map((tf) => (
                <button
                  key={tf.value}
                  type="button"
                  className={`sfe-tf-pill ${effectiveTimeframe === tf.value ? "sfe-tf-pill--active" : ""}`}
                  onClick={() =>
                    mutateState((prev) => ({
                      ...prev,
                      signalTimeframe: tf.value,
                      watchBot: { ...prev.watchBot, signal_timeframe: tf.value },
                    }))
                  }
                >
                  {tf.label}
                </button>
              ))}
            </div>
          </section>

          <div className="sfe-spine-connector" aria-hidden="true" />

          {/* Step 2: 신규 진입 판정 (Entry Block) */}
          <section className="sfe-block sfe-block--entry" aria-label="신규 진입 판정">
            <div className="sfe-block-header">
              <div className="sfe-block-title">
                <span>신규 진입 판정</span>
                <span style={{ fontSize: 12, fontWeight: 400, color: "var(--ds-ink-muted)" }}>미보유 시 평가</span>
              </div>
              <button
                type="button"
                className="sfe-mini-btn"
                onClick={() => {
                  setExprDraftStage(exprDraftStage === "entry" ? null : "entry");
                  setExprDraftText("");
                }}
              >
                <Plus className="ds-icon ds-icon--sm" size={11} /> 수식 조건
              </button>
            </div>

            <div className="sfe-formula-line" data-testid="entry-formula-preview">
              {renderFormulaTokens(state.entry)}
            </div>

            <BooleanBracketGroup
              root={state.entry}
              stage="entry"
              indicators={state.indicators}
              runtimeParams={state.algorithm.runtimeParams}
              showLiveOptions={showLiveOptions}
              hoveredGroupKey={hoveredGroupKey}
              onHoverGroup={setHoveredGroupKey}
              onChangeRoot={(next) => updateGroup("entry", next)}
              onAddIndicator={handleAddIndicator}
              onAddRuntimeParam={handleUpsertParam}
              onNotice={setNotice}
            />

            {entryExprs.map((node) => (
              <div key={node.id} className="sfe-cond-chip-bar">
                <span className="sfe-cond-label" style={{ fontFamily: "var(--ds-font-mono)" }}>
                  수식: {String(node.data?.expression ?? node.title)}
                </span>
                <button
                  type="button"
                  className="sfe-mini-btn sfe-mini-btn--danger"
                  onClick={() => setState((prev) => (hasUnmergeableForeignGraph(prev) ? prev : removeGraphNode(prev, node.id)))}
                >
                  삭제
                </button>
              </div>
            ))}

            {exprDraftStage === "entry" && (
              <div className="sfe-inline-popover">
                <label className="sfe-field" style={{ flex: "1 1 280px" }}>
                  자유 수식 조건 (추가 시 자동 확장 모드 전환)
                  <input
                    type="text"
                    className="sfe-expression-input"
                    placeholder="예: close > high[1] + atr14 * 0.5"
                    value={exprDraftText}
                    onChange={(e) => setExprDraftText(e.target.value)}
                  />
                </label>
                <button
                  type="button"
                  className="ds-btn ds-btn--primary ds-btn--sm"
                  onClick={() => {
                    const problem = validateExpressionSyntax(exprDraftText);
                    if (problem) {
                      setError(problem);
                      return;
                    }
                    setState((prev) =>
                      hasUnmergeableForeignGraph(prev) ? prev : addExpressionConditionNode(prev, "entry", exprDraftText.trim()),
                    );
                    setExprDraftStage(null);
                    setExprDraftText("");
                  }}
                >
                  수식 추가
                </button>
              </div>
            )}

            {/* FinTrack Tree Branches: YES / NO */}
            <div className="sfe-tree-branches">
              <div className="sfe-tree-branch sfe-tree-branch--yes">
                <div className="sfe-branch-head" style={{ flexWrap: "wrap" }}>
                  <span className="sfe-branch-pill sfe-branch-pill--yes">참 (YES)</span>
                  <span>매수 진입</span>
                  <select
                    className="ds-select"
                    aria-label="진입 주문 유형"
                    style={{ fontSize: 12, padding: "2px 6px" }}
                    value={orderType}
                    onChange={(e) => {
                      const nextType = e.target.value as StrategyOrderTypeChoice;
                      mutateState((prev) => ({
                        ...prev,
                        strategyOrder: setStrategyOrderType(prev.strategyOrder, nextType),
                      }));
                    }}
                  >
                    <option value="market">시장가</option>
                    <option value="limit">지정가</option>
                    <option value="stop">역지정가 (스톱)</option>
                  </select>
                  {orderType !== "market" && (
                    <>
                      <select
                        className="ds-select"
                        aria-label="가격 오프셋 단위"
                        style={{ fontSize: 12, padding: "2px 6px" }}
                        value={orderOffsetUnit}
                        onChange={(e) => {
                          const mode = e.target.value as StrategyOrderOffsetMode;
                          setOrderOffsetUnit(mode);
                          const nextVal =
                            orderOffsetVal === undefined || Number.isNaN(orderOffsetVal)
                              ? orderType === "stop"
                                ? 1
                                : null
                              : mode === "ticks"
                                ? Math.trunc(orderOffsetVal)
                                : orderOffsetVal;
                          mutateState((prev) => ({
                            ...prev,
                            strategyOrder: setStrategyOrderOffset(prev.strategyOrder, mode, nextVal),
                          }));
                        }}
                      >
                        <option value="pct">%</option>
                        <option value="ticks">틱</option>
                      </select>
                      <NumericDraftInput
                        ariaLabel="가격 오프셋"
                        title="가격 오프셋"
                        className="ds-input"
                        style={{ width: 72, padding: "2px 6px", fontSize: 12 }}
                        integer={orderOffsetUnit === "ticks"}
                        value={orderOffsetVal}
                        emptyValue={null}
                        onChange={(v) => {
                          mutateState((prev) => {
                            if (!prev.strategyOrder || strategyOrderTypeOf(prev.strategyOrder) === "market") {
                              return prev;
                            }
                            if (v !== null && Number.isNaN(v)) {
                              const nextOrder = { ...prev.strategyOrder };
                              delete nextOrder.offset_pct;
                              delete nextOrder.offset_ticks;
                              if (orderOffsetUnit === "ticks") nextOrder.offset_ticks = Number.NaN;
                              else nextOrder.offset_pct = Number.NaN;
                              return { ...prev, strategyOrder: nextOrder };
                            }
                            return {
                              ...prev,
                              strategyOrder: setStrategyOrderOffset(prev.strategyOrder, orderOffsetUnit, v),
                            };
                          });
                        }}
                      />
                      <select
                        className="ds-select"
                        aria-label="주문 유효기간"
                        style={{ fontSize: 12, padding: "2px 6px" }}
                        value={orderTif}
                        onChange={(e) =>
                          mutateState((prev) => ({
                            ...prev,
                            strategyOrder: setStrategyOrderTimeInForce(
                              prev.strategyOrder,
                              e.target.value as "BAR" | "DAY",
                            ),
                          }))
                        }
                      >
                        <option value="BAR">다음 1봉 (BAR)</option>
                        <option value="DAY">당일 (DAY)</option>
                      </select>
                    </>
                  )}
                  <button
                    type="button"
                    className={`sfe-mini-btn ${state.positionSizing?.enabled ? "sfe-prot-pill--on" : ""}`}
                    aria-expanded={sizingOpen}
                    onClick={() => setSizingOpen((prev) => !prev)}
                  >
                    진입 비중 · 수량: {formatPositionSizingSummary(state.positionSizing)}
                  </button>
                  <button
                    type="button"
                    className="sfe-mini-btn"
                    onClick={() => {
                      setStateWriteOpen(stateWriteOpen === "entry" ? null : "entry");
                      setStateWriteVar(state.algorithm.stateVariables[0]?.name ?? "entry_flag");
                      setStateWriteExpr("1");
                    }}
                  >
                    + 변수 저장
                  </button>
                </div>

                {(orderErrors.length > 0 || orderBacktestNotice) && (
                  <div role="alert" style={{ fontSize: 11, color: "var(--ds-danger)", marginTop: 4 }}>
                    {orderErrors.map((msg, i) => (
                      <div key={i}>{msg.replace(RAW_CODE_SUFFIX_RE, "")}</div>
                    ))}
                    {orderBacktestNotice && <div style={{ color: "var(--ds-ink-secondary)" }}>{orderBacktestNotice}</div>}
                  </div>
                )}

                {sizingOpen && (
                  <div className="sfe-inline-popover" data-testid="position-sizing-editor">
                    <label className="sfe-live-switch">
                      <input
                        type="checkbox"
                        checked={Boolean(state.positionSizing?.enabled)}
                        onChange={(e) =>
                          mutateState((prev) => ({
                            ...prev,
                            positionSizing: {
                              enabled: e.target.checked,
                              basis: prev.positionSizing?.basis ?? "equity_pct",
                              value: prev.positionSizing?.value ?? 100,
                              fixedCash: prev.positionSizing?.fixedCash ?? null,
                              ...(prev.positionSizing?.atrPeriod !== undefined ? { atrPeriod: prev.positionSizing.atrPeriod } : {}),
                              ...(prev.positionSizing?.atrMultiplier !== undefined ? { atrMultiplier: prev.positionSizing.atrMultiplier } : {}),
                            },
                          }))
                        }
                      />
                      비중 · 수량 제한 사용
                    </label>
                    {state.positionSizing?.enabled && (
                      <>
                        <label className="sfe-field">
                          계산 기준
                          <select
                            className="ds-select"
                            value={state.positionSizing.basis}
                            onChange={(e) => {
                              const basis = e.target.value as PositionSizingBasis;
                              mutateState((prev) => {
                                const current = prev.positionSizing!;
                                return {
                                  ...prev,
                                  positionSizing: { ...current, ...sizingBasisChange(current, basis) },
                                };
                              });
                            }}
                          >
                            {POSITION_SIZING_BASIS_OPTIONS.map((opt) => (
                              <option key={opt.value} value={opt.value}>
                                {opt.label}
                              </option>
                            ))}
                          </select>
                        </label>
                        <label className="sfe-field">
                          값 ({POSITION_SIZING_BASIS_OPTIONS.find((o) => o.value === state.positionSizing!.basis)?.unit ?? ""})
                          <NumericDraftInput
                            className="ds-input"
                            style={{ width: 96 }}
                            value={state.positionSizing.value}
                            emptyValue={Number.NaN}
                            integer={false}
                            onChange={(v) => {
                              mutateState((prev) => ({
                                ...prev,
                                positionSizing: { ...prev.positionSizing!, value: v ?? Number.NaN },
                              }));
                            }}
                          />
                        </label>
                        {state.positionSizing.basis === "atr_risk" && (
                          <>
                            <label className="sfe-field">
                              ATR 기간
                              <NumericDraftInput
                                integer
                                className="ds-input"
                                style={{ width: 76 }}
                                value={state.positionSizing.atrPeriod}
                                emptyValue={null}
                                onChange={(v) => {
                                  mutateState((prev) => {
                                    const next = { ...prev.positionSizing! };
                                    if (v === null) delete next.atrPeriod;
                                    else next.atrPeriod = v;
                                    return { ...prev, positionSizing: next };
                                  });
                                }}
                              />
                            </label>
                            <label className="sfe-field">
                              ATR 배수
                              <NumericDraftInput
                                className="ds-input"
                                style={{ width: 76 }}
                                value={state.positionSizing.atrMultiplier}
                                emptyValue={null}
                                onChange={(v) => {
                                  mutateState((prev) => {
                                    const next = { ...prev.positionSizing! };
                                    if (v === null) delete next.atrMultiplier;
                                    else next.atrMultiplier = v;
                                    return { ...prev, positionSizing: next };
                                  });
                                }}
                              />
                            </label>
                          </>
                        )}
                        {sizingErrors.length > 0 && (
                          <div role="alert" style={{ fontSize: 11, color: "var(--ds-danger)", flexBasis: "100%" }}>
                            {sizingErrors.join(" / ")}
                          </div>
                        )}
                      </>
                    )}
                  </div>
                )}

                {entryWrites.map((w) => (
                  <div key={w.id} className="sfe-cond-chip-bar" style={{ padding: "4px 8px" }}>
                    <span className="sfe-cond-label">
                      상태 저장: {String(w.data?.variable)} = {String(w.data?.write_expression ?? w.data?.expression ?? "")}
                    </span>
                    <button
                      type="button"
                      className="sfe-mini-btn sfe-mini-btn--danger"
                      onClick={() => setState((prev) => (hasUnmergeableForeignGraph(prev) ? prev : removeStateVariableWrite(prev, w.id)))}
                    >
                      제거
                    </button>
                  </div>
                ))}
                {stateWriteOpen === "entry" && (
                  <div className="sfe-inline-popover">
                    <label className="sfe-field">
                      변수명
                      <input
                        className="ds-input"
                        style={{ width: 120 }}
                        value={stateWriteVar}
                        onChange={(e) => setStateWriteVar(e.target.value)}
                      />
                    </label>
                    <label className="sfe-field">
                      저장할 값/수식
                      <input
                        className="ds-input"
                        style={{ width: 120 }}
                        value={stateWriteExpr}
                        onChange={(e) => setStateWriteExpr(e.target.value)}
                      />
                    </label>
                    <button
                      type="button"
                      className="ds-btn ds-btn--primary ds-btn--sm"
                      onClick={() => {
                        const cleanName = sanitizeStateVariableName(stateWriteVar);
                        setState((prev) => {
                          if (hasUnmergeableForeignGraph(prev)) return prev;
                          const withVar = addStateVariable(prev, cleanName, "number", 0);
                          return upsertStateVariableWrite(withVar, "entry", cleanName, stateWriteExpr.trim() || "1");
                        });
                        setStateWriteOpen(null);
                      }}
                    >
                      저장 단계 추가
                    </button>
                  </div>
                )}
              </div>

              {entryElseIfs.length > 0 || elseDraftOpen === "entry" ? (
                <div className="sfe-tree-branch sfe-tree-branch--no">
                  <div className="sfe-branch-head">
                    <span className="sfe-branch-pill sfe-branch-pill--no">거짓 (NO / ELSE IF)</span>
                    {elseDraftOpen !== "entry" && (
                      <button
                        type="button"
                        className="sfe-mini-btn"
                        onClick={() => {
                          setElseDraftOpen("entry");
                          setElseAction("buy");
                        }}
                      >
                        + 다음 분기
                      </button>
                    )}
                  </div>
                  {entryElseIfs.map((node) => (
                    <div key={node.id} className="sfe-cond-chip-bar" style={{ padding: "4px 8px" }}>
                      <span className="sfe-cond-label">{node.title}</span>
                      <button
                        type="button"
                        className="sfe-mini-btn sfe-mini-btn--danger"
                        onClick={() => setState((prev) => (hasUnmergeableForeignGraph(prev) ? prev : removeElseIfBranch(prev, node.id)))}
                      >
                        제거
                      </button>
                    </div>
                  ))}
                  {elseDraftOpen === "entry" && (
                    <div className="sfe-inline-popover">
                      <label className="sfe-field">
                        보조 조건 (선택)
                        <input
                          className="ds-input"
                          style={{ width: 180 }}
                          placeholder="예: rsi14 < 35"
                          value={elseExpr}
                          onChange={(e) => setElseExpr(e.target.value)}
                        />
                      </label>
                      <label className="sfe-field">
                        행동
                        <select
                          className="ds-select"
                          value={elseAction}
                          onChange={(e) => setElseAction(e.target.value as "buy" | "sell" | "wait")}
                        >
                          <option value="buy">매수 진입</option>
                          <option value="wait">대기 (아무 행동 안 함)</option>
                        </select>
                      </label>
                      <button
                        type="button"
                        className="ds-btn ds-btn--primary ds-btn--sm"
                        onClick={() => {
                          const trimmed = elseExpr.trim();
                          if (trimmed) {
                            const problem = validateExpressionSyntax(trimmed);
                            if (problem) {
                              setError(problem);
                              return;
                            }
                          }
                          setState((prev) =>
                            hasUnmergeableForeignGraph(prev)
                              ? prev
                              : upsertElseIfBranch(prev, "entry", Date.now().toString(36), trimmed || "true", elseAction),
                          );
                          setElseDraftOpen(null);
                          setElseExpr("");
                        }}
                      >
                        분기 추가
                      </button>
                      <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setElseDraftOpen(null)}>
                        취소
                      </button>
                    </div>
                  )}
                </div>
              ) : (
                <div style={{ paddingLeft: 2 }}>
                  <button
                    type="button"
                    className="sfe-chip-add"
                    onClick={() => {
                      setElseDraftOpen("entry");
                      setElseAction("buy");
                    }}
                  >
                    + 아니면 (ELSE IF) 분기 추가
                  </button>
                </div>
              )}
            </div>
          </section>

          <div className="sfe-spine-connector" aria-hidden="true" />

          {/* Step 3: 보유 중 청산 · 분할매매 판정 (Exit + Trading Block) */}
          <section className="sfe-block sfe-block--exit" aria-label="보유 중 청산 · 분할매매 판정">
            <div className="sfe-block-header">
              <div className="sfe-block-title">
                <span>보유 중 청산 · 분할매매 판정</span>
                <span style={{ fontSize: 12, fontWeight: 400, color: "var(--ds-ink-muted)" }}>보유 시 평가</span>
              </div>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <button
                  type="button"
                  className="sfe-mini-btn"
                  onClick={() => setShowTradingBlock((prev) => !prev)}
                >
                  {showTradingBlock ? "분할매매 접기" : "+ 추가매수 · 분할매도"}
                </button>
                <button
                  type="button"
                  className="sfe-mini-btn"
                  onClick={() => {
                    setExprDraftStage("exit");
                    setExprDraftText("position.pnl_pct >= 10");
                  }}
                >
                  + 보유 상태 조건
                </button>
                <button
                  type="button"
                  className="sfe-mini-btn"
                  onClick={() => {
                    setExprDraftStage(exprDraftStage === "exit" ? null : "exit");
                    setExprDraftText("");
                  }}
                >
                  <Plus className="ds-icon ds-icon--sm" size={11} /> 수식 조건
                </button>
              </div>
            </div>

            <div className="sfe-formula-line" data-testid="exit-formula-preview">
              {renderFormulaTokens(state.exit)}
            </div>

            <BooleanBracketGroup
              root={state.exit}
              stage="exit"
              indicators={state.indicators}
              runtimeParams={state.algorithm.runtimeParams}
              showLiveOptions={showLiveOptions}
              hoveredGroupKey={hoveredGroupKey}
              onHoverGroup={setHoveredGroupKey}
              onChangeRoot={(next) => updateGroup("exit", next)}
              onAddIndicator={handleAddIndicator}
              onAddRuntimeParam={handleUpsertParam}
              onNotice={setNotice}
            />

            {exitExprs.map((node) => (
              <div key={node.id} className="sfe-cond-chip-bar">
                <span className="sfe-cond-label" style={{ fontFamily: "var(--ds-font-mono)" }}>
                  수식: {String(node.data?.expression ?? node.title)}
                </span>
                <button
                  type="button"
                  className="sfe-mini-btn sfe-mini-btn--danger"
                  onClick={() => setState((prev) => (hasUnmergeableForeignGraph(prev) ? prev : removeGraphNode(prev, node.id)))}
                >
                  삭제
                </button>
              </div>
            ))}

            {exprDraftStage === "exit" && (
              <div className="sfe-inline-popover">
                <div className="sfe-token-palette" style={{ flexBasis: "100%" }}>
                  {POSITION_EXPRESSION_TOKENS.map((tok) => (
                    <button
                      key={tok.token}
                      type="button"
                      className="sfe-token-chip"
                      title={tok.hint}
                      onClick={() => appendPositionToken(tok.token, "expr")}
                    >
                      {tok.label} ({tok.token})
                    </button>
                  ))}
                </div>
                <label className="sfe-field" style={{ flex: "1 1 280px" }}>
                  청산 수식 조건 (추가 시 자동 확장 모드 전환)
                  <input
                    type="text"
                    className="sfe-expression-input"
                    placeholder="예: position.pnl_pct >= 10 || position.bars_held >= 20"
                    value={exprDraftText}
                    onChange={(e) => setExprDraftText(e.target.value)}
                  />
                </label>
                <button
                  type="button"
                  className="ds-btn ds-btn--primary ds-btn--sm"
                  onClick={() => {
                    const problem = validateExpressionSyntax(exprDraftText);
                    if (problem) {
                      setError(problem);
                      return;
                    }
                    setState((prev) =>
                      hasUnmergeableForeignGraph(prev) ? prev : addExpressionConditionNode(prev, "exit", exprDraftText.trim()),
                    );
                    setExprDraftStage(null);
                    setExprDraftText("");
                  }}
                >
                  수식 추가
                </button>
              </div>
            )}

            <div className="sfe-tree-branches">
              <div className="sfe-tree-branch sfe-tree-branch--yes">
                <div className="sfe-branch-head">
                  <span className="sfe-branch-pill sfe-branch-pill--yes">참 (YES)</span>
                  <span>전량 청산</span>
                  <button
                    type="button"
                    className="sfe-mini-btn"
                    onClick={() => {
                      setStateWriteOpen(stateWriteOpen === "exit" ? null : "exit");
                      setStateWriteVar(state.algorithm.stateVariables[0]?.name ?? "entry_flag");
                      setStateWriteExpr("0");
                    }}
                  >
                    + 변수 초기화
                  </button>
                </div>
                {exitWrites.map((w) => (
                  <div key={w.id} className="sfe-cond-chip-bar" style={{ padding: "4px 8px" }}>
                    <span className="sfe-cond-label">
                      상태 저장: {String(w.data?.variable)} = {String(w.data?.write_expression ?? w.data?.expression ?? "")}
                    </span>
                    <button
                      type="button"
                      className="sfe-mini-btn sfe-mini-btn--danger"
                      onClick={() => setState((prev) => (hasUnmergeableForeignGraph(prev) ? prev : removeStateVariableWrite(prev, w.id)))}
                    >
                      제거
                    </button>
                  </div>
                ))}
                {stateWriteOpen === "exit" && (
                  <div className="sfe-inline-popover">
                    <label className="sfe-field">
                      변수명
                      <input
                        className="ds-input"
                        style={{ width: 120 }}
                        value={stateWriteVar}
                        onChange={(e) => setStateWriteVar(e.target.value)}
                      />
                    </label>
                    <label className="sfe-field">
                      저장할 값/수식
                      <input
                        className="ds-input"
                        style={{ width: 120 }}
                        value={stateWriteExpr}
                        onChange={(e) => setStateWriteExpr(e.target.value)}
                      />
                    </label>
                    <button
                      type="button"
                      className="ds-btn ds-btn--primary ds-btn--sm"
                      onClick={() => {
                        const cleanName = sanitizeStateVariableName(stateWriteVar);
                        setState((prev) => {
                          if (hasUnmergeableForeignGraph(prev)) return prev;
                          const withVar = addStateVariable(prev, cleanName, "number", 0);
                          return upsertStateVariableWrite(withVar, "exit", cleanName, stateWriteExpr.trim() || "0");
                        });
                        setStateWriteOpen(null);
                      }}
                    >
                      저장 단계 추가
                    </button>
                  </div>
                )}
              </div>

              {exitElseIfs.length > 0 || elseDraftOpen === "exit" ? (
                <div className="sfe-tree-branch sfe-tree-branch--no">
                  <div className="sfe-branch-head">
                    <span className="sfe-branch-pill sfe-branch-pill--no">거짓 (NO / ELSE IF)</span>
                    {elseDraftOpen !== "exit" && (
                      <button
                        type="button"
                        className="sfe-mini-btn"
                        onClick={() => {
                          setElseDraftOpen("exit");
                          setElseAction("sell");
                        }}
                      >
                        + 다음 분기
                      </button>
                    )}
                  </div>
                  {exitElseIfs.map((node) => (
                    <div key={node.id} className="sfe-cond-chip-bar" style={{ padding: "4px 8px" }}>
                      <span className="sfe-cond-label">{node.title}</span>
                      <button
                        type="button"
                        className="sfe-mini-btn sfe-mini-btn--danger"
                        onClick={() => setState((prev) => (hasUnmergeableForeignGraph(prev) ? prev : removeElseIfBranch(prev, node.id)))}
                      >
                        제거
                      </button>
                    </div>
                  ))}
                  {elseDraftOpen === "exit" && (
                    <div className="sfe-inline-popover">
                      <div className="sfe-token-palette" style={{ flexBasis: "100%" }}>
                        {POSITION_EXPRESSION_TOKENS.map((tok) => (
                          <button
                            key={tok.token}
                            type="button"
                            className="sfe-token-chip"
                            title={tok.hint}
                            onClick={() => appendPositionToken(tok.token, "else")}
                          >
                            {tok.label} ({tok.token})
                          </button>
                        ))}
                      </div>
                      <label className="sfe-field">
                        보조 청산 조건
                        <input
                          className="ds-input"
                          style={{ width: 200 }}
                          placeholder="예: position.bars_held >= 20"
                          value={elseExpr}
                          onChange={(e) => setElseExpr(e.target.value)}
                        />
                      </label>
                      <label className="sfe-field">
                        행동
                        <select
                          className="ds-select"
                          value={elseAction}
                          onChange={(e) => setElseAction(e.target.value as "buy" | "sell" | "wait")}
                        >
                          <option value="sell">청산</option>
                          <option value="wait">보유 유지 (대기)</option>
                        </select>
                      </label>
                      <button
                        type="button"
                        className="ds-btn ds-btn--primary ds-btn--sm"
                        onClick={() => {
                          const trimmed = elseExpr.trim();
                          if (trimmed) {
                            const problem = validateExpressionSyntax(trimmed);
                            if (problem) {
                              setError(problem);
                              return;
                            }
                          }
                          setState((prev) =>
                            hasUnmergeableForeignGraph(prev)
                              ? prev
                              : upsertElseIfBranch(prev, "exit", Date.now().toString(36), trimmed || "true", elseAction),
                          );
                          setElseDraftOpen(null);
                          setElseExpr("");
                        }}
                      >
                        분기 추가
                      </button>
                      <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setElseDraftOpen(null)}>
                        취소
                      </button>
                    </div>
                  )}
                </div>
              ) : (
                <div style={{ paddingLeft: 2 }}>
                  <button
                    type="button"
                    className="sfe-chip-add"
                    onClick={() => {
                      setElseDraftOpen("exit");
                      setElseAction("sell");
                    }}
                  >
                    + 아니면 (ELSE IF) 분기 추가
                  </button>
                </div>
              )}
            </div>

            {showTradingBlock && (
              <div style={{ paddingTop: 10, borderTop: "1px dashed var(--ds-hairline-strong)" }}>
                <div className="sfe-block-title" style={{ marginBottom: 8 }}>
                  <span>분할매매 (추가 매수 · 분할 매도)</span>
                </div>
                <BooleanBracketGroup
                  root={state.trading ?? { logic: "AND", conditions: [] }}
                  stage="trading"
                  indicators={state.indicators}
                  runtimeParams={state.algorithm.runtimeParams}
                  showLiveOptions={showLiveOptions}
                  hoveredGroupKey={hoveredGroupKey}
                  onHoverGroup={setHoveredGroupKey}
                  onChangeRoot={(next) => updateGroup("trading", next)}
                  onAddIndicator={handleAddIndicator}
                  onAddRuntimeParam={handleUpsertParam}
                  onNotice={setNotice}
                />
              </div>
            )}
          </section>

          <div className="sfe-spine-connector" aria-hidden="true" />

          {/* Step 4: 상시 보호 규칙 */}
          <StandingProtectionBar
            risk={state.risk}
            outputRisk={outputRisk}
            onChangeRisk={(risk) => mutateState((prev) => ({ ...prev, risk }))}
          />

          {legacyCustomStrategiesSlot}
        </div>

        {renderSignalPreview && dockLayout === "right" && previewNode}
      </div>

      {(() => {
        const dialogs = (
          <>
            {/* Starter & Template Picker Dialog */}
            <dialog ref={templateDialogRef} className="sfe-dialog" onClose={() => setTemplateDialogOpen(false)}>
        <div className="sfe-dialog-body">
          <div className="sfe-block-header">
            <h2 style={{ margin: 0, fontSize: 16 }}>새 전략 / 템플릿 선택</h2>
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setTemplateDialogOpen(false)}>
              닫기
            </button>
          </div>
          <div style={{ fontSize: 12, fontWeight: 700, color: "var(--ds-ink-muted)" }}>빠른 시작 카드</div>
          <div className="sfe-template-grid">
            {STARTER_CARDS.map((card) => (
              <button
                key={card.kind}
                type="button"
                className="sfe-template-card"
                onClick={() => handleOpenStarter(card.kind)}
              >
                <span className="sfe-mode-pill" style={{ width: "fit-content" }}>
                  {card.badge}
                </span>
                <strong style={{ fontSize: 13 }}>{card.title}</strong>
                <span style={{ fontSize: 12, color: "var(--ds-ink-secondary)" }}>{card.description}</span>
              </button>
            ))}
          </div>

          <div className="sfe-block-header" style={{ marginTop: 8 }}>
            <div style={{ fontSize: 12, fontWeight: 700, color: "var(--ds-ink-muted)" }}>
              기본 제공 템플릿 ({filteredTemplates.length})
            </div>
            <div className="sfe-dock-tabs">
              {(
                [
                  ["all", "전체"],
                  ["trend", "추세·돌파"],
                  ["reversal", "평균회귀·반전"],
                  ["multi", "다중주기"],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  className={`sfe-dock-tab ${templateFilter === id ? "sfe-dock-tab--active" : ""}`}
                  onClick={() => setTemplateFilter(id)}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
          <div className="sfe-template-grid">
            {filteredTemplates.map((tpl) => (
              <button
                key={tpl.id}
                type="button"
                className="sfe-template-card"
                onClick={() => {
                  cancelInFlightFetch();
                  const wasDirty = dirtyRef.current;
                  confirmIfDirty(() => {
                    void handleOpenTemplate(tpl.id, { alreadyConfirmedDirty: wasDirty });
                  });
                }}
              >
                <strong style={{ fontSize: 13 }}>{tpl.name}</strong>
                {tpl.description && (
                  <span style={{ fontSize: 12, color: "var(--ds-ink-secondary)" }}>{tpl.description}</span>
                )}
              </button>
            ))}
          </div>
        </div>
      </dialog>

      {/* YAML / Import / Export / Version History Dialog */}
      <dialog
        ref={yamlDialogRef}
        className="sfe-dialog"
        onClose={() => {
          ++historySeqRef.current;
          setVersions([]);
          yamlDialogOpenRef.current = false;
          setYamlDialogOpen(false);
          setYamlDialogError("");
        }}
      >
        <div className="sfe-dialog-body">
          <div className="sfe-block-header">
            <h2 style={{ margin: 0, fontSize: 16 }}>YAML 가져오기 · 내보내기 · 버전 이력</h2>
            <button
              type="button"
              className="ds-btn ds-btn--secondary ds-btn--sm"
              onClick={() => {
                ++historySeqRef.current;
                setVersions([]);
                yamlDialogOpenRef.current = false;
                setYamlDialogOpen(false);
                setYamlDialogError("");
              }}
            >
              닫기
            </button>
          </div>
          <div className="sfe-composer-row">
            <input
              ref={fileInputRef}
              type="file"
              accept=".yaml,.yml"
              style={{ display: "none" }}
              onChange={(e) => void handleImportFile(e)}
            />
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => fileInputRef.current?.click()}>
              <Upload className="ds-icon ds-icon--sm" size={14} /> 파일 가져오기
            </button>
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={handleExportFile}>
              <Download className="ds-icon ds-icon--sm" size={14} /> .kis.yaml 내보내기
            </button>
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => void handleCopyYaml()}>
              <Copy className="ds-icon ds-icon--sm" size={14} /> 복사
            </button>
            {lastDeleted && (
              <button
                type="button"
                className="ds-btn ds-btn--secondary ds-btn--sm"
                onClick={() => void loadHistoryForId(lastDeleted.id)}
              >
                삭제된 전략({lastDeleted.name}) 이력 보기
              </button>
            )}
          </div>
          {buildError && (
            <div className="sfe-banner sfe-banner--error" role="alert" data-testid="yaml-dialog-build-error-notice">
              <span>현재 흐름도에 입력 오류({buildError})가 있어 마지막 정상 YAML을 표시하고 있습니다.</span>
            </div>
          )}
          <textarea
            className="sfe-yaml-textarea"
            aria-label="전략 YAML"
            spellCheck={false}
            value={yamlDraft}
            onChange={(e) => {
              setYamlDraft(e.target.value);
              setYamlDialogError("");
            }}
          />
          {yamlDialogError && (
            <div className="sfe-banner sfe-banner--error" role="alert" data-testid="yaml-dialog-error">
              <span style={{ whiteSpace: "pre-wrap" }}>{yamlDialogError}</span>
            </div>
          )}
          <div className="sfe-composer-row" style={{ justifyContent: "flex-end" }}>
            <button type="button" className="ds-btn ds-btn--primary ds-btn--sm" onClick={handleApplyYamlDraft}>
              흐름도에 반영
            </button>
          </div>

          {versions.length > 0 && (
            <div style={{ display: "flex", flexDirection: "column", gap: 8, paddingTop: 10, borderTop: "1px solid var(--ds-hairline)" }}>
              <div style={{ fontSize: 12, fontWeight: 700, color: "var(--ds-ink-muted)" }}>
                저장된 버전 이력 {historyTargetId ? `(${historyTargetId})` : ""} ({versions.length})
              </div>
              <div className="sfe-history-list">
                {versions.map((v) => (
                  <div key={v.version_id} className="sfe-history-row">
                    <span>{v.saved_at} · {v.sha256.slice(0, 8)}</span>
                    <button
                      type="button"
                      className="sfe-mini-btn"
                      disabled={busy}
                      onClick={() => void handleRestoreVersion(v.version_id)}
                    >
                      이 버전 복원
                    </button>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      </dialog>

      {/* Delete Confirmation Dialog */}
      <dialog
        ref={deleteDialogRef}
        className="sfe-dialog"
        style={{ width: "min(440px, calc(100vw - 32px))" }}
        onClose={() => {
          setDialogError("");
          setDeleteDialogOpen(false);
        }}
      >
        <div className="sfe-dialog-body">
          <h2 style={{ margin: 0, fontSize: 16 }}>전략 삭제 확인</h2>
          <p style={{ margin: 0, fontSize: 13, color: "var(--ds-ink-secondary)" }}>
            <strong>{artifact?.name}</strong> 전략을 삭제할까요? 삭제 직전 버전은 서버 이력에 보관되며, [YAML · 이력]에서 복원할 수 있습니다.
          </p>
          {dialogError && (
            <div className="sfe-banner sfe-banner--error" role="alert" data-testid="dialog-save-error">
              <span style={{ whiteSpace: "pre-wrap" }}>{dialogError}</span>
            </div>
          )}
          <div className="sfe-composer-row" style={{ justifyContent: "flex-end" }}>
            <button
              type="button"
              className="ds-btn ds-btn--secondary ds-btn--sm"
              onClick={() => {
                setDialogError("");
                setDeleteDialogOpen(false);
              }}
            >
              취소
            </button>
            <button type="button" className="ds-btn ds-btn--danger ds-btn--sm" disabled={busy} onClick={() => void handleConfirmDelete()}>
              {busy ? "삭제 중…" : "삭제"}
            </button>
          </div>
        </div>
      </dialog>

      {/* Unsaved Changes Confirmation Dialog (MAJOR-1) */}
      <dialog
        ref={unsavedDialogRef}
        className="sfe-dialog"
        data-testid="unsaved-changes-dialog"
        style={{ width: "min(460px, calc(100vw - 32px))" }}
        onClose={() => {
          ++saveMoveSeqRef.current;
          setDialogError("");
          const cancel = pendingCancelRef.current;
          pendingActionRef.current = null;
          pendingCancelRef.current = null;
          unsavedDialogOpenRef.current = false;
          setUnsavedDialogOpen(false);
          cancel?.();
        }}
      >
        <div className="sfe-dialog-body">
          <h2 style={{ margin: 0, fontSize: 16 }}>저장하지 않은 변경 사항</h2>
          <p style={{ margin: 0, fontSize: 13, color: "var(--ds-ink-secondary)" }}>
            편집 중인 전략에 저장하지 않은 수정 내용이 있습니다. 이동하기 전에 저장할까요?
          </p>
          {dialogError && (
            <div className="sfe-banner sfe-banner--error" role="alert" data-testid="dialog-save-error">
              <span style={{ whiteSpace: "pre-wrap" }}>{dialogError}</span>
            </div>
          )}
          <div className="sfe-composer-row" style={{ justifyContent: "flex-end" }}>
            <button
              type="button"
              className="ds-btn ds-btn--secondary ds-btn--sm"
              onClick={() => {
                ++saveMoveSeqRef.current;
                setDialogError("");
                const cancel = pendingCancelRef.current;
                pendingActionRef.current = null;
                pendingCancelRef.current = null;
                unsavedDialogOpenRef.current = false;
                setUnsavedDialogOpen(false);
                cancel?.();
              }}
            >
              계속 편집
            </button>
            <button
              type="button"
              className="ds-btn ds-btn--danger ds-btn--sm"
              onClick={() => {
                ++saveMoveSeqRef.current;
                setDialogError("");
                const action = pendingActionRef.current;
                pendingActionRef.current = null;
                pendingCancelRef.current = null;
                unsavedDialogOpenRef.current = false;
                setUnsavedDialogOpen(false);
                action?.();
              }}
            >
              저장하지 않고 이동
            </button>
            <button
              type="button"
              className="ds-btn ds-btn--primary ds-btn--sm"
              disabled={busy || Boolean(buildError)}
              onClick={() => {
                const moveSeq = ++saveMoveSeqRef.current;
                const sessionAtMove = sessionKeyRef.current;
                const stateAtMove = stateRef.current;
                setDialogError("");
                void handleSave({ fromUnsavedDialog: true, moveSeq }).then((ok) => {
                  if (
                    !ok ||
                    moveSeq !== saveMoveSeqRef.current ||
                    !unsavedDialogOpenRef.current ||
                    sessionKeyRef.current !== sessionAtMove ||
                    stateRef.current !== stateAtMove
                  ) {
                    return;
                  }
                  const action = pendingActionRef.current;
                  pendingActionRef.current = null;
                  pendingCancelRef.current = null;
                  unsavedDialogOpenRef.current = false;
                  setDialogError("");
                  setUnsavedDialogOpen(false);
                  savedBeforeProceedRef.current = true;
                  try {
                    action?.();
                  } finally {
                    savedBeforeProceedRef.current = false;
                  }
                });
              }}
            >
              저장 후 이동
            </button>
          </div>
        </div>
      </dialog>

      {/* Ingredient Reference Confirmation Dialog (MAJOR-8) */}
      <dialog
        ref={usageDialogRef}
        className="sfe-dialog"
        data-testid="ingredient-usage-dialog"
        style={{ width: "min(480px, calc(100vw - 32px))" }}
        onClose={() => setUsageConfirm(null)}
      >
        <div className="sfe-dialog-body">
          <h2 style={{ margin: 0, fontSize: 16 }}>사용 중인 재료 삭제 확인</h2>
          <p style={{ margin: 0, fontSize: 13, color: "var(--ds-ink-secondary)" }}>
            <strong>{usageConfirm?.identifier}</strong> 항목이 아래 위치에서 사용 중입니다. 삭제하면 참조하는 조건·노드도 함께 제거되거나 기본값으로 복원됩니다.
          </p>
          <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12, display: "grid", gap: 4 }}>
            {usageConfirm?.usages.map((u, i) => (
              <li key={i}>{u}</li>
            ))}
          </ul>
          <div className="sfe-composer-row" style={{ justifyContent: "flex-end" }}>
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setUsageConfirm(null)}>
              취소
            </button>
            <button
              type="button"
              className="ds-btn ds-btn--danger ds-btn--sm"
              onClick={() => {
                if (usageConfirm) {
                  mutateState((prev) => removeIngredientWithUsages(prev, usageConfirm.kind, usageConfirm.identifier));
                }
                setUsageConfirm(null);
              }}
            >
              참조 조건·노드와 함께 삭제
            </button>
          </div>
        </div>
      </dialog>
          </>
        );
        return mounted && typeof document !== "undefined" ? createPortal(dialogs, document.body) : dialogs;
      })()}
    </div>
  );
}
