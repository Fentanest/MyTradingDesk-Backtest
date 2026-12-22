/** BT70-B5: 보류 항목 단건·일괄 재시도. 기존 N7-§9-R 단건 내구 계약(expected-coordinates 조회 →
 * 일회용 challenge → coordinate-retries POST)만 경유하며, 일괄은 좌표마다 독립 키로 순차 실행한다. */
import { safeRandomUUID } from "@/lib/safe-crypto";
import {
  coordinateRetryRef, getExpectedCoordinates, requestCoordinateRetry,
  type CoordinateRetry, type ExpectedCoordinatePage, type ExpectedCoordinateRow,
} from "./n7s9-lrh";
import { coordinateStateLabel } from "./ingestion-observability";
import { withOpsSession } from "./ops-session";
import { formatOperatorError, issueOperatorChallenge } from "./system-status";

export const MAX_BULK_RETRY = 20;

export type HeldRetryTarget = {
  row_id: string; owner: ExpectedCoordinatePage["owner"]; symbol: string; venue: string; timeframe: string; bucket_id: string; security_key?: string | null;
};
export type RetryItemOutcome = { rowId: string; status: "queued" | "skipped" | "failed" | "cancelled"; detail: string; retry?: CoordinateRetry };
export type BulkRetryProgress = { total: number; processed: number; queued: number; skipped: number; failed: number; cancelled: number; running: boolean };

export type RetryDeps = {
  getExpected: typeof getExpectedCoordinates;
  challenge: typeof issueOperatorChallenge;
  retry: typeof requestCoordinateRetry;
  newKey: () => string;
};
const defaultDeps: RetryDeps = {
  getExpected: getExpectedCoordinates, challenge: issueOperatorChallenge, retry: requestCoordinateRetry,
  newKey: () => `coordinate-retry-${safeRandomUUID()}`,
};

export function findMatchingExpectedRow(page: ExpectedCoordinatePage, target: HeldRetryTarget): ExpectedCoordinateRow | undefined {
  return page.rows.find(({ identity }) => identity.symbol === target.symbol && identity.venue === target.venue
    && identity.timeframe === target.timeframe && identity.bucket_id === target.bucket_id
    && (!target.security_key || (identity as Record<string, unknown>).security_key === target.security_key));
}

export async function retryHeldCoordinate(token: string = "", target: HeldRetryTarget, deps: Partial<RetryDeps> = {}, signal?: AbortSignal): Promise<RetryItemOutcome> {
  const d = { ...defaultDeps, ...deps };
  const rowId = target.row_id;
  try {
    return await withOpsSession(async () => {
      const page = await d.getExpected(target.owner, {
        symbol: target.symbol, venue: target.venue, timeframe: target.timeframe, bucket_id: target.bucket_id,
        ...(target.security_key ? { security_key: target.security_key } : {}),
      }, undefined, signal);
      const match = findMatchingExpectedRow(page, target);
      if (!match) return { rowId, status: "skipped", detail: "대응 수집 항목을 찾지 못했습니다." };
      if (!match.retry.supported || !match.retry.eligible || !match.retry.coordinate_revision) {
        return { rowId, status: "skipped", detail: coordinateStateLabel(match.retry.reason ?? "재시도 불가") };
      }
      const idempotencyKey = d.newKey();
      const challenge = await d.challenge(token, {
        operation_class: "ingestion_coordinate_retry",
        scope: { coordinate_ref: await coordinateRetryRef(match) },
        idempotency_key: idempotencyKey,
      });
      const receipt = await d.retry(token, {
        schema_version: 1, owner: match.owner, origin_campaign_id: match.snapshot_campaign_id,
        coordinate_id: match.coordinate_id, coordinate_revision: match.retry.coordinate_revision,
        snapshot_id: page.snapshot_id, idempotency_key: idempotencyKey, challenge_id: challenge.challenge_id,
      }, signal);
      return { rowId, status: "queued", detail: coordinateStateLabel(receipt.state), retry: receipt };
    }, token);
  } catch (cause) {
    return { rowId, status: "failed", detail: formatOperatorError(cause) };
  }
}

export async function runBulkHeldRetry(
  token: string, targets: HeldRetryTarget[], onItem: (outcome: RetryItemOutcome) => void,
  isCancelled: () => boolean, deps: Partial<RetryDeps> = {}, signal?: AbortSignal,
): Promise<RetryItemOutcome[]> {
  const list = targets.slice(0, MAX_BULK_RETRY);
  const results: RetryItemOutcome[] = [];
  const push = (outcome: RetryItemOutcome) => { results.push(outcome); onItem(outcome); };
  for (let i = 0; i < list.length; i++) {
    if (isCancelled() || signal?.aborted) {
      for (const rest of list.slice(i)) push({ rowId: rest.row_id, status: "cancelled", detail: "사용자 중단" });
      break;
    }
    push(await retryHeldCoordinate(token, list[i], deps, signal));
  }
  return results;
}
