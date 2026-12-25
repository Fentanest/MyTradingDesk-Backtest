/** N7-§9-L/R/H strict browser boundary (BT operator actions). */
import { sha256Hex } from "@/lib/safe-crypto";
import { apiGet, apiPost, type ApiRequestOptions } from "./client";
import { opsAuthHeaders, withOpsSession } from "./ops-session";
import {
  decodeCoordinateRetry,
  decodeExpectedCoordinatePage,
  type CoordinateRetry,
  type CoordinateRetryRequest,
  type ExpectedCoordinatePage,
  type ExpectedCoordinateRow,
} from "@/generated/frontend-shared/api/n7s9-lrh-core";

export * from "@/generated/frontend-shared/api/n7s9-lrh-core";

export async function getExpectedCoordinates(
  owner: ExpectedCoordinatePage["owner"],
  filters: Record<string, string> = {},
  cursor?: string,
  signal?: AbortSignal,
): Promise<ExpectedCoordinatePage> {
  const query = new URLSearchParams({ owner, ...filters, limit: filters.limit ?? "20" });
  if (cursor) query.set("cursor", cursor);
  return decodeExpectedCoordinatePage(
    await apiGet<unknown>(`/api/candles/ingestion/expected-coordinates?${query}`, { signal }),
    owner,
  );
}

function operatorOptions(token: string, signal?: AbortSignal): ApiRequestOptions {
  return { headers: opsAuthHeaders(token), signal };
}

export async function requestCoordinateRetry(
  token: string = "",
  body: CoordinateRetryRequest,
  signal?: AbortSignal,
): Promise<CoordinateRetry> {
  return withOpsSession(
    async () => decodeCoordinateRetry(
      await apiPost<unknown>("/api/system/ops/candle-ingestion/coordinate-retries", body, operatorOptions(token, signal)),
    ),
    token,
  );
}

export async function getCoordinateRetry(
  token: string = "",
  retryID: string,
  signal?: AbortSignal,
): Promise<CoordinateRetry> {
  return withOpsSession(
    async () => decodeCoordinateRetry(
      await apiGet<unknown>(
        `/api/system/ops/candle-ingestion/coordinate-retries/${encodeURIComponent(retryID)}`,
        operatorOptions(token, signal),
      ),
    ),
    token,
  );
}

export async function coordinateRetryRef(row: ExpectedCoordinateRow): Promise<string> {
  const revision = row.retry.coordinate_revision;
  if (!revision) throw new Error("protocol_error");
  const tuple = JSON.stringify(["n7-coordinate-retry.v1", "coordinate_retry", row.owner,
    row.snapshot_campaign_id, row.coordinate_id, revision]);
  return `retry1:${await sha256Hex(tuple)}`;
}
