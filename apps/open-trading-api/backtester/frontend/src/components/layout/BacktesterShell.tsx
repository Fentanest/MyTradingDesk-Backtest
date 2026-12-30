"use client";

/**
 * Unified Backtester shell:
 * - Zero cross-product links to WTS (complete product separation).
 * - Collapsible left sidebar (« / ») with FinTrack vertical strategy tree
 *   (select, duplicate, delete with confirm modal, + 새 전략 / 템플릿).
 * - Preserves tokenless HttpOnly ops session modal and neutral bad-row badge.
 */

import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import {
  BarChart3,
  Copy,
  LayoutGrid,
  ListPlus,
  Moon,
  Play,
  Plus,
  Sparkles,
  Sun,
  Trash2,
} from "@/generated/frontend-shared/ui/icons";
import { getBadRowSummary } from "@/lib/api/provider-bad-rows";
import { ensureOpsSession, registerOpsPasswordPrompt, submitOpsPassword } from "@/lib/api/ops-session";
import { deleteStrategyYaml, getStrategyYaml, listStrategies, saveStrategyYaml } from "@/lib/api/strategies";
import { listTemplates } from "@/lib/api/files";
import { formatMobileBadgeCount } from "@/lib/mobile-nav-badge";
import { useDsTheme } from "@/generated/frontend-shared/hooks/use-ds-theme";
import { useFocusTrap } from "@/generated/frontend-shared/hooks/use-focus-trap";
import { buildYamlString, cloneStrategyWithNewId, parseYamlToBuilderState } from "@/generated/frontend-shared/strategy-editor/flow-model";
import { humanizeServerValidationError } from "@/generated/frontend-shared/strategy/yamlNormalization";
import { useWorkbenchSync, workbenchStore } from "@/lib/strategy-editor/workbench-store";
import "./shell-redesign.css";

