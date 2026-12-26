"use client";

import { useEffect, useRef, useState } from "react";
import { ApiError } from "@/lib/api/client";
import { safeRandomUUID } from "@/lib/safe-crypto";
import {
  changeTargets,
  getStoredData,
  getTargetProgress,
  getTargets,
  getTrash,
  type Action,
  type BatchResult,
  type DataPage,
  type Market,
  type MinutePolicyChange,
  type TargetView,
  type TrashPage,
} from "@/lib/api/collection-targets";
import { formatOperatorError, operatorErrorDetail } from "@/lib/api/system-status";
import { withObjectParticle } from "./markets-format";

export type CollectionTab = "targets" | "data";
export type UiError = { message: string; detail: string };
export type ToastPayload = { message: string; actionLabel?: string; onAction?: () => Promise<boolean> | boolean | void };
export type PartialBatch = { kind: Action["kind"]; requested: string[]; result: BatchResult };
export type UncertainRequest = { action: Action; key: string };
export type BatchProgress = { total: number; done: number };
export type ExcludeGuideState = { codes: string[]; label?: string };
export type MutationOutcome = {
  ok: boolean;
  next?: BatchResult | TargetView;
  cause?: unknown;
  partial?: boolean;
  unsupported?: boolean;
  conflict?: boolean;
};

type MutateOptions = {
  toast?: ToastPayload | ((next: BatchResult | TargetView) => ToastPayload);
  excludeFallback?: boolean;
  policyConflict?: boolean;
  skipReload?: boolean;
  holdLock?: boolean;
};

const EXCLUDE_UNSUPPORTED_CODES = new Set([404, 405, 501]);

/** 서버가 아직 제외 API를 제공하지 않을 때만 안내 시트로 안전하게 폴백한다. */
export function isExcludeUnsupported(cause: unknown): boolean {
  return cause instanceof ApiError && EXCLUDE_UNSUPPORTED_CODES.has(cause.statusCode);
}

