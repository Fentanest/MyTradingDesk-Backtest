/** 전략 버전 이력 · 줄 단위 비교 · CAS 복원 (BT #83-B2) */
import { apiGet, apiPost } from "./client";
import type { StrategyYamlArtifact } from "./strategies";
import { isSha256Hex } from "@/generated/frontend-shared/utils/runtime-guards";

export interface StrategyVersionMeta { version_id: string; saved_at: string; sha256: string; size_bytes: number }
export interface StrategyVersionDetail extends StrategyVersionMeta { yaml: string }

const base = (id: string) => `/api/strategies/${encodeURIComponent(id)}/versions`;

export async function listStrategyVersions(id: string): Promise<StrategyVersionMeta[]> {
  const response = await apiGet<{ data?: { versions?: StrategyVersionMeta[] } }>(base(id));
  return response.data?.versions ?? [];
}

export async function getStrategyVersion(id: string, versionId: string): Promise<StrategyVersionDetail> {
  const response = await apiGet<{ data: StrategyVersionDetail }>(`${base(id)}/${encodeURIComponent(versionId)}`);
  return response.data;
}

/** expected_sha256: live 전략은 필수(409 충돌 보호), 삭제된 전략 복원은 null/생략 허용. */
export async function restoreStrategyVersion(id: string, versionId: string, expectedSha256: string | null): Promise<StrategyYamlArtifact> {
  const response = await apiPost<{ success: boolean; data: StrategyYamlArtifact }>(
    `${base(id)}/${encodeURIComponent(versionId)}/restore`,
    expectedSha256 ? { expected_sha256: expectedSha256 } : {},
  );
  if (!response.success || response.data?.storage_id !== id || !isSha256Hex(response.data?.source_sha256 ?? "")) {
    throw new Error("복원한 전략을 확인하지 못했습니다. 다시 불러온 뒤 확인해 주세요.");
  }
  return response.data;
}

export interface DiffLine { kind: "same" | "add" | "del"; text: string }

/** 순수 LCS 줄 단위 diff. before 에만 있으면 del, after 에만 있으면 add. */
export function computeLineDiff(before: string, after: string): DiffLine[] {
  const a = before.split("\n"), b = after.split("\n");
  const n = a.length, m = b.length;
  const lcs: number[][] = Array.from({ length: n + 1 }, () => new Array<number>(m + 1).fill(0));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) {
    lcs[i][j] = a[i] === b[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
  }
  const out: DiffLine[] = [];
  let i = 0, j = 0;
  while (i < n && j < m) {
    if (a[i] === b[j]) { out.push({ kind: "same", text: a[i] }); i++; j++; }
    else if (lcs[i + 1][j] >= lcs[i][j + 1]) out.push({ kind: "del", text: a[i++] });
    else out.push({ kind: "add", text: b[j++] });
  }
  while (i < n) out.push({ kind: "del", text: a[i++] });
  while (j < m) out.push({ kind: "add", text: b[j++] });
  return out;
}
