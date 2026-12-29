import type { ReactNode } from "react";
import type { BuilderState } from "../strategy/builder-types";
import type { CanonicalStrategyTimeframe } from "../strategy/strategy-timeframes";

export interface StrategyListItem {
  id: string;
  name: string;
  description?: string;
  category?: string;
  builder_mode?: string;
  strategy_version?: number;
}

export interface StrategyTemplateItem {
  id: string;
  name: string;
  description?: string;
  category?: string;
  tags?: string[];
  recommended_timeframe?: string;
}

export interface StrategyYamlArtifact {
  id: string;
  storage_id?: string;
  name: string;
  yaml: string;
  source_sha256: string;
  readonly: boolean;
  template: boolean;
  builder_mode?: string;
}

export interface StrategyVersionMeta {
  version_id: string;
  saved_at: string;
  sha256: string;
  size_bytes: number;
}

export interface StrategyValidationSummary {
  valid: boolean;
  message: string;
  errors: string[];
  warnings: string[];
}

export interface ActiveStrategyContext {
  id: string | null;
  artifactId: string | null;
  persisted: boolean;
  sessionKey: number;
  name: string;
  yaml: string;
  state: BuilderState;
  dirty: boolean;
  readonly: boolean;
  template: boolean;
  sourceSha256: string | null;
  effectiveTimeframe: CanonicalStrategyTimeframe;
  intentSummary: string;
  validation: StrategyValidationSummary | null;
  buildError?: string | null;
}

export interface StrategyEditorApiAdapter {
  listStrategies: () => Promise<StrategyListItem[]>;
  listTemplates: () => Promise<StrategyTemplateItem[]>;
  getStrategyYaml: (id: string) => Promise<StrategyYamlArtifact>;
  getTemplateYaml: (id: string) => Promise<{ id: string; name: string; yaml: string }>;
  saveStrategyYaml: (id: string, yaml: string, expectedSha256?: string | null) => Promise<StrategyYamlArtifact>;
  deleteStrategyYaml: (id: string, expectedSha256?: string | null) => Promise<void>;
  validateYaml: (yaml: string, signal?: AbortSignal) => Promise<StrategyValidationSummary>;
  listVersions?: (id: string) => Promise<StrategyVersionMeta[]>;
  getVersionYaml?: (id: string, versionId: string) => Promise<string>;
  restoreVersion?: (id: string, versionId: string, expectedSha256: string | null) => Promise<StrategyYamlArtifact>;
}

export type SignalPreviewDockLayout = "top" | "right" | "collapsed";

export interface SignalPreviewSlotContext {
  yaml: string;
  state: BuilderState;
  canPreview: boolean;
  effectiveTimeframe: CanonicalStrategyTimeframe;
  dockLayout: SignalPreviewDockLayout;
  onChangeDockLayout: (next: SignalPreviewDockLayout) => void;
}

export interface StrategyFlowEditorProps {
  productMode: "backtest" | "wts";
  defaultShowLiveOptions: boolean;
  api: StrategyEditorApiAdapter;
  /** Optional live buy/sell signal preview dock (provided in Backtest, omitted in WTS). */
  renderSignalPreview?: (ctx: SignalPreviewSlotContext) => ReactNode;
  /** Controlled selection trigger from host sidebar tree (e.g. BacktesterShell). */
  selectedStrategyId?: string | null;
  /** Counter bumped on each sidebar click so re-selecting the same ID still reloads. */
  selectionRequestKey?: number;
  /** Event pushed when host sidebar deletes a strategy so editor closes it cleanly. */
  deletedStrategyEvent?: {
    id: string;
    key: number;
    name?: string;
    phase?: "started" | "completed" | "failed";
  } | null;
  /** Counter bumped when host requests opening "+ 새 전략 / 템플릿". */
  newStrategyRequestKey?: number;
  /** Called after a newStrategyRequestKey has been consumed so remounts do not replay it. */
  onNewStrategyRequestHandled?: (key: number) => void;
  /** Called after a non-"started" deletedStrategyEvent has been handled or skipped on mount. */
  onDeletedStrategyEventHandled?: (key: number) => void;
  /** Optional callback fired whenever active YAML/state/dirty changes. */
  onActiveStrategyChange?: (ctx: ActiveStrategyContext) => void;
  /** Optional callback fired after save / duplicate / delete mutations so host tree refreshes. */
  onStrategiesMutated?: (event: { kind: "saved" | "deleted" | "duplicated"; id: string }) => void;
  /** Optional legacy WTS workspace custom-strategies section rendered beneath the flow. */
  legacyCustomStrategiesSlot?: ReactNode;
  /** External initial YAML to open (e.g. from legacy migration or handoff). */
  externalOpenRequest?: { key: number; yaml: string; notice?: string; asNewCopy?: boolean; preserveClean?: boolean } | null;
  /** Atomic host-driven strategy/inline open request with dirty-confirmation settlement callback. */
  strategyOpenRequest?: {
    key: number;
    kind: "saved" | "inline";
    strategyId?: string;
    yaml?: string;
    notice?: string;
    asNewCopy?: boolean;
    preserveClean?: boolean;
    onSettled?: (
      outcome: "applied" | "cancelled" | "failed",
      loadedYaml?: string,
      errorMessage?: string,
      loadedArtifact?: { id: string; name: string; template: boolean; readonly: boolean } | null,
    ) => void;
  } | null;
  /** Optional extra action buttons rendered at the right of the editor toolbar (e.g. Run Backtest). */
  extraToolbarActions?: ReactNode;
}
