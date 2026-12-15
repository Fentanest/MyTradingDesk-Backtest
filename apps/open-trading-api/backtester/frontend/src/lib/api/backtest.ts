/**
 * 백테스트 API
 */

import { apiGet, apiGetBlob, apiPost } from "./client";
import type {
  BacktestJobStatus,
  BacktestRequest,
  CustomBacktestRequest,
  BacktestResponse,
  BacktestCancelResponse,
  BacktestComparisonResponse,
} from "@/types";

/**
 * 백테스트 실행 (Preset 전략)
 */
export async function runBacktest(request: BacktestRequest): Promise<BacktestResponse> {
  return apiPost("/api/backtest/run", request);
}

/**
 * 커스텀 전략 백테스트 실행 (YAML)
 */
export async function runCustomBacktest(
  yamlContent: string,
  symbols: string[],
  startDate: string,
  endDate: string,
  interval: string,
  initialCapital: number,
  commissionRate?: number,
  taxRate?: number,
  slippage?: number,
  venue?: string,
  market?: BacktestRequest["market"],
  session?: BacktestRequest["session"],
  research?: Pick<BacktestRequest, "oos_fraction" | "bootstrap_samples" | "validation_seed" | "ruin_fraction" | "max_volume_participation_pct" | "broker" | "benchmark_target" | "membership_mode" | "fill_model" | "portfolio_allocation" | "rebalance_every_bars" | "dynamic_universe" | "param_overrides" | "parameter_grid" | "optimization_objective" | "walk_forward" | "max_grid_candidates" | "max_grid_parallelism">
): Promise<BacktestResponse> {
  const request: CustomBacktestRequest = {
    yaml_content: yamlContent,
    symbols,
    start_date: startDate,
    end_date: endDate,
    interval,
    venue,
    market,
    session,
    initial_capital: initialCapital,
    commission_rate: commissionRate,
    tax_rate: taxRate,
    slippage,
    ...research,
  };
  return runBacktest(request);
}

/**
 * 저장된 백테스트 작업 목록 조회
 */
export async function listBacktestJobs(
  _limit?: number,
  opts?: { signal?: AbortSignal },
): Promise<{ success: boolean; data: BacktestJobStatus[] }> {
  return apiGet("/api/backtest/jobs", { signal: opts?.signal });
}

/**
 * 백테스트 작업 상태 조회
 */
export async function getBacktestJobStatus(
  jobId: string,
  opts?: { signal?: AbortSignal },
): Promise<{ success: boolean; data?: BacktestJobStatus; message?: string }> {
  return apiGet(`/api/backtest/${encodeURIComponent(jobId)}/status`, { signal: opts?.signal });
}

/**
 * 백테스트 작업 결과 조회
 */
export async function getBacktestJobResult(
  jobId: string,
  opts?: { signal?: AbortSignal },
): Promise<BacktestResponse> {
  return apiGet(`/api/backtest/${encodeURIComponent(jobId)}/result`, { signal: opts?.signal });
}

/**
 * 실행 중(pending/running)인 백테스트 취소. 완료·실패·기취소 작업은 서버가 409 로 거절하고
 * 이력은 그대로 남는다(오류는 ApiError 로 전달된다).
 */
export async function cancelBacktestJob(jobId: string): Promise<BacktestCancelResponse> {
  return apiPost(`/api/backtest/${encodeURIComponent(jobId)}/cancel`);
}

function abortError(): Error {
  return new DOMException("백테스트 대기가 취소되었습니다.", "AbortError");
}

function abortableSleep(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(abortError());
    const onAbort = () => { clearTimeout(timer); reject(abortError()); };
    const timer = setTimeout(() => { signal?.removeEventListener("abort", onAbort); resolve(); }, ms);
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

export async function waitForBacktestJobResult(
  jobId: string,
  options?: {
    pollIntervalMs?: number;
    timeoutMs?: number;
    onStatus?: (status: BacktestJobStatus) => void;
    signal?: AbortSignal;
  }
): Promise<BacktestResponse> {
  const pollIntervalMs = options?.pollIntervalMs ?? 2000;
  const timeoutMs = options?.timeoutMs ?? 10 * 60 * 1000;
  const signal = options?.signal;
  const startedAt = Date.now();

  while (Date.now() - startedAt < timeoutMs) {
    if (signal?.aborted) throw abortError();
    const status = await getBacktestJobStatus(jobId, { signal });
    if (!status.success || !status.data) {
      throw new Error(status.message || "백테스트 상태를 확인할 수 없습니다.");
    }

    options?.onStatus?.(status.data);

    if (status.data.state === "completed") {
      return getBacktestJobResult(jobId, { signal });
    }

    if (status.data.state === "cancelled") {
      return { success: false, job_id: jobId, status: "cancelled", message: "백테스트가 취소되었습니다." };
    }

    if (status.data.state === "failed") {
      throw new Error(status.data.error || status.message || "백테스트가 실패했습니다.");
    }

    await abortableSleep(pollIntervalMs, signal);
  }

  throw new Error("백테스트 결과 대기 시간이 초과되었습니다.");
}

export async function compareBacktests(
  leftJobId: string,
  rightJobId: string,
): Promise<BacktestComparisonResponse> {
  return apiPost("/api/backtest/compare", {
    left_job_id: leftJobId,
    right_job_id: rightJobId,
  });
}

export async function downloadBacktestFactsheet(jobId: string): Promise<Blob> {
  return apiGetBlob(
    `/api/backtest/${encodeURIComponent(jobId)}/factsheet.pdf`,
  );
}

export async function checkBacktest(request: BacktestRequest, signal?: AbortSignal): Promise<import("@/types/file").StrategyCheckResult> {
  const response = await apiPost<{ data: import("@/types/file").StrategyCheckResult }>("/api/backtest/check", request, { signal });
  const result = response?.data;
  const hasErrorShape = (error?: import("@/types/file").StrategyCheckError) =>
    error == null || [error.code, error.path, error.message].every(value => typeof value === "string");
  if (!result || typeof result.source_hash !== "string" || typeof result.context_hash !== "string" ||
      (result.document !== null && typeof result.document?.valid !== "boolean") ||
      (result.execution !== null && (!["supported", "unsupported", "needs_context", "unavailable"].includes(result.execution?.status) ||
        !["rust", "lean"].includes(result.execution?.target))) ||
      !hasErrorShape(result.document?.first_error) || !hasErrorShape(result.execution?.first_error)) {
    throw new Error("사전 점검 응답 형식이 올바르지 않습니다.");
  }
  return result;
}