function isStrategyValidationErrorLike(err: unknown, raw: string): boolean {
  const markLine = (err as { mark?: { line?: unknown } } | null)?.mark?.line;
  if (typeof markLine === "number" && Number.isInteger(markLine) && markLine >= 0) return true;
  return /^(?:[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+(?:\s*:|$)|metadata\.name\s+is\s+required\b|at\s+least\s+one\s+of\s+strategy\.entry\b|edge\s+\S+\s+references\s+unknown\b|strategy\.\S+\s+(?:references\s+unknown|is\s+required|is\s+invalid|must\s+be)\b|duplicate\s+(?:graph|state|param)\b|indicator\.id\s+is\s+required\b)/.test(
    raw,
  );
}

const SIDEBAR_GROUPS = [
  {
    label: "만들고 검증하기",
    items: [
      { href: "/backtest", label: "백테스트 · 전략", icon: Play },
    ],
  },
  {
    label: "데이터",
    items: [
      { href: "/collection-targets", label: "내 수집 종목", icon: ListPlus },
      { href: "/markets/candle-store", label: "데이터 상태", icon: BarChart3 },
    ],
  },
] as const;

const MOBILE_NAV_ITEMS = [
  { href: "/backtest?tab=design", match: "/backtest:design", label: "전략", icon: Sparkles },
  { href: "/backtest?tab=results", match: "/backtest:results", label: "백테스트", icon: Play },
  { href: "/collection-targets", match: "/collection-targets", label: "종목", icon: ListPlus },
  { href: "/markets/candle-store", match: "/markets/candle-store", label: "데이터", icon: BarChart3 },
] as const;

export function BacktesterShell({ children }: { children: ReactNode }) {
  const [theme, toggleTheme] = useDsTheme();
  const pathname = usePathname() ?? "";
  const router = useRouter();
  const sync = useWorkbenchSync();

  const reimportPage = pathname.endsWith("/markets/candle-reimport");
  const candlePage = pathname.endsWith("/markets/candle-store");
  const targetsPage = pathname.endsWith("/collection-targets");
  const badRowsPage = pathname.endsWith("/provider-bad-rows");
  const onBacktestPage = !targetsPage && !candlePage && !badRowsPage && !reimportPage;

  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [templatesOpen, setTemplatesOpen] = useState(false);
  const [userStrategies, setUserStrategies] = useState<{ id: string; name: string }[]>([]);
  const [templateItems, setTemplateItems] = useState<{ id: string; name: string }[]>([]);
  const templateItemsRef = useRef<{ id: string; name: string }[]>([]);
  templateItemsRef.current = templateItems;
  const [deleteTarget, setDeleteTarget] = useState<{ id: string; name: string } | null>(null);
  const [treeBusyId, setTreeBusyId] = useState<string | null>(null);
  const [treeError, setTreeError] = useState<string | null>(null);

  const [unhandled, setUnhandled] = useState<number | undefined>();
  const activeItemRef = useRef<HTMLAnchorElement | null>(null);
  const deleteDialogRef = useRef<HTMLDialogElement>(null);
  const [passwordOpen, setPasswordOpen] = useState(false);
  const [password, setPassword] = useState("");
  const [passwordError, setPasswordError] = useState("");
  const [passwordBusy, setPasswordBusy] = useState(false);
  const passwordResolve = useRef<((ok: boolean) => void) | null>(null);

  const loadStrategyTree = useCallback(async () => {
    const [sSettled, tSettled] = await Promise.allSettled([
      listStrategies(),
      listTemplates(),
    ]);
    const errors: string[] = [];
    const templates = tSettled.status === "fulfilled"
      ? (tSettled.value.data ?? []).map((t) => ({ id: t.id, name: t.name }))
      : null;
    if (tSettled.status === "rejected") {
      errors.push("기본 템플릿 목록을 불러오지 못했습니다.");
    }
    const mineRaw = sSettled.status === "fulfilled" ? (sSettled.value.data ?? []) : null;
    if (sSettled.status === "rejected") {
      errors.push("내 전략 목록을 불러오지 못했습니다.");
    }
    if (templates !== null) {
      setTemplateItems(templates);
    }
    if (mineRaw !== null) {
      const tplIds = new Set((templates ?? templateItemsRef.current).map((t) => t.id));
      const mine = mineRaw
        .filter((s) => !tplIds.has(s.id))
        .map((s) => ({ id: s.id, name: s.name }))
        .sort((a, b) => a.name.localeCompare(b.name, "ko"));
      setUserStrategies(mine);
    }
    setTreeError(errors.length > 0 ? errors.join(" ") : null);
  }, []);

  useEffect(() => {
    void loadStrategyTree();
  }, [loadStrategyTree, sync.strategiesRefreshKey]);

  useEffect(() => {
    const dlg = deleteDialogRef.current;
    if (!dlg) return;
    if (deleteTarget && !dlg.open) dlg.showModal();
    else if (!deleteTarget && dlg.open) dlg.close();
  }, [deleteTarget]);

  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const load = async () => {
      if (document.visibilityState === "visible") {
        try {
          const [kr, us] = await Promise.all([
            getBadRowSummary({ market: "kr" }),
            getBadRowSummary({ market: "us" }),
          ]);
          if (active) setUnhandled(kr.old_unhandled_count + us.old_unhandled_count);
        } catch {
          if (active) setUnhandled(undefined);
        }
      }
      if (active) timer = setTimeout(load, 60000);
    };
    void load();
    return () => { active = false; clearTimeout(timer); };
  }, []);

  useEffect(() => {
    void ensureOpsSession().catch(() => undefined);
    const unregister = registerOpsPasswordPrompt(() => new Promise<boolean>((resolve) => {
      passwordResolve.current = resolve;
      setPassword("");
      setPasswordError("");
      setPasswordOpen(true);
    }));
    return () => {
      unregister();
      passwordResolve.current?.(false);
      passwordResolve.current = null;
    };
  }, []);

  const activeHref = targetsPage ? "/collection-targets"
    : (candlePage || badRowsPage || reimportPage) ? "/markets/candle-store"
    : "/backtest";
  const title = targetsPage ? "내 수집 종목"
    : (candlePage || badRowsPage || reimportPage) ? "데이터 상태"
    : "백테스트 · 전략";

  useEffect(() => {
    activeItemRef.current?.scrollIntoView({ inline: "nearest", block: "nearest" });
  }, [activeHref]);

  const handleSelectStrategy = (id: string) => {
    workbenchStore.selectStrategy(id);
    if (!onBacktestPage) router.push(`/backtest?tab=design&id=${encodeURIComponent(id)}`);
  };

  const handleNewStrategy = () => {
    workbenchStore.requestNewStrategy();
    if (!onBacktestPage) router.push("/backtest?tab=design");
  };

  const handleDuplicateFromTree = async (id: string) => {
    setTreeBusyId(id);
    setTreeError(null);
    try {
      const loaded = await getStrategyYaml(id);
      const parsed = parseYamlToBuilderState(loaded.data.yaml);
      if (parsed.validationErrors.length > 0) {
        const firstErr = parsed.validationErrors[0].trim();
        const msg =
          /[가-힣]/.test(firstErr) || !isStrategyValidationErrorLike(null, firstErr)
            ? firstErr
            : humanizeServerValidationError(firstErr);
        setTreeError(`전략을 복제할 수 없습니다: ${msg}`);
        return;
      }
      const allIds = [...userStrategies.map((s) => s.id), ...templateItems.map((t) => t.id)];
      const cloned = cloneStrategyWithNewId(parsed.state, allIds);
      const saved = await saveStrategyYaml(cloned.metadata.id, buildYamlString(cloned), null);
      await loadStrategyTree();
      workbenchStore.notifyStrategiesChanged();
      handleSelectStrategy(saved.data.id);
    } catch (err) {
      if (err instanceof Error && err.message) {
        const raw = err.message.trim();
        const msg =
          /[가-힣]/.test(raw) || !isStrategyValidationErrorLike(err, raw)
            ? raw
            : humanizeServerValidationError(err);
        setTreeError(`복제 실패: ${msg}`);
      } else {
        setTreeError("전략을 복제하지 못했습니다.");
      }
    } finally {
      setTreeBusyId(null);
    }
  };

  const handleConfirmDeleteFromTree = async () => {
    if (!deleteTarget) return;
    const targetId = deleteTarget.id;
    const targetName = deleteTarget.name;
    setTreeBusyId(targetId);
    setTreeError(null);
    workbenchStore.notifyStrategyDeleteStarted(targetId, targetName);
    try {
      const loaded = await getStrategyYaml(targetId);
      await deleteStrategyYaml(targetId, loaded.data.source_sha256);
      if (typeof window !== "undefined") {
        const url = new URL(window.location.href);
        if (url.searchParams.get("id") === targetId) {
          url.searchParams.delete("id");
          window.history.replaceState(null, "", `${url.pathname}${url.search}${url.hash}`);
        }
      }
      setDeleteTarget(null);
      await loadStrategyTree();
      workbenchStore.notifyStrategyDeleted(targetId, targetName);
    } catch (err) {
      workbenchStore.notifyStrategyDeleteFailed(targetId, targetName);
      setTreeError(err instanceof Error && err.message ? `삭제 실패: ${err.message}` : "전략을 삭제하지 못했습니다.");
      setDeleteTarget(null);
    } finally {
      setTreeBusyId(null);
    }
  };

  async function submitPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (passwordBusy) return;
    setPasswordBusy(true);
    setPasswordError("");
    try {
      await submitOpsPassword(password);
      setPasswordOpen(false);
      setPassword("");
      passwordResolve.current?.(true);
      passwordResolve.current = null;
    } catch (cause) {
      setPasswordError(cause instanceof Error && cause.message ? cause.message : "관리 비밀번호를 확인하지 못했습니다. 다시 시도해 주세요.");
    } finally {
      setPasswordBusy(false);
    }
  }

  function cancelPassword() {
    if (passwordBusy) return;
    setPasswordOpen(false);
    setPassword("");
    setPasswordError("");
    passwordResolve.current?.(false);
    passwordResolve.current = null;
  }

  const passwordFormRef = useFocusTrap<HTMLFormElement>(passwordOpen, cancelPassword, undefined, {
    closeOnEscape: !passwordBusy,
    lockBodyScroll: true,
  });

  const mutedCountBadge = (className: string) =>
    unhandled ? (
      <span className={`ds-badge ds-badge--muted ${className}`.trim()} aria-label={`미처리 ${unhandled}건`}>
        {formatMobileBadgeCount(unhandled)}
      </span>
    ) : null;

  return (
    <div className="ds-root ds-global-frame" data-theme={theme} data-market="kr">
      <div className="ds-global-content">
        <div className={`ds-root ds-shell ds-backtester-shell mr-shell-frame${sidebarCollapsed ? " is-sidebar-collapsed" : ""}`}>
          <aside
            className={`ds-sidebar ds-backtester-sidebar${sidebarCollapsed ? " is-collapsed" : ""}`}
            aria-label="백테스터 탐색"
          >
            <div className="mr-shell-brand-row">
              <Link href="/backtest" className="ds-sidebar-brand">
                <LayoutGrid className="ds-icon ds-icon--md ds-primary-icon" />
                {!sidebarCollapsed && <span>MTD Backtest</span>}
              </Link>
              <button
                type="button"
                className="ds-icon-btn mr-shell-collapse-btn"
                aria-label={sidebarCollapsed ? "사이드바 펼치기" : "사이드바 접기"}
                title={sidebarCollapsed ? "사이드바 펼치기" : "사이드바 접기"}
                onClick={() => setSidebarCollapsed((v) => !v)}
              >
                {sidebarCollapsed ? "»" : "«"}
              </button>
            </div>

            {SIDEBAR_GROUPS.map((group) => (
              <div key={group.label} className="mr-shell-nav-group">
                {!sidebarCollapsed && <div className="ds-sidebar-group">{group.label}</div>}
                {group.items.map((item) => {
                  const active = item.href === activeHref;
                  return (
                    <div key={item.href}>
                      <Link
                        href={item.href}
                        className={`ds-nav-row ${active ? "ds-nav-row--active" : ""}`}
                        aria-current={active ? "page" : undefined}
                        title={sidebarCollapsed ? item.label : undefined}
                      >
                        <item.icon className="ds-icon ds-icon--md" />
                        {!sidebarCollapsed && <span className="mr-shell-nav-label">{item.label}</span>}
                        {!sidebarCollapsed && item.href === "/markets/candle-store" ? mutedCountBadge("mr-shell-nav-badge") : null}
                      </Link>

                      {!sidebarCollapsed && item.href === "/backtest" && (
                        <div className="mr-strategy-tree" aria-label="내 전략 트리">
                          {treeError && (
                            <div role="alert" style={{ padding: "6px 8px", fontSize: 11, color: "var(--ds-danger)", display: "flex", flexDirection: "column", gap: 4 }}>
                              <span>{treeError}</span>
                              <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => void loadStrategyTree()}>
                                다시 시도
                              </button>
                            </div>
                          )}
                          <div className="mr-tree-section-label">내 전략 ({userStrategies.length})</div>
                          {userStrategies.map((st, idx) => {
                            const isLast = idx === userStrategies.length - 1;
                            const isSelected = sync.activeStrategyId === st.id;
                            return (
                              <div
                                key={st.id}
                                className={`mr-tree-row${isSelected ? " is-selected" : ""}`}
                              >
                                <span className="mr-tree-branch" aria-hidden="true">{isLast ? "└─" : "├─"}</span>
                                <button
                                  type="button"
                                  className="mr-tree-select"
                                  onClick={() => handleSelectStrategy(st.id)}
                                  title={st.name}
                                >
                                  {st.name}
                                </button>
                                <span className="mr-tree-actions">
                                  <button
                                    type="button"
                                    className="mr-tree-icon-btn"
                                    aria-label={`${st.name} 복제`}
                                    disabled={treeBusyId === st.id}
                                    onClick={() => void handleDuplicateFromTree(st.id)}
                                  >
                                    <Copy className="ds-icon ds-icon--sm" size={12} />
                                  </button>
                                  <button
                                    type="button"
                                    className="mr-tree-icon-btn mr-tree-icon-btn--danger"
                                    aria-label={`${st.name} 삭제`}
                                    disabled={treeBusyId === st.id}
                                    onClick={() => setDeleteTarget(st)}
                                  >
                                    <Trash2 className="ds-icon ds-icon--sm" size={12} />
                                  </button>
                                </span>
                              </div>
                            );
                          })}
                          <button
                            type="button"
                            className="mr-tree-new-btn"
                            onClick={handleNewStrategy}
                          >
                            <Plus className="ds-icon ds-icon--sm" size={12} /> 새 전략 / 템플릿
                          </button>

                          {templateItems.length > 0 && (
                            <div className="mr-tree-templates">
                              <button
                                type="button"
                                className="mr-tree-section-toggle"
                                aria-expanded={templatesOpen}
                                onClick={() => setTemplatesOpen((v) => !v)}
                              >
                                <span>{templatesOpen ? "▾" : "▸"} 기본 템플릿 ({templateItems.length})</span>
                              </button>
                              {templatesOpen && templateItems.map((tpl, idx) => (
                                <div key={tpl.id} className="mr-tree-row">
                                  <span className="mr-tree-branch" aria-hidden="true">
                                    {idx === templateItems.length - 1 ? "└─" : "├─"}
                                  </span>
                                  <button
                                    type="button"
                                    className="mr-tree-select"
                                    onClick={() => handleSelectStrategy(tpl.id)}
                                    title={tpl.name}
                                  >
                                    {tpl.name}
                                  </button>
                                </div>
                              ))}
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            ))}
          </aside>

          <div className="ds-main">
            <header className="ds-topbar ds-backtester-topbar">
              <div className="ds-backtester-mobile-brand">
                <LayoutGrid className="ds-icon ds-icon--md ds-primary-icon" />
                <strong>MTD Backtest</strong>
              </div>
              <span className="ds-topbar-title">{title}</span>
              <div className="ds-topbar-spacer" />
              <button
                className="ds-icon-btn"
                onClick={toggleTheme}
                aria-label="테마 전환"
              >
                {theme === "light" ? (
                  <Moon className="ds-icon ds-icon--sm" />
                ) : (
                  <Sun className="ds-icon ds-icon--sm" />
                )}
              </button>
            </header>

            <main className="ds-backtester-main">
              {children}
              <footer className="mr-shell-disclaimer ds-backtester-footer--inline">
                투자에는 원금 손실 위험이 있으며 과거 성과는 미래 성과를 보장하지
                않습니다.
              </footer>
            </main>
          </div>

          <nav className="ds-backtester-mobile-nav ds-m-nav" aria-label="모바일 주요 탐색">
            {MOBILE_NAV_ITEMS.map((item) => {
              const isDesignItem = item.match === "/backtest:design";
              const isResultsItem = item.match === "/backtest:results";
              const active = onBacktestPage
                ? (isDesignItem ? sync.activeTab === "design" : isResultsItem ? sync.activeTab !== "design" : false)
                : item.href === activeHref;
              return (
                <Link
                  key={item.href}
                  href={item.href}
                  ref={active ? activeItemRef : undefined}
                  className={`ds-backtester-mobile-nav-item ds-m-nav-item${active ? " is-active" : ""}`}
                  aria-current={active ? "page" : undefined}
                  onClick={(event) => {
                    if (!onBacktestPage) return;
                    if (isDesignItem) {
                      event.preventDefault();
                      workbenchStore.requestTab("design");
                    } else if (isResultsItem) {
                      event.preventDefault();
                      workbenchStore.requestTab("results");
                    }
                  }}
                >
                  <span className="ds-backtester-mobile-nav-icon">
                    <item.icon className="ds-icon ds-icon--md" />
                    {item.href === "/markets/candle-store" && (unhandled ?? 0) > 0
                      ? <span className="ds-badge ds-badge--muted ds-backtester-mobile-nav-badge" aria-label={`미처리 ${unhandled}건`}>{formatMobileBadgeCount(unhandled ?? 0)}</span>
                      : null}
                  </span>
                  <span>{item.label}</span>
                </Link>
              );
            })}
          </nav>
        </div>
      </div>

      <dialog ref={deleteDialogRef} className="sfe-dialog" style={{ width: "min(420px, calc(100vw - 32px))" }} onClose={() => setDeleteTarget(null)}>
        <div className="sfe-dialog-body">
          <h2 style={{ margin: 0, fontSize: 16 }}>전략 삭제 확인</h2>
          <p style={{ margin: 0, fontSize: 13, color: "var(--ds-ink-secondary)" }}>
            <strong>{deleteTarget?.name}</strong> 전략을 삭제할까요? 삭제 직전 버전은 서버 이력에 보관됩니다.
          </p>
          <div className="sfe-composer-row" style={{ justifyContent: "flex-end" }}>
            <button type="button" className="ds-btn ds-btn--secondary ds-btn--sm" onClick={() => setDeleteTarget(null)}>취소</button>
            <button type="button" className="ds-btn ds-btn--danger ds-btn--sm" disabled={Boolean(treeBusyId)} onClick={() => void handleConfirmDeleteFromTree()}>삭제</button>
          </div>
        </div>
      </dialog>

      {passwordOpen ? (
        <div className="mr-session-modal-layer">
          <form
            ref={passwordFormRef}
            className="ds-card mr-session-modal"
            role="dialog"
            aria-modal="true"
            aria-label="관리 비밀번호 입력"
            onSubmit={(event) => void submitPassword(event)}
          >
            <h2 className="mr-session-modal-title">관리 비밀번호 입력</h2>
            <p className="mr-session-modal-note">
              이 서버는 관리 비밀번호로 보호되어 있습니다. 한 번 확인하면 이 브라우저 세션 동안 데이터 설정과 재수집을 계속 사용할 수 있습니다.
            </p>
            <label className="ds-stack">관리 비밀번호
              <input
                className="ds-input"
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                autoFocus
                disabled={passwordBusy}
              />
            </label>
            {passwordError ? <p role="alert" className="ds-negative">{passwordError}</p> : null}
            <div className="mr-modal-actions">
              <button type="submit" className="ds-btn ds-btn--primary" disabled={passwordBusy || password.length === 0}>
                {passwordBusy ? "확인 중…" : "확인"}
              </button>
              <button type="button" className="ds-btn ds-btn--secondary" disabled={passwordBusy} onClick={cancelPassword}>
                취소
              </button>
            </div>
          </form>
        </div>
      ) : null}
    </div>
  );
}