export function useCollectionTargets(market: Market, tab: CollectionTab) {
  const [targets, setTargets] = useState<TargetView | null>(null);
  const [progress, setProgress] = useState<TargetView["progress"]>();
  const [data, setData] = useState<DataPage | null>(null);
  const [trash, setTrash] = useState<TrashPage | null>(null);
  const [offset, setOffset] = useState(0);
  const [selected, setSelected] = useState<string[]>([]);
  const [periodDraft, setPeriodDraft] = useState<string[] | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<UiError | null>(null);
  const [toast, setToast] = useState<ToastPayload | null>(null);
  const [partial, setPartial] = useState<PartialBatch | null>(null);
  const [uncertain, setUncertain] = useState<UncertainRequest | null>(null);
  const [batchProgress, setBatchProgress] = useState<BatchProgress | null>(null);
  const [progressDelayed, setProgressDelayed] = useState(false);
  const [excludeGuide, setExcludeGuide] = useState<ExcludeGuideState | null>(null);
  const [revision, setRevision] = useState(0);
  const [trashOpen, setTrashOpen] = useState(false);
  const [trashOffset, setTrashOffset] = useState(0);
  const [trashLoading, setTrashLoading] = useState(false);
  const mutationLock = useRef(false);
  const mounted = useRef(true);

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  useEffect(() => {
    setData(null);
    setTrash(null);
    setOffset(0);
    setSelected([]);
    setError(null);
    setProgressDelayed(false);
  }, [tab]);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(null);
    setSelected([]);
    setProgressDelayed(false);
    void (async () => {
      try {
        const current = await getTargets(market);
        if (!active) return;
        setTargets(current);
        setPeriodDraft(null);
        if (tab === "targets") {
          try {
            const next = await getTargetProgress(market);
            if (active) setProgress(next.progress);
          } catch {
            // 진행률 실패는 전역 오류가 아니라 조용한 지연 표시로만 남긴다.
            if (active) setProgressDelayed(true);
          }
        } else {
          const next = await getStoredData(market, offset);
          if (active) setData(next);
        }
      } catch (cause) {
        if (active) setError({ message: formatOperatorError(cause), detail: operatorErrorDetail(cause) });
      } finally {
        if (active) setLoading(false);
      }
    })();
    return () => { active = false; };
  }, [market, tab, offset, revision]);

  // 진행률만 15초마다 다시 읽는다. 실패는 화면 오류가 아니라 조용한 지연 표시로만 남긴다.
  useEffect(() => {
    if (tab !== "targets" || loading || busy) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const schedule = () => {
      timer = setTimeout(async () => {
        try {
          const next = await getTargetProgress(market);
          if (active) { setProgress(next.progress); setProgressDelayed(false); }
        } catch {
          if (active) setProgressDelayed(true);
        }
        if (active) schedule();
      }, 15000);
    };
    schedule();
    return () => { active = false; clearTimeout(timer); };
  }, [market, tab, loading, busy]);

  useEffect(() => {
    if (!trashOpen) return;
    let active = true;
    setTrashLoading(true);
    void (async () => {
      try {
        const next = await getTrash(market, trashOffset);
        if (active) setTrash(next);
      } catch (cause) {
        if (active) setError({ message: formatOperatorError(cause), detail: operatorErrorDetail(cause) });
      } finally {
        if (active) setTrashLoading(false);
      }
    })();
    return () => { active = false; };
  }, [market, trashOpen, trashOffset, revision]);

  async function mutate(action: Action, retry?: UncertainRequest, options?: MutateOptions): Promise<MutationOutcome> {
    if (!options?.holdLock) {
      if (mutationLock.current || loading) return { ok: false };
      if (uncertain && !retry) return { ok: false };
      mutationLock.current = true;
      setBusy(true);
    }
    setError(null);
    if (!retry) {
      setToast(null);
      setUncertain(null);
    }
    let request: UncertainRequest | null = retry ?? null;
    try {
      request = retry ?? { action, key: `targets-${safeRandomUUID()}` };
      const next = await changeTargets(market, "", request.action, request.key);
      if (!mounted.current) return { ok: true, next };
      const isPartial = "partial" in next && next.partial;
      setProgress(undefined);
      setUncertain(null);
      if (isPartial) {
        setPartial({ kind: request.action.kind, requested: "codes" in request.action ? request.action.codes : [], result: next as BatchResult });
      } else {
        setPartial(null);
        const message = typeof options?.toast === "function" ? options.toast(next) : options?.toast;
        if (message) setToast(message);
      }
      setSelected([]);
      if (!options?.skipReload) setRevision(value => value + 1);
      return { ok: true, next, partial: isPartial };
    } catch (cause) {
      if (!mounted.current) return { ok: false, cause };
      if (options?.excludeFallback && isExcludeUnsupported(cause)) {
        return { ok: false, cause, unsupported: true };
      }
      if (options?.policyConflict && cause instanceof ApiError && cause.statusCode === 409) {
        setToast({ message: "다른 곳에서 설정이 바뀌었어요. 새로 불러왔습니다." });
        setRevision(value => value + 1);
        return { ok: false, cause, conflict: true };
      }
      setError({ message: formatOperatorError(cause), detail: operatorErrorDetail(cause) });
      if (request && (!(cause instanceof ApiError) || cause.statusCode >= 500)) setUncertain(request);
      return { ok: false, cause };
    } finally {
      if (!options?.holdLock) {
        mutationLock.current = false;
        if (mounted.current) setBusy(false);
      }
    }
  }

  function changeMode(mode: "all" | "list"): Promise<MutationOutcome> {
    return mutate({ kind: "mode", mode }, undefined, {
      toast: { message: mode === "list" ? "고른 종목만 받도록 바꿨어요." : "전 종목 자동으로 받도록 바꿨어요." },
    });
  }

  function addCodes(codes: string[], label?: string): Promise<MutationOutcome> {
    if (!codes.length) return Promise.resolve({ ok: false });
    const first = label ?? codes[0];
    const message = codes.length === 1
      ? `${withObjectParticle(first, "을", "를")} 추가했어요. 과거 봉을 받기 시작합니다.`
      : `${codes.length}종목을 추가했어요. 과거 봉을 받기 시작합니다.`;
    return mutate({ kind: "add", codes }, undefined, { toast: { message } });
  }

  async function removeSequential(codes: string[]): Promise<MutationOutcome> {
    if (mutationLock.current || loading) return { ok: false };
    if (uncertain) return { ok: false };
    mutationLock.current = true;
    setBusy(true);
    setError(null);
    setToast(null);
    setUncertain(null);
    setPartial(null);
    setBatchProgress({ total: codes.length, done: 0 });
    let done = 0;
    let failed: UncertainRequest | null = null;
    let partialResult: PartialBatch | null = null;
    try {
      for (let index = 0; index < codes.length; index += 1) {
        const action: Action = { kind: "remove", codes: [codes[index]] };
        const key = `targets-${safeRandomUUID()}`;
        try {
          const next = await changeTargets(market, "", action, key);
          if (!mounted.current) return { ok: false };
          if ("partial" in next && next.partial) {
            partialResult = { kind: action.kind, requested: action.codes, result: next };
            break;
          }
          done += 1;
          if (mounted.current) setBatchProgress({ total: codes.length, done });
        } catch (cause) {
          failed = { action, key };
          if (mounted.current) {
            setError({ message: formatOperatorError(cause), detail: operatorErrorDetail(cause) });
            if (!(cause instanceof ApiError) || cause.statusCode >= 500) setUncertain(failed);
          }
          break;
        }
      }
      if (!mounted.current) return { ok: false };
      if (partialResult) {
        setPartial(partialResult);
        setToast({ message: "일부 종목은 처리되지 않았어요." });
      } else if (!failed) {
        setToast({ message: `${codes.length}종목을 제외했어요. 저장된 봉은 그대로 있습니다.` });
      }
      setProgress(undefined);
      setSelected([]);
      if (done > 0) setRevision(value => value + 1);
      return { ok: !failed && !partialResult, partial: Boolean(partialResult) };
    } finally {
      mutationLock.current = false;
      if (mounted.current) {
        setBatchProgress(null);
        setBusy(false);
      }
    }
  }

  function removeCodes(codes: string[], label?: string): Promise<MutationOutcome> {
    if (codes.length !== 1) return removeSequential(codes);
    const first = label ?? codes[0];
    return mutate({ kind: "remove", codes }, undefined, {
      toast: {
        message: `${withObjectParticle(first, "을", "를")} 제외했어요. 저장된 봉은 그대로 있습니다.`,
        actionLabel: "되돌리기",
        onAction: () => addCodes(codes, label).then(outcome => outcome.ok),
      },
    });
  }

  function includeCode(code: string, label?: string, fromUndo = false): Promise<MutationOutcome> {
    const text = fromUndo
      ? `제외를 되돌려 ${withObjectParticle(label ?? code, "을", "를")} 다시 포함했어요.`
      : `${withObjectParticle(label ?? code, "을", "를")} 다시 포함했어요.`;
    return mutate({ kind: "include", codes: [code] }, undefined, { toast: { message: text } });
  }

  async function excludeCodes(codes: string[], label?: string): Promise<MutationOutcome> {
    if (!codes.length) return { ok: false };
    const first = label ?? codes[0];
    const message = codes.length === 1
      ? `${withObjectParticle(first, "을", "를")} 제외했어요. 저장된 봉은 그대로 있습니다.`
      : `${codes.length}종목을 제외했어요. 저장된 봉은 그대로 있습니다.`;
    const outcome = await mutate({ kind: "exclude", codes }, undefined, {
      excludeFallback: true,
      toast: {
        message,
        actionLabel: codes.length === 1 ? "되돌리기" : undefined,
        onAction: codes.length === 1 ? () => includeCode(codes[0], label, true).then(result => result.ok) : undefined,
      },
    });
    if (outcome.unsupported) {
      setExcludeGuide({ codes, label });
    }
    return outcome;
  }

  function setMinutePolicy(change: MinutePolicyChange): Promise<MutationOutcome> {
    if (!targets) return Promise.resolve({ ok: false });
    const version = targets.targets.version;
    const message = change.action === "set_default"
      ? (change.enabled ? "새로 받는 종목의 분봉 기본값을 분봉도 받기로 바꿨어요." : "새로 받는 종목의 분봉 기본값을 일봉만으로 바꿨어요.")
      : change.action === "bulk_all"
        ? (change.enabled ? "모든 종목을 분봉 받기로 바꿨어요." : "모든 종목을 일봉만으로 바꿨어요.")
        : change.action === "set_periods" ? "받을 분봉 주기를 저장했어요." : "분봉 설정을 저장했어요.";
    return mutate({ kind: "minute-policy", expected_version: Number.isSafeInteger(version) ? version : undefined, ...change }, undefined, {
      policyConflict: true,
      toast: { message },
    });
  }

  function trashCodes(codes: string[]): Promise<MutationOutcome> {
    return mutate({ kind: "trash", codes }, undefined, {
      toast: { message: codes.length === 1 ? "저장된 봉을 지웠어요." : `${codes.length}종목의 저장된 봉을 지웠어요.` },
    });
  }

  function restoreCode(code: string, label?: string): Promise<MutationOutcome> {
    return mutate({ kind: "restore", codes: [code] }, undefined, {
      toast: { message: `${withObjectParticle(label ?? code, "을", "를")} 저장된 봉을 복원했어요.` },
    });
  }

  async function confirmDraftSwitch(codes: string[]): Promise<{ ok: boolean }> {
    if (!codes.length) return { ok: false };
    if (mutationLock.current || loading || uncertain) return { ok: false };
    mutationLock.current = true;
    setBusy(true);
    const existingList = (targets?.targets.symbols ?? []).map(item => item.code);
    const existing = new Set(existingList);
    const desired = new Set(codes);
    const toAdd = codes.filter(code => !existing.has(code));
    const toRemove = existingList.filter(code => !desired.has(code));
    let listChanged = false;
    try {
      if (toAdd.length > 0) {
        const added = await mutate({ kind: "add", codes: toAdd }, undefined, { skipReload: true, holdLock: true });
        if (!added.ok) return { ok: false };
        if (added.partial) {
          if (mounted.current) {
            setToast({ message: "일부 종목만 추가되어 받는 범위는 전 종목 자동 그대로예요. 남은 종목을 다시 확인해 주세요." });
            setRevision(value => value + 1);
          }
          return { ok: false };
        }
        listChanged = true;
      }
      for (const code of toRemove) {
        const removed = await mutate({ kind: "remove", codes: [code] }, undefined, { skipReload: true, holdLock: true });
        if (!removed.ok) {
          if (listChanged && mounted.current) setRevision(value => value + 1);
          return { ok: false };
        }
        listChanged = true;
      }
      const switched = await mutate({ kind: "mode", mode: "list" }, undefined, {
        holdLock: true,
        toast: { message: `고른 ${codes.length}종목만 받도록 바꿨어요.` },
      });
      if (!switched.ok) {
        if (mounted.current) {
          if (listChanged) setRevision(value => value + 1);
          setToast({ message: "목록 변경은 반영됐지만 받는 범위는 전 종목 자동 그대로예요. 다시 시도해 주세요." });
        }
        return { ok: false };
      }
      return { ok: true };
    } finally {
      mutationLock.current = false;
      if (mounted.current) setBusy(false);
    }
  }

  function retryUncertain() {
    if (!uncertain) return;
    void mutate(uncertain.action, uncertain);
  }

  function reloadAfterUncertain() {
    setUncertain(null);
    setRevision(value => value + 1);
  }

  function retryPending() {
    if (!partial) return;
    const pending = partial.result.pending ?? [];
    if (!pending.length) return;
    const kind = partial.kind;
    if (kind === "add" || kind === "remove" || kind === "trash" || kind === "restore" || kind === "exclude" || kind === "include") {
      void mutate({ kind, codes: pending });
    }
  }

  function selectCode(code: string, checked: boolean) {
    setSelected(previous => checked ? [...new Set([...previous, code])] : previous.filter(item => item !== code));
  }

  function changePage(value: number) {
    setData(null);
    setOffset(value);
  }

  function toggleTrash() {
    setTrashOpen(value => !value);
  }

  function changeTrashOffset(value: number) {
    setTrash(null);
    setTrashOffset(value);
  }

  function refresh() {
    setRevision(value => value + 1);
  }

  return {
    targets,
    progress,
    data,
    trash,
    trashOpen,
    trashLoading,
    trashOffset,
    offset,
    selected,
    periodDraft,
    setPeriodDraft,
    loading,
    busy,
    error,
    toast,
    partial,
    uncertain,
    batchProgress,
    progressDelayed,
    excludeGuide,
    closeExcludeGuide: () => setExcludeGuide(null),
    clearToast: (target?: ToastPayload) => setToast(current => (!target || current === target ? null : current)),
    setTrashOpen,
    selectCode,
    changePage,
    toggleTrash,
    changeTrashOffset,
    refresh,
    changeMode,
    addCodes,
    removeCodes,
    excludeCodes,
    includeCode,
    setMinutePolicy,
    trashCodes,
    restoreCode,
    confirmDraftSwitch,
    retryUncertain,
    reloadAfterUncertain,
    retryPending,
    setExcludeGuide,
  };
}

export type CollectionTargetsState = ReturnType<typeof useCollectionTargets>;
